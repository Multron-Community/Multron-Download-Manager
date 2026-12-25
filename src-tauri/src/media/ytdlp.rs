use super::*;

pub(super) const YTDLP_REPO: &str = "yt-dlp/yt-dlp";

pub(super) fn ytdlp_asset() -> &'static str {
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

pub(super) fn ytdlp_bundle_asset() -> Option<&'static str> {
    if cfg!(all(windows, target_arch = "x86_64")) {
        Some("yt-dlp_win.zip")
    } else if cfg!(all(windows, target_arch = "aarch64")) {
        Some("yt-dlp_win_arm64.zip")
    } else if cfg!(target_os = "macos") {
        Some("yt-dlp_macos.zip")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("yt-dlp_linux.zip")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some("yt-dlp_linux_aarch64.zip")
    } else {
        None
    }
}

pub(super) fn parse_ytdlp_version(text: &str) -> Option<String> {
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

impl Tools {
    pub fn ytdlp_path(&self) -> PathBuf {
        if SYSTEM_TOOLS {
            return util::which("yt-dlp").unwrap_or_else(|| PathBuf::from("yt-dlp"));
        }
        self.dir.join("yt-dlp").join(exe("yt-dlp"))
    }

    pub async fn ytdlp_version(&self) -> Option<String> {
        self.run_ytdlp_version().await.ok()
    }

    pub(super) async fn run_ytdlp_version(&self) -> Result<String> {
        self.run_ytdlp_version_at(&self.ytdlp_path()).await
    }

    pub(super) async fn run_ytdlp_version_at(&self, path: &Path) -> Result<String> {
        let mut cmd = Command::new(path);
        cmd.args(["--ignore-config", "--version"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("PYTHONIOENCODING", "utf-8");
        let out = answer(cmd, Duration::from_secs(60))
            .await?
            .ok_or_else(|| anyhow!("yt-dlp did not answer within 60 seconds"))?;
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

    pub async fn latest_ytdlp_version(&self) -> Result<String> {
        latest_release_tag(&self.client(), YTDLP_REPO).await
    }

    pub async fn install_ytdlp(&self, on_progress: impl Fn(ToolProgress)) -> Result<String> {
        let _guard = self.ytdlp_lock.lock().await;
        self.fetch_ytdlp(&on_progress).await
    }

    pub(super) fn ytdlp_stamp_path(&self) -> PathBuf {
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

    pub(super) async fn fetch_ytdlp(&self, on_progress: &impl Fn(ToolProgress)) -> Result<String> {
        let version = self.fetch_ytdlp_files(on_progress).await?;
        let _ = std::fs::write(self.ytdlp_stamp_path(), &version);
        Ok(version)
    }

    pub(super) async fn fetch_ytdlp_files(
        &self,
        on_progress: &impl Fn(ToolProgress),
    ) -> Result<String> {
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

    pub(super) async fn fetch_ytdlp_bundle(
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

    pub(super) async fn verify_ytdlp_download(
        &self,
        base: &str,
        asset: &str,
        file: &Path,
    ) -> Result<()> {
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
}
