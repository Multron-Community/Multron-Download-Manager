use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use futures_util::stream::FuturesUnordered;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::sync::{Notify, Semaphore, SemaphorePermit};
use tokio_tungstenite::tungstenite::{Bytes, Message};
use tokio_tungstenite::WebSocketStream;

use crate::net::Wire;

mod compress;
mod fingerprints;
mod options;
mod service;
mod session;
mod verdict;
mod workers;

use compress::*;
pub use fingerprints::*;
pub use options::*;
pub use service::*;
pub use session::*;
pub use verdict::*;
use workers::*;

pub const SERVER: &str = "wss://api.viruskov.com/ws";
pub const DEFAULT_LIMIT_MB: u32 = 15;
pub const MAX_LIMIT_MB: u32 = 100;
const PROTOCOL: u64 = 3;
const CLIENT: &str = "MultronDownloadManager";
const MAX_MESSAGE: usize = 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const STOP_POLL: Duration = Duration::from_millis(150);
const MAX_CHECKS_PER_MESSAGE: usize = 50;
const MAX_PIPELINE: usize = 8;
const DEFAULT_CHECKS_PER_SECOND: f64 = 500.0;
const MAX_ATTEMPTS: u32 = 3;
pub const DEFAULT_CONNECTIONS: u32 = 4;
pub const MAX_CONNECTIONS: usize = 8;
const STOPPED: &str = "the scan was stopped";
const TIMED_OUT: &str = "the cloud server did not answer in time";
const STILL_ANALYZING: &str =
    "Multron Cloud is still analyzing this file for another scan; scan it again later";
const PINGS: u8 = 3;
const PING_TIMEOUT: Duration = Duration::from_secs(2);

pub const MAX_READERS: usize = 8;
const READ_BUFFER: usize = 1024 * 1024;
const LARGE_FILE: u64 = 64 * 1024 * 1024;
const NOT_UPLOADED: &str = "unknown to the cloud and not uploaded, as chosen in the settings";

static CONNECTIONS: Semaphore = Semaphore::const_new(MAX_CONNECTIONS);
static READING: Semaphore = Semaphore::const_new(MAX_READERS);
static NEXT_ID: AtomicU64 = AtomicU64::new(0);
static NEXT_UPLOAD: Mutex<Option<Instant>> = Mutex::new(None);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stage {
    Unpacking { done: usize, total: usize },
    Hashing { done: usize, total: usize },
    Checking { count: usize },
    Waiting { count: usize },
    Uploading { sent: u64, total: u64 },
    Analyzing,
    Reconnecting,
}

pub async fn scan(
    files: &[PathBuf],
    limit_mb: u32,
    options: &Options,
    stop: &AtomicBool,
    on_stage: impl FnMut(usize, Stage) + Send,
    on_file: impl FnMut(usize, &FileVerdict) + Send,
) -> Summary {
    let verdicts = run_scan(
        &server(),
        files,
        limit_mb,
        options,
        stop,
        &Tuning::default(),
        on_stage,
        on_file,
    )
    .await;
    summarize(&verdicts, limit_mb)
}

#[allow(clippy::too_many_arguments)]
async fn run_scan(
    server: &str,
    files: &[PathBuf],
    limit_mb: u32,
    options: &Options,
    stop: &AtomicBool,
    tune: &Tuning,
    on_stage: impl FnMut(usize, Stage) + Send,
    on_file: impl FnMut(usize, &FileVerdict) + Send,
) -> Vec<(PathBuf, FileVerdict)> {
    let sh = Shared {
        server,
        files,
        limit: u64::from(limit_mb.clamp(1, MAX_LIMIT_MB)) * 1024 * 1024,
        options,
        stop,
        tune,
        on_stage: Mutex::new(Box::new(on_stage)),
        on_file: Mutex::new(Box::new(on_file)),
        results: Mutex::new(Vec::new()),
        queue: Mutex::new(Vec::new()),
        checking: AtomicBool::new(true),
        wake: Notify::new(),
        unreachable: Mutex::new(None),
        gave_up: Mutex::new(None),
        hashes: Mutex::new(HashMap::new()),
    };
    {
        let mut workers: FuturesUnordered<Pin<Box<dyn Future<Output = ()> + Send + '_>>> =
            FuturesUnordered::new();
        workers.push(Box::pin(checker(&sh)));
        let mut extras = 0;
        while !workers.is_empty() {
            tokio::select! {
                _ = workers.next() => {}
                _ = sh.wake.notified() => {}
                _ = tokio::time::sleep(Duration::from_millis(100)) => {}
            }
            let queued = sh.queued();
            let busy = sh.checking.load(Ordering::Relaxed);
            if extras + 1 < options.connections.clamp(1, MAX_CONNECTIONS)
                && (queued > extras + 1 || (busy && queued > extras))
                && !stopped(stop)
            {
                if let Ok(permit) = CONNECTIONS.try_acquire() {
                    workers.push(Box::pin(uploader(&sh, None, Some(permit))));
                    extras += 1;
                }
            }
        }
    }
    if let Some(c) = options.cache.clone() {
        let _ = tokio::task::spawn_blocking(move || save_fingerprints(&c)).await;
    }
    let mut results = sh.results.into_inner().unwrap_or_default();
    results.sort_by_key(|(index, _)| *index);
    results
        .into_iter()
        .map(|(index, v)| (options.shown(&files[index]), v))
        .collect()
}

#[cfg(test)]
mod tests;
