use super::*;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

mod fetch;
mod serve;
#[cfg(test)]
mod tests;

use fetch::{Failure, Layout, Site};

const FIRST_PAUSE: Duration = Duration::from_secs(2);
const LONGEST_PAUSE: Duration = Duration::from_secs(300);
const NOTHING_THERE_PAUSE: Duration = Duration::from_secs(1800);
const LONGEST_WAIT_TOLD: Duration = Duration::from_secs(3600);
const BUSY_PAUSE: Duration = Duration::from_secs(8);
const WRONG_ANSWERS_ALLOWED: u32 = 3;
const USELESS_AFTER: u32 = 3;
const MISSING_AT_ONCE: u32 = 8;
const LANES: usize = 4;
const MOST_SOURCES: usize = 16;
const MOST_LISTED: usize = 200;
const ALONE_BEFORE_WHOLE_FILES: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 20 });
const PIPE: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SourceState {
    Waiting,
    Connected,
    Failed,
}

impl SourceState {
    pub(super) fn text(self) -> &'static str {
        match self {
            SourceState::Waiting => "Waiting",
            SourceState::Connected => "Connected",
            SourceState::Failed => "Failed",
        }
    }
}

struct Running {
    url: String,
    task: tokio::task::JoinHandle<()>,
    state: Arc<Mutex<(SourceState, Option<String>)>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Default)]
pub(super) struct WebSources {
    client: Mutex<Option<reqwest::Client>>,
    guard: Mutex<Option<Arc<crate::home_guard::HomeGuard>>>,
    running: Mutex<HashMap<String, Vec<Running>>>,
    listed: Mutex<HashMap<String, Vec<String>>>,
}

struct Wanted {
    torrent: Arc<ManagedTorrent>,
    client: reqwest::Client,
    urls: Vec<String>,
    from_user: bool,
}

#[cfg(any(test, feature = "fuzzing"))]
pub fn read_web_sources(torrent: &[u8]) {
    let mut seeds = trackers::web_seeds(torrent);
    seeds.push("http://a.example/x/".into());
    for seed in seeds.iter().take(4) {
        let Some(layout) = Layout::read(torrent, seed) else {
            continue;
        };
        let _ = layout.bitfield(&BTreeSet::from([0]));
        let last = layout.pieces().saturating_sub(1);
        for piece in [0, last / 2, last] {
            let size = layout.piece_size(piece);
            let from = u64::from(piece) * layout.piece_length;
            let sum: u64 = layout.spans(from, size).iter().map(|s| s.length).sum();
            assert_eq!(sum, size, "piece {piece}");
        }
    }
}

pub(super) fn may_ask(url: &url::Url, from_user: bool) -> bool {
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return false;
    }
    from_user || url.query().is_none() || !crate::util::private_network_link(url.as_str())
}

pub(super) fn pause_after(failures: u32) -> Duration {
    match failures {
        0 => Duration::ZERO,
        n => FIRST_PAUSE
            .saturating_mul(1 << (n - 1).min(10))
            .min(LONGEST_PAUSE),
    }
}

fn busy_pause(told: Duration, failures: u32) -> Duration {
    let own = pause_after(failures + 1);
    if told.is_zero() {
        own
    } else {
        told.min(LONGEST_WAIT_TOLD).max(own.min(BUSY_PAUSE))
    }
}

impl TorrentEngine {
    pub fn set_web_client(
        &self,
        client: Option<reqwest::Client>,
        guard: Option<Arc<crate::home_guard::HomeGuard>>,
    ) {
        *self.web.client.lock() = client;
        *self.web.guard.lock() = guard;
        self.web.running.lock().clear();
    }

    pub(super) fn forget_web_sources(&self, hash: &str) {
        self.web.running.lock().remove(hash);
        self.web.listed.lock().remove(hash);
    }

    pub(super) fn drop_all_web_sources(&self) {
        self.web.running.lock().clear();
    }

