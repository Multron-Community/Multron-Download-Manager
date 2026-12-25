mod errors;
mod grow;
mod held;
pub mod limiter;
mod probe;
mod progress;
mod redirects;
mod resolver;
mod segments;
mod single;

use std::fs::{File, OpenOptions};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use futures_util::StreamExt;
use parking_lot::Mutex;
use reqwest::header::{
    HeaderMap, CONTENT_DISPOSITION, CONTENT_RANGE, CONTENT_TYPE, DATE, ETAG, IF_RANGE,
    LAST_MODIFIED, RANGE,
};
use reqwest::{Client, StatusCode};
use tokio::io::AsyncWriteExt;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::model::SegmentState;
use crate::util;
use limiter::Limiter;

pub use errors::*;
pub use grow::*;
pub use held::let_go;
use held::*;
pub use probe::*;
pub use progress::*;
pub use redirects::*;
pub use resolver::*;
use segments::*;
use single::*;

const KEEP_TRYING_AFTER: u64 = 4 * 1024 * 1024;
pub static REPLACE_SLOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub trait ChunkTransform: Send + Sync {
    fn apply(&self, data: &mut [u8], offset: u64);
}

pub const APP_USER_AGENT: &str = concat!(
    "Multron-Download-Manager/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/Multron-Community/Multron-Download-Manager)"
);

pub struct Job {
    pub client: Client,
    pub url: String,
    pub headers: HeaderMap,
    pub part: PathBuf,
    pub resumable: bool,
    pub progress: Arc<Progress>,
    pub cancel: CancellationToken,
    pub limiters: Vec<Arc<Limiter>>,
    pub retries: u32,
    pub transform: Option<Arc<dyn ChunkTransform>>,
    pub if_range: Option<String>,
    pub max_request: Option<u64>,
    pub window: Option<(u64, u64)>,
}

impl Job {
    fn headers_now(&self) -> HeaderMap {
        if self.progress.app_agent.load(Ordering::Relaxed) {
            if let Some(alt) = app_headers(&self.headers) {
                return alt;
            }
        }
        self.headers.clone()
    }

    async fn as_the_app(
        &self,
        resp: reqwest::Response,
        range: Option<String>,
        cancel: &CancellationToken,
    ) -> Option<reqwest::Response> {
        if !turned_away(resp.status()) || self.progress.app_agent.load(Ordering::Relaxed) {
            return Some(resp);
        }
        let Some(alt) = app_headers(&self.headers) else {
            return Some(resp);
        };
        let mut again = self.client.get(&self.url).headers(alt);
        if let Some(range) = range {
            again = again.header(RANGE, range);
            if let Some(v) = &self.if_range {
                again = again.header(IF_RANGE, v.as_str());
            }
        }
        let again = tokio::select! {
            _ = cancel.cancelled() => return None,
            r = tokio::time::timeout(RECONNECT_QUIET, again.send()) => r.ok().and_then(Result::ok),
        };
        match again {
            Some(r) if r.status().is_success() => {
                tracing::info!(
                    "{} turned away a browser User-Agent with HTTP {}; going on as Multron Download Manager",
                    self.url,
                    resp.status()
                );
                self.progress.app_agent.store(true, Ordering::Relaxed);
                Some(r)
            }
            _ => Some(resp),
        }
    }

    async fn throttle(&self, n: usize) {
        for l in &self.limiters {
            l.acquire(n).await;
        }
    }
}

pub fn ensure_space(part: &std::path::Path, total: u64) -> Result<()> {
    let have = std::fs::metadata(part).map(|m| m.len()).unwrap_or(0);
    let needed = total.saturating_sub(have);
    let dir = part.parent().unwrap_or(std::path::Path::new("."));
    if let Ok(free) = fs4::available_space(dir) {
        if needed > free {
            bail!(
                "not enough disk space: {} MB needed, {} MB free on this drive",
                needed.div_ceil(1 << 20),
                free >> 20
            );
        }
    }
    Ok(())
}

fn preallocate(f: &File, total: u64) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        util::make_sparse(f);
        f.set_len(total)
    }
    #[cfg(not(windows))]
    {
        if fs4::fs_std::FileExt::allocate(f, total).is_err() {
            f.set_len(total)?;
        }
        if f.metadata()?.len() != total {
            f.set_len(total)?;
        }
        Ok(())
    }
}

pub async fn run(job: Arc<Job>) -> Result<bool> {
    if let Some(total) = job.progress.total() {
        let part = job.part.clone();
        tokio::task::spawn_blocking(move || ensure_space(&part, total)).await??;
    }
    let result = match (job.resumable, job.progress.total()) {
        (true, Some(total)) => match run_segmented(job.clone(), total).await {
            Err(e) if e.is::<RangeIgnored>() && job.window.is_none() => {
                tracing::warn!("{e:#}; downloading with one connection instead");
                job.progress.segs.lock().clear();
                run_single(job.clone()).await
            }
            other => other,
        },
        _ => run_single(job.clone()).await,
    };
    job.progress.connections.store(0, Ordering::Relaxed);
    result
}

#[cfg(test)]
pub(crate) mod tests;
