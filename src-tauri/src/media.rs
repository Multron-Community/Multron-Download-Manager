use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::engine::{self, Progress};
use crate::util;

fn download_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .http1_only()
            .user_agent(engine::APP_USER_AGENT)
            .tcp_nodelay(true)
            .pool_max_idle_per_host(16)
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(30))
            .min_tls_version(reqwest::tls::Version::TLS_1_2)
            .build()
            .expect("download client")
    })
}

const YTDLP_REPO: &str = "yt-dlp/yt-dlp";
const DENO_REPO: &str = "denoland/deno";
pub const SYSTEM_TOOLS: bool = cfg!(all(feature = "distro", target_os = "linux"));

fn from_package_manager(tool: &str, package: &str) -> anyhow::Error {
    anyhow!("{tool} is not installed. This copy of Multron Download Manager uses the {tool} from your distribution; install the {package} package with your package manager and try again")
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub ytdlp_installed: bool,
    pub ytdlp_version: Option<String>,
    pub ytdlp_path: String,
    pub ffmpeg_available: bool,
    pub ffmpeg_path: Option<String>,
    pub ffmpeg_managed: bool,
    pub ffmpeg_auto_install: bool,
    pub deno_available: bool,
    pub deno_managed: bool,
    pub deno_version: Option<String>,
    pub deno_auto_install: bool,
    pub system_tools: bool,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ComponentUpdate {
    pub id: String,
    pub installed: Option<String>,
    pub latest: Option<String>,
    pub update_available: bool,
    pub managed: bool,
    pub path: Option<String>,
    pub error: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ToolProgress {
    pub tool: String,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub speed: u64,
    pub done: bool,
}

#[derive(Default)]
pub struct SpeedMeter {
    last: Option<(u64, std::time::Instant)>,
    speed: f64,
}

impl SpeedMeter {
    pub fn sample(&mut self, bytes: u64) -> u64 {
        let now = std::time::Instant::now();
        match self.last {
            Some((before, at)) => {
                let secs = now.duration_since(at).as_secs_f64();
                if secs >= 0.2 {
                    let current = bytes.saturating_sub(before) as f64 / secs;
                    self.speed = if self.speed == 0.0 {
                        current
                    } else {
                        self.speed * 0.6 + current * 0.4
                    };
                    self.last = Some((bytes, now));
                }
            }
            None => self.last = Some((bytes, now)),
        }
        self.speed as u64
    }
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub title: String,
    pub thumbnail: Option<String>,
    pub duration: Option<f64>,
    pub uploader: Option<String>,
    pub site: Option<String>,
    pub heights: Vec<u32>,
    pub audio_only: bool,
    pub is_playlist: bool,
    pub entries: Option<u32>,
    pub filesize: Option<u64>,
    pub sizes: std::collections::BTreeMap<String, QualitySize>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QualitySize {
    pub size: u64,
    pub exact: bool,
}

fn format_size(f: &Value) -> Option<QualitySize> {
    let n = |k: &str| f.get(k).and_then(Value::as_u64).filter(|n| *n > 0);
    n("filesize")
        .map(|size| QualitySize { size, exact: true })
        .or_else(|| n("filesize_approx").map(|size| QualitySize { size, exact: false }))
}

fn codec_rank(vcodec: &str) -> u8 {
    match vcodec.split('.').next().unwrap_or("") {
        "avc1" | "h264" => 3,
        "vp9" | "vp09" => 2,
        "av01" => 1,
        _ => 0,
    }
}

fn quality_sizes(v: &Value) -> std::collections::BTreeMap<String, QualitySize> {
    let mut out = std::collections::BTreeMap::new();
    let Some(formats) = v.get("formats").and_then(Value::as_array) else {
        return out;
    };
    let text = |f: &Value, k: &str| {
        f.get(k)
            .and_then(Value::as_str)
            .unwrap_or("none")
            .to_string()
    };
    let num = |f: &Value, k: &str| f.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let videos: Vec<&Value> = formats
        .iter()
        .filter(|f| {
            text(f, "vcodec") != "none" && f.get("height").and_then(Value::as_u64).is_some()
        })
        .collect();
    let audios: Vec<&Value> = formats
        .iter()
        .filter(|f| text(f, "vcodec") == "none" && text(f, "acodec") != "none")
        .collect();
    let rank = |f: &Value, codec: &str| {
        (
            format_size(f).is_some(),
            text(f, "acodec").starts_with(codec),
            num(f, "abr").max(num(f, "tbr")) as u64,
        )
    };
    let best_audio = |codec: &str| audios.iter().copied().max_by_key(|f| rank(f, codec));
    let pick_video = |cap: Option<u32>| {
        let within: Vec<&Value> = videos
            .iter()
            .copied()
            .filter(|f| cap.is_none_or(|c| f["height"].as_u64().unwrap_or(0) <= c as u64))
            .collect();
        let (pool, top) = if within.is_empty() {
            let low = videos.iter().filter_map(|f| f["height"].as_u64()).min()?;
            (videos.clone(), low)
        } else {
            let high = within.iter().filter_map(|f| f["height"].as_u64()).max()?;
            (within, high)
        };
        pool.into_iter()
            .filter(|f| f["height"].as_u64() == Some(top))
            .max_by_key(|f| {
                (
                    format_size(f).is_some(),
                    f.get("dynamic_range")
                        .and_then(Value::as_str)
                        .is_none_or(|r| r == "SDR"),
                    codec_rank(&text(f, "vcodec")),
                    num(f, "fps") as u64,
                    num(f, "tbr") as u64,
                )
            })
    };
    let aac = best_audio("mp4a");
    let mut add = |id: &str, cap: Option<u32>| {
        let Some(video) = pick_video(cap) else { return };
        let Some(vs) = format_size(video) else { return };
        let total = if text(video, "acodec") == "none" {
            match aac.and_then(format_size) {
                Some(a) => QualitySize {
                    size: vs.size + a.size,
                    exact: vs.exact && a.exact,
                },
                None => return,
            }
        } else {
            vs
        };
        out.insert(id.to_string(), total);
    };
    add("best", None);
    for h in HEIGHT_TIERS {
        add(&h.to_string(), Some(*h));
    }
    if let Some(a) = aac.and_then(format_size) {
        out.insert("audio-m4a".into(), a);
    }
    if let Some(a) = best_audio("opus").and_then(format_size) {
        out.insert("audio-opus".into(), QualitySize { exact: false, ..a });
    }
    if let Some(a) = aac.and_then(format_size) {
        out.insert("audio-aac".into(), QualitySize { exact: false, ..a });
    }
    if let Some(d) = v
        .get("duration")
        .and_then(Value::as_f64)
        .filter(|d| *d > 0.0)
    {
        let guess = |bytes_per_second: f64| QualitySize {
            size: (d * bytes_per_second) as u64,
            exact: false,
        };
        out.insert("audio-mp3".into(), guess(245_000.0 / 8.0));
        out.insert("audio-vorbis".into(), guess(48_000.0));
        out.insert("audio-wav".into(), guess(192_000.0));
        out.insert("audio-flac".into(), guess(200_000.0));
        out.insert("audio-alac".into(), guess(200_000.0));
    }
    out
}

pub struct Tools {
    pub dir: PathBuf,
    client: reqwest::Client,
    install_lock: tokio::sync::Mutex<()>,
    ytdlp_lock: tokio::sync::Mutex<()>,
    info_cache:
        parking_lot::Mutex<std::collections::HashMap<String, (std::time::Instant, Arc<Value>)>>,
    probing: ProbeGates,
    verify: std::sync::atomic::AtomicBool,
}

const FFMPEG_LIST_URL: &str =
    "https://raw.githubusercontent.com/Multron-Community/Multron-Download-Manager/ffmpeg-builds/ffmpeg-builds.json";

#[derive(serde::Deserialize)]
struct FfmpegList {
    serial: u64,
    builds: std::collections::HashMap<String, Vec<FfmpegBuild>>,
}

#[derive(serde::Deserialize, Clone)]
struct FfmpegBuild {
    source: String,
    files: Vec<FfmpegFile>,
}

#[derive(serde::Deserialize, Clone)]
struct FfmpegFile {
    name: String,
    url: String,
    sha256: String,
}

pub(crate) fn parse_ffmpeg_stamp(bytes: &[u8]) -> Option<(String, i64)> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    Some((
        v.get("source")?.as_str()?.to_string(),
        v.get("installedAt")?.as_i64()?,
    ))
}

fn ffmpeg_platform() -> Option<&'static str> {
    if cfg!(windows) {
        Some("win64")
    } else if cfg!(target_os = "macos") {
        Some("macos")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("linux64")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some("linuxarm64")
    } else {
        None
    }
}

const UNCHECKED_HINT: &str = "Settings → Media → Check helper programs before installing them can be turned off to install it anyway";

const INFO_CACHE_TTL: Duration = Duration::from_secs(15 * 60);

type ProbeGates =
    parking_lot::Mutex<std::collections::HashMap<String, Arc<tokio::sync::Mutex<()>>>>;

struct ProbeTurn<'a> {
    gates: &'a ProbeGates,
    key: String,
    gate: Arc<tokio::sync::Mutex<()>>,
}

impl<'a> ProbeTurn<'a> {
    fn new(gates: &'a ProbeGates, key: &str) -> Self {
        let gate = gates.lock().entry(key.to_string()).or_default().clone();
        Self {
            gates,
            key: key.to_string(),
            gate,
        }
    }
}

impl Drop for ProbeTurn<'_> {
    fn drop(&mut self) {
        let mut gates = self.gates.lock();
        if gates
            .get(&self.key)
            .is_some_and(|g| Arc::ptr_eq(g, &self.gate) && Arc::strong_count(g) <= 2)
        {
            gates.remove(&self.key);
        }
    }
}
const INFO_CACHE_MAX: usize = 32;

fn cacheable_info(v: &Value) -> bool {
    v.get("_type").and_then(Value::as_str) != Some("playlist")
        && v.get("is_live").and_then(Value::as_bool) != Some(true)
        && v.get("formats")
            .and_then(Value::as_array)
            .is_some_and(|f| !f.is_empty())
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn ytdlp_asset() -> &'static str {
    if cfg!(windows) {
        "yt-dlp.exe"
    } else if cfg!(target_os = "macos") {
        "yt-dlp_macos"
    } else if cfg!(target_arch = "aarch64") {
        "yt-dlp_linux_aarch64"
    } else {
        "yt-dlp_linux"
    }
}

fn migrate_tool_folders(dir: &Path) {
    let mut groups: Vec<(&str, Vec<String>)> = vec![
        (
            "ffmpeg",
            vec![
                exe("ffmpeg"),
                exe("ffprobe"),
                "ffmpeg-version.json".to_string(),
            ],
        ),
        ("deno", vec![exe("deno")]),
    ];
    if ytdlp_bundle_asset().is_none() {
        groups.push(("yt-dlp", vec![exe("yt-dlp")]));
    }
    for (folder, names) in groups {
        move_into_folder(dir, folder, &names);
    }
}

fn move_into_folder(dir: &Path, folder: &str, names: &[String]) {
    let target = dir.join(folder);
    let mut parked: Option<PathBuf> = None;
    if target.is_file() {
        let moving = dir.join(format!("{folder}.moving"));
        if let Err(e) = std::fs::rename(&target, &moving) {
            tracing::warn!("could not move {} aside: {e}", target.display());
            return;
        }
        parked = Some(moving);
    }
    if !names.iter().any(|n| dir.join(n).is_file()) && parked.is_none() {
        return;
    }
    if let Err(e) = std::fs::create_dir_all(&target) {
        tracing::warn!("could not create {}: {e}", target.display());
        if let Some(moving) = parked {
            let _ = std::fs::rename(moving, &target);
        }
        return;
    }
    for name in names {
        let from = match &parked {
            Some(moving) if name == folder => moving.clone(),
            _ => dir.join(name),
        };
        let to = target.join(name);
        if from.is_file() && !to.exists() {
            if let Err(e) = std::fs::rename(&from, &to) {
                tracing::warn!("could not move {} into its folder: {e}", from.display());
            }
        }
    }
}

fn ytdlp_bundle_asset() -> Option<&'static str> {
    if cfg!(all(windows, target_arch = "x86_64")) {
        Some("yt-dlp_win.zip")
    } else if cfg!(all(windows, target_arch = "aarch64")) {
        Some("yt-dlp_win_arm64.zip")
    } else {
        None
    }
}

fn parse_checksum(list: &str, name: &str) -> Option<String> {
    list.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

fn sha256_file(path: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

fn extract_zip_tree(archive: &Path, dest: &Path) -> Result<()> {
    let file = std::fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file)?;
    std::fs::create_dir_all(dest)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else {
            bail!("the archive contains an unsafe path");
        };
        let out = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut target = std::fs::File::create(&out)?;
        std::io::copy(&mut entry, &mut target)?;
    }
    if !dest.join(exe("yt-dlp")).is_file() {
        bail!("yt-dlp was not found in the downloaded archive");
    }
    Ok(())
}

fn ffmpeg_build_asset() -> Option<&'static str> {
    if cfg!(windows) {
        Some("ffmpeg-master-latest-win64-gpl.zip")
    } else if !cfg!(target_os = "linux") {
        None
    } else if cfg!(target_arch = "x86_64") {
        Some("ffmpeg-master-latest-linux64-gpl.tar.xz")
    } else if cfg!(target_arch = "aarch64") {
        Some("ffmpeg-master-latest-linuxarm64-gpl.tar.xz")
    } else {
        None
    }
}

fn deno_asset() -> Option<&'static str> {
    if cfg!(all(windows, target_arch = "x86_64")) {
        Some("deno-x86_64-pc-windows-msvc.zip")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("deno-aarch64-apple-darwin.zip")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("deno-x86_64-apple-darwin.zip")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("deno-x86_64-unknown-linux-gnu.zip")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some("deno-aarch64-unknown-linux-gnu.zip")
    } else {
        None
    }
}

pub fn deno_auto_install() -> bool {
    !SYSTEM_TOOLS && deno_asset().is_some()
}

fn parse_deno_version(out: &str) -> Option<String> {
    out.lines()
        .next()?
        .strip_prefix("deno ")?
        .split_whitespace()
        .next()
        .map(str::to_string)
}

pub fn ffmpeg_auto_install() -> bool {
    !SYSTEM_TOOLS && (cfg!(target_os = "macos") || ffmpeg_build_asset().is_some())
}

pub fn hide_console(cmd: &mut Command) {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = cmd;
    }
}

impl Tools {
    pub fn new(dir: PathBuf, client: reqwest::Client) -> Self {
        migrate_tool_folders(&dir);
        Self {
            dir,
            client,
            install_lock: tokio::sync::Mutex::new(()),
            ytdlp_lock: tokio::sync::Mutex::new(()),
            info_cache: parking_lot::Mutex::new(std::collections::HashMap::new()),
            probing: parking_lot::Mutex::new(std::collections::HashMap::new()),
            verify: std::sync::atomic::AtomicBool::new(true),
        }
    }

    pub fn set_verify(&self, on: bool) {
        self.verify.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    fn verifying(&self) -> bool {
        self.verify.load(std::sync::atomic::Ordering::Relaxed)
    }

    async fn fetch_bytes(&self, url: &str) -> Result<Vec<u8>> {
        Ok(self
            .client
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?
            .to_vec())
    }

    async fn release_base(&self, repo: &str) -> String {
        match latest_release_tag(&self.client, repo).await {
            Ok(tag) => format!("https://github.com/{repo}/releases/download/{tag}"),
            Err(e) => {
                tracing::warn!("the latest {repo} release could not be looked up: {e:#}");
                format!("https://github.com/{repo}/releases/latest/download")
            }
        }
    }

    async fn check_sha256(&self, file: &Path, expected: &str, what: &str) -> Result<()> {
        let path = file.to_path_buf();
        let actual = tokio::task::spawn_blocking(move || sha256_file(&path)).await??;
        if !actual.eq_ignore_ascii_case(expected) {
            let _ = tokio::fs::remove_file(file).await;
            bail!("the downloaded {what} is damaged (its checksum does not match); try again");
        }
        Ok(())
    }

    async fn signed_ffmpeg_builds(&self) -> Result<Vec<FfmpegBuild>> {
        let platform = ffmpeg_platform()
            .ok_or_else(|| anyhow!("no FFmpeg build is listed for this system"))?;
        let list = self
            .fetch_bytes(FFMPEG_LIST_URL)
            .await
            .context("the list of checked FFmpeg builds could not be loaded")?;
        let signature = self
            .fetch_bytes(&format!("{FFMPEG_LIST_URL}.sig"))
            .await
            .context("the signature of the FFmpeg list could not be loaded")?;
        let key = crate::toolsig::ffmpeg_list_key()?;
        crate::toolsig::verify_ffmpeg_list(&list, &String::from_utf8_lossy(&signature), &key)?;
        let parsed: FfmpegList =
            serde_json::from_slice(&list).context("the FFmpeg list is invalid")?;
        let seen_path = self.dir.join("ffmpeg-builds-serial");
        let seen: u64 = std::fs::read_to_string(&seen_path)
            .ok()
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(0);
        if parsed.serial < seen {
            bail!("the FFmpeg list is older than one already seen, so it was not used");
        }
        let _ = std::fs::create_dir_all(&self.dir);
        let _ = std::fs::write(&seen_path, parsed.serial.to_string());
        let builds = parsed.builds.get(platform).cloned().unwrap_or_default();
        if builds.is_empty() {
            bail!("no checked FFmpeg build is listed for this system yet");
        }
        Ok(builds)
    }

    fn remember_info(&self, url: &str, info: Value) {
        if !cacheable_info(&info) {
            return;
        }
        let mut cache = self.info_cache.lock();
        cache.retain(|_, (at, _)| at.elapsed() < INFO_CACHE_TTL);
        if cache.len() >= INFO_CACHE_MAX {
            if let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(k, _)| k.clone())
            {
                cache.remove(&oldest);
            }
        }
        cache.insert(
            url.trim().to_string(),
            (std::time::Instant::now(), Arc::new(info)),
        );
    }

