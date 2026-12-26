use super::*;

pub(super) const FFMPEG_LIST_URL: &str =
    "https://raw.githubusercontent.com/Multron-Community/Multron-Download-Manager/ffmpeg-builds/ffmpeg-builds.json";

#[derive(serde::Deserialize)]
pub(super) struct FfmpegList {
    pub(super) serial: u64,
    pub(super) builds: std::collections::HashMap<String, Vec<FfmpegBuild>>,
}

#[derive(serde::Deserialize, Clone)]
pub(super) struct FfmpegBuild {
    pub(super) source: String,
    pub(super) files: Vec<FfmpegFile>,
}

#[derive(serde::Deserialize, Clone)]
pub(super) struct FfmpegFile {
    pub(super) name: String,
    pub(super) url: String,
    pub(super) sha256: String,
}

pub(crate) fn parse_ffmpeg_stamp(bytes: &[u8]) -> Option<(String, i64)> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    Some((
        v.get("source")?.as_str()?.to_string(),
        v.get("installedAt")?.as_i64()?,
    ))
}

pub(super) fn ffmpeg_platform() -> Option<&'static str> {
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

pub(super) const UNCHECKED_HINT: &str = "Settings → Media → Check helper programs before installing them can be turned off to install it anyway";

pub(super) fn ffmpeg_build_asset() -> Option<&'static str> {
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

pub fn ffmpeg_auto_install() -> bool {
    !SYSTEM_TOOLS && (cfg!(target_os = "macos") || ffmpeg_build_asset().is_some())
}

pub(super) type Seen = (PathBuf, u64, Option<std::time::SystemTime>);

pub(super) const START_LIMIT: Duration = Duration::from_secs(20);

pub(super) const BLOCKED: &str = "FFmpeg was downloaded but does not start on this computer. An antivirus program or a security policy may be blocking it";

pub(super) enum Start {
    Runs(String),
    Slow,
    Broken,
}

pub(super) async fn start_ffmpeg(path: &Path, limit: Duration) -> Start {
    let mut cmd = Command::new(path);
    cmd.arg("-version").stdin(Stdio::null()).kill_on_drop(true);
    hide_console(&mut cmd);
    let out = match tokio::time::timeout(limit, cmd.output()).await {
        Err(_) => return Start::Slow,
        Ok(Err(_)) => return Start::Broken,
        Ok(Ok(out)) => out,
    };
    if !out.status.success() {
        return Start::Broken;
    }
    match parse_ffmpeg_version(&String::from_utf8_lossy(&out.stdout)) {
        Some(version) => Start::Runs(version),
        None => Start::Broken,
    }
}

pub(super) async fn ffmpeg_version_of(path: &Path) -> Option<String> {
    match start_ffmpeg(path, START_LIMIT).await {
        Start::Runs(version) => Some(version),
        _ => None,
    }
}

pub(super) fn parse_ffmpeg_version(text: &str) -> Option<String> {
    let first = text.lines().next()?;
    let rest = first.trim().strip_prefix("ffmpeg version ")?;
    let version = rest.split_whitespace().next()?;
    Some(version.chars().take(40).collect())
}

