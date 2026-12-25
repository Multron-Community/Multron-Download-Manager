use std::collections::HashMap;
use std::collections::HashSet;
use std::net::SocketAddr;
use std::net::SocketAddrV4;
use std::net::SocketAddrV6;
use std::sync::Arc;
use std::sync::LazyLock;
use std::time::Duration;
use std::time::Instant;

use anyhow::Context;
use anyhow::bail;
use backon::ExponentialBuilder;
use backon::Retryable;
use futures::FutureExt;
use futures::StreamExt;
use futures::future::Either;
use futures::stream::BoxStream;
use futures::stream::FuturesUnordered;
use tracing::Instrument;
use tracing::debug;
use tracing::debug_span;
use tracing::trace;
use tracing::trace_span;
use url::Url;

use crate::tracker_comms_http;
use crate::tracker_comms_udp;
use crate::tracker_comms_udp::UdpTrackerClient;
use librqbit_core::hash_id::Id20;

static SCHEDULE: LazyLock<parking_lot::Mutex<HashMap<Id20, HashMap<String, Instant>>>> =
    LazyLock::new(Default::default);
static WAKE: LazyLock<parking_lot::Mutex<HashMap<Id20, Arc<tokio::sync::Notify>>>> =
    LazyLock::new(Default::default);
static STREAMS: LazyLock<parking_lot::Mutex<HashMap<Id20, usize>>> =
    LazyLock::new(Default::default);

const MAX_ANSWER: usize = 8 << 20;

pub fn announce_interval(interval: u64, min_interval: Option<u64>) -> u64 {
    interval.max(min_interval.unwrap_or(0)).clamp(30, 3 * 3600)
}

fn retry_after(failed: u32, key: u32) -> Duration {
    let base = 10u64.saturating_mul(1 << failed.min(6)).min(600);
    Duration::from_millis(base * 1000 + u64::from(key) % (base * 250))
}

pub fn next_announce(info_hash: &Id20) -> Option<Duration> {
    let now = Instant::now();
    SCHEDULE
        .lock()
        .get(info_hash)?
        .values()
        .map(|at| at.saturating_duration_since(now))
        .min()
}

pub fn next_announces(info_hash: &Id20) -> Vec<(String, Duration)> {
    let now = Instant::now();
    SCHEDULE
        .lock()
        .get(info_hash)
        .map(|m| {
            m.iter()
                .map(|(url, at)| (url.clone(), at.saturating_duration_since(now)))
                .collect()
        })
        .unwrap_or_default()
}

pub fn reannounce(info_hash: &Id20) -> bool {
    match WAKE.lock().get(info_hash) {
        Some(n) => {
            n.notify_waiters();
            true
        }
        None => false,
    }
}

fn wake_for(info_hash: Id20) -> Arc<tokio::sync::Notify> {
    WAKE.lock().entry(info_hash).or_default().clone()
}

struct Forget(Id20);

impl Forget {
    fn new(info_hash: Id20) -> Self {
        *STREAMS.lock().entry(info_hash).or_default() += 1;
        wake_for(info_hash);
        Self(info_hash)
    }
}

impl Drop for Forget {
    fn drop(&mut self) {
        let mut streams = STREAMS.lock();
        let left = streams.get_mut(&self.0).map(|n| {
            *n = n.saturating_sub(1);
            *n
        });
        if left.unwrap_or(0) == 0 {
            streams.remove(&self.0);
            SCHEDULE.lock().remove(&self.0);
            WAKE.lock().remove(&self.0);
        }
    }
}

pub struct TrackerComms {
    info_hash: Id20,
    peer_id: Id20,
    stats: Box<dyn TorrentStatsProvider>,
    force_tracker_interval: Option<Duration>,
    tx: Sender,
    announce_port: u16,
    reqwest_client: reqwest::Client,
    i2p: Option<I2pAnnounce>,
    web: Option<WebTorrentTracker>,
    key: u32,
}

#[derive(Default)]
pub enum TrackerCommsStatsState {
    #[default]
    None,
    Initializing,
    Paused,
    Live,
}

#[derive(Default)]
pub struct TrackerCommsStats {
    pub uploaded_bytes: u64,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub torrent_state: TrackerCommsStatsState,
}

impl TrackerCommsStats {
    pub fn get_left_to_download_bytes(&self) -> u64 {
        let total = self.total_bytes;
        let down = self.downloaded_bytes;
        if total >= down {
            return total - down;
        }
        0
    }

