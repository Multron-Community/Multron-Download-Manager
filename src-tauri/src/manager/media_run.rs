use super::*;

pub(super) fn youtube_cdn(url: &str) -> bool {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.ends_with(".googlevideo.com")))
        .unwrap_or(false)
}

pub(super) async fn remove_scratch(files: &[PathBuf]) {
    for f in files {
        let _ = tokio::fs::remove_file(f).await;
    }
}

pub(super) fn media_leftovers(dest: &Path) -> Vec<PathBuf> {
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

pub(super) fn merged_name(name: &str, filename: Option<&str>) -> String {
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

impl Manager {
    pub(super) async fn discard_media_pieces(&self, id: &str) {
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

    pub(super) async fn run_media(
        self: Arc<Self>,
        id: &str,
        cancel: CancellationToken,
    ) -> Result<bool> {
        let rec = self.record(id)?;
        let settings = self.settings();
        let media = rec.media.clone().unwrap_or_default();
        if media::instagram_profile(&rec.url) {
            bail!("this is an Instagram profile, which cannot be downloaded as a whole. Open the post, reel or story you want and download that, or use the browser extension's list of the videos on the page")
        }
        std::fs::create_dir_all(&rec.dir)
            .with_context(|| format!("could not create the folder {}", rec.dir))?;
        self.with_entry(id, |e| e.live.phase = Some("preparing".into()));
        if !self.place_is_clear(&rec, &cancel).await {
            return Ok(false);
        }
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
            let stop = cancel.clone();
            tokio::spawn(async move {
                let found = tokio::select! {
                    _ = stop.cancelled() => return,
                    found = this.tools.probe(&url, cookies.as_deref().map(Path::new), &browser) => found,
                };
                let title = found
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

        let mut ffmpeg = self.tools.working_ffmpeg().await;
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
                Ok(()) => ffmpeg = self.tools.working_ffmpeg().await,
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
        let container = media
            .container
            .clone()
            .unwrap_or_else(|| settings.media_container.clone());

        if let Some(audio) = media.audio_url.clone() {
            let Some(ffmpeg) = ffmpeg else {
                bail!("joining the picture and sound of this video needs FFmpeg. Install it in Settings → Media")
            };
            let wanted = merged_name(&rec.name, media.filename.as_deref());
            let dest = Path::new(&rec.dir).join(self.claim_name(id, &rec.dir, &wanted));
            let this = self.clone();
            let id2 = id.to_string();
            let mut meter = media::SpeedMeter::default();
            let wants_h264 = container == media::EVERYWHERE;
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
                self.ensure_h264(id, &ffmpeg, &media.quality, &cancel)
                    .await?;
            }
            return merged;
        }

        let base = MediaJob {
            exe,
            url: rec.url.clone(),
            dir: PathBuf::from(&rec.dir),
            quality: media.quality.clone(),
            container: media::container_for(&media.quality, &container),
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
            copy: media.copy,
            js_runtime,
            local_info: None,
            referer: rec
                .referrer
                .as_deref()
                .filter(|_| media.stream)
                .and_then(|r| self.settings.read().referrer_to_send(r)),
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
        if matches!(result, Ok(true)) && !self.has_media_file(id) {
            bail!(
                "yt-dlp ended without saving a file. There may be nothing to download on this page"
            );
        }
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
            && container == media::EVERYWHERE
        {
            if let Some(ff) = base.ffmpeg.clone() {
                self.ensure_h264(id, &ff, &media.quality, &cancel).await?;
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

    pub(super) async fn ensure_h264(
        self: &Arc<Self>,
        id: &str,
        ffmpeg: &Path,
        quality: &str,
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
            let converted = media::to_h264(ffmpeg, &file, quality, cancel)
                .await
                .map_err(|e| {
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

    fn has_media_file(&self, id: &str) -> bool {
        let files = self
            .record(id)
            .ok()
            .and_then(|r| r.media.map(|m| m.files))
            .unwrap_or_default();
        files.iter().any(|f| Path::new(f).exists())
    }

    pub(super) fn media_busy(&self) -> bool {
        self.entries
            .lock()
            .iter()
            .any(|e| e.rec.kind == Kind::Media && e.run.is_some())
    }

    pub(super) async fn fetch_media_direct(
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
            let asked = format["url"].as_str().unwrap_or_default();
            let headers = engine::headers_after_redirect(headers, asked, &probe.final_url);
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
