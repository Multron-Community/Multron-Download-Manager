use arc_swap::ArcSwapOption;
use governor::DefaultDirectRateLimiter as RateLimiter;
use governor::Quota;
use librqbit_core::constants::CHUNK_SIZE;
use serde::Deserialize;
use serde::Serialize;
use std::num::NonZeroU32;
use std::sync::Arc;

#[derive(Default, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitsConfig {
    pub upload_bps: Option<NonZeroU32>,
    pub download_bps: Option<NonZeroU32>,
}

struct Limit {
    limiter: ArcSwapOption<RateLimiter>,
    current_bps: std::sync::atomic::AtomicU32,
}

impl Limit {
    fn new_inner(bps: Option<NonZeroU32>) -> Option<Arc<RateLimiter>> {
        let bps = bps?;
        let burst = bps.max(NonZeroU32::new(CHUNK_SIZE)?);
        Some(Arc::new(RateLimiter::direct(
            Quota::per_second(bps).allow_burst(burst),
        )))
    }

    fn set_steady(&self, bps: NonZeroU32) {
        use std::sync::atomic::Ordering;
        if self.current_bps.swap(bps.get(), Ordering::Relaxed) == bps.get() {
            return;
        }
        let burst = NonZeroU32::new((bps.get() / 16).max(CHUNK_SIZE * 2)).unwrap_or(bps);
        self.limiter.store(Some(Arc::new(RateLimiter::direct(
            Quota::per_second(bps).allow_burst(burst),
        ))));
    }

    fn new(bps: Option<NonZeroU32>) -> Self {
        use std::sync::atomic::AtomicU32;
        Self {
            limiter: ArcSwapOption::new(Self::new_inner(bps)),
            current_bps: AtomicU32::new(bps.map(|v| v.get()).unwrap_or(0)),
        }
    }

    async fn acquire(&self, size: NonZeroU32) -> crate::Result<()> {
        let lim = self.limiter.load().clone();
        if let Some(rl) = lim.as_ref() {
            rl.until_n_ready(size).await?;
        }
        Ok(())
    }

    fn set(&self, limit: Option<NonZeroU32>) {
        use std::sync::atomic::Ordering;
        let new = Self::new_inner(limit);
        self.limiter.swap(new);
        self.current_bps
            .store(limit.map(|v| v.get()).unwrap_or(0), Ordering::Relaxed);
    }

    fn get(&self) -> Option<NonZeroU32> {
        use std::sync::atomic::Ordering;
        NonZeroU32::new(self.current_bps.load(Ordering::Relaxed))
    }
}

pub struct Limits {
    down: Limit,
    up: Limit,
}

impl Limits {
    pub fn new(config: LimitsConfig) -> Self {
        Self {
            down: Limit::new(config.download_bps),
            up: Limit::new(config.upload_bps),
        }
    }

    pub async fn prepare_for_upload(&self, len: NonZeroU32) -> crate::Result<()> {
        self.up.acquire(len).await
    }

    pub async fn prepare_for_download(&self, len: NonZeroU32) -> crate::Result<()> {
        self.down.acquire(len).await
    }

    pub fn set_upload_bps(&self, bps: Option<NonZeroU32>) {
        self.up.set(bps);
    }

    pub(crate) fn set_steady_upload(&self, bps: Option<NonZeroU32>) {
        match bps {
            Some(bps) => self.up.set_steady(bps),
            None if self.up.get().is_some() => self.up.set(None),
            None => {}
        }
    }

    pub fn set_download_bps(&self, bps: Option<NonZeroU32>) {
        self.down.set(bps);
    }

    pub fn get_upload_bps(&self) -> Option<NonZeroU32> {
        self.up.get()
    }

    pub fn get_download_bps(&self) -> Option<NonZeroU32> {
        self.down.get()
    }

    pub fn get_config(&self) -> LimitsConfig {
        LimitsConfig {
            upload_bps: self.get_upload_bps(),
            download_bps: self.get_download_bps(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_limit_below_one_chunk_still_lets_chunks_through() {
        let chunk = NonZeroU32::new(CHUNK_SIZE).unwrap();
        let l = Limits::new(LimitsConfig {
            upload_bps: NonZeroU32::new(10 * 1024),
            download_bps: NonZeroU32::new(1024),
        });
        l.prepare_for_upload(chunk).await.unwrap();
        l.prepare_for_download(chunk).await.unwrap();
        l.set_steady_upload(NonZeroU32::new(8 * 1024));
        l.prepare_for_upload(chunk).await.unwrap();
        l.set_steady_upload(None);
        assert_eq!(l.get_upload_bps(), None);
    }
}
