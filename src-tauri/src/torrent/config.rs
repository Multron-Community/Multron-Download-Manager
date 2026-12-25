use super::*;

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
    pub proxy_only: bool,
    pub bind_interface: String,
    pub blocklist: Option<PathBuf>,
    pub allowlist: Option<PathBuf>,
    pub disable_trackers: bool,
    pub hide_client: bool,
    pub scrape: bool,
    pub public_trackers: bool,
    pub tracker_parallel: u32,
    pub i2p: Option<librqbit::I2pOptions>,
    pub i2p_mixed: bool,
    pub webtorrent: bool,
    pub stun: String,
    pub tcp: bool,
    pub dht_nodes: Vec<String>,
    pub max_checking: u32,
    pub check_tracker_cert: bool,
    pub guard_trackers: bool,
    pub filter_trackers: bool,
    pub announce_ip: String,
    pub tracker_url: String,
}

impl EngineConfig {
    pub(super) fn keep_to_its_route(mut self) -> Self {
        let proxied = !self.proxy.trim().is_empty();
        self.proxy_only &= proxied;
        if self.proxy_only {
            self.dht = false;
            self.lsd = false;
            self.upnp = false;
        }
        if proxied || !self.bind_interface.trim().is_empty() {
            self.scrape = false;
        }
        self
    }
}

pub(super) const LAYOUT_SUBFOLDER: u8 = 1;
pub(super) const LAYOUT_NO_SUBFOLDER: u8 = 2;
pub(super) static CONTENT_LAYOUT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub(super) fn layout_code(layout: &str) -> u8 {
    match layout {
        "subfolder" => LAYOUT_SUBFOLDER,
        "nosubfolder" => LAYOUT_NO_SUBFOLDER,
        _ => 0,
    }
}

pub fn set_content_layout(layout: &str) {
    CONTENT_LAYOUT.store(layout_code(layout), std::sync::atomic::Ordering::Relaxed);
}

pub(super) fn output_for(dir: &Path, name: &str, multi_file: bool, layout: u8) -> (PathBuf, bool) {
    let own_folder = match layout {
        LAYOUT_SUBFOLDER => true,
        LAYOUT_NO_SUBFOLDER => false,
        _ => multi_file,
    };
    if !own_folder {
        return (dir.to_path_buf(), false);
    }
    let folder = if multi_file {
        name.to_string()
    } else {
        Path::new(name)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| name.to_string())
    };
    (dir.join(folder), true)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TorrentTuning {
    pub down_kbps: u64,
    pub up_kbps: u64,
    pub order: u8,
    pub ranks: Vec<u8>,
    pub slots: u32,
    pub super_seed: bool,
    pub removed_trackers: Vec<String>,
    pub web_sources: Option<Vec<String>>,
    pub link: Option<String>,
}

pub(super) async fn new_session(cfg: &EngineConfig, port: u16) -> Result<Arc<Session>> {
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
            bootstrap_addrs: (!cfg.dht_nodes.is_empty()).then(|| cfg.dht_nodes.clone()),
            ..Default::default()
        }),
        fastresume: true,
        persistence: Some(SessionPersistenceConfig::Json {
            folder: Some(cfg.state_dir.clone()),
        }),
        listen: Some(ListenerOptions {
            mode: match (cfg.tcp, cfg.utp) {
                (true, true) => ListenerMode::TcpAndUtp,
                (false, true) => ListenerMode::UtpOnly,
                _ => ListenerMode::TcpOnly,
            },
            listen_addr: listen_ip,
            enable_upnp_port_forwarding: cfg.upnp,
            ipv4_only: cfg.ipv4_only,
            ..Default::default()
        }),
        connect: Some(ConnectionOptions {
            enable_tcp: cfg.tcp || !cfg.utp,
            proxy_url: (!cfg.proxy.trim().is_empty()).then(|| cfg.proxy.trim().to_string()),
            peer_opts: Some(PeerConnectionOptions {
                connect_timeout: Some(PEER_CONNECT_TIMEOUT),
                read_write_timeout: Some(PEER_IDLE_TIMEOUT),
                keep_alive_interval: Some(PEER_KEEP_ALIVE),
                ..Default::default()
            }),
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
        concurrent_init_limit: Some(cfg.max_checking.max(1) as usize),
        accept_any_tracker_certificate: !cfg.check_tracker_cert,
        filter_trackers: cfg.filter_trackers,
        disable_udp_trackers: cfg.proxy_only,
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

pub(super) fn disk_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get() * 2)
        .unwrap_or(8)
        .clamp(8, 32)
}
