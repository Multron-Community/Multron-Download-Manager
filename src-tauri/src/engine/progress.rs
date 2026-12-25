use super::*;

pub(super) const MIN_SPLIT: u64 = 256 * 1024;
pub(super) const MIN_STEAL: u64 = 64 * 1024;
pub(super) const RATE_AFTER: f64 = 1.0;
pub(super) const MIN_GAIN_SECS: f64 = 0.5;
pub(super) const STALL_AFTER: Duration = Duration::from_secs(3);
pub(super) const ALL_QUIET: Duration = Duration::from_secs(8);
pub(super) const RECONNECT_QUIET: Duration = Duration::from_secs(10);
pub(super) const QUIET_FLOOR: u32 = crate::settings::DEFAULT_THREADS;
pub(super) const MIN_INITIAL_SEGMENT: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug)]
pub(super) struct Seg {
    pub(super) start: u64,
    pub(super) end: u64,
    pub(super) pos: u64,
    pub(super) written: u64,
    pub(super) busy: bool,
    pub(super) since: Option<(Instant, u64)>,
}

pub(super) fn seg_rate(s: &Seg, now: Instant, after: f64) -> Option<f64> {
    let (at, from) = s.since?;
    let secs = now.duration_since(at).as_secs_f64();
    (secs >= after).then(|| s.pos.saturating_sub(from) as f64 / secs)
}

pub(super) fn split_plan(segs: &[Seg], now: Instant, thief: Option<f64>) -> Option<(usize, u64)> {
    let measured: Vec<f64> = segs
        .iter()
        .filter(|s| s.busy)
        .filter_map(|s| seg_rate(s, now, RATE_AFTER))
        .collect();
    let typical =
        (!measured.is_empty()).then(|| measured.iter().sum::<f64>() / measured.len() as f64);
    let taker = thief.or(typical);
    segs.iter()
        .enumerate()
        .filter(|(_, s)| s.busy)
        .filter_map(|(i, s)| {
            let remaining = s.end.saturating_sub(s.pos);
            let own = seg_rate(s, now, RATE_AFTER).or(typical);
            let keep = match (own, taker) {
                (Some(v), Some(t)) if v + t > 0.0 => {
                    if remaining < 2 * MIN_STEAL || remaining as f64 / v.max(1.0) < MIN_GAIN_SECS {
                        return None;
                    }
                    ((remaining as f64 * v / (v + t)) as u64)
                        .clamp(MIN_STEAL, remaining - MIN_STEAL)
                }
                _ if remaining >= 2 * MIN_SPLIT => remaining / 2,
                _ => return None,
            };
            let eta = remaining as f64 / own.unwrap_or(1.0).max(1.0);
            Some((i, s.pos + keep, eta))
        })
        .max_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(i, at, _)| (i, at))
}

pub struct Progress {
    pub(super) segs: Mutex<Vec<Seg>>,
    pub(super) total: AtomicU64,
    pub received: AtomicU64,
    pub(super) single_pos: AtomicU64,
    pub connections: AtomicU32,
    pub target: AtomicU32,
    pub(super) retire: AtomicU32,
    pub(super) ceiling: AtomicU32,
    pub(super) working: AtomicU32,
    pub(super) proven: AtomicU32,
    pub(super) streaming: AtomicU32,
    pub(super) held: std::sync::atomic::AtomicBool,
    pub(super) ranges_work: std::sync::atomic::AtomicBool,
    pub(super) app_agent: std::sync::atomic::AtomicBool,
    pub(super) server: Mutex<Option<std::net::SocketAddr>>,
    pub(super) server_told: std::sync::atomic::AtomicBool,
    pub(super) file: Mutex<Option<FileIdentity>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct FileIdentity {
    pub(super) etag: Option<String>,
    pub(super) modified: Option<String>,
}

impl FileIdentity {
    pub(super) fn of(headers: &HeaderMap) -> Self {
        let get = |name| {
            headers
                .get(name)
                .and_then(|v: &reqwest::header::HeaderValue| v.to_str().ok())
                .map(|v| v.trim().trim_start_matches("W/").to_string())
                .filter(|v| !v.is_empty())
        };
        let time = |v: &str| chrono::DateTime::parse_from_rfc2822(v).ok();
        let answered = get(DATE).and_then(|d| time(&d));
        let modified = get(LAST_MODIFIED).filter(|m| match (time(m), answered) {
            (Some(m), Some(now)) => (now - m).num_seconds().abs() > 2,
            _ => true,
        });
        Self {
            etag: get(ETAG),
            modified,
        }
    }

