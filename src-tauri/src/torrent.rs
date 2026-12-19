use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use bytes::Bytes;
use librqbit::api::{Api, TorrentIdOrHash};
use librqbit::limits::LimitsConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, ConnectionOptions, DhtSessionConfig,
    ListenerMode, ListenerOptions, ManagedTorrent, PeerConnectionOptions, Session, SessionOptions,
    SessionPersistenceConfig, TorrentStats,
};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;

use crate::model::TorrentFile;
use crate::trackers::{self, ScrapeStats};
use crate::util::now_ms;

const SCRAPE_INTERVAL_SECS: u64 = 300;
const PEER_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const PEER_IDLE_TIMEOUT: Duration = Duration::from_secs(150);
const PEER_KEEP_ALIVE: Duration = Duration::from_secs(60);
const PUBLIC_TRACKERS_FILE: &str = "public-trackers.txt";
const PUBLIC_TRACKERS_MAX_AGE: Duration = Duration::from_secs(24 * 3600);

#[derive(Clone, Debug)]
pub struct EngineConfig {
    pub default_dir: PathBuf,
    pub state_dir: PathBuf,
    pub port: u16,
    pub dht: bool,
    pub upnp: bool,
    pub utp: bool,
    pub lsd: bool,
    pub ipv4_only: bool,
    pub peer_limit: u32,
    pub download_kbps: u64,
    pub upload_kbps: u64,
    pub trackers: Vec<String>,
    pub proxy: String,
    pub bind_interface: String,
    pub blocklist: Option<PathBuf>,
    pub allowlist: Option<PathBuf>,
    pub disable_trackers: bool,
    pub hide_client: bool,
    pub scrape: bool,
    pub public_trackers: bool,
    pub tracker_parallel: u32,
}

#[derive(Clone)]
pub enum TorrentSource {
    Url(String),
    File(PathBuf),
}

