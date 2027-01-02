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
use crate::home_guard::HomeGuard;
use crate::ipfilter::{self, FilterStatus};
use crate::media::{self, MediaEvent, MediaJob, ToolProgress, Tools};
use crate::model::*;
use crate::resolver;
use crate::settings::{Settings, MAX_THREADS};
use crate::torrent::{EngineConfig, TorrentEngine, TorrentSource};
use crate::util::{self, now_ms};

mod adding;
pub mod automation;
mod background;
mod clearing;
mod control;
mod finishing;
mod inside;
mod links;
mod logins;
mod media_run;
mod moving;
mod names;
mod network;
mod new_link;
mod places;
pub mod playback;
mod preferences;
mod queue;
mod running;
pub mod schedule;
mod torrent_tick;
mod torrents;
mod traces;
mod tracker;
mod views;
pub use automation::FeedView;

pub use adding::*;
use control::*;
pub use links::*;
use media_run::*;
use names::*;
pub(crate) use network::*;
pub use new_link::NewLink;
use preferences::*;
use queue::*;
pub use running::*;
use torrent_tick::*;
pub use views::*;

pub const EVT_DOWNLOADS: &str = "downloads://changed";
pub const EVT_DOWNLOADS_PATCH: &str = "downloads://patch";
pub const EVT_STATS: &str = "stats://global";
const EVT_SETTINGS: &str = "app://settings";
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
    NewLink {
        id: String,
        wanted: bool,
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

pub struct Manager {
    pub app: AppHandle,
    pub paths: Paths,
    settings: RwLock<Arc<Settings>>,
    entries: Mutex<Vec<Entry>>,
    http: RwLock<reqwest::Client>,
    api: RwLock<reqwest::Client>,
    pub global_limit: Arc<Limiter>,
    pub tools: Tools,
    torrent: tokio::sync::Mutex<Option<Arc<TorrentEngine>>>,
    torrent_ready: RwLock<Option<Arc<TorrentEngine>>>,
    torrent_error: Mutex<Option<String>>,
    pending: Mutex<Vec<Pending>>,
    pub protection: crate::protection::Protection,
    pub history: crate::extras::History,
    pub extensions: crate::extension_seen::Extensions,
    pub uninstall_requests: Mutex<std::collections::HashSet<String>>,
    pub pair_asked: Mutex<std::collections::HashSet<String>>,
    torrent_idle: Mutex<std::collections::HashMap<String, Instant>>,
    torrent_rechecking: Mutex<std::collections::HashSet<String>>,
    own_address: Mutex<(Option<Instant>, Option<std::net::IpAddr>)>,
    torrent_slow: Mutex<std::collections::HashMap<String, SlowTorrent>>,
    torrent_sent: Mutex<std::collections::HashMap<String, u64>>,
    torrent_clock: Mutex<TorrentClock>,
    torrent_waiting: Mutex<std::collections::HashMap<String, String>>,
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
    pace: Mutex<Pace>,
    persisting: Mutex<u64>,
    placing: tokio::sync::Mutex<()>,
    changing_settings: Mutex<()>,
    clearing: Arc<clearing::Clearing>,
    asking: Mutex<new_link::Asking>,
    moving: Mutex<std::collections::HashMap<String, Option<clearing::Farewell>>>,
    turns: Arc<crate::turns::Turns>,
    save_seq: AtomicU64,
    save_needed: AtomicBool,
    save_planned: AtomicBool,
    leaving: AtomicBool,
    last_global: Mutex<GlobalStats>,
    auto: Mutex<automation::AutoState>,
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
        media::forget_lookup_cookies(&paths.cookies);
        {
            let data = paths.data.clone();
            let trusted = settings.trusted_extensions.clone();
            std::thread::spawn(move || crate::nativehost::sync(&data, &trusted));
        }

        let mut entries: Vec<Entry> = crate::util::read_list_or_keep::<DownloadRecord>(&paths.db)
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
                crate::manager::automation::note_broken_unpacking(&mut rec);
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
        finishing::catch_up(&paths.data, &mut entries);
        finishing::delete_left_over(&paths.data, &entries);

        let api_client = build_api_client(&settings);
        let tools = Tools::new(paths.tools.clone(), api_client.clone());
        let protection = crate::protection::Protection::open(&paths.data);
        let history = crate::extras::History::open(&paths.data);
        crate::net::set_route(settings.media_proxy(), settings.tor_enabled);
        tools.set_verify(settings.verify_tools);
        crate::media::set_source_address(settings.bind_ip());
        crate::net::set_bind(settings.bind_ip());
        protection.prune(settings.cloud_history_days);
        automation::clean_unpacked(&paths.data);
        Ok(Arc::new(Self {
            app,
            global_limit: Arc::new(Limiter::new(settings.speed_limit * 1024)),
            http: {
                engine::REPLACE_SLOW.store(settings.replace_slow_connections, Ordering::Relaxed);
                RwLock::new(build_engine_client(&settings))
            },
            api: RwLock::new(api_client),
            tools,
            extensions: crate::extension_seen::Extensions::load(&paths.data),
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
            torrent_idle: Mutex::new(std::collections::HashMap::new()),
            torrent_rechecking: Mutex::new(std::collections::HashSet::new()),
            own_address: Mutex::new((None, None)),
            torrent_slow: Mutex::new(std::collections::HashMap::new()),
            torrent_sent: Mutex::new(std::collections::HashMap::new()),
            torrent_clock: Mutex::new(TorrentClock::default()),
            torrent_waiting: Mutex::new(std::collections::HashMap::new()),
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
            pace: Mutex::new(Pace::default()),
            persisting: Mutex::new(0),
            placing: tokio::sync::Mutex::new(()),
            changing_settings: Mutex::new(()),
            clearing: Arc::default(),
            asking: Mutex::default(),
            moving: Mutex::default(),
            turns: Arc::default(),
            save_seq: AtomicU64::new(0),
            save_needed: AtomicBool::new(false),
            save_planned: AtomicBool::new(false),
            leaving: AtomicBool::new(false),
            last_global: Mutex::new(GlobalStats::default()),
            auto: Mutex::new(automation::AutoState::default()),
        }))
    }

    fn with_entry<R>(&self, id: &str, f: impl FnOnce(&mut Entry) -> R) -> Option<R> {
        let mut entries = self.entries.lock();
        entries.iter_mut().find(|e| e.rec.id == id).map(f)
    }

    pub(crate) fn record(&self, id: &str) -> Result<DownloadRecord> {
        self.with_entry(id, |e| e.rec.clone())
            .ok_or_else(|| anyhow!("download not found"))
    }
}

#[cfg(test)]
mod names_tests;
#[cfg(test)]
mod tests;