    pub fn cached_info(&self, url: &str) -> Option<Arc<Value>> {
        let cache = self.info_cache.lock();
        cache
            .get(url.trim())
            .filter(|(at, _)| at.elapsed() < INFO_CACHE_TTL)
            .map(|(_, info)| info.clone())
    }

    pub fn forget_info(&self, url: &str) {
        self.info_cache.lock().remove(url.trim());
    }

    pub fn ytdlp_path(&self) -> PathBuf {
        if SYSTEM_TOOLS {
            return util::which("yt-dlp").unwrap_or_else(|| PathBuf::from("yt-dlp"));
        }
        self.dir.join("yt-dlp").join(exe("yt-dlp"))
    }

    fn ffmpeg_dir(&self) -> PathBuf {
        self.dir.join("ffmpeg")
    }

    fn managed_ffmpeg(&self) -> PathBuf {
        self.ffmpeg_dir().join(exe("ffmpeg"))
    }

    pub fn ffmpeg_location(&self) -> Option<PathBuf> {
        if !SYSTEM_TOOLS && self.managed_ffmpeg().is_file() {
            return Some(self.ffmpeg_dir());
        }
        util::which("ffmpeg").and_then(|p| p.parent().map(Path::to_path_buf))
    }

    pub async fn status(&self) -> ToolStatus {
        let path = self.ytdlp_path();
        let installed = path.is_file();
        let version = if installed {
            self.ytdlp_version().await
        } else {
            None
        };
        let ffmpeg = self.ffmpeg_location();
        let deno = self.deno_location();
        let deno_version = match &deno {
            Some(p) => deno_version_of(p).await,
            None => None,
        };
        ToolStatus {
            ytdlp_installed: installed,
            ytdlp_version: version,
            ytdlp_path: path.to_string_lossy().into_owned(),
            ffmpeg_available: ffmpeg.is_some(),
            ffmpeg_path: ffmpeg.map(|p| p.to_string_lossy().into_owned()),
            ffmpeg_managed: !SYSTEM_TOOLS && self.managed_ffmpeg().is_file(),
            ffmpeg_auto_install: ffmpeg_auto_install(),
            deno_available: deno.is_some(),
            deno_managed: !SYSTEM_TOOLS && self.managed_deno().is_file(),
            deno_version,
            deno_auto_install: deno_auto_install(),
            system_tools: SYSTEM_TOOLS,
        }
    }

    fn managed_deno(&self) -> PathBuf {
        self.dir.join("deno").join(exe("deno"))
    }

    pub fn deno_location(&self) -> Option<PathBuf> {
        let managed = self.managed_deno();
        if !SYSTEM_TOOLS && managed.is_file() {
            return Some(managed);
        }
        util::which("deno")
    }

    pub async fn install_deno(
        &self,
        on_progress: impl Fn(ToolProgress),
        cancel: &CancellationToken,
    ) -> Result<String> {
        if SYSTEM_TOOLS {
            return Err(from_package_manager("Deno", "deno"));
        }
        let _guard = tokio::select! {
            g = self.install_lock.lock() => g,
            _ = cancel.cancelled() => bail!("cancelled"),
        };
        let mut attempt = 1;
        loop {
            match self.fetch_deno(&on_progress, cancel).await {
                Ok(v) => return Ok(v),
                Err(e) if attempt < INSTALL_ATTEMPTS && !cancel.is_cancelled() => {
                    tracing::warn!("Deno install attempt {attempt} failed: {e:#}");
                    retry_pause(attempt, cancel).await?;
                    attempt += 1;
                }
                Err(e) => return Err(e),
            }
        }
    }

    pub async fn update_deno(&self, on_progress: impl Fn(ToolProgress)) -> Result<bool> {
        let managed = self.managed_deno();
        if SYSTEM_TOOLS || !managed.is_file() {
            return Ok(false);
        }
        let latest = latest_release_tag(&self.client, DENO_REPO).await?;
        let installed = deno_version_of(&managed).await;
        if installed.as_deref() == Some(latest.trim_start_matches('v')) {
            return Ok(false);
        }
        let _guard = self.install_lock.lock().await;
        self.fetch_deno(&on_progress, &CancellationToken::new())
            .await?;
        Ok(true)
    }

    async fn fetch_deno(
        &self,
        on_progress: &impl Fn(ToolProgress),
        cancel: &CancellationToken,
    ) -> Result<String> {
        if SYSTEM_TOOLS {
            return Err(from_package_manager("Deno", "deno"));
        }
        let Some(asset) = deno_asset() else {
            bail!("Deno is not available for this system; install it from deno.com")
        };
        tokio::fs::create_dir_all(&self.dir).await?;
        let archive = self.dir.join("deno.zip.download");
        let base = self.release_base(DENO_REPO).await;
        let url = format!("{base}/{asset}");
        self.fetch_to(&url, &archive, "Deno", on_progress, cancel)
            .await?;
        if self.verifying() {
            let sums = match self.fetch_bytes(&format!("{url}.sha256sum")).await {
                Ok(b) => String::from_utf8_lossy(&b).into_owned(),
                Err(e) => {
                    let _ = tokio::fs::remove_file(&archive).await;
                    bail!("Deno could not be checked, its checksum could not be loaded ({e:#}). {UNCHECKED_HINT}");
                }
            };
            let Some(expected) = crate::toolsig::checksum_in(&sums, None) else {
                let _ = tokio::fs::remove_file(&archive).await;
                bail!("Deno could not be checked, its checksum file holds no checksum. {UNCHECKED_HINT}");
            };
            self.check_sha256(&archive, &expected, "Deno").await?;
        }
        let staged = self.dir.join(format!("{}.new", exe("deno")));
        let (from, to) = (archive.clone(), staged.clone());
        let extracted = tokio::task::spawn_blocking(move || extract_deno(&from, &to)).await;
        let _ = tokio::fs::remove_file(&archive).await;
        extracted??;
        let version = match deno_version_of(&staged).await {
            Some(v) => v,
            None => {
                let _ = tokio::fs::remove_file(&staged).await;
                bail!("the downloaded Deno does not run on this system")
            }
        };
        let target = self.managed_deno();
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        if target.exists() {
            tokio::fs::remove_file(&target)
                .await
                .context("Deno is in use; it will be updated later")?;
        }
        tokio::fs::rename(&staged, &target).await?;
        Ok(version)
    }

    pub async fn ytdlp_version(&self) -> Option<String> {
        self.run_ytdlp_version().await.ok()
    }

    async fn run_ytdlp_version(&self) -> Result<String> {
        self.run_ytdlp_version_at(&self.ytdlp_path()).await
    }