    pub fn is_completed(&self) -> bool {
        self.downloaded_bytes >= self.total_bytes
    }
}

pub trait TorrentStatsProvider: Send + Sync {
    fn get(&self) -> TrackerCommsStats;
}

impl TorrentStatsProvider for () {
    fn get(&self) -> TrackerCommsStats {
        Default::default()
    }
}

type Sender = tokio::sync::mpsc::Sender<SocketAddr>;

enum SupportedTracker {
    Web(Url),
    Udp(Url),
    Http(Url),
}

impl std::fmt::Debug for SupportedTracker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SupportedTracker::Web(u) => std::fmt::Display::fmt(u, f),
            SupportedTracker::Udp(u) => std::fmt::Display::fmt(u, f),
            SupportedTracker::Http(u) => std::fmt::Display::fmt(u, f),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum UdpTrackerResolveResult {
    One(SocketAddr),
    Two(SocketAddrV4, SocketAddrV6),
}

async fn udp_tracker_to_socket_addrs(
    host: url::Host<&str>,
    port: u16,
) -> anyhow::Result<UdpTrackerResolveResult> {
    let res = match host {
        url::Host::Domain(name) => {
            let mut v4: Option<SocketAddrV4> = None;
            let mut v6: Option<SocketAddrV6> = None;
            for addr in tokio::net::lookup_host((name, port))
                .await
                .with_context(|| format!("error looking up hostname {name}"))?
            {
                match (v4, v6, addr) {
                    (None, _, SocketAddr::V4(addr)) => v4 = Some(addr),
                    (_, None, SocketAddr::V6(addr)) => v6 = Some(addr),
                    _ => continue,
                }
            }
            let res = match (v4, v6) {
                (Some(v4), Some(v6)) => UdpTrackerResolveResult::Two(v4, v6),
                (Some(v4), None) => UdpTrackerResolveResult::One(v4.into()),
                (None, Some(v6)) => UdpTrackerResolveResult::One(v6.into()),
                _ => anyhow::bail!("zero addresses returned looking up {name}"),
            };
            trace!(?res, "resolved");
            res
        }
        url::Host::Ipv4(addr) => UdpTrackerResolveResult::One((addr, port).into()),
        url::Host::Ipv6(addr) => UdpTrackerResolveResult::One((addr, port).into()),
    };
    Ok(res)
}

pub struct WebTorrentStats {
    pub uploaded: u64,
    pub downloaded: u64,
    pub left: Option<u64>,
    pub event: Option<&'static str>,
}

pub struct WebTorrentRequest {
    pub url: Url,
    pub info_hash: Id20,
    pub peer_id: Id20,
    pub announces: tokio::sync::mpsc::Receiver<WebTorrentStats>,
    pub interval: tokio::sync::watch::Sender<Option<Duration>>,
    pub peers: tokio::sync::mpsc::Sender<SocketAddr>,
}

pub type WebTorrentTracker = Arc<
    dyn Fn(WebTorrentRequest) -> futures::future::BoxFuture<'static, anyhow::Result<()>>
        + Send
        + Sync,
>;

pub struct I2pAnswer {
    pub peers: Vec<SocketAddr>,
    pub interval: u64,
    pub min_interval: Option<u64>,
}

pub type I2pAnnounce = Arc<
    dyn Fn(Url, String) -> futures::future::BoxFuture<'static, anyhow::Result<I2pAnswer>>
        + Send
        + Sync,
>;

fn is_i2p(url: &Url) -> bool {
    url.host_str().is_some_and(|h| {
        h.trim_end_matches('.')
            .to_ascii_lowercase()
            .ends_with(".i2p")
    })
}

