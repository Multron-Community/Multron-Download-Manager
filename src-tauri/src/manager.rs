use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use parking_lot::{Mutex, RwLock};
use reqwest::header::{HeaderMap, HeaderValue, COOKIE, REFERER, USER_AGENT};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager as _};
use tokio_util::sync::CancellationToken;

use crate::engine::{self, limiter::Limiter, Progress};
use crate::ipfilter::{self, FilterStatus};
use crate::media::{self, MediaEvent, MediaJob, ToolProgress, Tools};
use crate::model::*;
use crate::resolver;
use crate::settings::{Settings, MAX_THREADS};
use crate::torrent::{EngineConfig, TorrentEngine, TorrentSource};
use crate::util::{self, now_ms};

const WEB_SEED_AFTER_SECS: u64 = 60;
const SLOW_TORRENT: u64 = 100 * 1024;
const SLOW_ASK_AFTER: Duration = Duration::from_secs(60);
const SLOW_SAY_AFTER: Duration = Duration::from_secs(90);
const SLOW_LOOK_EVERY: Duration = Duration::from_secs(30);

struct SlowTorrent {
    since: Instant,
    looked: Option<Instant>,
    advice: Option<crate::torrent::SlowReason>,
}
const SMALL_FILE: u64 = 10 * 1024 * 1024;
const SMALL_FILE_SLOTS: usize = 4;

fn is_small_file(rec: &DownloadRecord) -> bool {
    rec.kind == Kind::Http
        && rec.archive.is_none()
        && rec
            .total
            .is_some_and(|t| t <= SMALL_FILE && rec.downloaded < t)
}

fn pick_queued(
    running: &[bool],
    queued: Vec<(String, bool)>,
    max: usize,
    extra: usize,
) -> Vec<String> {
    let mut all = running.len();
    let mut normal = running.iter().filter(|small| !**small).count();
    let mut picked = Vec::new();
    for (id, small) in queued {
        if all >= max + extra {
            break;
        }
        if !small {
            if normal >= max {
                continue;
            }
            normal += 1;
        }
        all += 1;
        picked.push(id);
    }
    picked
}

pub mod automation;
mod inside;
pub mod playback;
mod tracker;
pub use automation::FeedView;

pub const EVT_DOWNLOADS: &str = "downloads://changed";
pub const EVT_DOWNLOADS_PATCH: &str = "downloads://patch";
pub const EVT_STATS: &str = "stats://global";
pub const EVT_PENDING: &str = "app://pending";
pub const EVT_TOOLS: &str = "tools://progress";
pub const EVT_TOAST: &str = "app://toast";
pub const EVT_CLOUD: &str = "cloud://report";

pub struct Paths {
    pub data: PathBuf,
    pub tools: PathBuf,
    pub db: PathBuf,
    pub settings: PathBuf,
    pub torrents: PathBuf,
    pub torrent_state: PathBuf,
    pub cookies: PathBuf,
    pub ip_filter: PathBuf,
}

struct Running {
    cancel: CancellationToken,
    progress: Option<Arc<Progress>>,
    limiter: Arc<Limiter>,
    last_received: u64,
    last_tick: Instant,
    ema: f64,
    handle: Option<tauri::async_runtime::JoinHandle<()>>,
    media_attempt: Option<(CancellationToken, u32)>,
    progress_base: u64,
    progress_total: Option<u64>,
    peak: u64,
}

fn youtube_cdn(url: &str) -> bool {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.ends_with(".googlevideo.com")))
        .unwrap_or(false)
}

async fn remove_scratch(files: &[PathBuf]) {
    for f in files {
        let _ = tokio::fs::remove_file(f).await;
    }
}

struct Entry {
    rec: DownloadRecord,
    live: Live,
    run: Option<Running>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Pending {
    Add {
        request: Box<AddRequest>,
    },
    Duplicate {
        request: Box<AddRequest>,
        existing: crate::model::Duplicate,
    },
    Batch {
        batch: Box<crate::model::PageBatch>,
    },
    Pair {
        origin: String,
    },
    OpenTorrent {
        path: String,
    },
    SetupExtensions,
    CategoryLanguage {
        from: String,
        to: String,
        folders: Vec<(String, String)>,
    },
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct BridgeStatus {
    pub running: bool,
    pub port: u16,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum OverallProgress {
    #[default]
    Idle,
    Unknown,
    Fraction(f64),
}

impl OverallProgress {
    pub fn percent(self) -> Option<u64> {
        match self {
            OverallProgress::Fraction(f) => Some((f * 100.0).floor().clamp(0.0, 100.0) as u64),
            _ => None,
        }
    }
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct GlobalStats {
    pub download_speed: u64,
    pub upload_speed: u64,
    pub active: usize,
    pub queued: usize,
    #[serde(skip)]
    pub progress: OverallProgress,
    pub torrent: Option<crate::torrent::SessionStatus>,
    pub alt_speed: bool,
    pub away: bool,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProbeInfo {
    pub kind: String,
    pub url: String,
    pub filename: Option<String>,
    pub total: Option<u64>,
    pub resumable: bool,
    pub service: Option<String>,
    pub content_type: Option<String>,
    pub sha256: Option<String>,
    pub sha256_source: Option<String>,
    pub error: Option<String>,
}

pub struct Manager {
    pub app: AppHandle,
    pub paths: Paths,
    settings: RwLock<Arc<Settings>>,
    entries: Mutex<Vec<Entry>>,
    http: RwLock<reqwest::Client>,
    pub api_client: reqwest::Client,
    pub global_limit: Arc<Limiter>,
    pub tools: Tools,
    torrent: tokio::sync::Mutex<Option<Arc<TorrentEngine>>>,
    torrent_ready: RwLock<Option<Arc<TorrentEngine>>>,
    torrent_error: Mutex<Option<String>>,
    pending: Mutex<Vec<Pending>>,
    pub protection: crate::protection::Protection,
    pub history: crate::extras::History,
    pub uninstall_requests: Mutex<std::collections::HashSet<String>>,
    pub pair_asked: Mutex<std::collections::HashSet<String>>,
    torrent_stalled: Mutex<std::collections::HashMap<String, Instant>>,
    torrent_slow: Mutex<std::collections::HashMap<String, SlowTorrent>>,
    playback: Mutex<playback::PlaybackState>,
    pub broker: crate::browserjobs::Broker,
    tracker_access: Mutex<std::collections::HashMap<String, crate::providers::AccessView>>,
    pub cloud_reports: Mutex<std::collections::HashMap<String, automation::CloudReport>>,
    pub cloud_stops: Mutex<std::collections::HashMap<String, Arc<AtomicBool>>>,
    pub filter_status: Mutex<FilterStatus>,
    pub bridge: Mutex<BridgeStatus>,
    pub bridge_cancel: Mutex<CancellationToken>,
    dirty: AtomicBool,
    sent: Mutex<SentViews>,
    stats_sent: Mutex<Option<String>>,
    persisting: Arc<Mutex<u64>>,
    save_seq: AtomicU64,
    save_needed: AtomicBool,
    last_global: Mutex<GlobalStats>,
    auto: Mutex<automation::AutoState>,
}

#[derive(Default)]
struct SentViews {
    order: Vec<String>,
    hashes: std::collections::HashMap<String, u64>,
}

#[derive(Debug, PartialEq)]
enum Changes {
    All,
    Some(Vec<usize>),
    None,
}

impl SentViews {
    fn update(&mut self, views: &[DownloadView]) -> Changes {
        let same_order = self.order.len() == views.len()
            && self.order.iter().zip(views).all(|(a, v)| *a == v.record.id);
        let hashes: std::collections::HashMap<String, u64> = views
            .iter()
            .map(|v| (v.record.id.clone(), view_hash(v)))
            .collect();
        let changes = if !same_order {
            self.order = views.iter().map(|v| v.record.id.clone()).collect();
            Changes::All
        } else {
            let idx: Vec<usize> = views
                .iter()
                .enumerate()
                .filter(|(_, v)| self.hashes.get(&v.record.id) != hashes.get(&v.record.id))
                .map(|(i, _)| i)
                .collect();
            if idx.is_empty() {
                Changes::None
            } else {
                Changes::Some(idx)
            }
        };
        self.hashes = hashes;
        changes
    }
}

fn write_records(db: &Path, records: &[DownloadRecord]) {
    let tmp = db.with_extension("json.tmp");
    let res = serde_json::to_vec(records)
        .map_err(anyhow::Error::from)
        .and_then(|b| std::fs::write(&tmp, b).map_err(Into::into))
        .and_then(|_| std::fs::rename(&tmp, db).map_err(Into::into));
    if let Err(e) = res {
        tracing::error!("could not save downloads: {e:#}");
    }
}

fn write_newer(written: &Mutex<u64>, db: &Path, seq: u64, records: &[DownloadRecord]) {
    let mut last = written.lock();
    if *last > seq {
        return;
    }
    write_records(db, records);
    *last = seq;
}

fn view_hash(v: &DownloadView) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_vec(v).unwrap_or_default().hash(&mut h);
    h.finish()
}

fn redirect_policy(block_insecure: bool) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= 15 {
            return attempt.error("too many redirects");
        }
        let downgrade = attempt.url().scheme() == "http"
            && attempt
                .previous()
                .last()
                .is_some_and(|p| p.scheme() == "https");
        if block_insecure && downgrade {
            let host = attempt.url().host_str().unwrap_or("?").to_string();
            return attempt.error(format!(
                "refused a redirect from HTTPS to unencrypted HTTP ({host})"
            ));
        }
        attempt.follow()
    })
}

fn system_download_dir(app: &AppHandle) -> String {
    app.path()
        .download_dir()
        .or_else(|_| app.path().home_dir().map(|h| h.join("Downloads")))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn fill_download_dir(app: &AppHandle, s: &mut Settings) {
    let dir = s.download_dir.trim();
    if dir.is_empty() || !Path::new(dir).is_absolute() {
        s.download_dir = system_download_dir(app);
    }
    let torrent = s.torrent_dir.trim();
    if !torrent.is_empty() && !Path::new(torrent).is_absolute() {
        s.torrent_dir.clear();
    }
}

pub(crate) fn build_engine_client(s: &Settings) -> reqwest::Client {
    let accept_invalid = s.tls_accept_invalid_certs;
    let block_insecure = s.block_insecure_redirects;
    let mut builder = reqwest::Client::builder();
    if s.tor_enabled {
        match reqwest::Proxy::all(s.tor_proxy.trim()) {
            Ok(p) => builder = builder.proxy(p),
            Err(e) => tracing::warn!("the Tor proxy address is not valid: {e}"),
        }
    } else {
        builder = match s.proxy_mode.as_str() {
            "system" => builder,
            "manual" => match s.proxy_url().map(|u| reqwest::Proxy::all(&u)) {
                Some(Ok(p)) => {
                    builder.proxy(p.no_proxy(reqwest::NoProxy::from_string(&s.proxy_bypass)))
                }
                Some(Err(e)) => {
                    tracing::warn!("the proxy address is not valid: {e}");
                    builder.no_proxy()
                }
                None => builder.no_proxy(),
            },
            _ => builder.no_proxy(),
        };
        let servers = s.dns_servers();
        if s.spread_connections || !servers.is_empty() {
            builder = builder.dns_resolver(Arc::new(engine::SpreadResolver::new(
                s.spread_connections,
                servers,
            )));
        }
    }
    if let Some(ip) = s.bind_ip() {
        builder = builder.local_address(ip);
    }
    builder
        .http1_only()
        .user_agent(crate::settings::DEFAULT_USER_AGENT)
        .tcp_nodelay(true)
        .tcp_keepalive(Duration::from_secs(30))
        .pool_max_idle_per_host(64)
        .pool_idle_timeout(Duration::from_secs(90))
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(30))
        .redirect(redirect_policy(block_insecure))
        .min_tls_version(reqwest::tls::Version::TLS_1_2)
        .danger_accept_invalid_certs(accept_invalid)
        .build()
        .expect("http client")
}

fn build_api_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!(
            "Multron-Download-Manager/",
            env!("CARGO_PKG_VERSION")
        ))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .redirect(redirect_policy(true))
        .min_tls_version(reqwest::tls::Version::TLS_1_2)
        .build()
        .expect("api client")
}

const CATEGORIES: [Category; 7] = [
    Category::Video,
    Category::Music,
    Category::Documents,
    Category::Archives,
    Category::Programs,
    Category::Images,
    Category::Other,
];

fn category_key(c: Category) -> &'static str {
    match c {
        Category::Video => "video",
        Category::Music => "music",
        Category::Documents => "documents",
        Category::Archives => "archives",
        Category::Programs => "programs",
        Category::Images => "images",
        Category::Other => "other",
    }
}

fn safe_folder(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').to_string();
    if cleaned.is_empty() {
        "Other".into()
    } else {
        cleaned
    }
}

pub fn category_folder_name(c: Category, lang: &str) -> String {
    let lang = if lang.is_empty() { "en" } else { lang };
    safe_folder(&crate::i18n::text(lang, category_dir(c)))
}

fn category_dir(c: Category) -> &'static str {
    match c {
        Category::Video => "Video",
        Category::Music => "Music",
        Category::Documents => "Documents",
        Category::Archives => "Archives",
        Category::Programs => "Programs",
        Category::Images => "Images",
        Category::Other => "Other",
    }
}

fn normalize_sha(s: Option<&str>) -> Result<Option<String>> {
    let Some(s) = s.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let token = s
        .split_whitespace()
        .find(|t| util::is_sha256_hex(t))
        .ok_or_else(|| anyhow!("SHA-256 must be 64 hexadecimal characters"))?;
    Ok(Some(token.to_ascii_lowercase()))
}