    async fn run_ytdlp_version_at(&self, path: &Path) -> Result<String> {
        let mut cmd = Command::new(path);
        cmd.args(["--ignore-config", "--version"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("PYTHONIOENCODING", "utf-8")
            .kill_on_drop(true);
        hide_console(&mut cmd);
        let out = tokio::time::timeout(Duration::from_secs(60), cmd.output())
            .await
            .map_err(|_| anyhow!("yt-dlp did not answer within 60 seconds"))?
            .context("could not start yt-dlp")?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        if out.status.success() {
            if let Some(v) = parse_ytdlp_version(&stdout).or_else(|| parse_ytdlp_version(&stderr)) {
                return Ok(v);
            }
        }
        let detail = stderr
            .lines()
            .chain(stdout.lines())
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .take(3)
            .collect::<Vec<_>>()
            .join(" | ");
        tracing::warn!(
            "yt-dlp --version gave no version (exit {:?}): {detail}",
            out.status.code()
        );
        if detail.is_empty() {
            bail!(
                "yt-dlp started but printed nothing (exit code {}). Security software may be running it in a sandbox or blocking it; allow {} in your security software and try again.",
                out.status.code().map_or("unknown".to_string(), |c| c.to_string()),
                path.parent().unwrap_or(path).display()
            )
        }
        bail!("yt-dlp does not run on this system: {detail}")
    }

    pub async fn ytdlp_update(&self) -> ComponentUpdate {
        let path = self.ytdlp_path();
        let managed = !SYSTEM_TOOLS && path.is_file();
        let (installed, broken) = if path.is_file() {
            match self.run_ytdlp_version().await {
                Ok(v) => (Some(v), None),
                Err(e) => (None, Some(format!("{e:#}"))),
            }
        } else {
            (None, None)
        };
        let (latest, error) = if SYSTEM_TOOLS {
            (None, broken)
        } else {
            match self.latest_ytdlp_version().await {
                Ok(v) => (Some(v), broken),
                Err(e) => (None, broken.or(Some(format!("{e:#}")))),
            }
        };
        ComponentUpdate {
            id: "ytdlp".into(),
            update_available: installed.is_some() && latest.is_some() && installed != latest,
            installed,
            latest,
            managed,
            path: Some(path.to_string_lossy().into_owned()),
            error,
        }
    }

    pub async fn ffmpeg_update(&self) -> ComponentUpdate {
        let location = self.ffmpeg_location();
        let managed = !SYSTEM_TOOLS && self.managed_ffmpeg().is_file();
        let installed = match &location {
            Some(dir) => ffmpeg_version_of(&dir.join(exe("ffmpeg"))).await,
            None => None,
        };
        let mut out = ComponentUpdate {
            id: "ffmpeg".into(),
            installed,
            managed,
            path: location.map(|p| p.join(exe("ffmpeg")).to_string_lossy().into_owned()),
            ..Default::default()
        };
        if !managed {
            return out;
        }
        match self.latest_ffmpeg_source().await {
            Ok(latest) => {
                out.update_available = self
                    .read_ffmpeg_stamp()
                    .is_some_and(|(source, _)| source != latest);
                out.latest = Some(latest.chars().take(10).collect());
            }
            Err(e) => out.error = Some(format!("{e:#}")),
        }
        out
    }

    pub async fn deno_update(&self) -> ComponentUpdate {
        let location = self.deno_location();
        let managed = !SYSTEM_TOOLS && self.managed_deno().is_file();
        let installed = match &location {
            Some(p) => deno_version_of(p).await,
            None => None,
        };
        let mut out = ComponentUpdate {
            id: "deno".into(),
            installed,
            managed,
            path: location.map(|p| p.to_string_lossy().into_owned()),
            ..Default::default()
        };
        if !managed {
            return out;
        }
        match latest_release_tag(&self.client, DENO_REPO).await {
            Ok(tag) => {
                let latest = tag.trim_start_matches('v').to_string();
                out.update_available = out.installed.as_deref() != Some(latest.as_str());
                out.latest = Some(latest);
            }
            Err(e) => out.error = Some(format!("{e:#}")),
        }
        out
    }

    pub async fn latest_ytdlp_version(&self) -> Result<String> {
        latest_release_tag(&self.client, YTDLP_REPO).await
    }

    pub async fn install_ytdlp(&self, on_progress: impl Fn(ToolProgress)) -> Result<String> {
        let _guard = self.ytdlp_lock.lock().await;
        self.fetch_ytdlp(&on_progress).await
    }

    fn ytdlp_stamp_path(&self) -> PathBuf {
        self.dir.join("yt-dlp-version.txt")
    }

    pub async fn ytdlp_installed_version(&self) -> Option<String> {
        if !self.ytdlp_path().is_file() {
            return None;
        }
        if let Some(v) = self.ytdlp_version().await {
            return Some(v);
        }
        let stamp = std::fs::read_to_string(self.ytdlp_stamp_path()).ok()?;
        parse_ytdlp_version(&stamp)
    }

    async fn fetch_ytdlp(&self, on_progress: &impl Fn(ToolProgress)) -> Result<String> {
        let version = self.fetch_ytdlp_files(on_progress).await?;
        let _ = std::fs::write(self.ytdlp_stamp_path(), &version);
        Ok(version)
    }

    async fn fetch_ytdlp_files(&self, on_progress: &impl Fn(ToolProgress)) -> Result<String> {
        if SYSTEM_TOOLS {
            return Err(from_package_manager("yt-dlp", "yt-dlp"));
        }
        tokio::fs::create_dir_all(&self.dir).await?;
        let base = self.release_base(YTDLP_REPO).await;
        if let Some(asset) = ytdlp_bundle_asset() {
            return self.fetch_ytdlp_bundle(&base, asset, on_progress).await;
        }
        let tmp = self.dir.join(format!("{}.download", exe("yt-dlp")));
        let url = format!("{base}/{}", ytdlp_asset());
        self.fetch_to(&url, &tmp, "yt-dlp", on_progress, &CancellationToken::new())
            .await?;
        self.verify_ytdlp_download(&base, ytdlp_asset(), &tmp)
            .await?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
        }
        let target = self.ytdlp_path();
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        if target.exists() {
            tokio::fs::remove_file(&target)
                .await
                .context("yt-dlp is in use; wait for media downloads to finish and try again")?;
        }
        tokio::fs::rename(&tmp, &target).await?;
        match self.run_ytdlp_version_at(&target).await {
            Ok(version) => Ok(version),
            Err(e) => {
                let _ = tokio::fs::remove_file(&target).await;
                Err(e)
            }
        }
    }

    async fn fetch_ytdlp_bundle(
        &self,
        base: &str,
        asset: &str,
        on_progress: &impl Fn(ToolProgress),
    ) -> Result<String> {
        let archive = self.dir.join(format!("{asset}.download"));
        self.fetch_to(
            &format!("{base}/{asset}"),
            &archive,
            "yt-dlp",
            on_progress,
            &CancellationToken::new(),
        )
        .await?;
        self.verify_ytdlp_download(base, asset, &archive).await?;
        let staged = self.dir.join("yt-dlp.new");
        let _ = tokio::fs::remove_dir_all(&staged).await;
        let (from, to) = (archive.clone(), staged.clone());
        let extracted = tokio::task::spawn_blocking(move || extract_zip_tree(&from, &to)).await;
        let _ = tokio::fs::remove_file(&archive).await;
        if let Err(e) = extracted.map_err(anyhow::Error::from).and_then(|r| r) {
            let _ = tokio::fs::remove_dir_all(&staged).await;
            return Err(e.context("could not unpack yt-dlp"));
        }
        let version = match self.run_ytdlp_version_at(&staged.join(exe("yt-dlp"))).await {
            Ok(v) => v,
            Err(e) => {
                let _ = tokio::fs::remove_dir_all(&staged).await;
                return Err(e);
            }
        };
        let target = self.dir.join("yt-dlp");
        let old = self.dir.join("yt-dlp.old");
        let _ = tokio::fs::remove_dir_all(&old).await;
        if target.exists() {
            if let Err(e) = tokio::fs::rename(&target, &old).await {
                let _ = tokio::fs::remove_dir_all(&staged).await;
                return Err(anyhow::Error::from(e).context(
                    "yt-dlp is in use; wait for media downloads to finish and try again",
                ));
            }
        }
        tokio::fs::rename(&staged, &target).await?;
        let _ = tokio::fs::remove_dir_all(&old).await;
        let _ = tokio::fs::remove_file(self.dir.join(exe("yt-dlp"))).await;
        Ok(version)
    }

    async fn verify_ytdlp_download(&self, base: &str, asset: &str, file: &Path) -> Result<()> {
        if !self.verifying() {
            let expected = match self.fetch_bytes(&format!("{base}/SHA2-256SUMS")).await {
                Ok(b) => parse_checksum(&String::from_utf8_lossy(&b), asset),
                Err(e) => {
                    tracing::warn!("yt-dlp checksum list could not be loaded: {e:#}");
                    None
                }
            };
            return match expected {
                Some(expected) => self.check_sha256(file, &expected, "yt-dlp").await,
                None => Ok(()),
            };
        }
        let fail = |why: String| async move {
            let _ = tokio::fs::remove_file(file).await;
            Err::<(), _>(anyhow!(
                "yt-dlp could not be checked: {why}. {UNCHECKED_HINT}"
            ))
        };
        let sums = match self.fetch_bytes(&format!("{base}/SHA2-256SUMS")).await {
            Ok(b) => b,
            Err(e) => return fail(format!("its checksum list could not be loaded ({e:#})")).await,
        };
        let signature = match self.fetch_bytes(&format!("{base}/SHA2-256SUMS.sig")).await {
            Ok(b) => b,
            Err(e) => {
                return fail(format!(
                    "the signature of its checksum list could not be loaded ({e:#})"
                ))
                .await
            }
        };
        if let Err(e) = crate::toolsig::verify_ytdlp_sums(&sums, &signature) {
            return fail(format!(
                "its checksum list is not signed by the yt-dlp developers ({e:#})"
            ))
            .await;
        }
        let Some(expected) = parse_checksum(&String::from_utf8_lossy(&sums), asset) else {
            return fail(format!("{asset} is not in its signed checksum list")).await;
        };
        self.check_sha256(file, &expected, "yt-dlp").await
    }

    pub async fn ensure_ytdlp(&self, on_progress: impl Fn(ToolProgress)) -> Result<PathBuf> {
        let path = self.ytdlp_path();
        if path.is_file() {
            return Ok(path);
        }
        let _guard = self.ytdlp_lock.lock().await;
        if !path.is_file() {
            self.fetch_ytdlp(&on_progress).await?;
        }
        Ok(path)
    }

    pub async fn install_ffmpeg(
        &self,
        on_progress: impl Fn(ToolProgress),
        cancel: &CancellationToken,
    ) -> Result<()> {
        if SYSTEM_TOOLS {
            return Err(from_package_manager("FFmpeg", "ffmpeg"));
        }
        let _guard = tokio::select! {
            g = self.install_lock.lock() => g,
            _ = cancel.cancelled() => bail!("cancelled"),
        };
        if self.managed_ffmpeg().is_file() {
            return Ok(());
        }
        let mut attempt = 1;
        loop {
            match self.fetch_ffmpeg(&on_progress, cancel).await {
                Ok(()) => return Ok(()),
                Err(e) if attempt < INSTALL_ATTEMPTS && !cancel.is_cancelled() => {
                    tracing::warn!("FFmpeg install attempt {attempt} failed: {e:#}");
                    retry_pause(attempt, cancel).await?;
                    attempt += 1;
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn ffmpeg_stamp_path(&self) -> PathBuf {
        self.ffmpeg_dir().join("ffmpeg-version.json")
    }

    fn read_ffmpeg_stamp(&self) -> Option<(String, i64)> {
        parse_ffmpeg_stamp(&std::fs::read(self.ffmpeg_stamp_path()).ok()?)
    }

    fn write_ffmpeg_stamp(&self, source: &str) {
        let body = serde_json::json!({ "source": source, "installedAt": util::now_ms() });
        let _ = std::fs::write(self.ffmpeg_stamp_path(), body.to_string());
    }

    pub async fn latest_ffmpeg_source(&self) -> Result<String> {
        if self.verifying() && !SYSTEM_TOOLS && ffmpeg_platform().is_some() {
            return Ok(self.signed_ffmpeg_builds().await?.remove(0).source);
        }
        if let Some(asset) = ffmpeg_build_asset() {
            let release: Value = self
                .client
                .get("https://api.github.com/repos/yt-dlp/FFmpeg-Builds/releases/tags/latest")
                .header("Accept", "application/vnd.github+json")
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            release
                .get("assets")
                .and_then(Value::as_array)
                .and_then(|a| {
                    a.iter()
                        .find(|x| x.get("name").and_then(Value::as_str) == Some(asset))
                })
                .and_then(|x| x.get("updated_at").and_then(Value::as_str))
                .map(str::to_string)
                .ok_or_else(|| anyhow!("the FFmpeg build was not found in the latest release"))
        } else if cfg!(target_os = "macos") {
            let info: Value = self
                .client
                .get("https://evermeet.cx/ffmpeg/info/ffmpeg/release")
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            info.get("version")
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or_else(|| anyhow!("the FFmpeg version could not be read"))
        } else {
            bail!("FFmpeg is updated by the system package manager")
        }
    }

    pub async fn update_ffmpeg(&self, on_progress: impl Fn(ToolProgress)) -> Result<bool> {
        if SYSTEM_TOOLS || !self.managed_ffmpeg().is_file() {
            return Ok(false);
        }
        let latest = self.latest_ffmpeg_source().await?;
        let now = util::now_ms();
        match self.read_ffmpeg_stamp() {
            Some((source, _)) if source == latest => return Ok(false),
            Some((_, installed))
                if !cfg!(target_os = "macos") && now - installed < 7 * 24 * 3600 * 1000 =>
            {
                return Ok(false)
            }
            None => {
                let age = std::fs::metadata(self.managed_ffmpeg())
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(u64::MAX);
                if age < 7 * 24 * 3600 {
                    self.write_ffmpeg_stamp(&latest);
                    return Ok(false);
                }
            }
            _ => {}
        }
        let _guard = self.install_lock.lock().await;
        self.fetch_ffmpeg(&on_progress, &CancellationToken::new())
            .await?;
        self.write_ffmpeg_stamp(&latest);
        Ok(true)
    }

    async fn fetch_ffmpeg(
        &self,
        on_progress: &impl Fn(ToolProgress),
        cancel: &CancellationToken,
    ) -> Result<()> {
        if SYSTEM_TOOLS {
            return Err(from_package_manager("FFmpeg", "ffmpeg"));
        }
        tokio::fs::create_dir_all(&self.dir).await?;
        let staging = self.dir.join("ffmpeg-update");
        let _ = tokio::fs::remove_dir_all(&staging).await;
        tokio::fs::create_dir_all(&staging).await?;
        let candidates: Vec<Vec<(String, String, Option<String>)>> = if self.verifying() {
            let builds = match self.signed_ffmpeg_builds().await {
                Ok(b) => b,
                Err(e) => {
                    let _ = tokio::fs::remove_dir_all(&staging).await;
                    bail!("FFmpeg could not be checked: {e:#}. {UNCHECKED_HINT}");
                }
            };
            builds
                .into_iter()
                .map(|b| {
                    b.files
                        .into_iter()
                        .map(|f| (f.url, f.name, Some(f.sha256)))
                        .collect()
                })
                .collect()
        } else if let Some(asset) = ffmpeg_build_asset() {
            vec![vec![(
                format!("https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/{asset}"),
                "ffmpeg".to_string(),
                None,
            )]]
        } else if cfg!(target_os = "macos") {
            vec![vec![
                (
                    "https://evermeet.cx/ffmpeg/getrelease/zip".to_string(),
                    "ffmpeg".to_string(),
                    None,
                ),
                (
                    "https://evermeet.cx/ffmpeg/getrelease/ffprobe/zip".to_string(),
                    "ffprobe".to_string(),
                    None,
                ),
            ]]
        } else {
            bail!("Install FFmpeg with your package manager, for example `sudo apt install ffmpeg`, `sudo dnf install ffmpeg` or `sudo pacman -S ffmpeg`");
        };
        let mut last_error = None;
        for sources in candidates {
            match self
                .fetch_ffmpeg_files(&sources, &staging, on_progress, cancel)
                .await
            {
                Ok(()) => {
                    last_error = None;
                    break;
                }
                Err(e) => {
                    if cancel.is_cancelled() {
                        let _ = tokio::fs::remove_dir_all(&staging).await;
                        return Err(e);
                    }
                    tracing::warn!("FFmpeg build could not be installed: {e:#}");
                    let _ = tokio::fs::remove_dir_all(&staging).await;
                    tokio::fs::create_dir_all(&staging).await?;
                    last_error = Some(e);
                }
            }
        }
        if let Some(e) = last_error {
            let _ = tokio::fs::remove_dir_all(&staging).await;
            return Err(e);
        }
        if !staging.join(exe("ffmpeg")).is_file() {
            let _ = tokio::fs::remove_dir_all(&staging).await;
            bail!("ffmpeg was not found in the downloaded archive");
        }
        tokio::fs::create_dir_all(self.ffmpeg_dir()).await?;
        for name in [exe("ffmpeg"), exe("ffprobe")] {
            let from = staging.join(&name);
            if from.is_file() {
                let to = self.ffmpeg_dir().join(&name);
                if to.exists() {
                    tokio::fs::remove_file(&to)
                        .await
                        .context("FFmpeg is in use; it will be updated later")?;
                }
                tokio::fs::rename(&from, &to).await?;
            }
        }
        let _ = tokio::fs::remove_dir_all(&staging).await;
        Ok(())
    }

    async fn fetch_ffmpeg_files(
        &self,
        sources: &[(String, String, Option<String>)],
        staging: &Path,
        on_progress: &impl Fn(ToolProgress),
        cancel: &CancellationToken,
    ) -> Result<()> {
        for (url, label, sha256) in sources {
            let tar = url.ends_with(".tar.xz");
            let ext = if tar { "tar.xz" } else { "zip" };
            let archive = self.dir.join(format!("{label}.{ext}.download"));
            self.fetch_to(url, &archive, label, on_progress, cancel)
                .await?;
            if let Some(expected) = sha256 {
                self.check_sha256(&archive, expected, "FFmpeg").await?;
            }
            let target = staging.to_path_buf();
            let archive2 = archive.clone();
            let extracted = tokio::task::spawn_blocking(move || {
                if tar {
                    extract_ffmpeg_tar(&archive2, &target)
                } else {
                    extract_ffmpeg(&archive2, &target)
                }
            })
            .await;
            let _ = tokio::fs::remove_file(&archive).await;
            extracted??;
        }
        Ok(())
    }

    async fn fetch_to(
        &self,
        url: &str,
        dest: &Path,
        label: &str,
        on_progress: &impl Fn(ToolProgress),
        cancel: &CancellationToken,
    ) -> Result<()> {
        let client = download_client();
        let mut headers = reqwest::header::HeaderMap::new();
        let probe = engine::probe_with_fallback(client, url, &mut headers)
            .await
            .with_context(|| format!("download of {label} failed"))?;
        let progress = Progress::new(probe.total, &[], 8);
        let job = Arc::new(engine::Job {
            client: client.clone(),
            url: probe.final_url.clone(),
            headers,
            part: dest.to_path_buf(),
            resumable: probe.resumable,
            progress: progress.clone(),
            cancel: cancel.child_token(),
            limiters: Vec::new(),
            retries: 4,
            transform: None,
            if_range: probe.validator.clone(),
            max_request: None,
            window: None,
        });
        let mut run = tokio::spawn(engine::run(job));
        let mut tick = tokio::time::interval(Duration::from_millis(250));
        let mut meter = SpeedMeter::default();
        let mut report = |done: bool| {
            let downloaded = progress.downloaded();
            ToolProgress {
                tool: label.to_string(),
                downloaded,
                total: progress.total(),
                speed: meter.sample(downloaded),
                done,
            }
        };
        let finished = loop {
            tokio::select! {
                r = &mut run => break r.context("download task failed")?,
                _ = tick.tick() => on_progress(report(false)),
            }
        };
        on_progress(report(true));
        match finished {
            Ok(true) => Ok(()),
            Ok(false) => {
                let _ = tokio::fs::remove_file(dest).await;
                bail!("cancelled")
            }
            Err(e) => {
                let _ = tokio::fs::remove_file(dest).await;
                Err(e.context(format!("download of {label} failed")))
            }
        }
    }

    pub async fn probe(
        &self,
        url: &str,
        cookies: Option<&Path>,
        browser: &str,
    ) -> Result<MediaInfo> {
        self.probe_stream(url, cookies, browser, None, None).await
    }

    pub async fn probe_stream(
        &self,
        url: &str,
        cookies: Option<&Path>,
        browser: &str,
        referer: Option<&str>,
        user_agent: Option<&str>,
    ) -> Result<MediaInfo> {
        let reuse = || cookies.is_none().then(|| self.cached_info(url)).flatten();
        if let Some(v) = reuse() {
            return Ok(parse_info(&v));
        }
        let turn = ProbeTurn::new(&self.probing, url.trim());
        let _turn = turn.gate.lock().await;
        match reuse() {
            Some(v) => Ok(parse_info(&v)),
            None => {
                self.run_probe(url, cookies, browser, referer, user_agent)
                    .await
            }
        }
    }

    async fn run_probe(
        &self,
        url: &str,
        cookies: Option<&Path>,
        browser: &str,
        referer: Option<&str>,
        user_agent: Option<&str>,
    ) -> Result<MediaInfo> {
        let exe = self.ensure_ytdlp(|_| {}).await?;
        let mut cmd = Command::new(exe);
        cmd.args(["--ignore-config", "--encoding", "utf-8"]);
        cmd.args(["-J", "--flat-playlist", "--no-warnings", "--skip-download"]);
        apply_cookies(&mut cmd, cookies, browser);
        if let Some(referer) = referer.filter(|r| r.starts_with("http")) {
            cmd.arg("--referer").arg(referer);
        }
        if let Some(agent) = user_agent.filter(|a| !a.trim().is_empty()) {
            cmd.arg("--user-agent").arg(agent);
        }
        apply_js_runtime(&mut cmd, self.deno_location().as_deref());
        cmd.arg("--").arg(url);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("PYTHONIOENCODING", "utf-8")
            .kill_on_drop(true);
        hide_console(&mut cmd);
        let out = tokio::time::timeout(Duration::from_secs(90), cmd.output())
            .await
            .map_err(|_| anyhow!("yt-dlp took too long to answer"))??;
        if !out.status.success() {
            bail!(last_error(&String::from_utf8_lossy(&out.stderr)));
        }
        let v: Value =
            serde_json::from_slice(&out.stdout).context("yt-dlp returned invalid JSON")?;
        let info = parse_info(&v);
        self.remember_info(url, v);
        Ok(info)
    }
}

const INSTAGRAM_PAGES: &[&str] = &[
    "p", "reel", "reels", "tv", "stories", "explore", "accounts", "direct", "about", "legal",
];

pub fn instagram_profile(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else {
        return false;
    };
    let host = u.host_str().unwrap_or("").to_ascii_lowercase();
    if host != "instagram.com" && !host.ends_with(".instagram.com") {
        return false;
    }
    let parts: Vec<&str> = u
        .path_segments()
        .map(|s| s.filter(|p| !p.is_empty()).collect())
        .unwrap_or_default();
    match parts.as_slice() {
        [user] => !INSTAGRAM_PAGES.contains(user),
        [user, tab] => {
            !INSTAGRAM_PAGES.contains(user) && matches!(*tab, "reels" | "tagged" | "saved" | "igtv")
        }
        _ => false,
    }
}

pub fn site_name(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| {
            u.host_str()
                .map(|h| h.trim_start_matches("www.").to_string())
        })
        .unwrap_or_else(|| "this site".into())
}

pub fn is_youtube(url: &str) -> bool {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
        .is_some_and(|h| {
            h == "youtu.be"
                || h == "youtube.com"
                || h.ends_with(".youtube.com")
                || h == "youtube-nocookie.com"
        })
}

pub fn needs_sign_in(error: &str) -> bool {
    let e = error.to_lowercase();
    [
        "sign in",
        "private video",
        "members-only",
        "join this channel",
        "not a bot",
        "age-restricted",
        "inappropriate for some users",
        "login required",
        "need to log in",
        "log in to access",
    ]
    .iter()
    .any(|k| e.contains(k))
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Failure {
    Wait(u64),
    Expired,
    Network,
    Corrupt,
    Other,
}

pub fn classify_failure(error: &str) -> Failure {
    let e = error.to_lowercase();
    if let Some(at) = e.find("the site asks to wait ") {
        let digits: String = e[at + "the site asks to wait ".len()..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if let Ok(secs) = digits.parse::<u64>() {
            return Failure::Wait(secs.max(1));
        }
    }
    const EXPIRED: [&str; 5] = [
        "http 403",
        "http 410",
        "link has expired",
        "link expired",
        "url has expired",
    ];
    if EXPIRED.iter().any(|k| e.contains(k)) {
        return Failure::Expired;
    }
    const CORRUPT: [&str; 7] = [
        "invalid data found",
        "error opening input",
        "postprocessing:",
        "moov atom not found",
        "conversion failed",
        "unable to merge",
        "could not find codec parameters",
    ];
    const NETWORK: [&str; 30] = [
        "unable to download",
        "http error 403",
        "http error 5",
        "timed out",
        "timeout",
        "connection reset",
        "connection aborted",
        "connection refused",
        "connection closed",
        "connection interrupted",
        "remote end closed",
        "eof occurred",
        "ssl",
        "tls",
        "certificate",
        "getaddrinfo",
        "name resolution",
        "name or service not known",
        "no route",
        "network is unreachable",
        "could not connect",
        "error sending request",
        "incompleteread",
        "giving up after",
        "got error",
        "download stalled",
        "os error 10053",
        "os error 10054",
        "os error 10060",
        "os error 10051",
    ];
    if CORRUPT.iter().any(|k| e.contains(k)) {
        Failure::Corrupt
    } else if NETWORK.iter().any(|k| e.contains(k)) {
        Failure::Network
    } else {
        Failure::Other
    }
}

pub fn cookies_rejected(error: &str) -> bool {
    let e = error.to_lowercase();
    e.contains("page needs to be reloaded") || e.contains("cookies are no longer valid")
}

static PROXY: parking_lot::RwLock<Option<String>> = parking_lot::RwLock::new(None);

static SOURCE_ADDRESS: parking_lot::RwLock<Option<std::net::IpAddr>> =
    parking_lot::RwLock::new(None);

pub fn set_proxy(proxy: Option<String>) {
    *PROXY.write() = proxy;
}

pub fn set_source_address(ip: Option<std::net::IpAddr>) {
    *SOURCE_ADDRESS.write() = ip;
}

fn apply_cookies(cmd: &mut Command, cookies: Option<&Path>, browser: &str) {
    if let Some(proxy) = PROXY.read().as_deref() {
        cmd.arg("--proxy").arg(proxy);
    }
    if let Some(ip) = *SOURCE_ADDRESS.read() {
        cmd.arg("--source-address").arg(ip.to_string());
    }
    if let Some(file) = cookies {
        cmd.arg("--cookies").arg(file);
    } else if !browser.trim().is_empty() {
        cmd.arg("--cookies-from-browser").arg(browser.trim());
    }
}

fn parse_info(v: &Value) -> MediaInfo {
    let is_playlist = v.get("_type").and_then(Value::as_str) == Some("playlist");
    let mut heights: Vec<u32> = v
        .get("formats")
        .and_then(Value::as_array)
        .map(|formats| {
            formats
                .iter()
                .filter(|f| f.get("vcodec").and_then(Value::as_str) != Some("none"))
                .filter_map(|f| f.get("height").and_then(Value::as_u64))
                .map(|h| h as u32)
                .collect()
        })
        .unwrap_or_default();
    heights.sort_unstable_by(|a, b| b.cmp(a));
    heights.dedup();
    let audio_only = v
        .get("formats")
        .and_then(Value::as_array)
        .filter(|f| !f.is_empty())
        .is_some_and(|formats| {
            formats.iter().all(|f| {
                f.get("vcodec").and_then(Value::as_str) == Some("none")
                    && f.get("height").and_then(Value::as_u64).is_none()
                    && f.get("width").and_then(Value::as_u64).is_none()
            })
        });
    let thumbnail = v
        .get("thumbnail")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            v.get("thumbnails")
                .and_then(Value::as_array)
                .and_then(|t| t.last())
                .and_then(|t| t.get("url"))
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    MediaInfo {
        title: v
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("media")
            .to_string(),
        thumbnail,
        duration: v.get("duration").and_then(Value::as_f64),
        uploader: v
            .get("uploader")
            .or_else(|| v.get("channel"))
            .and_then(Value::as_str)
            .map(str::to_string),
        site: v
            .get("extractor_key")
            .and_then(Value::as_str)
            .map(str::to_string),
        heights,
        audio_only,
        is_playlist,
        entries: v
            .get("entries")
            .and_then(Value::as_array)
            .map(|e| e.len() as u32),
        filesize: v
            .get("filesize")
            .or_else(|| v.get("filesize_approx"))
            .and_then(Value::as_u64),
        sizes: quality_sizes(v),
    }
}

const INSTALL_ATTEMPTS: u32 = 3;

async fn retry_pause(attempt: u32, cancel: &CancellationToken) -> Result<()> {
    tokio::select! {
        _ = tokio::time::sleep(Duration::from_secs(5 * u64::from(attempt))) => Ok(()),
        _ = cancel.cancelled() => bail!("cancelled"),
    }
}

async fn ffmpeg_version_of(path: &Path) -> Option<String> {
    let mut cmd = Command::new(path);
    cmd.arg("-version").stdin(Stdio::null());
    hide_console(&mut cmd);
    let out = tokio::time::timeout(Duration::from_secs(20), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_ffmpeg_version(&String::from_utf8_lossy(&out.stdout))
}

fn parse_ytdlp_version(text: &str) -> Option<String> {
    text.lines().map(str::trim).find_map(|line| {
        let word = line.split_whitespace().next()?;
        let parts: Vec<&str> = word.split('.').collect();
        let ok = parts.len() >= 3
            && parts[0].len() == 4
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
        ok.then(|| word.to_string())
    })
}

fn parse_ffmpeg_version(text: &str) -> Option<String> {
    let first = text.lines().next()?;
    let rest = first.trim().strip_prefix("ffmpeg version ")?;
    let version = rest.split_whitespace().next()?;
    Some(version.chars().take(40).collect())
}

async fn deno_version_of(path: &Path) -> Option<String> {
    let mut cmd = Command::new(path);
    cmd.arg("--version").stdin(Stdio::null());
    hide_console(&mut cmd);
    let out = tokio::time::timeout(Duration::from_secs(20), cmd.output())
        .await
        .ok()?
        .ok()?;
    out.status
        .success()
        .then(|| parse_deno_version(&String::from_utf8_lossy(&out.stdout)))
        .flatten()
}

fn extract_deno(archive: &Path, dest: &Path) -> Result<()> {
    let file = std::fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name()?.replace('\\', "/");
        if name.rsplit('/').next() == Some(exe("deno").as_str()) {
            let mut out = std::fs::File::create(dest)?;
            std::io::copy(&mut entry, &mut out)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(dest, std::fs::Permissions::from_mode(0o755))?;
            }
            return Ok(());
        }
    }
    bail!("deno was not found in the downloaded archive")
}

fn extract_ffmpeg(archive: &Path, dir: &Path) -> Result<()> {
    let file = std::fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name()?.replace('\\', "/");
        let base = name.rsplit('/').next().unwrap_or(&name).to_string();
        if base == exe("ffmpeg") || base == exe("ffprobe") {
            let out_path = dir.join(&base);
            let mut out = std::fs::File::create(&out_path)?;
            std::io::copy(&mut entry, &mut out)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&out_path, std::fs::Permissions::from_mode(0o755))?;
            }
        }
    }
    Ok(())
}

fn extract_ffmpeg_tar(archive: &Path, dir: &Path) -> Result<()> {
    let raw = dir.join("unpacked");
    std::fs::create_dir_all(&raw)?;
    let untar = |members: &[&str]| {
        std::process::Command::new("tar")
            .arg("-xJf")
            .arg(archive)
            .arg("-C")
            .arg(&raw)
            .args(members)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context("tar is needed to unpack FFmpeg")
    };
    let mut status = untar(&["--wildcards", "*/bin/ffmpeg", "*/bin/ffprobe"])?;
    if !status.success() {
        status = untar(&[])?;
    }
    if !status.success() {
        let _ = std::fs::remove_dir_all(&raw);
        bail!("FFmpeg could not be unpacked (tar exited with {status})");
    }
    for top in std::fs::read_dir(&raw)?.flatten() {
        for name in ["ffmpeg", "ffprobe"] {
            let from = top.path().join("bin").join(name);
            if from.is_file() {
                let to = dir.join(name);
                std::fs::rename(&from, &to)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o755))?;
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&raw);
    Ok(())
}

pub async fn latest_release_tag(client: &reqwest::Client, repo: &str) -> Result<String> {
    match latest_release_tag_api(client, repo).await {
        Ok(tag) => Ok(tag),
        Err(e) => {
            crate::updates::latest_tag_from_page(client, &format!("https://github.com/{repo}"))
                .await
                .map_err(|page| anyhow!("{e:#}; the release page did not help either: {page:#}"))
        }
    }
}

async fn latest_release_tag_api(client: &reqwest::Client, repo: &str) -> Result<String> {
    #[derive(serde::Deserialize)]
    struct Release {
        tag_name: String,
    }
    let release: Release = client
        .get(format!(
            "https://api.github.com/repos/{repo}/releases/latest"
        ))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(release.tag_name)
}

fn last_error(stderr: &str) -> String {
    stderr
        .lines()
        .rev()
        .find(|l| l.contains("ERROR"))
        .or_else(|| stderr.lines().rev().find(|l| !l.trim().is_empty()))
        .map(|l| l.trim().trim_start_matches("ERROR:").trim().to_string())
        .unwrap_or_else(|| "yt-dlp failed".to_string())
}

#[derive(Clone)]
pub struct MediaJob {
    pub exe: PathBuf,
    pub url: String,
    pub dir: PathBuf,
    pub quality: String,
    pub container: String,
    pub playlist: bool,
    pub fragments: u32,
    pub rate_limit: u64,
    pub ffmpeg: Option<PathBuf>,
    pub cookies_file: Option<PathBuf>,
    pub cookies_browser: String,
    pub embed_metadata: bool,
    pub embed_thumbnail: bool,
    pub filename: Option<String>,
    pub js_runtime: Option<PathBuf>,
    pub local_info: Option<PathBuf>,
    pub referer: Option<String>,
    pub user_agent: Option<String>,
}

fn apply_stream_headers(cmd: &mut Command, job: &MediaJob) {
    if let Some(referer) = job.referer.as_deref().filter(|r| r.starts_with("http")) {
        cmd.arg("--referer").arg(referer);
    }
    if let Some(agent) = job.user_agent.as_deref().filter(|a| !a.trim().is_empty()) {
        cmd.arg("--user-agent").arg(agent);
    }
}

fn output_template(job: &MediaJob) -> String {
    let named = job
        .filename
        .as_deref()
        .map(output_name)
        .filter(|n| !n.is_empty());
    match (&named, job.playlist) {
        (_, true) => {
            "%(playlist_title|Playlist).120B/%(playlist_index)03d - %(title).150B [%(id)s].%(ext)s"
                .to_string()
        }
        (Some(name), false) => format!("{name}.%(ext)s"),
        (None, false) => "%(title).180B [%(id)s].%(ext)s".to_string(),
    }
}

pub async fn extract(job: &MediaJob, cached: Option<&Value>) -> Result<Value> {
    if let Some(info) = cached {
        match extract_from(job, info).await {
            Ok(v) if direct_formats(&v).is_some() => return Ok(v),
            Ok(_) => {}
            Err(e) => tracing::info!("could not reuse the video information: {e:#}"),
        }
    }
    extract_from_site(job).await
}

struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

async fn extract_from(job: &MediaJob, info: &Value) -> Result<Value> {
    let file =
        TempFile(std::env::temp_dir().join(format!("mdm-info-{}.json", uuid::Uuid::new_v4())));
    tokio::fs::write(&file.0, serde_json::to_vec(info)?).await?;
    let mut cmd = Command::new(&job.exe);
    cmd.args([
        "--ignore-config",
        "--encoding",
        "utf-8",
        "-J",
        "--no-warnings",
    ])
    .arg("-P")
    .arg(&job.dir)
    .args(["-o", output_template(job).as_str()]);
    if let Some(ff) = &job.ffmpeg {
        cmd.arg("--ffmpeg-location").arg(ff);
    }
    cmd.args(format_args(
        &job.quality,
        job.ffmpeg.is_some(),
        &job.container,
    ));
    apply_stream_headers(&mut cmd, job);
    apply_js_runtime(&mut cmd, job.js_runtime.as_deref());
    cmd.arg("--load-info-json").arg(&file.0);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .kill_on_drop(true);
    hide_console(&mut cmd);
    let out = tokio::time::timeout(Duration::from_secs(30), cmd.output()).await;
    drop(file);
    let out = out.map_err(|_| anyhow!("yt-dlp took too long to answer"))??;
    if !out.status.success() {
        bail!(last_error(&String::from_utf8_lossy(&out.stderr)));
    }
    serde_json::from_slice(&out.stdout).context("yt-dlp returned invalid JSON")
}

async fn extract_from_site(job: &MediaJob) -> Result<Value> {
    let mut cmd = Command::new(&job.exe);
    cmd.args([
        "--ignore-config",
        "--encoding",
        "utf-8",
        "-J",
        "--no-warnings",
        "--no-playlist",
    ])
    .arg("-P")
    .arg(&job.dir)
    .args(["-o", output_template(job).as_str()]);
    if let Some(ff) = &job.ffmpeg {
        cmd.arg("--ffmpeg-location").arg(ff);
    }
    cmd.args(format_args(
        &job.quality,
        job.ffmpeg.is_some(),
        &job.container,
    ));
    apply_cookies(&mut cmd, job.cookies_file.as_deref(), &job.cookies_browser);
    apply_stream_headers(&mut cmd, job);
    apply_js_runtime(&mut cmd, job.js_runtime.as_deref());
    cmd.arg("--").arg(&job.url);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .kill_on_drop(true);
    hide_console(&mut cmd);
    let out = tokio::time::timeout(Duration::from_secs(90), cmd.output())
        .await
        .map_err(|_| anyhow!("yt-dlp took too long to answer"))??;
    if !out.status.success() {
        bail!(last_error(&String::from_utf8_lossy(&out.stderr)));
    }
    serde_json::from_slice(&out.stdout).context("yt-dlp returned invalid JSON")
}

pub fn direct_formats(info: &Value) -> Option<Vec<Value>> {
    if info.get("_type").and_then(Value::as_str) == Some("playlist")
        || info.get("is_live").and_then(Value::as_bool) == Some(true)
    {
        return None;
    }
    let picked: Vec<Value> = match info.get("requested_formats").and_then(Value::as_array) {
        Some(list) if !list.is_empty() => list.clone(),
        _ => vec![info.clone()],
    };
    let direct = |f: &Value| {
        matches!(
            f.get("protocol").and_then(Value::as_str),
            Some("https" | "http")
        ) && f
            .get("url")
            .and_then(Value::as_str)
            .is_some_and(|u| u.starts_with("http"))
            && f.get("format_id").and_then(Value::as_str).is_some()
    };
    picked.iter().all(direct).then_some(picked)
}

pub fn available_in(formats: &[Value], now_secs: f64) -> Option<Duration> {
    let latest = formats
        .iter()
        .filter_map(|f| f.get("available_at").and_then(Value::as_f64))
        .fold(f64::NAN, f64::max);
    if !latest.is_finite() || latest <= now_secs {
        return None;
    }
    Some(Duration::from_secs_f64((latest - now_secs + 0.5).min(30.0)))
}

pub fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn format_headers(format: &Value) -> reqwest::header::HeaderMap {
    use reqwest::header::{HeaderMap, HeaderName, HeaderValue, COOKIE};
    let mut headers = HeaderMap::new();
    if let Some(map) = format.get("http_headers").and_then(Value::as_object) {
        for (k, v) in map {
            if let (Ok(name), Some(Ok(value))) = (
                HeaderName::from_bytes(k.as_bytes()),
                v.as_str().map(HeaderValue::from_str),
            ) {
                headers.insert(name, value);
            }
        }
    }
    if let Some(raw) = format.get("cookies").and_then(Value::as_str) {
        const ATTRIBUTES: &[&str] = &[
            "domain", "path", "expires", "max-age", "secure", "httponly", "samesite",
        ];
        let pairs: Vec<&str> = raw
            .split(';')
            .map(str::trim)
            .filter(|part| {
                part.split_once('=').is_some_and(|(k, _)| {
                    !ATTRIBUTES.contains(&k.trim().to_ascii_lowercase().as_str())
                })
            })
            .collect();
        if let Ok(value) = HeaderValue::from_str(&pairs.join("; ")) {
            if !pairs.is_empty() {
                headers.insert(COOKIE, value);
            }
        }
    }
    headers
}

pub fn use_local_files(info: &mut Value, local: &[(String, PathBuf)]) {
    let file_url = |p: &Path| url::Url::from_file_path(p).ok().map(|u| u.to_string());
    let swap = |f: &mut Value| {
        let id = f
            .get("format_id")
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some((_, path)) = local.iter().find(|(fid, _)| Some(fid) == id.as_ref()) {
            if let Some(u) = file_url(path) {
                f["url"] = Value::String(u);
                if let Some(obj) = f.as_object_mut() {
                    obj.remove("fragments");
                    obj.remove("downloader_options");
                }
            }
        }
    };
    for key in ["formats", "requested_formats"] {
        if let Some(list) = info.get_mut(key).and_then(Value::as_array_mut) {
            list.iter_mut().for_each(swap);
        }
    }
    if info.get("requested_formats").is_none() {
        swap(info);
    }
}

fn youtube_split_args(url: &str, fragments: u32) -> &'static [&'static str] {
    if fragments > 1 && is_youtube(url) {
        &["--extractor-args", "youtube:formats=dashy"]
    } else {
        &[]
    }
}

fn apply_js_runtime(cmd: &mut Command, runtime: Option<&Path>) {
    if let Some(p) = runtime {
        cmd.arg("--js-runtimes")
            .arg(format!("deno:{}", p.to_string_lossy()));
    }
}

#[derive(Debug, Clone)]
pub enum MediaEvent {
    Progress {
        downloaded: u64,
        total: Option<u64>,
        estimate: Option<u64>,
        speed: Option<u64>,
        eta: Option<u64>,
        index: Option<u32>,
        count: Option<u32>,
    },
    Phase(String),
    Title(String),
    Size(u64),
    Plan(Vec<u64>),
    File(PathBuf),
    Destination(PathBuf),
}

#[derive(Default, Debug)]
pub struct MediaTotals {
    finished: u64,
    part_seen: u64,
    part_total: Option<u64>,
    exact: Option<u64>,
    shown: u64,
    guess: Option<u64>,
    plan: Vec<u64>,
    part_index: usize,
    planned_total: Option<u64>,
}

impl MediaTotals {
    pub fn set_exact(&mut self, size: u64) {
        if size > 0 {
            self.exact = Some(size);
        }
    }

