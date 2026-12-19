pub mod limiter;

use std::fs::{File, OpenOptions};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use futures_util::StreamExt;
use parking_lot::Mutex;
use reqwest::header::{
    HeaderMap, CONTENT_DISPOSITION, CONTENT_RANGE, CONTENT_TYPE, ETAG, IF_RANGE, LAST_MODIFIED,
    RANGE,
};
use reqwest::{Client, StatusCode};
use tokio::io::AsyncWriteExt;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::model::SegmentState;
use crate::util;
use limiter::Limiter;

const MIN_SPLIT: u64 = 256 * 1024;
const MIN_STEAL: u64 = 64 * 1024;
const RATE_AFTER: f64 = 1.0;
const MIN_GAIN_SECS: f64 = 0.5;
const STALL_AFTER: Duration = Duration::from_secs(3);
const ALL_QUIET: Duration = Duration::from_secs(8);
const RECONNECT_QUIET: Duration = Duration::from_secs(10);
const QUIET_FLOOR: u32 = crate::settings::DEFAULT_THREADS;
const MIN_INITIAL_SEGMENT: u64 = 1024 * 1024;
const FLUSH_AT: usize = 1024 * 1024;
const SLOW_AFTER: f64 = 6.0;
const SLOW_SHARE: f64 = 0.3;
const SLOW_MIN_LEFT: u64 = 4 * 1024 * 1024;
const SLOW_CHECK_EVERY: Duration = Duration::from_secs(2);
const GROW_WINDOW: Duration = Duration::from_millis(1000);
const GROW_SETTLE: Duration = Duration::from_millis(500);
const GROW_WARMUP: u32 = 2;
const GROW_SHARE: f64 = 0.5;
const GROW_MIN_GAIN: f64 = 1.1;
const GROW_DOUBLE_BELOW: u32 = 32;
const GROW_REST: Duration = Duration::from_secs(12);
const GROW_TRIES: u32 = 3;
const KEEP_TRYING_AFTER: u64 = 4 * 1024 * 1024;
const GROW_MIN_LEFT: u64 = 32 * 1024 * 1024;
pub const GROW_CAP: u32 = 64;
pub const FAST_START: u32 = 16;

pub static REPLACE_SLOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub struct SpreadResolver {
    turn: std::sync::atomic::AtomicUsize,
    spread: bool,
    servers: Arc<Vec<std::net::IpAddr>>,
}

impl Default for SpreadResolver {
    fn default() -> Self {
        Self::new(true, Vec::new())
    }
}

impl SpreadResolver {
    pub fn new(spread: bool, servers: Vec<std::net::IpAddr>) -> Self {
        Self {
            turn: std::sync::atomic::AtomicUsize::new(0),
            spread,
            servers: Arc::new(servers),
        }
    }
}