impl TorrentSource {
    fn to_add(&self) -> Result<AddTorrent<'static>> {
        Ok(match self {
            TorrentSource::Url(u) => AddTorrent::from_url(u.clone()),
            TorrentSource::File(p) => AddTorrent::from_bytes(
                std::fs::read(p).with_context(|| format!("could not read {}", p.display()))?,
            ),
        })
    }

    fn magnet(&self) -> Option<&str> {
        match self {
            TorrentSource::Url(u) if u.starts_with("magnet:") => Some(u),
            _ => None,
        }
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TorrentPreview {
    pub info_hash: String,
    pub name: String,
    pub total: u64,
    pub files: Vec<TorrentFile>,
    pub trackers: Vec<String>,
    pub private: bool,
    pub piece_length: Option<u64>,
    pub comment: Option<String>,
}

pub struct AddedTorrent {
    pub info_hash: String,
    pub name: String,
    pub files: Vec<TorrentFile>,
    pub total: u64,
    pub output_folder: PathBuf,
    pub torrent_bytes: Option<Bytes>,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct SourceRow {
    pub kind: String,
    pub details: String,
    pub status: String,
    pub peers: Option<u32>,
    pub seeds: Option<u32>,
    pub leechers: Option<u32>,
    pub completed: Option<u32>,
    pub next: Option<u64>,
    pub interval: Option<u64>,
    pub error: Option<String>,
    #[serde(skip)]
    next_at: i64,
    #[serde(skip)]
    in_flight: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PeerRow {
    pub addr: String,
    pub client: Option<String>,
    pub state: String,
    pub connection: Option<String>,
    pub downloaded: u64,
    pub uploaded: u64,
    pub errors: u64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FileRow {
    pub index: usize,
    pub name: String,
    pub length: u64,
    pub included: bool,
    pub progress: u64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PiecesInfo {
    pub count: u32,
    pub have: String,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct InfoTab {
    pub info_hash: String,
    pub name: String,
    pub total: u64,
    pub piece_length: Option<u64>,
    pub pieces: u32,
    pub private: bool,
    pub comment: Option<String>,
    pub created_by: Option<String>,
    pub creation_date: Option<i64>,
    pub save_path: String,
    pub magnet: String,
    pub trackers: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TorrentDetails {
    pub info: InfoTab,
    pub files: Vec<FileRow>,
    pub peers: Vec<PeerRow>,
    pub pieces: Option<PiecesInfo>,
    pub sources: Vec<SourceRow>,
    pub state: String,
    pub error: Option<String>,
    pub download_speed: u64,
    pub upload_speed: u64,
    pub uploaded: u64,
    pub progress: u64,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct SessionStatus {
    pub running: bool,
    pub download_speed: u64,
    pub upload_speed: u64,
    pub peers: u64,
    pub dht_enabled: bool,
    pub dht_nodes: Option<usize>,
    pub listen_port: Option<u16>,
    pub warning: Option<String>,
}

pub struct Snapshot {
    pub state: String,
    pub error: Option<String>,
    pub progress: u64,
    pub total: u64,
    pub uploaded: u64,
    pub finished: bool,
    pub download_speed: u64,
    pub upload_speed: u64,
    pub peers: u32,
}

pub trait ReadSeek: tokio::io::AsyncRead + tokio::io::AsyncSeek + Unpin + Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncSeek + Unpin + Send> ReadSeek for T {}

pub struct CreatedTorrent {
    pub bytes: Bytes,
    pub info_hash: String,
    pub name: String,
}

pub async fn create_torrent_file(
    path: &Path,
    trackers: Vec<String>,
    piece_kib: Option<u32>,
) -> Result<CreatedTorrent> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || build_torrent(&path, &trackers, piece_kib)).await?
}

struct SourceFile {
    path: PathBuf,
    parts: Vec<String>,
    len: u64,
}

fn utf8_name(p: &Path, part: &std::ffi::OsStr) -> Result<String> {
    part.to_str().map(String::from).ok_or_else(|| {
        anyhow!(
            "{} has a name that is not valid UTF-8, which a torrent cannot hold",
            p.display()
        )
    })
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<SourceFile>) -> Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .with_context(|| format!("could not read the folder {}", dir.display()))?
        .collect::<std::io::Result<_>>()?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let kind = e.file_type()?;
        let path = e.path();
        if kind.is_dir() {
            collect_files(root, &path, out)?;
        } else if kind.is_file() {
            let parts = path
                .strip_prefix(root)?
                .components()
                .map(|c| utf8_name(&path, c.as_os_str()))
                .collect::<Result<Vec<_>>>()?;
            let len = e.metadata()?.len();
            out.push(SourceFile { path, parts, len });
        }
    }
    Ok(())
}

fn auto_piece_length(total: u64) -> u64 {
    (total / 1500)
        .next_power_of_two()
        .clamp(256 * 1024, 16 * 1024 * 1024)
}

fn piece_hashes(files: &[SourceFile], piece_len: u64) -> Result<Vec<u8>> {
    use sha1::Digest;
    use std::io::Read;
    let mut pieces = Vec::new();
    let mut hasher = sha1::Sha1::new();
    let mut filled = 0u64;
    let mut buf = vec![0u8; 1 << 20];
    for f in files {
        let mut file = std::fs::File::open(&f.path)
            .with_context(|| format!("could not open {}", f.path.display()))?;
        let mut left = f.len;
        while left > 0 {
            let want = (buf.len() as u64).min(left).min(piece_len - filled) as usize;
            file.read_exact(&mut buf[..want]).with_context(|| {
                format!("{} changed while the torrent was made", f.path.display())
            })?;
            hasher.update(&buf[..want]);
            filled += want as u64;
            left -= want as u64;
            if filled == piece_len {
                pieces.extend_from_slice(&hasher.finalize_reset());
                filled = 0;
            }
        }
    }
    if filled > 0 {
        pieces.extend_from_slice(&hasher.finalize());
    }
    Ok(pieces)
}

fn bencode_bytes(out: &mut Vec<u8>, b: &[u8]) {
    out.extend_from_slice(b.len().to_string().as_bytes());
    out.push(b':');
    out.extend_from_slice(b);
}

fn bencode_int(out: &mut Vec<u8>, v: u64) {
    out.push(b'i');
    out.extend_from_slice(v.to_string().as_bytes());
    out.push(b'e');
}

fn build_torrent(
    path: &Path,
    trackers: &[String],
    piece_kib: Option<u32>,
) -> Result<CreatedTorrent> {
    use sha1::Digest;
    let meta =
        std::fs::metadata(path).with_context(|| format!("{} does not exist", path.display()))?;
    let name = utf8_name(
        path,
        path.file_name()
            .ok_or_else(|| anyhow!("{} has no name", path.display()))?,
    )?;
    let single = !meta.is_dir();
    let mut files = Vec::new();
    if single {
        files.push(SourceFile {
            path: path.to_path_buf(),
            parts: Vec::new(),
            len: meta.len(),
        });
    } else {
        collect_files(path, path, &mut files)?;
    }
    let total: u64 = files.iter().map(|f| f.len).sum();
    if total == 0 {
        bail!(
            "there is nothing to share in {}: it has no data",
            path.display()
        );
    }
    let piece_len = piece_kib
        .filter(|k| *k > 0)
        .map(|k| k as u64 * 1024)
        .unwrap_or_else(|| auto_piece_length(total));
    let pieces = piece_hashes(&files, piece_len)?;

    let mut info = vec![b'd'];
    if single {
        bencode_bytes(&mut info, b"length");
        bencode_int(&mut info, total);
    } else {
        bencode_bytes(&mut info, b"files");
        info.push(b'l');
        for f in &files {
            info.push(b'd');
            bencode_bytes(&mut info, b"length");
            bencode_int(&mut info, f.len);
            bencode_bytes(&mut info, b"path");
            info.push(b'l');
            for part in &f.parts {
                bencode_bytes(&mut info, part.as_bytes());
            }
            info.extend_from_slice(b"ee");
        }
        info.push(b'e');
    }
    bencode_bytes(&mut info, b"name");
    bencode_bytes(&mut info, name.as_bytes());
    bencode_bytes(&mut info, b"piece length");
    bencode_int(&mut info, piece_len);
    bencode_bytes(&mut info, b"pieces");
    bencode_bytes(&mut info, &pieces);
    info.push(b'e');
    let info_hash = hex::encode(sha1::Sha1::digest(&info));

    let trackers: Vec<&str> = trackers
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .collect();
    let mut out = vec![b'd'];
    if let Some(first) = trackers.first() {
        bencode_bytes(&mut out, b"announce");
        bencode_bytes(&mut out, first.as_bytes());
        bencode_bytes(&mut out, b"announce-list");
        out.push(b'l');
        for t in &trackers {
            out.push(b'l');
            bencode_bytes(&mut out, t.as_bytes());
            out.push(b'e');
        }
        out.push(b'e');
    }
    bencode_bytes(&mut out, b"created by");
    bencode_bytes(
        &mut out,
        format!("Multron Download Manager {}", env!("CARGO_PKG_VERSION")).as_bytes(),
    );
    bencode_bytes(&mut out, b"creation date");
    bencode_int(&mut out, (now_ms() / 1000).max(0) as u64);
    bencode_bytes(&mut out, b"encoding");
    bencode_bytes(&mut out, b"UTF-8");
    bencode_bytes(&mut out, b"info");
    out.extend_from_slice(&info);
    out.push(b'e');
    Ok(CreatedTorrent {
        bytes: Bytes::from(out),
        info_hash,
        name,
    })
}

pub struct TorrentEngine {
    pub session: Arc<Session>,
    api: Api,
    pub config: EngineConfig,
    pub warning: Option<String>,
    client: reqwest::Client,
    previews: Mutex<HashMap<String, Bytes>>,
    sources: Mutex<HashMap<String, HashMap<String, SourceRow>>>,
    public: Arc<Mutex<Vec<String>>>,
    pending_pauses: Arc<Mutex<HashSet<String>>>,
    rates: Mutex<HashMap<String, Rate>>,
    asked: Mutex<HashMap<String, Asked>>,
}

#[derive(Default)]
struct Asked {
    run: usize,
    trackers: HashSet<String>,
    since: Option<Instant>,
    retries: usize,
}

const LONELY_PEERS: u32 = 3;
const LONELY_ASK_AFTER: [Duration; 3] = [
    Duration::from_secs(4),
    Duration::from_secs(12),
    Duration::from_secs(30),
];
const LONELY_ASK_FOR: Duration = Duration::from_secs(25);
const LIST_RETRY_AFTER: [Duration; 3] = [
    Duration::from_secs(20),
    Duration::from_secs(120),
    Duration::from_secs(900),
];
const ASK_AGAIN_FOR: Duration = Duration::from_secs(60);
const RATE_WINDOW: Duration = Duration::from_secs(5);
const RATE_GAP: Duration = Duration::from_secs(30);
const RATE_STEP: Duration = Duration::from_millis(200);

#[derive(Default)]
struct Rate {
    samples: VecDeque<(Instant, u64, u64)>,
}

impl Rate {
    fn add(&mut self, now: Instant, down: u64, up: u64) -> (u64, u64) {
        if self
            .samples
            .back()
            .is_some_and(|(at, d, u)| down < *d || up < *u || now.duration_since(*at) > RATE_GAP)
        {
            self.samples.clear();
        }
        if self
            .samples
            .back()
            .is_none_or(|(at, ..)| now.duration_since(*at) >= RATE_STEP)
        {
            self.samples.push_back((now, down, up));
        }
        while self
            .samples
            .get(1)
            .is_some_and(|(at, ..)| now.duration_since(*at) >= RATE_WINDOW)
        {
            self.samples.pop_front();
        }
        let Some((since, d, u)) = self.samples.front() else {
            return (0, 0);
        };
        let secs = now.duration_since(*since).as_secs_f64();
        if secs < RATE_STEP.as_secs_f64() {
            return (0, 0);
        }
        (
            (down.saturating_sub(*d) as f64 / secs) as u64,
            (up.saturating_sub(*u) as f64 / secs) as u64,
        )
    }
}

fn is_checking(h: &ManagedTorrent) -> bool {
    matches!(
        h.stats().state,
        librqbit::TorrentStatsState::Initializing { .. }
    )
}

fn file_url(p: &Path) -> Option<String> {
    url::Url::from_file_path(p).ok().map(|u| u.to_string())
}

fn kbps(v: u64) -> Option<NonZeroU32> {
    NonZeroU32::new(v.saturating_mul(1024).min(u32::MAX as u64) as u32)
}

async fn new_session(cfg: &EngineConfig, port: u16) -> Result<Arc<Session>> {
    let listen_ip: SocketAddr = if cfg.ipv4_only {
        (Ipv4Addr::UNSPECIFIED, port).into()
    } else {
        (Ipv6Addr::UNSPECIFIED, port).into()
    };
    let trackers: HashSet<url::Url> = cfg
        .trackers
        .iter()
        .filter_map(|t| url::Url::parse(t.trim()).ok())
        .collect();
    let opts = SessionOptions {
        dht: cfg.dht.then(|| DhtSessionConfig {
            persistence: Some(librqbit::dht::DhtPersistenceConfig {
                config_filename: Some(cfg.state_dir.join("dht.json")),
                ..Default::default()
            }),
            ..Default::default()
        }),
        fastresume: true,
        persistence: Some(SessionPersistenceConfig::Json {
            folder: Some(cfg.state_dir.clone()),
        }),
        listen: Some(ListenerOptions {
            mode: if cfg.utp {
                ListenerMode::TcpAndUtp
            } else {
                ListenerMode::TcpOnly
            },
            listen_addr: listen_ip,
            enable_upnp_port_forwarding: cfg.upnp,
            ipv4_only: cfg.ipv4_only,
            ..Default::default()
        }),
        connect: Some(ConnectionOptions {
            proxy_url: (!cfg.proxy.trim().is_empty()).then(|| cfg.proxy.trim().to_string()),
            peer_opts: Some(PeerConnectionOptions {
                connect_timeout: Some(PEER_CONNECT_TIMEOUT),
                read_write_timeout: Some(PEER_IDLE_TIMEOUT),
                keep_alive_interval: Some(PEER_KEEP_ALIVE),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ratelimits: LimitsConfig {
            download_bps: kbps(cfg.download_kbps),
            upload_bps: kbps(cfg.upload_kbps),
        },
        blocklist_url: cfg.blocklist.as_deref().and_then(file_url),
        allowlist_url: cfg.allowlist.as_deref().and_then(file_url),
        trackers,
        peer_limit: Some(cfg.peer_limit.max(10) as usize),
        runtime_worker_threads: Some(disk_threads()),
        disable_local_service_discovery: !cfg.lsd,
        disable_trackers: cfg.disable_trackers,
        ipv4_only: cfg.ipv4_only,
        bind_device_name: (!cfg.bind_interface.trim().is_empty())
            .then(|| cfg.bind_interface.trim().to_string()),
        default_storage_factory: crate::torrent_paths::storage_factory(),
        client_name_and_version: Some(if cfg.hide_client {
            "BitTorrent".to_string()
        } else {
            format!("Multron Download Manager {}", env!("CARGO_PKG_VERSION"))
        }),
        ..Default::default()
    };
    crate::torrent_paths::remember_session_folders(&cfg.state_dir);
    Session::new_with_opts(cfg.default_dir.clone(), opts).await
}

fn disk_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get() * 2)
        .unwrap_or(8)
        .clamp(8, 32)
}

const FIRST_TRACKERS: [&str; 5] = [
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.demonii.com:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://tracker.torrent.eu.org:451/announce",
];
const ENOUGH_TRACKERS: usize = 5;

async fn refresh_public_trackers(
    client: &reqwest::Client,
    measure: bool,
    parallel: u32,
) -> Result<Vec<String>> {
    if measure {
        match trackers::find_fastest(client, parallel).await {
            Ok(found) if found.fastest.len() >= ENOUGH_TRACKERS => {
                tracing::info!(
                    "{} of {} public trackers answered",
                    found.answered,
                    found.checked
                );
                return Ok(found.fastest.into_iter().map(|t| t.url).collect());
            }
            Ok(_) => {}
            Err(e) => return Err(e),
        }
    }
    trackers::fetch_public_trackers(client).await
}

fn load_public_trackers(
    cfg: &EngineConfig,
    client: &reqwest::Client,
    into: Arc<Mutex<Vec<String>>>,
) {
    let file = cfg.state_dir.join(PUBLIC_TRACKERS_FILE);
    let fresh = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < PUBLIC_TRACKERS_MAX_AGE);
    if let Ok(text) = std::fs::read_to_string(&file) {
        *into.lock() = trackers::parse_list(&text);
    }
    if into.lock().is_empty() {
        *into.lock() = FIRST_TRACKERS.map(String::from).to_vec();
    }
    if fresh {
        return;
    }
    let client = client.clone();
    let measure = cfg.proxy.trim().is_empty() && cfg.bind_interface.trim().is_empty();
    let parallel = cfg.tracker_parallel;
    tokio::spawn(async move {
        for wait in LIST_RETRY_AFTER.map(Some).into_iter().chain([None]) {
            match refresh_public_trackers(&client, measure, parallel).await {
                Ok(list) if !list.is_empty() => {
                    let _ = std::fs::write(&file, list.join("\n"));
                    *into.lock() = list;
                    return;
                }
                Ok(_) => {}
                Err(e) => tracing::warn!("could not refresh the public tracker list: {e:#}"),
            }
            let Some(wait) = wait else { return };
            tokio::time::sleep(wait).await;
        }
    });
}

impl TorrentEngine {
    pub async fn start(cfg: EngineConfig, client: reqwest::Client) -> Result<Self> {
        std::fs::create_dir_all(&cfg.state_dir)?;
        #[cfg(unix)]
        let _ = librqbit::try_increase_nofile_limit();
        let (session, warning) = match new_session(&cfg, cfg.port).await {
            Ok(s) => (s, None),
            Err(e) if cfg.port != 0 => {
                tracing::warn!("torrent port {} unavailable: {e:#}", cfg.port);
                let s = new_session(&cfg, 0).await?;
                (
                    s,
                    Some(format!(
                        "Port {} is in use by another program; a random port is used instead.",
                        cfg.port
                    )),
                )
            }
            Err(e) => return Err(e),
        };
        let api = Api::new(session.clone(), None);
        let public = Arc::new(Mutex::new(Vec::new()));
        if cfg.public_trackers && !cfg.disable_trackers {
            load_public_trackers(&cfg, &client, public.clone());
        }
        Ok(Self {
            session,
            api,
            config: cfg,
            warning,
            client,
            previews: Mutex::new(HashMap::new()),
            sources: Mutex::new(HashMap::new()),
            public,
            pending_pauses: Arc::new(Mutex::new(HashSet::new())),
            rates: Mutex::new(HashMap::new()),
            asked: Mutex::new(HashMap::new()),
        })
    }

    fn rate(&self, key: &str, down: u64, up: u64) -> (u64, u64) {
        self.rates
            .lock()
            .entry(key.to_string())
            .or_default()
            .add(Instant::now(), down, up)
    }

    fn snapshot_with_rate(&self, hash: &str, stats: &TorrentStats) -> Snapshot {
        let mut snap = snapshot_of(stats);
        match stats.live.as_ref() {
            Some(l) => {
                (snap.download_speed, snap.upload_speed) =
                    self.rate(hash, l.snapshot.fetched_bytes, l.snapshot.uploaded_bytes);
            }
            None => {
                self.rates.lock().remove(hash);
            }
        }
        snap
    }

    pub async fn stop(&self) {
        self.session.stop().await;
    }

    fn public_for(&self, private: bool) -> Vec<String> {
        if private || !self.config.public_trackers || self.config.disable_trackers {
            return Vec::new();
        }
        self.public.lock().clone()
    }

    pub fn handle(&self, hash: &str) -> Option<Arc<ManagedTorrent>> {
        let id = TorrentIdOrHash::parse(hash).ok()?;
        self.session.get(id)
    }

    pub async fn inspect(&self, src: &TorrentSource) -> Result<TorrentPreview> {
        let add = src.to_add()?;
        let fut = self.session.add_torrent(
            add,
            Some(AddTorrentOptions {
                list_only: true,
                trackers: src
                    .magnet()
                    .map(|_| self.public_for(false))
                    .filter(|t| !t.is_empty()),
                ..Default::default()
            }),
        );
        let resp = tokio::time::timeout(Duration::from_secs(180), fut)
            .await
            .map_err(|_| anyhow!("timed out while fetching torrent metadata from peers"))??;
        match resp {
            AddTorrentResponse::ListOnly(r) => {
                let info_hash = r.info_hash.as_string();
                let files: Vec<TorrentFile> = r
                    .info
                    .iter_file_details()
                    .map(|d| TorrentFile {
                        name: d.filename.to_string(),
                        length: d.len,
                        included: true,
                    })
                    .collect();
                let total = files.iter().map(|f| f.length).sum();
                let name = r
                    .info
                    .name()
                    .map(|n| n.into_owned())
                    .unwrap_or_else(|| info_hash.clone());
                let meta = trackers::read_metainfo(&r.torrent_bytes);
                let mut tr = meta.trackers.clone();
                if let Some(m) = src.magnet() {
                    tr.extend(trackers::magnet_trackers(m));
                }
                trackers::dedup(&mut tr);
                self.previews
                    .lock()
                    .insert(info_hash.clone(), r.torrent_bytes.clone());
                Ok(TorrentPreview {
                    info_hash,
                    name,
                    total,
                    files,
                    trackers: tr,
                    private: meta.private,
                    piece_length: meta.piece_length,
                    comment: meta.comment,
                })
            }
            AddTorrentResponse::AlreadyManaged(..) => bail!("this torrent is already in the list"),
            AddTorrentResponse::Added(..) => bail!("unexpected answer from the torrent engine"),
        }
    }

    pub async fn resolve_hash(
        &self,
        src: &TorrentSource,
        preview_hash: Option<&str>,
    ) -> Result<String> {
        let known = preview_hash
            .map(str::to_ascii_lowercase)
            .or_else(|| src.magnet().and_then(trackers::magnet_info_hash))
            .filter(|h| self.previews.lock().contains_key(h));
        Ok(match known {
            Some(h) => h,
            None => self.inspect(src).await?.info_hash,
        })
    }

    pub fn torrents_under(&self, dir: &Path) -> Vec<String> {
        self.session.with_torrents(|it| {
            it.filter(|(_, h)| h.output_folder().starts_with(dir))
                .map(|(_, h)| h.info_hash().as_string())
                .collect()
        })
    }

    pub async fn add(
        &self,
        src: &TorrentSource,
        preview_hash: Option<&str>,
        dir: &Path,
        only_files: Option<Vec<usize>>,
        paused: bool,
        extra_trackers: Vec<String>,
    ) -> Result<AddedTorrent> {
        self.add_with(
            src,
            preview_hash,
            dir,
            only_files,
            paused,
            extra_trackers,
            None,
        )
        .await
    }

    pub async fn add_in_memory(
        &self,
        src: &TorrentSource,
        hash: &str,
        dir: &Path,
        only_files: Vec<usize>,
        cache: &Arc<crate::memory_cache::MemoryCache>,
    ) -> Result<AddedTorrent> {
        self.add_with(
            src,
            Some(hash),
            dir,
            Some(only_files),
            false,
            Vec::new(),
            Some(cache.factory()),
        )
        .await
    }

    pub fn write_have(&self, hash: &str, bits: &[u8]) -> Result<()> {
        let hash = hash.to_ascii_lowercase();
        if hash.len() != 40 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            bail!("invalid info hash");
        }
        let file = self.config.state_dir.join(format!("{hash}.bitv"));
        let tmp = file.with_extension("bitv.tmp");
        std::fs::write(&tmp, bits)?;
        std::fs::rename(&tmp, &file)?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn add_with(
        &self,
        src: &TorrentSource,
        preview_hash: Option<&str>,
        dir: &Path,
        only_files: Option<Vec<usize>>,
        paused: bool,
        extra_trackers: Vec<String>,
        storage: Option<librqbit::storage::BoxStorageFactory>,
    ) -> Result<AddedTorrent> {
        let hash = self.resolve_hash(src, preview_hash).await?;
        let bytes = self
            .previews
            .lock()
            .get(&hash)
            .cloned()
            .ok_or_else(|| anyhow!("torrent metadata is missing"))?;
        let file_count = Bytes::clone(&bytes);
        let multi_file = trackers::Bencode::parse(&file_count)
            .and_then(|b| b.get("info").and_then(|i| i.get("files")).map(|_| true))
            .unwrap_or(false);
        let name = trackers::Bencode::parse(&bytes)
            .and_then(|b| {
                b.get("info")
                    .and_then(|i| i.get("name"))
                    .and_then(|n| n.as_str())
            })
            .map(|n| crate::util::sanitize_filename(&n))
            .unwrap_or_else(|| hash.clone());
        let output = if multi_file {
            dir.join(&name)
        } else {
            dir.to_path_buf()
        };
        let mut extra_trackers = extra_trackers;
        extra_trackers.extend(self.public_for(trackers::read_metainfo(&bytes).private));
        trackers::dedup(&mut extra_trackers);
        let opts = AddTorrentOptions {
            paused,
            only_files,
            overwrite: true,
            output_folder: Some(output.to_string_lossy().into_owned()),
            trackers: (!extra_trackers.is_empty()).then_some(extra_trackers),
            storage_factory: storage,
            ..Default::default()
        };
        crate::torrent_paths::remember_folder(&hash, &output);
        let resp = self
            .session
            .add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(opts))
            .await?;
        let handle = resp
            .into_handle()
            .ok_or_else(|| anyhow!("torrent was not added"))?;
        let files = self.files_of(&handle);
        let total = files.iter().map(|f| f.length).sum();
        Ok(AddedTorrent {
            info_hash: handle.info_hash().as_string(),
            name: handle.name().unwrap_or(name),
            files,
            total,
            output_folder: output,
            torrent_bytes: Some(bytes),
        })
    }

    pub async fn restore(
        &self,
        torrent_file: Option<&Path>,
        source: &str,
        dir: &Path,
        only_files: Option<Vec<usize>>,
        paused: bool,
    ) -> Result<String> {
        let (add, public) = match torrent_file.filter(|p| p.is_file()) {
            Some(p) => {
                let bytes = std::fs::read(p)?;
                let public = self.public_for(trackers::read_metainfo(&bytes).private);
                crate::torrent_paths::remember_torrent_folder(&bytes, dir);
                (AddTorrent::from_bytes(bytes), public)
            }
            None => {
                if let Some(id) = librqbit::Magnet::parse(source)
                    .ok()
                    .and_then(|m| m.as_id20())
                {
                    crate::torrent_paths::remember_folder(&id.as_string(), dir);
                }
                (AddTorrent::from_url(source.to_string()), Vec::new())
            }
        };
        let resp = self
            .session
            .add_torrent(
                add,
                Some(AddTorrentOptions {
                    paused,
                    only_files,
                    overwrite: true,
                    output_folder: Some(dir.to_string_lossy().into_owned()),
                    trackers: (!public.is_empty()).then_some(public),
                    ..Default::default()
                }),
            )
            .await?;
        let handle = resp
            .into_handle()
            .ok_or_else(|| anyhow!("torrent was not restored"))?;
        Ok(handle.info_hash().as_string())
    }

    fn files_of(&self, handle: &ManagedTorrent) -> Vec<TorrentFile> {
        let only = handle.only_files();
        handle
            .metadata
            .load_full()
            .map(|m| {
                m.info
                    .iter_file_details()
                    .enumerate()
                    .map(|(i, d)| TorrentFile {
                        name: d.filename.to_string(),
                        length: d.len,
                        included: only.as_ref().map(|o| o.contains(&i)).unwrap_or(true),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub async fn pause(&self, hash: &str) -> Result<()> {
        let h = self
            .handle(hash)
            .ok_or_else(|| anyhow!("torrent not found"))?;
        if is_checking(&h) {
            let key = h.info_hash().as_string();
            if !self.pending_pauses.lock().insert(key.clone()) {
                return Ok(());
            }
            let session = self.session.clone();
            let pending = self.pending_pauses.clone();
            tokio::spawn(async move {
                while is_checking(&h) {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                if pending.lock().remove(&key) && !h.is_paused() {
                    if let Err(e) = session.pause(&h).await {
                        tracing::warn!("could not pause {key} after its check: {e:#}");
                    }
                }
            });
            return Ok(());
        }
        if !h.is_paused() {
            self.session.pause(&h).await?;
        }
        Ok(())
    }

    pub async fn resume(&self, hash: &str) -> Result<()> {
        let h = self
            .handle(hash)
            .ok_or_else(|| anyhow!("torrent not found"))?;
        self.pending_pauses
            .lock()
            .remove(&h.info_hash().as_string());
        if h.is_paused() {
            self.session.unpause(&h).await?;
        }
        Ok(())
    }

    pub async fn remove(&self, hash: &str, delete_files: bool) -> Result<()> {
        let id = TorrentIdOrHash::parse(hash)?;
        self.sources.lock().remove(hash);
        self.rates.lock().remove(hash);
        self.session.delete(id, delete_files).await
    }

    pub async fn set_only_files(&self, hash: &str, files: &[usize]) -> Result<()> {
        let h = self
            .handle(hash)
            .ok_or_else(|| anyhow!("torrent not found"))?;
        let set: HashSet<usize> = files.iter().copied().collect();
        if set.is_empty() {
            bail!("select at least one file");
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(600);
        while matches!(
            h.stats().state,
            librqbit::TorrentStatsState::Initializing { .. }
        ) {
            if std::time::Instant::now() > deadline {
                bail!(
                    "the torrent is still being checked; change the files when the check is done"
                );
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let before = h.only_files();
        let added: Vec<usize> = set
            .iter()
            .copied()
            .filter(|i| before.as_ref().is_some_and(|b| !b.contains(i)))
            .collect();
        let widened = !added.is_empty();
        if widened {
            let hash = h.info_hash().as_string();
            let folder = h.output_folder().to_path_buf();
            let plain: Vec<(PathBuf, u64)> = h
                .metadata
                .load_full()
                .map(|m| {
                    added
                        .iter()
                        .filter_map(|&i| m.file_infos.get(i))
                        .filter(|fi| !fi.attrs.padding)
                        .map(|fi| (folder.join(&fi.relative_filename), fi.len))
                        .collect()
                })
                .unwrap_or_default();
            tokio::task::spawn_blocking(move || {
                if !crate::torrent_paths::set_file_lengths(&hash, &folder, &added) {
                    crate::torrent_paths::set_plain_lengths(&plain);
                }
            })
            .await?;
        }
        self.session.update_only_files(&h, &set).await?;
        if widened {
            let session = self.session.clone();
            tokio::spawn(async move {
                for wait in [400, 2000] {
                    tokio::time::sleep(Duration::from_millis(wait)).await;
                    let same = h
                        .only_files()
                        .is_some_and(|now| now.iter().copied().collect::<HashSet<_>>() == set);
                    if !same || h.is_paused() || h.stats().finished {
                        return;
                    }
                    if let Err(e) = session.update_only_files(&h, &set).await {
                        tracing::debug!("could not refresh the file selection: {e:#}");
                        return;
                    }
                }
            });
        }
        Ok(())
    }

    pub async fn stream(&self, hash: &str, file: usize) -> Result<(Box<dyn ReadSeek>, u64)> {
        let id = TorrentIdOrHash::parse(hash)?;
        let stream = self.api.api_stream(id, file).await?;
        let len = stream.len();
        Ok((Box::new(stream), len))
    }

    pub fn apply_limits(&self, download_kbps: u64, upload_kbps: u64) {
        self.session
            .ratelimits
            .set_download_bps(kbps(download_kbps));
        self.session.ratelimits.set_upload_bps(kbps(upload_kbps));
    }

    fn trackers_of(&self, meta: &trackers::TorrentMetaInfo, extra: &[String]) -> Vec<String> {
        let mut tr = meta.trackers.clone();
        tr.extend(extra.iter().cloned());
        tr.extend(self.config.trackers.iter().cloned());
        trackers::dedup(&mut tr);
        tr
    }

    pub fn keep_up(&self, hash: &str, limit_kbps: u64, extra: &[String]) {
        let Some((h, live)) = self.handle(hash).and_then(|h| h.live().map(|l| (h, l))) else {
            self.asked.lock().remove(hash);
            return;
        };
        let limit = kbps(limit_kbps);
        if live.ratelimits().get_download_bps() != limit {
            live.ratelimits().set_download_bps(limit);
        }
        let run = Arc::as_ptr(&live) as usize;
        let lonely = !h.stats().finished && live.stats_snapshot().peer_stats.live < LONELY_PEERS;
        let mut retry = false;
        let new: Vec<url::Url> = {
            let mut all = self.asked.lock();
            let asked = all.entry(hash.to_string()).or_default();
            if asked.run != run {
                *asked = Asked {
                    run,
                    ..Default::default()
                };
            }
            let since = *asked.since.get_or_insert_with(Instant::now);
            if let Some(after) = LONELY_ASK_AFTER.get(asked.retries) {
                if since.elapsed() >= *after {
                    asked.retries += 1;
                    retry = lonely;
                }
            }
            extra
                .iter()
                .filter(|t| asked.trackers.insert(t.to_string()))
                .filter_map(|t| url::Url::parse(t.trim()).ok())
                .filter(|t| !h.shared().trackers.contains(t))
                .collect()
        };
        if let Some(peers) = self.session.ask_trackers(h.info_hash(), new) {
            live.add_peers_from(peers, None);
        }
        if retry {
            let urls = self.lonely_trackers(&h, extra);
            if let Some(peers) = self.session.ask_trackers(h.info_hash(), urls) {
                tracing::debug!("{hash}: nearly nobody found, asking the trackers again");
                live.add_peers_from(peers, Some(LONELY_ASK_FOR));
            }
        }
    }

    fn lonely_trackers(&self, h: &ManagedTorrent, extra: &[String]) -> Vec<url::Url> {
        let Some(meta) = h
            .metadata
            .load_full()
            .map(|m| trackers::read_metainfo(&m.torrent_bytes))
            .filter(|m| !m.private)
        else {
            return Vec::new();
        };
        let mut all = self.trackers_of(&meta, extra);
        all.extend(self.public_for(false));
        trackers::dedup(&mut all);
        all.iter()
            .filter_map(|t| url::Url::parse(t.trim()).ok())
            .collect()
    }

    pub fn ask_again(&self, hash: &str) -> Result<()> {
        let h = self
            .handle(hash)
            .ok_or_else(|| anyhow!("torrent not found"))?;
        let live = h
            .live()
            .ok_or_else(|| anyhow!("the torrent is not running"))?;
        if let Some(peers) = self.session.make_peer_rx_managed_torrent(&h, true) {
            live.add_peers_from(peers, Some(ASK_AGAIN_FOR));
        }
        self.asked.lock().remove(hash);
        if let Some(rows) = self.sources.lock().get_mut(hash) {
            for row in rows.values_mut() {
                row.next_at = 0;
            }
        }
        Ok(())
    }

    pub fn add_peers(&self, hash: &str, peers: &[SocketAddr]) -> Result<usize> {
        let live = self
            .handle(hash)
            .and_then(|h| h.live())
            .ok_or_else(|| anyhow!("the torrent is not running"))?;
        let mut added = 0;
        for peer in peers {
            added += live.add_peer(*peer)? as usize;
        }
        Ok(added)
    }

    pub fn slow_reason(
        self: &Arc<Self>,
        hash: &str,
        extra: &[String],
        snap: &Snapshot,
    ) -> Option<SlowReason> {
        let h = self.handle(hash)?;
        let live = h.live()?;
        let meta = h
            .metadata
            .load_full()
            .map(|m| trackers::read_metainfo(&m.torrent_bytes))
            .unwrap_or_default();
        let urls = self.trackers_of(&meta, extra);
        let rows = self.sources(hash, &urls, meta.private, snap.peers);
        let tracker_rows: Vec<&SourceRow> = rows.iter().filter(|r| r.kind == "tracker").collect();
        let limit = [
            self.session.ratelimits.get_download_bps(),
            live.ratelimits().get_download_bps(),
        ]
        .into_iter()
        .flatten()
        .map(|l| l.get() as u64)
        .min();
        Some(slow_reason(&SlowFacts {
            speed: snap.download_speed,
            peers: snap.peers,
            limit,
            upload_limit: self
                .session
                .ratelimits
                .get_upload_bps()
                .map(|l| l.get() as u64),
            peer_limit: self.config.peer_limit,
            trackers_off: self.config.disable_trackers,
            no_trackers: urls.is_empty() && self.public_for(meta.private).is_empty(),
            silent_trackers: !tracker_rows.is_empty()
                && tracker_rows.iter().all(|r| r.error.is_some()),
            dht_off: !self.config.dht && !meta.private,
            seeds: tracker_rows.iter().filter_map(|r| r.seeds).max(),
        }))
    }

    pub fn files(&self, hash: &str) -> Vec<TorrentFile> {
        self.handle(hash)
            .map(|h| self.files_of(&h))
            .unwrap_or_default()
    }

    pub fn snapshot(&self, hash: &str) -> Option<Snapshot> {
        let h = self.handle(hash)?;
        let stats = h.stats();
        Some(self.snapshot_with_rate(hash, &stats))
    }

    pub fn status(&self) -> SessionStatus {
        let snap = serde_json::to_value(self.session.stats_snapshot()).unwrap_or(Value::Null);
        let count = |k: &str| {
            snap.pointer(&format!("/counters/{k}"))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        let (download_speed, upload_speed) =
            self.rate("", count("fetched_bytes"), count("uploaded_bytes"));
        let dht = self.session.get_dht();
        SessionStatus {
            running: true,
            download_speed,
            upload_speed,
            peers: snap
                .pointer("/peers/live")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            dht_enabled: dht.is_some(),
            dht_nodes: dht.map(|d| {
                let s = d.stats();
                s.routing_table_size + s.routing_table_size_v6
            }),
            listen_port: self.session.announce_port(),
            warning: self.warning.clone(),
        }
    }

    pub fn details(
        self: &Arc<Self>,
        hash: &str,
        extra_trackers: &[String],
    ) -> Result<TorrentDetails> {
        let h = self
            .handle(hash)
            .ok_or_else(|| anyhow!("torrent not found"))?;
        let id = TorrentIdOrHash::parse(hash)?;
        let stats = h.stats();
        let snap = self.snapshot_with_rate(hash, &stats);

        let meta = h.metadata.load_full();
        let tmeta = meta
            .as_ref()
            .map(|m| trackers::read_metainfo(&m.torrent_bytes))
            .unwrap_or_default();
        let tr = self.trackers_of(&tmeta, extra_trackers);

        let only = h.only_files();
        let files: Vec<FileRow> = meta
            .as_ref()
            .map(|m| {
                m.info
                    .iter_file_details()
                    .enumerate()
                    .map(|(i, d)| FileRow {
                        index: i,
                        name: d.filename.to_string(),
                        length: d.len,
                        included: only.as_ref().map(|o| o.contains(&i)).unwrap_or(true),
                        progress: stats.file_progress.get(i).copied().unwrap_or(0),
                    })
                    .collect()
            })
            .unwrap_or_default();

        let peers = self
            .api
            .api_peer_stats(
                id,
                serde_json::from_value(serde_json::json!({ "state": "live" }))?,
            )
            .ok()
            .and_then(|p| serde_json::to_value(p).ok())
            .map(|v| parse_peers(&v))
            .unwrap_or_default();

        let pieces = self
            .api
            .api_dump_haves(id)
            .ok()
            .map(|(bf, count)| PiecesInfo {
                count,
                have: base64::engine::general_purpose::STANDARD.encode(bf.as_raw_slice()),
            });

        let name = h.name().unwrap_or_else(|| hash.to_string());
        let mut magnet = format!("magnet:?xt=urn:btih:{hash}&dn={}", urlencode(&name));
        for t in &tr {
            magnet.push_str("&tr=");
            magnet.push_str(&urlencode(t));
        }
        let info = InfoTab {
            info_hash: hash.to_string(),
            name,
            total: stats.total_bytes,
            piece_length: tmeta.piece_length,
            pieces: meta
                .as_ref()
                .map(|m| m.info.lengths().total_pieces())
                .unwrap_or(0),
            private: tmeta.private,
            comment: tmeta.comment.clone(),
            created_by: tmeta.created_by.clone(),
            creation_date: tmeta.creation_date,
            save_path: self
                .api
                .api_torrent_details(id)
                .map(|d| d.output_folder)
                .unwrap_or_default(),
            magnet,
            trackers: tr.clone(),
        };

        Ok(TorrentDetails {
            sources: self.sources(hash, &tr, tmeta.private, snap.peers),
            info,
            files,
            peers,
            pieces,
            state: snap.state,
            error: snap.error,
            download_speed: snap.download_speed,
            upload_speed: snap.upload_speed,
            uploaded: snap.uploaded,
            progress: snap.progress,
        })
    }

    fn sources(
        self: &Arc<Self>,
        hash: &str,
        tracker_urls: &[String],
        private: bool,
        peers: u32,
    ) -> Vec<SourceRow> {
        let now = now_ms();
        let mut to_scrape = Vec::new();
        let rows: Vec<SourceRow> = {
            let mut all = self.sources.lock();
            let map = all.entry(hash.to_string()).or_default();
            map.retain(|k, _| tracker_urls.contains(k));
            tracker_urls
                .iter()
                .map(|t| {
                    let row = map.entry(t.clone()).or_insert_with(|| SourceRow {
                        kind: "tracker".into(),
                        details: t.clone(),
                        status: if self.config.disable_trackers {
                            "Disabled".into()
                        } else if self.config.scrape {
                            "Scraping…".into()
                        } else {
                            "Scrape disabled".into()
                        },
                        interval: Some(SCRAPE_INTERVAL_SECS),
                        ..Default::default()
                    });
                    if self.config.scrape
                        && !self.config.disable_trackers
                        && !row.in_flight
                        && row.next_at <= now
                    {
                        row.in_flight = true;
                        to_scrape.push(t.clone());
                    }
                    let mut out = row.clone();
                    out.next = (row.next_at > now).then(|| ((row.next_at - now) / 1000) as u64);
                    out
                })
                .collect()
        };
        for t in to_scrape {
            let this = self.clone();
            let hash = hash.to_string();
            tokio::spawn(async move {
                let result = match hex_hash(&hash) {
                    Some(raw) => trackers::scrape(&this.client, &t, &raw).await,
                    None => Err(anyhow!("invalid info hash")),
                };
                this.store_scrape(&hash, &t, result);
            });
        }
        let mut rows = rows;
        let dht = self.session.get_dht();
        rows.push(SourceRow {
            kind: "dht".into(),
            details: "Mainline DHT".into(),
            status: if private {
                "Disabled (private torrent)".into()
            } else {
                match dht {
                    Some(d) => {
                        let s = d.stats();
                        format!(
                            "Online · {} nodes",
                            s.routing_table_size + s.routing_table_size_v6
                        )
                    }
                    None => "Disabled".into(),
                }
            },
            ..Default::default()
        });
        rows.push(SourceRow {
            kind: "lsd".into(),
            details: "Local Service Discovery".into(),
            status: if self.config.lsd && !private {
                "Enabled".into()
            } else {
                "Disabled".into()
            },
            ..Default::default()
        });
        rows.push(SourceRow {
            kind: "incoming".into(),
            details: match self.session.announce_port() {
                Some(p) => format!("Listening on port {p}"),
                None => "Not listening".into(),
            },
            status: if self.config.upnp {
                "UPnP enabled".into()
            } else {
                "UPnP disabled".into()
            },
            peers: Some(peers),
            ..Default::default()
        });
        rows
    }

    fn store_scrape(&self, hash: &str, tracker: &str, result: Result<ScrapeStats>) {
        let mut all = self.sources.lock();
        let Some(row) = all.get_mut(hash).and_then(|m| m.get_mut(tracker)) else {
            return;
        };
        row.in_flight = false;
        match result {
            Ok(s) => {
                row.status = "OK".into();
                row.error = None;
                row.seeds = Some(s.seeds);
                row.leechers = Some(s.leechers);
                row.completed = Some(s.completed);
                row.peers = Some(s.seeds + s.leechers);
                row.next_at = now_ms() + (SCRAPE_INTERVAL_SECS * 1000) as i64;
            }
            Err(e) => {
                row.status = "No statistics from this tracker".into();
                row.error = Some(format!("{e:#}"));
                row.next_at = now_ms() + (SCRAPE_INTERVAL_SECS * 2000) as i64;
            }
        }
    }
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SlowReason {
    Limit,
    UploadLimit,
    PeerLimit,
    TrackersOff,
    Trackers,
    DhtOff,
    NoSeeds,
    Few,
}

pub struct SlowFacts {
    pub speed: u64,
    pub peers: u32,
    pub limit: Option<u64>,
    pub upload_limit: Option<u64>,
    pub peer_limit: u32,
    pub trackers_off: bool,
    pub no_trackers: bool,
    pub silent_trackers: bool,
    pub dht_off: bool,
    pub seeds: Option<u32>,
}

const FEW_PEERS: u32 = 5;
const LOW_PEER_LIMIT: u32 = 30;
const LOW_UPLOAD: u64 = 10 * 1024;

pub fn slow_reason(f: &SlowFacts) -> SlowReason {
    if f.limit.is_some_and(|l| f.speed * 10 >= l * 7) {
        return SlowReason::Limit;
    }
    if f.peers < FEW_PEERS {
        if f.trackers_off {
            return SlowReason::TrackersOff;
        }
        if f.no_trackers || f.silent_trackers {
            return SlowReason::Trackers;
        }
        if f.dht_off {
            return SlowReason::DhtOff;
        }
        if f.seeds == Some(0) {
            return SlowReason::NoSeeds;
        }
    }
    if f.peer_limit <= LOW_PEER_LIMIT && f.peers + 2 >= f.peer_limit {
        return SlowReason::PeerLimit;
    }
    if f.upload_limit.is_some_and(|l| l < LOW_UPLOAD) {
        return SlowReason::UploadLimit;
    }
    SlowReason::Few
}

fn snapshot_of(stats: &TorrentStats) -> Snapshot {
    let v = serde_json::to_value(stats).unwrap_or(Value::Null);
    Snapshot {
        state: v
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("initializing")
            .to_string(),
        error: stats.error.clone(),
        progress: shown_progress(stats),
        total: stats.total_bytes,
        uploaded: stats.uploaded_bytes,
        finished: stats.finished,
        download_speed: 0,
        upload_speed: 0,
        peers: v
            .pointer("/live/snapshot/peer_stats/live")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32,
    }
}

fn shown_progress(stats: &TorrentStats) -> u64 {
    let (fetched, checked) = stats
        .live
        .as_ref()
        .map(|l| {
            (
                l.snapshot.fetched_bytes,
                l.snapshot.downloaded_and_checked_bytes,
            )
        })
        .unwrap_or((0, 0));
    progress_with_unchecked(
        stats.progress_bytes,
        stats.total_bytes,
        stats.finished,
        fetched,
        checked,
    )
}

fn progress_with_unchecked(
    have: u64,
    total: u64,
    finished: bool,
    fetched: u64,
    checked: u64,
) -> u64 {
    if finished {
        return have;
    }
    have.saturating_add(fetched.saturating_sub(checked))
        .min(total)
}

fn parse_peers(v: &Value) -> Vec<PeerRow> {
    let Some(map) = v.get("peers").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut rows: Vec<PeerRow> = map
        .iter()
        .map(|(addr, p)| {
            let c = |k: &str| {
                p.pointer(&format!("/counters/{k}"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
            };
            PeerRow {
                addr: addr.clone(),
                client: p
                    .get("client_name")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                state: p
                    .get("state")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                connection: p.get("conn_kind").and_then(|k| match k {
                    Value::String(s) => Some(s.clone()),
                    Value::Null => None,
                    other => Some(other.to_string()),
                }),
                downloaded: c("fetched_bytes"),
                uploaded: c("uploaded_bytes"),
                errors: c("errors"),
            }
        })
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.downloaded));
    rows
}

fn hex_hash(hash: &str) -> Option<[u8; 20]> {
    let raw = hex::decode(hash).ok()?;
    raw.try_into().ok()
}

fn urlencode(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_torrent_names_what_to_change() {
        fn facts() -> SlowFacts {
            SlowFacts {
                speed: 20_000,
                peers: 1,
                limit: None,
                upload_limit: None,
                peer_limit: 100,
                trackers_off: false,
                no_trackers: false,
                silent_trackers: false,
                dht_off: false,
                seeds: Some(3),
            }
        }
        let reason = |change: &dyn Fn(&mut SlowFacts)| {
            let mut f = facts();
            change(&mut f);
            slow_reason(&f)
        };
        assert_eq!(reason(&|_| {}), SlowReason::Few);
        assert_eq!(reason(&|f| f.limit = Some(25_000)), SlowReason::Limit);
        assert_eq!(reason(&|f| f.limit = Some(900_000)), SlowReason::Few);
        assert_eq!(reason(&|f| f.trackers_off = true), SlowReason::TrackersOff);
        assert_eq!(reason(&|f| f.silent_trackers = true), SlowReason::Trackers);
        assert_eq!(reason(&|f| f.no_trackers = true), SlowReason::Trackers);
        assert_eq!(reason(&|f| f.dht_off = true), SlowReason::DhtOff);
        assert_eq!(reason(&|f| f.seeds = Some(0)), SlowReason::NoSeeds);
        assert_eq!(
            reason(&|f| f.upload_limit = Some(1024)),
            SlowReason::UploadLimit
        );
        assert_eq!(
            reason(&|f| {
                f.peers = 10;
                f.peer_limit = 10;
            }),
            SlowReason::PeerLimit
        );
        assert_eq!(
            reason(&|f| {
                f.peers = 40;
                f.silent_trackers = true;
            }),
            SlowReason::Few
        );
    }

    #[test]
    fn reads_the_public_tracker_list() {
        let list = trackers::parse_list(
            "udp://a.example:1337/announce

not a tracker
udp://a.example:1337/announce
https://b.example/announce
",
        );
        assert_eq!(
            list,
            vec![
                "udp://a.example:1337/announce".to_string(),
                "https://b.example/announce".to_string()
            ]
        );
    }

    #[test]
    fn counts_pieces_that_are_still_arriving() {
        let gb = 1_000_000_000;
        assert_eq!(progress_with_unchecked(0, 208 * gb, false, 0, 0), 0);
        assert_eq!(
            progress_with_unchecked(0, 208 * gb, false, 40_000_000, 0),
            40_000_000
        );
        assert_eq!(
            progress_with_unchecked(5 * gb, 208 * gb, false, 70_000_000, 50_000_000),
            5 * gb + 20_000_000
        );
        assert_eq!(progress_with_unchecked(0, 1000, false, 5000, 0), 1000);
        assert_eq!(progress_with_unchecked(1000, 1000, true, 5000, 0), 1000);
        assert_eq!(progress_with_unchecked(10, 1000, false, 3, 8), 10);
    }

    struct Rng(u64);

    impl Rng {
        fn new(seed: u64) -> Self {
            Self((seed ^ 0x9e37_79b9_7f4a_7c15) | 1)
        }

        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }

        fn chance(&mut self, percent: u64) -> bool {
            self.below(100) < percent
        }

        fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
            &items[self.below(items.len() as u64) as usize]
        }

        fn bytes(&mut self, len: usize) -> Vec<u8> {
            (0..len).map(|_| (self.next() >> 24) as u8).collect()
        }
    }

    fn test_seed() -> u64 {
        std::env::var("MULTRON_TORRENT_SEED")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(1)
            })
    }

    #[test]
    fn the_shown_speed_is_the_average_of_the_last_seconds() {
        let start = Instant::now();
        let mut rate = Rate::default();
        let mut total = 0;
        let mut shown = Vec::new();
        for step in 0..80u64 {
            total += if step % 4 == 0 { 2_000_000 } else { 0 };
            let now = start + Duration::from_millis(250 * step);
            shown.push(rate.add(now, total, 0).0);
        }
        let steady = &shown[24..];
        let (low, high) = (steady.iter().min().unwrap(), steady.iter().max().unwrap());
        assert!(*low >= 1_500_000 && *high <= 2_500_000, "{low} {high}");
        let end = start + Duration::from_millis(250 * 80);
        assert_eq!(rate.add(end, 10, 0), (0, 0));
        assert_eq!(
            rate.add(end + Duration::from_secs(1), 1_000_010, 500_000),
            (1_000_000, 500_000)
        );
        let idle = (2..9).map(|s| rate.add(end + Duration::from_secs(s), 1_000_010, 500_000).0);
        assert_eq!(idle.last(), Some(0));
    }

    #[tokio::test]
    async fn a_closed_peer_does_not_stop_the_udp_socket() {
        use librqbit_dualstack_sockets::{BindOpts, UdpSocket};
        let closed = std::net::UdpSocket::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let sock =
            UdpSocket::bind_udp("127.0.0.1:0".parse().unwrap(), BindOpts::default()).unwrap();
        for _ in 0..3 {
            sock.send_to(b"hello", closed).await.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        let other = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        other
            .send_to(b"still here", sock.bind_addr())
            .await
            .unwrap();
        let mut buf = [0u8; 64];
        let got = tokio::time::timeout(Duration::from_secs(5), sock.recv_from(&mut buf))
            .await
            .unwrap();
        assert_eq!(got.unwrap().0, 10);
    }

    fn quiet_config(base: &Path) -> EngineConfig {
        EngineConfig {
            default_dir: base.join("downloads"),
            state_dir: base.join("state"),
            port: 0,
            dht: false,
            upnp: false,
            utp: false,
            lsd: false,
            ipv4_only: true,
            peer_limit: 20,
            download_kbps: 0,
            upload_kbps: 0,
            trackers: Vec::new(),
            proxy: String::new(),
            bind_interface: String::new(),
            blocklist: None,
            allowlist: None,
            disable_trackers: true,
            hide_client: false,
            scrape: false,
            public_trackers: false,
            tracker_parallel: 0,
        }
    }

    fn online_config(base: &Path) -> EngineConfig {
        let mut cfg = quiet_config(base);
        cfg.dht = true;
        cfg.disable_trackers = false;
        cfg.public_trackers = true;
        cfg.peer_limit = 100;
        cfg
    }

    struct Planned {
        rel: PathBuf,
        data: Vec<u8>,
    }

    fn plan_files(rng: &mut Rng, multi: bool, piece: u64) -> Vec<Planned> {
        const NAMES: [&str; 8] = [
            "readme.txt",
            "Ses Kaydı 01.mp3",
            "ünïcode şğı.bin",
            "日本語 ファイル.dat",
            "a b c.iso",
            "data.part",
            "notes (1).md",
            "x",
        ];
        const DIRS: [&str; 5] = ["", "Disc 1", "extras/sub dir", "ç/ğ", "deep/a/b/c"];
        let count = if multi { 1 + rng.below(10) } else { 1 };
        let mut budget: u64 = 8_000_000;
        let mut files = Vec::new();
        for i in 0..count {
            let mut size = match rng.below(7) {
                0 => 0,
                1 => 1 + rng.below(4095),
                2 => piece - 1,
                3 => piece,
                4 => piece + 1,
                5 => piece * (1 + rng.below(4)) + rng.below(piece),
                _ => rng.below(1_500_000),
            };
            if size > budget {
                size = rng.below(4096);
            }
            budget = budget.saturating_sub(size);
            let name = format!("{i:02} {}", rng.pick(&NAMES));
            let rel = if multi {
                Path::new(rng.pick(&DIRS)).join(name)
            } else {
                PathBuf::from(name)
            };
            files.push(Planned {
                rel,
                data: rng.bytes(size as usize),
            });
        }
        if files.iter().all(|f| f.data.is_empty()) {
            let len = 1 + rng.below(piece * 2) as usize;
            files[0].data = rng.bytes(len);
        }
        files
    }

    fn same_name(a: &str, b: &Path) -> bool {
        a.replace('\\', "/") == b.to_string_lossy().replace('\\', "/")
    }

    async fn run_case(
        rng: &mut Rng,
        seeder: &TorrentEngine,
        leecher: &TorrentEngine,
        port: u16,
        dir: &Path,
        ctx: &str,
    ) {
        let hard = std::env::var("MULTRON_TORRENT_HARD").is_ok_and(|v| v == "1");
        let multi = hard || rng.chance(70);
        let piece_kib = if hard {
            1024
        } else {
            *rng.pick(&[16u32, 32, 64, 128, 256, 1024])
        };
        let files = plan_files(rng, multi, piece_kib as u64 * 1024);
        let shared = dir.join("shared");
        let fetched = dir.join("fetched");
        let content_name = format!("Torrent {} çğ", rng.below(1_000_000));
        let content = if multi {
            shared.join(&content_name)
        } else {
            shared.join(&files[0].rel)
        };
        for f in &files {
            let path = if multi {
                content.join(&f.rel)
            } else {
                content.clone()
            };
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &f.data).unwrap();
        }
        std::fs::create_dir_all(&fetched).unwrap();
        let created = create_torrent_file(&content, Vec::new(), Some(piece_kib))
            .await
            .unwrap_or_else(|e| panic!("{ctx}: creating the torrent failed: {e:#}"));
        let torrent = dir.join("case.torrent");
        std::fs::write(&torrent, &created.bytes).unwrap();
        let hash = created.info_hash.clone();
        let seeded = seeder
            .add(
                &TorrentSource::File(torrent),
                None,
                &shared,
                None,
                false,
                Vec::new(),
            )
            .await
            .unwrap_or_else(|e| panic!("{ctx}: the seeder could not add the torrent: {e:#}"));
        let plan: Vec<String> = files
            .iter()
            .map(|f| format!("{} {}", f.rel.display(), f.data.len()))
            .collect();
        let check = std::time::Instant::now() + Duration::from_secs(60);
        loop {
            let snap = seeder.snapshot(&hash);
            if snap.as_ref().is_some_and(|s| s.finished) {
                break;
            }
            assert!(
                std::time::Instant::now() < check,
                "{ctx}: the seeder did not finish checking its own files ({piece_kib} KiB pieces, files {plan:?}, listed {:?}, state {:?})",
                seeded.files.iter().map(|f| (f.name.clone(), f.length)).collect::<Vec<_>>(),
                snap.map(|s| (s.state, s.progress, s.total, s.error))
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        let listed: Vec<String> = seeded.files.iter().map(|f| f.name.clone()).collect();
        let index: Vec<Option<usize>> = seeded
            .files
            .iter()
            .map(|tf| files.iter().position(|f| same_name(&tf.name, &f.rel)))
            .collect();
        for f in files.iter().filter(|f| !f.data.is_empty()) {
            assert!(
                seeded.files.iter().any(|tf| same_name(&tf.name, &f.rel)),
                "{ctx}: {} is missing from the torrent, which lists {listed:?}",
                f.rel.display()
            );
        }

        let n = seeded.files.len();
        let mut only: Option<Vec<usize>> = None;
        if n > 1 && (hard || rng.chance(40)) {
            let mut pick: Vec<usize> = (0..n).filter(|_| rng.chance(50)).collect();
            if !pick.iter().any(|&i| seeded.files[i].length > 0) {
                if let Some(i) = (0..n).find(|&i| seeded.files[i].length > 0) {
                    pick.push(i);
                    pick.sort_unstable();
                }
            }
            only = Some(pick);
        }
        let widen = only.is_some() && (hard || rng.chance(50));
        let pause = hard || rng.chance(50);
        let wanted: Vec<usize> = match (&only, widen) {
            (Some(o), false) => o.clone(),
            _ => (0..n).collect(),
        };
        let output = if multi {
            fetched.join(&content_name)
        } else {
            fetched.clone()
        };
        let out_path = |i: usize| output.join(&seeded.files[i].name);

        let mut corrupted = None;
        let damageable: Vec<usize> = wanted
            .iter()
            .copied()
            .filter(|&i| seeded.files[i].length > 0 && index[i].is_some())
            .collect();
        if !damageable.is_empty() && rng.chance(35) {
            let i = *rng.pick(&damageable);
            let mut bad = files[index[i].unwrap()].data.clone();
            let how = rng.below(3);
            match how {
                0 => {
                    for _ in 0..1 + rng.below(8) {
                        let at = rng.below(bad.len() as u64) as usize;
                        bad[at] ^= 0x5a;
                    }
                }
                1 => bad.truncate(rng.below(bad.len() as u64) as usize),
                _ => {
                    let len = 1 + rng.below(5000) as usize;
                    let extra = rng.bytes(len);
                    bad.extend(extra);
                }
            }
            let path = out_path(i);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &bad).unwrap();
            corrupted = Some((i, ["changed bytes", "cut short", "too long"][how as usize]));
        }
        println!(
            "{ctx}: {} files ({} bytes), {piece_kib} KiB pieces, selected {only:?}, widen {widen}, pause {pause}, damaged {corrupted:?}",
            n,
            files.iter().map(|f| f.data.len()).sum::<usize>()
        );

        if pause || widen {
            leecher.apply_limits(2048, 0);
        }
        crate::torrent_paths::remember_folder(&hash, &output);
        leecher
            .session
            .add_torrent(
                AddTorrent::from_bytes(created.bytes.clone()),
                Some(AddTorrentOptions {
                    only_files: only.clone(),
                    overwrite: true,
                    output_folder: Some(output.to_string_lossy().into_owned()),
                    initial_peers: Some(vec![(Ipv4Addr::LOCALHOST, port).into()]),
                    ..Default::default()
                }),
            )
            .await
            .unwrap_or_else(|e| panic!("{ctx}: the downloader could not add the torrent: {e:#}"));

        let deadline = std::time::Instant::now() + Duration::from_secs(120);
        let mut paused = !pause;
        let mut widened = !widen;
        loop {
            let snap = leecher
                .snapshot(&hash)
                .unwrap_or_else(|| panic!("{ctx}: the torrent disappeared"));
            assert!(snap.error.is_none(), "{ctx}: {:?}", snap.error);
            assert!(
                snap.progress <= snap.total,
                "{ctx}: progress {} is above the size {}",
                snap.progress,
                snap.total
            );
            let started = snap.progress > 0 || snap.finished;
            if !paused && started {
                leecher.pause(&hash).await.unwrap();
                let until = std::time::Instant::now() + Duration::from_secs(60);
                loop {
                    let state = leecher.snapshot(&hash).map(|s| s.state).unwrap_or_default();
                    if state == "paused" {
                        break;
                    }
                    assert!(
                        std::time::Instant::now() < until,
                        "{ctx}: after pausing, the torrent is still {state}"
                    );
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                tokio::time::sleep(Duration::from_millis(300)).await;
                let state = leecher.snapshot(&hash).map(|s| s.state).unwrap_or_default();
                assert_eq!(state, "paused", "{ctx}: the torrent did not stay paused");
                leecher.resume(&hash).await.unwrap();
                paused = true;
                continue;
            }
            if !widened && started {
                leecher.set_only_files(&hash, &wanted).await.unwrap();
                tokio::time::sleep(Duration::from_millis(300)).await;
                widened = true;
                continue;
            }
            if snap.finished && paused && widened {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "{ctx}: the download did not finish ({} of {} bytes, state {}, {} peers, {} B/s, selected {:?})",
                snap.progress,
                snap.total,
                snap.state,
                snap.peers,
                snap.download_speed,
                leecher.handle(&hash).and_then(|h| h.only_files())
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        leecher.apply_limits(0, 0);
        leecher.remove(&hash, false).await.ok();
        seeder.remove(&hash, false).await.ok();

        for &i in &wanted {
            let Some(p) = index[i] else {
                continue;
            };
            let expected = &files[p].data;
            let path = out_path(i);
            let got = std::fs::read(&path).unwrap_or_else(|e| {
                panic!(
                    "{ctx}: {} ({} bytes) was not written: {e}",
                    seeded.files[i].name,
                    expected.len()
                )
            });
            let damaged = corrupted
                .filter(|(c, _)| *c == i)
                .map(|(_, how)| format!(", the file on disk was {how} before the download"))
                .unwrap_or_default();
            assert!(
                &got == expected,
                "{ctx}: {} differs from the shared file ({} bytes instead of {}){damaged}",
                seeded.files[i].name,
                got.len(),
                expected.len()
            );
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn random_torrents_download_correctly() {
        let seed = test_seed();
        let cases: u64 = std::env::var("MULTRON_TORRENT_CASES")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(6);
        println!(
            "torrent seed {seed} (MULTRON_TORRENT_SEED={seed} repeats this run), {cases} cases"
        );
        let mut rng = Rng::new(seed);
        let base = std::env::temp_dir().join(format!("mdm-random-{}-{seed}", std::process::id()));
        std::fs::remove_dir_all(&base).ok();
        let seeder =
            TorrentEngine::start(quiet_config(&base.join("seeder")), reqwest::Client::new())
                .await
                .unwrap();
        let leecher =
            TorrentEngine::start(quiet_config(&base.join("leecher")), reqwest::Client::new())
                .await
                .unwrap();
        let port = seeder.session.announce_port().expect("seeder port");
        for case in 0..cases {
            let ctx = format!("seed {seed}, case {case}");
            run_case(
                &mut rng,
                &seeder,
                &leecher,
                port,
                &base.join(format!("case{case}")),
                &ctx,
            )
            .await;
        }
        leecher.stop().await;
        seeder.stop().await;
        std::fs::remove_dir_all(&base).ok();
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs MULTRON_TORRENT_FILE and MULTRON_TORRENT_PEER or MULTRON_TORRENT_PORT"]
    async fn live_exchange_with_one_peer() {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
            .try_init();
        let var = |k: &str| std::env::var(k).ok();
        let file = PathBuf::from(var("MULTRON_TORRENT_FILE").expect("a .torrent file"));
        let peer: Option<SocketAddr> = var("MULTRON_TORRENT_PEER").map(|v| v.parse().unwrap());
        let base = std::env::temp_dir().join(format!("mdm-peer-{}", std::process::id()));
        let mut cfg = quiet_config(&base);
        cfg.utp = var("MULTRON_TORRENT_UTP").is_some();
        if let Some(port) = var("MULTRON_TORRENT_PORT") {
            cfg.port = port.parse().unwrap();
        }
        let engine = TorrentEngine::start(cfg, reqwest::Client::new())
            .await
            .unwrap();
        let folder = base.join("out");
        let handle = engine
            .session
            .add_torrent(
                AddTorrent::from_bytes(std::fs::read(&file).unwrap()),
                Some(AddTorrentOptions {
                    output_folder: Some(folder.to_string_lossy().into_owned()),
                    initial_peers: peer.map(|p| vec![p]),
                    overwrite: true,
                    ..Default::default()
                }),
            )
            .await
            .unwrap()
            .into_handle()
            .unwrap();
        let begin = Instant::now();
        let done =
            tokio::time::timeout(Duration::from_secs(60), handle.wait_until_completed()).await;
        println!(
            "finished {} after {:.1} s, {} bytes",
            matches!(done, Ok(Ok(()))),
            begin.elapsed().as_secs_f64(),
            handle.stats().progress_bytes
        );
        engine.stop().await;
        std::fs::remove_dir_all(&base).ok();
        assert!(matches!(done, Ok(Ok(()))));
    }

    async fn wait_until_done(
        engine: &TorrentEngine,
        added: &AddedTorrent,
        file: &TorrentFile,
        secs: u64,
    ) -> Result<PathBuf> {
        let deadline = std::time::Instant::now() + Duration::from_secs(secs);
        loop {
            let snap = engine
                .snapshot(&added.info_hash)
                .ok_or_else(|| anyhow!("the torrent disappeared"))?;
            if let Some(e) = snap.error {
                bail!("{e}");
            }
            if snap.progress > snap.total {
                bail!(
                    "progress {} is above the size {}",
                    snap.progress,
                    snap.total
                );
            }
            if snap.finished {
                break;
            }
            if std::time::Instant::now() > deadline {
                bail!(
                    "not finished from torrent peers after {secs} s ({} of {} bytes, {} peers)",
                    snap.progress,
                    snap.total,
                    snap.peers
                );
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let path = added.output_folder.join(&file.name);
        let len = std::fs::metadata(&path)?.len();
        if len != file.length {
            bail!(
                "{} has {len} bytes instead of {}",
                path.display(),
                file.length
            );
        }
        Ok(path)
    }

    async fn download_one_file(
        engine: &TorrentEngine,
        src: &TorrentSource,
        dir: &Path,
        ctx: &str,
        secs: u64,
        choose: impl FnOnce(&[TorrentFile]) -> Option<usize>,
    ) -> Result<(TorrentFile, Result<PathBuf>)> {
        let preview = engine.inspect(src).await?;
        let i = choose(&preview.files).ok_or_else(|| anyhow!("no file to download"))?;
        let file = preview.files[i].clone();
        println!(
            "{ctx}: {} ({} files), downloading {} ({} bytes)",
            preview.name,
            preview.files.len(),
            file.name,
            file.length
        );
        let added = engine
            .add(
                src,
                Some(&preview.info_hash),
                dir,
                Some(vec![i]),
                false,
                Vec::new(),
            )
            .await?;
        let result = wait_until_done(engine, &added, &file, secs).await;
        engine.remove(&added.info_hash, false).await.ok();
        Ok((file, result))
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn live_downloads_from_a_random_open_movie_torrent() {
        let seed = test_seed();
        let mut rng = Rng::new(seed);
        let movies = [
            ("08ada5a7a6183aae1e09d831df6748d566095a10", "Sintel"),
            ("dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c", "Big Buck Bunny"),
            ("209c8226b299b308beaf2b9cd3fb49212dbd13ec", "Tears of Steel"),
            (
                "c9e15763f722f23e98a29decdfae341b98d53056",
                "Cosmos Laundromat",
            ),
        ];
        let (hash, name) = *rng.pick(&movies);
        let ctx = format!("seed {seed}, {name}");
        let magnet = format!(
            "magnet:?xt=urn:btih:{hash}&dn={}&tr=udp%3A%2F%2Ftracker.opentrackr.org%3A1337%2Fannounce&tr=udp%3A%2F%2Fopen.demonii.com%3A1337%2Fannounce&tr=udp%3A%2F%2Ftracker.torrent.eu.org%3A451%2Fannounce",
            urlencode(name)
        );
        let base = std::env::temp_dir().join(format!("mdm-movie-{}-{seed}", std::process::id()));
        std::fs::remove_dir_all(&base).ok();
        let engine = TorrentEngine::start(online_config(&base), reqwest::Client::new())
            .await
            .unwrap();
        let result = download_one_file(
            &engine,
            &TorrentSource::Url(magnet),
            &base.join("downloads"),
            &ctx,
            180,
            |files| {
                (0..files.len())
                    .filter(|&i| files[i].length > 0)
                    .min_by_key(|&i| files[i].length)
            },
        )
        .await;
        engine.stop().await;
        std::fs::remove_dir_all(&base).ok();
        let (_, path) = result.unwrap_or_else(|e| panic!("{ctx}: {e:#}"));
        path.unwrap_or_else(|e| panic!("{ctx}: {e:#}"));
    }

    async fn random_archive_item(
        client: &reqwest::Client,
        rng: &mut Rng,
    ) -> Result<(String, HashMap<String, String>)> {
        let query = "collection:gutenberg AND item_size:[200000 TO 20000000]";
        let search = |page: u64| {
            let url = url::Url::parse_with_params(
                "https://archive.org/advancedsearch.php",
                &[
                    ("q", query.to_string()),
                    ("fl[]", "identifier".to_string()),
                    ("rows", "50".to_string()),
                    ("page", page.to_string()),
                    ("output", "json".to_string()),
                ],
            )
            .expect("search address");
            client.get(url).send()
        };
        let first: Value = search(1).await?.error_for_status()?.json().await?;
        let found = first
            .pointer("/response/numFound")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let page = 1 + rng.below((found / 50).clamp(1, 200));
        let list: Value = search(page).await?.error_for_status()?.json().await?;
        let ids: Vec<String> = list
            .pointer("/response/docs")
            .and_then(Value::as_array)
            .map(|d| {
                d.iter()
                    .filter_map(|x| x.get("identifier").and_then(Value::as_str))
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        if ids.is_empty() {
            bail!("the search found nothing on page {page}");
        }
        let id = rng.pick(&ids).clone();
        let meta: Value = client
            .get(format!("https://archive.org/metadata/{id}"))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let hashes = meta
            .get("files")
            .and_then(Value::as_array)
            .map(|files| {
                files
                    .iter()
                    .filter_map(|f| {
                        Some((
                            f.get("name")?.as_str()?.to_string(),
                            f.get("sha1")?.as_str()?.to_ascii_lowercase(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok((id, hashes))
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn live_downloads_a_random_internet_archive_torrent() {
        use sha1::Digest;
        let seed = test_seed();
        let mut rng = Rng::new(seed);
        let client = reqwest::Client::builder()
            .user_agent(crate::settings::DEFAULT_USER_AGENT)
            .build()
            .unwrap();
        let base = std::env::temp_dir().join(format!("mdm-archive-{}-{seed}", std::process::id()));
        std::fs::remove_dir_all(&base).ok();
        let engine = TorrentEngine::start(online_config(&base), client.clone())
            .await
            .unwrap();
        let mut failures = Vec::new();
        let mut done = false;
        for attempt in 0..4 {
            let (id, hashes) = match random_archive_item(&client, &mut rng).await {
                Ok(item) => item,
                Err(e) => {
                    failures.push(format!("search: {e:#}"));
                    continue;
                }
            };
            let ctx = format!("seed {seed}, attempt {attempt}, archive.org item {id}");
            let src = TorrentSource::Url(format!(
                "https://archive.org/download/{id}/{id}_archive.torrent"
            ));
            let pick = rng.next();
            let result = download_one_file(&engine, &src, &base.join(&id), &ctx, 60, |files| {
                let known: Vec<usize> = (0..files.len())
                    .filter(|&i| {
                        files[i].length > 0
                            && files[i].length < 5_000_000
                            && hashes.contains_key(&files[i].name.replace('\\', "/"))
                    })
                    .collect();
                (!known.is_empty()).then(|| known[(pick % known.len() as u64) as usize])
            })
            .await;
            let (file, from_peers) = match result {
                Ok(r) => r,
                Err(e) => {
                    println!("{ctx}: {e:#}");
                    failures.push(format!("{ctx}: {e:#}"));
                    continue;
                }
            };
            let name = file.name.replace('\\', "/");
            let (data, how) = match from_peers {
                Ok(path) => (std::fs::read(&path).unwrap(), "torrent peers".to_string()),
                Err(e) => {
                    println!("{ctx}: {e:#}; trying the web seed of the torrent");
                    let torrent = match client
                        .get(format!(
                            "https://archive.org/download/{id}/{id}_archive.torrent"
                        ))
                        .send()
                        .await
                        .and_then(|r| r.error_for_status())
                    {
                        Ok(r) => r.bytes().await.unwrap_or_default(),
                        Err(e) => {
                            failures.push(format!("{ctx}: the torrent file: {e:#}"));
                            continue;
                        }
                    };
                    let seeds = trackers::web_seed_files(&torrent);
                    let Some(seed) = seeds.iter().find(|w| w.path.join("/") == name) else {
                        panic!(
                            "{ctx}: the web seed has no address for {name}, it lists {:?}",
                            seeds.iter().map(|w| w.path.join("/")).collect::<Vec<_>>()
                        );
                    };
                    assert_eq!(seed.length, file.length, "{ctx}: {name}");
                    let url = seed
                        .urls
                        .first()
                        .unwrap_or_else(|| panic!("{ctx}: no web seed address for {name}"));
                    match client
                        .get(url)
                        .send()
                        .await
                        .and_then(|r| r.error_for_status())
                    {
                        Ok(r) => (
                            r.bytes().await.unwrap_or_default().to_vec(),
                            format!("web seed {url}"),
                        ),
                        Err(e) => {
                            failures.push(format!("{ctx}: web seed {url}: {e:#}"));
                            continue;
                        }
                    }
                }
            };
            let got = hex::encode(sha1::Sha1::digest(&data));
            assert_eq!(
                &got, &hashes[&name],
                "{ctx}: {name} from {how} has the wrong SHA-1"
            );
            println!("{ctx}: {name} from {how} matches the SHA-1 published by archive.org");
            done = true;
            break;
        }
        engine.stop().await;
        std::fs::remove_dir_all(&base).ok();
        assert!(
            done,
            "no Internet Archive torrent could be downloaded:\n{}",
            failures.join("\n")
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn created_torrents_hash_every_piece_of_their_files() {
        use sha1::Digest;
        let base = std::env::temp_dir().join(format!("mdm-create-edges-{}", std::process::id()));
        std::fs::remove_dir_all(&base).ok();
        let cases: [(u32, &[usize]); 8] = [
            (16, &[16384, 16384]),
            (16, &[5000, 0]),
            (16, &[0, 0, 7]),
            (16, &[16384, 0, 0]),
            (32, &[1]),
            (16, &[16383, 1, 16385]),
            (64, &[200_000]),
            (16, &[0, 32768, 0]),
        ];
        let mut rng = Rng::new(7);
        for (n, (piece_kib, sizes)) in cases.iter().enumerate() {
            let dir = base.join(format!("case {n}"));
            std::fs::create_dir_all(&dir).unwrap();
            let mut all = Vec::new();
            for (i, size) in sizes.iter().enumerate() {
                let data = rng.bytes(*size);
                std::fs::write(dir.join(format!("f{i}.bin")), &data).unwrap();
                all.extend(data);
            }
            let created = create_torrent_file(
                &dir,
                vec!["udp://a.example:1/announce".into()],
                Some(*piece_kib),
            )
            .await
            .unwrap();
            let parsed = librqbit::torrent_from_bytes(&created.bytes)
                .unwrap_or_else(|e| panic!("case {n}: librqbit cannot read the torrent: {e:#}"));
            assert_eq!(parsed.info_hash.as_string(), created.info_hash, "case {n}");
            let root = trackers::Bencode::parse(&created.bytes).unwrap();
            let info = root.get("info").unwrap();
            let pieces = info.get("pieces").and_then(|p| p.as_bytes()).unwrap();
            let piece = *piece_kib as usize * 1024;
            let chunks: Vec<&[u8]> = all.chunks(piece).collect();
            assert_eq!(
                pieces.len(),
                chunks.len() * 20,
                "case {n}: wrong number of pieces"
            );
            for (i, chunk) in chunks.iter().enumerate() {
                assert_eq!(
                    &pieces[i * 20..i * 20 + 20],
                    sha1::Sha1::digest(chunk).as_slice(),
                    "case {n}: piece {i} has the wrong hash"
                );
            }
            let listed = info.get("files").and_then(|f| f.as_list()).unwrap();
            assert_eq!(listed.len(), sizes.len(), "case {n}");
            assert_eq!(
                trackers::read_metainfo(&created.bytes).trackers,
                vec!["udp://a.example:1/announce".to_string()]
            );
        }
        let empty = base.join("empty");
        std::fs::create_dir_all(empty.join("sub")).unwrap();
        std::fs::write(empty.join("sub").join("zero.bin"), b"").unwrap();
        assert!(create_torrent_file(&empty, Vec::new(), None).await.is_err());
        let single = base.join("single.bin");
        std::fs::write(&single, rng.bytes(3_000_000)).unwrap();
        let created = create_torrent_file(&single, Vec::new(), None)
            .await
            .unwrap();
        let meta = trackers::read_metainfo(&created.bytes);
        assert_eq!(meta.piece_length, Some(256 * 1024));
        assert!(meta.trackers.is_empty());
        assert_eq!(created.name, "single.bin");
        std::fs::remove_dir_all(&base).ok();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn creates_a_valid_torrent_file() {
        let dir = std::env::temp_dir().join(format!("mdm-create-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sample.bin");
        std::fs::write(&file, vec![7u8; 600_000]).unwrap();
        let created = create_torrent_file(
            &file,
            vec!["udp://tracker.opentrackr.org:1337/announce".into()],
            Some(256),
        )
        .await
        .unwrap();
        let meta = crate::trackers::read_metainfo(&created.bytes);
        assert_eq!(created.info_hash.len(), 40);
        assert_eq!(created.name, "sample.bin");
        assert_eq!(meta.piece_length, Some(256 * 1024));
        assert!(meta.trackers.iter().any(|t| t.contains("opentrackr")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn live_speed_of_a_torrent_file() {
        let file = PathBuf::from(std::env::var("MULTRON_TORRENT_FILE").expect("a .torrent file"));
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
            .try_init();
        let secs: u64 = std::env::var("MULTRON_TORRENT_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(60);
        let base = std::env::temp_dir().join(format!("mdm-speed-{}", std::process::id()));
        std::fs::remove_dir_all(&base).ok();
        let mut cfg = online_config(&base);
        if std::env::var("MULTRON_TORRENT_APP").is_ok_and(|v| v == "1") {
            cfg.utp = true;
            cfg.lsd = true;
            cfg.ipv4_only = false;
            cfg.peer_limit = 500;
        }
        let engine = Arc::new(
            TorrentEngine::start(cfg, reqwest::Client::new())
                .await
                .unwrap(),
        );
        tokio::time::sleep(Duration::from_secs(3)).await;
        let added = engine
            .add(
                &TorrentSource::File(file),
                None,
                &base.join("out"),
                None,
                false,
                Vec::new(),
            )
            .await
            .unwrap();
        let mut last = 0;
        for second in 1..=secs {
            tokio::time::sleep(Duration::from_secs(1)).await;
            engine.keep_up(&added.info_hash, 0, &[]);
            let snap = engine.snapshot(&added.info_hash).unwrap();
            let stats = engine.handle(&added.info_hash).unwrap().stats();
            let peers = stats
                .live
                .as_ref()
                .map(|l| serde_json::to_string(&l.snapshot.peer_stats).unwrap())
                .unwrap_or_default();
            println!(
                "{second:>3}s  real {:>6} KB/s  shown {:>6} KB/s  total {:>5} MB  {peers}",
                snap.progress.saturating_sub(last) / 1024,
                snap.download_speed / 1024,
                snap.progress / 1_048_576,
            );
            last = snap.progress;
        }
        engine.stop().await;
        std::fs::remove_dir_all(&base).ok();
    }
}
