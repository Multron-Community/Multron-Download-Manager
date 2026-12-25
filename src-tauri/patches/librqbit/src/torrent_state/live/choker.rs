use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

use peer_binary_protocol::Message;

use crate::{peer_connection::WriterRequest, type_aliases::PeerHandle};

use super::TorrentStateLive;

pub(crate) const RECHOKE_EVERY: std::time::Duration = std::time::Duration::from_secs(10);
const OPTIMISTIC_ROUNDS: u32 = 3;

#[derive(Default)]
pub(crate) struct Choker {
    inner: parking_lot::Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    limited: bool,
    unchoked: HashSet<PeerHandle>,
    optimistic: Option<PeerHandle>,
    last: HashMap<PeerHandle, u64>,
    round: u32,
    offers: HashMap<PeerHandle, (u32, std::time::Instant)>,
    offered: HashMap<u32, u32>,
    served: HashMap<PeerHandle, HashSet<u32>>,
}

const OFFER_PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);

pub(crate) fn pick_unchoked(
    rates: &[(PeerHandle, u64)],
    slots: usize,
    optimistic: Option<PeerHandle>,
    rotate: bool,
    round: u32,
) -> (HashSet<PeerHandle>, Option<PeerHandle>) {
    let mut sorted = rates.to_vec();
    sorted.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let regular = if slots >= 2 { slots - 1 } else { slots };
    let mut set: HashSet<PeerHandle> = sorted.iter().take(regular).map(|(h, _)| *h).collect();
    if slots < 2 {
        return (set, None);
    }
    let rest: Vec<PeerHandle> = sorted.iter().skip(regular).map(|(h, _)| *h).collect();
    let kept = optimistic.filter(|o| !rotate && rest.contains(o));
    let opt = kept.or_else(|| {
        (!rest.is_empty()).then(|| {
            let start = optimistic
                .and_then(|o| rest.iter().position(|h| *h == o))
                .map_or(round as usize, |i| i + 1);
            rest[start % rest.len()]
        })
    });
    if let Some(o) = opt {
        set.insert(o);
    }
    (set, opt)
}

pub(crate) fn pick_offer(
    peer_has: &dyn Fn(usize) -> bool,
    copies: &[u16],
    offered: &HashMap<u32, u32>,
) -> Option<u32> {
    (0..copies.len())
        .filter(|p| !peer_has(*p))
        .min_by_key(|p| {
            (
                offered.get(&(*p as u32)).copied().unwrap_or(0),
                copies[*p],
                *p,
            )
        })
        .map(|p| p as u32)
}

impl TorrentStateLive {
    pub(crate) fn upload_slots(&self) -> usize {
        self.shared.upload_slots.load(Ordering::Relaxed) as usize
    }

    pub(crate) fn super_seeding(&self) -> bool {
        self.shared.super_seed.load(Ordering::Relaxed) && self.is_finished()
    }

    fn send_to(&self, handle: PeerHandle, msg: Message<'static>) {
        self.peers.with_live(handle, |l| {
            let _ = l.tx.send(WriterRequest::Message(msg));
        });
    }

    pub(crate) fn unchoke_at_start(&self) -> bool {
        self.upload_slots() == 0 && !self.choker.inner.lock().limited
    }

    pub(crate) fn may_upload_to(&self, handle: PeerHandle) -> bool {
        let inner = self.choker.inner.lock();
        !inner.limited || inner.unchoked.contains(&handle)
    }

    pub(crate) fn peer_wants_data(&self, handle: PeerHandle) {
        let slots = self.upload_slots();
        if slots == 0 {
            return;
        }
        if !self.choker.inner.lock().limited {
            self.rechoke();
            return;
        }
        let unchoke = {
            let mut inner = self.choker.inner.lock();
            if inner.unchoked.contains(&handle) {
                false
            } else if inner.unchoked.len() < slots {
                inner.unchoked.insert(handle);
                true
            } else {
                false
            }
        };
        if unchoke {
            self.send_to(handle, Message::Unchoke);
        }
    }

    pub(crate) fn peer_wants_nothing(&self, handle: PeerHandle) {
        let choke = {
            let mut inner = self.choker.inner.lock();
            if inner.optimistic == Some(handle) {
                inner.optimistic = None;
            }
            inner.limited && inner.unchoked.remove(&handle)
        };
        if choke {
            self.send_to(handle, Message::Choke);
            self.fill_free_slots();
        }
    }

    fn fill_free_slots(&self) {
        let slots = self.upload_slots();
        if slots == 0 {
            return;
        }
        let waiting: Vec<PeerHandle> = self
            .peers
            .states
            .iter()
            .filter(|e| e.value().get_live().is_some_and(|l| l.peer_interested))
            .map(|e| *e.key())
            .collect();
        let mut sends = Vec::new();
        {
            let mut inner = self.choker.inner.lock();
            if !inner.limited {
                return;
            }
            for h in waiting {
                if inner.unchoked.len() >= slots {
                    break;
                }
                if inner.unchoked.insert(h) {
                    sends.push(h);
                }
            }
        }
        for h in sends {
            self.send_to(h, Message::Unchoke);
        }
    }

