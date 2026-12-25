use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

use librqbit_core::hash_id::Id20;

const AT_A_TIME: usize = 24;
const SLOW_AFTER: Duration = Duration::from_secs(1);
pub(crate) const CLOSEST: usize = 24;

pub(crate) type Candidate = (Option<Id20>, SocketAddr, usize);

#[derive(Default)]
pub(crate) struct SearchOrder {
    waiting: Vec<Candidate>,
    asked: Vec<(SocketAddr, Instant)>,
}

impl SearchOrder {
    pub fn add(&mut self, candidate: Candidate) {
        self.waiting.push(candidate);
    }

    pub fn finished(&mut self, addr: SocketAddr) {
        self.asked.retain(|(a, _)| *a != addr);
    }

    pub fn is_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }

    pub fn next(
        &mut self,
        target: Id20,
        good_enough: Option<Id20>,
        now: Instant,
    ) -> Option<Candidate> {
        self.asked
            .retain(|(_, at)| now.saturating_duration_since(*at) < SLOW_AFTER);
        if self.asked.len() >= AT_A_TIME {
            return None;
        }
        if let Some(limit) = good_enough {
            self.waiting.retain(|(id, _, depth)| {
                *depth == 0 || id.is_none_or(|id| id.distance(&target) < limit)
            });
        }
        let best = self
            .waiting
            .iter()
            .enumerate()
            .min_by_key(|(_, (id, _, depth))| (*depth != 0, id.map(|id| id.distance(&target))))?
            .0;
        let candidate = self.waiting.swap_remove(best);
        self.asked.push((candidate.1, now));
        Some(candidate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(first: u8, depth: usize) -> Candidate {
        let mut id = [0u8; 20];
        id[0] = first;
        (
            Some(Id20::new(id)),
            SocketAddr::from(([198, 51, 100, first], 6881)),
            depth,
        )
    }

    fn first_byte(c: Option<Candidate>) -> Option<u8> {
        c.map(|c| c.0.unwrap().0[0])
    }

    #[test]
    fn the_closest_node_is_asked_first() {
        let target = Id20::new([0; 20]);
        let now = Instant::now();
        let mut order = SearchOrder::default();
        for n in [90, 7, 200, 40] {
            order.add(candidate(n, 1));
        }
        order.add(candidate(250, 0));
        let asked: Vec<_> =
            std::iter::from_fn(|| first_byte(order.next(target, None, now))).collect();
        assert_eq!(asked, [250, 7, 40, 90, 200]);
        assert!(!order.is_waiting());
    }

    #[test]
    fn nodes_that_cannot_help_are_not_asked() {
        let target = Id20::new([0; 20]);
        let now = Instant::now();
        let mut order = SearchOrder::default();
        for n in [90, 7, 200] {
            order.add(candidate(n, 1));
        }
        order.add(candidate(250, 0));
        let limit = candidate(50, 1).0;
        assert_eq!(first_byte(order.next(target, limit, now)), Some(250));
        assert_eq!(first_byte(order.next(target, limit, now)), Some(7));
        assert_eq!(order.next(target, limit, now), None);
        assert!(!order.is_waiting());
    }

    #[test]
    fn silent_nodes_do_not_hold_the_search_up() {
        let target = Id20::new([0; 20]);
        let now = Instant::now();
        let mut order = SearchOrder::default();
        for n in 1..=100 {
            order.add(candidate(n, 1));
        }
        let asked = |order: &mut SearchOrder, at| {
            std::iter::from_fn(|| order.next(target, None, at)).count()
        };
        assert_eq!(asked(&mut order, now), AT_A_TIME);
        assert_eq!(asked(&mut order, now + SLOW_AFTER / 2), 0);
        order.finished(candidate(1, 1).1);
        assert_eq!(asked(&mut order, now + SLOW_AFTER / 2), 1);
        assert_eq!(asked(&mut order, now + SLOW_AFTER * 2), AT_A_TIME);
    }
}