pub fn sha256_file(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

impl Manager {
    pub fn new(app: AppHandle) -> Result<Arc<Self>> {
        let portable = crate::portable::data_dir();
        let data = match &portable {
            Some(dir) => dir.clone(),
            None => app.path().app_data_dir().context("no app data dir")?,
        };
        let config = match portable {
            Some(dir) => dir,
            None => app.path().app_config_dir().unwrap_or_else(|_| data.clone()),
        };
        std::fs::create_dir_all(&data)?;
        restrict_to_user(&data);
        restrict_to_user(&config);
        let paths = Paths {
            tools: data.join("tools"),
            db: data.join("downloads.json"),
            settings: config.join("settings.json"),
            torrents: data.join("torrents"),
            torrent_state: data.join("torrent-session"),
            cookies: data.join("cookies"),
            ip_filter: data.join("ipfilter.p2p"),
            data,
        };
        let mut settings = Settings::load(&paths.settings);
        fill_download_dir(&app, &mut settings);
        let _ = settings.save(&paths.settings);
        {
            let data = paths.data.clone();
            let trusted = settings.trusted_extensions.clone();
            std::thread::spawn(move || crate::nativehost::sync(&data, &trusted));
        }

        let mut entries: Vec<Entry> =
            crate::util::read_json_or_keep::<Vec<DownloadRecord>>(&paths.db)
                .unwrap_or_default()
                .into_iter()
                .map(|mut rec| {
                    if rec.status == Status::Active && rec.kind != Kind::Torrent {
                        rec.status = if settings.resume_on_startup {
                            Status::Queued
                        } else {
                            Status::Paused
                        };
                    }
                    if rec.hash_state == HashState::Verifying {
                        rec.hash_state = HashState::Pending;
                    }
                    if rec.cloud_state == "scanning" {
                        crate::manager::automation::end_cloud(&mut rec, None);
                    }
                    if rec.queue_order == 0 {
                        rec.queue_order = rec.created_at;
                    }
                    Entry {
                        rec,
                        live: Live::default(),
                        run: None,
                    }
                })
                .collect();
        entries.sort_by_key(|e| std::cmp::Reverse(e.rec.created_at));

        let api_client = build_api_client();
        let tools = Tools::new(paths.tools.clone(), api_client.clone());
        let protection = crate::protection::Protection::open(&paths.data);
        let history = crate::extras::History::open(&paths.data);
        crate::media::set_proxy(settings.media_proxy());
        tools.set_verify(settings.verify_tools);
        crate::media::set_source_address(settings.bind_ip());
        crate::net::set_bind(settings.bind_ip());
        protection.prune(settings.cloud_history_days);
        Ok(Arc::new(Self {
            app,
            global_limit: Arc::new(Limiter::new(settings.speed_limit * 1024)),
            http: {
                engine::REPLACE_SLOW.store(settings.replace_slow_connections, Ordering::Relaxed);
                RwLock::new(build_engine_client(&settings))
            },
            api_client,
            tools,
            paths,
            settings: RwLock::new(Arc::new(settings)),
            entries: Mutex::new(entries),
            torrent: tokio::sync::Mutex::new(None),
            torrent_ready: RwLock::new(None),
            torrent_error: Mutex::new(None),
            pending: Mutex::new(Vec::new()),
            protection,
            history,
            uninstall_requests: Mutex::new(std::collections::HashSet::new()),
            pair_asked: Mutex::new(std::collections::HashSet::new()),
            torrent_stalled: Mutex::new(std::collections::HashMap::new()),
            torrent_slow: Mutex::new(std::collections::HashMap::new()),
            playback: Mutex::new(playback::PlaybackState::default()),
            broker: crate::browserjobs::Broker::default(),
            tracker_access: Mutex::new(std::collections::HashMap::new()),
            cloud_reports: Mutex::new(std::collections::HashMap::new()),
            cloud_stops: Mutex::new(std::collections::HashMap::new()),
            filter_status: Mutex::new(FilterStatus::default()),
            bridge: Mutex::new(BridgeStatus::default()),
            bridge_cancel: Mutex::new(CancellationToken::new()),
            dirty: AtomicBool::new(true),
            sent: Mutex::new(SentViews::default()),
            stats_sent: Mutex::new(None),
            persisting: Arc::new(Mutex::new(0)),
            save_seq: AtomicU64::new(0),
            save_needed: AtomicBool::new(false),
            last_global: Mutex::new(GlobalStats::default()),
            auto: Mutex::new(automation::AutoState::default()),
        }))
    }

    pub fn settings(&self) -> Arc<Settings> {
        self.settings.read().clone()
    }

    pub fn settings_copy(&self) -> Settings {
        Settings::clone(&self.settings.read())
    }

    pub async fn save_settings(self: &Arc<Self>, new: Settings) -> Result<Settings> {
        crate::wallpaper::cleanup(&self.paths.data, &new.background_image);
        let mut new = new.normalized();
        fill_download_dir(&self.app, &mut new);
        let old = self.settings();
        new.save(&self.paths.settings)?;
        *self.settings.write() = Arc::new(new.clone());
        self.reset_applied_limits();

        if old.speed_limit != new.speed_limit {
            self.global_limit.set_rate(new.speed_limit * 1024);
        }
        if old.network_differs(&new) {
            *self.http.write() = build_engine_client(&new);
        }
        engine::REPLACE_SLOW.store(new.replace_slow_connections, Ordering::Relaxed);
        crate::media::set_proxy(new.media_proxy());
        self.tools.set_verify(new.verify_tools);
        crate::media::set_source_address(new.bind_ip());
        crate::net::set_bind(new.bind_ip());
        if old.launch_at_startup != new.launch_at_startup && crate::msix::packaged() {
            crate::msix::set_autostart(new.launch_at_startup);
        } else if old.launch_at_startup != new.launch_at_startup {
            use tauri_plugin_autostart::ManagerExt;
            let auto = self.app.autolaunch();
            let _ = if new.launch_at_startup {
                auto.enable()
            } else {
                auto.disable()
            };
        }
        if old.trusted_extensions != new.trusted_extensions {
            let data = self.paths.data.clone();
            let trusted = new.trusted_extensions.clone();
            std::thread::spawn(move || crate::nativehost::sync(&data, &trusted));
        }
        if old.language != new.language {
            crate::tray::refresh(&self.app, &new.language);
        }
        if old.language != new.language || (new.organize_by_category && !old.organize_by_category) {
            self.check_category_language();
        }
        if old.bridge_enabled != new.bridge_enabled || old.bridge_port != new.bridge_port {
            crate::bridge::restart(self.clone());
        }
        if old.remote_differs(&new) {
            crate::remote::restart(self.clone());
        }
        let torrent_changed = old.torrent_port != new.torrent_port
            || old.torrent_dht != new.torrent_dht
            || old.torrent_upnp != new.torrent_upnp
            || old.torrent_utp != new.torrent_utp
            || old.torrent_lsd != new.torrent_lsd
            || old.torrent_ipv4_only != new.torrent_ipv4_only
            || old.torrent_peer_limit != new.torrent_peer_limit
            || old.torrent_proxy != new.torrent_proxy
            || old.torrent_bind_interface != new.torrent_bind_interface
            || old.torrent_disable_trackers != new.torrent_disable_trackers
            || old.torrent_hide_client != new.torrent_hide_client
            || old.extra_trackers != new.extra_trackers
            || old.ip_filter_enabled != new.ip_filter_enabled
            || old.ip_filter_allow_mode != new.ip_filter_allow_mode
            || old.torrent_scrape != new.torrent_scrape
            || old.torrent_public_trackers != new.torrent_public_trackers;
        let filter_changed = old.ip_filter_source != new.ip_filter_source
            || old.ip_filter_source_v6 != new.ip_filter_source_v6
            || old.ip_filter_manual != new.ip_filter_manual;
        if filter_changed && new.ip_filter_enabled {
            let _ = self.reload_ip_filter(false).await;
        }
        if torrent_changed || (filter_changed && new.ip_filter_enabled) {
            self.restart_torrent_engine().await;
        } else if old.torrent_download_limit != new.torrent_download_limit
            || old.torrent_upload_limit != new.torrent_upload_limit
        {
            if let Some(engine) = self.torrent_if_running() {
                engine.apply_limits(new.torrent_download_limit, new.torrent_upload_limit);
            }
        }
        if !new.torrent_enabled && old.torrent_enabled {
            self.stop_torrent_engine().await;
        }
        self.schedule();
        Ok(new)
    }

    pub async fn test_login(&self, login: crate::settings::SiteLogin) -> Result<u16> {
        let host = crate::settings::clean_host(&login.host);
        if host.is_empty() {
            bail!("enter the site first");
        }
        let client = self.http.read().clone();
        let mut req = client
            .get(format!("https://{host}/"))
            .timeout(Duration::from_secs(20));
        req = if login.kind == "bearer" {
            req.bearer_auth(login.password.trim())
        } else {
            req.basic_auth(login.user.trim(), Some(&login.password))
        };
        Ok(req.send().await?.status().as_u16())
    }

    pub fn views(&self) -> Vec<DownloadView> {
        let entries = self.entries.lock();
        let mut waiting: Vec<&Entry> = entries.iter().filter(|e| is_waiting(e)).collect();
        waiting.sort_by_key(|e| e.rec.queue_order);
        let places: std::collections::HashMap<&str, u32> = waiting
            .iter()
            .enumerate()
            .map(|(i, w)| (w.rec.id.as_str(), i as u32 + 1))
            .collect();
        let pos = |id: &str| places.get(id).copied();
        entries
            .iter()
            .map(|e| DownloadView {
                record: e.rec.clone(),
                live: e.live.clone(),
                queue_pos: pos(&e.rec.id),
            })
            .collect()
    }

    pub fn move_in_queue(self: &Arc<Self>, id: &str, to: &str) -> Result<()> {
        {
            let mut entries = self.entries.lock();
            let mut order: Vec<(String, i64)> = entries
                .iter()
                .filter(|e| is_waiting(e))
                .map(|e| (e.rec.id.clone(), e.rec.queue_order))
                .collect();
            order.sort_by_key(|(_, o)| *o);
            let from = order
                .iter()
                .position(|(i, _)| i == id)
                .ok_or_else(|| anyhow!("only queued downloads can be reordered"))?;
            let item = order.remove(from);
            let dest = match to {
                "up" => from.saturating_sub(1),
                "down" => (from + 1).min(order.len()),
                "top" => 0,
                "bottom" => order.len(),
                other => return Err(anyhow!("unknown queue move: {other}")),
            };
            order.insert(dest, item);
            let base = order.iter().map(|(_, o)| *o).min().unwrap_or_else(now_ms);
            for (i, (oid, _)) in order.iter().enumerate() {
                if let Some(e) = entries.iter_mut().find(|e| &e.rec.id == oid) {
                    e.rec.queue_order = base + i as i64;
                }
            }
        }
        self.mark_dirty();
        Ok(())
    }

    pub fn global_stats(&self) -> GlobalStats {
        self.last_global.lock().clone()
    }

    fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Relaxed);
        self.save_needed.store(true, Ordering::Relaxed);
    }

    fn emit_now(&self) {
        let views = self.views();
        let mut sent = self.sent.lock();
        match sent.update(&views) {
            Changes::All => {
                let _ = self.app.emit(EVT_DOWNLOADS, &views);
            }
            Changes::Some(idx) => {
                let changed: Vec<&DownloadView> = idx.into_iter().map(|i| &views[i]).collect();
                let _ = self.app.emit(EVT_DOWNLOADS_PATCH, changed);
            }
            Changes::None => {}
        }
    }

    fn emit_stats(&self, stats: &GlobalStats) {
        let Ok(json) = serde_json::to_string(stats) else {
            return;
        };
        let mut last = self.stats_sent.lock();
        if last.as_deref() != Some(json.as_str()) {
            let _ = self.app.emit(EVT_STATS, stats);
            *last = Some(json);
        }
    }

    fn tool_notice(&self, id: &str, key: &str) {
        let message = self.word(key);
        self.toast("info", message.clone());
        if self.in_background() && self.settings().notifications {
            crate::notice::push(
                &self.app,
                "tool",
                self.word("tool_title"),
                &message,
                Some(id),
                true,
            );
        }
    }

    pub fn toast(&self, kind: &str, message: impl Into<String>) {
        let _ = self.app.emit(
            EVT_TOAST,
            serde_json::json!({ "kind": kind, "message": message.into() }),
        );
    }

    pub(crate) fn word(&self, key: &str) -> String {
        crate::i18n::t(&self.settings().language, key)
    }

    fn in_background(&self) -> bool {
        self.app.get_webview_window("main").is_none_or(|w| {
            !w.is_visible().unwrap_or(false)
                || w.is_minimized().unwrap_or(false)
                || !w.is_focused().unwrap_or(false)
        })
    }

    fn notify(&self, download: Option<&str>, title_key: &str, body: &str) {
        let s = self.settings();
        let body = if s.privacy_hide_names && matches!(title_key, "started" | "done" | "failed") {
            ""
        } else {
            body
        };
        let finished = matches!(title_key, "done" | "failed");
        if (title_key == "started" || finished)
            && !s.download_notices
            && !(finished && self.in_background())
        {
            return;
        }
        if title_key == "scan_cloud" && !s.scan_notices {
            return;
        }
        if matches!(title_key, "done" | "failed" | "threat" | "hash_bad") {
            if let Some(w) = self.app.get_webview_window("main") {
                if !w.is_focused().unwrap_or(false) {
                    let kind = if title_key == "done" {
                        tauri::UserAttentionType::Informational
                    } else {
                        tauri::UserAttentionType::Critical
                    };
                    let _ = w.request_user_attention(Some(kind));
                }
            }
        }
        if !s.notifications && title_key != "threat" {
            return;
        }
        let card_in_window = matches!(title_key, "started" | "done" | "failed" | "scan_cloud");
        if card_in_window && s.in_app_notices && !self.in_background() {
            return;
        }
        let ok = body.contains(&self.word("no_threat"));
        crate::notice::push(
            &self.app,
            title_key,
            crate::i18n::t(&s.language, title_key),
            body,
            download,
            ok,
        );
    }

    fn snapshot(&self) -> (u64, Vec<DownloadRecord>) {
        let entries = self.entries.lock();
        let seq = self.save_seq.fetch_add(1, Ordering::Relaxed) + 1;
        (seq, entries.iter().map(|e| e.rec.clone()).collect())
    }

    pub fn persist(&self) {
        let (seq, records) = self.snapshot();
        write_newer(&self.persisting, &self.paths.db, seq, &records);
    }

    fn persist_in_background(&self) {
        let (seq, records) = self.snapshot();
        let db = self.paths.db.clone();
        let lock = self.persisting.clone();
        tauri::async_runtime::spawn_blocking(move || {
            write_newer(&lock, &db, seq, &records);
        });
    }

    fn with_entry<R>(&self, id: &str, f: impl FnOnce(&mut Entry) -> R) -> Option<R> {
        let mut entries = self.entries.lock();
        entries.iter_mut().find(|e| e.rec.id == id).map(f)
    }

    pub(crate) fn record(&self, id: &str) -> Result<DownloadRecord> {
        self.with_entry(id, |e| e.rec.clone())
            .ok_or_else(|| anyhow!("download not found"))
    }

    pub fn push_pending(&self, p: Pending) {
        {
            let mut pending = self.pending.lock();
            if let Pending::Pair { origin } = &p {
                if pending
                    .iter()
                    .any(|x| matches!(x, Pending::Pair { origin: o } if o == origin))
                {
                    return;
                }
            }
            pending.push(p);
        }
        crate::show_main_window(&self.app);
        let _ = self.app.emit(EVT_PENDING, ());
    }

    pub fn remember_extract_passwords(&self, passwords: &[String]) {
        let _ = self.update_settings(|s| {
            for p in passwords {
                if !s.extract_passwords.contains(p) {
                    s.extract_passwords.push(p.clone());
                }
            }
        });
    }

    pub fn take_pending(&self) -> Vec<Pending> {
        std::mem::take(&mut *self.pending.lock())
    }

    fn request_headers(&self, rec: &DownloadRecord) -> HeaderMap {
        let ua = rec
            .user_agent
            .clone()
            .unwrap_or_else(|| self.settings.read().user_agent.clone());
        let mut h = HeaderMap::new();
        if let Ok(v) = HeaderValue::from_str(&ua) {
            h.insert(USER_AGENT, v);
        }
        if let Some(auth) = self.auth_header(rec) {
            h.insert(reqwest::header::AUTHORIZATION, auth);
        }
        if self.settings.read().privacy_gpc {
            h.insert("sec-gpc", HeaderValue::from_static("1"));
            h.insert("dnt", HeaderValue::from_static("1"));
        }
        if let Some(r) = rec
            .referrer
            .as_deref()
            .filter(|_| !self.settings.read().privacy_no_referrer)
            .and_then(|r| HeaderValue::from_str(r).ok())
        {
            h.insert(REFERER, r);
        }
        if let Some(c) = rec
            .cookie_header
            .as_deref()
            .and_then(|c| HeaderValue::from_str(c).ok())
        {
            h.insert(COOKIE, c);
        }
        h
    }

    pub async fn probe_url(
        &self,
        url: &str,
        referrer: Option<String>,
        cookies: &[BrowserCookie],
    ) -> ProbeInfo {
        self.probe(url, referrer, cookies, true).await
    }

    pub async fn scan_page(
        &self,
        url: &str,
        referrer: Option<String>,
        cookies: &[BrowserCookie],
        secs: u64,
    ) -> Result<crate::crawl::PageScan> {
        let url = url.trim();
        if !crate::util::web_link(url) {
            bail!("only http(s) pages can be scanned for links");
        }
        if self.settings().https_only && util::insecure_link(url) {
            bail!("this link is not encrypted (http://). Settings → Security → Only allow encrypted (HTTPS) links blocks it");
        }
        let rec = DownloadRecord {
            referrer,
            cookie_header: cookie_header(cookies, url),
            ..blank_record(url)
        };
        let headers = self.request_headers(&rec);
        let client = self.http.read().clone();
        let settings = self.settings();
        crate::crawl::scan_with_rule(&client, url, headers, settings.site_rule(url), secs).await
    }

    pub async fn test_site_rule(
        &self,
        rule: crate::settings::SiteRule,
        url: &str,
    ) -> Result<crate::crawl::PageScan> {
        let url = url.trim();
        if !crate::util::web_link(url) {
            bail!("enter a full page address that starts with https://");
        }
        let rec = blank_record(url);
        let headers = self.request_headers(&rec);
        let client = self.http.read().clone();
        let rule = crate::settings::SiteRule {
            enabled: true,
            host: crate::settings::clean_host(url),
            ..rule
        };
        crate::crawl::scan_with_rule(&client, url, headers, Some(&rule), 25).await
    }

    async fn apply_site_rule(&self, req: &mut AddRequest) {
        let settings = self.settings();
        let Some(rule) = settings.site_rule(&req.url).filter(|r| r.on_add).cloned() else {
            return;
        };
        if req
            .kind
            .as_deref()
            .is_some_and(|k| k != "http" && k != "auto")
            || !crate::util::web_link(&req.url)
        {
            return;
        }
        let rec = DownloadRecord {
            referrer: req.referrer.clone(),
            cookie_header: cookie_header(&req.cookies, &req.url),
            ..blank_record(&req.url)
        };
        let headers = self.request_headers(&rec);
        let client = self.http.read().clone();
        match crate::crawl::scan_with_rule(&client, &req.url, headers, Some(&rule), 25).await {
            Ok(scan) if !scan.is_file => {
                if let Some(first) = scan.links.first() {
                    tracing::info!(
                        "site rule {:?} turned {} into {}",
                        rule.name,
                        req.url,
                        first.url
                    );
                    req.referrer = Some(scan.url.clone());
                    req.url = first.url.clone();
                }
            }
            Ok(_) => {}
            Err(e) => tracing::warn!("site rule {:?} failed on {}: {e:#}", rule.name, req.url),
        }
    }

    pub async fn check_browser_link(&self, req: &mut AddRequest) -> LinkCheck {
        let url = req.url.trim().to_string();
        if req
            .kind
            .as_deref()
            .is_some_and(|k| k != "auto" && k != "http")
            || req.archive.is_some()
            || detect_kind(&url) != Kind::Http
            || !util::web_link(&url)
            || resolver::service_name(&url).is_some()
        {
            return LinkCheck::Keep;
        }
        let rec = DownloadRecord {
            referrer: req.referrer.clone(),
            user_agent: req.user_agent.clone(),
            cookie_header: cookie_header(&req.cookies, &url),
            ..blank_record(&url)
        };
        let mut headers = self.request_headers(&rec);
        let client = self.http.read().clone();
        let check = async {
            match engine::probe_with_fallback(&client, &url, &mut headers).await {
                Ok(p)
                    if crate::model::is_torrent_file(
                        p.content_type.as_deref(),
                        p.filename.as_deref(),
                    ) =>
                {
                    Ok((None, true))
                }
                Ok(p) if !is_html(p.content_type.as_deref()) => Ok((None, false)),
                Ok(_) => match follow_download_page(&client, &url, &mut headers).await {
                    Some((target, _)) => Ok((Some(target), false)),
                    None => Err(()),
                },
                Err(e) => {
                    tracing::info!("could not open {url} for the browser: {e:#}");
                    Err(())
                }
            }
        };
        match tokio::time::timeout(Duration::from_secs(10), check).await {
            Ok(Ok((None, true))) => {
                tracing::info!("browser link {url} is a .torrent file");
                req.kind = Some("torrent".into());
                LinkCheck::Keep
            }
            Ok(Ok((Some(target), _))) => {
                tracing::info!("browser link {url} leads to {target}");
                req.referrer = Some(url);
                req.url = target;
                LinkCheck::Keep
            }
            Ok(Err(())) if req.browser_fallback => LinkCheck::Browser,
            _ => LinkCheck::Keep,
        }
    }

    pub async fn check_link(
        &self,
        url: &str,
        referrer: Option<String>,
        cookies: &[BrowserCookie],
    ) -> ProbeInfo {
        self.probe(url, referrer, cookies, false).await
    }

    async fn probe(
        &self,
        url: &str,
        referrer: Option<String>,
        cookies: &[BrowserCookie],
        sha: bool,
    ) -> ProbeInfo {
        let url = util::reddit_video_url(url.trim());
        let kind = detect_kind(&url);
        let mut info = ProbeInfo {
            kind: format!("{kind:?}").to_lowercase(),
            url: url.clone(),
            service: resolver::service_name(&url).map(str::to_string),
            ..Default::default()
        };
        let torrent_link = kind == Kind::Torrent && util::web_link(&url);
        if kind != Kind::Http && !torrent_link {
            return info;
        }
        let rec = DownloadRecord {
            referrer,
            cookie_header: cookie_header(cookies, &url),
            ..blank_record(&url)
        };
        let mut headers = self.request_headers(&rec);
        let client = self.http.read().clone();
        let result: Result<()> = async {
            if torrent_link {
                let probe = engine::probe_with_fallback(&client, &url, &mut headers).await?;
                info.filename = probe.filename;
                info.total = probe.total;
                info.content_type = probe.content_type;
                return Ok(());
            }
            let resolved = resolver::resolve(&client, &url).await?;
            let probe = engine::probe_with_fallback(&client, &resolved.url, &mut headers).await?;
            if resolved.service.is_none() && is_html(probe.content_type.as_deref()) {
                if let Some((target, file)) =
                    follow_download_page(&client, &resolved.url, &mut headers).await
                {
                    info.url = target;
                    info.filename = file.filename.or_else(|| util::filename_from_url(&info.url));
                    info.total = file.total;
                    info.resumable = file.resumable;
                    info.content_type = file.content_type;
                    return Ok(());
                }
                info.content_type = probe.content_type.clone();
                if resolver::wanted_file_name(&url).is_some() {
                    info.filename = util::filename_from_url(&url);
                    bail!("this link opens a web page instead of the file");
                }
                info.kind = "media".into();
                return Ok(());
            }
            info.filename = resolved.filename.or(probe.filename);
            info.total = resolved.size.or(probe.total);
            info.resumable = probe.resumable;
            info.content_type = probe.content_type.clone();
            if resolved.service.is_none()
                && crate::model::is_torrent_file(
                    info.content_type.as_deref(),
                    info.filename.as_deref(),
                )
            {
                info.kind = "torrent".into();
            }
            Ok(())
        }
        .await;
        if let Err(e) = result {
            info.error = Some(format!("{e:#}"));
            info.filename = util::filename_from_url(&url);
        }
        if sha && info.kind == "http" && self.settings.read().auto_detect_sha256 {
            if let Some((hash, source)) =
                find_sha256(&self.api_client, &url, info.filename.as_deref()).await
            {
                info.sha256 = Some(hash);
                info.sha256_source = Some(source);
            }
        }
        info
    }

    pub fn find_duplicate(&self, req: &AddRequest) -> Option<crate::model::Duplicate> {
        if req.allow_duplicate {
            return None;
        }
        let url = util::reddit_video_url(req.url.trim());
        let hash = req
            .info_hash
            .clone()
            .or_else(|| crate::trackers::magnet_info_hash(&url))
            .map(|h| h.to_ascii_lowercase());
        let entries = self.entries.lock();
        entries
            .iter()
            .find(|e| {
                let same_hash = hash.as_deref().is_some_and(|h| {
                    e.rec
                        .torrent
                        .as_ref()
                        .and_then(|t| t.info_hash.as_deref())
                        .is_some_and(|x| x.eq_ignore_ascii_case(h))
                });
                let same_entry = e.rec.archive.as_ref().map(|p| &p.entry.path)
                    == req.archive.as_ref().map(|p| &p.entry.path);
                same_hash
                    || (!url.is_empty() && same_entry && crate::model::same_link(&e.rec.url, &url))
            })
            .map(|e| crate::model::Duplicate {
                id: e.rec.id.clone(),
                name: e.rec.name.clone(),
                status: e.rec.status,
                previous: false,
                at: None,
            })
            .or_else(|| {
                let s = self.settings.read();
                if !s.history_enabled || !s.history_warn || req.archive.is_some() {
                    return None;
                }
                let h = self.history.find(&url)?;
                Some(crate::model::Duplicate {
                    id: h.id,
                    name: h.name,
                    status: Status::Completed,
                    previous: true,
                    at: Some(h.at),
                })
            })
    }

    pub async fn add(self: &Arc<Self>, mut req: AddRequest) -> Result<String> {
        let later = req.later;
        if later {
            req.start_paused = true;
        }
        let login = req
            .login_user
            .take()
            .map(|u| u.trim().to_string())
            .filter(|u| !u.is_empty())
            .zip(req.login_password.take());
        if let (Some((user, pass)), true) = (&login, req.remember_login) {
            self.remember_login(&req.url, user, pass);
        }
        let mirrors: Vec<String> = req
            .mirrors
            .iter()
            .map(|m| m.trim().to_string())
            .filter(|m| crate::util::web_link(m) && m != req.url.trim())
            .take(20)
            .collect();
        let tags: Vec<String> = req
            .tags
            .iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .take(20)
            .collect();
        let note: String = req.note.trim().chars().take(4000).collect();
        let auto_extract = req.auto_extract;
        if let Some(p) = req
            .extract_password
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            self.remember_extract_passwords(&[p.to_string()]);
        }
        self.apply_site_rule(&mut req).await;
        let id = self.add_inner(req).await?;
        if !id.is_empty()
            && (later
                || login.is_some()
                || !mirrors.is_empty()
                || !tags.is_empty()
                || !note.is_empty()
                || auto_extract.is_some())
        {
            self.with_entry(&id, |e| {
                e.rec.later = later;
                e.rec.mirrors = mirrors.clone();
                e.rec.tags = tags.clone();
                if !note.is_empty() {
                    e.rec.note = note.clone();
                }
                e.rec.auto_extract = auto_extract;
                if let Some((user, pass)) = &login {
                    e.rec.login_user = user.clone();
                    e.rec.login_secret =
                        crate::secret::protect(pass).unwrap_or_else(|| pass.clone());
                }
            });
            self.mark_dirty();
            self.save_needed.store(true, Ordering::Relaxed);
        }
        Ok(id)
    }

    fn apply_file_rules(&self, id: &str) {
        let s = self.settings();
        let Some(rec) = self.with_entry(id, |e| e.rec.clone()) else {
            return;
        };
        if rec.kind == Kind::Torrent || s.file_rules.is_empty() {
            return;
        }
        let file = rec.path();
        if !file.is_file() {
            return;
        }
        let Some(rule) = s
            .file_rules
            .iter()
            .find(|r| crate::extras::rule_matches(r, &rec.url, &rec.name))
        else {
            return;
        };
        match crate::extras::apply_rule(rule, &file, &rec.url, category_key(rec.category)) {
            Ok(target) => {
                let dir = target
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| rec.dir.clone());
                let name = target
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| rec.name.clone());
                self.with_entry(id, |e| {
                    e.rec.dir = dir;
                    e.rec.name = name;
                });
            }
            Err(e) => self.toast(
                "error",
                format!("{}: rule could not be applied: {e:#}", rec.name),
            ),
        }
    }

    pub fn set_download_category(&self, ids: &[String], category: Option<String>) -> Result<()> {
        let category = category
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty());
        if let Some(c) = &category {
            let builtin = [
                "video",
                "music",
                "documents",
                "archives",
                "programs",
                "images",
                "other",
            ]
            .contains(&c.as_str());
            let custom = c.strip_prefix("custom:").is_some_and(|name| {
                self.settings()
                    .custom_categories
                    .iter()
                    .any(|x| x.name == name)
            });
            if !builtin && !custom {
                bail!("this category does not exist");
            }
        }
        let mut changed = 0;
        for id in ids {
            if self
                .with_entry(id, |e| e.rec.category_override = category.clone())
                .is_some()
            {
                changed += 1;
            }
        }
        if changed == 0 {
            bail!("download not found");
        }
        self.mark_dirty();
        self.save_needed.store(true, Ordering::Relaxed);
        self.emit_now();
        Ok(())
    }

    pub fn set_download_meta(&self, id: &str, tags: Vec<String>, note: String) -> Result<()> {
        self.record(id)?;
        let tags: Vec<String> = tags
            .into_iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .take(20)
            .collect();
        self.with_entry(id, |e| {
            e.rec.tags = tags;
            e.rec.note = note.chars().take(2000).collect();
        });
        self.mark_dirty();
        self.save_needed.store(true, Ordering::Relaxed);
        self.emit_now();
        Ok(())
    }

    pub fn set_download_mirrors(&self, id: &str, mirrors: Vec<String>) -> Result<()> {
        let rec = self.record(id)?;
        let mirrors: Vec<String> = mirrors
            .into_iter()
            .map(|m| m.trim().to_string())
            .filter(|m| crate::util::web_link(m) && *m != rec.url)
            .take(20)
            .collect();
        self.with_entry(id, |e| {
            e.rec.mirrors = mirrors;
            e.rec.mirror_tries = 0;
        });
        self.mark_dirty();
        self.save_needed.store(true, Ordering::Relaxed);
        self.emit_now();
        Ok(())
    }

    pub fn export_backup(&self, path: &std::path::Path, secrets: bool) -> Result<()> {
        let mut s = self.settings_copy();
        if !secrets {
            crate::extras::strip_secrets(&mut s);
        }
        s.virustotal_key_protected.clear();
        let backup = crate::extras::Backup {
            app: "multron-download-manager".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            created: now_ms(),
            settings: Some(serde_json::to_value(&s)?),
            downloads: self.entries.lock().iter().map(|e| e.rec.clone()).collect(),
            history: self.history.list(),
        };
        let bytes = serde_json::to_vec_pretty(&backup)?;
        std::fs::write(path, bytes)?;
        crate::secret::restrict_file(path);
        Ok(())
    }

    pub fn auto_backup_dir(&self) -> PathBuf {
        let s = self.settings();
        if s.auto_backup_dir.trim().is_empty() {
            self.paths.data.join("backups")
        } else {
            PathBuf::from(s.auto_backup_dir.trim())
        }
    }

    pub fn auto_backup_now(&self) -> Result<crate::extras::BackupFile> {
        let dir = self.auto_backup_dir();
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(crate::extras::auto_backup_name(chrono::Local::now()));
        self.export_backup(&path, false)?;
        crate::extras::prune_backups(&dir, self.settings().auto_backup_keep);
        crate::extras::auto_backups(&dir)
            .into_iter()
            .next()
            .ok_or_else(|| anyhow!("the backup could not be saved"))
    }

    pub fn import_backup(self: &Arc<Self>, path: &std::path::Path) -> Result<(usize, Settings)> {
        let bytes = std::fs::read(path)?;
        let backup: crate::extras::Backup = serde_json::from_slice(&bytes)
            .map_err(|_| anyhow!("this is not a Multron Download Manager backup"))?;
        if backup.app != "multron-download-manager" {
            bail!("this is not a Multron Download Manager backup");
        }
        let current = self.settings_copy();
        let mut settings = match backup.settings {
            Some(v) => serde_json::from_value::<Settings>(v).unwrap_or_else(|_| current.clone()),
            None => current.clone(),
        };
        crate::extras::keep_secrets(&mut settings, &current);
        settings.virustotal_key_protected.clear();
        let mut settings = settings.normalized();
        fill_download_dir(&self.app, &mut settings);
        settings.save(&self.paths.settings)?;
        *self.settings.write() = Arc::new(settings.clone());
        let mut added = 0;
        {
            let mut entries = self.entries.lock();
            for mut rec in backup.downloads {
                if entries.iter().any(|e| e.rec.id == rec.id) {
                    continue;
                }
                if matches!(rec.status, Status::Active | Status::Queued) {
                    rec.status = Status::Paused;
                }
                entries.push(Entry {
                    rec,
                    live: Live::default(),
                    run: None,
                });
                added += 1;
            }
        }
        for h in backup.history.into_iter().rev() {
            if self.history.find(&h.url).is_none() {
                let rec = DownloadRecord {
                    id: h.id.clone(),
                    name: h.name.clone(),
                    url: h.url.clone(),
                    dir: h.dir.clone(),
                    total: h.size,
                    ..blank_record(&h.url)
                };
                self.history.record(&rec, h.at);
            }
        }
        self.mark_dirty();
        self.persist();
        self.emit_now();
        Ok((added, settings))
    }

    pub fn remember_login(&self, url: &str, user: &str, pass: &str) {
        let host = url::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default();
        if host.is_empty() {
            return;
        }
        let _ = self.update_settings(|s| {
            let host = crate::settings::clean_host(&host);
            s.site_logins.retain(|l| l.host != host);
            s.site_logins.push(crate::settings::SiteLogin {
                host,
                user: user.to_string(),
                password: pass.to_string(),
                ..Default::default()
            });
        });
    }

    pub async fn set_download_login(
        self: &Arc<Self>,
        id: &str,
        user: &str,
        pass: &str,
        remember: bool,
    ) -> Result<()> {
        let rec = self.record(id)?;
        if remember {
            self.remember_login(&rec.url, user, pass);
        }
        self.with_entry(id, |e| {
            e.rec.login_user = user.trim().to_string();
            e.rec.login_secret = crate::secret::protect(pass).unwrap_or_else(|| pass.to_string());
        });
        self.mark_dirty();
        self.save_needed.store(true, Ordering::Relaxed);
        if matches!(rec.status, Status::Failed | Status::Paused) {
            self.resume(id).await?;
        }
        Ok(())
    }

    fn auth_header(&self, rec: &DownloadRecord) -> Option<HeaderValue> {
        use base64::Engine;
        let u = url::Url::parse(&rec.url).ok()?;
        if u.scheme() != "https" {
            return None;
        }
        let (kind, user, pass) = if !rec.login_user.is_empty() {
            let pass = if rec.login_secret.starts_with(crate::secret::PREFIX) {
                crate::secret::unprotect(&rec.login_secret).unwrap_or_default()
            } else {
                rec.login_secret.clone()
            };
            ("basic".to_string(), rec.login_user.clone(), pass)
        } else {
            let s = self.settings.read();
            if !s.logins_auto {
                return None;
            }
            let host = u.host_str()?;
            let l = s.site_logins.iter().find(|l| l.matches(host))?;
            (l.kind.clone(), l.user.clone(), l.password.clone())
        };
        let value = if kind == "bearer" {
            format!("Bearer {pass}")
        } else {
            format!(
                "Basic {}",
                base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"))
            )
        };
        let mut v = HeaderValue::from_str(&value).ok()?;
        v.set_sensitive(true);
        Some(v)
    }

    pub async fn stop_all(self: &Arc<Self>) {
        let ids: Vec<String> = self
            .entries
            .lock()
            .iter()
            .filter(|e| {
                matches!(e.rec.status, Status::Active | Status::Queued)
                    || (e.rec.kind == Kind::Torrent
                        && e.live.seeding
                        && !e.rec.torrent.as_ref().is_some_and(|t| t.user_paused))
            })
            .map(|e| e.rec.id.clone())
            .collect();
        for id in ids {
            let _ = self.pause(&id).await;
        }
    }

    async fn add_inner(self: &Arc<Self>, mut req: AddRequest) -> Result<String> {
        if self.settings.read().torrent_start_paused
            && (req.kind.as_deref() == Some("torrent")
                || req.torrent_file.is_some()
                || req.url.trim().to_ascii_lowercase().starts_with("magnet:"))
        {
            req.start_paused = true;
        }
        let settings = self.settings();
        let url = util::reddit_video_url(req.url.trim());
        if url.is_empty() && req.torrent_file.is_none() {
            bail!("enter a link to download");
        }
        let mut kind = match req.kind.as_deref() {
            Some("http") => Kind::Http,
            Some("media") => Kind::Media,
            Some("torrent") => Kind::Torrent,
            _ if req.torrent_file.is_some() => Kind::Torrent,
            _ => detect_kind(&url),
        };
        if req.archive.is_some() {
            kind = Kind::Http;
        }
        if kind == Kind::Torrent
            && req.torrent_file.is_none()
            && !req.cookies.is_empty()
            && (url.starts_with("http://") || url.starts_with("https://"))
        {
            let bytes = playback::fetch_torrent_bytes(
                &self.api_client,
                &url,
                &req.cookies,
                req.referrer.as_deref(),
                req.user_agent.as_deref(),
            )
            .await?;
            std::fs::create_dir_all(&self.paths.torrents)?;
            let file = self.paths.torrents.join(format!(
                "incoming-{}.torrent",
                uuid::Uuid::new_v4().simple()
            ));
            std::fs::write(&file, &bytes)?;
            req.torrent_file = Some(file.to_string_lossy().into_owned());
        }
        if settings.click_n_load
            && kind != Kind::Torrent
            && req.torrent_file.is_none()
            && crate::clicknload::is_crypter(&url)
        {
            let client = self.http.read().clone();
            match crate::clicknload::open_crypter(&client, &url).await {
                Ok(crate::clicknload::Opened::Links(links)) => {
                    self.push_pending(Pending::Batch {
                        batch: Box::new(crate::clicknload::batch_for(&url, links)),
                    });
                    return Ok(String::new());
                }
                Ok(crate::clicknload::Opened::Captcha(kind)) => {
                    self.captcha_needed(&url, kind, None);
                    bail!("this link-protection page asks you to solve a CAPTCHA ({kind}). Solve it in your browser and press its Click'n'Load button, and the links come here");
                }
                Ok(crate::clicknload::Opened::Nothing) => {
                    use tauri_plugin_opener::OpenerExt;
                    let _ = self.app.opener().open_url(&url, None::<&str>);
                    bail!("no download links were found on this link-protection page. It was opened in your browser: press its Click'n'Load button there, and the links come here");
                }
                Err(e) => tracing::warn!("could not read the link-protection page {url}: {e:#}"),
            }
        }
        if settings.https_only && kind != Kind::Torrent && util::insecure_link(&url) {
            bail!("this link is not encrypted (http://). Settings → Security → Only allow encrypted (HTTPS) links blocks it");
        }
        if settings.block_insecure_programs
            && kind == Kind::Http
            && util::insecure_link(&url)
            && req
                .filename
                .clone()
                .filter(|f| !f.trim().is_empty())
                .or_else(|| util::filename_from_url(&url))
                .is_some_and(|f| crate::security::is_program(std::path::Path::new(&f)))
        {
            bail!("this program comes from an unencrypted link (http://), where it could be swapped on the way. Settings → Security → Do not download programs from unencrypted links blocks it");
        }
        if kind == Kind::Torrent && settings.tor_enabled && settings.tor_block_torrents {
            bail!("torrents are blocked while downloads go through Tor, because BitTorrent would reveal your real IP address. Settings → Privacy");
        }
        if kind == Kind::Media && !settings.media_enabled {
            bail!("media downloads are disabled in Settings → Components");
        }
        if kind == Kind::Torrent && !settings.torrent_enabled {
            bail!("the torrent engine is disabled in Settings → Components");
        }
        let sha = normalize_sha(req.sha256.as_deref())?;
        let threads = req
            .threads
            .unwrap_or(settings.threads)
            .clamp(1, MAX_THREADS);
        let mut base_dir = req
            .dir
            .clone()
            .filter(|d| !d.trim().is_empty())
            .unwrap_or_else(|| settings.download_dir.clone());
        if base_dir.trim().is_empty() || !Path::new(base_dir.trim()).is_absolute() {
            base_dir = system_download_dir(&self.app);
        }
        if kind == Kind::Torrent
            && !settings.torrent_dir.is_empty()
            && util::same_dir(&base_dir, &settings.download_dir)
        {
            base_dir = settings.torrent_dir.clone();
        }
        let id = uuid::Uuid::new_v4().to_string();

        let mut rec = DownloadRecord {
            id: id.clone(),
            kind,
            url: url.clone(),
            threads,
            referrer: req.referrer.clone(),
            user_agent: req.user_agent.clone(),
            speed_limit: req.speed_limit.unwrap_or(0),
            sha256_expected: sha.clone(),
            hash_state: if sha.is_some() {
                HashState::Pending
            } else {
                HashState::None
            },
            status: if req.start_paused {
                Status::Paused
            } else {
                Status::Queued
            },
            ..blank_record(&url)
        };

        if let Some(pick) = req.archive.clone() {
            rec.cookie_header = cookie_header(&req.cookies, &url);
            self.place_archive_pick(
                &mut rec,
                pick,
                req.archive_folders,
                req.filename.clone(),
                &base_dir,
                &settings,
            )?;
        } else if kind == Kind::Http {
            rec.cookie_header = cookie_header(&req.cookies, &url);
            let mut headers = self.request_headers(&rec);
            let client = self.http.read().clone();
            let mut page_instead_of_file = false;
            let probed = async {
                let resolved = resolver::resolve(&client, &url).await?;
                let probe =
                    engine::probe_with_fallback(&client, &resolved.url, &mut headers).await?;
                if resolved.service.is_none() && is_html(probe.content_type.as_deref()) {
                    if let Some((target, file)) =
                        follow_download_page(&client, &resolved.url, &mut headers).await
                    {
                        tracing::info!("download page {url} leads to {target}");
                        if rec.referrer.is_none() {
                            rec.referrer = Some(url.clone());
                        }
                        rec.url = target.clone();
                        let filename = file
                            .filename
                            .clone()
                            .or_else(|| util::filename_from_url(&target));
                        return anyhow::Ok((
                            resolver::Resolved {
                                filename,
                                ..resolver::Resolved::direct(target, None)
                            },
                            file,
                        ));
                    }
                    page_instead_of_file = resolver::wanted_file_name(&url).is_some();
                }
                anyhow::Ok((resolved, probe))
            }
            .await;
            if page_instead_of_file {
                bail!("this link opens a web page instead of the file; open it in the browser and start the download there");
            }
            if headers.get(USER_AGENT).and_then(|v| v.to_str().ok()) == Some(engine::APP_USER_AGENT)
            {
                rec.user_agent = Some(engine::APP_USER_AGENT.to_string());
            }
            let mut name = req.filename.clone().filter(|n| !n.trim().is_empty());
            let mut content_type: Option<String> = None;
            match probed {
                Ok((resolved, probe)) => {
                    content_type = probe.content_type.clone();
                    let is_page = resolved.service.is_none()
                        && probe
                            .content_type
                            .as_deref()
                            .map(|c| c.starts_with("text/html"))
                            .unwrap_or(false)
                        && req.kind.as_deref() != Some("http");
                    if is_page && settings.media_enabled {
                        kind = Kind::Media;
                        rec.kind = Kind::Media;
                    } else {
                        name = name.or(resolved.filename).or(probe.filename);
                        rec.total = resolved.size.or(probe.total);
                        rec.resumable = probe.resumable;
                    }
                }
                Err(e) => {
                    tracing::warn!("probe failed for {url}: {e:#}");
                    name = name.or_else(|| util::filename_from_url(&url));
                }
            }
            if kind == Kind::Http {
                let mut name = util::sanitize_filename(&name.unwrap_or_else(|| "download".into()));
                if util::extension(&name).is_empty() {
                    if let Some(ext) = content_type
                        .as_deref()
                        .and_then(|ct| {
                            mime_guess::get_mime_extensions_str(
                                ct.split(';').next().unwrap_or(ct).trim(),
                            )
                        })
                        .and_then(|e| e.first())
                    {
                        name.push('.');
                        name.push_str(ext);
                    }
                }
                rec.category = util::category_for(&name);
                let dir = self.target_dir(
                    &base_dir,
                    rec.category,
                    settings.organize_by_category,
                    &name,
                );
                std::fs::create_dir_all(&dir).ok();
                let path = util::unique_path(&dir, &name);
                rec.name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or(name);
                rec.dir = dir.to_string_lossy().into_owned();
            }
        }

        if kind == Kind::Media {
            let quality = req
                .quality
                .clone()
                .unwrap_or_else(|| settings.media_quality.clone());
            rec.category = if quality.starts_with("audio") {
                Category::Music
            } else {
                Category::Video
            };
            let dir = self.target_dir(&base_dir, rec.category, settings.organize_by_category, "");
            std::fs::create_dir_all(&dir).ok();
            rec.dir = dir.to_string_lossy().into_owned();
            rec.name =
                util::media_title(req.page_title.as_deref(), &url).unwrap_or_else(|| url.clone());
            if req.audio_url.is_some() {
                rec.name = merged_name(&rec.name, req.filename.as_deref());
            }
            rec.sha256_expected = None;
            rec.hash_state = HashState::None;
            let cookies_file = if req.cookies.is_empty() {
                None
            } else {
                let path = self.paths.cookies.join(format!("{id}.txt"));
                media::write_cookie_file(&path, &req.cookies)?;
                Some(path.to_string_lossy().into_owned())
            };
            rec.media = Some(MediaOptions {
                quality,
                playlist: req.playlist,
                cookies_file,
                thumbnail: req.thumbnail.clone(),
                files: Vec::new(),
                filename: req.filename.clone().filter(|f| !f.trim().is_empty()),
                partials: Vec::new(),
                audio_url: req.audio_url.clone().filter(|a| a.starts_with("https://")),
                container: req
                    .container
                    .clone()
                    .filter(|c| crate::settings::CONTAINERS.contains(&c.as_str())),
                stream: req.stream,
            });
        }

        if kind == Kind::Torrent {
            rec.category = Category::Other;
            rec.dir = base_dir.clone();
            rec.name = req
                .page_title
                .clone()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| "Fetching metadata…".into());
            rec.total = req.total;
            rec.torrent = Some(TorrentOptions {
                info_hash: req.info_hash.clone(),
                source: url.clone(),
                torrent_file: req.torrent_file.clone(),
                only_files: req.only_files.clone(),
                trackers: req.trackers.clone(),
                user_paused: req.start_paused,
                ..Default::default()
            });
            rec.status = if req.start_paused {
                Status::Paused
            } else {
                Status::Active
            };
            rec.threads = 0;
        }

        self.entries.lock().insert(
            0,
            Entry {
                rec,
                live: Live {
                    silent: req.silent,
                    ..Default::default()
                },
                run: None,
            },
        );
        self.mark_dirty();
        if kind == Kind::Torrent {
            let this = self.clone();
            let id2 = id.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = this.add_torrent_task(&id2).await {
                    this.fail(&id2, format!("{e:#}"));
                }
            });
        } else {
            self.schedule();
        }
        self.emit_now();
        if !req.silent {
            if let Ok(rec) = self.record(&id) {
                let name = if rec.name.is_empty() {
                    rec.url.clone()
                } else {
                    rec.name.clone()
                };
                self.notify(Some(&id), "started", &name);
            }
        }
        Ok(id)
    }

    fn target_dir(&self, base: &str, cat: Category, organize: bool, name: &str) -> PathBuf {
        let base = PathBuf::from(base);
        if !organize {
            return base;
        }
        let s = self.settings();
        let ext = util::extension(name);
        if !ext.is_empty() {
            if let Some(c) = s
                .custom_categories
                .iter()
                .find(|c| c.extensions.contains(&ext))
            {
                return if c.folder.is_empty() {
                    base.join(safe_folder(&c.name))
                } else {
                    PathBuf::from(&c.folder)
                };
            }
        }
        if let Some(folder) = s.category_folders.get(category_key(cat)) {
            return PathBuf::from(folder);
        }
        base.join(category_folder_name(cat, &s.category_folder_language))
    }

    fn update_settings(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings> {
        let mut s = self.settings_copy();
        change(&mut s);
        let mut s = s.normalized();
        fill_download_dir(&self.app, &mut s);
        s.save(&self.paths.settings)?;
        *self.settings.write() = Arc::new(s.clone());
        Ok(s)
    }

    pub fn check_category_language(&self) {
        let s = self.settings();
        let lang = crate::i18n::resolve(&s.language);
        if s.category_folder_language.is_empty() {
            let _ = self.update_settings(|s| s.category_folder_language = lang);
            return;
        }
        if !s.organize_by_category
            || s.category_folder_language == lang
            || s.category_language_asked == lang
        {
            return;
        }
        let folders: Vec<(String, String)> = CATEGORIES
            .iter()
            .filter(|c| !s.category_folders.contains_key(category_key(**c)))
            .map(|c| {
                (
                    category_folder_name(*c, &s.category_folder_language),
                    category_folder_name(*c, &lang),
                )
            })
            .filter(|(a, b)| a != b)
            .collect();
        if folders.is_empty() {
            let _ = self.update_settings(|s| s.category_folder_language = lang);
            return;
        }
        self.push_pending(Pending::CategoryLanguage {
            from: s.category_folder_language.clone(),
            to: lang,
            folders,
        });
    }

    pub fn apply_category_language(&self, rename: bool) -> Result<usize> {
        let s = self.settings();
        let to = crate::i18n::resolve(&s.language);
        let from = s.category_folder_language.clone();
        let mut moved = 0;
        if rename {
            let base = PathBuf::from(&s.download_dir);
            for cat in CATEGORIES {
                if s.category_folders.contains_key(category_key(cat)) {
                    continue;
                }
                let old = base.join(category_folder_name(cat, &from));
                let new = base.join(category_folder_name(cat, &to));
                if old == new || !old.is_dir() || new.exists() {
                    continue;
                }
                let busy = self
                    .entries
                    .lock()
                    .iter()
                    .any(|e| e.run.is_some() && Path::new(&e.rec.dir).starts_with(&old));
                if busy || std::fs::rename(&old, &new).is_err() {
                    continue;
                }
                moved += 1;
                let swap = |p: &str| -> Option<String> {
                    Path::new(p)
                        .strip_prefix(&old)
                        .ok()
                        .map(|rest| new.join(rest).to_string_lossy().into_owned())
                };
                for e in self.entries.lock().iter_mut() {
                    if let Some(d) = swap(&e.rec.dir) {
                        e.rec.dir = d;
                    }
                    if let Some(m) = e.rec.media.as_mut() {
                        for f in m.files.iter_mut().chain(m.partials.iter_mut()) {
                            if let Some(n) = swap(f) {
                                *f = n;
                            }
                        }
                    }
                }
            }
            self.mark_dirty();
        }
        self.update_settings(|s| {
            if rename {
                s.category_folder_language = to.clone();
            }
            s.category_language_asked = to;
        })?;
        Ok(moved)
    }

    pub fn schedule(self: &Arc<Self>) {
        let (max, extra) = {
            let s = self.settings.read();
            if s.sequential {
                (1, 0)
            } else if s.quick_small_files {
                (s.max_concurrent as usize, SMALL_FILE_SLOTS)
            } else {
                (s.max_concurrent as usize, 0)
            }
        };
        let to_start: Vec<String> = {
            let entries = self.entries.lock();
            let small = |e: &Entry| extra > 0 && is_small_file(&e.rec);
            let running: Vec<bool> = entries
                .iter()
                .filter(|e| e.run.is_some() && e.rec.kind != Kind::Torrent)
                .map(small)
                .collect();
            let mut queued: Vec<&Entry> = entries
                .iter()
                .filter(|e| e.rec.status == Status::Queued && e.run.is_none())
                .collect();
            queued.sort_by_key(|e| e.rec.queue_order);
            let queued: Vec<(String, bool)> = queued
                .into_iter()
                .map(|e| (e.rec.id.clone(), small(e)))
                .collect();
            pick_queued(&running, queued, max, extra)
        };
        for id in to_start {
            self.start(&id);
        }
    }

    fn start(self: &Arc<Self>, id: &str) {
        let cancel = CancellationToken::new();
        let Some((kind, limit)) = self.with_entry(id, |e| {
            e.rec.status = Status::Active;
            e.rec.error = None;
            e.live = Live::default();
            let site_kb = if e.rec.speed_limit == 0 {
                self.settings
                    .read()
                    .site_limit(&e.rec.url)
                    .map(|l| l.speed_kb)
                    .unwrap_or(0)
            } else {
                e.rec.speed_limit
            };
            let limiter = Arc::new(Limiter::new(site_kb * 1024));
            e.run = Some(Running {
                cancel: cancel.clone(),
                progress: None,
                limiter: limiter.clone(),
                last_received: 0,
                last_tick: Instant::now(),
                ema: 0.0,
                handle: None,
                media_attempt: None,
                progress_base: 0,
                progress_total: None,
                peak: 0,
            });
            (e.rec.kind, limiter)
        }) else {
            return;
        };
        let this = self.clone();
        let id2 = id.to_string();
        let handle = tauri::async_runtime::spawn(async move {
            let result = match kind {
                Kind::Http | Kind::Media => this.clone().run_resilient(&id2, cancel, limit).await,
                Kind::Torrent => Ok(false),
            };
            this.on_finished(&id2, result).await;
        });
        self.with_entry(id, |e| {
            if let Some(r) = e.run.as_mut() {
                r.handle = Some(handle);
            }
        });
        self.mark_dirty();
    }

    async fn wait_for_host(&self, id: &str, secs: u64, cancel: &CancellationToken) -> bool {
        for left in (1..=secs.min(crate::engine::MAX_HOST_WAIT)).rev() {
            self.with_entry(id, |e| {
                e.live.phase = Some("waiting for host".into());
                e.live.speed = 0;
                e.live.eta = Some(left);
            });
            self.mark_dirty();
            tokio::select! {
                _ = cancel.cancelled() => return false,
                _ = tokio::time::sleep(Duration::from_secs(1)) => {}
            }
        }
        true
    }

    async fn run_resilient(
        self: Arc<Self>,
        id: &str,
        cancel: CancellationToken,
        limit: Arc<Limiter>,
    ) -> Result<bool> {
        const MAX_RECOVERIES: u32 = 8;
        const MAX_HOST_WAITS: u32 = 20;
        let mut recoveries = 0u32;
        let mut waits = 0u32;
        let mut refreshes = 0u32;
        loop {
            if !self.wait_for_adapter(id, &cancel).await {
                return Ok(false);
            }
            let rec = self.record(id)?;
            let result = match rec.kind {
                Kind::Media => self.clone().run_media(id, cancel.clone()).await,
                _ => {
                    self.clone()
                        .run_http(id, cancel.clone(), limit.clone())
                        .await
                }
            };
            let err = match result {
                Err(e) if !cancel.is_cancelled() => e,
                other => return other,
            };
            if crate::security::antivirus_error(&err).is_some() || recoveries >= MAX_RECOVERIES {
                return Err(err);
            }
            let failure = media::classify_failure(&format!("{err:#}"));
            if let media::Failure::Wait(secs) = failure {
                waits += 1;
                if waits > MAX_HOST_WAITS {
                    return Err(err);
                }
                tracing::info!(
                    "{} asks to wait {secs} s ({waits}/{MAX_HOST_WAITS})",
                    rec.url
                );
                if !self.wait_for_host(id, secs, &cancel).await {
                    return Ok(false);
                }
                continue;
            }
            if failure == media::Failure::Expired {
                refreshes += 1;
                if refreshes > 2 {
                    return Err(err);
                }
            }
            if failure == media::Failure::Other
                || (failure == media::Failure::Corrupt && rec.kind != Kind::Media)
            {
                return Err(err);
            }
            recoveries += 1;
            tracing::warn!(
                "{} failed ({failure:?}), recovering ({recoveries}/{MAX_RECOVERIES}): {err:#}",
                rec.url
            );
            if failure == media::Failure::Corrupt {
                self.discard_media_pieces(id).await;
            }
            if !self.wait_for_network(id, &rec.url, &cancel).await {
                return Ok(false);
            }
            let phase = if failure == media::Failure::Expired {
                "refreshing link"
            } else {
                "retrying"
            };
            self.with_entry(id, |e| {
                e.live.phase = Some(phase.into());
                e.live.speed = 0;
                e.live.eta = None;
            });
            self.mark_dirty();
            let pause = Duration::from_secs((2 * recoveries as u64).min(20));
            tokio::select! {
                _ = cancel.cancelled() => return Ok(false),
                _ = tokio::time::sleep(pause) => {}
            }
        }
    }

    async fn wait_for_adapter(&self, id: &str, cancel: &CancellationToken) -> bool {
        let mut announced = false;
        loop {
            let Some(ip) = self.settings.read().bind_ip() else {
                return !cancel.is_cancelled();
            };
            if crate::net::has_address(ip) {
                return !cancel.is_cancelled();
            }
            if !announced {
                announced = true;
                tracing::info!("waiting for the network adapter with {ip}");
                self.with_entry(id, |e| {
                    e.live.phase = Some("waiting for adapter".into());
                    e.live.speed = 0;
                    e.live.eta = None;
                });
                self.mark_dirty();
            }
            tokio::select! {
                _ = cancel.cancelled() => return false,
                _ = tokio::time::sleep(Duration::from_secs(3)) => {}
            }
        }
    }

    async fn wait_for_network(&self, id: &str, url: &str, cancel: &CancellationToken) -> bool {
        let origin = url::Url::parse(url)
            .ok()
            .filter(|u| matches!(u.scheme(), "http" | "https"))
            .map(|u| u.origin().ascii_serialization());
        let Some(origin) = origin else {
            return !cancel.is_cancelled();
        };
        let client = self.http.read().clone();
        let mut announced = false;
        loop {
            let reachable = tokio::select! {
                _ = cancel.cancelled() => return false,
                r = client.get(&origin).timeout(Duration::from_secs(8)).send() => r.is_ok(),
            };
            if reachable {
                return true;
            }
            if !announced {
                announced = true;
                self.with_entry(id, |e| {
                    e.live.phase = Some("waiting for network".into());
                    e.live.speed = 0;
                    e.live.eta = None;
                });
                self.mark_dirty();
            }
            tokio::select! {
                _ = cancel.cancelled() => return false,
                _ = tokio::time::sleep(Duration::from_secs(3)) => {}
            }
        }
    }

    async fn discard_media_pieces(&self, id: &str) {
        let Some((partials, files)) = self
            .with_entry(id, |e| {
                let m = e.rec.media.as_mut()?;
                Some((std::mem::take(&mut m.partials), m.files.clone()))
            })
            .flatten()
        else {
            return;
        };
        let mut targets = Vec::new();
        for p in partials.iter().filter(|p| !files.contains(p)) {
            targets.extend(media_leftovers(Path::new(p)));
        }
        let left = delete_paths(targets).await;
        if !left.is_empty() {
            tracing::warn!("could not discard {} broken media piece(s)", left.len());
        }
    }

    async fn on_finished(self: &Arc<Self>, id: &str, result: Result<bool>) {
        let mut notify: Option<(&str, String)> = None;
        self.with_entry(id, |e| {
            e.run = None;
            e.live.speed = 0;
            e.live.eta = None;
            e.live.connections = 0;
            match &result {
                Ok(true) => {
                    if e.rec.status != Status::Failed {
                        e.rec.status = Status::Completed;
                        e.rec.completed_at = Some(now_ms());
                        e.rec.error = None;
                        if let Some(t) = e.rec.total {
                            e.rec.downloaded = t;
                        }
                        e.rec.segments.clear();
                        e.live.phase = None;
                        notify = Some(("done", e.rec.name.clone()));
                    }
                }
                Ok(false) => {
                    if e.rec.status == Status::Active {
                        e.rec.status = Status::Paused;
                    }
                }
                Err(err) => {
                    if e.rec.status == Status::Active
                        && e.rec.kind == Kind::Http
                        && !e.rec.mirrors.is_empty()
                        && (e.rec.mirror_tries as usize) < e.rec.mirrors.len()
                        && crate::security::antivirus_error(err).is_none()
                    {
                        let old = std::mem::take(&mut e.rec.url);
                        e.rec.url = e.rec.mirrors.remove(0);
                        e.rec.mirrors.push(old);
                        e.rec.mirror_tries += 1;
                        e.rec.segments.clear();
                        e.rec.downloaded = 0;
                        e.rec.status = Status::Queued;
                        e.rec.error = Some(format!("{err:#} — trying the next mirror"));
                    } else if e.rec.status == Status::Active {
                        e.rec.status = Status::Failed;
                        if let Some(why) = crate::security::antivirus_error(err) {
                            e.rec.error = Some(why.to_string());
                            e.rec.scan_state = "threat".into();
                            e.rec.scan_detail = Some(why.to_string());
                            notify = Some(("threat", format!("{}: {why}", e.rec.name)));
                        } else if crate::security::access_denied(err) {
                            let why = "access denied: the file or folder may be open in another program or protected, or your antivirus may have blocked it";
                            e.rec.error = Some(format!("{why} ({err:#})"));
                            notify = Some(("failed", format!("{}: {why}", e.rec.name)));
                        } else {
                            e.rec.error = Some(format!("{err:#}"));
                            notify = Some(("failed", format!("{}: {err}", e.rec.name)));
                        }
                    }
                }
            }
        });
        if notify.as_ref().is_some_and(|(k, _)| *k == "done") {
            self.with_entry(id, |e| e.rec.mirror_tries = 0);
            self.apply_file_rules(id);
        }
        if let Some(rec) = self.with_entry(id, |e| e.rec.clone()) {
            if rec.status == Status::Completed {
                if let Some(c) = rec.media.as_ref().and_then(|m| m.cookies_file.clone()) {
                    let _ = std::fs::remove_file(c);
                }
                if notify.is_some() {
                    self.run_on_complete(&rec);
                    self.after_download(rec.clone());
                }
            }
        }
        if let Some((key, body)) = notify {
            self.notify(Some(id), key, &body);
        }
        self.mark_dirty();
        self.persist();
        self.schedule();
        self.emit_now();
    }

    fn fail(&self, id: &str, msg: String) {
        self.with_entry(id, |e| {
            e.rec.status = Status::Failed;
            e.rec.error = Some(msg);
            e.run = None;
        });
        self.mark_dirty();
        self.emit_now();
    }

    async fn run_http(
        self: Arc<Self>,
        id: &str,
        cancel: CancellationToken,
        limiter: Arc<Limiter>,
    ) -> Result<bool> {
        let rec = self.record(id)?;
        if let Some(pick) = rec.archive.clone() {
            self.with_entry(id, |e| e.live.phase = Some("connecting".into()));
            return self.run_archive_entry(id, rec, pick, cancel, limiter).await;
        }
        let settings = self.settings();
        let mut headers = self.request_headers(&rec);
        let client = self.http.read().clone();
        self.with_entry(id, |e| e.live.phase = Some("connecting".into()));

        let resolved = resolver::resolve(&client, &rec.url).await?;
        let mut probe = engine::probe_with_fallback(&client, &resolved.url, &mut headers).await?;
        if headers.get(USER_AGENT).and_then(|v| v.to_str().ok()) == Some(engine::APP_USER_AGENT) {
            self.with_entry(id, |e| {
                e.rec.user_agent = Some(engine::APP_USER_AGENT.to_string())
            });
        }
        if probe.total.is_none() {
            probe.total = resolved.size;
        }
        if probe
            .content_type
            .as_deref()
            .map(|c| c.starts_with("text/html"))
            .unwrap_or(false)
            && resolved.service.is_none()
            && !matches!(util::extension(&rec.name).as_str(), "html" | "htm")
        {
            if let Ok(resp) = client
                .get(resolved.url.as_str())
                .headers(headers.clone())
                .send()
                .await
            {
                if let Ok(html) = resp.text().await {
                    if let Some(kind) = crate::clicknload::captcha_in(&html) {
                        self.captcha_needed(&rec.url, kind, Some(id));
                        bail!("the site asks you to solve a CAPTCHA ({kind}) before it gives the file. Open the link in your browser, solve it there, and the browser extension sends the download here");
                    }
                }
            }
            bail!("the link opens a web page instead of a file (it may have expired or need a login). Try adding it from the browser extension");
        }
        let final_path = rec.path();
        let part = util::part_path(&final_path);
        let part_ok = tokio::fs::metadata(&part)
            .await
            .map(|m| Some(m.len()) == probe.total)
            .unwrap_or(false);
        let unchanged = match (&rec.validator, &probe.validator) {
            (Some(a), Some(b)) => a == b,
            _ => true,
        };
        let same_file = part_ok
            && unchanged
            && probe.total.is_some()
            && probe.total == rec.total
            && probe.resumable;
        let segments = if same_file {
            rec.segments.clone()
        } else {
            Vec::new()
        };
        let site_cap = settings
            .site_limit(&rec.url)
            .map(|l| l.max_connections)
            .filter(|m| *m > 0);
        let exception = settings.server_connections(&rec.url);
        let wanted = exception.unwrap_or(rec.threads);
        let mut threads = site_cap.map_or(wanted, |m| wanted.min(m).max(1));
        let growing =
            settings.auto_connections && site_cap.is_none() && exception.is_none() && threads > 1;
        if growing
            && settings.fast_start_big_files
            && probe.resumable
            && rec.threads == settings.threads
            && !self.global_limit.limited()
            && !limiter.limited()
        {
            let done = if same_file { rec.downloaded } else { 0 };
            threads = engine::fast_start(
                threads,
                probe.total.map(|t| t.saturating_sub(done)),
                settings.fast_start_min_mb as u64 * 1024 * 1024,
            );
        }
        let progress = Progress::new(probe.total, &segments, threads);
        if growing {
            progress.allow_growth(engine::GROW_CAP.max(threads));
        }
        self.with_entry(id, |e| {
            e.rec.total = probe.total;
            e.rec.resumable = probe.resumable;
            e.rec.validator = probe.validator.clone();
            if !same_file {
                e.rec.segments.clear();
                e.rec.downloaded = 0;
            }
            e.live.phase = Some("downloading".into());
            if let Some(r) = e.run.as_mut() {
                r.progress = Some(progress.clone());
                r.peak = 0;
                r.last_received = 0;
                r.last_tick = Instant::now();
            }
        });

        if !same_file && part.exists() {
            let _ = tokio::fs::remove_file(&part).await;
        }
        let job = Arc::new(engine::Job {
            client,
            url: probe.final_url.clone(),
            headers,
            part: part.clone(),
            resumable: probe.resumable,
            progress: progress.clone(),
            cancel,
            limiters: vec![self.global_limit.clone(), limiter],
            retries: settings.retries,
            transform: resolved.transform,
            if_range: probe.validator.clone(),
            max_request: None,
            window: None,
        });
        let done = engine::run(job).await;
        self.with_entry(id, |e| {
            e.rec.segments = progress.segments();
            e.rec.downloaded = progress.downloaded();
            if e.rec.total.is_none() {
                e.rec.total = progress.total();
            }
        });
        if !done? {
            return Ok(false);
        }

        let target = if final_path.exists() {
            util::unique_path(final_path.parent().unwrap_or(Path::new(".")), &rec.name)
        } else {
            final_path
        };
        if !part.exists() {
            bail!(
                "the file was removed right after it was downloaded, most likely by your antivirus"
            );
        }
        tokio::fs::rename(&part, &target)
            .await
            .with_context(|| format!("could not move the file into {}", target.display()))?;
        if let Some(n) = target.file_name() {
            let n = n.to_string_lossy().into_owned();
            self.with_entry(id, |e| e.rec.name = n);
        }
        self.verify_hash(id, &target).await;
        Ok(true)
    }

    pub async fn verify_hash(&self, id: &str, path: &Path) {
        let (expected, ask) = match self.with_entry(id, |e| e.rec.sha256_expected.clone()) {
            Some(exp) => (exp, self.settings.read().ask_sha256),
            None => return,
        };
        if expected.is_none() && !ask {
            return;
        }
        self.with_entry(id, |e| {
            e.rec.hash_state = HashState::Verifying;
            e.live.phase = Some("verifying".into());
        });
        self.emit_now();
        let p = path.to_path_buf();
        let actual = tokio::task::spawn_blocking(move || sha256_file(&p)).await;
        let actual = match actual {
            Ok(Ok(h)) => h,
            Ok(Err(e)) => {
                self.with_entry(id, |en| {
                    en.rec.hash_state = HashState::None;
                    en.rec.error = Some(format!("could not hash the file: {e:#}"));
                });
                return;
            }
            Err(_) => return,
        };
        let mut message = None;
        self.with_entry(id, |e| {
            e.live.phase = None;
            e.rec.sha256_actual = Some(actual.clone());
            match &expected {
                Some(exp) if exp.eq_ignore_ascii_case(&actual) => {
                    e.rec.hash_state = HashState::Ok;
                    message = Some(("hash_ok", e.rec.name.clone()));
                }
                Some(exp) => {
                    e.rec.hash_state = HashState::Mismatch;
                    e.rec.status = Status::Failed;
                    e.rec.error = Some(format!(
                        "SHA-256 mismatch: expected {exp}, got {actual}. The file may be corrupted or tampered with."
                    ));
                    message = Some(("hash_bad", e.rec.name.clone()));
                }
                None => e.rec.hash_state = HashState::Computed,
            }
        });
        if let Some((k, body)) = message {
            self.notify(Some(id), k, &body);
        }
        self.mark_dirty();
    }

    pub async fn set_expected_hash(self: &Arc<Self>, id: &str, hash: Option<String>) -> Result<()> {
        let sha = normalize_sha(hash.as_deref())?;
        let rec = self.record(id)?;
        self.with_entry(id, |e| {
            e.rec.sha256_expected = sha.clone();
            e.rec.hash_state = if sha.is_some() {
                HashState::Pending
            } else {
                HashState::None
            };
        });
        if rec.kind == Kind::Http && matches!(rec.status, Status::Completed | Status::Failed) {
            let path = rec.path();
            if path.is_file() {
                if rec.status == Status::Failed && rec.hash_state == HashState::Mismatch {
                    self.with_entry(id, |e| {
                        e.rec.status = Status::Completed;
                        e.rec.error = None;
                    });
                }
                self.verify_hash(id, &path).await;
            }
        }
        self.mark_dirty();
        self.emit_now();
        Ok(())
    }

    async fn run_media(self: Arc<Self>, id: &str, cancel: CancellationToken) -> Result<bool> {
        let rec = self.record(id)?;
        let settings = self.settings();
        let media = rec.media.clone().unwrap_or_default();
        if media::instagram_profile(&rec.url) {
            bail!("this is an Instagram profile, which cannot be downloaded as a whole. Open the post, reel or story you want and download that, or use the browser extension's list of the videos on the page")
        }
        self.with_entry(id, |e| e.live.phase = Some("preparing".into()));
        let app = self.app.clone();
        let exe = self
            .tools
            .ensure_ytdlp(move |p: ToolProgress| {
                let _ = app.emit(EVT_TOOLS, p);
            })
            .await
            .with_context(|| {
                if media::SYSTEM_TOOLS {
                    "yt-dlp is needed for this download"
                } else {
                    "could not install yt-dlp"
                }
            })?;

        let cached_title = (settings.media_reuse_info && rec.name == rec.url && !media.playlist)
            .then(|| self.tools.cached_info(&rec.url))
            .flatten()
            .and_then(|v| {
                v.get("title")
                    .and_then(serde_json::Value::as_str)
                    .map(|t| t.trim().to_string())
            })
            .filter(|t| !t.is_empty());
        if let Some(title) = cached_title {
            self.with_entry(id, |e| e.rec.name = title);
            self.dirty.store(true, Ordering::Relaxed);
        } else if rec.name == rec.url && !media.playlist {
            let this = self.clone();
            let id2 = id.to_string();
            let url = rec.url.clone();
            let youtube = media::is_youtube(&rec.url);
            let cookies = media.cookies_file.clone().filter(|_| !youtube);
            let browser = if youtube {
                String::new()
            } else {
                settings.cookies_from_browser.clone()
            };
            tokio::spawn(async move {
                let title = this
                    .tools
                    .probe(&url, cookies.as_deref().map(Path::new), &browser)
                    .await
                    .ok()
                    .map(|i| i.title.trim().to_string())
                    .filter(|t| !t.is_empty());
                if let Some(title) = title {
                    this.with_entry(&id2, |e| {
                        if e.rec.name == url {
                            e.rec.name = title;
                        }
                    });
                    this.dirty.store(true, Ordering::Relaxed);
                }
            });
        }

        let mut ffmpeg = self.tools.ffmpeg_location();
        if ffmpeg.is_none() && crate::media::ffmpeg_auto_install() {
            self.tool_notice(id, "need_ffmpeg");
            self.with_entry(id, |e| e.live.phase = Some("installing FFmpeg".into()));
            self.dirty.store(true, Ordering::Relaxed);
            let installed = self
                .tools
                .install_ffmpeg(self.tool_progress(id, "FFmpeg"), &cancel)
                .await;
            self.tool_finished(id);
            if cancel.is_cancelled() {
                return Ok(false);
            }
            match installed {
                Ok(()) => ffmpeg = self.tools.ffmpeg_location(),
                Err(e) => {
                    tracing::warn!("FFmpeg install failed: {e:#}");
                    self.toast(
                        "warning",
                        format!("FFmpeg could not be installed, so the video is saved in a lower quality: {e:#}"),
                    );
                }
            }
        }
        let mut js_runtime = self.tools.deno_location();
        if js_runtime.is_none() && media::is_youtube(&rec.url) && media::deno_auto_install() {
            self.tool_notice(id, "need_deno");
            self.with_entry(id, |e| e.live.phase = Some("installing Deno".into()));
            self.dirty.store(true, Ordering::Relaxed);
            let installed = self
                .tools
                .install_deno(self.tool_progress(id, "Deno"), &cancel)
                .await;
            self.tool_finished(id);
            if cancel.is_cancelled() {
                return Ok(false);
            }
            match installed {
                Ok(v) => {
                    tracing::info!("Deno {v} installed for YouTube");
                    js_runtime = self.tools.deno_location();
                }
                Err(e) => {
                    tracing::warn!("Deno install failed: {e:#}");
                    self.toast(
                        "warning",
                        format!(
                            "Deno could not be installed, so YouTube may download slowly: {e:#}"
                        ),
                    );
                }
            }
        }
        let has_ffmpeg = ffmpeg.is_some();

        if let Some(audio) = media.audio_url.clone() {
            let Some(ffmpeg) = ffmpeg else {
                bail!("joining the picture and sound of this video needs FFmpeg. Install it in Settings → Media")
            };
            let dest = util::unique_path(
                &PathBuf::from(&rec.dir),
                &merged_name(&rec.name, media.filename.as_deref()),
            );
            let this = self.clone();
            let id2 = id.to_string();
            let mut meter = media::SpeedMeter::default();
            let wants_h264 = media
                .container
                .clone()
                .unwrap_or_else(|| settings.media_container.clone())
                == "mp4-h264";
            let merged = media::merge(
                &ffmpeg,
                &rec.url,
                &audio,
                rec.referrer.as_deref(),
                rec.user_agent.as_deref(),
                &dest,
                cancel.clone(),
                move |ev| {
                    this.with_entry(&id2, |e| match ev {
                        MediaEvent::Progress { downloaded, .. } => {
                            e.rec.downloaded = downloaded;
                            e.live.speed = meter.sample(downloaded);
                            e.live.phase = Some("downloading".into());
                        }
                        MediaEvent::File(path) => {
                            if let Some(m) = e.rec.media.as_mut() {
                                m.files.push(path.to_string_lossy().into_owned());
                            }
                            if let Some(n) = path.file_name() {
                                e.rec.name = n.to_string_lossy().into_owned();
                                e.rec.category = util::category_for(&e.rec.name);
                            }
                            if let Ok(meta) = std::fs::metadata(&path) {
                                e.rec.total = Some(meta.len());
                                e.rec.downloaded = meta.len();
                            }
                        }
                        _ => {}
                    });
                    this.dirty.store(true, Ordering::Relaxed);
                },
            )
            .await;
            if matches!(merged, Ok(true)) && wants_h264 {
                self.ensure_h264(id, &ffmpeg, &cancel).await?;
            }
            return merged;
        }

        let base = MediaJob {
            exe,
            url: rec.url.clone(),
            dir: PathBuf::from(&rec.dir),
            quality: media.quality.clone(),
            container: media
                .container
                .clone()
                .unwrap_or_else(|| settings.media_container.clone()),
            playlist: media.playlist,
            fragments: rec.threads,
            rate_limit: if rec.speed_limit > 0 {
                rec.speed_limit
            } else {
                self.global_limit.rate() / 1024
            },
            ffmpeg,
            cookies_file: media.cookies_file.as_ref().map(PathBuf::from),
            cookies_browser: settings.cookies_from_browser.clone(),
            embed_metadata: settings.embed_metadata,
            embed_thumbnail: settings.embed_thumbnail,
            filename: media.filename.clone(),
            js_runtime,
            local_info: None,
            referer: rec.referrer.clone().filter(|_| media.stream),
            user_agent: rec.user_agent.clone().filter(|_| media.stream),
        };
        let mut base = base;
        let has_cookies = base.cookies_file.is_some() || !base.cookies_browser.trim().is_empty();
        let youtube = media::is_youtube(&rec.url);
        let mut attempts: Vec<bool> = match (has_cookies, youtube) {
            (false, _) => vec![false],
            (true, true) => vec![false, true],
            (true, false) => vec![true, false],
        };
        let mut scratch: Vec<PathBuf> = Vec::new();
        if !media.playlist {
            let mut first = base.clone();
            if !attempts[0] {
                first.cookies_file = None;
                first.cookies_browser = String::new();
            }
            match self
                .clone()
                .fetch_media_direct(id, &first, &cancel, &mut scratch)
                .await
            {
                Ok(Some(info)) => {
                    base.local_info = Some(info);
                    attempts = vec![attempts[0]];
                }
                Ok(None) => {}
                Err(_) if cancel.is_cancelled() => {
                    remove_scratch(&scratch).await;
                    return Ok(false);
                }
                Err(e) => {
                    tracing::info!("downloading {} with yt-dlp instead: {e:#}", rec.url);
                    remove_scratch(&scratch).await;
                    scratch.clear();
                }
            }
            self.with_entry(id, |e| {
                if let Some(r) = e.run.as_mut() {
                    r.progress = None;
                    r.progress_base = 0;
                    r.progress_total = None;
                }
                e.rec.segments.clear();
                e.live.phase = Some(
                    if base.local_info.is_some() {
                        "merging"
                    } else {
                        "preparing"
                    }
                    .into(),
                );
            });
        }
        let mut result = Ok(false);
        for (n, with_cookies) in attempts.iter().copied().enumerate() {
            let mut job = base.clone();
            if !with_cookies {
                job.cookies_file = None;
                job.cookies_browser = String::new();
            }
            loop {
                let attempt = cancel.child_token();
                job.fragments = self.record(id).map(|r| r.threads).unwrap_or(job.fragments);
                let fragments = job.fragments;
                self.with_entry(id, |e| {
                    if let Some(r) = e.run.as_mut() {
                        r.media_attempt = Some((attempt.clone(), fragments));
                    }
                });
                let this = self.clone();
                let id2 = id.to_string();
                let media = media.clone();
                let mut last_index: Option<u32> = None;
                let mut totals = media::MediaTotals::default();
                let mut meter = media::SpeedMeter::default();
                let local = job.local_info.is_some();
                result = media::run(job.clone(), attempt.clone(), move |ev| {
                    this.with_entry(&id2, |e| match ev {
                        MediaEvent::Progress {
                            downloaded,
                            total,
                            estimate,
                            speed,
                            eta,
                            index,
                            count,
                        } => {
                            if index != last_index {
                                totals = media::MediaTotals::default();
                                meter = media::SpeedMeter::default();
                                last_index = index;
                            }
                            if local {
                                e.live.phase = Some("merging".into());
                                return;
                            }
                            let (shown, size) = totals.update(downloaded, total, estimate);
                            e.rec.downloaded = shown;
                            e.rec.total = size;
                            let measured = meter.sample(shown);
                            e.live.speed = if measured > 0 {
                                measured
                            } else {
                                speed.unwrap_or(0)
                            };
                            e.live.eta = match size {
                                Some(t) if e.live.speed > 0 => {
                                    Some(t.saturating_sub(shown) / e.live.speed)
                                }
                                _ => eta,
                            };
                            e.live.item_index = index;
                            e.live.item_count = count;
                            e.live.phase = Some("downloading".into());
                            e.live.connections = e.rec.threads;
                        }
                        MediaEvent::Size(size) => {
                            if !media.playlist {
                                totals.set_exact(size);
                            }
                        }
                        MediaEvent::Plan(parts) => {
                            if !media.playlist {
                                totals.set_plan(parts);
                            }
                        }
                        MediaEvent::Phase(p) => {
                            e.live.phase = Some(p);
                            e.live.speed = 0;
                            e.live.eta = None;
                        }
                        MediaEvent::Title(t) => {
                            if !media.playlist && !t.is_empty() {
                                e.rec.name = t;
                            }
                        }
                        MediaEvent::Destination(path) => {
                            if let Some(m) = e.rec.media.as_mut() {
                                let p = path.to_string_lossy().into_owned();
                                if !m.partials.contains(&p) {
                                    m.partials.push(p);
                                }
                            }
                        }
                        MediaEvent::File(path) => {
                            if let Some(m) = e.rec.media.as_mut() {
                                m.files.push(path.to_string_lossy().into_owned());
                            }
                            if !media.playlist {
                                if let Some(n) = path.file_name() {
                                    e.rec.name = n.to_string_lossy().into_owned();
                                    e.rec.category = util::category_for(&e.rec.name);
                                }
                                if let Some(parent) = path.parent() {
                                    e.rec.dir = parent.to_string_lossy().into_owned();
                                }
                                match e.rec.total {
                                    Some(t) if e.rec.downloaded > 0 => e.rec.downloaded = t,
                                    _ => {
                                        if let Ok(meta) = std::fs::metadata(&path) {
                                            e.rec.total = Some(meta.len());
                                            e.rec.downloaded = meta.len();
                                        }
                                    }
                                }
                            }
                        }
                    });
                    this.dirty.store(true, Ordering::Relaxed);
                })
                .await;
                self.with_entry(id, |e| {
                    if let Some(r) = e.run.as_mut() {
                        r.media_attempt = None;
                    }
                });
                if matches!(result, Ok(false)) && attempt.is_cancelled() && !cancel.is_cancelled() {
                    tracing::info!(
                        "restarting {} with {} connections",
                        rec.url,
                        self.record(id).map(|r| r.threads).unwrap_or(0)
                    );
                    continue;
                }
                break;
            }
            let retry = match &result {
                Err(e) if n + 1 < attempts.len() => {
                    let text = format!("{e:#}");
                    if with_cookies {
                        media::cookies_rejected(&text)
                    } else {
                        media::needs_sign_in(&text)
                    }
                }
                _ => false,
            };
            if !retry {
                break;
            }
            tracing::info!(
                "retrying {} {} cookies",
                rec.url,
                if with_cookies { "without" } else { "with" }
            );
            self.with_entry(id, |e| {
                e.rec.downloaded = 0;
                e.rec.total = None;
                e.live.speed = 0;
                e.live.phase = Some("preparing".into());
            });
        }
        remove_scratch(&scratch).await;
        if matches!(result, Ok(true)) && !media.playlist && !media.quality.starts_with("audio") {
            if let Some(ff) = base.ffmpeg.clone() {
                let file = self
                    .record(id)
                    .ok()
                    .and_then(|r| r.media.and_then(|m| m.files.last().cloned()))
                    .map(PathBuf::from)
                    .filter(|p| media::is_video_file(p));
                let check = |ff: PathBuf, p: PathBuf| async move {
                    tokio::task::spawn_blocking(move || media::has_video_stream(&ff, &p))
                        .await
                        .ok()
                        .flatten()
                };
                if let Some(path) = file {
                    if check(ff.clone(), path.clone()).await == Some(false) {
                        tracing::warn!("{} came without a picture, downloading it again", rec.url);
                        let _ = tokio::fs::remove_file(&path).await;
                        let gone = path.to_string_lossy().into_owned();
                        self.with_entry(id, |e| {
                            if let Some(m) = e.rec.media.as_mut() {
                                m.files.retain(|f| f != &gone);
                            }
                            e.rec.downloaded = 0;
                            e.rec.total = None;
                            e.live.phase = Some("preparing".into());
                        });
                        let mut job = base.clone();
                        job.local_info = None;
                        job.quality = media::SAFE_VIDEO.into();
                        if !attempts.last().copied().unwrap_or(false) {
                            job.cookies_file = None;
                            job.cookies_browser = String::new();
                        }
                        let this = self.clone();
                        let id2 = id.to_string();
                        let mut meter = media::SpeedMeter::default();
                        result = media::run(job, cancel.child_token(), move |ev| {
                            this.with_entry(&id2, |e| match ev {
                                MediaEvent::Progress {
                                    downloaded, total, ..
                                } => {
                                    e.rec.downloaded = downloaded;
                                    if total.is_some() {
                                        e.rec.total = total;
                                    }
                                    e.live.speed = meter.sample(downloaded);
                                    e.live.phase = Some("downloading".into());
                                }
                                MediaEvent::Phase(p) => e.live.phase = Some(p),
                                MediaEvent::File(path) => {
                                    if let Some(m) = e.rec.media.as_mut() {
                                        m.files.push(path.to_string_lossy().into_owned());
                                    }
                                    if let Some(n) = path.file_name() {
                                        e.rec.name = n.to_string_lossy().into_owned();
                                        e.rec.category = util::category_for(&e.rec.name);
                                    }
                                    if let Ok(meta) = std::fs::metadata(&path) {
                                        e.rec.total = Some(meta.len());
                                        e.rec.downloaded = meta.len();
                                    }
                                }
                                _ => {}
                            });
                            this.dirty.store(true, Ordering::Relaxed);
                        })
                        .await;
                        let again = self
                            .record(id)
                            .ok()
                            .and_then(|r| r.media.and_then(|m| m.files.last().cloned()))
                            .map(PathBuf::from)
                            .filter(|p| media::is_video_file(p));
                        if let (Ok(true), Some(p)) = (&result, again) {
                            if check(ff, p).await == Some(false) {
                                bail!("{} only sent the sound of this video, without the picture. Try again later, or sign in to the site in your browser and choose it in Settings → Media → Use cookies from browser", media::site_name(&rec.url));
                            }
                        }
                    }
                }
            }
        }
        if matches!(result, Ok(true))
            && !media.quality.starts_with("audio")
            && base.container == "mp4-h264"
        {
            if let Some(ff) = base.ffmpeg.clone() {
                self.ensure_h264(id, &ff, &cancel).await?;
            }
        }
        match result {
            Err(e) if !has_cookies && media::needs_sign_in(&format!("{e:#}")) => {
                bail!(
                    "{} only shows this to signed-in users. Sign in to it in your browser and download with the Multron Download Manager browser extension, or choose your browser in Settings → Media → Use cookies from browser ({e})",
                    media::site_name(&rec.url)
                )
            }
            Err(e) if media::needs_sign_in(&format!("{e:#}")) => {
                bail!(
                    "{} did not accept your sign-in. Make sure you are signed in to it in your browser, then open the video and download it with the browser extension's button while it plays ({e})",
                    media::site_name(&rec.url)
                )
            }
            Err(e)
                if !has_ffmpeg && e.to_string().contains("Requested format is not available") =>
            {
                bail!("this site only offers separate video and audio streams, which need FFmpeg. Install it in Settings → Media (Linux: sudo apt install ffmpeg / sudo dnf install ffmpeg-free)")
            }
            other => other,
        }
    }

    async fn ensure_h264(
        self: &Arc<Self>,
        id: &str,
        ffmpeg: &Path,
        cancel: &CancellationToken,
    ) -> Result<()> {
        let files: Vec<PathBuf> = self
            .record(id)
            .ok()
            .and_then(|r| r.media.map(|m| m.files))
            .unwrap_or_default()
            .into_iter()
            .map(PathBuf::from)
            .filter(|p| media::is_video_file(p) && p.is_file())
            .collect();
        for file in files {
            self.with_entry(id, |e| {
                e.live.phase = Some("converting".into());
                e.live.speed = 0;
                e.live.eta = None;
            });
            self.dirty.store(true, Ordering::Relaxed);
            let converted = media::to_h264(ffmpeg, &file, cancel).await.map_err(|e| {
                anyhow!(
                    "the video could not be converted to H.264 (Settings → Media → Format): {e:#}"
                )
            })?;
            let Some(new) = converted else {
                continue;
            };
            tracing::info!("converted {} to H.264", file.display());
            let old = file.to_string_lossy().into_owned();
            let fresh = new.to_string_lossy().into_owned();
            self.with_entry(id, |e| {
                if let Some(m) = e.rec.media.as_mut() {
                    for f in m.files.iter_mut().filter(|f| **f == old) {
                        *f = fresh.clone();
                    }
                }
                if file
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy() == e.rec.name)
                {
                    if let Some(n) = new.file_name() {
                        e.rec.name = n.to_string_lossy().into_owned();
                    }
                    if let Ok(meta) = std::fs::metadata(&new) {
                        e.rec.total = Some(meta.len());
                        e.rec.downloaded = meta.len();
                    }
                }
            });
            self.dirty.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    fn torrent_if_running(&self) -> Option<Arc<TorrentEngine>> {
        self.torrent_ready.read().clone()
    }

    fn engine_config(&self) -> EngineConfig {
        let s = self.settings();
        let filter = (s.ip_filter_enabled && self.paths.ip_filter.is_file())
            .then(|| self.paths.ip_filter.clone());
        EngineConfig {
            default_dir: PathBuf::from(&s.download_dir),
            state_dir: self.paths.torrent_state.clone(),
            port: s.torrent_port,
            dht: s.torrent_dht,
            upnp: s.torrent_upnp,
            utp: s.torrent_utp,
            lsd: s.torrent_lsd,
            ipv4_only: s.torrent_ipv4_only,
            peer_limit: s.torrent_peer_limit,
            download_kbps: s.torrent_download_limit,
            upload_kbps: s.torrent_upload_limit,
            trackers: s.extra_trackers.clone(),
            proxy: s.torrent_proxy.clone(),
            bind_interface: s.torrent_bind_interface.clone(),
            blocklist: if s.ip_filter_allow_mode {
                None
            } else {
                filter.clone()
            },
            allowlist: if s.ip_filter_allow_mode { filter } else { None },
            disable_trackers: s.torrent_disable_trackers,
            hide_client: s.torrent_hide_client,
            scrape: s.torrent_scrape,
            public_trackers: s.torrent_public_trackers,
            tracker_parallel: s.torrent_tracker_parallel,
        }
    }

    pub async fn torrent_engine(self: &Arc<Self>) -> Result<Arc<TorrentEngine>> {
        if !self.settings.read().torrent_enabled {
            bail!("the torrent engine is disabled in Settings → Components");
        }
        let mut guard = self.torrent.lock().await;
        if let Some(e) = guard.as_ref() {
            return Ok(e.clone());
        }
        let engine = TorrentEngine::start(self.engine_config(), self.api_client.clone())
            .await
            .map_err(|e| {
                *self.torrent_error.lock() = Some(format!("{e:#}"));
                e
            })?;
        let engine = Arc::new(engine);
        if let Some(w) = &engine.warning {
            self.toast("warning", w.clone());
        }
        *self.torrent_error.lock() = None;
        *guard = Some(engine.clone());
        *self.torrent_ready.write() = Some(engine.clone());
        drop(guard);
        self.purge_playback_cache(&engine).await;
        self.restore_torrents(&engine).await;
        Ok(engine)
    }

    pub fn torrent_error(&self) -> Option<String> {
        self.torrent_error.lock().clone()
    }

    async fn stop_torrent_engine(&self) {
        let mut guard = self.torrent.lock().await;
        if let Some(e) = guard.take() {
            *self.torrent_ready.write() = None;
            e.stop().await;
        }
    }

    pub async fn restart_torrent_engine(self: &Arc<Self>) {
        let was_running = self.torrent.lock().await.is_some();
        self.stop_torrent_engine().await;
        if was_running {
            if let Err(e) = self.torrent_engine().await {
                self.toast("error", format!("Torrent engine: {e:#}"));
            }
        }
    }

    async fn restore_torrents(&self, engine: &Arc<TorrentEngine>) {
        let recs: Vec<DownloadRecord> = self
            .entries
            .lock()
            .iter()
            .filter(|e| e.rec.kind == Kind::Torrent)
            .map(|e| e.rec.clone())
            .collect();
        for rec in recs {
            let Some(t) = rec.torrent.as_ref() else {
                continue;
            };
            let Some(hash) = t.info_hash.as_deref() else {
                continue;
            };
            if engine.handle(hash).is_some() {
                continue;
            }
            let file = self.paths.torrents.join(format!("{hash}.torrent"));
            let paused = t.user_paused || rec.status == Status::Paused;
            if let Err(e) = engine
                .restore(
                    Some(&file),
                    &t.source,
                    Path::new(&rec.dir),
                    t.only_files.clone(),
                    paused,
                )
                .await
            {
                tracing::warn!("could not restore torrent {hash}: {e:#}");
            }
        }
    }

    async fn add_torrent_task(self: &Arc<Self>, id: &str) -> Result<()> {
        let engine = self.torrent_engine().await?;
        let rec = self.record(id)?;
        let opts = rec.torrent.clone().unwrap_or_default();
        let src = match &opts.torrent_file {
            Some(f) => TorrentSource::File(PathBuf::from(f)),
            None => TorrentSource::Url(opts.source.clone()),
        };
        self.with_entry(id, |e| e.live.phase = Some("metadata".into()));
        self.emit_now();
        let hash = engine.resolve_hash(&src, opts.info_hash.as_deref()).await?;
        self.end_temporary_playback(&engine, &hash).await;
        let added = engine
            .add(
                &src,
                Some(&hash),
                Path::new(&rec.dir),
                opts.only_files.clone(),
                opts.user_paused,
                opts.trackers.clone(),
            )
            .await?;
        let torrent_file = match &added.torrent_bytes {
            Some(bytes) => {
                std::fs::create_dir_all(&self.paths.torrents).ok();
                let p = self
                    .paths
                    .torrents
                    .join(format!("{}.torrent", added.info_hash));
                std::fs::write(&p, bytes).ok();
                Some(p.to_string_lossy().into_owned())
            }
            None => opts.torrent_file.clone(),
        };
        self.with_entry(id, |e| {
            e.rec.name = added.name.clone();
            e.rec.total = Some(added.total);
            e.rec.dir = added.output_folder.to_string_lossy().into_owned();
            e.live.phase = None;
            if let Some(t) = e.rec.torrent.as_mut() {
                t.info_hash = Some(added.info_hash.clone());
                t.files = added.files.clone();
                t.torrent_file = torrent_file;
            }
        });
        self.mark_dirty();
        self.persist();
        self.emit_now();
        Ok(())
    }

    pub async fn torrent_details(
        self: &Arc<Self>,
        id: &str,
    ) -> Result<crate::torrent::TorrentDetails> {
        let rec = self.record(id)?;
        let t = rec.torrent.ok_or_else(|| anyhow!("not a torrent"))?;
        let hash = t
            .info_hash
            .ok_or_else(|| anyhow!("metadata is still being fetched"))?;
        let engine = self.torrent_engine().await?;
        engine.details(&hash, &t.trackers)
    }

    pub async fn torrent_set_files(self: &Arc<Self>, id: &str, files: Vec<usize>) -> Result<()> {
        let rec = self.record(id)?;
        let hash = rec
            .torrent
            .as_ref()
            .and_then(|t| t.info_hash.clone())
            .ok_or_else(|| anyhow!("metadata is still being fetched"))?;
        let engine = self.torrent_engine().await?;
        engine.set_only_files(&hash, &files).await?;
        let list = engine.files(&hash);
        self.with_entry(id, |e| {
            let completed = e.rec.status == Status::Completed;
            if let Some(t) = e.rec.torrent.as_mut() {
                t.only_files = Some(files.clone());
                t.files = list;
                if completed {
                    t.seed_done = false;
                }
            }
            if completed {
                e.rec.status = Status::Active;
                e.rec.completed_at = None;
            }
        });
        self.mark_dirty();
        Ok(())
    }

    fn torrent_advice(
        &self,
        engine: &Arc<TorrentEngine>,
        settings: &Settings,
        id: &str,
        hash: &str,
        extra: &[String],
        snap: &crate::torrent::Snapshot,
    ) -> Option<crate::torrent::SlowReason> {
        let mut all = self.torrent_slow.lock();
        if !settings.torrent_advice
            || snap.state != "live"
            || snap.finished
            || snap.download_speed >= SLOW_TORRENT
        {
            all.remove(id);
            return None;
        }
        let now = Instant::now();
        let slow = all.entry(id.to_string()).or_insert(SlowTorrent {
            since: now,
            looked: None,
            advice: None,
        });
        let age = now.duration_since(slow.since);
        let due = match slow.looked {
            None => age >= SLOW_ASK_AFTER,
            Some(at) => now.duration_since(at) >= SLOW_LOOK_EVERY,
        };
        if due {
            slow.looked = Some(now);
            let reason = engine.slow_reason(hash, extra, snap);
            if age >= SLOW_SAY_AFTER {
                slow.advice = reason;
            }
        }
        slow.advice
    }

    fn running_torrent(&self, id: &str) -> Result<(Arc<TorrentEngine>, String)> {
        let hash = self
            .record(id)?
            .torrent
            .and_then(|t| t.info_hash)
            .ok_or_else(|| anyhow!("metadata is still being fetched"))?;
        let engine = self
            .torrent_if_running()
            .ok_or_else(|| anyhow!("the torrent is not running"))?;
        Ok((engine, hash))
    }

    pub fn torrent_ask_again(&self, id: &str) -> Result<()> {
        let (engine, hash) = self.running_torrent(id)?;
        engine.ask_again(&hash)
    }

    pub fn torrent_add_peers(&self, id: &str, peers: &[String]) -> Result<usize> {
        let peers = peers
            .iter()
            .map(|p| p.trim())
            .filter(|p| !p.is_empty())
            .map(|p| {
                p.parse()
                    .map_err(|_| anyhow!("{p} is not an address like 203.0.113.5:6881"))
            })
            .collect::<Result<Vec<std::net::SocketAddr>>>()?;
        let (engine, hash) = self.running_torrent(id)?;
        engine.add_peers(&hash, &peers)
    }

    pub fn torrent_add_trackers(&self, id: &str, list: &[String]) -> Result<usize> {
        let new = crate::trackers::parse_list(&list.join("\n"));
        let added = self
            .with_entry(id, |e| {
                let t = e.rec.torrent.as_mut()?;
                let before = t.trackers.len();
                t.trackers.extend(new);
                crate::trackers::dedup(&mut t.trackers);
                Some(t.trackers.len() - before)
            })
            .flatten()
            .ok_or_else(|| anyhow!("download not found"))?;
        self.mark_dirty();
        Ok(added)
    }

    fn torrent_tick(self: &Arc<Self>, engine: &Arc<TorrentEngine>) {
        let settings = self.settings();
        let items: Vec<(String, String, u64, Vec<String>)> = self
            .entries
            .lock()
            .iter()
            .filter(|e| e.rec.kind == Kind::Torrent)
            .filter_map(|e| {
                let t = e.rec.torrent.as_ref()?;
                Some((
                    e.rec.id.clone(),
                    t.info_hash.clone()?,
                    e.rec.speed_limit,
                    t.trackers.clone(),
                ))
            })
            .collect();
        let mut to_pause = Vec::new();
        let mut to_resume = Vec::new();
        let mut finished_now = Vec::new();
        let mut to_web_seed = Vec::new();
        let mut changed = false;
        for (id, hash, limit, extra) in items {
            let Some(snap) = engine.snapshot(&hash) else {
                continue;
            };
            engine.keep_up(&hash, limit, &extra);
            let advice = self.torrent_advice(engine, &settings, &id, &hash, &extra, &snap);
            let stalled =
                snap.state == "live" && !snap.finished && snap.progress == 0 && snap.peers == 0;
            {
                let mut map = self.torrent_stalled.lock();
                if stalled {
                    let since = *map
                        .entry(id.clone())
                        .or_insert_with(std::time::Instant::now);
                    if since.elapsed() >= Duration::from_secs(WEB_SEED_AFTER_SECS) {
                        map.insert(
                            id.clone(),
                            std::time::Instant::now() + Duration::from_secs(3600),
                        );
                        to_web_seed.push(id.clone());
                    }
                } else {
                    map.remove(&id);
                }
            }
            self.with_entry(&id, |e| {
                let before = (
                    e.rec.status,
                    e.live.phase.clone(),
                    e.live.seeding,
                    e.rec.error.clone(),
                );
                let user_paused = e
                    .rec
                    .torrent
                    .as_ref()
                    .map(|t| t.user_paused)
                    .unwrap_or(false);
                e.rec.total = Some(snap.total);
                e.rec.downloaded = snap.progress;
                e.live.speed = snap.download_speed;
                e.live.upload_speed = snap.upload_speed;
                e.live.peers = snap.peers;
                e.live.advice = advice;
                e.live.connections = snap.peers;
                e.live.eta = (snap.download_speed > 0 && !snap.finished)
                    .then(|| snap.total.saturating_sub(snap.progress) / snap.download_speed.max(1));
                if let Some(t) = e.rec.torrent.as_mut() {
                    t.uploaded = snap.uploaded;
                }
                let was_complete = e.rec.completed_at.is_some();
                match snap.state.as_str() {
                    "error" => {
                        e.rec.status = Status::Failed;
                        e.rec.error = snap.error.clone();
                        e.live.seeding = false;
                    }
                    "paused" => {
                        e.live.seeding = false;
                        e.live.phase = None;
                        let queued = e.rec.torrent.as_ref().map(|t| t.queued).unwrap_or(false);
                        let seed_done = e.rec.torrent.as_ref().is_some_and(|t| t.seed_done);
                        let should_run = before.0 == Status::Active
                            && !snap.finished
                            && !queued
                            && !user_paused
                            && !seed_done;
                        if should_run {
                            to_resume.push(hash.clone());
                        }
                        e.rec.status = if should_run {
                            Status::Active
                        } else if snap.finished {
                            Status::Completed
                        } else if queued {
                            Status::Queued
                        } else {
                            Status::Paused
                        };
                    }
                    "live" => {
                        e.live.phase = None;
                        e.rec.error = None;
                        if snap.finished {
                            e.rec.status = Status::Completed;
                            e.live.seeding = true;
                            if !settings.seed_after_complete && !was_complete {
                                to_pause.push(hash.clone());
                                if let Some(t) = e.rec.torrent.as_mut() {
                                    t.seed_done = true;
                                }
                            }
                        } else {
                            e.rec.status = Status::Active;
                            e.live.seeding = false;
                            if was_complete {
                                e.rec.completed_at = None;
                                if let Some(t) = e.rec.torrent.as_mut() {
                                    t.seed_done = false;
                                }
                            }
                        }
                        if user_paused {
                            to_pause.push(hash.clone());
                        }
                    }
                    _ => {
                        e.live.phase = Some("checking".into());
                        if e.rec.status != Status::Paused {
                            e.rec.status = Status::Active;
                        }
                    }
                }
                if snap.finished && !was_complete {
                    e.rec.completed_at = Some(now_ms());
                    finished_now.push(e.rec.clone());
                }
                if before
                    != (
                        e.rec.status,
                        e.live.phase.clone(),
                        e.live.seeding,
                        e.rec.error.clone(),
                    )
                {
                    changed = true;
                }
            });
        }
        if changed {
            self.mark_dirty();
        }
        for rec in finished_now {
            self.notify(Some(&rec.id), "done", &rec.name);
            self.run_on_complete(&rec);
            self.after_download(rec);
            self.save_needed.store(true, Ordering::Relaxed);
        }
        for hash in to_pause {
            let engine = engine.clone();
            tauri::async_runtime::spawn(async move {
                if engine.handle(&hash).is_some_and(|h| h.live().is_some()) {
                    let _ = engine.pause(&hash).await;
                }
            });
        }
        for hash in to_resume {
            let engine = engine.clone();
            tauri::async_runtime::spawn(async move {
                let _ = engine.resume(&hash).await;
            });
        }
        for id in to_web_seed {
            let this = self.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = this.torrent_to_web_seeds(&id).await {
                    tracing::warn!("could not switch torrent {id} to its web seeds: {e:#}");
                }
            });
        }
    }

    async fn torrent_to_web_seeds(self: &Arc<Self>, id: &str) -> Result<()> {
        let rec = self.record(id)?;
        let Some(opts) = rec.torrent.clone() else {
            return Ok(());
        };
        let Some(file) = opts.torrent_file.as_deref() else {
            return Ok(());
        };
        let bytes = tokio::fs::read(file).await?;
        let files = crate::trackers::web_seed_files(&bytes);
        if files.is_empty() {
            return Ok(());
        }
        let multi_file = crate::trackers::Bencode::parse(&bytes)
            .and_then(|b| b.get("info").and_then(|i| i.get("files")).map(|_| ()))
            .is_some();
        let picked: Vec<(usize, &crate::trackers::WebSeedFile)> = files
            .iter()
            .enumerate()
            .filter(|(i, _)| opts.only_files.as_ref().is_none_or(|only| only.contains(i)))
            .collect();
        if picked.is_empty() {
            return Ok(());
        }
        if self.record(id).is_ok_and(|r| r.downloaded > 0) {
            return Ok(());
        }
        tracing::info!(
            "torrent {} has no peers; downloading {} files from its web seeds",
            rec.name,
            picked.len()
        );
        let base = PathBuf::from(&rec.dir);
        let mut requests = Vec::new();
        for (_, f) in picked {
            let mut dir = base.clone();
            let parts: Vec<String> = f
                .path
                .iter()
                .map(|p| crate::util::sanitize_filename(p))
                .filter(|p| !p.is_empty() && p != "." && p != "..")
                .collect();
            let Some((name, folders)) = parts.split_last() else {
                continue;
            };
            if multi_file {
                for folder in folders {
                    dir.push(folder);
                }
            }
            let placeholder = dir.join(name);
            requests.push((
                placeholder,
                AddRequest {
                    url: f.urls[0].clone(),
                    kind: Some("http".into()),
                    dir: Some(dir.to_string_lossy().into_owned()),
                    filename: Some(name.clone()),
                    total: Some(f.length),
                    mirrors: f.urls[1..].to_vec(),
                    tags: rec.tags.clone(),
                    allow_duplicate: true,
                    silent: self.settings().hide_add_download_window,
                    ..Default::default()
                },
            ));
        }
        if requests.is_empty() {
            return Ok(());
        }
        self.remove(id, false).await?;
        let placeholders: Vec<PathBuf> = requests.iter().map(|(p, _)| p.clone()).collect();
        let _ = tokio::task::spawn_blocking(move || {
            for p in placeholders {
                if util::holds_no_data(&p) {
                    let _ = std::fs::remove_file(&p);
                }
            }
        })
        .await;
        let mut added = 0usize;
        for (path, req) in requests {
            match self.add(req).await {
                Ok(_) => added += 1,
                Err(e) => tracing::warn!(
                    "web seed download of {} failed to start: {e:#}",
                    path.display()
                ),
            }
        }
        if added == 0 {
            return Ok(());
        }
        if !self.settings().hide_add_download_window {
            self.notify(None, "started", &format!("{} ({added})", rec.name));
        }
        self.emit_now();
        Ok(())
    }

    pub async fn pause(self: &Arc<Self>, id: &str) -> Result<()> {
        let rec = self.record(id)?;
        if rec.kind == Kind::Torrent {
            self.with_entry(id, |e| {
                if let Some(t) = e.rec.torrent.as_mut() {
                    t.user_paused = true;
                }
                if e.rec.status != Status::Completed {
                    e.rec.status = Status::Paused;
                }
            });
            if let Some(hash) = rec.torrent.and_then(|t| t.info_hash) {
                if let Some(engine) = self.torrent_if_running() {
                    engine.pause(&hash).await?;
                }
            }
        } else {
            self.with_entry(id, |e| {
                if matches!(e.rec.status, Status::Active | Status::Queued) {
                    e.rec.status = Status::Paused;
                }
                if let Some(r) = &e.run {
                    r.cancel.cancel();
                }
            });
        }
        self.mark_dirty();
        self.emit_now();
        Ok(())
    }

    pub async fn resume(self: &Arc<Self>, id: &str) -> Result<()> {
        let rec = self.record(id)?;
        if rec.kind == Kind::Torrent {
            self.with_entry(id, |e| {
                let finished = e.rec.completed_at.is_some();
                if let Some(t) = e.rec.torrent.as_mut() {
                    t.user_paused = false;
                    t.queued = false;
                    if finished && t.seed_done {
                        t.seed_override = true;
                    }
                    t.seed_done = false;
                }
                if e.rec.status != Status::Completed {
                    e.rec.status = Status::Active;
                }
                e.rec.error = None;
            });
            match rec.torrent.as_ref().and_then(|t| t.info_hash.clone()) {
                Some(hash) => {
                    let engine = self.torrent_engine().await?;
                    if engine.handle(&hash).is_none() {
                        self.restore_torrents(&engine).await;
                    }
                    engine.resume(&hash).await?;
                }
                None => {
                    let this = self.clone();
                    let id2 = id.to_string();
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) = this.add_torrent_task(&id2).await {
                            this.fail(&id2, format!("{e:#}"));
                        }
                    });
                }
            }
        } else {
            self.with_entry(id, |e| {
                if matches!(e.rec.status, Status::Paused | Status::Failed) && e.run.is_none() {
                    e.rec.status = Status::Queued;
                    e.rec.error = None;
                    if e.rec.hash_state == HashState::Mismatch {
                        e.rec.hash_state = HashState::Pending;
                        e.rec.segments.clear();
                        e.rec.downloaded = 0;
                    }
                }
            });
            self.schedule();
        }
        self.mark_dirty();
        self.emit_now();
        Ok(())
    }

    pub async fn remove(self: &Arc<Self>, id: &str, delete_files: bool) -> Result<()> {
        self.remove_with(id, delete_files, None, false).await
    }

    pub async fn remove_with(
        self: &Arc<Self>,
        id: &str,
        delete_files: bool,
        shred: Option<bool>,
        recycle: bool,
    ) -> Result<()> {
        let settings = self.settings();
        let recycle = delete_files && recycle;
        let shred = (delete_files && !recycle && shred.unwrap_or(settings.shred_downloads))
            .then_some(settings.shred_passes);
        let entry = {
            let mut entries = self.entries.lock();
            let idx = entries
                .iter()
                .position(|e| e.rec.id == id)
                .ok_or_else(|| anyhow!("download not found"))?;
            entries.remove(idx)
        };
        if let Some(run) = &entry.run {
            run.cancel.cancel();
        }
        let rec = entry.rec.clone();
        if rec.kind == Kind::Torrent {
            let mut engine_deleted = false;
            if let Some(hash) = rec.torrent.as_ref().and_then(|t| t.info_hash.clone()) {
                if let Ok(engine) = self.torrent_engine().await {
                    engine_deleted = engine
                        .remove(&hash, delete_files && shred.is_none() && !recycle)
                        .await
                        .is_ok();
                }
                let _ = std::fs::remove_file(self.paths.torrents.join(format!("{hash}.torrent")));
            }
            if delete_files
                && (shred.is_some() || recycle || !engine_deleted)
                && !rec.name.trim().is_empty()
            {
                let this = self.clone();
                let path = rec.path();
                tauri::async_runtime::spawn(async move {
                    if recycle {
                        this.recycle(vec![path]).await;
                    } else {
                        this.erase(vec![path], shred).await;
                    }
                });
            }
        } else {
            let handle = entry.run.and_then(|r| r.handle);
            let cookies = rec.media.as_ref().and_then(|m| m.cookies_file.clone());
            let this = self.clone();
            tauri::async_runtime::spawn(async move {
                if let Some(h) = handle {
                    let _ = h.await;
                }
                if let Some(c) = cookies {
                    let _ = tokio::fs::remove_file(c).await;
                }
                let path = rec.path();
                let mut targets = vec![util::part_path(&path)];
                let mut finished = Vec::new();
                if rec.archive.is_some() {
                    targets.push(inside::packed_path(&path));
                }
                if let Some(m) = rec.media.as_ref() {
                    for p in &m.partials {
                        targets.extend(media_leftovers(Path::new(p)));
                    }
                    if delete_files {
                        finished.extend(m.files.iter().map(PathBuf::from));
                    }
                }
                if delete_files
                    && (rec.status == Status::Completed || rec.status == Status::Failed)
                    && !rec.name.trim().is_empty()
                {
                    finished.push(path);
                }
                if recycle {
                    finished.sort();
                    finished.dedup();
                    targets.retain(|p| !finished.contains(p));
                    this.recycle(finished).await;
                } else {
                    targets.extend(finished);
                }
                targets.sort();
                targets.dedup();
                this.erase(targets, shred).await;
            });
        }
        self.mark_dirty();
        self.persist();
        self.schedule();
        self.emit_now();
        Ok(())
    }

    async fn recycle(&self, targets: Vec<PathBuf>) {
        let failed = recycle_paths(targets, crate::shred::to_recycle_bin).await;
        self.report_undeleted(&failed);
    }

    async fn erase(&self, targets: Vec<PathBuf>, shred: Option<u32>) {
        let Some(passes) = shred else {
            let failed = delete_paths(targets).await;
            self.report_undeleted(&failed);
            return;
        };
        let (done, failed) = crate::shred::shred_paths(targets, passes).await;
        if done.files > 0 {
            self.toast(
                "success",
                format!(
                    "Shredded {} file(s), {}, with {} pass(es). They cannot be recovered.",
                    done.files,
                    crate::unpack::size_text(done.bytes),
                    done.passes
                ),
            );
        }
        self.report_undeleted(&failed);
    }

    fn report_undeleted(&self, failed: &[PathBuf]) {
        if failed.is_empty() {
            return;
        }
        let names: Vec<String> = failed
            .iter()
            .filter_map(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .take(3)
            .collect();
        self.toast(
            "warning",
            format!(
                "Could not delete {} file(s) from disk: {} — close any program using it and delete it by hand.",
                failed.len(),
                names.join(", ")
            ),
        );
    }

    pub async fn pause_all(self: &Arc<Self>) {
        let ids: Vec<String> = self
            .entries
            .lock()
            .iter()
            .filter(|e| matches!(e.rec.status, Status::Active | Status::Queued))
            .map(|e| e.rec.id.clone())
            .collect();
        for id in ids {
            let _ = self.pause(&id).await;
        }
    }

    pub async fn resume_all(self: &Arc<Self>) {
        let ids: Vec<String> = self
            .entries
            .lock()
            .iter()
            .filter(|e| e.rec.status == Status::Paused)
            .map(|e| e.rec.id.clone())
            .collect();
        for id in ids {
            let _ = self.resume(&id).await;
        }
    }

    pub fn clear_finished(&self) {
        self.entries.lock().retain(|e| {
            !(e.rec.status == Status::Completed && !(e.rec.kind == Kind::Torrent && e.live.seeding))
        });
        self.mark_dirty();
        self.persist();
        self.emit_now();
    }

    pub fn set_threads(self: &Arc<Self>, id: &str, threads: u32) -> Result<()> {
        let threads = threads.clamp(1, MAX_THREADS);
        let relaunch = self
            .with_entry(id, |e| {
                e.rec.threads = threads;
                if let Some(p) = e.run.as_ref().and_then(|r| r.progress.as_ref()) {
                    p.set_target(threads);
                }
                e.run
                    .as_ref()
                    .and_then(|r| r.media_attempt.as_ref())
                    .is_some_and(|(_, n)| *n != threads)
            })
            .ok_or_else(|| anyhow!("download not found"))?;
        if relaunch {
            let this = self.clone();
            let id = id.to_string();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(1500)).await;
                this.with_entry(&id, |e| {
                    let wanted = e.rec.threads;
                    if let Some((attempt, n)) =
                        e.run.as_ref().and_then(|r| r.media_attempt.as_ref())
                    {
                        let downloading = e.live.phase.as_deref() == Some("downloading");
                        if *n != wanted && wanted == threads && downloading {
                            attempt.cancel();
                        }
                    }
                });
            });
        }
        self.mark_dirty();
        Ok(())
    }

    pub fn set_speed_limit(&self, id: &str, kib: u64) -> Result<()> {
        self.with_entry(id, |e| {
            e.rec.speed_limit = kib;
            if let Some(r) = &e.run {
                r.limiter.set_rate(kib * 1024);
            }
        })
        .ok_or_else(|| anyhow!("download not found"))?;
        self.mark_dirty();
        Ok(())
    }

    pub fn file_path(&self, id: &str) -> Result<PathBuf> {
        let rec = self.record(id)?;
        if rec.kind == Kind::Media {
            if let Some(f) = rec.media.as_ref().and_then(|m| m.files.last()) {
                let f = PathBuf::from(f);
                if f.exists() {
                    return Ok(f);
                }
                if let Some(found) = automation::find_by_media_id(&f) {
                    return Ok(found);
                }
            }
            if let Some(found) = automation::find_by_media_id(&rec.path()) {
                return Ok(found);
            }
        }
        let p = rec.path();
        if p.exists() {
            Ok(p)
        } else if util::part_path(&p).exists() {
            Ok(util::part_path(&p))
        } else {
            Ok(PathBuf::from(&rec.dir))
        }
    }

    pub async fn reload_ip_filter(self: &Arc<Self>, restart: bool) -> FilterStatus {
        let s = self.settings();
        let sources = vec![s.ip_filter_source.clone(), s.ip_filter_source_v6.clone()];
        let result = ipfilter::build(
            &self.api_client,
            &sources,
            &s.ip_filter_manual,
            &self.paths.ip_filter,
        )
        .await;
        let status = match result {
            Ok(rules) => FilterStatus {
                rules,
                loaded_at: Some(now_ms()),
                error: None,
            },
            Err(e) => FilterStatus {
                rules: self.filter_status.lock().rules,
                loaded_at: self.filter_status.lock().loaded_at,
                error: Some(format!("{e:#}")),
            },
        };
        *self.filter_status.lock() = status.clone();
        if restart && status.error.is_none() && s.ip_filter_enabled {
            self.restart_torrent_engine().await;
        }
        status
    }

    pub async fn background(self: Arc<Self>) {
        self.check_category_language();
        crate::clipboard::watch(self.clone());
        let s = self.settings();
        if s.ip_filter_enabled {
            let stale = std::fs::metadata(&self.paths.ip_filter)
                .and_then(|m| m.modified())
                .map(|t| {
                    t.elapsed().unwrap_or_default()
                        > Duration::from_secs(s.ip_filter_reload_days.max(1) as u64 * 86_400)
                })
                .unwrap_or(true);
            if stale {
                self.reload_ip_filter(false).await;
            } else if let Ok(text) = std::fs::read_to_string(&self.paths.ip_filter) {
                *self.filter_status.lock() = FilterStatus {
                    rules: text.lines().count(),
                    loaded_at: None,
                    error: None,
                };
            }
        }
        let has_torrents = self
            .entries
            .lock()
            .iter()
            .any(|e| e.rec.kind == Kind::Torrent);
        if has_torrents && s.torrent_enabled {
            if let Err(e) = self.torrent_engine().await {
                tracing::error!("torrent engine failed to start: {e:#}");
            }
        }
        if s.media_enabled {
            let this = self.clone();
            tauri::async_runtime::spawn(async move { this.keep_tools_updated().await });
        }
        self.schedule();

        let mut interval = tokio::time::interval(Duration::from_millis(500));
        let mut ticks: u64 = 0;
        loop {
            interval.tick().await;
            ticks += 1;
            self.tick();
            if let Some(engine) = self.torrent_if_running() {
                self.torrent_tick(&engine);
            }
            self.automation_tick(ticks);
            let stats = self.compute_global();
            let any_active = stats.active > 0 || stats.download_speed > 0 || stats.upload_speed > 0;
            if self.dirty.swap(false, Ordering::Relaxed) || any_active {
                self.emit_now();
            }
            self.emit_stats(&stats);
            crate::tray::set_progress(&self.app, stats.progress);
            if ticks % 4 == 0 {
                crate::tray::set_tooltip(&self.app, &stats);
            }
            if ticks % 10 == 0 && self.save_needed.swap(false, Ordering::Relaxed) {
                self.persist_in_background();
            }
            if any_active && ticks % 10 == 0 {
                self.save_needed.store(true, Ordering::Relaxed);
            }
        }
    }

    fn tick(&self) {
        let mut entries = self.entries.lock();
        for e in entries.iter_mut() {
            let Some(run) = e.run.as_mut() else { continue };
            let Some(p) = run.progress.clone() else {
                continue;
            };
            let now = Instant::now();
            let dt = now.duration_since(run.last_tick).as_secs_f64().max(0.001);
            let received = p.received.load(Ordering::Relaxed);
            let inst = received.saturating_sub(run.last_received) as f64 / dt;
            run.ema = if run.ema == 0.0 {
                inst
            } else {
                run.ema * 0.6 + inst * 0.4
            };
            run.last_received = received;
            run.last_tick = now;
            run.peak = run.peak.max(run.progress_base + p.downloaded());
            e.rec.downloaded = run.peak;
            if let Some(t) = run.progress_total.or(p.total()) {
                e.rec.total = Some(t);
            }
            e.rec.segments = p.segments();
            e.live.speed = run.ema as u64;
            e.live.connections = p.connections.load(Ordering::Relaxed);
            e.live.eta = match (e.rec.total, e.live.speed) {
                (Some(t), s) if s > 0 => Some(t.saturating_sub(e.rec.downloaded) / s),
                _ => None,
            };
        }
    }

    fn compute_global(&self) -> GlobalStats {
        let torrent = self.torrent_if_running().map(|t| t.status());
        let (mut down, mut up, mut active, mut queued) = (0u64, 0u64, 0usize, 0usize);
        let (mut done_bytes, mut total_bytes, mut unknown) = (0u64, 0u64, false);
        for e in self.entries.lock().iter() {
            match e.rec.status {
                Status::Active => active += 1,
                Status::Queued => queued += 1,
                _ => {}
            }
            let downloading = e.rec.status == Status::Active && !e.live.seeding;
            if downloading {
                let (got, size) = if e.live.tool_name.is_some() {
                    (e.live.tool_downloaded, e.live.tool_total)
                } else {
                    (e.rec.downloaded, e.rec.total)
                };
                match size {
                    Some(t) if t > 0 => {
                        done_bytes += got.min(t);
                        total_bytes += t;
                    }
                    _ => unknown = true,
                }
            }
            if e.rec.kind != Kind::Torrent {
                down += e.live.speed;
            }
        }
        if let Some(t) = &torrent {
            down += t.download_speed;
            up += t.upload_speed;
        }
        let progress = if total_bytes > 0 {
            OverallProgress::Fraction(done_bytes as f64 / total_bytes as f64)
        } else if unknown {
            OverallProgress::Unknown
        } else {
            OverallProgress::Idle
        };
        let stats = GlobalStats {
            download_speed: down,
            upload_speed: up,
            active,
            queued,
            progress,
            torrent,
            alt_speed: self.alt_active(),
            away: self.lifting_limits(),
        };
        *self.last_global.lock() = stats.clone();
        stats
    }

    fn media_busy(&self) -> bool {
        self.entries
            .lock()
            .iter()
            .any(|e| e.rec.kind == Kind::Media && e.run.is_some())
    }

    async fn keep_tools_updated(self: Arc<Self>) {
        crate::selfupdate::wait_for_startup_check().await;
        loop {
            let mut retry_soon = false;
            if self.settings().media_enabled {
                if self.media_busy() {
                    retry_soon = true;
                } else {
                    let s = self.settings();
                    if s.ytdlp_auto_update {
                        self.clone().auto_update_ytdlp().await;
                    }
                    if self.media_busy() {
                        retry_soon = true;
                    } else {
                        let app = self.app.clone();
                        if s.ffmpeg_auto_update {
                            match self
                                .tools
                                .update_ffmpeg(move |p| {
                                    let _ = app.emit(EVT_TOOLS, p);
                                })
                                .await
                            {
                                Ok(true) => tracing::info!("FFmpeg updated"),
                                Ok(false) => {}
                                Err(e) => {
                                    tracing::info!("FFmpeg update skipped: {e:#}");
                                    retry_soon = true;
                                }
                            }
                        }
                        let app = self.app.clone();
                        if s.deno_auto_update && !self.media_busy() {
                            match self
                                .tools
                                .update_deno(move |p| {
                                    let _ = app.emit(EVT_TOOLS, p);
                                })
                                .await
                            {
                                Ok(true) => tracing::info!("Deno updated"),
                                Ok(false) => {}
                                Err(e) => {
                                    tracing::info!("Deno update skipped: {e:#}");
                                    retry_soon = true;
                                }
                            }
                        }
                    }
                }
            }
            let wait = if retry_soon { 30 * 60 } else { 6 * 3600 };
            tokio::time::sleep(Duration::from_secs(wait)).await;
        }
    }

    async fn fetch_media_direct(
        self: Arc<Self>,
        id: &str,
        job: &MediaJob,
        cancel: &CancellationToken,
        scratch: &mut Vec<PathBuf>,
    ) -> Result<Option<PathBuf>> {
        self.with_entry(id, |e| e.live.phase = Some("metadata".into()));
        self.dirty.store(true, Ordering::Relaxed);
        let cached = self
            .settings()
            .media_reuse_info
            .then(|| self.tools.cached_info(&job.url))
            .flatten();
        let mut info = tokio::select! {
            _ = cancel.cancelled() => bail!("cancelled"),
            i = media::extract(job, cached.as_deref()) => i?,
        };
        let Some(formats) = media::direct_formats(&info) else {
            return Ok(None);
        };
        let settings = self.settings();
        let client = self.http.read().clone();
        let limiter = self
            .with_entry(id, |e| e.run.as_ref().map(|r| r.limiter.clone()))
            .flatten()
            .ok_or_else(|| anyhow!("download not found"))?;
        if let Some(wait) = media::available_in(&formats, media::unix_now()) {
            tokio::select! {
                _ = cancel.cancelled() => bail!("cancelled"),
                _ = tokio::time::sleep(wait) => {}
            }
        }
        let tools = &self.tools;
        let probed = futures_util::future::try_join_all(formats.iter().map(|format| {
            let client = client.clone();
            async move {
                let url = format["url"].as_str().unwrap_or_default().to_string();
                let headers = media::format_headers(format);
                let probe = engine::probe(&client, &url, &headers).await;
                if probe.is_err() {
                    tools.forget_info(&job.url);
                }
                probe.map(|probe| (format, headers, probe))
            }
        }))
        .await?;
        let sizes: Option<Vec<u64>> = probed.iter().map(|(_, _, p)| p.total).collect();
        let overall = sizes.as_ref().map(|s| s.iter().sum::<u64>());
        let mut base = 0u64;
        let mut local = Vec::new();
        for (format, headers, probe) in probed {
            let format_id = format["format_id"].as_str().unwrap_or("0").to_string();
            let safe: String = format_id
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            let part = job.dir.join(format!(".{id}.f{safe}.mdmpart"));
            scratch.push(part.clone());
            if part.exists() {
                let _ = tokio::fs::remove_file(&part).await;
            }
            if let Some(total) = probe.total {
                let p = part.clone();
                tokio::task::spawn_blocking(move || engine::ensure_space(&p, total)).await??;
            }
            let mut threads = self.record(id).map(|r| r.threads).unwrap_or(1);
            let (auto, fast, fast_min, default_threads) = {
                let s = self.settings.read();
                (
                    s.auto_connections,
                    s.fast_start_big_files,
                    s.fast_start_min_mb as u64 * 1024 * 1024,
                    s.threads,
                )
            };
            let growing = auto && threads > 1 && !youtube_cdn(&probe.final_url);
            if growing
                && fast
                && probe.resumable
                && threads == default_threads
                && !self.global_limit.limited()
                && !limiter.limited()
            {
                threads = engine::fast_start(threads, probe.total, fast_min);
            }
            let progress = Progress::new(probe.total, &[], threads);
            if growing {
                progress.allow_growth(engine::GROW_CAP.max(threads));
            }
            self.with_entry(id, |e| {
                e.rec.segments.clear();
                e.rec.downloaded = base;
                e.rec.total = overall.or(probe.total);
                e.live.phase = Some("downloading".into());
                if let Some(r) = e.run.as_mut() {
                    r.progress = Some(progress.clone());
                    r.progress_base = base;
                    r.progress_total = overall;
                    r.peak = base;
                    r.last_received = 0;
                    r.last_tick = Instant::now();
                }
            });
            let done = engine::run(Arc::new(engine::Job {
                client: client.clone(),
                url: probe.final_url.clone(),
                headers,
                part: part.clone(),
                resumable: probe.resumable,
                progress,
                cancel: cancel.clone(),
                limiters: vec![self.global_limit.clone(), limiter.clone()],
                retries: settings.retries,
                transform: None,
                if_range: probe.validator.clone(),
                max_request: youtube_cdn(&probe.final_url).then_some(8 << 20),
                window: None,
            }))
            .await?;
            if !done {
                bail!("cancelled");
            }
            base += probe.total.unwrap_or(0);
            local.push((format_id, part));
        }
        media::use_local_files(&mut info, &local);
        let info_path = job.dir.join(format!(".{id}.mdminfo.json"));
        scratch.push(info_path.clone());
        tokio::fs::write(&info_path, serde_json::to_vec(&info)?).await?;
        Ok(Some(info_path))
    }

    fn tool_progress(self: &Arc<Self>, id: &str, name: &'static str) -> impl Fn(ToolProgress) {
        let app = self.app.clone();
        let this = self.clone();
        let id = id.to_string();
        let last = Mutex::new((0u64, Instant::now()));
        move |p: ToolProgress| {
            let speed = {
                let mut l = last.lock();
                let secs = l.1.elapsed().as_secs_f64();
                if secs >= 0.2 {
                    let s = (p.downloaded.saturating_sub(l.0) as f64 / secs) as u64;
                    *l = (p.downloaded, Instant::now());
                    Some(s)
                } else {
                    None
                }
            };
            this.with_entry(&id, |e| {
                e.live.tool_name = Some(name.into());
                e.live.tool_downloaded = p.downloaded;
                e.live.tool_total = p.total;
                let step = if p.done { "extracting" } else { "installing" };
                e.live.phase = Some(format!("{step} {name}"));
                if p.done {
                    e.live.speed = 0;
                    e.live.eta = None;
                } else if let Some(s) = speed {
                    e.live.speed = s;
                    e.live.eta = p
                        .total
                        .filter(|_| s > 0)
                        .map(|t| t.saturating_sub(p.downloaded) / s);
                }
            });
            this.dirty.store(true, Ordering::Relaxed);
            let _ = app.emit(EVT_TOOLS, p);
        }
    }

    fn tool_finished(&self, id: &str) {
        self.with_entry(id, |e| {
            e.live.tool_name = None;
            e.live.tool_downloaded = 0;
            e.live.tool_total = None;
            e.live.speed = 0;
            e.live.eta = None;
            e.live.phase = Some("preparing".into());
        });
    }

    async fn auto_update_ytdlp(self: Arc<Self>) {
        if crate::media::SYSTEM_TOOLS {
            return;
        }
        let installed = self.tools.ytdlp_installed_version().await;
        let latest = match self.tools.latest_ytdlp_version().await {
            Ok(v) => v,
            Err(e) => {
                tracing::info!("yt-dlp update check failed: {e:#}");
                return;
            }
        };
        if installed.as_deref() == Some(latest.as_str()) {
            return;
        }
        if self.media_busy() && installed.is_some() {
            return;
        }
        let app = self.app.clone();
        match self
            .tools
            .install_ytdlp(move |p| {
                let _ = app.emit(EVT_TOOLS, p);
            })
            .await
        {
            Ok(v) => tracing::info!("yt-dlp updated to {v}"),
            Err(e) => tracing::warn!("yt-dlp update failed: {e:#}"),
        }
    }

    fn privacy_on_exit(&self) {
        let s = self.settings();
        if s.privacy_clear_history_on_exit {
            self.history.clear();
        }
        if s.privacy_clear_finished_on_exit {
            self.entries
                .lock()
                .retain(|e| e.rec.status != Status::Completed);
        }
        if s.privacy_clear_cookies_on_exit {
            if let Ok(dir) = std::fs::read_dir(&self.paths.cookies) {
                for entry in dir.flatten() {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }

    pub async fn shutdown(&self) {
        let runs: Vec<CancellationToken> = self
            .entries
            .lock()
            .iter()
            .filter_map(|e| e.run.as_ref().map(|r| r.cancel.clone()))
            .collect();
        for c in &runs {
            c.cancel();
        }
        if !runs.is_empty() {
            tokio::time::sleep(Duration::from_millis(600)).await;
        }
        self.tick();
        self.privacy_on_exit();
        self.persist();
        if let Some(engine) = self.torrent_if_running() {
            engine.stop().await;
        }
    }
}

fn is_waiting(e: &Entry) -> bool {
    e.rec.kind != Kind::Torrent && e.rec.status == Status::Queued && e.run.is_none()
}

#[cfg(test)]
pub fn blank_record_for_tests(url: &str) -> DownloadRecord {
    blank_record(url)
}

fn blank_record(url: &str) -> DownloadRecord {
    DownloadRecord {
        id: String::new(),
        kind: Kind::Http,
        url: url.to_string(),
        name: String::new(),
        dir: String::new(),
        category: Category::Other,
        status: Status::Queued,
        total: None,
        downloaded: 0,
        threads: crate::settings::DEFAULT_THREADS,
        resumable: false,
        segments: Vec::new(),
        created_at: now_ms(),
        completed_at: None,
        error: None,
        referrer: None,
        user_agent: None,
        cookie_header: None,
        speed_limit: 0,
        scan_state: String::new(),
        scan_detail: None,
        cloud_scanned_at: None,
        quarantined: false,
        type_mismatch: false,
        later: false,
        tags: Vec::new(),
        note: String::new(),
        mirrors: Vec::new(),
        mirror_tries: 0,
        signature: String::new(),
        auto_extract: None,
        extract_with: None,
        login_user: String::new(),
        login_secret: String::new(),
        extract_state: String::new(),
        extract_detail: None,
        cloud_state: String::new(),
        cloud_before: None,
        cloud_detail: None,
        queue_order: now_ms(),
        media: None,
        torrent: None,
        sha256_expected: None,
        sha256_actual: None,
        hash_state: HashState::None,
        validator: None,
        archive: None,
        category_override: None,
    }
}

fn media_leftovers(dest: &Path) -> Vec<PathBuf> {
    let mut out = vec![dest.to_path_buf()];
    let name = match dest.file_name() {
        Some(n) => n.to_string_lossy().into_owned(),
        None => return out,
    };
    for suffix in [".part", ".ytdl", ".temp"] {
        let mut s = dest.as_os_str().to_owned();
        s.push(suffix);
        out.push(PathBuf::from(s));
    }
    if let Some(dir) = dest.parent() {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if n.starts_with(&format!("{name}.part-Frag"))
                    || n.starts_with(&format!("{name}.temp"))
                {
                    out.push(e.path());
                }
            }
        }
    }
    out
}

