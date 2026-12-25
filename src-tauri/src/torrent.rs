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
    ListenerMode, ListenerOptions, ManagedTorrent, PeerConnectionOptions, PeerStatsFilter,
    PeerStatsFilterState, Session, SessionOptions, SessionPersistenceConfig, TorrentStats,
};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;

use crate::model::TorrentFile;
use crate::trackers::{self, ScrapeStats};
use crate::util::now_ms;

mod config;
mod create;
mod details;
mod files;
mod peers;
mod place;
mod progress;
mod public_trackers;
mod slow;
mod web_source;

pub use config::*;
pub use create::*;
pub use details::*;
use files::*;
use peers::*;
use place::{free_spot, Spot};
pub use place::{path_key, Place};
pub use progress::*;
use public_trackers::*;
pub use slow::*;
#[cfg(any(test, feature = "fuzzing"))]
pub use web_source::read_web_sources;

const PEER_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const PEER_IDLE_TIMEOUT: Duration = Duration::from_secs(150);
const PEER_KEEP_ALIVE: Duration = Duration::from_secs(60);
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
                crate::util::read_chosen(p, crate::util::LARGEST_TORRENT_FILE)
                    .with_context(|| format!("could not read {}", p.display()))?,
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
    pub own_folder: bool,
    pub torrent_bytes: Option<Bytes>,
}

pub trait ReadSeek: tokio::io::AsyncRead + tokio::io::AsyncSeek + Unpin + Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncSeek + Unpin + Send> ReadSeek for T {}

pub struct TorrentEngine {
    pub session: Arc<Session>,
    api: Api,
    pub config: EngineConfig,
    pub warning: Option<String>,
    client: reqwest::Client,
    previews: Mutex<HashMap<String, Bytes>>,
    sources: Mutex<HashMap<String, HashMap<String, SourceRow>>>,
    public: Arc<Mutex<Vec<String>>>,
    listed: Arc<Mutex<Vec<String>>>,
    pending_pauses: Arc<Mutex<HashSet<String>>>,
    turns: Arc<crate::turns::Turns>,
    rates: Mutex<HashMap<String, Rate>>,
    asked: Mutex<HashMap<String, Asked>>,
    removed: Mutex<HashMap<String, Vec<String>>>,
    availability: Mutex<HashMap<String, (std::time::Instant, f64)>>,
    ssl_listener: Mutex<(Option<(u16, bool)>, tokio_util::sync::CancellationToken)>,
    web: web_source::WebSources,
}

impl TorrentEngine {
    pub async fn start(cfg: EngineConfig, client: reqwest::Client) -> Result<Self> {
        let cfg = cfg.keep_to_its_route();
        std::fs::create_dir_all(&cfg.state_dir)?;
        if !cfg!(test) || cfg.i2p.is_some() {
            librqbit::set_i2p_mode(cfg.i2p.is_some(), cfg.i2p_mixed);
        }
        if !cfg!(test) || cfg.webtorrent {
            librqbit::set_webtorrent(cfg.webtorrent, &cfg.stun);
        }
        if !cfg!(test) {
            librqbit::set_tracker_rules(
                cfg.announce_ip
                    .trim()
                    .parse()
                    .ok()
                    .filter(|_| !cfg.hide_client),
                cfg.guard_trackers,
                cfg.proxy.trim().is_empty(),
            );
        }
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
        session.start_webtorrent();
        if let Some(options) = cfg.i2p.clone() {
            session.start_i2p(options);
        }
        let api = Api::new(session.clone(), None);
        let public = Arc::new(Mutex::new(Vec::new()));
        if cfg.public_trackers && !cfg.disable_trackers {
            load_public_trackers(&cfg, &client, public.clone());
        }
        let listed = Arc::new(Mutex::new(Vec::new()));
        if !cfg.tracker_url.trim().is_empty() && !cfg.disable_trackers {
            load_listed_trackers(&cfg, &client, &listed);
        }
        let engine = Self {
            session,
            api,
            config: cfg,
            warning,
            client,
            previews: Mutex::new(HashMap::new()),
            sources: Mutex::new(HashMap::new()),
            public,
            listed,
            pending_pauses: Arc::new(Mutex::new(HashSet::new())),
            turns: Arc::default(),
            rates: Mutex::new(HashMap::new()),
            asked: Mutex::new(HashMap::new()),
            removed: Mutex::new(HashMap::new()),
            availability: Mutex::new(HashMap::new()),
            ssl_listener: Mutex::new((None, tokio_util::sync::CancellationToken::new())),
            web: Default::default(),
        };
        engine.meet_all_remembered_peers();
        Ok(engine)
    }

