use super::*;

pub(super) fn download_client() -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .http1_only()
        .user_agent(engine::APP_USER_AGENT)
        .tcp_nodelay(true)
        .pool_max_idle_per_host(16)
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(30))
        .min_tls_version(reqwest::tls::Version::TLS_1_2);
    if let Some(proxy) = crate::net::proxy() {
        builder = builder.proxy(reqwest::Proxy::all(proxy)?);
    }
    if let Some(ip) = crate::net::bound() {
        builder = builder.local_address(ip);
    }
    Ok(builder.build()?)
}

pub const SYSTEM_TOOLS: bool = cfg!(all(feature = "distro", target_os = "linux"));

pub(super) fn from_package_manager(tool: &str, package: &str) -> anyhow::Error {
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
    pub(super) last: Option<(u64, std::time::Instant)>,
    pub(super) speed: f64,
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

pub(super) fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

pub(super) fn migrate_tool_folders(dir: &Path) {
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
    if !cfg!(windows) {
        groups.push(("yt-dlp", vec![exe("yt-dlp")]));
    }
    for (folder, names) in groups {
        move_into_folder(dir, folder, &names);
    }
}

pub(super) fn move_into_folder(dir: &Path, folder: &str, names: &[String]) {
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

pub(super) fn parse_checksum(list: &str, name: &str) -> Option<String> {
    list.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

pub(super) fn sha256_file(path: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

pub(super) fn extract_zip_tree(archive: &Path, dest: &Path) -> Result<()> {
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
    let program = dest.join(exe("yt-dlp"));
    if !program.is_file() {
        let named = ytdlp_asset();
        if !dest.join(named).is_file() {
            bail!("yt-dlp was not found in the downloaded archive");
        }
        std::fs::rename(dest.join(named), &program)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

pub(super) const INSTALL_ATTEMPTS: u32 = 3;

pub(super) async fn retry_pause(attempt: u32, cancel: &CancellationToken) -> Result<()> {
    tokio::select! {
        _ = tokio::time::sleep(Duration::from_secs(5 * u64::from(attempt))) => Ok(()),
        _ = cancel.cancelled() => bail!("cancelled"),
    }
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

pub(super) async fn latest_release_tag_api(client: &reqwest::Client, repo: &str) -> Result<String> {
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

impl Tools {
    pub(super) async fn fetch_bytes(&self, url: &str) -> Result<Vec<u8>> {
        Ok(self
            .client()
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?
            .to_vec())
    }

    pub(super) async fn release_base(&self, repo: &str) -> String {
        match latest_release_tag(&self.client(), repo).await {
            Ok(tag) => format!("https://github.com/{repo}/releases/download/{tag}"),
            Err(e) => {
                tracing::warn!("the latest {repo} release could not be looked up: {e:#}");
                format!("https://github.com/{repo}/releases/latest/download")
            }
        }
    }

    pub(super) async fn check_sha256(&self, file: &Path, expected: &str, what: &str) -> Result<()> {
        let path = file.to_path_buf();
        let actual = tokio::task::spawn_blocking(move || sha256_file(&path)).await??;
        if !actual.eq_ignore_ascii_case(expected) {
            let _ = tokio::fs::remove_file(file).await;
            bail!("the downloaded {what} is damaged (its checksum does not match); try again");
        }
        Ok(())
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

    pub(super) async fn fetch_to(
        &self,
        url: &str,
        dest: &Path,
        label: &str,
        on_progress: &impl Fn(ToolProgress),
        cancel: &CancellationToken,
    ) -> Result<()> {
        let client = download_client()?;
        let mut headers = reqwest::header::HeaderMap::new();
        let probe = engine::probe_with_fallback(&client, url, &mut headers)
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
}