    pub fn set_plan(&mut self, parts: Vec<u64>) {
        if parts.len() > 1 && parts.iter().all(|p| *p > 0) {
            self.plan = parts;
        }
    }

    pub fn update(
        &mut self,
        downloaded: u64,
        total: Option<u64>,
        estimate: Option<u64>,
    ) -> (u64, Option<u64>) {
        let part_done = match self.part_total {
            Some(t) => t > 0 && self.part_seen >= t / 10 * 9,
            None => self.part_seen > 0,
        };
        if part_done && downloaded < self.part_seen / 4 {
            self.finished += self.part_total.unwrap_or(0).max(self.part_seen);
            self.part_seen = 0;
            self.part_total = None;
            self.part_index += 1;
        }
        self.part_seen = self.part_seen.max(downloaded);
        if let Some(t) = total {
            self.part_total = Some(t.max(self.part_seen));
        }
        self.shown = self.shown.max(self.finished + self.part_seen);
        let size = if let Some(e) = self.exact {
            Some(e.max(self.shown))
        } else if let Some(t) = self.part_total {
            let ahead: u64 = self
                .plan
                .iter()
                .skip(self.part_index + 1)
                .map(|p| p + p / 100)
                .sum();
            let fresh = self.finished + t + ahead;
            let kept = match self.planned_total {
                Some(p) if fresh <= p && p - fresh <= p / 50 && p >= self.shown => p,
                _ => fresh,
            };
            if !self.plan.is_empty() {
                self.planned_total = Some(kept);
            }
            Some(kept)
        } else {
            let fresh = estimate
                .filter(|e| *e > 0 && self.part_seen as f64 >= *e as f64 * 0.2)
                .map(|e| self.finished + e.max(self.part_seen));
            match (self.guess, fresh) {
                (Some(g), _) if (self.shown as f64) < g as f64 * 0.98 => Some(g),
                (_, Some(f)) => {
                    let g = f.max(self.shown + self.shown / 50);
                    self.guess = Some(g);
                    Some(g)
                }
                (g, None) => g.map(|g| g.max(self.shown)),
            }
        };
        (self.shown, size.filter(|t| *t >= self.shown))
    }
}

pub fn planned_sizes(line: &str) -> Option<Vec<u64>> {
    let fields: Vec<&str> = line.split('|').collect();
    let list = |i: usize| -> Vec<Option<u64>> {
        fields
            .get(i)
            .and_then(|f| serde_json::from_str::<Vec<Value>>(f.trim()).ok())
            .unwrap_or_default()
            .iter()
            .map(|v| v.as_f64().filter(|n| *n > 0.0).map(|n| n as u64))
            .collect()
    };
    let exact = list(0);
    let approx = list(3);
    let rates = fields
        .get(4)
        .and_then(|f| serde_json::from_str::<Vec<Value>>(f.trim()).ok())
        .unwrap_or_default();
    let duration = fields
        .get(5)
        .and_then(|f| f.trim().parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.0);
    let from_rate = |i: usize| {
        let kbps = rates
            .get(i)?
            .as_f64()
            .filter(|r| r.is_finite() && *r > 0.0)?;
        Some((kbps * 125.0 * duration?) as u64)
    };
    let count = fields
        .get(1)
        .and_then(|f| serde_json::from_str::<Vec<Value>>(f.trim()).ok())
        .map(|v| v.len())
        .unwrap_or(0);
    if count < 2 {
        return None;
    }
    (0..count)
        .map(|i| {
            exact
                .get(i)
                .copied()
                .flatten()
                .or_else(|| approx.get(i).copied().flatten())
                .or_else(|| from_rate(i))
        })
        .collect()
}

pub fn exact_size(line: &str) -> Option<u64> {
    let mut parts = line.splitn(4, '|');
    let sizes: Vec<u64> = serde_json::from_str::<Vec<Value>>(parts.next()?.trim())
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_u64)
        .collect();
    let formats = serde_json::from_str::<Vec<Value>>(parts.next()?.trim())
        .map(|v| v.len())
        .unwrap_or(0);
    if formats > 0 {
        return (sizes.len() == formats).then(|| sizes.iter().sum());
    }
    parts.next()?.trim().parse().ok().filter(|n| *n > 0)
}