    pub async fn stop(&self) {
        self.drop_all_web_sources();
        self.remember_all_peers();
        self.session.stop().await;
    }

    pub async fn stopped(&self) {
        self.session.cancellation_token().cancelled().await;
    }

    pub fn has_stopped(&self) -> bool {
        self.session.cancellation_token().is_cancelled()
    }

    pub async fn let_go_of_strays(&self, listed: &HashSet<String>) {
        let strays: Vec<(String, Option<Bytes>)> = self.session.with_torrents(|torrents| {
            torrents
                .map(|(_, t)| {
                    let bytes = t.metadata.load_full().map(|m| m.torrent_bytes.clone());
                    (t.info_hash().as_string(), bytes)
                })
                .filter(|(hash, _)| !listed.contains(hash))
                .collect()
        });
        for (hash, bytes) in strays {
            tracing::info!("torrent {hash} is not in the list any more");
            if let Some(bytes) = bytes {
                self.previews.lock().insert(hash.clone(), bytes);
            }
            if let Err(e) = self.remove(&hash, false).await {
                tracing::warn!("could not let go of torrent {hash}: {e:#}");
            }
        }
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

    pub async fn add<'a>(
        &self,
        src: &TorrentSource,
        preview_hash: Option<&str>,
        place: impl Into<Place<'a>>,
        only_files: Option<Vec<usize>>,
        paused: bool,
        extra_trackers: Vec<String>,
    ) -> Result<AddedTorrent> {
        self.add_with(
            src,
            preview_hash,
            place.into(),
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
            dir.into(),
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
        place: Place<'_>,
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
        let (mut output, mut own_folder) = output_for(
            place.dir,
            &name,
            multi_file,
            CONTENT_LAYOUT.load(std::sync::atomic::Ordering::Relaxed),
        );
        let mut shown = None;
        let folder = own_folder
            .then(|| output.file_name().map(|n| n.to_string_lossy().into_owned()))
            .flatten();
        let files = if place.taken.is_empty() {
            Vec::new()
        } else {
            crate::torrent_paths::planned_files(&bytes)?
        };
        match free_spot(place, &files, folder.as_deref(), &name) {
            Spot::AsWanted => {}
            Spot::Folder(folder) => {
                output = place.dir.join(folder);
                own_folder = true;
            }
            Spot::File(file) => {
                shown = Some(file.to_string_lossy().into_owned());
                crate::torrent_paths::remember_renames(&hash, HashMap::from([(0, file)]));
            }
        }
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
            name: shown.or_else(|| handle.name()).unwrap_or(name),
            files,
            total,
            output_folder: output,
            own_folder,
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
                let bytes = crate::util::read_chosen(p, crate::util::LARGEST_TORRENT_FILE)?;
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

    pub async fn pause(&self, hash: &str) -> Result<()> {
        let h = self
            .handle(hash)
            .ok_or_else(|| anyhow!("the torrent is not running"))?;
        self.remember_peers(&h);
        let key = h.info_hash().as_string();
        let Some(_turn) = self.turns.take_or_wish(&key, false).await else {
            return Ok(());
        };
        if is_checking(&h) {
            if !self.pending_pauses.lock().insert(key.clone()) {
                return Ok(());
            }
            let session = self.session.clone();
            let pending = self.pending_pauses.clone();
            let turns = self.turns.clone();
            tokio::spawn(async move {
                while is_checking(&h) {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                let turn = turns.take_or_wish(&key, false).await;
                if pending.lock().remove(&key) && turn.is_some() && !h.is_paused() {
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
            .ok_or_else(|| anyhow!("the torrent is not running"))?;
        let key = h.info_hash().as_string();
        self.pending_pauses.lock().remove(&key);
        let Some(_turn) = self.turns.take_or_wish(&key, true).await else {
            return Ok(());
        };
        if h.is_paused() || matches!(h.stats().state, librqbit::TorrentStatsState::Error) {
            self.session.unpause(&h).await?;
            self.meet_remembered_peers(&h);
        }
        Ok(())
    }

    pub async fn remove(&self, hash: &str, delete_files: bool) -> Result<()> {
        let id = TorrentIdOrHash::parse(hash)?;
        let _turn = self.turns.take(&hash.to_ascii_lowercase()).await;
        self.sources.lock().remove(hash);
        self.rates.lock().remove(hash);
        self.forget_web_sources(hash);
        std::fs::remove_file(self.peers_file(hash)).ok();
        self.session.delete(id, delete_files).await
    }

    pub fn apply_limits(&self, download_kbps: u64, upload_kbps: u64) {
        self.session
            .ratelimits
            .set_download_bps(kbps(download_kbps));
        self.session.ratelimits.set_upload_bps(kbps(upload_kbps));
    }

    pub fn set_encryption(&self, mode: &str) {
        librqbit::set_encryption_mode(match mode {
            "require" => librqbit::ENCRYPTION_REQUIRE,
            "off" => librqbit::ENCRYPTION_OFF,
            _ => librqbit::ENCRYPTION_ALLOW,
        });
    }

    pub async fn change_sources(&self, hash: &str, off: librqbit::SourcesOff) -> Result<()> {
        let Some(id) = announce_id(hash) else {
            return Ok(());
        };
        if librqbit::sources_off(&id.0) == off {
            return Ok(());
        }
        if self.handle(hash).is_none() {
            librqbit::set_sources_off(id.0, off);
            return Ok(());
        }
        self.while_paused(hash, move || {
            librqbit::set_sources_off(id.0, off);
            Ok(())
        })
        .await
    }

    pub async fn change_certificate(
        &self,
        hash: &str,
        work: impl FnOnce(&str) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        let name = hash.to_string();
        self.while_paused(hash, move || work(&name)).await
    }

    pub fn set_ssl_listener(&self, wanted: Option<(u16, bool)>) {
        let mut state = self.ssl_listener.lock();
        if state.0 == wanted {
            return;
        }
        let stop = tokio_util::sync::CancellationToken::new();
        std::mem::replace(&mut *state, (wanted, stop.clone()))
            .1
            .cancel();
        self.session.stop_ssl_listener();
        let Some((port, forward)) = wanted else {
            return;
        };
        let session = self.session.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            if stop.is_cancelled() {
                return;
            }
            let bound = match session.start_ssl_listener(port).await {
                Ok(p) => p,
                Err(e) => {
                    tracing::warn!("could not listen for SSL torrents on port {port}: {e:#}");
                    return;
                }
            };
            if stop.is_cancelled() {
                return;
            }
            if forward {
                match librqbit_upnp::UpnpPortForwarder::new(vec![bound], None, None) {
                    Ok(pf) => tokio::select! {
                        _ = pf.run_forever() => {},
                        _ = stop.cancelled() => {},
                    },
                    Err(e) => tracing::warn!("could not forward the SSL port: {e:#}"),
                }
            }
        });
    }

    pub fn set_pex(&self, on: bool) {
        self.session.set_pex(on);
    }

    pub fn set_spare_line(&self, on: bool) {
        self.session.set_spare_line(on);
    }

    pub fn reannounce_all(&self) {
        for hash in self.session.with_torrents(|all| {
            all.map(|(_, t)| t.info_hash().as_string())
                .collect::<Vec<_>>()
        }) {
            self.reannounce(&hash);
        }
    }

    pub fn reannounce(&self, hash: &str) -> bool {
        announce_id(hash).is_some_and(|id| librqbit_tracker_comms::reannounce(&id))
    }
}

#[cfg(test)]
mod tests;