    pub(super) fn is_another_file(&self, other: &Self) -> bool {
        let differs = |a: &Option<String>, b: &Option<String>| match (a, b) {
            (Some(a), Some(b)) => Some(a != b),
            _ => None,
        };
        differs(&self.modified, &other.modified) == Some(true)
            && differs(&self.etag, &other.etag) != Some(false)
    }
}

impl Progress {
    pub(super) fn same_file(&self, headers: &HeaderMap) -> bool {
        let now = FileIdentity::of(headers);
        let mut first = self.file.lock();
        match first.as_ref() {
            Some(first) => !first.is_another_file(&now),
            None => {
                *first = Some(now);
                true
            }
        }
    }

    pub(super) fn answered_by(&self, resp: &reqwest::Response) {
        let mut server = self.server.lock();
        if server.is_none() {
            *server = resp.remote_addr();
        }
    }

    pub fn new_server(&self) -> Option<std::net::SocketAddr> {
        if self.server_told.load(Ordering::Relaxed) {
            return None;
        }
        let server = *self.server.lock();
        if server.is_some() {
            self.server_told.store(true, Ordering::Relaxed);
        }
        server
    }

    pub fn new(total: Option<u64>, saved: &[SegmentState], threads: u32) -> Arc<Self> {
        let segs = saved
            .iter()
            .filter(|s| s.end > s.start)
            .map(|s| Seg {
                start: s.start,
                end: s.end,
                pos: s.pos.clamp(s.start, s.end),
                written: s.pos.clamp(s.start, s.end),
                busy: false,
                since: None,
            })
            .collect();
        Arc::new(Self {
            segs: Mutex::new(segs),
            total: AtomicU64::new(total.unwrap_or(0)),
            received: AtomicU64::new(0),
            single_pos: AtomicU64::new(0),
            connections: AtomicU32::new(0),
            target: AtomicU32::new(threads.max(1)),
            retire: AtomicU32::new(0),
            ceiling: AtomicU32::new(0),
            working: AtomicU32::new(0),
            proven: AtomicU32::new(0),
            streaming: AtomicU32::new(0),
            held: std::sync::atomic::AtomicBool::new(false),
            ranges_work: std::sync::atomic::AtomicBool::new(false),
            app_agent: std::sync::atomic::AtomicBool::new(false),
            server: Mutex::new(None),
            server_told: std::sync::atomic::AtomicBool::new(false),
            file: Mutex::new(None),
        })
    }

    pub fn total(&self) -> Option<u64> {
        match self.total.load(Ordering::Relaxed) {
            0 => None,
            t => Some(t),
        }
    }

    pub fn set_target(&self, threads: u32) {
        self.ceiling.store(0, Ordering::Relaxed);
        self.target.store(
            threads.clamp(1, crate::settings::MAX_THREADS),
            Ordering::Relaxed,
        );
    }

    pub fn allow_growth(&self, up_to: u32) {
        self.ceiling
            .store(up_to.min(crate::settings::MAX_THREADS), Ordering::Relaxed);
    }

    pub(super) fn ease_off(&self, running: u32) -> Option<u32> {
        let target = self.target.load(Ordering::Relaxed);
        let floor = QUIET_FLOOR.min(target);
        let next = (running.min(target) / 2).max(floor);
        if next >= target {
            return None;
        }
        self.ceiling.store(0, Ordering::Relaxed);
        self.target
            .compare_exchange(target, next, Ordering::Relaxed, Ordering::Relaxed)
            .ok()
            .map(|_| next)
    }

    pub(super) fn give_way(&self) -> bool {
        let busy = self.segs.lock().iter().filter(|s| s.busy).count() as u32;
        if busy == 0 {
            return false;
        }
        self.ceiling.store(0, Ordering::Relaxed);
        let floor = busy.max(self.proven.load(Ordering::Relaxed));
        let mut t = self.target.load(Ordering::Relaxed);
        while t > floor {
            match self
                .target
                .compare_exchange_weak(t, t - 1, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return true,
                Err(now) => t = now,
            }
        }
        false
    }

    pub(super) fn started_working(&self) {
        let now = self.working.fetch_add(1, Ordering::Relaxed) + 1;
        self.proven.fetch_max(now, Ordering::Relaxed);
    }