impl reqwest::dns::Resolve for SpreadResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let turn = self.turn.fetch_add(1, Ordering::Relaxed);
        let host = name.as_str().to_string();
        let spread_on = self.spread;
        let servers = self.servers.clone();
        Box::pin(async move {
            let mut addrs = crate::net::lookup(&host, &servers)
                .await
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?;
            if spread_on {
                spread(&mut addrs, turn);
            }
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

fn spread(addrs: &mut [std::net::SocketAddr], turn: usize) {
    let Some(first) = addrs.first().map(|a| a.is_ipv4()) else {
        return;
    };
    let same = addrs.iter().take_while(|a| a.is_ipv4() == first).count();
    if same > 1 {
        addrs[..same].rotate_left(turn % same);
    }
}

#[derive(Clone, Copy, Debug)]
struct Seg {
    start: u64,
    end: u64,
    pos: u64,
    written: u64,
    busy: bool,
    since: Option<(Instant, u64)>,
}

fn seg_rate(s: &Seg, now: Instant, after: f64) -> Option<f64> {
    let (at, from) = s.since?;
    let secs = now.duration_since(at).as_secs_f64();
    (secs >= after).then(|| s.pos.saturating_sub(from) as f64 / secs)
}

fn split_plan(segs: &[Seg], now: Instant, thief: Option<f64>) -> Option<(usize, u64)> {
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
    segs: Mutex<Vec<Seg>>,
    total: AtomicU64,
    pub received: AtomicU64,
    single_pos: AtomicU64,
    pub connections: AtomicU32,
    pub target: AtomicU32,
    retire: AtomicU32,
    ceiling: AtomicU32,
    working: AtomicU32,
    proven: AtomicU32,
    held: std::sync::atomic::AtomicBool,
    app_agent: std::sync::atomic::AtomicBool,
}

impl Progress {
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
            held: std::sync::atomic::AtomicBool::new(false),
            app_agent: std::sync::atomic::AtomicBool::new(false),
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

    fn ease_off(&self, running: u32) -> Option<u32> {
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

    fn give_way(&self) -> bool {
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

    fn started_working(&self) {
        let now = self.working.fetch_add(1, Ordering::Relaxed) + 1;
        self.proven.fetch_max(now, Ordering::Relaxed);
    }

    fn stopped_working(&self) {
        self.working.fetch_sub(1, Ordering::Relaxed);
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

    fn init_segments(&self, total: u64) {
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

    fn is_complete(&self) -> bool {
        self.segs
            .lock()
            .iter()
            .all(|s| s.written >= s.end && s.pos >= s.end)
    }

    fn has_work(&self) -> bool {
        let segs = self.segs.lock();
        segs.iter().any(|s| !s.busy && s.pos < s.end)
            || split_plan(&segs, Instant::now(), None).is_some()
    }

    fn claim(&self, speed: Option<f64>) -> Option<usize> {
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

    fn release(&self, idx: usize) -> Option<f64> {
        let mut segs = self.segs.lock();
        let s = &mut segs[idx];
        let speed = seg_rate(s, Instant::now(), MIN_GAIN_SECS);
        s.busy = false;
        s.since = None;
        s.pos = s.written;
        speed
    }

    fn lagging(&self, idx: usize) -> bool {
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

    fn should_retire(&self) -> bool {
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

#[derive(Debug, Clone)]
pub struct ProbeResult {
    pub final_url: String,
    pub total: Option<u64>,
    pub resumable: bool,
    pub filename: Option<String>,
    pub content_type: Option<String>,
    pub validator: Option<String>,
}

fn validator(headers: &HeaderMap) -> Option<String> {
    let get = |name| {
        headers
            .get(name)
            .and_then(|v: &reqwest::header::HeaderValue| v.to_str().ok())
            .map(str::trim)
            .filter(|v| !v.is_empty())
    };
    get(ETAG)
        .filter(|e| !e.starts_with("W/"))
        .or_else(|| get(LAST_MODIFIED))
        .map(str::to_string)
}

const HOLD_FOR: Duration = Duration::from_secs(300);
const HOLD_AT_MOST: usize = 4;

struct Held {
    urls: [String; 2],
    at: Instant,
    alive: Arc<std::sync::atomic::AtomicBool>,
    info: ProbeResult,
    resp: reqwest::Response,
}

impl Held {
    fn usable(&self) -> bool {
        self.at.elapsed() < HOLD_FOR && self.alive.load(Ordering::Relaxed)
    }
}

struct Alive(Arc<std::sync::atomic::AtomicBool>);

impl Drop for Alive {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

static HELD: Mutex<Vec<Held>> = Mutex::new(Vec::new());

fn hold(url: &str, info: &ProbeResult, resp: reqwest::Response) {
    let Ok(rt) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let guard = Alive(alive.clone());
    rt.spawn(async move {
        let _guard = guard;
        tokio::time::sleep(HOLD_FOR + Duration::from_secs(1)).await;
        HELD.lock().retain(Held::usable);
    });
    let mut held = HELD.lock();
    held.retain(Held::usable);
    if held.len() >= HOLD_AT_MOST {
        held.remove(0);
    }
    held.push(Held {
        urls: [url.to_string(), info.final_url.clone()],
        at: Instant::now(),
        alive,
        info: info.clone(),
        resp,
    });
}

fn held_info(url: &str) -> Option<ProbeResult> {
    let mut held = HELD.lock();
    held.retain(Held::usable);
    held.iter()
        .find(|h| h.urls.iter().any(|u| u == url))
        .map(|h| h.info.clone())
}

fn take_held(url: &str) -> Option<reqwest::Response> {
    let mut held = HELD.lock();
    held.retain(Held::usable);
    let i = held.iter().position(|h| h.urls.iter().any(|u| u == url))?;
    Some(held.remove(i).resp)
}

pub async fn probe(client: &Client, url: &str, headers: &HeaderMap) -> Result<ProbeResult> {
    if let Some(info) = held_info(url) {
        return Ok(info);
    }
    let resp = client
        .get(url)
        .headers(headers.clone())
        .header(RANGE, "bytes=0-")
        .send()
        .await
        .with_context(|| format!("could not connect to {url}"))?;
    let status = resp.status();
    if !status.is_success() {
        if let Some(wait) = host_wait(status, resp.headers()) {
            bail!("server answered HTTP {status}; the site asks to wait {wait} s");
        }
        bail!("server answered HTTP {status}");
    }
    let final_url = resp.url().to_string();
    let validator = validator(resp.headers());
    let content_type = resp
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(';').next().unwrap_or(s).trim().to_string());
    let mut filename = resp
        .headers()
        .get(CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .and_then(util::filename_from_disposition)
        .or_else(|| util::filename_from_url(&final_url))
        .or_else(|| util::filename_from_url(url));

    let (total, resumable) = if status == StatusCode::PARTIAL_CONTENT {
        let total = resp
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit('/').next())
            .and_then(|v| v.trim().parse::<u64>().ok());
        (total, total.is_some())
    } else {
        (resp.content_length().filter(|l| *l > 0), false)
    };

    if let (Some(name), Some(ct)) = (filename.as_mut(), content_type.as_deref()) {
        if util::extension(name).is_empty() {
            if let Some(ext) = mime_guess::get_mime_extensions_str(ct).and_then(|e| e.first()) {
                name.push('.');
                name.push_str(ext);
            }
        }
    }
    let info = ProbeResult {
        final_url,
        total,
        resumable,
        filename,
        content_type,
        validator,
    };
    if !info
        .content_type
        .as_deref()
        .is_some_and(|c| c.starts_with("text/html"))
    {
        hold(url, &info, resp);
    }
    Ok(info)
}

pub trait ChunkTransform: Send + Sync {
    fn apply(&self, data: &mut [u8], offset: u64);
}

pub const APP_USER_AGENT: &str = concat!(
    "Multron-Download-Manager/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/Multron-Community/Multron-Download-Manager)"
);

fn is_page(p: &ProbeResult) -> bool {
    p.content_type
        .as_deref()
        .is_some_and(|c| c.starts_with("text/html"))
}

fn names_a_file(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else {
        return false;
    };
    let name = u
        .path_segments()
        .and_then(|mut s| s.next_back())
        .unwrap_or("");
    let ext = util::extension(name);
    !ext.is_empty()
        && !matches!(
            ext.as_str(),
            "html" | "htm" | "xhtml" | "shtml" | "php" | "asp" | "aspx" | "jsp" | "cgi" | "pl"
        )
}

pub async fn probe_with_fallback(
    client: &Client,
    url: &str,
    headers: &mut HeaderMap,
) -> Result<ProbeResult> {
    let first = probe(client, url, headers).await;
    let retry = match &first {
        Ok(p) => is_page(p) && names_a_file(url),
        Err(_) => true,
    };
    let already = headers
        .get(reqwest::header::USER_AGENT)
        .is_some_and(|v| v == APP_USER_AGENT);
    if !retry || already {
        return first;
    }
    let mut alt = headers.clone();
    alt.insert(
        reqwest::header::USER_AGENT,
        reqwest::header::HeaderValue::from_static(APP_USER_AGENT),
    );
    match probe(client, url, &alt).await {
        Ok(p) if first.is_err() || !is_page(&p) => {
            tracing::info!("{url} only gives the file to non-browser User-Agents");
            *headers = alt;
            Ok(p)
        }
        _ => first,
    }
}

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

fn app_headers(headers: &HeaderMap) -> Option<HeaderMap> {
    if headers
        .get(reqwest::header::USER_AGENT)
        .is_some_and(|v| v == APP_USER_AGENT)
    {
        return None;
    }
    let mut alt = headers.clone();
    alt.insert(
        reqwest::header::USER_AGENT,
        reqwest::header::HeaderValue::from_static(APP_USER_AGENT),
    );
    Some(alt)
}

fn turned_away(status: StatusCode) -> bool {
    status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::FORBIDDEN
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

async fn run_single(job: Arc<Job>) -> Result<bool> {
    let mut attempt = 0;
    loop {
        match single_attempt(&job).await {
            Ok(done) => return Ok(done),
            Err(e) if attempt < job.retries && !job.cancel.is_cancelled() => {
                attempt += 1;
                tracing::warn!("single-stream download failed (attempt {attempt}): {e:#}");
                let backoff = Duration::from_millis(500 * 2u64.pow(attempt.min(5)));
                tokio::select! {
                    _ = job.cancel.cancelled() => return Ok(false),
                    _ = tokio::time::sleep(backoff) => {}
                }
            }
            Err(e) => return Err(e),
        }
    }
}

async fn single_attempt(job: &Job) -> Result<bool> {
    job.progress.single_pos.store(0, Ordering::Relaxed);
    let resp = match take_held(&job.url) {
        Some(resp) => resp,
        None => tokio::select! {
            _ = job.cancel.cancelled() => return Ok(false),
            r = job.client.get(&job.url).headers(job.headers_now()).send() => r?,
        },
    };
    let Some(resp) = job.as_the_app(resp, None, &job.cancel).await else {
        return Ok(false);
    };
    let resp = resp.error_for_status()?;
    if let (Some(total), Some(len)) = (job.progress.total(), resp.content_length()) {
        let text = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|c| c.starts_with("text/"));
        if text && len < total && len <= 4096 {
            let message = resp.text().await.unwrap_or_default();
            let message: String = message.split_whitespace().collect::<Vec<_>>().join(" ");
            bail!(
                "the server sent a short message instead of the file: \"{}\". Links that work only once must be opened from Multron Download Manager or sent by the browser extension before the browser opens them",
                message.chars().take(300).collect::<String>()
            );
        }
    }
    if job.progress.total().is_none() {
        if let Some(len) = resp.content_length() {
            job.progress.total.store(len, Ordering::Relaxed);
        }
    }
    let file = tokio::fs::File::create(&job.part)
        .await
        .with_context(|| format!("could not create {}", job.part.display()))?;
    let mut writer = tokio::io::BufWriter::with_capacity(FLUSH_AT, file);
    let mut stream = resp.bytes_stream();
    job.progress.connections.store(1, Ordering::Relaxed);
    loop {
        let next = tokio::select! {
            _ = job.cancel.cancelled() => {
                writer.flush().await?;
                return Ok(false);
            }
            n = stream.next() => n,
        };
        let Some(chunk) = next else { break };
        let chunk = chunk.context("connection interrupted")?;
        job.throttle(chunk.len()).await;
        if let Some(t) = &job.transform {
            let mut data = chunk.to_vec();
            t.apply(&mut data, job.progress.single_pos.load(Ordering::Relaxed));
            writer.write_all(&data).await?;
        } else {
            writer.write_all(&chunk).await?;
        }
        job.progress
            .single_pos
            .fetch_add(chunk.len() as u64, Ordering::Relaxed);
        job.progress
            .received
            .fetch_add(chunk.len() as u64, Ordering::Relaxed);
    }
    writer.flush().await?;
    writer.into_inner().sync_all().await?;
    let got = job.progress.single_pos.load(Ordering::Relaxed);
    if let Some(total) = job.progress.total() {
        if got < total {
            bail!("connection closed after {got} of {total} bytes");
        }
    }
    Ok(true)
}

struct Grower {
    at: Instant,
    from: u64,
    windows: u32,
    step: Option<(f64, u32, u32, u32)>,
    settle: Option<Instant>,
    rest: Option<Instant>,
    misses: u32,
}

pub fn fast_start(threads: u32, left: Option<u64>, min_size: u64) -> u32 {
    if threads > 1 && left.is_some_and(|l| l >= min_size) {
        threads.max(FAST_START)
    } else {
        threads
    }
}

fn grow_step(target: u32) -> u32 {
    if target < GROW_DOUBLE_BELOW {
        target.max(2)
    } else {
        (target / 2).max(2)
    }
}

fn grow_needed(was: u32, raised: u32) -> f64 {
    let added = raised.saturating_sub(was) as f64 / was.max(1) as f64;
    (1.0 + GROW_SHARE * added).max(GROW_MIN_GAIN)
}

impl Grower {
    fn new(received: u64) -> Self {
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

    fn tick(&mut self, job: &Job, running: u32, failures: u32) {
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

async fn run_segmented(job: Arc<Job>, total: u64) -> Result<bool> {
    let part = job.part.clone();
    let file = tokio::task::spawn_blocking(move || -> std::io::Result<File> {
        let f = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&part)?;
        if f.metadata()?.len() != total {
            preallocate(&f, total)?;
        }
        Ok(f)
    })
    .await?
    .with_context(|| format!("could not open {}", job.part.display()))?;
    let file = Arc::new(file);
    job.progress.init_segments(total);

    let workers_cancel = job.cancel.child_token();
    let mut set: JoinSet<Result<()>> = JoinSet::new();
    let mut failures = 0u32;
    let mut gave_up = 0u32;
    let mut failed_at = 0u64;
    let mut last_error: Option<anyhow::Error> = None;
    let mut tick = tokio::time::interval(Duration::from_millis(200));
    let mut grower = Grower::new(job.progress.received.load(Ordering::Relaxed));
    let mut moved_at = (
        Instant::now(),
        job.progress.received.load(Ordering::Relaxed),
    );

    loop {
        let received = job.progress.received.load(Ordering::Relaxed);
        if received != moved_at.1 {
            moved_at = (Instant::now(), received);
        } else if moved_at.0.elapsed() >= ALL_QUIET {
            moved_at.0 = Instant::now();
            if let Some(next) = job.progress.ease_off(set.len() as u32) {
                tracing::warn!(
                    "no data from any of {} connections for {} s; going on with {next}",
                    set.len(),
                    ALL_QUIET.as_secs()
                );
            }
        }
        let target = job.progress.target.load(Ordering::Relaxed).max(1);
        let fail_limit = (target * 2).max(4);
        let mut spawned = 0;
        while (set.len() as u32) < target
            && spawned < target
            && failures < fail_limit
            && job.progress.has_work()
        {
            set.spawn(worker(job.clone(), file.clone(), workers_cancel.clone()));
            spawned += 1;
        }
        let running = set.len() as u32;
        if running > target && job.progress.retire.load(Ordering::Relaxed) == 0 {
            job.progress
                .retire
                .store(running - target, Ordering::Relaxed);
        }
        job.progress.connections.store(running, Ordering::Relaxed);
        grower.tick(&job, running, gave_up);

        if set.is_empty() {
            if job.progress.is_complete() {
                break;
            }
            if job.cancel.is_cancelled() {
                return Ok(false);
            }
            return Err(last_error.unwrap_or_else(|| anyhow!("download stalled")));
        }

        tokio::select! {
            _ = job.cancel.cancelled() => {
                while set.join_next().await.is_some() {}
                let f = file.clone();
                let _ = tokio::task::spawn_blocking(move || f.sync_data()).await;
                return Ok(false);
            }
            Some(res) = set.join_next() => {
                match res {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) if e.is::<DiskError>() || e.is::<RangeIgnored>() => {
                        workers_cancel.cancel();
                        while set.join_next().await.is_some() {}
                        return Err(e);
                    }
                    Ok(Err(e)) if e.is::<Spent>() => {
                        tracing::debug!("{e:#}");
                        failures += 1;
                        last_error = Some(e);
                    }
                    Ok(Err(e)) => {
                        tracing::warn!("connection gave up: {e:#}");
                        let received = job.progress.received.load(Ordering::Relaxed);
                        if received >= failed_at + KEEP_TRYING_AFTER {
                            failures = 0;
                        }
                        failed_at = received;
                        failures += 1;
                        gave_up += 1;
                        last_error = Some(e);
                    }
                    Err(join) => {
                        failures += 1;
                        gave_up += 1;
                        last_error = Some(anyhow!("worker crashed: {join}"));
                    }
                }
            }
            _ = tick.tick() => {}
        }
    }

    workers_cancel.cancel();
    let f = file.clone();
    tokio::task::spawn_blocking(move || f.sync_all()).await??;
    Ok(true)
}

enum SegEnd {
    Done,
    More,
    Cancelled,
    Retired,
}

struct Working<'a>(&'a Progress, bool);

impl Drop for Working<'_> {
    fn drop(&mut self) {
        if self.1 {
            self.0.stopped_working();
        }
    }
}

async fn worker(job: Arc<Job>, file: Arc<File>, cancel: CancellationToken) -> Result<()> {
    let mut errors = 0u32;
    let mut speed = None;
    let mut worked = Working(&job.progress, false);
    loop {
        if cancel.is_cancelled() {
            return Ok(());
        }
        let Some(idx) = job.progress.claim(speed) else {
            return Ok(());
        };
        let started_at = job.progress.segs.lock()[idx].pos;
        let outcome = loop {
            let outcome = fetch_segment(&job, &file, idx, &cancel).await;
            if matches!(outcome, Ok(SegEnd::More)) && !cancel.is_cancelled() {
                continue;
            }
            break outcome;
        };
        let moved = job.progress.segs.lock()[idx].pos.saturating_sub(started_at);
        speed = job.progress.release(idx).or(speed);
        if moved > 0 && !worked.1 {
            worked.1 = true;
            job.progress.started_working();
        }
        match outcome {
            Ok(SegEnd::Done) | Ok(SegEnd::More) => errors = 0,
            Ok(SegEnd::Cancelled) | Ok(SegEnd::Retired) => return Ok(()),
            Err(e) if e.is::<Refused>() && !worked.1 && job.progress.give_way() => {
                tracing::debug!("the site refused one more connection: {e:#}");
                return Ok(());
            }
            Err(e) if e.is::<DiskError>() => return Err(e),
            Err(e) if e.is::<Spent>() => {
                job.progress.give_way();
                return Err(e);
            }
            Err(e) if e.is::<RangeIgnored>() && job.window.is_none() => return Err(e),
            Err(e) => {
                if moved >= MIN_SPLIT {
                    errors = 0;
                }
                errors += 1;
                if errors > job.retries {
                    return Err(e);
                }
                tracing::debug!("segment error (retry {errors}): {e:#}");
                let backoff = Duration::from_millis(400 * 2u64.pow(errors.min(5)));
                tokio::select! {
                    _ = cancel.cancelled() => return Ok(()),
                    _ = tokio::time::sleep(backoff) => {}
                }
            }
        }
    }
}

struct SegWriter<'a> {
    job: &'a Job,
    file: &'a File,
    idx: usize,
    buf: Vec<u8>,
    offset: u64,
}

impl SegWriter<'_> {
    fn flush(&mut self) -> std::io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        tokio::task::block_in_place(|| util::write_all_at(self.file, &self.buf, self.offset))?;
        self.offset += self.buf.len() as u64;
        self.buf.clear();
        self.job.progress.segs.lock()[self.idx].written = self.offset;
        Ok(())
    }
}

async fn fetch_segment(
    job: &Job,
    file: &File,
    idx: usize,
    cancel: &CancellationToken,
) -> Result<SegEnd> {
    let (start, end) = {
        let segs = job.progress.segs.lock();
        (segs[idx].pos, segs[idx].end)
    };
    if start >= end {
        return Ok(SegEnd::Done);
    }
    let request_end = job
        .max_request
        .map_or(end, |m| end.min(start + m.max(MIN_STEAL)));
    let (base, remote_total) = match job.window {
        Some((base, size)) => (base, Some(size)),
        None => (0, job.progress.total()),
    };
    let held = if start == 0 && job.window.is_none() {
        take_held(&job.url).filter(|r| {
            r.status() == StatusCode::PARTIAL_CONTENT
                && r.headers()
                    .get(CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(parse_content_range)
                    .is_some_and(|(s, _, t)| s == 0 && t == remote_total)
        })
    } else {
        None
    };
    let held_stream = held.is_some();
    let resp = match held {
        Some(resp) => {
            job.progress.held.store(true, Ordering::Relaxed);
            resp
        }
        None => {
            let range = format!("bytes={}-{}", base + start, base + request_end - 1);
            let mut request = job
                .client
                .get(&job.url)
                .headers(job.headers_now())
                .header(RANGE, range.as_str());
            if let Some(v) = &job.if_range {
                request = request.header(IF_RANGE, v.as_str());
            }
            let request = request.send();
            tokio::pin!(request);
            let asked_at = Instant::now();
            let others_then = job.progress.received.load(Ordering::Relaxed);
            let resp = loop {
                tokio::select! {
                    _ = cancel.cancelled() => return Ok(SegEnd::Cancelled),
                    r = &mut request => break r?,
                    _ = tokio::time::sleep(STALL_AFTER) => {
                        if job.progress.should_retire() {
                            return Ok(SegEnd::Retired);
                        }
                        if asked_at.elapsed() >= RECONNECT_QUIET
                            && job.progress.received.load(Ordering::Relaxed) == others_then
                        {
                            bail!("the server did not answer; reconnecting");
                        }
                    }
                }
            };
            match job.as_the_app(resp, Some(range), cancel).await {
                Some(resp) => resp,
                None => return Ok(SegEnd::Cancelled),
            }
        }
    };
    let status = resp.status();
    let others_work = job.progress.held.load(Ordering::Relaxed)
        || job.progress.received.load(Ordering::Relaxed) > 0;
    let whole_file = status == StatusCode::OK
        && remote_total.is_some()
        && resp.content_length() == remote_total
        && !resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|c| c.starts_with("text/"));
    if status != StatusCode::PARTIAL_CONTENT
        && others_work
        && !whole_file
        && host_wait(status, resp.headers()).is_none()
    {
        return Err(Spent(status).into());
    }
    if status != StatusCode::PARTIAL_CONTENT {
        if status.is_success() {
            if job
                .if_range
                .as_deref()
                .is_some_and(|v| validator(resp.headers()).as_deref() != Some(v))
            {
                bail!("the file changed on the server; restart the download");
            }
            return Err(RangeIgnored(status).into());
        }
        if let Some(wait) = host_wait(status, resp.headers()) {
            return Err(Refused(format!("HTTP {status}; the site asks to wait {wait} s")).into());
        }
        bail!("HTTP {status}");
    }
    let served = resp
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_content_range);
    match (served, remote_total) {
        (Some((s, _, _)), _) if s != base + start => {
            bail!("server sent bytes from {s} instead of {}", base + start)
        }
        (Some((_, _, Some(t))), Some(total)) if t != total => {
            bail!("the file size changed on the server ({total} → {t} bytes)")
        }
        _ => {}
    }

    let stream_end = served.map_or(base + request_end, |(_, e, _)| e + 1) - base;
    let mut writer = SegWriter {
        job,
        file,
        idx,
        buf: Vec::with_capacity(FLUSH_AT + 64 * 1024),
        offset: start,
    };
    let mut stream = resp.bytes_stream();
    let replace_slow =
        REPLACE_SLOW.load(Ordering::Relaxed) && !job.limiters.iter().any(|l| l.limited());
    let mut slow_check = Instant::now();
    let result: Result<SegEnd> = async {
        let mut quiet_since = Instant::now();
        let mut last_data = Instant::now();
        let mut others = job.progress.received.load(Ordering::Relaxed);
        loop {
            let item = tokio::select! {
                biased;
                _ = cancel.cancelled() => return Ok(SegEnd::Cancelled),
                i = stream.next() => i,
                _ = tokio::time::sleep_until((quiet_since + STALL_AFTER).into()) => {
                    let now = job.progress.received.load(Ordering::Relaxed);
                    if now > others {
                        bail!("connection stalled while the others kept downloading");
                    }
                    if !held_stream && job.progress.should_retire() {
                        return Ok(SegEnd::Retired);
                    }
                    if last_data.elapsed() >= RECONNECT_QUIET {
                        bail!("the server stopped sending; reconnecting");
                    }
                    quiet_since = Instant::now();
                    continue;
                }
            };
            let Some(chunk) = item else {
                let segs = job.progress.segs.lock();
                if segs[idx].pos >= segs[idx].end {
                    return Ok(SegEnd::Done);
                }
                if segs[idx].pos >= request_end {
                    return Ok(SegEnd::More);
                }
                bail!("connection closed early");
            };
            let chunk = chunk.context("connection interrupted")?;
            job.throttle(chunk.len()).await;
            let (take, chunk_offset, reached_end) = {
                let mut segs = job.progress.segs.lock();
                while segs[idx].end.saturating_sub(segs[idx].pos) <= chunk.len() as u64
                    && stream_end > segs[idx].end
                {
                    let end = segs[idx].end;
                    let Some(j) = segs.iter().position(|s| {
                        s.start == end
                            && s.end > s.start
                            && s.end <= stream_end
                            && s.pos == s.start
                            && s.written == s.start
                    }) else {
                        break;
                    };
                    let next_end = segs[j].end;
                    segs[j].end = segs[j].start;
                    segs[idx].end = next_end;
                }
                let seg = &mut segs[idx];
                let take = (chunk.len() as u64).min(seg.end.saturating_sub(seg.pos)) as usize;
                let offset = seg.pos;
                seg.pos += take as u64;
                (take, offset, seg.pos >= seg.end)
            };
            let appended_at = writer.buf.len();
            writer.buf.extend_from_slice(&chunk[..take]);
            if let Some(t) = &job.transform {
                t.apply(&mut writer.buf[appended_at..], chunk_offset);
            }
            others = job
                .progress
                .received
                .fetch_add(take as u64, Ordering::Relaxed)
                + take as u64;
            quiet_since = Instant::now();
            last_data = quiet_since;
            if writer.buf.len() >= FLUSH_AT || reached_end {
                writer.flush().map_err(DiskError)?;
            }
            if reached_end {
                return Ok(SegEnd::Done);
            }
            if !held_stream && job.progress.should_retire() {
                return Ok(SegEnd::Retired);
            }
            if !held_stream && replace_slow && slow_check.elapsed() >= SLOW_CHECK_EVERY {
                slow_check = Instant::now();
                if job.progress.lagging(idx) {
                    tracing::debug!(
                        "connection {idx} is much slower than the others; reconnecting it"
                    );
                    return Ok(SegEnd::More);
                }
            }
        }
    }
    .await;
    writer.flush().map_err(DiskError)?;
    result
}

pub const MAX_HOST_WAIT: u64 = 900;

#[derive(Debug)]
struct Refused(String);

#[derive(Debug)]
struct Spent(StatusCode);

impl std::fmt::Display for Spent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the server answered HTTP {} to one more connection; the link may work only once, so open it again on the site and download it from there",
            self.0
        )
    }
}

impl std::error::Error for Spent {}

#[derive(Debug)]
struct RangeIgnored(StatusCode);

impl std::fmt::Display for RangeIgnored {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "server ignored the range request (HTTP {})", self.0)
    }
}