pub(super) fn extract_ffmpeg(archive: &Path, dir: &Path) -> Result<()> {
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

pub(super) fn extract_ffmpeg_tar(archive: &Path, dir: &Path) -> Result<()> {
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

impl Tools {
    pub(super) async fn signed_ffmpeg_builds(&self) -> Result<Vec<FfmpegBuild>> {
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

    pub(super) fn ffmpeg_dir(&self) -> PathBuf {
        self.dir.join("ffmpeg")
    }

    pub(super) fn managed_ffmpeg(&self) -> PathBuf {
        self.ffmpeg_dir().join(exe("ffmpeg"))
    }

    pub fn ffmpeg_location(&self) -> Option<PathBuf> {
        if !SYSTEM_TOOLS && self.managed_ffmpeg().is_file() {
            return Some(self.ffmpeg_dir());
        }
        util::which("ffmpeg").and_then(|p| p.parent().map(Path::to_path_buf))
    }

    pub async fn working_ffmpeg(&self) -> Option<PathBuf> {
        if !SYSTEM_TOOLS && self.ffmpeg_runs(&self.managed_ffmpeg()).await {
            return Some(self.ffmpeg_dir());
        }
        let other = util::which("ffmpeg")?;
        if self.ffmpeg_runs(&other).await {
            other.parent().map(Path::to_path_buf)
        } else {
            None
        }
    }

    pub(super) async fn ffmpeg_runs(&self, path: &Path) -> bool {
        let Ok(meta) = std::fs::metadata(path) else {
            return false;
        };
        let seen = (path.to_path_buf(), meta.len(), meta.modified().ok());
        if self.ffmpeg_ran.lock().as_ref() == Some(&seen) {
            return true;
        }
        match start_ffmpeg(path, START_LIMIT).await {
            Start::Runs(_) => {
                *self.ffmpeg_ran.lock() = Some(seen);
                true
            }
            Start::Slow => {
                tracing::warn!("{} starts very slowly", path.display());
                true
            }
            Start::Broken => {
                tracing::warn!("{} does not run", path.display());
                false
            }
        }
    }

    pub fn check_ffmpeg_again(&self) {
        *self.ffmpeg_ran.lock() = None;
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
        if self.ffmpeg_runs(&self.managed_ffmpeg()).await {
            return Ok(());
        }
        if self.ffmpeg_blocked.load(Ordering::Relaxed) {
            bail!(BLOCKED);
        }
        self.fetch_ffmpeg_with_retries(&on_progress, cancel).await
    }

    pub async fn renew_ffmpeg(
        &self,
        on_progress: impl Fn(ToolProgress),
        cancel: &CancellationToken,
    ) -> Result<()> {
        if SYSTEM_TOOLS || !self.managed_ffmpeg().is_file() {
            return self.install_ffmpeg(on_progress, cancel).await;
        }
        let latest = self.latest_ffmpeg_source().await?;
        self.ffmpeg_blocked.store(false, Ordering::Relaxed);
        let _guard = tokio::select! {
            g = self.install_lock.lock() => g,
            _ = cancel.cancelled() => bail!("cancelled"),
        };
        self.fetch_ffmpeg_with_retries(&on_progress, cancel).await?;
        self.write_ffmpeg_stamp(&latest);
        Ok(())
    }

    pub(super) async fn fetch_ffmpeg_with_retries(
        &self,
        on_progress: &impl Fn(ToolProgress),
        cancel: &CancellationToken,
    ) -> Result<()> {
        let mut attempt = 1;
        loop {
            match self.fetch_ffmpeg(on_progress, cancel).await {
                Ok(()) => return Ok(()),
                Err(e)
                    if attempt < INSTALL_ATTEMPTS
                        && !cancel.is_cancelled()
                        && !self.ffmpeg_blocked.load(Ordering::Relaxed) =>
                {
                    tracing::warn!("FFmpeg install attempt {attempt} failed: {e:#}");
                    retry_pause(attempt, cancel).await?;
                    attempt += 1;
                }
                Err(e) => return Err(e),
            }
        }
    }

    pub(super) fn ffmpeg_stamp_path(&self) -> PathBuf {
        self.ffmpeg_dir().join("ffmpeg-version.json")
    }

    pub(super) fn read_ffmpeg_stamp(&self) -> Option<(String, i64)> {
        parse_ffmpeg_stamp(&std::fs::read(self.ffmpeg_stamp_path()).ok()?)
    }

    pub(super) fn write_ffmpeg_stamp(&self, source: &str) {
        let body = serde_json::json!({ "source": source, "installedAt": util::now_ms() });
        let _ = std::fs::write(self.ffmpeg_stamp_path(), body.to_string());
    }

    pub async fn latest_ffmpeg_source(&self) -> Result<String> {
        if self.verifying() && !SYSTEM_TOOLS && ffmpeg_platform().is_some() {
            return Ok(self.signed_ffmpeg_builds().await?.remove(0).source);
        }
        if let Some(asset) = ffmpeg_build_asset() {
            let release: Value = self
                .client()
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
                .client()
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

    pub(super) async fn fetch_ffmpeg(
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
        let staged = start_ffmpeg(&staging.join(exe("ffmpeg")), START_LIMIT).await;
        if matches!(staged, Start::Broken) {
            let _ = tokio::fs::remove_dir_all(&staging).await;
            self.ffmpeg_blocked.store(true, Ordering::Relaxed);
            bail!(BLOCKED);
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

    pub(super) async fn fetch_ffmpeg_files(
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
}