const PROGRESS_PREFIX: &str = "[MDM]";

fn video_sort(height: Option<u32>, container: &str) -> String {
    let res = height.map_or_else(|| "res".to_string(), |h| format!("res:{h}"));
    match container.to_ascii_lowercase().as_str() {
        "mp4" | "mp4-h264" | "mov" | "avi" | "flv" => format!("{res},vcodec:h264,fps,acodec:aac"),
        "webm" => format!("{res},fps,ext:webm:webm"),
        _ => format!("{res},fps,ext:mp4:m4a"),
    }
}

const AUDIO_FORMATS: &[&str] = &["m4a", "opus", "aac", "flac", "wav", "alac", "vorbis"];

const HEIGHT_TIERS: &[u32] = &[6480, 4320, 2880, 2160, 1440, 1080, 720, 480, 360, 240, 144];

fn merge_format(container: &str) -> String {
    match container.to_ascii_lowercase().as_str() {
        "mp4-h264" | "mp4" => "mp4".into(),
        "webm" => "webm/mp4/mkv".into(),
        "mov" | "avi" | "flv" => format!("{}/mkv", container.to_ascii_lowercase()),
        other => other.into(),
    }
}

fn video_selector(cap: Option<u32>, container: &str) -> String {
    let (video, only) = match container.to_ascii_lowercase().as_str() {
        "webm" => ("[ext=webm]", "[ext=webm]"),
        "mp4-h264" => ("[vcodec^=avc]", "[acodec^=mp4a]"),
        _ => ("", ""),
    };
    let limit = cap
        .map(|h| format!("[height<=?{h}]{video}"))
        .unwrap_or_else(|| video.to_string());
    let mut choices: Vec<String> = HEIGHT_TIERS
        .iter()
        .filter(|t| cap.is_none_or(|c| **t <= c))
        .flat_map(|t| {
            [
                format!("bv*[height>={t}]{limit}[filesize>0]+ba{only}[filesize>0]"),
                format!("bv*[height>={t}]{limit}+ba{only}"),
            ]
        })
        .collect();
    choices.push(format!("bv*{limit}+ba{only}"));
    choices.push(format!("b{limit}"));
    choices.push("bv*+ba/b".into());
    choices.join("/")
}

pub const SAFE_VIDEO: &str = "safe-video";

pub fn has_video_stream(ffmpeg_dir: &Path, file: &Path) -> Option<bool> {
    let mut cmd = std::process::Command::new(ffmpeg_dir.join(exe("ffmpeg")));
    cmd.args(["-hide_banner", "-nostdin", "-i"])
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    if !text.contains("Stream #") {
        return None;
    }
    Some(streams_have_video(&text))
}

fn probe_text(ffmpeg_dir: &Path, file: &Path) -> Option<String> {
    let mut cmd = std::process::Command::new(ffmpeg_dir.join(exe("ffmpeg")));
    cmd.args(["-hide_banner", "-nostdin", "-i"])
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    text.contains("Stream #").then_some(text)
}

fn codec_of(ffmpeg_output: &str, kind: &str) -> Option<String> {
    let marker = format!("{kind}: ");
    ffmpeg_output
        .lines()
        .filter(|l| l.contains("Stream #") && !l.contains("attached pic"))
        .find_map(|l| {
            let rest = &l[l.find(&marker)? + marker.len()..];
            let codec: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            (!codec.is_empty()).then(|| codec.to_ascii_lowercase())
        })
}

pub async fn to_h264(
    ffmpeg_dir: &Path,
    file: &Path,
    cancel: &CancellationToken,
) -> Result<Option<PathBuf>> {
    let (dir, f) = (ffmpeg_dir.to_path_buf(), file.to_path_buf());
    let Some(text) = tokio::task::spawn_blocking(move || probe_text(&dir, &f)).await? else {
        return Ok(None);
    };
    match codec_of(&text, "Video") {
        Some(c) if c != "h264" => {}
        _ => return Ok(None),
    }
    let aac = codec_of(&text, "Audio").is_some_and(|c| c == "aac");
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "video".into());
    let part = file.with_file_name(format!(".{stem}.h264.mdmpart.mp4"));
    let mut cmd = Command::new(ffmpeg_dir.join(exe("ffmpeg")));
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y", "-i"])
        .arg(file)
        .args([
            "-map", "0:v:0", "-map", "0:a:0?", "-c:v", "libx264", "-preset", "veryfast", "-crf",
            "20", "-pix_fmt", "yuv420p",
        ])
        .args(if aac {
            vec!["-c:a", "copy"]
        } else {
            vec!["-c:a", "aac", "-b:a", "192k"]
        })
        .args(["-movflags", "+faststart", "-f", "mp4"])
        .arg(&part)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    hide_console(&mut cmd);
    let mut child = cmd.spawn().context("could not start FFmpeg")?;
    let pid = child.id();
    let mut stderr = child.stderr.take();
    let status = tokio::select! {
        _ = cancel.cancelled() => {
            kill_tree(&mut child, pid).await;
            let _ = tokio::fs::remove_file(&part).await;
            bail!("cancelled");
        }
        s = child.wait() => s?,
    };
    if !status.success() {
        let mut msg = String::new();
        if let Some(e) = stderr.as_mut() {
            use tokio::io::AsyncReadExt;
            let _ = e.read_to_string(&mut msg).await;
        }
        let _ = tokio::fs::remove_file(&part).await;
        bail!(
            "FFmpeg could not convert the video: {}",
            msg.lines().last().unwrap_or("unknown error")
        );
    }
    let target = file.with_extension("mp4");
    tokio::fs::remove_file(file).await?;
    tokio::fs::rename(&part, &target).await?;
    Ok(Some(target))
}

fn streams_have_video(ffmpeg_output: &str) -> bool {
    ffmpeg_output
        .lines()
        .any(|l| l.contains("Stream #") && l.contains("Video:") && !l.contains("attached pic"))
}

pub fn is_video_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .is_some_and(|e| {
            matches!(
                e.as_str(),
                "mp4" | "mkv" | "webm" | "mov" | "avi" | "flv" | "m4v"
            )
        })
}

fn format_args(quality: &str, has_ffmpeg: bool, container: &str) -> Vec<String> {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    match quality {
        SAFE_VIDEO => vec![
            "-f".into(),
            "bv*[height>0][vcodec!=none]+ba/b[height>0][vcodec!=none]/b[vcodec!=none]".into(),
            "-S".into(),
            video_sort(None, container),
            "--merge-output-format".into(),
            merge_format(container),
        ],
        "audio-mp3" if has_ffmpeg => s(&[
            "-f",
            "ba/b",
            "-x",
            "--audio-format",
            "mp3",
            "--audio-quality",
            "0",
        ]),
        q if has_ffmpeg
            && q.strip_prefix("audio-")
                .is_some_and(|f| AUDIO_FORMATS.contains(&f)) =>
        {
            let target = &q["audio-".len()..];
            let source = if target == "m4a" || target == "aac" {
                "ba[ext=m4a]/ba/b"
            } else if target == "opus" || target == "vorbis" {
                "ba[acodec=opus]/ba/b"
            } else {
                "ba/b"
            };
            let mut args = s(&[
                "-f",
                source,
                "-x",
                "--audio-format",
                target,
                "--audio-quality",
                "0",
            ]);
            if target == "alac" {
                args.extend(s(&["--postprocessor-args", "ExtractAudio:-c:a alac"]));
            }
            args
        }
        q if q == "audio" || q.starts_with("audio-") => {
            if has_ffmpeg {
                s(&["-f", "ba[ext=m4a]/ba/b", "-x", "--audio-format", "m4a"])
            } else {
                s(&["-f", "ba[ext=m4a]/ba/b"])
            }
        }
        q => {
            let height: Option<u32> = q.trim_end_matches('p').parse().ok();
            if !has_ffmpeg {
                return match height {
                    Some(h) => vec!["-f".into(), format!("b[height<={h}]/b")],
                    None => s(&["-f", "b"]),
                };
            }
            vec![
                "-f".into(),
                video_selector(height, container),
                "-S".into(),
                video_sort(height, container),
                "--merge-output-format".into(),
                merge_format(container),
            ]
        }
    }
}

fn output_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let trimmed: String = clean
        .trim()
        .trim_end_matches('.')
        .chars()
        .take(150)
        .collect();
    trimmed.trim().replace('%', "%%")
}

fn parse_num(s: Option<&str>) -> Option<f64> {
    s.and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0)
}

fn post_phase(processor: &str) -> &'static str {
    if processor.starts_with("Merger") {
        "merging"
    } else if ["ExtractAudio", "VideoConvertor", "VideoRemuxer"]
        .iter()
        .any(|p| processor.contains(p))
    {
        "converting"
    } else if processor.contains("Metadata") {
        "tagging"
    } else if processor.contains("EmbedThumbnail") {
        "thumbnail"
    } else {
        "finishing"
    }
}

fn parse_progress(line: &str) -> Option<MediaEvent> {
    let rest = line.split_once(PROGRESS_PREFIX)?.1;
    let f: Vec<&str> = rest.split_whitespace().collect();
    let downloaded = parse_num(f.first().copied())? as u64;
    Some(MediaEvent::Progress {
        downloaded,
        total: parse_num(f.get(1).copied()).map(|t| t as u64),
        estimate: parse_num(f.get(2).copied()).map(|t| t as u64),
        speed: parse_num(f.get(3).copied()).map(|v| v as u64),
        eta: parse_num(f.get(4).copied()).map(|v| v as u64),
        index: parse_num(f.get(5).copied()).map(|v| v as u32),
        count: parse_num(f.get(6).copied()).map(|v| v as u32),
    })
}

#[allow(clippy::too_many_arguments)]
pub async fn merge(
    ffmpeg_dir: &Path,
    video: &str,
    audio: &str,
    referrer: Option<&str>,
    user_agent: Option<&str>,
    dest: &Path,
    cancel: CancellationToken,
    mut on_event: impl FnMut(MediaEvent),
) -> Result<bool> {
    let part = dest.with_extension("part.mp4");
    let mut cmd = Command::new(ffmpeg_dir.join(exe("ffmpeg")));
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y"]);
    for url in [video, audio] {
        if let Some(agent) = user_agent.filter(|a| !a.trim().is_empty()) {
            cmd.arg("-user_agent").arg(agent);
        }
        if let Some(referer) = referrer.filter(|r| r.starts_with("https://")) {
            cmd.arg("-referer").arg(referer);
        }
        cmd.arg("-i").arg(url);
    }
    cmd.args([
        "-map",
        "0:v:0",
        "-map",
        "1:a:0?",
        "-c",
        "copy",
        "-movflags",
        "+faststart",
        "-progress",
        "pipe:1",
        "-nostats",
        "-f",
        "mp4",
    ])
    .arg(&part)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);
    hide_console(&mut cmd);
    #[cfg(unix)]
    cmd.process_group(0);

    on_event(MediaEvent::Phase("downloading".into()));
    let mut child = cmd.spawn().context("could not start FFmpeg")?;
    let pid = child.id();
    let stdout = child.stdout.take().ok_or_else(|| anyhow!("no stdout"))?;
    let stderr = child.stderr.take().ok_or_else(|| anyhow!("no stderr"))?;
    let stderr_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        let mut tail: Vec<String> = Vec::new();
        while let Ok(Some(line)) = lines.next_line().await {
            tail.push(line);
            if tail.len() > 20 {
                tail.remove(0);
            }
        }
        tail.join("\n")
    });
    let mut lines = BufReader::new(stdout).lines();
    loop {
        let line = tokio::select! {
            _ = cancel.cancelled() => {
                kill_tree(&mut child, pid).await;
                let _ = tokio::fs::remove_file(&part).await;
                return Ok(false);
            }
            l = lines.next_line() => l,
        };
        let Ok(Some(line)) = line else { break };
        if let Some(size) = line
            .strip_prefix("total_size=")
            .and_then(|s| s.trim().parse::<u64>().ok())
        {
            on_event(MediaEvent::Progress {
                downloaded: size,
                total: None,
                estimate: None,
                speed: None,
                eta: None,
                index: None,
                count: None,
            });
        }
    }
    let status = tokio::select! {
        _ = cancel.cancelled() => {
            kill_tree(&mut child, pid).await;
            let _ = tokio::fs::remove_file(&part).await;
            return Ok(false);
        }
        s = child.wait() => s?,
    };
    let stderr = stderr_task.await.unwrap_or_default();
    if !status.success() {
        let _ = tokio::fs::remove_file(&part).await;
        let why = stderr.lines().last().unwrap_or("").trim().to_string();
        if why.is_empty() {
            bail!("FFmpeg could not download and join the picture and sound");
        }
        bail!("FFmpeg could not download and join the picture and sound: {why}");
    }
    tokio::fs::rename(&part, dest)
        .await
        .context("could not save the joined video")?;
    on_event(MediaEvent::File(dest.to_path_buf()));
    Ok(true)
}

