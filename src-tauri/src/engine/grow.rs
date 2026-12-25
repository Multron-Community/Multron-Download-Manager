use super::*;

pub(super) const GROW_WINDOW: Duration = Duration::from_millis(1000);
pub(super) const GROW_SETTLE: Duration = Duration::from_millis(500);
pub(super) const GROW_WARMUP: u32 = 2;
pub(super) const GROW_SHARE: f64 = 0.5;
pub(super) const GROW_MIN_GAIN: f64 = 1.1;
pub(super) const GROW_DOUBLE_BELOW: u32 = 32;
pub(super) const GROW_REST: Duration = Duration::from_secs(12);
pub(super) const GROW_TRIES: u32 = 3;
pub(super) const GROW_MIN_LEFT: u64 = 32 * 1024 * 1024;
pub const GROW_CAP: u32 = 64;
pub const FAST_START: u32 = 16;

pub(super) struct Grower {
    pub(super) at: Instant,
    pub(super) from: u64,
    pub(super) windows: u32,
    pub(super) step: Option<(f64, u32, u32, u32)>,
    pub(super) settle: Option<Instant>,
    pub(super) rest: Option<Instant>,
    pub(super) misses: u32,
}

pub fn fast_start(threads: u32, left: Option<u64>, min_size: u64) -> u32 {
    if threads > 1 && left.is_some_and(|l| l >= min_size) {
        threads.max(FAST_START)
    } else {
        threads
    }
}

pub(super) fn grow_step(target: u32) -> u32 {
    if target < GROW_DOUBLE_BELOW {
        target.max(2)
    } else {
        (target / 2).max(2)
    }
}

pub(super) fn grow_needed(was: u32, raised: u32) -> f64 {
    let added = raised.saturating_sub(was) as f64 / was.max(1) as f64;
    (1.0 + GROW_SHARE * added).max(GROW_MIN_GAIN)
}

impl Grower {
    pub(super) fn new(received: u64) -> Self {
        Self {
            at: Instant::now(),
            from: received,
            windows: 0,
            step: None,
            settle: None,
            rest: None,
            misses: 0,
        }
    }

    pub(super) fn tick(&mut self, job: &Job, running: u32, failures: u32) {
        let now = Instant::now();
        if let Some(until) = self.settle {
            if now < until {
                return;
            }
            self.settle = None;
            self.at = now;
            self.from = job.progress.received.load(Ordering::Relaxed);
            return;
        }
        let secs = now.duration_since(self.at).as_secs_f64();
        if secs < GROW_WINDOW.as_secs_f64() {
            return;
        }
        let p = &job.progress;
        let received = p.received.load(Ordering::Relaxed);
        let rate = received.saturating_sub(self.from) as f64 / secs;
        self.at = now;
        self.from = received;
        self.windows += 1;
        if p.ceiling.load(Ordering::Relaxed) == 0 {
            self.step = None;
            return;
        }
        if let Some((before, was, raised, failed)) = self.step.take() {
            if rate < before * grow_needed(was, raised) || failures > failed {
                let _ =
                    p.target
                        .compare_exchange(raised, was, Ordering::Relaxed, Ordering::Relaxed);
                self.misses += 1;
                if failures > failed || self.misses >= GROW_TRIES {
                    p.ceiling.store(0, Ordering::Relaxed);
                }
                self.rest = Some(now + GROW_REST);
                return;
            }
        }
        if self.rest.is_some_and(|until| now < until) {
            return;
        }
        self.rest = None;
        let target = p.target.load(Ordering::Relaxed);
        if self.windows < GROW_WARMUP
            || target >= p.ceiling.load(Ordering::Relaxed)
            || running < target
            || job.limiters.iter().any(|l| l.limited())
        {
            return;
        }
        let left = p.total().unwrap_or(0).saturating_sub(p.downloaded());
        if left < GROW_MIN_LEFT {
            return;
        }
        let next = (target + grow_step(target)).min(p.ceiling.load(Ordering::Relaxed));
        if p.target
            .compare_exchange(target, next, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            self.step = Some((rate, target, next, failures));
            self.settle = Some(now + GROW_SETTLE);
        }
    }
}