    pub(crate) fn forget_peer_slot(&self, handle: PeerHandle) {
        let freed = {
            let mut inner = self.choker.inner.lock();
            let freed = inner.unchoked.remove(&handle);
            inner.last.remove(&handle);
            if inner.optimistic == Some(handle) {
                inner.optimistic = None;
            }
            if let Some((p, _)) = inner.offers.remove(&handle)
                && let Some(n) = inner.offered.get_mut(&p)
            {
                *n = n.saturating_sub(1);
            }
            inner.served.remove(&handle);
            freed
        };
        if freed {
            self.fill_free_slots();
        }
    }

    fn offer_where_missing(&self) {
        if !self.super_seeding() {
            return;
        }
        let missing: Vec<PeerHandle> = {
            let inner = self.choker.inner.lock();
            self.peers
                .states
                .iter()
                .filter(|e| {
                    e.value().get_live().is_some_and(|l| !l.seeder)
                        && inner
                            .offers
                            .get(e.key())
                            .is_none_or(|(_, at)| at.elapsed() >= OFFER_PATIENCE)
                })
                .map(|e| *e.key())
                .collect()
        };
        if missing.is_empty() {
            return;
        }
        let copies = self.piece_copies();
        for h in missing {
            self.offer_with(h, &copies);
        }
    }