    pub(super) fn stopped_working(&self) {
        self.working.fetch_sub(1, Ordering::Relaxed);
    }

    pub(super) fn streaming(&self) -> Streaming<'_> {
        let now = self.streaming.fetch_add(1, Ordering::Relaxed) + 1;
        self.proven.fetch_max(now, Ordering::Relaxed);
        Streaming(self)
    }

    pub fn downloaded(&self) -> u64 {
        let segs = self.segs.lock();
        if segs.is_empty() {
            return self.single_pos.load(Ordering::Relaxed);
        }
        segs.iter().map(|s| s.pos - s.start).sum()
    }

    pub fn segments(&self) -> Vec<SegmentState> {
        let mut segs: Vec<SegmentState> = self
            .segs
            .lock()
            .iter()
            .map(|s| SegmentState {
                start: s.start,
                end: s.end,
                pos: s.written,
            })
            .collect();
        segs.sort_by_key(|s| s.start);
        segs
    }

    pub(super) fn init_segments(&self, total: u64) {
        let mut segs = self.segs.lock();
        let covered: u64 = segs.iter().map(|s| s.end - s.start).sum();
        if !segs.is_empty() && covered == total {
            return;
        }
        segs.clear();
        let wanted = self.target.load(Ordering::Relaxed).max(1) as u64;
        let count = wanted.min((total / MIN_INITIAL_SEGMENT).max(1));
        let size = total / count;
        for i in 0..count {
            let start = i * size;
            let end = if i == count - 1 { total } else { start + size };
            segs.push(Seg {
                start,
                end,
                pos: start,
                written: start,
                busy: false,
                since: None,
            });
        }
    }

    pub(super) fn is_complete(&self) -> bool {
        self.segs
            .lock()
            .iter()
            .all(|s| s.written >= s.end && s.pos >= s.end)
    }

    pub(super) fn has_work(&self) -> bool {
        let segs = self.segs.lock();
        segs.iter().any(|s| !s.busy && s.pos < s.end)
            || split_plan(&segs, Instant::now(), None).is_some()
    }

    pub(super) fn claim(&self, speed: Option<f64>) -> Option<usize> {
        let mut segs = self.segs.lock();
        let now = Instant::now();
        if let Some(i) = segs.iter().position(|s| !s.busy && s.pos < s.end) {
            segs[i].busy = true;
            segs[i].since = Some((now, segs[i].pos));
            return Some(i);
        }
        let (victim, at) = split_plan(&segs, now, speed)?;
        let end = segs[victim].end;
        segs[victim].end = at;
        segs.push(Seg {
            start: at,
            end,
            pos: at,
            written: at,
            busy: true,
            since: Some((now, at)),
        });
        Some(segs.len() - 1)
    }

    pub(super) fn release(&self, idx: usize) -> Option<f64> {
        let mut segs = self.segs.lock();
        let s = &mut segs[idx];
        let speed = seg_rate(s, Instant::now(), MIN_GAIN_SECS);
        s.busy = false;
        s.since = None;
        s.pos = s.written;
        speed
    }

    pub(super) fn lagging(&self, idx: usize) -> bool {
        let mut segs = self.segs.lock();
        let now = Instant::now();
        let mut rates: Vec<f64> = segs
            .iter()
            .filter(|s| s.busy)
            .filter_map(|s| seg_rate(s, now, SLOW_AFTER))
            .collect();
        if rates.len() < 3 {
            return false;
        }
        rates.sort_by(f64::total_cmp);
        let typical = rates[rates.len() / 2];
        let seg = &segs[idx];
        let Some(own) = seg_rate(seg, now, SLOW_AFTER) else {
            return false;
        };
        if typical < 64.0 * 1024.0
            || own >= typical * SLOW_SHARE
            || seg.end.saturating_sub(seg.pos) < SLOW_MIN_LEFT
        {
            return false;
        }
        segs[idx].since = Some((now, segs[idx].pos));
        true
    }

    pub(super) fn should_retire(&self) -> bool {
        let mut current = self.retire.load(Ordering::Relaxed);
        while current > 0 {
            match self.retire.compare_exchange_weak(
                current,
                current - 1,
                Ordering::SeqCst,
                Ordering::Relaxed,
            ) {
                Ok(_) => return true,
                Err(actual) => current = actual,
            }
        }
        false
    }
}