async fn recycle_paths(
    paths: Vec<PathBuf>,
    recycle: fn(&Path) -> std::io::Result<()>,
) -> Vec<PathBuf> {
    let mut failed = Vec::new();
    for path in paths {
        let mut attempt = 0;
        loop {
            let target = path.clone();
            let result = tokio::task::spawn_blocking(move || recycle(&target)).await;
            match result {
                Ok(Ok(())) => break,
                result if attempt >= 6 => {
                    tracing::warn!(
                        "could not move {} to the Recycle Bin: {result:?}",
                        path.display()
                    );
                    failed.push(path);
                    break;
                }
                _ => {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }
    }
    failed
}

async fn delete_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut failed = Vec::new();
    for path in paths {
        let mut attempt = 0;
        loop {
            let result = match tokio::fs::symlink_metadata(&path).await {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e),
                Ok(m) if m.is_dir() => tokio::fs::remove_dir_all(&path).await,
                Ok(_) => tokio::fs::remove_file(&path).await,
            };
            match result {
                Ok(()) => break,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(e) if attempt >= 12 => {
                    tracing::warn!("could not delete {}: {e}", path.display());
                    failed.push(path);
                    break;
                }
                Err(_) => {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }
    }
    failed
}

fn restrict_to_user(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if dir.is_dir() {
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkCheck {
    Keep,
    Browser,
}

fn is_html(content_type: Option<&str>) -> bool {
    content_type.is_some_and(|c| c.trim_start().to_ascii_lowercase().starts_with("text/html"))
}

const DOWNLOAD_PAGE_HOPS: usize = 4;
const DOWNLOAD_PAGE_LIMIT: usize = 2 * 1024 * 1024;

async fn read_page(client: &reqwest::Client, url: &str, headers: &HeaderMap) -> Option<String> {
    let mut res = tokio::time::timeout(
        Duration::from_secs(20),
        client.get(url).headers(headers.clone()).send(),
    )
    .await
    .ok()?
    .ok()?
    .error_for_status()
    .ok()?;
    if !is_html(
        res.headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
    ) {
        return None;
    }
    let mut body = Vec::new();
    while let Ok(Ok(Some(chunk))) = tokio::time::timeout(Duration::from_secs(20), res.chunk()).await
    {
        body.extend_from_slice(&chunk);
        if body.len() >= DOWNLOAD_PAGE_LIMIT {
            break;
        }
    }
    Some(String::from_utf8_lossy(&body).into_owned())
}

async fn follow_download_page(
    client: &reqwest::Client,
    url: &str,
    headers: &mut HeaderMap,
) -> Option<(String, engine::ProbeResult)> {
    let wanted = resolver::wanted_file_name(url);
    let mut page = url.to_string();
    let mut seen = vec![page.clone()];
    for _ in 0..DOWNLOAD_PAGE_HOPS {
        let html = read_page(client, &page, headers).await?;
        let mut next_page = None;
        for target in resolver::download_page_targets(&html, &page, wanted.as_deref()) {
            if seen.contains(&target) {
                continue;
            }
            seen.push(target.clone());
            let mut next = headers.clone();
            if let Ok(v) = HeaderValue::from_str(&page) {
                next.insert(REFERER, v);
            }
            match engine::probe_with_fallback(client, &target, &mut next).await {
                Ok(probe) if !is_html(probe.content_type.as_deref()) => {
                    *headers = next;
                    let file = if util::web_link(&probe.final_url) {
                        probe.final_url.clone()
                    } else {
                        target
                    };
                    return Some((file, probe));
                }
                Ok(_) => {
                    next_page.get_or_insert(target);
                }
                Err(e) => {
                    tracing::debug!("download page link {target} did not answer as a file: {e:#}");
                    next_page.get_or_insert(target);
                }
            }
        }
        page = next_page?;
    }
    None
}

fn cookie_header(cookies: &[BrowserCookie], url: &str) -> Option<String> {
    let host = url::Url::parse(url).ok()?.host_str()?.to_ascii_lowercase();
    let parts: Vec<String> = cookies
        .iter()
        .filter(|c| {
            let d = c.domain.trim_start_matches('.').to_ascii_lowercase();
            host == d || host.ends_with(&format!(".{d}"))
        })
        .map(|c| format!("{}={}", c.name, c.value))
        .collect();
    (!parts.is_empty()).then(|| parts.join("; "))
}

pub async fn find_sha256(
    client: &reqwest::Client,
    url: &str,
    filename: Option<&str>,
) -> Option<(String, String)> {
    let parsed = url::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let mut base = parsed.clone();
    base.set_query(None);
    base.set_fragment(None);
    let file_url = base.to_string();
    let name = filename
        .map(str::to_string)
        .or_else(|| util::filename_from_url(url))?;
    let dir = base.join("./").ok()?;
    let mut candidates = vec![
        format!("{file_url}.sha256"),
        format!("{file_url}.sha256sum"),
        format!("{file_url}.sha256.txt"),
    ];
    for n in [
        "SHA256SUMS",
        "SHA256SUMS.txt",
        "sha256sums.txt",
        "sha256sum.txt",
        "checksums.txt",
    ] {
        if let Ok(u) = dir.join(n) {
            candidates.push(u.to_string());
        }
    }
    for c in candidates {
        let resp = match client.get(&c).timeout(Duration::from_secs(6)).send().await {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };
        if resp.content_length().unwrap_or(0) > 2 * 1024 * 1024 {
            continue;
        }
        let Ok(text) = resp.text().await else {
            continue;
        };
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        let hashes: Vec<(&str, &str)> = lines
            .iter()
            .filter_map(|l| {
                let token = l.split_whitespace().find(|t| util::is_sha256_hex(t))?;
                Some((token, *l))
            })
            .collect();
        if let Some((h, _)) = hashes.iter().find(|(_, l)| {
            l.split_whitespace()
                .any(|t| t.trim_start_matches('*').trim_start_matches("./") == name)
        }) {
            return Some((h.to_ascii_lowercase(), c));
        }
        if hashes.len() == 1
            && (c.ends_with(".sha256") || c.ends_with(".sha256sum") || c.ends_with(".sha256.txt"))
        {
            return Some((hashes[0].0.to_ascii_lowercase(), c));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn recycling_reports_only_the_files_that_stayed() {
        fn fake(p: &Path) -> std::io::Result<()> {
            if p.ends_with("stuck") {
                return Err(std::io::Error::other("in use"));
            }
            Ok(())
        }
        let failed = recycle_paths(vec!["gone".into(), "stuck".into()], fake).await;
        assert_eq!(failed, vec![PathBuf::from("stuck")]);
    }

    #[test]
    fn small_files_start_beside_the_queue_limit() {
        let q = |list: &[(&str, bool)]| -> Vec<(String, bool)> {
            list.iter().map(|(i, s)| (i.to_string(), *s)).collect()
        };
        let queued = q(&[("big1", false), ("s1", true), ("big2", false), ("s2", true)]);
        assert_eq!(
            pick_queued(&[false, false], queued.clone(), 2, 4),
            ["s1", "s2"]
        );
        assert_eq!(
            pick_queued(&[false, false], queued.clone(), 2, 0),
            Vec::<String>::new()
        );
        assert_eq!(pick_queued(&[], queued.clone(), 2, 0), ["big1", "s1"]);
        assert_eq!(
            pick_queued(&[true; 6], queued.clone(), 2, 4),
            Vec::<String>::new()
        );
        assert_eq!(
            pick_queued(&[true; 4], queued.clone(), 2, 4),
            ["big1", "s1"]
        );
        assert_eq!(
            pick_queued(&[true, false], queued, 2, 4),
            ["big1", "s1", "s2"]
        );

        let mut rec = blank_record("https://example.com/a.jpg");
        rec.total = Some(3 * 1024 * 1024);
        assert!(is_small_file(&rec));
        rec.total = Some(SMALL_FILE + 1);
        assert!(!is_small_file(&rec));
        rec.total = None;
        assert!(!is_small_file(&rec));
    }

    fn view(id: &str, downloaded: u64) -> DownloadView {
        let mut record = blank_record(&format!("https://example.com/{id}"));
        record.id = id.into();
        record.downloaded = downloaded;
        record.created_at = 0;
        record.queue_order = 0;
        DownloadView {
            record,
            live: Live::default(),
            queue_pos: None,
        }
    }

    #[test]
    fn an_older_save_never_overwrites_a_newer_one() {
        let dir = std::env::temp_dir().join(format!("multron-save-order-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("downloads.json");
        let written = Mutex::new(0);
        let newer = vec![view("b", 0).record];
        let older = vec![view("a", 0).record, view("b", 0).record];
        write_newer(&written, &db, 2, &newer);
        write_newer(&written, &db, 1, &older);
        let saved: Vec<DownloadRecord> =
            serde_json::from_slice(&std::fs::read(&db).unwrap()).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].id, "b");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sends_only_downloads_that_changed() {
        let mut sent = SentViews::default();
        let first = [view("a", 0), view("b", 0), view("c", 0)];
        assert_eq!(sent.update(&first), Changes::All);
        assert_eq!(sent.update(&first), Changes::None);
        let progress = [view("a", 0), view("b", 512), view("c", 0)];
        assert_eq!(sent.update(&progress), Changes::Some(vec![1]));
        let mut live = progress.clone();
        live[2].live.speed = 100;
        assert_eq!(sent.update(&live), Changes::Some(vec![2]));
        let removed = [live[0].clone(), live[2].clone()];
        assert_eq!(sent.update(&removed), Changes::All);
        let reordered = [removed[1].clone(), removed[0].clone()];
        assert_eq!(sent.update(&reordered), Changes::All);
        assert_eq!(sent.update(&reordered), Changes::None);
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "opens real download pages (VideoLAN, Eclipse, Apache)"]
    async fn live_download_pages_lead_to_files() {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()
            .unwrap();
        let ua = Settings::default().user_agent;
        let pages = [
            ("https://get.videolan.org/vlc/3.0.24/win64/vlc-3.0.24-win64.exe", "vlc-3.0.24-win64.exe"),
            ("https://get.videolan.org/vlc/3.0.24/macosx/vlc-3.0.24-universal.dmg", "vlc-3.0.24-universal.dmg"),
            ("https://www.eclipse.org/downloads/download.php?file=/oomph/epp/2025-09/R/eclipse-inst-jre-win64.exe", "eclipse-inst-jre-win64.exe"),
            ("https://www.apache.org/dyn/closer.lua/maven/maven-3/3.9.11/binaries/apache-maven-3.9.11-bin.zip", "apache-maven-3.9.11-bin.zip"),
            ("https://www.gezginler.net/indir/i/1740/x64/", ".exe"),
            ("https://www.gezginler.net/indir/i/2247/", ".exe"),
            ("https://www.gezginler.net/indir/i/4182/", ".exe"),
        ];
        for (page, name) in pages {
            let mut headers = HeaderMap::new();
            headers.insert(USER_AGENT, HeaderValue::from_str(&ua).unwrap());
            let (target, file) = follow_download_page(&client, page, &mut headers)
                .await
                .unwrap_or_else(|| panic!("no file found behind {page}"));
            println!(
                "{page}\n  -> {target} {:?} {:?} resumable={}",
                file.total, file.content_type, file.resumable
            );
            assert!(target.ends_with(name), "{target}");
            assert!(!is_html(file.content_type.as_deref()));
            assert!(file.total.unwrap_or(0) > 1_000_000);
        }
    }

    #[test]
    fn sha_normalization() {
        let h = "A".repeat(64);
        assert_eq!(normalize_sha(Some(&h)).unwrap(), Some("a".repeat(64)));
        assert_eq!(
            normalize_sha(Some(&format!("{h}  file.iso"))).unwrap(),
            Some("a".repeat(64))
        );
        assert!(normalize_sha(Some("abc")).is_err());
        assert_eq!(normalize_sha(Some("  ")).unwrap(), None);
    }

    #[test]
    fn cookies_for_host() {
        let c = vec![
            BrowserCookie {
                name: "a".into(),
                value: "1".into(),
                domain: ".example.com".into(),
                path: "/".into(),
                secure: false,
                http_only: false,
                expiration_date: None,
            },
            BrowserCookie {
                name: "b".into(),
                value: "2".into(),
                domain: "other.org".into(),
                path: "/".into(),
                secure: false,
                http_only: false,
                expiration_date: None,
            },
        ];
        assert_eq!(
            cookie_header(&c, "https://dl.example.com/x").as_deref(),
            Some("a=1")
        );
    }

    #[test]
    fn overall_progress_percent() {
        assert_eq!(OverallProgress::Fraction(0.456).percent(), Some(45));
        assert_eq!(OverallProgress::Fraction(1.2).percent(), Some(100));
        assert_eq!(OverallProgress::Unknown.percent(), None);
        assert_eq!(OverallProgress::Idle.percent(), None);
    }

    #[tokio::test]
    async fn deletes_unfinished_media_leftovers() {
        let dir = std::env::temp_dir().join(format!("mdm-del-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("Clip [abc].f137.mp4");
        for name in [
            "Clip [abc].f137.mp4.part",
            "Clip [abc].f137.mp4.ytdl",
            "Clip [abc].f137.mp4.part-Frag12",
            "Clip [abc].f137.mp4.part-Frag13.part",
            "keep.mp4",
        ] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let failed = delete_paths(media_leftovers(&dest)).await;
        assert!(failed.is_empty());
        let left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, vec!["keep.mp4".to_string()]);
        std::fs::remove_dir_all(&dir).ok();
    }
}

fn merged_name(name: &str, filename: Option<&str>) -> String {
    let chosen = filename
        .filter(|f| !f.trim().is_empty())
        .map(util::sanitize_filename)
        .unwrap_or_else(|| util::sanitize_filename(name));
    let stem = match chosen.rsplit_once('.') {
        Some((s, ext))
            if !s.is_empty()
                && ["mp4", "m4v", "mov", "mkv", "webm"]
                    .contains(&ext.to_ascii_lowercase().as_str()) =>
        {
            s.to_string()
        }
        _ => chosen,
    };
    let stem = if stem.trim().is_empty() {
        "video".to_string()
    } else {
        stem
    };
    format!("{stem}.mp4")
}

#[cfg(test)]
mod merged_name_tests {
    use super::merged_name;

    #[test]
    fn joined_videos_get_the_extension_name_and_mp4() {
        assert_eq!(
            merged_name("AQME-mk9vci_DFPZ", Some("ezilaclari_story_17950.mp4")),
            "ezilaclari_story_17950.mp4"
        );
        assert_eq!(
            merged_name("AQME-mk9vci_DFPZ", None),
            "AQME-mk9vci_DFPZ.mp4"
        );
        assert_eq!(merged_name("clip.webm", Some("")), "clip.mp4");
        assert_eq!(merged_name("my.story.v2", None), "my.story.v2.mp4");
    }
}