impl TrackerComms {
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        info_hash: Id20,
        peer_id: Id20,
        trackers: HashSet<Url>,
        stats: Box<dyn TorrentStatsProvider>,
        force_interval: Option<Duration>,
        announce_port: u16,
        reqwest_client: reqwest::Client,
        udp_client: UdpTrackerClient,
        i2p: Option<I2pAnnounce>,
        web: Option<WebTorrentTracker>,
    ) -> Option<BoxStream<'static, SocketAddr>> {
        let trackers = trackers
            .into_iter()
            .filter_map(|t| match t.scheme() {
                "http" | "https" => Some(SupportedTracker::Http(t)),
                "ws" | "wss" if web.is_some() && !is_i2p(&t) => Some(SupportedTracker::Web(t)),
                "udp" if !is_i2p(&t) => Some(SupportedTracker::Udp(t)),
                _ => {
                    debug!("unsupported tracker URL: {}", t);
                    None
                }
            })
            .collect::<Vec<_>>();
        if trackers.is_empty() {
            debug!(?info_hash, "trackers list is empty");
            return None;
        }

        tracing::trace!(?trackers);

        let (tx, mut rx) = tokio::sync::mpsc::channel::<SocketAddr>(16);

        let s = async_stream::stream! {
            use futures::StreamExt;
            let _forget = Forget::new(info_hash);
            let comms = Arc::new(Self {
                info_hash,
                peer_id,
                stats,
                force_tracker_interval: force_interval,
                tx,
                announce_port,
                reqwest_client,
                i2p,
                web,
                key: rand::random(),
            });
            let mut futures = FuturesUnordered::new();
            for tracker in trackers {
                futures.push(comms.add_tracker(tracker, &udp_client))
            }
            while !(futures.is_empty()) {
                tokio::select! {
                    addr = rx.recv() => {
                        if let Some(addr) = addr {
                            yield addr;
                        }
                    }
                    e = futures.next(), if !futures.is_empty() => {
                        if let Some(Err(e)) = e {
                            debug!("error: {e}");
                        }
                    }
                }
            }
        };

        Some(s.boxed())
    }

    fn add_tracker(
        &self,
        url: SupportedTracker,
        client: &UdpTrackerClient,
    ) -> Either<
        impl std::future::Future<Output = anyhow::Result<()>> + '_ + Send,
        impl std::future::Future<Output = anyhow::Result<()>> + '_ + Send,
    > {
        let info_hash = self.info_hash;
        match url {
            SupportedTracker::Udp(url) => {
                let span = debug_span!(parent: None, "udp_tracker", tracker = %url, info_hash = ?info_hash);
                self.task_single_tracker_monitor_udp(url, client.clone())
                    .instrument(span)
                    .right_future()
            }
            SupportedTracker::Web(url) => {
                let span = debug_span!(
                    parent: None,
                    "websocket_tracker",
                    tracker = %url,
                    info_hash = ?info_hash
                );
                self.task_single_tracker_monitor_web(url)
                    .instrument(span)
                    .boxed()
                    .left_future()
            }
            SupportedTracker::Http(url) => {
                let span = debug_span!(
                    parent: None,
                    "http_tracker",
                    tracker = %url,
                    info_hash = ?info_hash
                );
                self.task_single_tracker_monitor_http(url)
                    .instrument(span)
                    .boxed()
                    .left_future()
            }
        }
    }

    async fn wait(&self, url: &str, interval: Duration) {
        let wake = wake_for(self.info_hash);
        let notified = wake.notified();
        SCHEDULE
            .lock()
            .entry(self.info_hash)
            .or_default()
            .insert(url.to_string(), Instant::now() + interval);
        tokio::select! {
            _ = tokio::time::sleep(interval) => {}
            _ = notified => {}
        }
    }

    async fn task_single_tracker_monitor_web(&self, url: Url) -> anyhow::Result<()> {
        let web = self.web.clone().context("WebTorrent is turned off")?;
        let mut failed = 0u32;
        loop {
            if let Err(e) = crate::rules::check_tracker(&url).await {
                debug!("skipping the tracker: {e:#}");
                self.wait(url.as_str(), Duration::from_secs(300)).await;
                continue;
            }
            let (announce, announces) = tokio::sync::mpsc::channel(1);
            let (interval, mut told) = tokio::sync::watch::channel(None);
            let work = web(WebTorrentRequest {
                url: url.clone(),
                info_hash: self.info_hash,
                peer_id: self.peer_id,
                announces,
                interval,
                peers: self.tx.clone(),
            });
            let started = Instant::now();
            let drive = async {
                let mut event = Some("started");
                loop {
                    let stats = self.stats.get();
                    let sent = announce
                        .send(WebTorrentStats {
                            uploaded: stats.uploaded_bytes,
                            downloaded: stats.downloaded_bytes,
                            left: Some(stats.get_left_to_download_bytes()),
                            event: event.take(),
                        })
                        .await;
                    if sent.is_err() {
                        return std::future::pending::<()>().await;
                    }
                    let _ = tokio::time::timeout(Duration::from_secs(20), told.changed()).await;
                    let secs = told.borrow_and_update().map_or(120, |d| d.as_secs());
                    let interval = self
                        .force_tracker_interval
                        .unwrap_or(Duration::from_secs(secs.clamp(30, 10800)));
                    self.wait(url.as_str(), interval).await;
                }
            };
            tokio::select! {
                r = work => {
                    if let Err(e) = r {
                        debug!("error calling tracker: {e:#}");
                    }
                }
                _ = drive => {}
            }
            if started.elapsed() > Duration::from_secs(300) {
                failed = 0;
            }
            failed += 1;
            let pause = Duration::from_secs((10 * failed as u64).min(300));
            self.wait(url.as_str(), pause).await;
        }
    }

    async fn task_single_tracker_monitor_http(&self, tracker_url: Url) -> anyhow::Result<()> {
        trace!(url=%tracker_url, "starting monitor");
        let mut event = Some(tracker_comms_http::TrackerRequestEvent::Started);

        loop {
            let mut failed = 0;
            let interval = loop {
                match self.tracker_one_request_http(&tracker_url, event).await {
                    Ok(interval) => break interval,
                    Err(e) => {
                        let retry_in = retry_after(failed, self.key);
                        failed += 1;
                        debug!(?retry_in, "error calling tracker: {e:#}");
                        self.wait(tracker_url.as_str(), retry_in).await;
                    }
                }
            };

            event = None;
            let interval = self.force_tracker_interval.unwrap_or(interval);
            debug!("sleeping for {:?} after calling tracker", interval);
            self.wait(tracker_url.as_str(), interval).await;
        }
    }

    async fn tracker_one_request_http(
        &self,
        tracker_url: &Url,
        event: Option<tracker_comms_http::TrackerRequestEvent>,
    ) -> anyhow::Result<Duration> {
        let stats = self.stats.get();
        let request = tracker_comms_http::TrackerRequest {
            info_hash: &self.info_hash,
            peer_id: &self.peer_id,
            port: self.announce_port,
            uploaded: stats.uploaded_bytes,
            downloaded: stats.downloaded_bytes,
            left: stats.get_left_to_download_bytes(),
            compact: true,
            no_peer_id: false,
            event,
            ip: (!is_i2p(tracker_url))
                .then(crate::rules::announce_ip)
                .flatten(),
            numwant: None,
            key: Some(self.key),
            trackerid: None,
        };

        let mut url = tracker_url.clone();

        let mut queries = request.as_querystring();
        if is_i2p(tracker_url) {
            let announce = self.i2p.as_ref().context("I2P is turned off")?;
            let answer = announce(url, queries).await?;
            for peer in answer.peers {
                self.tx.send(peer).await?;
            }
            return Ok(Duration::from_secs(announce_interval(
                answer.interval,
                answer.min_interval,
            )));
        }
        crate::rules::check_tracker(tracker_url).await?;
        if let Some(url_query) = url.query() {
            queries.push_str(&format!("&{}", url_query));
        }
        url.set_query(Some(&queries));

        let mut response: reqwest::Response = self.reqwest_client.get(url).send().await?;
        if !response.status().is_success() {
            anyhow::bail!("tracker responded with {:?}", response.status());
        }
        let mut bytes = Vec::new();
        while let Some(part) = response.chunk().await? {
            if bytes.len() + part.len() > MAX_ANSWER {
                anyhow::bail!("the tracker's answer is too large");
            }
            bytes.extend_from_slice(&part);
        }
        if let Ok((error, _)) =
            bencode::from_bytes_with_rest::<tracker_comms_http::TrackerError>(&bytes)
        {
            anyhow::bail!(
                "tracker returned failure. Failure reason: {}",
                error.failure_reason
            )
        };
        let response = bencode::from_bytes_with_rest::<tracker_comms_http::TrackerResponse>(&bytes)
            .map_err(|e| {
                tracing::trace!("error deserializing TrackerResponse: {e:#}");
                e.into_kind()
            })?
            .0;

        for peer in response.iter_peers() {
            self.tx.send(peer).await?;
        }
        Ok(Duration::from_secs(announce_interval(
            response.interval,
            response.min_interval,
        )))
    }

    async fn task_single_tracker_monitor_udp(
        &self,
        url: Url,
        client: UdpTrackerClient,
    ) -> anyhow::Result<()> {
        if url.scheme() != "udp" {
            bail!("expected UDP scheme in {}", url);
        }
        let (host, port) = (
            url.host().context("missing host")?,
            url.port().context("missing port")?,
        );

        let mut sleep_interval: Option<Duration> = None;
        let mut prev_addrs: Option<UdpTrackerResolveResult> = None;
        loop {
            if let Some(i) = sleep_interval {
                trace!(interval=?sleep_interval, "sleeping");
                self.wait(url.as_str(), i).await;
            }

            let addrs = (async || {
                udp_tracker_to_socket_addrs(host.clone(), port)
                    .instrument(trace_span!("resolve", ?host))
                    .await
                    .or_else(|err| prev_addrs.ok_or(err))
            })
            .retry(
                ExponentialBuilder::new()
                    .without_max_times()
                    .with_max_delay(Duration::from_secs(60))
                    .with_jitter(),
            )
            .notify(|err, retry| debug!(retry_in=?retry, "error resolving tracker: {err:#}"))
            .await
            .context("this shouldn't happen: failed resolving tracker addrs")?;

            prev_addrs = Some(addrs);

            match addrs {
                UdpTrackerResolveResult::One(addr) => {
                    match self
                        .tracker_one_request_udp(&url, addr, &client)
                        .instrument(trace_span!("udp request", ?addr))
                        .await
                    {
                        Ok(sleep) => sleep_interval = Some(sleep),
                        Err(_) => {
                            sleep_interval = Some(sleep_interval.unwrap_or(Duration::from_secs(60)))
                        }
                    }
                }
                UdpTrackerResolveResult::Two(v4, v6) => {
                    let (r4, r6) = tokio::join!(
                        self.tracker_one_request_udp(&url, v4.into(), &client)
                            .instrument(trace_span!("udp request", addr=?v4)),
                        self.tracker_one_request_udp(&url, v6.into(), &client)
                            .instrument(trace_span!("udp request", addr=?v6))
                    );
                    sleep_interval = Some(
                        r4.or(r6)
                            .ok()
                            .or(sleep_interval)
                            .unwrap_or(Duration::from_secs(60)),
                    )
                }
            }
        }
    }

    async fn tracker_one_request_udp(
        &self,
        url: &Url,
        addr: SocketAddr,
        client: &UdpTrackerClient,
    ) -> anyhow::Result<Duration> {
        use tracker_comms_udp::*;

        crate::rules::check_address(url, addr.ip())?;
        let stats = self.stats.get();
        let request = AnnounceFields {
            info_hash: self.info_hash,
            peer_id: self.peer_id,
            downloaded: stats.downloaded_bytes,
            left: stats.get_left_to_download_bytes(),
            uploaded: stats.uploaded_bytes,
            event: match stats.torrent_state {
                TrackerCommsStatsState::None => EVENT_NONE,
                TrackerCommsStatsState::Initializing => EVENT_STARTED,
                TrackerCommsStatsState::Paused => EVENT_STOPPED,
                TrackerCommsStatsState::Live => {
                    if stats.is_completed() {
                        EVENT_COMPLETED
                    } else {
                        EVENT_STARTED
                    }
                }
            },
            key: self.key,
            port: self.announce_port,
        };

        match client.announce(addr, request).await {
            Ok(response) => {
                trace!(len = response.addrs.len(), "received announce response");
                for addr in response.addrs {
                    self.tx.send(addr).await.context("rx closed")?;
                }
                let sleep = announce_interval(response.interval as u64, None);
                let sleep = Duration::from_secs(sleep as u64);
                Ok(sleep)
            }
            Err(e) => {
                debug!(?addr, "error reading announce response: {e:#}");
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod interval_tests {
    #[test]
    fn the_normal_interval_is_used_and_kept_sane() {
        assert_eq!(super::announce_interval(1800, Some(60)), 1800);
        assert_eq!(super::announce_interval(60, Some(900)), 900);
        assert_eq!(super::announce_interval(0, None), 30);
        assert_eq!(super::announce_interval(999_999, None), 10800);
    }

    #[test]
    fn a_tracker_that_does_not_answer_is_asked_again_later_and_later() {
        let secs = |failed| super::retry_after(failed, 0).as_secs();
        assert_eq!(
            (0..8).map(secs).collect::<Vec<_>>(),
            [10, 20, 40, 80, 160, 320, 600, 600]
        );
        for key in [1, 77_777, u32::MAX] {
            let ms = super::retry_after(0, key).as_millis();
            assert!((10_000..12_500).contains(&ms), "{ms}");
        }
    }
}