    pub(super) fn web_source_rows(&self, hash: &str) -> Vec<SourceRow> {
        let running = self.web.running.lock();
        running
            .get(hash)
            .into_iter()
            .flatten()
            .map(|r| {
                let (state, why) = r.state.lock().clone();
                SourceRow {
                    kind: "web".into(),
                    details: r.url.clone(),
                    status: state.text().into(),
                    error: why,
                    ..Default::default()
                }
            })
            .collect()
    }

    pub fn keep_web_sources(self: &Arc<Self>, hash: &str, own: Option<&[String]>, link: &str) {
        let wanted = self.wanted_web_sources(hash, own, link);
        let mut all = self.web.running.lock();
        let Some(wanted) = wanted else {
            all.remove(hash);
            return;
        };
        let running = all.entry(hash.to_string()).or_default();
        running.retain(|r| wanted.urls.contains(&r.url));
        let mut useful = running
            .iter()
            .filter(|r| r.state.lock().0 != SourceState::Failed)
            .count();
        for url in &wanted.urls {
            if useful >= MOST_SOURCES {
                break;
            }
            if running.iter().any(|r| &r.url == url) {
                continue;
            }
            useful += 1;
            let state = Arc::new(Mutex::new((SourceState::Waiting, None)));
            let source = Source {
                session: self.session.clone(),
                torrent: wanted.torrent.clone(),
                client: wanted.client.clone(),
                guard: self.web.guard.lock().clone(),
                url: url.clone(),
                from_user: wanted.from_user,
                state: state.clone(),
            };
            running.push(Running {
                url: url.clone(),
                task: tokio::spawn(source.run()),
                state,
            });
        }
    }

    fn wanted_web_sources(&self, hash: &str, own: Option<&[String]>, link: &str) -> Option<Wanted> {
        let torrent = self.handle(hash)?;
        torrent.live()?;
        let client = self.web.client.lock().clone()?;
        if torrent.stats().finished
            || crate::torrent_i2p::is_hidden(hash)
            || librqbit::is_ssl_torrent(&torrent.info_hash().0)
        {
            return None;
        }
        let mut urls = match own {
            Some(own) => own.to_vec(),
            None => self.listed_web_sources(hash, &torrent, link),
        };
        urls.truncate(MOST_LISTED);
        (!urls.is_empty()).then_some(Wanted {
            torrent,
            client,
            urls,
            from_user: own.is_some(),
        })
    }

    fn listed_web_sources(&self, hash: &str, h: &ManagedTorrent, link: &str) -> Vec<String> {
        if let Some(known) = self.web.listed.lock().get(hash) {
            return known.clone();
        }
        let Some(meta) = h.metadata.load_full() else {
            return Vec::new();
        };
        let mut found = trackers::web_seeds(&meta.torrent_bytes);
        found.extend(trackers::magnet_web_sources(link));
        trackers::dedup(&mut found);
        self.web
            .listed
            .lock()
            .insert(hash.to_string(), found.clone());
        found
    }
}

struct Source {
    session: Arc<Session>,
    torrent: Arc<ManagedTorrent>,
    client: reqwest::Client,
    guard: Option<Arc<crate::home_guard::HomeGuard>>,
    url: String,
    from_user: bool,
    state: Arc<Mutex<(SourceState, Option<String>)>>,
}

impl Source {
    fn tell(&self, state: SourceState, why: Option<String>) {
        *self.state.lock() = (state, why);
    }

