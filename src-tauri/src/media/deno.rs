use super::*;

pub(super) const DENO_REPO: &str = "denoland/deno";

pub(super) fn deno_asset() -> Option<&'static str> {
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

pub(super) fn parse_deno_version(out: &str) -> Option<String> {
    out.lines()
        .next()?
        .strip_prefix("deno ")?
        .split_whitespace()
        .next()
        .map(str::to_string)
}

pub(super) async fn deno_version_of(path: &Path) -> Option<String> {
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

pub(super) fn extract_deno(archive: &Path, dest: &Path) -> Result<()> {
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

pub(super) fn apply_js_runtime(cmd: &mut Command, runtime: Option<&Path>) {
    if let Some(p) = runtime {
        cmd.arg("--js-runtimes")
            .arg(format!("deno:{}", p.to_string_lossy()));
    }
}

impl Tools {
    pub(super) fn managed_deno(&self) -> PathBuf {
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
        let latest = latest_release_tag(&self.client(), DENO_REPO).await?;
        let installed = deno_version_of(&managed).await;
        if installed.as_deref() == Some(latest.trim_start_matches('v')) {
            return Ok(false);
        }
        let _guard = self.install_lock.lock().await;
        self.fetch_deno(&on_progress, &CancellationToken::new())
            .await?;
        Ok(true)
    }

    pub(super) async fn fetch_deno(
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
        match latest_release_tag(&self.client(), DENO_REPO).await {
            Ok(tag) => {
                let latest = tag.trim_start_matches('v').to_string();
                out.update_available = out.installed.as_deref() != Some(latest.as_str());
                out.latest = Some(latest);
            }
            Err(e) => out.error = Some(format!("{e:#}")),
        }
        out
    }
}
