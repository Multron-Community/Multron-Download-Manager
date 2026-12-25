use super::*;

pub struct Snapshot {
    pub state: String,
    pub error: Option<String>,
    pub progress: u64,
    pub total: u64,
    pub uploaded: u64,
    pub finished: bool,
    pub download_speed: u64,
    pub upload_speed: u64,
    pub peers: u32,
    pub seeds: u32,
    pub known_peers: u32,
    pub availability: Option<f64>,
    pub next_announce: Option<u64>,
}

pub(super) const RATE_WINDOW: Duration = Duration::from_secs(5);
pub(super) const RATE_GAP: Duration = Duration::from_secs(30);
pub(super) const RATE_STEP: Duration = Duration::from_millis(200);

#[derive(Default)]
pub(super) struct Rate {
    pub(super) samples: VecDeque<(Instant, u64, u64)>,
}

impl Rate {
    pub(super) fn add(&mut self, now: Instant, down: u64, up: u64) -> (u64, u64) {
        if self
            .samples
            .back()
            .is_some_and(|(at, d, u)| down < *d || up < *u || now.duration_since(*at) > RATE_GAP)
        {
            self.samples.clear();
        }
        if self
            .samples
            .back()
            .is_none_or(|(at, ..)| now.duration_since(*at) >= RATE_STEP)
        {
            self.samples.push_back((now, down, up));
        }
        while self
            .samples
            .get(1)
            .is_some_and(|(at, ..)| now.duration_since(*at) >= RATE_WINDOW)
        {
            self.samples.pop_front();
        }
        let Some((since, d, u)) = self.samples.front() else {
            return (0, 0);
        };
        let secs = now.duration_since(*since).as_secs_f64();
        if secs < RATE_STEP.as_secs_f64() {
            return (0, 0);
        }
        (
            (down.saturating_sub(*d) as f64 / secs) as u64,
            (up.saturating_sub(*u) as f64 / secs) as u64,
        )
    }
}

pub(super) fn is_checking(h: &ManagedTorrent) -> bool {
    matches!(
        h.stats().state,
        librqbit::TorrentStatsState::Initializing { .. }
    )
}

pub(super) fn kbps(v: u64) -> Option<NonZeroU32> {
    NonZeroU32::new(v.saturating_mul(1024).min(u32::MAX as u64) as u32)
}

pub(super) fn snapshot_of(stats: &TorrentStats) -> Snapshot {
    let v = serde_json::to_value(stats).unwrap_or(Value::Null);
    Snapshot {
        state: v
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("initializing")
            .to_string(),
        error: stats.error.clone(),
        progress: shown_progress(stats),
        total: stats.total_bytes,
        uploaded: stats.uploaded_bytes,
        finished: stats.finished,
        download_speed: 0,
        upload_speed: 0,
        peers: peer_count(&v, "live"),
        seeds: peer_count(&v, "live_seeders"),
        known_peers: peer_count(&v, "seen"),
        availability: None,
        next_announce: None,
    }
}

pub(super) fn peer_count(v: &Value, key: &str) -> u32 {
    v.pointer(&format!("/live/snapshot/peer_stats/{key}"))
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(u32::MAX as u64) as u32
}

pub(super) fn shown_progress(stats: &TorrentStats) -> u64 {
    progress_with_unchecked(
        stats.progress_bytes,
        stats.total_bytes,
        stats.finished,
        stats.partial_bytes,
    )
}

pub(super) fn progress_with_unchecked(have: u64, total: u64, finished: bool, partial: u64) -> u64 {
    if finished {
        return have;
    }
    have.saturating_add(partial).min(total)
}

impl TorrentEngine {
    pub(super) fn rate(&self, key: &str, down: u64, up: u64) -> (u64, u64) {
        self.rates
            .lock()
            .entry(key.to_string())
            .or_default()
            .add(Instant::now(), down, up)
    }

    pub(super) fn snapshot_with_rate(&self, hash: &str, stats: &TorrentStats) -> Snapshot {
        let mut snap = snapshot_of(stats);
        match stats.live.as_ref() {
            Some(l) => {
                (snap.download_speed, snap.upload_speed) =
                    self.rate(hash, l.snapshot.fetched_bytes, l.snapshot.uploaded_bytes);
                if !snap.finished {
                    snap.availability = self.availability_of(hash);
                }
                snap.next_announce = announce_id(hash)
                    .and_then(|id| librqbit_tracker_comms::next_announce(&id))
                    .map(|d| d.as_secs());
            }
            None => {
                self.rates.lock().remove(hash);
            }
        }
        snap
    }

    pub(super) fn availability_of(&self, hash: &str) -> Option<f64> {
        let mut cache = self.availability.lock();
        if let Some((at, v)) = cache.get(hash) {
            if at.elapsed() < Duration::from_secs(5) {
                return Some(*v);
            }
        }
        let value = self.handle(hash)?.live()?.availability();
        cache.insert(hash.to_string(), (std::time::Instant::now(), value));
        Some(value)
    }

    pub fn snapshot(&self, hash: &str) -> Option<Snapshot> {
        let h = self.handle(hash)?;
        let stats = h.stats();
        Some(self.snapshot_with_rate(hash, &stats))
    }
}