pub async fn run(
    job: MediaJob,
    cancel: CancellationToken,
    mut on_event: impl FnMut(MediaEvent),
) -> Result<bool> {
    let mut cmd = Command::new(&job.exe);
    cmd.args(["--ignore-config", "--encoding", "utf-8"]);
    let template = output_template(&job);
    cmd.args(["--newline", "--no-quiet", "--progress", "--no-colors", "--continue", "--no-mtime", "--windows-filenames"])
        .args(["--progress-template", &format!(
            "download:{PROGRESS_PREFIX} %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s %(progress.speed)s %(progress.eta)s %(info.playlist_index)s %(info.n_entries)s"
        )])
        .args(["--progress-template", "postprocess:MDMPP %(progress.postprocessor)s %(progress.status)s"])
        .args(["--print", "before_dl:MDMTITLE:%(title)s"])
        .args(["--print", "before_dl:MDMSIZE:%(requested_formats.:.filesize)j|%(requested_formats.:.format_id)j|%(filesize)s|%(requested_formats.:.filesize_approx)j|%(requested_formats.:.tbr)j|%(duration)s"])
        .args(["--print", "after_move:MDMFILE:%(filepath)s"])
        .args(["--concurrent-fragments", &job.fragments.clamp(1, crate::settings::MAX_THREADS).to_string()])
        .args(["--retries", "15", "--fragment-retries", "15", "--file-access-retries", "5"])
        .args(["--retry-sleep", "exp=1:15", "--retry-sleep", "fragment:exp=1:15", "--socket-timeout", "20"])
        .arg("-P")
        .arg(&job.dir)
        .args(["-o", template.as_str()]);
    cmd.arg(if job.playlist {
        "--yes-playlist"
    } else {
        "--no-playlist"
    });
    if let Some(ff) = &job.ffmpeg {
        cmd.arg("--ffmpeg-location").arg(ff);
    }
    cmd.args(format_args(
        &job.quality,
        job.ffmpeg.is_some(),
        &job.container,
    ));
    if job.ffmpeg.is_some() {
        if job.embed_metadata {
            cmd.arg("--embed-metadata");
        }
        if job.embed_thumbnail {
            cmd.arg("--embed-thumbnail");
        }
    }
    match &job.local_info {
        Some(info) => {
            cmd.arg("--enable-file-urls")
                .arg("--load-info-json")
                .arg(info);
        }
        None => {
            if job.rate_limit > 0 {
                cmd.args(["--limit-rate", &format!("{}K", job.rate_limit)]);
            }
            apply_cookies(&mut cmd, job.cookies_file.as_deref(), &job.cookies_browser);
            apply_stream_headers(&mut cmd, &job);
            apply_js_runtime(&mut cmd, job.js_runtime.as_deref());
            cmd.args(youtube_split_args(&job.url, job.fragments));
            cmd.arg("--").arg(&job.url);
        }
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .kill_on_drop(true);
    hide_console(&mut cmd);
    #[cfg(unix)]
    cmd.process_group(0);

    let mut child = cmd.spawn().context("could not start yt-dlp")?;
    let pid = child.id();
    let stdout = child.stdout.take().ok_or_else(|| anyhow!("no stdout"))?;
    let stderr = child.stderr.take().ok_or_else(|| anyhow!("no stderr"))?;
    let stderr_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        let mut tail: Vec<String> = Vec::new();
        while let Ok(Some(line)) = lines.next_line().await {
            tail.push(line);
            if tail.len() > 40 {
                tail.remove(0);
            }
        }
        tail.join("\n")
    });

    let mut lines = BufReader::new(stdout).lines();
    loop {
        let line = tokio::select! {
            _ = cancel.cancelled() => {
                kill_tree(&mut child, pid).await;
                return Ok(false);
            }
            l = lines.next_line() => l,
        };
        let Ok(Some(line)) = line else { break };
        if let Some(ev) = parse_progress(&line) {
            on_event(ev);
        } else if let Some(title) = line.strip_prefix("MDMTITLE:") {
            on_event(MediaEvent::Title(title.trim().to_string()));
        } else if let Some(size) = line.strip_prefix("MDMSIZE:") {
            if let Some(n) = exact_size(size) {
                on_event(MediaEvent::Size(n));
            } else if let Some(parts) = planned_sizes(size) {
                on_event(MediaEvent::Plan(parts));
            }
        } else if let Some(file) = line.strip_prefix("MDMFILE:") {
            on_event(MediaEvent::File(PathBuf::from(file.trim())));
        } else if let Some(pp) = line.strip_prefix("MDMPP ") {
            let phase = post_phase(pp);
            on_event(MediaEvent::Phase(phase.into()));
        } else if line.starts_with("[Merger]") {
            on_event(MediaEvent::Phase("merging".into()));
        } else if line.starts_with("[ExtractAudio]") || line.starts_with("[VideoConvertor]") {
            on_event(MediaEvent::Phase("converting".into()));
        } else if line.starts_with("[Metadata]") {
            on_event(MediaEvent::Phase("tagging".into()));
        } else if line.starts_with("[EmbedThumbnail]") {
            on_event(MediaEvent::Phase("thumbnail".into()));
        } else if let Some(dest) = line.strip_prefix("[download] Destination:") {
            on_event(MediaEvent::Destination(PathBuf::from(dest.trim())));
            on_event(MediaEvent::Phase("downloading".into()));
        } else if let Some(dest) = line
            .strip_prefix("[Merger] Merging formats into ")
            .map(|d| d.trim().trim_matches('"'))
        {
            on_event(MediaEvent::Destination(PathBuf::from(dest)));
            on_event(MediaEvent::Phase("merging".into()));
        }
    }
    let status = tokio::select! {
        _ = cancel.cancelled() => {
            kill_tree(&mut child, pid).await;
            return Ok(false);
        }
        s = child.wait() => s?,
    };
    let stderr = stderr_task.await.unwrap_or_default();
    if status.success() {
        Ok(true)
    } else {
        bail!(last_error(&stderr))
    }
}

async fn kill_tree(child: &mut tokio::process::Child, pid: Option<u32>) {
    #[cfg(windows)]
    if let Some(pid) = pid {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/T", "/F", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        hide_console(&mut cmd);
        let _ = cmd.status().await;
    }
    #[cfg(unix)]
    if let Some(pid) = pid {
        let _ = Command::new("kill")
            .args(["-TERM", &format!("-{pid}")])
            .status()
            .await;
    }
    let _ = child.kill().await;
}