    pub(crate) fn rechoke(&self) {
        let slots = self.upload_slots();
        let finished = self.is_finished();
        let live: Vec<(PeerHandle, bool, u64)> = self
            .peers
            .states
            .iter()
            .filter_map(|e| {
                let interested = e.value().get_live()?.peer_interested;
                let c = &e.value().stats.counters;
                let n = if finished {
                    c.uploaded_bytes.load(Ordering::Relaxed)
                } else {
                    c.fetched_bytes.load(Ordering::Relaxed)
                };
                Some((*e.key(), interested, n))
            })
            .collect();
        let mut sends: Vec<(PeerHandle, Message<'static>)> = Vec::new();
        {
            let mut inner = self.choker.inner.lock();
            if slots == 0 {
                if inner.limited {
                    for (h, _, _) in &live {
                        if !inner.unchoked.contains(h) {
                            sends.push((*h, Message::Unchoke));
                        }
                    }
                    inner.limited = false;
                    inner.unchoked.clear();
                    inner.optimistic = None;
                }
                inner.last.clear();
            } else {
                let rates: Vec<(PeerHandle, u64)> = live
                    .iter()
                    .filter(|(_, interested, _)| *interested)
                    .map(|(h, _, n)| {
                        (
                            *h,
                            n.saturating_sub(inner.last.get(h).copied().unwrap_or(*n)),
                        )
                    })
                    .collect();
                inner.last = live.iter().map(|(h, _, n)| (*h, *n)).collect();
                inner.round = inner.round.wrapping_add(1);
                let rotate = inner.round % OPTIMISTIC_ROUNDS == 0 || inner.optimistic.is_none();
                let (set, opt) =
                    pick_unchoked(&rates, slots, inner.optimistic, rotate, inner.round);
                if inner.limited {
                    for h in inner.unchoked.difference(&set) {
                        sends.push((*h, Message::Choke));
                    }
                    for h in set.difference(&inner.unchoked) {
                        sends.push((*h, Message::Unchoke));
                    }
                } else {
                    for (h, _, _) in &live {
                        sends.push((
                            *h,
                            if set.contains(h) {
                                Message::Unchoke
                            } else {
                                Message::Choke
                            },
                        ));
                    }
                    inner.limited = true;
                }
                inner.unchoked = set;
                inner.optimistic = opt;
            }
        }
        for (h, m) in sends {
            self.send_to(h, m);
        }
    }

    pub fn availability(&self) -> f64 {
        let pieces = self.lengths.total_pieces() as usize;
        if pieces == 0 {
            return 0.0;
        }
        let mut full = 0u32;
        let mut copies = vec![0u32; pieces];
        for e in self.peers.states.iter() {
            if let Some(l) = e.value().get_live() {
                if l.bitfield.len() >= pieces && l.bitfield[..pieces].all() {
                    full += 1;
                    continue;
                }
                for i in l.bitfield.iter_ones() {
                    if let Some(slot) = copies.get_mut(i) {
                        *slot += 1;
                    }
                }
            }
        }
        let least = copies.iter().copied().min().unwrap_or(0);
        let above = copies.iter().filter(|&&c| c > least).count();
        (full + least) as f64 + above as f64 / pieces as f64
    }

    fn piece_copies(&self) -> Vec<u16> {
        let pieces = self.lengths.total_pieces() as usize;
        let mut copies = vec![0u16; pieces];
        for e in self.peers.states.iter() {
            if let Some(l) = e.value().get_live() {
                for i in l.bitfield.iter_ones() {
                    if let Some(slot) = copies.get_mut(i) {
                        *slot = slot.saturating_add(1);
                    }
                }
            }
        }
        copies
    }

    pub(crate) fn offer_next_piece(&self, handle: PeerHandle) {
        if !self.super_seeding() {
            return;
        }
        let copies = self.piece_copies();
        self.offer_with(handle, &copies);
    }

    fn offer_with(&self, handle: PeerHandle, copies: &[u16]) {
        let theirs = self
            .peers
            .with_live(handle, |l| l.bitfield.clone())
            .unwrap_or_default();
        let piece = {
            let mut inner = self.choker.inner.lock();
            let stale = inner.offers.remove(&handle);
            if let Some((old, _)) = stale
                && let Some(n) = inner.offered.get_mut(&old)
            {
                *n = n.saturating_sub(1);
            }
            let skip = stale.map(|(p, _)| p);
            let served = inner.served.get(&handle);
            let has = |p: usize| {
                theirs.get(p).is_some_and(|b| *b)
                    || served.is_some_and(|s| s.contains(&(p as u32)))
                    || skip == Some(p as u32)
            };
            let picked = pick_offer(&has, copies, &inner.offered).or_else(|| {
                skip.filter(|p| {
                    !theirs.get(*p as usize).is_some_and(|b| *b)
                        && !served.is_some_and(|s| s.contains(p))
                })
            });
            let Some(piece) = picked else {
                return;
            };
            inner
                .offers
                .insert(handle, (piece, std::time::Instant::now()));
            *inner.offered.entry(piece).or_default() += 1;
            piece
        };
        self.send_to(handle, Message::Have(piece));
    }

    pub(crate) fn peer_got_piece(&self, handle: PeerHandle, piece: u32) {
        if !self.super_seeding() {
            return;
        }
        let offered = {
            let mut inner = self.choker.inner.lock();
            inner.served.entry(handle).or_default().insert(piece);
            inner.offers.get(&handle).map(|(p, _)| *p) == Some(piece)
        };
        if offered {
            self.offer_next_piece(handle);
        }
    }

    pub(crate) fn peer_had_offer(&self, handle: PeerHandle) {
        let Some(piece) = self
            .choker
            .inner
            .lock()
            .offers
            .get(&handle)
            .map(|(p, _)| *p)
        else {
            return;
        };
        let has = self
            .peers
            .with_live(handle, |l| {
                l.bitfield.get(piece as usize).is_some_and(|b| *b)
            })
            .unwrap_or(false);
        if has {
            self.offer_next_piece(handle);
        }
    }

    pub(crate) async fn task_rechoke(self: std::sync::Arc<Self>) -> crate::Result<()> {
        let mut tick = tokio::time::interval(RECHOKE_EVERY / 5);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut round = 0u32;
        loop {
            tick.tick().await;
            round = round.wrapping_add(1);
            if round % 5 == 0 {
                self.rechoke();
            }
            self.offer_where_missing();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(n: u8) -> PeerHandle {
        std::net::SocketAddr::from(([10, 0, 0, n], 6881))
    }

    #[test]
    fn the_fastest_peers_get_the_slots_and_one_more_takes_turns() {
        let rates = [(h(1), 10), (h(2), 500), (h(3), 300), (h(4), 0), (h(5), 0)];
        let (set, opt) = pick_unchoked(&rates, 3, None, true, 0);
        assert!(set.contains(&h(2)) && set.contains(&h(3)));
        assert_eq!(set.len(), 3);
        let opt = opt.unwrap();
        assert!([h(1), h(4), h(5)].contains(&opt));
        let (again, kept) = pick_unchoked(&rates, 3, Some(opt), false, 1);
        assert_eq!(kept, Some(opt), "the extra slot stays until its turn ends");
        assert_eq!(again, set);
        let mut seen = HashSet::new();
        let mut cur = Some(opt);
        for round in 0..6 {
            let (_, next) = pick_unchoked(&rates, 3, cur, true, round);
            seen.insert(next.unwrap());
            cur = next;
        }
        assert_eq!(seen.len(), 3, "every slow peer gets a turn");
    }

    #[test]
    fn small_slot_counts_and_few_peers_work() {
        let rates = [(h(1), 1), (h(2), 2)];
        let (set, opt) = pick_unchoked(&rates, 1, None, true, 0);
        assert_eq!(set, HashSet::from([h(2)]));
        assert_eq!(opt, None);
        let (set, _) = pick_unchoked(&rates, 8, None, true, 0);
        assert_eq!(set.len(), 2);
        let (set, opt) = pick_unchoked(&[], 4, Some(h(9)), false, 0);
        assert!(set.is_empty());
        assert_eq!(opt, None, "a peer that left does not keep its turn");
    }

    #[test]
    fn super_seeding_offers_rare_pieces_and_spreads_them() {
        let copies = [3u16, 0, 1, 0, 5];
        let none = HashMap::new();
        assert_eq!(pick_offer(&|_| false, &copies, &none), Some(1));
        assert_eq!(pick_offer(&|p| p == 1, &copies, &none), Some(3));
        let offered = HashMap::from([(1u32, 1u32), (3, 1)]);
        assert_eq!(
            pick_offer(&|_| false, &copies, &offered),
            Some(2),
            "a piece already offered to someone else waits"
        );
        assert_eq!(pick_offer(&|_| true, &copies, &none), None);
    }
}