    async fn run(self) {
        let layout = loop {
            if let Some(meta) = self.torrent.metadata.load_full() {
                match Layout::read(&meta.torrent_bytes, &self.url) {
                    Some(layout) => break Arc::new(layout),
                    None => {
                        self.tell(SourceState::Failed, None);
                        return;
                    }
                }
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        };
        let known = url::Url::parse(&self.url).ok();
        let Some(base) = known.filter(|u| may_ask(u, self.from_user)) else {
            self.tell(
                SourceState::Failed,
                Some("refused an address in your local network".into()),
            );
            return;
        };
        let name = match base.port() {
            Some(port) => format!("{}:{port}", base.host_str().unwrap_or("web")),
            None => base.host_str().unwrap_or("web").to_string(),
        };
        let site = Arc::new(Site {
            client: self.client.clone(),
            guard: self.guard.clone().filter(|_| !self.from_user),
            layout,
            missing: Mutex::new(BTreeSet::new()),
            proven: AtomicBool::new(false),
        });
        let mut whole_files = false;
        let mut lanes = LANES;
        let mut failures = 0u32;
        let mut wrong = 0u32;
        loop {
            if site.has_nothing() {
                self.tell(SourceState::Failed, Some("the files are not there".into()));
                tokio::time::sleep(NOTHING_THERE_PAUSE).await;
                site.missing.lock().clear();
            }
            if whole_files {
                self.wait_until_nothing_moves().await;
            }
            let peer = librqbit::WebSourcePeer::new(&name);
            let (ours, theirs) = tokio::io::duplex(PIPE);
            let state = self.state.clone();
            let job = serve::Job {
                site: site.clone(),
                hash: self.torrent.info_hash().0,
                whole_files,
                lanes,
                needed: self.needed(&site.layout),
                started: Box::new(move || *state.lock() = (SourceState::Connected, None)),
            };
            let (joined, served) =
                tokio::join!(peer.join(&self.session, theirs), serve::serve(ours, job));
            if let Err(e) = joined {
                tracing::debug!("web source {name}: {e:#}");
            }
            let served_wrong = peer.wrong_pieces().into_iter().any(|p| {
                let whole = site.layout.piece_size(p);
                served.sent.get(&p).is_some_and(|sent| *sent >= whole)
            });
            if served_wrong {
                wrong += 1;
                lanes = (lanes / 4).max(1);
                if wrong >= WRONG_ANSWERS_ALLOWED {
                    tracing::warn!("web source {name} sent wrong data {wrong} times, not used");
                    self.tell(
                        SourceState::Failed,
                        Some("the data does not belong to this torrent".into()),
                    );
                    return;
                }
            }
            drop(peer);
            let useful = !served.sent.is_empty();
            failures = if useful { 0 } else { failures + 1 };
            let (pause, why) = match served.why {
                Failure::NoRanges if !whole_files => {
                    tracing::info!("web source {name} only sends whole files");
                    whole_files = true;
                    (Duration::ZERO, None)
                }
                Failure::NoRanges | Failure::Useless if !useful && failures >= USELESS_AFTER => {
                    self.tell(SourceState::Failed, None);
                    return;
                }
                Failure::NoRanges | Failure::Useless => (pause_after(failures), None),
                Failure::Refused(e) if failures >= USELESS_AFTER => {
                    self.tell(SourceState::Failed, Some(e));
                    return;
                }
                Failure::Refused(e) => (pause_after(failures + 1), Some(e)),
                Failure::Missing(file) => {
                    site.missing.lock().insert(file);
                    (pause_after(failures.saturating_sub(MISSING_AT_ONCE)), None)
                }
                Failure::Closed => (pause_after(failures + 1), None),
                Failure::Busy(wait) => {
                    lanes = 1;
                    (busy_pause(wait, failures), Some("HTTP 503".into()))
                }
                Failure::Broken(e) => {
                    tracing::debug!("web source {name}: {e}");
                    lanes = (lanes / 2).max(1);
                    (pause_after(failures + 1), Some(e))
                }
            };
            if !pause.is_zero() {
                self.tell(SourceState::Waiting, why);
                tokio::time::sleep(pause).await;
            }
        }
    }

    async fn wait_until_nothing_moves(&self) {
        let mut since = Instant::now();
        let mut before = self.torrent.stats().progress_bytes;
        while since.elapsed() < ALONE_BEFORE_WHOLE_FILES {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let now = self.torrent.stats().progress_bytes;
            if now != before || self.torrent.live().is_none() {
                before = now;
                since = Instant::now();
            }
        }
    }

    fn needed(&self, layout: &Layout) -> BTreeSet<usize> {
        let only = self.torrent.only_files();
        let done = self.torrent.stats().file_progress;
        (0..layout.files.len())
            .filter(|i| {
                only.as_ref().is_none_or(|only| only.contains(i))
                    && done.get(*i).is_none_or(|d| *d < layout.files[*i].length)
            })
            .collect()
    }
}