pub fn write_cookie_file(path: &Path, cookies: &[crate::model::BrowserCookie]) -> Result<()> {
    let mut out = String::from("# Netscape HTTP Cookie File\n");
    for c in cookies {
        let include_sub = c.domain.starts_with('.');
        let domain = if c.http_only {
            format!("#HttpOnly_{}", c.domain)
        } else {
            c.domain.clone()
        };
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            domain,
            if include_sub { "TRUE" } else { "FALSE" },
            c.path,
            if c.secure { "TRUE" } else { "FALSE" },
            c.expiration_date.map(|e| e as i64).unwrap_or(0),
            c.name,
            c.value
        ));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mp4_prefers_codecs_every_player_supports() {
        assert_eq!(video_sort(None, "mp4"), "res,vcodec:h264,fps,acodec:aac");
        assert_eq!(
            video_sort(Some(1080), "mp4"),
            "res:1080,vcodec:h264,fps,acodec:aac"
        );
        assert_eq!(video_sort(None, "mkv"), "res,fps,ext:mp4:m4a");
        let args = format_args("best", true, "mp4");
        assert!(args.contains(&"res,vcodec:h264,fps,acodec:aac".to_string()));
        assert!(args.contains(&video_selector(None, "mp4")));
        assert_eq!(
            format_args("720", false, "mp4"),
            vec!["-f", "b[height<=720]/b"]
        );
    }

    #[test]
    fn reads_the_codecs_ffmpeg_reports() {
        let story = "  Stream #0:0[0x1](und): Video: vp9 (Profile 0) (vp09 / 0x39307076), yuv420p, 720x1280, 18 kb/s, 1 fps\n  Stream #0:1[0x2](und): Audio: aac (HE-AAC) (mp4a / 0x6134706D), 48000 Hz";
        assert_eq!(codec_of(story, "Video").as_deref(), Some("vp9"));
        assert_eq!(codec_of(story, "Audio").as_deref(), Some("aac"));
        let cover = "  Stream #0:0: Audio: opus, 48000 Hz\n  Stream #0:1: Video: mjpeg, yuvj420p (attached pic)";
        assert_eq!(codec_of(cover, "Video"), None);
        assert_eq!(
            codec_of("  Stream #0:0: Video: h264 (High), yuv420p", "Video").as_deref(),
            Some("h264")
        );
    }

    #[test]
    fn spots_files_without_a_picture() {
        let audio_only = "Input #0, mov,mp4\n  Stream #0:0[0x1](und): Audio: aac (LC), 44100 Hz\n  Stream #0:1[0x2]: Video: mjpeg, yuvj420p, 320x320 (attached pic)";
        assert!(!streams_have_video(audio_only));
        let video = "  Stream #0:0[0x1](und): Video: h264 (High), yuv420p, 720x1280\n  Stream #0:1: Audio: aac";
        assert!(streams_have_video(video));
        assert!(is_video_file(Path::new("a/b.MP4")));
        assert!(!is_video_file(Path::new("a/b.m4a")));
        let safe = format_args(SAFE_VIDEO, true, "mp4");
        assert!(safe[1].starts_with("bv*[height>0][vcodec!=none]+ba"));
    }

    #[test]
    fn classifies_failures() {
        assert_eq!(
            classify_failure("Postprocessing: Error opening input files: Invalid data found when processing input"),
            Failure::Corrupt
        );
        assert_eq!(
            classify_failure("ERROR: unable to download video data: <urlopen error [WinError 10054] An existing connection was forcibly closed>"),
            Failure::Network
        );
        assert_eq!(
            classify_failure("ERROR: unable to download video data: HTTP Error 403: Forbidden"),
            Failure::Network
        );
        assert_eq!(
            classify_failure("could not connect to https://x"),
            Failure::Network
        );
        assert_eq!(
            classify_failure("server answered HTTP 404 Not Found"),
            Failure::Other
        );
        assert_eq!(
            classify_failure("ERROR: [youtube] x: Video unavailable"),
            Failure::Other
        );
    }

    #[test]
    fn video_size_comes_from_exact_sizes_only() {
        let mut m = MediaTotals::default();
        assert_eq!(m.update(20, None, Some(2_900_000)), (20, None));
        assert_eq!(m.update(400, None, Some(1500)), (400, Some(1500)));
        assert_eq!(m.update(300, None, Some(1200)), (400, Some(1500)));
        assert_eq!(m.update(900, None, Some(1550)), (900, Some(1500)));
        assert_eq!(m.update(1480, None, Some(1600)), (1480, Some(1600)));
        assert_eq!(m.update(1550, None, Some(1600)), (1550, Some(1600)));

        let mut exact = MediaTotals::default();
        exact.set_exact(1000);
        assert_eq!(exact.update(100, None, Some(9000)), (100, Some(1000)));
        assert_eq!(exact.update(800, Some(800), None), (800, Some(1000)));
        assert_eq!(exact.update(10, None, Some(50)), (810, Some(1000)));
        assert_eq!(exact.update(200, Some(200), None), (1000, Some(1000)));

        let mut parts = MediaTotals::default();
        assert_eq!(parts.update(500, Some(500), None), (500, Some(500)));
        assert_eq!(parts.update(20, Some(100), None), (520, Some(600)));
        assert_eq!(parts.update(100, Some(100), None), (600, Some(600)));
    }

    #[test]
    fn plans_the_total_from_approximate_sizes() {
        assert_eq!(
            planned_sizes("[null, null]|[\"v\", \"a\"]|NA|[16317000, 882903]"),
            Some(vec![16317000, 882903])
        );
        assert_eq!(
            planned_sizes("[1000, null]|[\"v\", \"a\"]|NA|[900, 50.5]"),
            Some(vec![1000, 50])
        );
        assert_eq!(
            planned_sizes("[null, null]|[\"v\", \"a\"]|NA|[16317000, null]"),
            None
        );
        assert_eq!(planned_sizes("NA|NA|NA|NA"), None);
        assert_eq!(
            planned_sizes("[]|[\"v\", \"a\"]|NA|[]|[1242.478, 67.226]|105.067"),
            Some(vec![16_317_929, 882_904])
        );
        assert_eq!(
            planned_sizes("[]|[\"v\", \"a\"]|NA|[]|[1242.478, 67.226]|NA"),
            None
        );
        assert_eq!(
            exact_size("[700, 300]|[\"137\", \"140\"]|NA|[1, 2]"),
            Some(1000)
        );

        let mut t = MediaTotals::default();
        t.set_plan(vec![16_000_000, 880_000]);
        let first = t.update(1_000, Some(16_317_376), None).1.unwrap();
        assert_eq!(first, 16_317_376 + 888_800);
        assert_eq!(t.update(16_317_376, Some(16_317_376), None).1, Some(first));
        assert_eq!(t.update(1_000, Some(884_397), None).1, Some(first));
        assert_eq!(t.update(884_397, Some(884_397), None).1, Some(first));

        let mut bigger = MediaTotals::default();
        bigger.set_plan(vec![1_000, 1_000]);
        let start = bigger.update(10, Some(1_000), None).1.unwrap();
        assert_eq!(start, 2_010);
        assert_eq!(bigger.update(1_000, Some(1_000), None).1, Some(2_010));
        assert_eq!(bigger.update(10, Some(3_000), None).1, Some(4_000));
    }

    #[test]
    fn reads_exact_sizes_only_when_every_part_has_one() {
        assert_eq!(exact_size("[700, 300]|[\"137\", \"140\"]|NA"), Some(1000));
        assert_eq!(exact_size("[300]|[\"270\", \"140\"]|NA"), None);
        assert_eq!(exact_size("NA|NA|4096"), Some(4096));
        assert_eq!(exact_size("NA|NA|NA"), None);
    }

    #[test]
    fn finds_videos_that_can_be_downloaded_with_several_connections() {
        let merged = serde_json::json!({
            "requested_formats": [
                { "format_id": "hd", "protocol": "https", "url": "https://cdn.example/v.mp4" },
                { "format_id": "a", "protocol": "https", "url": "https://cdn.example/a.m4a" }
            ]
        });
        assert_eq!(direct_formats(&merged).map(|f| f.len()), Some(2));
        let single = serde_json::json!({ "format_id": "720", "protocol": "https", "url": "https://cdn.example/v.mp4" });
        assert_eq!(direct_formats(&single).map(|f| f.len()), Some(1));
        let hls = serde_json::json!({ "format_id": "hls-1", "protocol": "m3u8_native", "url": "https://cdn.example/v.m3u8" });
        assert!(direct_formats(&hls).is_none());
        let live = serde_json::json!({ "format_id": "1", "protocol": "https", "url": "https://x/v", "is_live": true });
        assert!(direct_formats(&live).is_none());
        assert!(direct_formats(&serde_json::json!({ "_type": "playlist" })).is_none());
    }

    #[test]
    fn hands_downloaded_parts_back_to_yt_dlp() {
        let dir = std::env::temp_dir();
        let video = dir.join("v.part");
        let mut info = serde_json::json!({
            "formats": [
                { "format_id": "hd", "protocol": "https", "url": "https://cdn.example/v.mp4" },
                { "format_id": "sd", "protocol": "https", "url": "https://cdn.example/s.mp4" }
            ],
            "requested_formats": [
                { "format_id": "hd", "protocol": "https", "url": "https://cdn.example/v.mp4" }
            ]
        });
        use_local_files(&mut info, &[("hd".into(), video.clone())]);
        let expected = url::Url::from_file_path(&video).unwrap().to_string();
        assert_eq!(info["formats"][0]["url"], expected.as_str());
        assert_eq!(info["formats"][1]["url"], "https://cdn.example/s.mp4");
        assert_eq!(info["requested_formats"][0]["url"], expected.as_str());

        let headers = format_headers(&serde_json::json!({
            "http_headers": { "User-Agent": "UA", "Referer": "https://site.example/" },
            "cookies": "sid=abc; Domain=.site.example; Path=/; Secure; lang=en; Expires=123"
        }));
        assert_eq!(headers["user-agent"], "UA");
        assert_eq!(headers["cookie"], "sid=abc; lang=en");
    }

    #[test]
    fn splits_youtube_videos_into_parts_for_several_connections() {
        let yt = "https://www.youtube.com/watch?v=1";
        assert_eq!(
            youtube_split_args(yt, 8),
            &["--extractor-args", "youtube:formats=dashy"]
        );
        assert!(youtube_split_args(yt, 1).is_empty());
        assert!(youtube_split_args("https://vimeo.com/1", 8).is_empty());
    }

    #[test]
    fn reads_the_deno_version() {
        assert_eq!(
            parse_deno_version("deno 2.5.4 (stable, release, x86_64-pc-windows-msvc)\nv8 14.0\n")
                .as_deref(),
            Some("2.5.4")
        );
        assert_eq!(parse_deno_version("node v22"), None);
        assert!(deno_auto_install() == (!SYSTEM_TOOLS && deno_asset().is_some()));
    }

    #[test]
    fn reads_the_ffmpeg_version() {
        assert_eq!(
            parse_ffmpeg_version("ffmpeg version N-121234-gabc1234-20261127 Copyright (c) 2000-2026\nbuilt with gcc\n").as_deref(),
            Some("N-121234-gabc1234-20261127")
        );
        assert_eq!(
            parse_ffmpeg_version("ffmpeg version 7.1.2 Copyright").as_deref(),
            Some("7.1.2")
        );
        assert_eq!(parse_ffmpeg_version("ffprobe version 7.1"), None);
    }

    #[tokio::test]
    async fn answers_a_recent_lookup_from_memory() {
        let dir = std::env::temp_dir().join(format!("multron-probe-cache-{}", std::process::id()));
        let tools = Tools::new(dir.clone(), reqwest::Client::new());
        let url = "https://example.com/watch?v=abc";
        tools.remember_info(
            url,
            serde_json::json!({ "title": "Cached video", "formats": [{ "format_id": "18", "height": 360, "vcodec": "avc1", "acodec": "mp4a" }] }),
        );
        let info = tools
            .probe(url, None, "")
            .await
            .expect("answered from memory");
        assert_eq!(info.title, "Cached video");
        assert!(tools.probing.lock().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_cancelled_reuse_removes_its_temp_file() {
        let dir = std::env::temp_dir().join(format!("multron-reuse-temp-{}", std::process::id()));
        let path = dir.join("info.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, b"{}").unwrap();
        let guarded = async {
            let _file = TempFile(path.clone());
            std::future::pending::<()>().await;
        };
        assert!(tokio::time::timeout(Duration::from_millis(20), guarded)
            .await
            .is_err());
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_cancelled_lookup_leaves_nothing_behind() {
        let dir = std::env::temp_dir().join(format!("multron-probe-gate-{}", std::process::id()));
        let tools = Tools::new(dir.clone(), reqwest::Client::new());
        let url = "https://example.com/watch?v=gate";
        let first = ProbeTurn::new(&tools.probing, url);
        let held = first.gate.lock().await;
        let waited =
            tokio::time::timeout(Duration::from_millis(50), tools.probe(url, None, "")).await;
        assert!(waited.is_err());
        assert_eq!(tools.probing.lock().len(), 1);
        drop(held);
        drop(first);
        assert!(tools.probing.lock().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "downloads yt-dlp from GitHub"]
    async fn live_installs_and_updates_ytdlp() {
        let dir = std::env::temp_dir().join(format!("multron-ytdlp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tools = Tools::new(dir.clone(), reqwest::Client::new());
        let first = tools.install_ytdlp(|_| {}).await.expect("first install");
        assert!(tools.ytdlp_path().is_file());
        assert_eq!(tools.ytdlp_version().await.as_deref(), Some(first.as_str()));
        let again = tools
            .install_ytdlp(|_| {})
            .await
            .expect("update over the old copy");
        assert_eq!(first, again);
        assert!(!dir.join("yt-dlp.new").exists() && !dir.join("yt-dlp.old").exists());
        println!("yt-dlp {first} at {}", tools.ytdlp_path().display());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(all(feature = "distro", target_os = "linux"))]
    #[tokio::test]
    async fn distro_builds_only_use_the_system_tools() {
        let dir = std::env::temp_dir().join(format!("multron-distro-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("ffmpeg")).unwrap();
        std::fs::create_dir_all(dir.join("deno")).unwrap();
        std::fs::write(dir.join("ffmpeg").join("ffmpeg"), b"old").unwrap();
        std::fs::write(dir.join("deno").join("deno"), b"old").unwrap();
        let tools = Tools::new(dir.clone(), reqwest::Client::new());
        assert!(!tools.ytdlp_path().starts_with(&dir));
        assert_ne!(tools.ffmpeg_location(), Some(dir.join("ffmpeg")));
        assert_ne!(tools.deno_location(), Some(dir.join("deno").join("deno")));
        assert!(!ffmpeg_auto_install());
        assert!(!deno_auto_install());
        let status = tools.status().await;
        assert!(status.system_tools && !status.ffmpeg_managed && !status.deno_managed);
        let cancel = CancellationToken::new();
        for err in [
            tools.install_ytdlp(|_| {}).await.unwrap_err(),
            tools.install_ffmpeg(|_| {}, &cancel).await.unwrap_err(),
            tools.install_deno(|_| {}, &cancel).await.unwrap_err(),
        ] {
            assert!(format!("{err:#}").contains("package manager"), "{err:#}");
        }
        assert!(!tools.update_ffmpeg(|_| {}).await.unwrap());
        assert!(!tools.update_deno(|_| {}).await.unwrap());
        let update = tools.ytdlp_update().await;
        assert!(!update.managed && update.latest.is_none() && !update.update_available);
        assert!(crate::sandbox::store_managed());
        let app = crate::updates::check_app(&reqwest::Client::new()).await;
        assert!(app.latest.is_none() && app.error.is_none() && !app.has_update);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(all(feature = "distro", target_os = "linux")))]
    #[tokio::test]
    async fn a_silent_ytdlp_is_not_installed_again_and_again() {
        let dir =
            std::env::temp_dir().join(format!("multron-ytdlp-stamp-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let tools = Tools::new(dir.clone(), reqwest::Client::new());
        std::fs::write(tools.ytdlp_stamp_path(), "2026.12.06").unwrap();
        assert_eq!(tools.ytdlp_installed_version().await, None);
        std::fs::create_dir_all(tools.ytdlp_path().parent().unwrap()).unwrap();
        std::fs::write(tools.ytdlp_path(), b"does not run").unwrap();
        assert_eq!(
            tools.ytdlp_installed_version().await.as_deref(),
            Some("2026.12.06")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(all(feature = "distro", target_os = "linux")))]
    #[test]
    fn moves_old_tools_into_their_own_folders() {
        let dir = std::env::temp_dir().join(format!("multron-tools-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in [exe("ffmpeg"), exe("ffprobe"), exe("deno"), exe("yt-dlp")] {
            std::fs::write(dir.join(&name), name.as_bytes()).unwrap();
        }
        std::fs::write(dir.join("ffmpeg-version.json"), b"{}").unwrap();
        let tools = Tools::new(dir.clone(), reqwest::Client::new());
        assert_eq!(
            std::fs::read(tools.managed_ffmpeg()).unwrap(),
            exe("ffmpeg").as_bytes()
        );
        assert!(dir.join("ffmpeg").join(exe("ffprobe")).is_file());
        assert!(dir.join("ffmpeg").join("ffmpeg-version.json").is_file());
        assert_eq!(
            std::fs::read(tools.managed_deno()).unwrap(),
            exe("deno").as_bytes()
        );
        assert_eq!(tools.ffmpeg_location(), Some(dir.join("ffmpeg")));
        if ytdlp_bundle_asset().is_none() {
            assert_eq!(
                std::fs::read(tools.ytdlp_path()).unwrap(),
                exe("yt-dlp").as_bytes()
            );
        } else {
            assert!(!tools.ytdlp_path().exists());
        }
        Tools::new(dir.clone(), reqwest::Client::new());
        assert!(tools.managed_ffmpeg().is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_a_file_in_a_checksum_list() {
        let list = "622ed48023cac1daa52a3bf3a6ac38f03514de214b5f0fa069389fd0f6d17e5c  yt-dlp.exe
824860984b96ca01de09f98f7bfd74ed7bbdce72a3340b51af8b9dc5ee037a5f  yt-dlp_win.zip
";
        assert_eq!(
            parse_checksum(list, "yt-dlp_win.zip").as_deref(),
            Some("824860984b96ca01de09f98f7bfd74ed7bbdce72a3340b51af8b9dc5ee037a5f")
        );
        assert_eq!(parse_checksum(list, "yt-dlp_win_arm64.zip"), None);
        assert_eq!(parse_checksum("ABC  yt-dlp.exe", "yt-dlp.exe"), None);
    }

    #[test]
    fn reads_ytdlp_version_and_rejects_empty_output() {
        assert_eq!(
            parse_ytdlp_version(
                "2026.11.23
"
            )
            .as_deref(),
            Some("2026.11.23")
        );
        assert_eq!(
            parse_ytdlp_version("2026.11.23.235000 (nightly)").as_deref(),
            Some("2026.11.23.235000")
        );
        assert_eq!(
            parse_ytdlp_version(
                "[debug] note
2026.01.02
"
            )
            .as_deref(),
            Some("2026.01.02")
        );
        assert_eq!(parse_ytdlp_version(""), None);
        assert_eq!(
            parse_ytdlp_version(
                "   
"
            ),
            None
        );
        assert_eq!(parse_ytdlp_version("Usage: yt-dlp [OPTIONS]"), None);
    }

    #[test]
    fn recognizes_instagram_profiles() {
        assert!(instagram_profile("https://www.instagram.com/instagram/"));
        assert!(instagram_profile("https://instagram.com/natgeo"));
        assert!(instagram_profile("https://www.instagram.com/natgeo/reels/"));
        assert!(!instagram_profile(
            "https://www.instagram.com/reel/Chunk8-jurw/"
        ));
        assert!(!instagram_profile(
            "https://www.instagram.com/natgeo/reel/Chunk8-jurw/"
        ));
        assert!(!instagram_profile(
            "https://www.instagram.com/p/aye83DjauH/"
        ));
        assert!(!instagram_profile(
            "https://www.instagram.com/stories/natgeo/3412345678901234567/"
        ));
        assert!(!instagram_profile("https://www.instagram.com/explore/"));
        assert!(!instagram_profile("https://www.youtube.com/natgeo"));
        assert!(needs_sign_in(
            "ERROR: [instagram:story] You need to log in to access this content."
        ));
    }

    fn test_ffmpeg() -> Option<PathBuf> {
        let managed = std::env::var_os("APPDATA")
            .map(|a| {
                PathBuf::from(a)
                    .join("com.multron.downloadmanager")
                    .join("tools")
            })
            .map(|d| d.join("ffmpeg"))
            .filter(|d| d.join(exe("ffmpeg")).is_file());
        managed.or_else(|| util::which("ffmpeg").and_then(|p| p.parent().map(Path::to_path_buf)))
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "reads a YouTube video's formats"]
    async fn live_quality_sizes() {
        let tools = PathBuf::from(std::env::var("MULTRON_TOOLS_DIR").expect("MULTRON_TOOLS_DIR"));
        let url = std::env::var("MULTRON_TEST_URL").expect("MULTRON_TEST_URL");
        let info = Tools::new(tools, reqwest::Client::new())
            .probe(&url, None, "")
            .await
            .unwrap();
        for (id, s) in &info.sizes {
            println!(
                "size {id}: {}{:.1} MB",
                if s.exact { "" } else { "~" },
                s.size as f64 / 1048576.0
            );
        }
        assert!(info.sizes.contains_key("best"));
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "looks a video up with yt-dlp"]
    async fn live_reuses_the_size_info() {
        let tools = PathBuf::from(std::env::var("MULTRON_TOOLS_DIR").expect("MULTRON_TOOLS_DIR"));
        let url = std::env::var("MULTRON_REUSE_URL")
            .unwrap_or_else(|_| "https://archive.org/details/BigBuckBunny_124".into());
        let dir = std::env::temp_dir().join(format!("multron-reuse-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lookup = Tools::new(tools.clone(), reqwest::Client::new());
        let started = std::time::Instant::now();
        let sizes = lookup.probe(&url, None, "").await.unwrap();
        println!("size lookup: {:?}", started.elapsed());
        assert!(!sizes.sizes.is_empty());
        let cached = lookup.cached_info(&url).expect("the lookup is kept");
        let job = MediaJob {
            exe: tools.join("yt-dlp").join(exe("yt-dlp")),
            url: url.clone(),
            dir: dir.clone(),
            quality: "best".into(),
            container: "mp4".into(),
            playlist: false,
            fragments: 1,
            rate_limit: 0,
            ffmpeg: None,
            cookies_file: None,
            cookies_browser: String::new(),
            embed_metadata: false,
            embed_thumbnail: false,
            filename: None,
            js_runtime: None,
            local_info: None,
            referer: None,
            user_agent: None,
        };
        let started = std::time::Instant::now();
        let reused = extract_from(&job, &cached).await.unwrap();
        println!("from the kept info: {:?}", started.elapsed());
        let formats = direct_formats(&reused).expect("direct formats from the kept info");
        assert!(!formats.is_empty());
        let via_extract = extract(&job, Some(&cached)).await.unwrap();
        assert_eq!(via_extract.get("id"), reused.get("id"));
        assert!(std::fs::read_dir(std::env::temp_dir())
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().starts_with("mdm-info-")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    #[ignore = "downloads a YouTube video with the multi-connection engine"]
    async fn live_youtube_engine_qualities() {
        let tools = PathBuf::from(std::env::var("MULTRON_TOOLS_DIR").expect("MULTRON_TOOLS_DIR"));
        let out = PathBuf::from(std::env::var("MULTRON_TEST_DIR").expect("MULTRON_TEST_DIR"));
        let url = std::env::var("MULTRON_TEST_URL").expect("MULTRON_TEST_URL");
        let qualities = std::env::var("MULTRON_QUALITIES").unwrap_or_else(|_| "1080".into());
        let client = reqwest::Client::builder().http1_only().build().unwrap();
        for quality in qualities.split(',') {
            let dir = out.join(format!("engine-{quality}"));
            std::fs::create_dir_all(&dir).unwrap();
            let mut job = MediaJob {
                exe: tools.join("yt-dlp").join(exe("yt-dlp")),
                url: url.clone(),
                dir: dir.clone(),
                quality: quality.into(),
                container: std::env::var("MULTRON_CONTAINER").unwrap_or_else(|_| "mp4".into()),
                playlist: false,
                fragments: 8,
                rate_limit: 0,
                ffmpeg: Some(tools.join("ffmpeg")),
                cookies_file: None,
                cookies_browser: String::new(),
                embed_metadata: true,
                embed_thumbnail: false,
                filename: None,
                js_runtime: Some(tools.join("deno").join(exe("deno"))),
                local_info: None,
                referer: None,
                user_agent: None,
            };
            let started = std::time::Instant::now();
            let mut info = extract(&job, None).await.unwrap();
            let formats = direct_formats(&info).expect("formats are not direct");
            if let Some(wait) = available_in(&formats, unix_now()) {
                tokio::time::sleep(wait).await;
            }
            let found = started.elapsed().as_secs_f64();
            let mut local = Vec::new();
            let mut bytes = 0u64;
            let dl = std::time::Instant::now();
            for f in &formats {
                let id = f["format_id"].as_str().unwrap().to_string();
                let headers = format_headers(f);
                let probe = crate::engine::probe(&client, f["url"].as_str().unwrap(), &headers)
                    .await
                    .unwrap();
                let part = dir.join(format!(".f{id}.mdmpart"));
                let progress = crate::engine::Progress::new(probe.total, &[], 8);
                let done = crate::engine::run(Arc::new(crate::engine::Job {
                    client: client.clone(),
                    url: probe.final_url.clone(),
                    headers,
                    part: part.clone(),
                    resumable: probe.resumable,
                    progress: progress.clone(),
                    cancel: CancellationToken::new(),
                    limiters: Vec::new(),
                    retries: 4,
                    transform: None,
                    if_range: probe.validator.clone(),
                    max_request: Some(8 << 20),
                    window: None,
                }))
                .await
                .unwrap();
                assert!(done);
                bytes += std::fs::metadata(&part).unwrap().len();
                local.push((id, part));
            }
            let secs = dl.elapsed().as_secs_f64();
            use_local_files(&mut info, &local);
            let info_path = dir.join(".info.json");
            std::fs::write(&info_path, serde_json::to_vec(&info).unwrap()).unwrap();
            job.local_info = Some(info_path);
            let mut file = None;
            let finish = std::time::Instant::now();
            assert!(run(job, CancellationToken::new(), |ev| {
                if let MediaEvent::File(f) = ev {
                    file = Some(f);
                }
            })
            .await
            .unwrap());
            let file = file.expect("no file");
            println!(
                "{quality}: formats {:?}, found in {found:.1}s, {:.1} MB downloaded in {secs:.1}s = {:.2} MB/s, joined in {:.1}s, file {:.1} MB",
                local.iter().map(|(i, _)| i.as_str()).collect::<Vec<_>>(),
                bytes as f64 / 1048576.0,
                bytes as f64 / 1048576.0 / secs,
                finish.elapsed().as_secs_f64(),
                std::fs::metadata(&file).unwrap().len() as f64 / 1048576.0
            );
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "downloads a YouTube video in every quality"]
    async fn live_youtube_qualities() {
        let tools = PathBuf::from(std::env::var("MULTRON_TOOLS_DIR").expect("MULTRON_TOOLS_DIR"));
        let out = PathBuf::from(std::env::var("MULTRON_TEST_DIR").expect("MULTRON_TEST_DIR"));
        let url = std::env::var("MULTRON_TEST_URL")
            .unwrap_or_else(|_| "https://www.youtube.com/watch?v=o6ALnu6XZEo".into());
        let qualities = std::env::var("MULTRON_QUALITIES")
            .unwrap_or_else(|_| "best,1080,720,480,audio-m4a,audio-mp3".into());
        for quality in qualities.split(',') {
            let dir = out.join(quality);
            std::fs::create_dir_all(&dir).unwrap();
            let job = MediaJob {
                exe: tools.join("yt-dlp").join(exe("yt-dlp")),
                url: url.clone(),
                dir: dir.clone(),
                quality: quality.into(),
                container: std::env::var("MULTRON_CONTAINER").unwrap_or_else(|_| "mp4".into()),
                playlist: false,
                fragments: 8,
                rate_limit: 0,
                ffmpeg: Some(tools.join("ffmpeg")),
                cookies_file: None,
                cookies_browser: String::new(),
                embed_metadata: true,
                embed_thumbnail: false,
                filename: None,
                js_runtime: Some(tools.join("deno").join(exe("deno"))),
                local_info: None,
                referer: None,
                user_agent: None,
            };
            let mut totals = MediaTotals::default();
            let mut exact = None;
            let mut seen_totals: Vec<u64> = Vec::new();
            let mut last_shown = 0u64;
            let mut backwards = 0;
            let mut first_total_at: Option<u64> = None;
            let mut file = None;
            let mut phases: Vec<String> = Vec::new();
            let started = std::time::Instant::now();
            let ok = run(job, CancellationToken::new(), |ev| match ev {
                MediaEvent::Plan(p) => totals.set_plan(p),
                MediaEvent::Size(n) => {
                    exact = Some(n);
                    totals.set_exact(n);
                }
                MediaEvent::Progress {
                    downloaded,
                    total,
                    estimate,
                    ..
                } => {
                    let (shown, size) = totals.update(downloaded, total, estimate);
                    if shown < last_shown {
                        backwards += 1;
                    }
                    last_shown = shown;
                    if let Some(t) = size {
                        if first_total_at.is_none() {
                            first_total_at = Some(shown);
                        }
                        if seen_totals.last() != Some(&t) {
                            seen_totals.push(t);
                        }
                    }
                }
                MediaEvent::File(f) => file = Some(f),
                MediaEvent::Phase(p) if phases.last() != Some(&p) => phases.push(p),
                _ => {}
            })
            .await
            .unwrap();
            let secs = started.elapsed().as_secs_f64();
            let file = file.expect("no file reported");
            let len = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
            println!(
                "{quality}: ok={ok} file={:?} {:.1} MB in {secs:.1}s, exact={exact:?}, totals shown={seen_totals:?}, first total after {:?} bytes, backwards={backwards}, steps={phases:?}",
                file.file_name().unwrap_or_default(),
                len as f64 / 1048576.0,
                first_total_at
            );
            assert!(ok && len > 0, "{quality} produced no file");
            assert_eq!(backwards, 0, "{quality} went backwards");
            assert!(
                seen_totals.len() <= 1,
                "{quality} total changed: {seen_totals:?}"
            );
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "downloads Deno from GitHub"]
    async fn live_installs_deno() {
        let dir = PathBuf::from(std::env::var("MULTRON_TOOLS_DIR").expect("MULTRON_TOOLS_DIR"));
        let tools = Tools::new(dir, reqwest::Client::new());
        let version = tools
            .install_deno(|_| {}, &CancellationToken::new())
            .await
            .unwrap();
        println!("deno {version} at {:?}", tools.deno_location());
        assert!(tools.managed_deno().is_file());
        let status = tools.status().await;
        assert_eq!(status.deno_version.as_deref(), Some(version.as_str()));
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "downloads FFmpeg from GitHub"]
    async fn live_installs_ffmpeg() {
        let dir = PathBuf::from(std::env::var("MULTRON_TOOLS_DIR").expect("MULTRON_TOOLS_DIR"));
        let tools = Tools::new(dir, reqwest::Client::new());
        tools
            .install_ffmpeg(|_| {}, &CancellationToken::new())
            .await
            .unwrap();
        assert!(tools.managed_ffmpeg().is_file());
        assert!(ffmpeg_version_of(&tools.managed_ffmpeg()).await.is_some());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn downloads_a_caught_stream_with_the_page_address() {
        let Some(tools) = test_ffmpeg() else {
            return;
        };
        let ytdlp = tools
            .parent()
            .map(|root| root.join("yt-dlp").join(exe("yt-dlp")))
            .filter(|p| p.is_file());
        let Some(ytdlp) = ytdlp else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("mdm-stream-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let served = dir.join("served");
        std::fs::create_dir_all(&served).unwrap();
        let ok = std::process::Command::new(tools.join(exe("ffmpeg")))
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
            ])
            .arg("testsrc=duration=3:size=160x120:rate=10")
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=3"])
            .args([
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-f",
                "hls",
                "-hls_time",
                "1",
                "-hls_list_size",
                "0",
            ])
            .arg(served.join("live.m3u8"))
            .status()
            .unwrap()
            .success();
        assert!(ok, "could not make the test stream");
        const PAGE: &str = "http://site.example/watch/1";
        let files = served.clone();
        let app = axum::Router::new()
            .route(
                "/{file}",
                axum::routing::get(
                    move |axum::extract::Path(file): axum::extract::Path<String>| {
                        let files = files.clone();
                        async move {
                            std::fs::read(files.join(file))
                                .map_err(|_| axum::http::StatusCode::NOT_FOUND)
                        }
                    },
                ),
            )
            .layer(axum::middleware::from_fn(
                |req: axum::extract::Request, next: axum::middleware::Next| async move {
                    let referer = req.headers().get("referer").and_then(|v| v.to_str().ok());
                    let agent = req
                        .headers()
                        .get("user-agent")
                        .and_then(|v| v.to_str().ok());
                    if referer != Some(PAGE) || agent != Some("Mozilla/5.0 test") {
                        return axum::response::IntoResponse::into_response(
                            axum::http::StatusCode::FORBIDDEN,
                        );
                    }
                    next.run(req).await
                },
            ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/live.m3u8", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let job = |out: &str, headers: bool| MediaJob {
            exe: ytdlp.clone(),
            url: url.clone(),
            dir: dir.join(out),
            quality: "best".into(),
            container: "mp4".into(),
            playlist: false,
            fragments: 4,
            rate_limit: 0,
            ffmpeg: Some(tools.clone()),
            cookies_file: None,
            cookies_browser: String::new(),
            embed_metadata: false,
            embed_thumbnail: false,
            filename: Some("stream".into()),
            js_runtime: None,
            local_info: None,
            referer: headers.then(|| PAGE.to_string()),
            user_agent: headers.then(|| "Mozilla/5.0 test".to_string()),
        };
        let refused = run(job("without", false), CancellationToken::new(), |_| {}).await;
        assert!(
            !matches!(refused, Ok(true)),
            "the stream should need the page address"
        );
        let mut saved = Vec::new();
        let done = run(job("with", true), CancellationToken::new(), |ev| {
            if let MediaEvent::File(p) = ev {
                saved.push(p);
            }
        })
        .await
        .unwrap();
        assert!(done);
        let file = dir.join("with").join("stream.mp4");
        assert!(
            file.is_file(),
            "no file in {:?}: {saved:?}",
            dir.join("with")
        );
        assert!(std::fs::metadata(&file).unwrap().len() > 10_000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn joins_separate_picture_and_sound_into_one_file() {
        let Some(ffmpeg) = test_ffmpeg() else { return };
        let dir = std::env::temp_dir().join(format!("mdm-merge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let make = |args: &[&str], out: &str| {
            let ok = std::process::Command::new(ffmpeg.join(exe("ffmpeg")))
                .args(["-hide_banner", "-loglevel", "error", "-y"])
                .args(args)
                .arg(dir.join(out))
                .status()
                .unwrap()
                .success();
            assert!(ok, "could not make {out}");
            std::fs::read(dir.join(out)).unwrap()
        };
        let video = make(
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=2:size=160x120:rate=10",
                "-an",
                "-c:v",
                "mpeg4",
            ],
            "v.mp4",
        );
        let audio = make(
            &[
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-vn",
                "-c:a",
                "aac",
            ],
            "a.m4a",
        );
        let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let log = seen.clone();
        let app = axum::Router::new()
            .route(
                "/v.mp4",
                axum::routing::get(move || async move { video.clone() }),
            )
            .route(
                "/a.m4a",
                axum::routing::get(move || async move { audio.clone() }),
            )
            .layer(axum::middleware::from_fn(
                move |req: axum::extract::Request, next: axum::middleware::Next| {
                    let log = log.clone();
                    async move {
                        let referer = req
                            .headers()
                            .get("referer")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_string();
                        log.lock().unwrap().push(referer);
                        next.run(req).await
                    }
                },
            ));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let dest = dir.join("someone_story_1.mp4");
        let mut files = Vec::new();
        let done = merge(
            &ffmpeg,
            &format!("{base}/v.mp4"),
            &format!("{base}/a.m4a"),
            Some("https://www.instagram.com/stories/someone/1/"),
            Some("Mozilla/5.0 test"),
            &dest,
            CancellationToken::new(),
            |ev| {
                if let MediaEvent::File(p) = ev {
                    files.push(p);
                }
            },
        )
        .await
        .unwrap();
        assert!(done);
        assert_eq!(files, vec![dest.clone()]);
        assert!(!dest.with_extension("part.mp4").exists());
        let probe = std::process::Command::new(ffmpeg.join(exe("ffprobe")))
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type",
                "-of",
                "csv=p=0",
            ])
            .arg(&dest)
            .output()
            .unwrap();
        let streams = String::from_utf8_lossy(&probe.stdout);
        assert!(
            streams.contains("video") && streams.contains("audio"),
            "{streams}"
        );
        assert!(seen
            .lock()
            .unwrap()
            .iter()
            .all(|r| r == "https://www.instagram.com/stories/someone/1/"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decides_when_cookies_help() {
        assert!(is_youtube("https://www.youtube.com/watch?v=1"));
        assert!(is_youtube("https://youtu.be/1"));
        assert!(is_youtube("https://music.youtube.com/watch?v=1"));
        assert!(!is_youtube("https://notyoutube.com/watch?v=1"));
        assert!(cookies_rejected(
            "ERROR: [youtube] 0jZHOv2BxdU: The page needs to be reloaded."
        ));
        assert!(!cookies_rejected("ERROR: HTTP Error 404"));
        assert!(needs_sign_in(
            "ERROR: [youtube] x: Sign in to confirm your age."
        ));
        assert!(needs_sign_in("Sign in to confirm you’re not a bot"));
        assert!(needs_sign_in(
            "ERROR: Private video. Sign in if you have been granted access"
        ));
        assert!(!needs_sign_in(
            "ERROR: [youtube] x: The page needs to be reloaded."
        ));
    }

    #[test]
    fn output_names_are_safe_file_names() {
        assert_eq!(
            output_name("That small heart attack."),
            "That small heart attack"
        );
        assert_eq!(output_name("a/b: c? 100%"), "a_b_ c_ 100%%");
        assert_eq!(output_name("   "), "");
    }

    #[test]
    fn names_each_processing_step() {
        assert_eq!(post_phase("Merger started"), "merging");
        assert_eq!(post_phase("ExtractAudio processing"), "converting");
        assert_eq!(post_phase("FFmpegMetadata started"), "tagging");
        assert_eq!(post_phase("EmbedThumbnail started"), "thumbnail");
        assert_eq!(post_phase("MoveFiles started"), "finishing");
    }

    #[test]
    fn works_out_the_size_of_every_quality() {
        let info = serde_json::json!({
            "duration": 100.0,
            "formats": [
                { "format_id": "140", "vcodec": "none", "acodec": "mp4a.40.2", "abr": 128, "filesize": 1000 },
                { "format_id": "251", "vcodec": "none", "acodec": "opus", "abr": 140, "filesize": 1100 },
                { "format_id": "137", "vcodec": "avc1.640028", "acodec": "none", "height": 1080, "fps": 30, "filesize": 30000 },
                { "format_id": "299", "vcodec": "avc1.64002a", "acodec": "none", "height": 1080, "fps": 60, "filesize": 50000 },
                { "format_id": "313", "vcodec": "vp9", "acodec": "none", "height": 2160, "fps": 30, "filesize_approx": 200000 },
                { "format_id": "136", "vcodec": "avc1.4d401f", "acodec": "none", "height": 720, "fps": 30, "filesize": 15000 }
            ]
        });
        let sizes = quality_sizes(&info);
        assert_eq!(
            sizes["best"],
            QualitySize {
                size: 201000,
                exact: false
            }
        );
        assert_eq!(sizes["4320"], sizes["best"]);
        assert_eq!(
            sizes["1080"],
            QualitySize {
                size: 51000,
                exact: true
            }
        );
        assert_eq!(
            sizes["720"],
            QualitySize {
                size: 16000,
                exact: true
            }
        );
        assert_eq!(
            sizes["144"],
            QualitySize {
                size: 16000,
                exact: true
            }
        );
        assert_eq!(
            sizes["audio-m4a"],
            QualitySize {
                size: 1000,
                exact: true
            }
        );
        assert_eq!(sizes["audio-opus"].size, 1100);
        assert_eq!(sizes["audio-mp3"].size, 3_062_500);
    }

    #[test]
    fn converts_audio_to_every_format() {
        for f in ["aac", "flac", "wav", "alac", "vorbis", "opus", "m4a"] {
            let args = format_args(&format!("audio-{f}"), true, "mp4");
            let at = args.iter().position(|a| a == "--audio-format").unwrap();
            assert_eq!(args[at + 1], f);
            assert!(args.contains(&"-x".to_string()));
        }
        assert_eq!(
            format_args("audio-wav", false, "mp4"),
            vec!["-f", "ba[ext=m4a]/ba/b"]
        );
        assert!(
            format_args("audio-alac", true, "mp4").contains(&"ExtractAudio:-c:a alac".to_string())
        );
    }

    #[test]
    fn webm_keeps_to_formats_webm_can_hold() {
        let args = format_args("best", true, "webm");
        assert!(args.contains(&"res,fps,ext:webm:webm".to_string()));
        assert!(args.iter().any(
            |a| a.contains("bv*[height>=2160][ext=webm][filesize>0]+ba[ext=webm][filesize>0]")
        ));
        assert!(args.iter().any(|a| a.ends_with("bv*+ba/b")));
        assert!(format_args("best", true, "mov")
            .contains(&"res,vcodec:h264,fps,acodec:aac".to_string()));
        assert!(format_args("best", true, "mov").contains(&"mov/mkv".to_string()));
    }

    #[test]
    fn plays_everywhere_mp4_takes_only_h264_and_aac() {
        let args = format_args("best", true, "mp4-h264");
        let selector = &args[1];
        assert!(selector.starts_with(
            "bv*[height>=6480][vcodec^=avc][filesize>0]+ba[acodec^=mp4a][filesize>0]"
        ));
        assert!(selector.ends_with("bv*+ba/b"));
        let at = args
            .iter()
            .position(|a| a == "--merge-output-format")
            .unwrap();
        assert_eq!(args[at + 1], "mp4");
        assert!(format_args("1080", true, "mp4")
            .contains(&"res:1080,vcodec:h264,fps,acodec:aac".to_string()));
    }

    #[test]
    fn waits_until_youtube_makes_the_formats_available() {
        let formats = vec![
            serde_json::json!({ "format_id": "134", "available_at": 1000 }),
            serde_json::json!({ "format_id": "140", "available_at": 1004 }),
        ];
        assert_eq!(
            available_in(&formats, 1001.0),
            Some(Duration::from_secs_f64(3.5))
        );
        assert_eq!(available_in(&formats, 1005.0), None);
        assert_eq!(available_in(&formats, 900.0), Some(Duration::from_secs(30)));
        assert_eq!(
            available_in(&[serde_json::json!({ "format_id": "18" })], 1.0),
            None
        );
    }

    #[test]
    fn webm_falls_back_when_the_streams_do_not_fit() {
        let args = format_args("720", true, "webm");
        let at = args
            .iter()
            .position(|a| a == "--merge-output-format")
            .unwrap();
        assert_eq!(args[at + 1], "webm/mp4/mkv");
        assert_eq!(merge_format("MOV"), "mov/mkv");
        assert_eq!(merge_format("mkv"), "mkv");
        assert_eq!(merge_format("mp4-h264"), "mp4");
    }

    #[test]
    fn opus_stays_audio_without_ffmpeg() {
        assert_eq!(
            format_args("audio-opus", false, "mp4"),
            vec!["-f", "ba[ext=m4a]/ba/b"]
        );
        assert!(format_args("audio-opus", true, "mp4").contains(&"opus".to_string()));
    }

    #[test]
    fn picks_the_highest_resolution_before_a_known_size() {
        let best = video_selector(None, "mp4");
        assert!(
            best.starts_with("bv*[height>=6480][filesize>0]+ba[filesize>0]/bv*[height>=6480]+ba/")
        );
        let p4320 = best.find("[height>=4320]").unwrap();
        let p1080 = best.find("[height>=1080]").unwrap();
        assert!(p4320 < p1080);
        let capped = video_selector(Some(2160), "mp4");
        assert!(!capped.contains("height>=4320"));
        assert!(capped.starts_with("bv*[height>=2160][height<=?2160][filesize>0]"));
        assert!(capped.ends_with("bv*+ba/b"));
    }

    #[test]
    fn recognizes_host_waits_and_expired_links() {
        assert_eq!(
            classify_failure(
                "server answered HTTP 429 Too Many Requests; the site asks to wait 45 s"
            ),
            Failure::Wait(45)
        );
        assert_eq!(
            classify_failure("server answered HTTP 403 Forbidden"),
            Failure::Expired
        );
        assert_eq!(classify_failure("HTTP 410 Gone"), Failure::Expired);
        assert_eq!(
            classify_failure("ERROR: HTTP Error 403: Forbidden"),
            Failure::Network
        );
        assert_eq!(classify_failure("something else"), Failure::Other);
    }

    #[test]
    fn progress_lines() {
        match parse_progress("[MDM] 1024 NA 4096.0 512.5 3 2 10") {
            Some(MediaEvent::Progress {
                downloaded,
                total,
                estimate,
                speed,
                eta,
                index,
                count,
            }) => {
                assert_eq!(downloaded, 1024);
                assert_eq!(total, None);
                assert_eq!(estimate, Some(4096));
                assert_eq!(speed, Some(512));
                assert_eq!(eta, Some(3));
                assert_eq!(index, Some(2));
                assert_eq!(count, Some(10));
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(parse_progress("[download] 10%").is_none());
    }

    #[test]
    fn formats() {
        let a = format_args("1080", true, "mkv");
        assert!(a.contains(&"res:1080,fps,ext:mp4:m4a".to_string()));
        let b = format_args("720", false, "mp4");
        assert_eq!(b, vec!["-f", "b[height<=720]/b"]);
    }
}