impl std::error::Error for RangeIgnored {}

#[derive(Debug)]
pub struct DiskError(pub std::io::Error);

impl std::fmt::Display for DiskError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.0.kind() == std::io::ErrorKind::StorageFull {
            f.write_str("the drive is full; free some space and resume the download")
        } else {
            write!(f, "could not write the file: {}", self.0)
        }
    }
}

impl std::error::Error for DiskError {}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

fn host_wait(status: StatusCode, headers: &HeaderMap) -> Option<u64> {
    if status != StatusCode::TOO_MANY_REQUESTS && status != StatusCode::SERVICE_UNAVAILABLE {
        return None;
    }
    let asked = headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    Some(asked.unwrap_or(30).clamp(1, MAX_HOST_WAIT))
}

fn parse_content_range(v: &str) -> Option<(u64, u64, Option<u64>)> {
    let rest = v.trim().strip_prefix("bytes")?.trim_start();
    let (range, total) = rest.split_once('/')?;
    let (a, b) = range.trim().split_once('-')?;
    let total = match total.trim() {
        "*" => None,
        t => Some(t.parse().ok()?),
    };
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?, total))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn reads_how_long_a_host_asks_to_wait() {
        let mut h = HeaderMap::new();
        assert_eq!(host_wait(StatusCode::NOT_FOUND, &h), None);
        assert_eq!(host_wait(StatusCode::TOO_MANY_REQUESTS, &h), Some(30));
        h.insert(reqwest::header::RETRY_AFTER, "120".parse().unwrap());
        assert_eq!(host_wait(StatusCode::SERVICE_UNAVAILABLE, &h), Some(120));
        h.insert(reqwest::header::RETRY_AFTER, "99999".parse().unwrap());
        assert_eq!(
            host_wait(StatusCode::TOO_MANY_REQUESTS, &h),
            Some(MAX_HOST_WAIT)
        );
    }

    #[test]
    fn parses_content_range() {
        assert_eq!(
            parse_content_range("bytes 100-199/1000"),
            Some((100, 199, Some(1000)))
        );
        assert_eq!(parse_content_range("bytes 0-9/*"), Some((0, 9, None)));
        assert_eq!(parse_content_range("items 0-9/10"), None);
    }

    #[test]
    fn prefers_strong_etags() {
        let mut h = HeaderMap::new();
        h.insert(
            LAST_MODIFIED,
            "Wed, 21 Oct 2015 07:28:00 GMT".parse().unwrap(),
        );
        h.insert(ETAG, "W/\"weak\"".parse().unwrap());
        assert_eq!(
            validator(&h).as_deref(),
            Some("Wed, 21 Oct 2015 07:28:00 GMT")
        );
        h.insert(ETAG, "\"strong\"".parse().unwrap());
        assert_eq!(validator(&h).as_deref(), Some("\"strong\""));
    }

    pub(crate) async fn range_server(data: Arc<Vec<u8>>, etag: &'static str) -> String {
        use axum::http::{HeaderMap as H, StatusCode as S};
        let app = axum::Router::new().route(
            "/file.bin",
            axum::routing::get(move |headers: H| {
                let data = data.clone();
                async move {
                    let total = data.len() as u64;
                    let range = headers
                        .get("range")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.strip_prefix("bytes="))
                        .and_then(|v| v.split_once('-'))
                        .and_then(|(a, b)| {
                            Some((
                                a.parse::<u64>().ok()?,
                                b.parse::<u64>().unwrap_or(total - 1),
                            ))
                        });
                    let if_range_ok = headers
                        .get("if-range")
                        .map(|v| v.to_str().unwrap_or("") == etag)
                        .unwrap_or(true);
                    match range {
                        Some((a, b)) if if_range_ok => {
                            let b = b.min(total - 1);
                            (
                                S::PARTIAL_CONTENT,
                                [
                                    ("content-range", format!("bytes {a}-{b}/{total}")),
                                    ("etag", etag.to_string()),
                                ],
                                data[a as usize..=b as usize].to_vec(),
                            )
                        }
                        _ => (
                            S::OK,
                            [
                                ("content-length", total.to_string()),
                                ("etag", etag.to_string()),
                            ],
                            data.to_vec(),
                        ),
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}/file.bin")
    }

    #[tokio::test]
    async fn probe_hands_its_connection_to_the_first_request() {
        use std::net::SocketAddr;
        let peers = Arc::new(std::sync::Mutex::new(Vec::<SocketAddr>::new()));
        let seen = peers.clone();
        let app = axum::Router::new().route(
            "/file.bin",
            axum::routing::get(
                move |axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<SocketAddr>| {
                    let seen = seen.clone();
                    async move {
                        seen.lock().unwrap().push(peer);
                        let late = futures_util::stream::once(async {
                            tokio::time::sleep(Duration::from_millis(80)).await;
                            Ok::<_, std::io::Error>(bytes::Bytes::from_static(&[7]))
                        });
                        (
                            axum::http::StatusCode::PARTIAL_CONTENT,
                            [("content-range", "bytes 0-0/1000"), ("content-length", "1")],
                            axum::body::Body::from_stream(late),
                        )
                    }
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .unwrap()
        });
        let url = format!("http://{addr}/file.bin");
        let client = Client::builder().http1_only().build().unwrap();
        let probe = probe(&client, &url, &HeaderMap::new()).await.unwrap();
        assert_eq!(probe.total, Some(1000));
        let held = take_held(&url).expect("the probe answer was not kept");
        assert_eq!(held.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(held.bytes().await.unwrap().as_ref(), &[7]);
        assert_eq!(peers.lock().unwrap().len(), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_link_that_works_once_with_ranges_is_downloaded_on_the_first_connection() {
        let data: Arc<Vec<u8>> = Arc::new(
            (0..3 * 1024 * 1024u32)
                .map(|i| (i.wrapping_mul(2654435761) >> 11) as u8)
                .collect(),
        );
        let used = Arc::new(AtomicU32::new(0));
        let (body, count) = (data.clone(), used.clone());
        let app = axum::Router::new().route(
            "/d/token/big.bin",
            axum::routing::get(move |headers: axum::http::HeaderMap| {
                let (body, count) = (body.clone(), count.clone());
                async move {
                    if count.fetch_add(1, Ordering::SeqCst) > 0 {
                        return axum::response::Response::builder()
                            .header("content-type", "text/plain")
                            .body(axum::body::Body::from(
                                "This download link has already been used.",
                            ))
                            .unwrap();
                    }
                    let total = body.len() as u64;
                    let (a, b) = headers
                        .get("range")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.strip_prefix("bytes="))
                        .and_then(|v| v.split_once('-'))
                        .map(|(a, b)| {
                            (
                                a.parse::<u64>().unwrap_or(0),
                                b.parse::<u64>().unwrap_or(total - 1),
                            )
                        })
                        .unwrap_or((0, total - 1));
                    let slow = futures_util::stream::iter(
                        body[a as usize..=b as usize]
                            .chunks(64 * 1024)
                            .map(|c| Ok::<_, std::io::Error>(bytes::Bytes::copy_from_slice(c)))
                            .collect::<Vec<_>>(),
                    )
                    .then(|c| async {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                        c
                    });
                    axum::response::Response::builder()
                        .status(206)
                        .header("content-type", "application/octet-stream")
                        .header("content-range", format!("bytes {a}-{b}/{total}"))
                        .header("content-length", (b - a + 1).to_string())
                        .body(axum::body::Body::from_stream(slow))
                        .unwrap()
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let url = format!("http://{addr}/d/token/big.bin");
        let client = Client::new();
        let first = probe(&client, &url, &HeaderMap::new()).await.unwrap();
        assert!(first.resumable);
        assert_eq!(first.total, Some(data.len() as u64));
        let part =
            std::env::temp_dir().join(format!("mdm-once-ranges-{}.part", std::process::id()));
        let _ = std::fs::remove_file(&part);
        let job = Arc::new(Job {
            client,
            url,
            headers: HeaderMap::new(),
            part: part.clone(),
            resumable: true,
            progress: Progress::new(first.total, &[], 8),
            cancel: CancellationToken::new(),
            limiters: Vec::new(),
            retries: 3,
            transform: None,
            if_range: first.validator.clone(),
            max_request: None,
            window: None,
        });
        assert!(run(job).await.unwrap());
        assert!(
            std::fs::read(&part).unwrap() == *data,
            "the file is not the same"
        );
        let _ = std::fs::remove_file(&part);
    }

    #[derive(Clone, Copy, Debug)]
    enum Serve {
        Normal,
        Capped(u64),
        DropAfter(u64),
        StallFirst,
        RefuseEvery(usize),
        IgnoreRange,
        OnceWhole,
        OnceRanges,
        ChunkedNoLength,
        BrowsersOnce,
    }

    struct Mix(u64);

    impl Mix {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }
    }

    async fn behaving_server(data: Arc<Vec<u8>>, serve: Serve) -> String {
        use axum::response::Response;
        let count = Arc::new(AtomicU32::new(0));
        let app = axum::Router::new().route(
            "/f/file.bin",
            axum::routing::get(move |headers: axum::http::HeaderMap| {
                let (data, count) = (data.clone(), count.clone());
                async move {
                    let n = count.fetch_add(1, Ordering::SeqCst) as usize;
                    let total = data.len() as u64;
                    let used = "This download link has already been used.";
                    let text = |status: u16, body: &'static str| {
                        Response::builder()
                            .status(status)
                            .header("content-type", "text/plain")
                            .body(axum::body::Body::from(body))
                            .unwrap()
                    };
                    match serve {
                        Serve::RefuseEvery(k) if n > 0 && n % k == 0 => {
                            return Response::builder()
                                .status(503)
                                .header("retry-after", "1")
                                .body(axum::body::Body::empty())
                                .unwrap();
                        }
                        Serve::OnceWhole | Serve::OnceRanges if n > 0 => return text(200, used),
                        Serve::BrowsersOnce
                            if n > 0
                                && headers
                                    .get("user-agent")
                                    .and_then(|v| v.to_str().ok())
                                    .is_some_and(|v| v.starts_with("Mozilla/")) =>
                        {
                            return text(429, "Your request does not comply with our robot policy");
                        }
                        _ => {}
                    }
                    let range = headers
                        .get("range")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.strip_prefix("bytes="))
                        .and_then(|v| v.split_once('-'))
                        .and_then(|(a, b)| {
                            Some((
                                a.parse::<u64>().ok()?,
                                b.parse::<u64>().unwrap_or(total - 1).min(total - 1),
                            ))
                        });
                    let whole = matches!(
                        serve,
                        Serve::IgnoreRange | Serve::OnceWhole | Serve::ChunkedNoLength
                    );
                    let (a, b, partial) = match range {
                        Some((a, b)) if !whole && a <= b => (a, b, true),
                        _ => (0, total - 1, false),
                    };
                    let rate = match serve {
                        Serve::Capped(r) => r,
                        _ => 0,
                    };
                    let drop_after = match serve {
                        Serve::DropAfter(d) if n > 0 => Some(d),
                        _ => None,
                    };
                    let stall = matches!(serve, Serve::StallFirst) && n == 1;
                    let step = 32 * 1024u64;
                    let body = futures_util::stream::unfold(a, move |at| {
                        let data = data.clone();
                        async move {
                            if at > b {
                                return None;
                            }
                            if stall && at >= a + step {
                                std::future::pending::<()>().await;
                            }
                            if drop_after.is_some_and(|d| at >= a + d) {
                                return Some((Err(std::io::Error::other("dropped")), b + 1));
                            }
                            let next = (at + step).min(b + 1);
                            if rate > 0 {
                                tokio::time::sleep(Duration::from_secs_f64(
                                    (next - at) as f64 / rate as f64,
                                ))
                                .await;
                            }
                            Some((
                                Ok::<_, std::io::Error>(bytes::Bytes::copy_from_slice(
                                    &data[at as usize..next as usize],
                                )),
                                next,
                            ))
                        }
                    });
                    let mut builder = Response::builder()
                        .status(if partial { 206 } else { 200 })
                        .header("content-type", "application/octet-stream")
                        .header("etag", "\"r1\"");
                    if partial {
                        builder = builder.header("content-range", format!("bytes {a}-{b}/{total}"));
                    }
                    if !matches!(serve, Serve::ChunkedNoLength) {
                        builder = builder.header("content-length", (b - a + 1).to_string());
                    }
                    builder.body(axum::body::Body::from_stream(body)).unwrap()
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}/f/file.bin")
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "long random run; MULTRON_ENGINE_CASES sets how many, MULTRON_ENGINE_SEED repeats one"]
    async fn random_servers_download_correctly() {
        let seed: u64 = std::env::var("MULTRON_ENGINE_SEED")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(1)
            })
            | 1;
        let cases: u64 = std::env::var("MULTRON_ENGINE_CASES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(30);
        println!("engine seed {seed} (MULTRON_ENGINE_SEED={seed} repeats this run), {cases} cases");
        let mut mix = Mix(seed);
        let mut failed = Vec::new();
        for case in 0..cases {
            let size = match mix.below(4) {
                0 => 1 + mix.below(64 * 1024),
                1 => 64 * 1024 + mix.below(2 << 20),
                2 => (2 << 20) + mix.below(12 << 20),
                _ => (12 << 20) + mix.below(20 << 20),
            } as usize;
            let serve = match mix.below(10) {
                0 => Serve::Normal,
                1 => Serve::Capped((1 << 20) + mix.below(8 << 20)),
                2 => Serve::DropAfter(128 * 1024 + mix.below(2 << 20)),
                3 => Serve::StallFirst,
                4 => Serve::RefuseEvery(2 + mix.below(4) as usize),
                5 => Serve::IgnoreRange,
                6 => Serve::OnceWhole,
                7 => Serve::OnceRanges,
                8 => Serve::BrowsersOnce,
                _ => Serve::ChunkedNoLength,
            };
            let threads = 1 + mix.below(16) as u32;
            let grow = if mix.below(2) == 0 { 0 } else { threads * 2 };
            let data: Arc<Vec<u8>> =
                Arc::new((0..size).map(|_| (mix.next() >> 32) as u8).collect());
            let expected = {
                use sha2::Digest;
                hex::encode(sha2::Sha256::digest(data.as_slice()))
            };
            let url = behaving_server(data.clone(), serve).await;
            let what = format!(
                "case {case}: {size} bytes, {serve:?}, {threads} connections, grow to {grow}"
            );
            let client = Client::builder()
                .user_agent(crate::settings::DEFAULT_USER_AGENT)
                .read_timeout(Duration::from_secs(20))
                .build()
                .unwrap();
            let dir = std::env::temp_dir().join(format!("mdm-random-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            let part = dir.join("file.part");
            let outcome = tokio::time::timeout(Duration::from_secs(180), async {
                let p = probe(&client, &url, &HeaderMap::new()).await?;
                let job = Arc::new(Job {
                    client: client.clone(),
                    url: url.clone(),
                    headers: HeaderMap::new(),
                    part: part.clone(),
                    resumable: p.resumable,
                    progress: Progress::new(p.total, &[], threads),
                    cancel: CancellationToken::new(),
                    limiters: Vec::new(),
                    retries: 6,
                    transform: None,
                    if_range: p.validator.clone(),
                    max_request: None,
                    window: None,
                });
                job.progress.allow_growth(grow);
                run(job).await
            })
            .await;
            let verdict = match outcome {
                Err(_) => Some("hung for 180 s".to_string()),
                Ok(Err(e)) => Some(format!("failed: {e:#}")),
                Ok(Ok(false)) => Some("stopped without finishing".to_string()),
                Ok(Ok(true)) if sha256(&part) != expected => Some("wrong bytes".to_string()),
                Ok(Ok(true)) => None,
            };
            let _ = std::fs::remove_dir_all(&dir);
            match verdict {
                Some(v) => {
                    println!("FAIL {what}: {v}");
                    failed.push(format!("{what}: {v}"));
                }
                None => println!("ok   {what}"),
            }
        }
        assert!(
            failed.is_empty(),
            "seed {seed}: {} of {cases} failed:\n{}",
            failed.len(),
            failed.join("\n")
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_server_that_turns_away_browser_connections_is_downloaded_as_the_app() {
        let data: Arc<Vec<u8>> = Arc::new((0..3_000_000u32).map(|i| (i % 253) as u8).collect());
        let url = behaving_server(data.clone(), Serve::BrowsersOnce).await;
        let client = Client::builder()
            .user_agent(crate::settings::DEFAULT_USER_AGENT)
            .build()
            .unwrap();
        let p = probe(&client, &url, &HeaderMap::new()).await.unwrap();
        assert!(p.resumable);
        drop(take_held(&url));
        let part = std::env::temp_dir().join(format!("mdm-agent-{}.part", uuid::Uuid::new_v4()));
        let job = Arc::new(Job {
            client: client.clone(),
            url: url.clone(),
            headers: HeaderMap::new(),
            part: part.clone(),
            resumable: true,
            progress: Progress::new(p.total, &[], 8),
            cancel: CancellationToken::new(),
            limiters: Vec::new(),
            retries: 2,
            transform: None,
            if_range: p.validator.clone(),
            max_request: None,
            window: None,
        });
        let progress = job.progress.clone();
        assert!(run(job).await.unwrap());
        assert_eq!(std::fs::read(&part).unwrap(), *data);
        assert!(progress.app_agent.load(Ordering::Relaxed));
        let _ = std::fs::remove_file(&part);
    }

    fn browser_check_server() -> String {
        let app = axum::Router::new()
            .route(
                "/files/data.zip",
                axum::routing::get(|headers: axum::http::HeaderMap| async move {
                    let agent = headers
                        .get("user-agent")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    if agent.starts_with("Mozilla/") {
                        (
                            [("content-type", "text/html; charset=utf-8")],
                            b"<html><title>Making sure you're not a bot!</title></html>".to_vec(),
                        )
                    } else {
                        ([("content-type", "application/zip")], vec![9u8; 4000])
                    }
                }),
            )
            .route(
                "/page",
                axum::routing::get(|| async {
                    (
                        [("content-type", "text/html")],
                        b"<html>page</html>".to_vec(),
                    )
                }),
            );
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(tokio::net::TcpListener::from_std(listener).unwrap(), app)
                .await
                .unwrap()
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn a_file_link_that_shows_browsers_a_check_page_is_probed_as_the_app() {
        let base = browser_check_server();
        let client = Client::builder()
            .user_agent(crate::settings::DEFAULT_USER_AGENT)
            .build()
            .unwrap();
        let mut headers = HeaderMap::new();
        let file = probe_with_fallback(&client, &format!("{base}/files/data.zip"), &mut headers)
            .await
            .unwrap();
        assert_eq!(file.content_type.as_deref(), Some("application/zip"));
        assert_eq!(file.total, Some(4000));
        assert_eq!(
            headers
                .get(reqwest::header::USER_AGENT)
                .and_then(|v| v.to_str().ok()),
            Some(APP_USER_AGENT)
        );
        let mut headers = HeaderMap::new();
        let page = probe_with_fallback(&client, &format!("{base}/page"), &mut headers)
            .await
            .unwrap();
        assert_eq!(page.content_type.as_deref(), Some("text/html"));
        assert!(headers.get(reqwest::header::USER_AGENT).is_none());
        assert!(names_a_file("https://h/a/party%20congress%20data.zip?x=1"));
        assert!(!names_a_file("https://h/view.php?id=3"));
        assert!(!names_a_file("https://h/download/"));
    }

    fn one_time_link() -> (String, Arc<AtomicU32>, Vec<u8>) {
        let data: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let body = data.clone();
        let used = Arc::new(AtomicU32::new(0));
        let count = used.clone();
        let app = axum::Router::new().route(
            "/d/token/test.bin",
            axum::routing::get(move || {
                let body = body.clone();
                let count = count.clone();
                async move {
                    if count.fetch_add(1, Ordering::SeqCst) == 0 {
                        (
                            [("content-type", "application/octet-stream")],
                            body,
                        )
                    } else {
                        (
                            [("content-type", "text/plain")],
                            b"This download link has already been used. Each free-user link can be accessed only once.".to_vec(),
                        )
                    }
                }
            }),
        );
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(tokio::net::TcpListener::from_std(listener).unwrap(), app)
                .await
                .unwrap()
        });
        (format!("http://{addr}/d/token/test.bin"), used, data)
    }

    #[tokio::test]
    async fn a_link_that_works_once_is_downloaded_from_the_probe_answer() {
        let (url, used, data) = one_time_link();
        let client = Client::new();
        let first = probe(&client, &url, &HeaderMap::new()).await.unwrap();
        assert_eq!(first.total, Some(data.len() as u64));
        assert!(!first.resumable);
        let again = probe(&client, &url, &HeaderMap::new()).await.unwrap();
        assert_eq!(again.total, first.total);
        assert_eq!(used.load(Ordering::SeqCst), 1);
        let part = std::env::temp_dir().join(format!("mdm-once-{}.part", std::process::id()));
        let _ = std::fs::remove_file(&part);
        let job = Arc::new(Job {
            client: client.clone(),
            url: url.clone(),
            headers: HeaderMap::new(),
            part: part.clone(),
            resumable: false,
            progress: Progress::new(first.total, &[], 8),
            cancel: CancellationToken::new(),
            limiters: Vec::new(),
            retries: 0,
            transform: None,
            if_range: None,
            max_request: None,
            window: None,
        });
        assert!(run(job).await.unwrap());
        assert_eq!(std::fs::read(&part).unwrap(), data);
        assert_eq!(used.load(Ordering::SeqCst), 1);

        let retry = Arc::new(Job {
            client,
            url,
            headers: HeaderMap::new(),
            part: part.clone(),
            resumable: false,
            progress: Progress::new(first.total, &[], 8),
            cancel: CancellationToken::new(),
            limiters: Vec::new(),
            retries: 0,
            transform: None,
            if_range: None,
            max_request: None,
            window: None,
        });
        let err = format!("{:#}", run(retry).await.unwrap_err());
        assert!(err.contains("already been used"), "{err}");
        let _ = std::fs::remove_file(&part);
    }

    fn local_job(url: &str, part: PathBuf, total: u64, if_range: Option<String>) -> Arc<Job> {
        Arc::new(Job {
            client: Client::new(),
            url: url.to_string(),
            headers: HeaderMap::new(),
            part,
            resumable: true,
            progress: Progress::new(Some(total), &[], 8),
            cancel: CancellationToken::new(),
            limiters: Vec::new(),
            retries: 0,
            transform: None,
            if_range,
            max_request: None,
            window: None,
        })
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn segmented_download_writes_every_byte_at_its_offset() {
        let data: Vec<u8> = (0..12 * 1024 * 1024u32)
            .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
            .collect();
        let expected = {
            use sha2::Digest;
            hex::encode(sha2::Sha256::digest(&data))
        };
        let total = data.len() as u64;
        let url = range_server(Arc::new(data), "\"v1\"").await;
        let p = probe(&Client::new(), &url, &HeaderMap::new())
            .await
            .unwrap();
        assert!(p.resumable);
        assert_eq!(p.total, Some(total));
        assert_eq!(p.validator.as_deref(), Some("\"v1\""));

        let dir = std::env::temp_dir().join(format!("mdm-engine-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("file.bin.part");
        let job = local_job(&url, part.clone(), total, p.validator.clone());
        assert!(run(job.clone()).await.unwrap());
        assert!(job.progress.segments().len() >= 8);
        assert_eq!(sha256(&part), expected);

        let changed = local_job(&url, dir.join("changed.part"), total, Some("\"v0\"".into()));
        let err = run(changed).await.unwrap_err().to_string();
        assert!(err.contains("changed on the server"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn window_downloads_only_a_slice_of_the_remote_file() {
        let data: Vec<u8> = (0..6 * 1024 * 1024u32).map(|i| (i % 253) as u8).collect();
        let total = data.len() as u64;
        let (from, len) = (1_234_567u64, 3_000_001u64);
        let expected = data[from as usize..(from + len) as usize].to_vec();
        let url = range_server(Arc::new(data), "\"w1\"").await;
        let dir = std::env::temp_dir().join(format!("mdm-window-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("slice.part");
        let job = Arc::new(Job {
            window: Some((from, total)),
            if_range: Some("\"w1\"".into()),
            ..Arc::try_unwrap(local_job(&url, part.clone(), len, None))
                .ok()
                .unwrap()
        });
        assert!(run(job.clone()).await.unwrap());
        assert!(job.progress.segments().len() > 1);
        assert_eq!(std::fs::read(&part).unwrap(), expected);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn busy_and_expired_hosts_are_recognized_end_to_end() {
        use axum::http::StatusCode as S;
        let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = hits.clone();
        let app = axum::Router::new().route(
            "/file.bin",
            axum::routing::get(move || {
                let n = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                async move {
                    match n {
                        0 => (
                            S::TOO_MANY_REQUESTS,
                            [("retry-after", "7".to_string())],
                            Vec::new(),
                        ),
                        1 => (S::FORBIDDEN, [("x-n", "1".to_string())], Vec::new()),
                        _ => (
                            S::OK,
                            [("content-length", "4".to_string())],
                            b"done".to_vec(),
                        ),
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let url = format!("http://{addr}/file.bin");
        let client = Client::new();

        let busy = probe(&client, &url, &HeaderMap::new()).await.unwrap_err();
        assert_eq!(
            crate::media::classify_failure(&format!("{busy:#}")),
            crate::media::Failure::Wait(7)
        );
        let expired = probe(&client, &url, &HeaderMap::new()).await.unwrap_err();
        assert_eq!(
            crate::media::classify_failure(&format!("{expired:#}")),
            crate::media::Failure::Expired
        );
        let ok = probe(&client, &url, &HeaderMap::new()).await.unwrap();
        assert_eq!(ok.total, Some(4));
    }

    #[test]
    fn refuses_downloads_bigger_than_the_drive() {
        let part = std::env::temp_dir().join("mdm-space-check.part");
        assert!(ensure_space(&part, 1).is_ok());
        assert!(ensure_space(&part, u64::MAX / 2).is_err());
    }

    #[test]
    fn spreads_connections_over_the_addresses_of_one_family() {
        let a = |s: &str| s.parse::<std::net::SocketAddr>().unwrap();
        let mut addrs = vec![a("1.1.1.1:0"), a("2.2.2.2:0"), a("3.3.3.3:0"), a("[::1]:0")];
        spread(&mut addrs, 1);
        assert_eq!(
            addrs,
            [a("2.2.2.2:0"), a("3.3.3.3:0"), a("1.1.1.1:0"), a("[::1]:0")]
        );
        let mut one = vec![a("1.1.1.1:0")];
        spread(&mut one, 7);
        assert_eq!(one, [a("1.1.1.1:0")]);
        spread(&mut [], 3);
    }

    #[tokio::test]
    #[ignore = "needs network access"]
    async fn engine_network_spread_resolver_connects() {
        let client = reqwest::Client::builder()
            .dns_resolver(Arc::new(SpreadResolver::default()))
            .build()
            .unwrap();
        for _ in 0..3 {
            let r = client
                .get("https://github.com/robots.txt")
                .send()
                .await
                .unwrap();
            assert!(r.status().is_success());
            println!("{:?}", r.remote_addr());
        }
    }

    #[test]
    fn reconnects_only_a_connection_far_slower_than_the_others() {
        let mb = 1024 * 1024;
        let p = Progress::new(Some(400 * mb), &[], 4);
        let started = Instant::now() - Duration::from_secs(10);
        {
            let mut segs = p.segs.lock();
            for i in 0..4u64 {
                let start = i * 100 * mb;
                let done = if i == 3 { mb } else { 30 * mb };
                segs.push(Seg {
                    start,
                    end: start + 100 * mb,
                    pos: start + done,
                    written: start + done,
                    busy: true,
                    since: Some((started, start)),
                });
            }
        }
        assert!(!p.lagging(0));
        assert!(p.lagging(3));
        assert!(!p.lagging(3), "measured again after the reconnect");
    }

    #[test]
    fn claims_and_steals() {
        let p = Progress::new(Some(64 * 1024 * 1024), &[], 4);
        p.init_segments(64 * 1024 * 1024);
        assert_eq!(p.segs.lock().len(), 4);
        for _ in 0..4 {
            assert!(p.claim(None).is_some());
        }
        let stolen = p.claim(None).unwrap();
        let segs = p.segs.lock();
        assert_eq!(segs.len(), 5);
        assert_eq!(segs[stolen].end - segs[stolen].start, 8 * 1024 * 1024);
        let covered: u64 = segs.iter().map(|s| s.end - s.start).sum();
        assert_eq!(covered, 64 * 1024 * 1024);
    }

    #[test]
    fn slow_connections_hand_most_of_their_work_to_fast_ones() {
        let now = Instant::now();
        let started = now - Duration::from_secs(2);
        let seg = |start: u64, pos: u64, end: u64| Seg {
            start,
            end,
            pos,
            written: pos,
            busy: true,
            since: Some((started, start)),
        };
        let mb = 1024 * 1024;
        let segs = [
            seg(0, 4 * mb, 8 * mb),
            seg(8 * mb, 8 * mb + mb / 8, 16 * mb),
        ];
        let (victim, at) = split_plan(&segs, now, Some(4.0 * mb as f64)).unwrap();
        assert_eq!(victim, 1);
        let kept = at - segs[1].pos;
        assert!(kept < mb / 4, "slow connection kept {kept} bytes");

        let segs = [seg(0, 6 * mb, 8 * mb)];
        let (_, at) = split_plan(&segs, now, Some(64.0 * 1024.0)).unwrap();
        assert!(at - segs[0].pos > 2 * mb * 9 / 10);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_stalled_connection_does_not_hold_up_the_download() {
        let took = paced_download(4 << 20, |n| {
            if n == 2 {
                Pace::StallAfter(64 << 10)
            } else {
                Pace::Rate(0)
            }
        })
        .await;
        assert!(took < Duration::from_secs(15), "took {took:?}");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn caps_each_request_and_continues_on_the_same_connection() {
        let data: Vec<u8> = (0..6 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
        let expected = {
            use sha2::Digest;
            hex::encode(sha2::Sha256::digest(&data))
        };
        let total = data.len() as u64;
        let url = range_server(Arc::new(data), "\"v1\"").await;
        let dir = std::env::temp_dir().join(format!("mdm-cap-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("file.bin.part");
        let mut job = local_job(&url, part.clone(), total, None);
        Arc::get_mut(&mut job).unwrap().max_request = Some(512 * 1024);
        assert!(run(job).await.unwrap());
        assert_eq!(sha256(&part), expected);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn small_files_get_one_segment() {
        let p = Progress::new(Some(1000), &[], 8);
        p.init_segments(1000);
        assert_eq!(p.segs.lock().len(), 1);
        assert!(p.claim(None).is_some());
        assert!(p.claim(None).is_none());
    }

    #[test]
    fn adds_connections_only_while_the_download_gets_faster() {
        let mb = 1024 * 1024;
        let job = local_job(
            "http://127.0.0.1:9/x",
            PathBuf::from("x.part"),
            400 * mb,
            None,
        );
        let p = &job.progress;
        p.set_target(4);
        p.allow_growth(16);
        let mut g = Grower::new(0);
        let window = |g: &mut Grower, bytes: u64| {
            let running = p.target.load(Ordering::Relaxed);
            if g.settle.is_some() {
                g.settle = Some(Instant::now() - Duration::from_millis(1));
                g.tick(&job, running, 0);
            }
            g.at -= GROW_WINDOW;
            p.received.fetch_add(bytes, Ordering::Relaxed);
            g.tick(&job, running, 0);
            p.target.load(Ordering::Relaxed)
        };
        assert_eq!(
            window(&mut g, 12 * mb),
            4,
            "waits while the connections start"
        );
        assert_eq!(window(&mut g, 12 * mb), 8, "doubles while there are few");
        assert_eq!(
            window(&mut g, 24 * mb),
            16,
            "8 connections were twice as fast, so try 16"
        );
        assert_eq!(
            window(&mut g, 30 * mb),
            8,
            "16 were not fast enough, so back to 8"
        );
        assert_eq!(window(&mut g, 60 * mb), 8, "and it rests for a while");
        for (from, to) in [(30, 8), (30, 8)] {
            g.rest = None;
            assert_eq!(window(&mut g, 24 * mb), 16, "then it tries once more");
            assert_eq!(window(&mut g, from * mb), to, "still no faster");
        }
        g.rest = None;
        assert_eq!(window(&mut g, 60 * mb), 8, "and it stops trying");

        p.set_target(4);
        p.allow_growth(16);
        let mut g = Grower::new(p.received.load(Ordering::Relaxed));
        window(&mut g, 12 * mb);
        assert_eq!(window(&mut g, 12 * mb), 8);
        p.set_target(3);
        assert_eq!(
            window(&mut g, 40 * mb),
            3,
            "a change by hand ends the growth"
        );
    }

    #[test]
    fn big_files_start_with_more_connections() {
        let mb = 1024 * 1024;
        let min = 32 * mb;
        assert_eq!(fast_start(8, Some(200 * mb), min), FAST_START);
        assert_eq!(fast_start(8, Some(32 * mb), min), FAST_START);
        assert_eq!(fast_start(8, Some(31 * mb), min), 8);
        assert_eq!(fast_start(8, Some(31 * mb), 10 * mb), FAST_START);
        assert_eq!(fast_start(8, None, min), 8);
        assert_eq!(fast_start(1, Some(200 * mb), min), 1);
        assert_eq!(fast_start(32, Some(200 * mb), min), 32);
        assert_eq!(fast_start(100, Some(200 * mb), min), 100);
    }

    #[test]
    fn a_silent_download_halves_its_connections_down_to_the_default() {
        let p = Progress::new(Some(1 << 30), &[], 100);
        p.allow_growth(100);
        assert_eq!(p.ease_off(100), Some(50));
        assert_eq!(p.ceiling.load(Ordering::Relaxed), 0, "growth stops");
        assert_eq!(p.ease_off(50), Some(25));
        assert_eq!(p.ease_off(25), Some(12));
        assert_eq!(p.ease_off(12), Some(QUIET_FLOOR));
        assert_eq!(p.ease_off(QUIET_FLOOR), None);
        let few = Progress::new(Some(1 << 30), &[], 4);
        assert_eq!(
            few.ease_off(4),
            None,
            "a download with few connections keeps them"
        );
    }

    #[test]
    fn grows_in_big_steps_first_and_asks_for_a_fair_gain() {
        assert_eq!(grow_step(1), 2);
        assert_eq!(grow_step(8), 8);
        assert_eq!(grow_step(16), 16);
        assert_eq!(grow_step(32), 16);
        assert_eq!(grow_step(40), 20);
        assert!((grow_needed(8, 16) - 1.5).abs() < 1e-9);
        assert!((grow_needed(32, 48) - 1.25).abs() < 1e-9);
        assert!((grow_needed(60, 64) - GROW_MIN_GAIN).abs() < 1e-9);
    }

    #[test]
    fn a_full_drive_is_named_in_plain_words() {
        let full = DiskError(std::io::Error::from(std::io::ErrorKind::StorageFull));
        assert!(full.to_string().contains("drive is full"));
        let other = DiskError(std::io::Error::other("locked"));
        assert!(other.to_string().contains("could not write the file"));
        let any: anyhow::Error = full.into();
        assert!(any.is::<DiskError>());
    }

    #[test]
    fn a_refused_connection_lowers_the_count_while_others_work() {
        let p = Progress::new(Some(64 * 1024 * 1024), &[], 6);
        p.init_segments(64 * 1024 * 1024);
        p.allow_growth(12);
        assert!(!p.give_way(), "nothing else is downloading");
        for _ in 0..3 {
            p.claim(None);
        }
        assert!(p.give_way());
        assert_eq!(p.target.load(Ordering::Relaxed), 5);
        assert_eq!(p.ceiling.load(Ordering::Relaxed), 0);
        p.target.store(3, Ordering::Relaxed);
        assert!(!p.give_way(), "the refused one tries again later");
        assert_eq!(
            p.target.load(Ordering::Relaxed),
            3,
            "never below the working ones"
        );
        p.target.store(5, Ordering::Relaxed);
        for _ in 0..4 {
            p.started_working();
        }
        p.stopped_working();
        assert!(p.give_way());
        assert_eq!(
            p.target.load(Ordering::Relaxed),
            4,
            "never below what already worked side by side"
        );
        assert!(!p.give_way());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_site_that_allows_fewer_connections_is_not_hammered() {
        let data: Vec<u8> = (0..4 * 1024 * 1024u32).map(|i| (i % 253) as u8).collect();
        let expected = {
            use sha2::Digest;
            hex::encode(sha2::Sha256::digest(&data))
        };
        let total = data.len() as u64;
        let url = paced_server(Arc::new(data), |n| {
            if (2..=4).contains(&n) {
                Pace::Refuse
            } else {
                Pace::Rate(2 << 20)
            }
        })
        .await;
        probe(&Client::new(), &url, &HeaderMap::new())
            .await
            .unwrap();
        let dir = std::env::temp_dir().join(format!("mdm-refuse-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("file.bin.part");
        let mut job = local_job(&url, part.clone(), total, None);
        Arc::get_mut(&mut job).unwrap().retries = 6;
        let progress = job.progress.clone();
        progress.set_target(4);
        let started = Instant::now();
        assert!(run(job).await.unwrap());
        assert_eq!(sha256(&part), expected);
        let target = progress.target.load(Ordering::Relaxed);
        assert!((1..=2).contains(&target), "{target}");
        assert!(
            started.elapsed() < Duration::from_secs(12),
            "{:?}",
            started.elapsed()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_server_that_ignores_ranges_after_the_probe_is_downloaded_in_one_go() {
        let data: Vec<u8> = (0..3 * 1024 * 1024u32).map(|i| (i % 241) as u8).collect();
        let expected = {
            use sha2::Digest;
            hex::encode(sha2::Sha256::digest(&data))
        };
        let total = data.len() as u64;
        let url = paced_server(Arc::new(data), |_| Pace::IgnoreRange).await;
        let dir = std::env::temp_dir().join(format!("mdm-norange-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("file.bin.part");
        let mut job = local_job(&url, part.clone(), total, None);
        {
            let j = Arc::get_mut(&mut job).unwrap();
            j.retries = 6;
            j.if_range = Some("\"v1\"".into());
        }
        job.progress.set_target(8);
        let started = Instant::now();
        let done = tokio::time::timeout(Duration::from_secs(20), run(job)).await;
        assert!(done.expect("the download hung").unwrap());
        assert_eq!(sha256(&part), expected);
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    async fn choking_server(data: Arc<Vec<u8>>, limit: usize) -> String {
        use axum::http::{HeaderMap as H, StatusCode as S};
        use axum::response::IntoResponse;
        use std::sync::atomic::AtomicUsize;
        struct Open(Arc<AtomicUsize>);
        impl Drop for Open {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        let open = Arc::new(AtomicUsize::new(0));
        let clock = Instant::now();
        let choked_until = Arc::new(AtomicU64::new(0));
        let app = axum::Router::new().route(
            "/file.bin",
            axum::routing::get(move |headers: H| {
                let data = data.clone();
                let open = open.clone();
                let choked_until = choked_until.clone();
                async move {
                    let total = data.len() as u64;
                    let (a, b) = headers
                        .get("range")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.strip_prefix("bytes="))
                        .and_then(|v| v.split_once('-'))
                        .and_then(|(a, b)| {
                            Some((
                                a.parse::<u64>().ok()?,
                                b.parse::<u64>().unwrap_or(total - 1).min(total - 1),
                            ))
                        })
                        .unwrap_or((0, total - 1));
                    open.fetch_add(1, Ordering::SeqCst);
                    let guard = Arc::new(Open(open.clone()));
                    loop {
                        let now = clock.elapsed().as_millis() as u64;
                        if open.load(Ordering::SeqCst) > limit {
                            choked_until.fetch_max(now + 4000, Ordering::SeqCst);
                        } else if now >= choked_until.load(Ordering::SeqCst) {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                    const STEP: u64 = 16 * 1024;
                    let body = futures_util::stream::unfold(a, move |at| {
                        let data = data.clone();
                        let open = open.clone();
                        let choked_until = choked_until.clone();
                        let _guard = guard.clone();
                        async move {
                            if at > b {
                                return None;
                            }
                            loop {
                                let now = clock.elapsed().as_millis() as u64;
                                if open.load(Ordering::SeqCst) > limit {
                                    choked_until.fetch_max(now + 4000, Ordering::SeqCst);
                                } else if now >= choked_until.load(Ordering::SeqCst) {
                                    break;
                                }
                                tokio::time::sleep(Duration::from_millis(50)).await;
                            }
                            tokio::time::sleep(Duration::from_millis(2)).await;
                            let next = (at + STEP).min(b + 1);
                            let chunk =
                                bytes::Bytes::copy_from_slice(&data[at as usize..next as usize]);
                            Some((Ok::<_, std::io::Error>(chunk), next))
                        }
                    });
                    (
                        S::PARTIAL_CONTENT,
                        [
                            ("content-range", format!("bytes {a}-{b}/{total}")),
                            ("content-length", (b + 1 - a).to_string()),
                        ],
                        axum::body::Body::from_stream(body),
                    )
                        .into_response()
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}/file.bin")
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_server_that_chokes_on_too_many_connections_gets_fewer() {
        let data: Vec<u8> = (0..16 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
        let expected = {
            use sha2::Digest;
            hex::encode(sha2::Sha256::digest(&data))
        };
        let total = data.len() as u64;
        let url = choking_server(Arc::new(data), 16).await;
        let dir = std::env::temp_dir().join(format!("mdm-choke-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("file.bin.part");
        let mut job = local_job(&url, part.clone(), total, None);
        Arc::get_mut(&mut job).unwrap().retries = 6;
        let progress = job.progress.clone();
        progress.set_target(40);
        let started = Instant::now();
        let done = tokio::time::timeout(Duration::from_secs(60), run(job)).await;
        assert!(done.expect("the download hung").unwrap());
        assert_eq!(sha256(&part), expected);
        let target = progress.target.load(Ordering::Relaxed);
        assert!((QUIET_FLOOR..=16).contains(&target), "{target}");
        assert!(
            started.elapsed() < Duration::from_secs(40),
            "{:?}",
            started.elapsed()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[derive(Clone, Copy)]
    enum Pace {
        Rate(u64),
        StallAfter(u64),
        DropAfter(u64),
        Refuse,
        IgnoreRange,
    }

    async fn paced_server(data: Arc<Vec<u8>>, pace: fn(usize) -> Pace) -> String {
        use axum::http::{HeaderMap as H, StatusCode as S};
        use axum::response::IntoResponse;
        use std::sync::atomic::AtomicUsize;
        let requests = Arc::new(AtomicUsize::new(0));
        let app = axum::Router::new().route(
            "/file.bin",
            axum::routing::get(move |headers: H| {
                let data = data.clone();
                let n = requests.fetch_add(1, Ordering::SeqCst);
                async move {
                    let total = data.len() as u64;
                    let (a, b) = headers
                        .get("range")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.strip_prefix("bytes="))
                        .and_then(|v| v.split_once('-'))
                        .and_then(|(a, b)| {
                            Some((
                                a.parse::<u64>().ok()?,
                                b.parse::<u64>().unwrap_or(total - 1).min(total - 1),
                            ))
                        })
                        .unwrap_or((0, total - 1));
                    let pace = match pace(n) {
                        Pace::Rate(r) => Pace::Rate(r),
                        _ if n == 0 => Pace::Rate(0),
                        p => p,
                    };
                    if matches!(pace, Pace::Refuse) {
                        return (S::SERVICE_UNAVAILABLE, [("retry-after", "1")]).into_response();
                    }
                    if matches!(pace, Pace::IgnoreRange) {
                        return (
                            S::OK,
                            [
                                ("etag", "\"v1\"".to_string()),
                                ("content-length", total.to_string()),
                            ],
                            data.to_vec(),
                        )
                            .into_response();
                    }
                    const STEP: u64 = 16 * 1024;
                    let body = futures_util::stream::unfold(a, move |at| {
                        let data = data.clone();
                        async move {
                            if at > b {
                                return None;
                            }
                            let next = (at + STEP).min(b + 1);
                            match pace {
                                Pace::Rate(0) => {}
                                Pace::Rate(r) => {
                                    tokio::time::sleep(Duration::from_secs_f64(
                                        (next - at) as f64 / r as f64,
                                    ))
                                    .await
                                }
                                Pace::StallAfter(n) if at >= a + n => {
                                    std::future::pending::<()>().await
                                }
                                Pace::DropAfter(n) if at >= a + n => {
                                    return Some((Err(std::io::Error::other("dropped")), b + 1));
                                }
                                Pace::StallAfter(_)
                                | Pace::DropAfter(_)
                                | Pace::Refuse
                                | Pace::IgnoreRange => {}
                            }
                            let chunk =
                                bytes::Bytes::copy_from_slice(&data[at as usize..next as usize]);
                            Some((Ok::<_, std::io::Error>(chunk), next))
                        }
                    });
                    (
                        S::PARTIAL_CONTENT,
                        [
                            ("content-range", format!("bytes {a}-{b}/{total}")),
                            ("content-length", (b + 1 - a).to_string()),
                        ],
                        axum::body::Body::from_stream(body),
                    )
                        .into_response()
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}/file.bin")
    }

    async fn paced_download(total: usize, pace: fn(usize) -> Pace) -> Duration {
        paced_download_with(total, pace, 8, 0).await.0
    }

    async fn paced_download_with(
        total: usize,
        pace: fn(usize) -> Pace,
        threads: u32,
        grow_to: u32,
    ) -> (Duration, u32) {
        let data: Vec<u8> = (0..total as u32)
            .map(|i| (i.wrapping_mul(2654435761) >> 11) as u8)
            .collect();
        let expected = {
            use sha2::Digest;
            hex::encode(sha2::Sha256::digest(&data))
        };
        let url = paced_server(Arc::new(data), pace).await;
        let client = Client::builder()
            .http1_only()
            .read_timeout(Duration::from_secs(30))
            .build()
            .unwrap();
        let p = probe(&client, &url, &HeaderMap::new()).await.unwrap();
        let dir = std::env::temp_dir().join(format!("mdm-paced-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("file.bin.part");
        let mut job = local_job(&url, part.clone(), p.total.unwrap(), None);
        Arc::get_mut(&mut job).unwrap().client = client;
        Arc::get_mut(&mut job).unwrap().retries = 4;
        let progress = job.progress.clone();
        progress.set_target(threads);
        progress.allow_growth(grow_to);
        let started = std::time::Instant::now();
        assert!(run(job).await.unwrap());
        let took = started.elapsed();
        assert_eq!(sha256(&part), expected);
        let _ = std::fs::remove_dir_all(&dir);
        (took, progress.target.load(Ordering::Relaxed))
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_line_that_keeps_dropping_still_finishes() {
        let (took, _) = paced_download_with(16 << 20, |_| Pace::DropAfter(300 << 10), 8, 0).await;
        println!("16 MB with every connection dropped after 300 KB: {took:?}");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "needs MDM_BENCH_URL, a server to measure against"]
    async fn bench_external_server() {
        let url = std::env::var("MDM_BENCH_URL").expect("MDM_BENCH_URL");
        let threads: u32 = std::env::var("MDM_BENCH_THREADS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(8);
        let grow: u32 = std::env::var("MDM_BENCH_GROW")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(GROW_CAP);
        let client = Client::builder()
            .http1_only()
            .read_timeout(Duration::from_secs(30))
            .build()
            .unwrap();
        let started = std::time::Instant::now();
        let p = probe(&client, &url, &HeaderMap::new()).await.unwrap();
        let dir = std::env::temp_dir().join(format!("mdm-bench-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut job = local_job(&url, dir.join("file.part"), p.total.unwrap(), None);
        Arc::get_mut(&mut job).unwrap().client = client;
        let progress = job.progress.clone();
        progress.set_target(threads);
        progress.allow_growth(grow);
        assert!(run(job).await.unwrap());
        println!(
            "{url}: {:?}, ended with {} connections",
            started.elapsed(),
            progress.target.load(Ordering::Relaxed)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "timing benchmark"]
    async fn bench_like_the_readme_comparison() {
        let capped = |_| Pace::Rate(2 << 20);
        let (fixed, _) = paced_download_with(200 << 20, capped, 8, 0).await;
        println!("200 MB, 2 MB/s per connection, 8 connections: {fixed:?}");
        let (grown, reached) = paced_download_with(200 << 20, capped, 8, GROW_CAP).await;
        println!(
            "200 MB, starting with 8 and adding while it helps: {grown:?}, ended with {reached}"
        );
        assert!(grown < fixed);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "timing benchmark"]
    async fn bench_growing_connections() {
        let capped = |_| Pace::Rate(512 << 10);
        let (fixed, _) = paced_download_with(48 << 20, capped, 4, 0).await;
        println!("4 connections, each capped by the site: {fixed:?}");
        let (grown, reached) = paced_download_with(48 << 20, capped, 4, 8).await;
        println!("starting with 4 and adding while it helps: {grown:?}, ended with {reached}");
        assert!(reached > 4);
        assert!(grown < fixed);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "timing benchmark"]
    async fn bench_paced_connections() {
        let slow = paced_download(16 << 20, |n| {
            Pace::Rate(if n % 4 == 1 { 64 << 10 } else { 2 << 20 })
        })
        .await;
        println!("one slow connection in four: {slow:?}");
        let stalled = paced_download(16 << 20, |n| {
            if n == 2 {
                Pace::StallAfter(64 << 10)
            } else {
                Pace::Rate(2 << 20)
            }
        })
        .await;
        println!("one stalled connection: {stalled:?}");
        let even = paced_download(16 << 20, |_| Pace::Rate(2 << 20)).await;
        println!("even connections: {even:?}");
    }

    fn sha256(path: &std::path::Path) -> String {
        use sha2::Digest;
        hex::encode(sha2::Sha256::digest(std::fs::read(path).unwrap()))
    }

    fn sha256_streamed(path: &std::path::Path) -> String {
        use sha2::Digest;
        use std::io::Read;
        let mut file = std::fs::File::open(path).unwrap();
        let mut hasher = sha2::Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = file.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        hex::encode(hasher.finalize())
    }

    async fn download_site(client: &Client, url: &str, dir: &std::path::Path) -> serde_json::Value {
        let started = std::time::Instant::now();
        let mut headers = HeaderMap::new();
        let probe = match probe_with_fallback(client, url, &mut headers).await {
            Ok(p) => p,
            Err(e) => {
                return serde_json::json!({ "url": url, "ok": false, "stage": "probe", "error": format!("{e:#}") })
            }
        };
        let threads = if probe.resumable && probe.total.is_some() {
            8
        } else {
            1
        };
        let part = dir.join(format!("{}.part", uuid::Uuid::new_v4()));
        let job = Arc::new(Job {
            client: client.clone(),
            url: probe.final_url.clone(),
            headers,
            part: part.clone(),
            resumable: probe.resumable && probe.total.is_some(),
            progress: Progress::new(probe.total, &[], threads),
            cancel: CancellationToken::new(),
            limiters: Vec::new(),
            retries: 4,
            transform: None,
            if_range: probe.validator.clone(),
            max_request: None,
            window: None,
        });
        let outcome = tokio::time::timeout(Duration::from_secs(300), run(job)).await;
        let report = match outcome {
            Err(_) => {
                serde_json::json!({ "url": url, "ok": false, "stage": "download", "error": "did not finish in 300 seconds" })
            }
            Ok(Err(e)) => {
                serde_json::json!({ "url": url, "ok": false, "stage": "download", "error": format!("{e:#}") })
            }
            Ok(Ok(false)) => {
                serde_json::json!({ "url": url, "ok": false, "stage": "download", "error": "the download stopped before the end" })
            }
            Ok(Ok(true)) => {
                let size = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
                let complete = probe.total.is_none_or(|t| t == size);
                serde_json::json!({
                    "url": url,
                    "ok": complete,
                    "stage": "download",
                    "error": if complete { serde_json::Value::Null } else { format!("{size} bytes written, the server reported {:?}", probe.total).into() },
                    "size": size,
                    "reported": probe.total,
                    "sha256": sha256_streamed(&part),
                    "connections": threads,
                    "resumable": probe.resumable,
                    "final_url": probe.final_url,
                    "seconds": started.elapsed().as_secs_f64(),
                })
            }
        };
        let _ = std::fs::remove_file(&part);
        report
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    #[ignore = "needs MULTRON_SITES, a list of addresses from scripts/site-check.mjs"]
    async fn download_from_discovered_sites() {
        let list = std::env::var("MULTRON_SITES").expect("MULTRON_SITES");
        let out = std::env::var("MULTRON_SITES_REPORT").expect("MULTRON_SITES_REPORT");
        let client = reqwest::Client::builder()
            .http1_only()
            .user_agent(crate::settings::DEFAULT_USER_AGENT)
            .tcp_nodelay(true)
            .pool_max_idle_per_host(64)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .build()
            .unwrap();
        let dir = std::env::temp_dir().join(format!("multron-sites-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut lines = Vec::new();
        for url in std::fs::read_to_string(&list)
            .unwrap()
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
        {
            let report = download_site(&client, url, &dir).await;
            println!("{report}");
            lines.push(report.to_string());
        }
        std::fs::write(&out, lines.join("\n") + "\n").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    #[ignore = "needs network access"]
    async fn engine_network_segmented_matches_single() {
        let url = std::env::var("MULTRON_TEST_URL")
            .unwrap_or_else(|_| "https://nbg1-speed.hetzner.com/100MB.bin".into());
        let client = reqwest::Client::builder()
            .http1_only()
            .user_agent(crate::settings::DEFAULT_USER_AGENT)
            .tcp_nodelay(true)
            .pool_max_idle_per_host(64)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .build()
            .unwrap();
        let mut headers = HeaderMap::new();
        let probe = probe_with_fallback(&client, &url, &mut headers)
            .await
            .unwrap();
        println!("probe: {probe:?}");
        let total = probe.total.expect("server must report a size");
        assert!(probe.resumable, "server must support ranges");

        let dir = std::env::temp_dir().join(format!("multron-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut results = Vec::new();
        for (threads, resumable) in [(8u32, true), (1u32, false)] {
            let part = dir.join(format!("t{threads}.part"));
            let progress = Progress::new(Some(total), &[], threads);
            let job = Arc::new(Job {
                client: client.clone(),
                url: probe.final_url.clone(),
                headers: headers.clone(),
                part: part.clone(),
                resumable,
                progress: progress.clone(),
                cancel: CancellationToken::new(),
                limiters: Vec::new(),
                retries: 4,
                transform: None,
                if_range: probe.validator.clone(),
                max_request: None,
                window: None,
            });
            let started = std::time::Instant::now();
            assert!(run(job).await.unwrap(), "download did not complete");
            let secs = started.elapsed().as_secs_f64();
            let len = std::fs::metadata(&part).unwrap().len();
            assert_eq!(len, total);
            println!(
                "{threads} connection(s): {:.1} MB in {secs:.2}s = {:.2} MB/s",
                total as f64 / 1048576.0,
                total as f64 / 1048576.0 / secs
            );
            results.push(sha256(&part));
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            results[0], results[1],
            "segmented and single downloads differ"
        );
        println!("sha256 {}", results[0]);
    }
}
