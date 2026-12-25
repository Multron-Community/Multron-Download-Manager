use super::*;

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
    pub copy: u32,
    pub js_runtime: Option<PathBuf>,
    pub local_info: Option<PathBuf>,
    pub referer: Option<String>,
    pub user_agent: Option<String>,
}

pub(super) fn apply_stream_headers(cmd: &mut Command, job: &MediaJob) {
    if let Some(referer) = job.referer.as_deref().filter(|r| r.starts_with("http")) {
        cmd.arg("--referer").arg(referer);
    }
    if let Some(agent) = job.user_agent.as_deref().filter(|a| !a.trim().is_empty()) {
        cmd.arg("--user-agent").arg(agent);
    }
}

pub(super) fn youtube_split_args(url: &str, fragments: u32) -> &'static [&'static str] {
    if fragments > 1 && is_youtube(url) {
        &["--extractor-args", "youtube:formats=dashy"]
    } else {
        &[]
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

pub(super) const PROGRESS_PREFIX: &str = "[MDM]";

pub(super) fn parse_num(s: Option<&str>) -> Option<f64> {
    s.and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0)
}

pub(super) fn post_phase(processor: &str) -> &'static str {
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

pub(super) fn parse_progress(line: &str) -> Option<MediaEvent> {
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
        .env("PYTHONUTF8", "1");
    let (mut child, mut family) = start(&mut cmd).context("could not start yt-dlp")?;
    let stdout = child.stdout.take().ok_or_else(|| anyhow!("no stdout"))?;
    let stderr = child.stderr.take().ok_or_else(|| anyhow!("no stderr"))?;
    let complaints = last_lines(stderr, 40);

    let mut lines = Lines::new(stdout);
    let mut ended = None;
    let mut left_open = false;
    loop {
        let line = tokio::select! {
            _ = cancel.cancelled() => {
                family.stop(&mut child).await;
                return Ok(false);
            }
            l = lines.next() => l,
            s = child.wait(), if ended.is_none() => {
                ended = Some((s?, tokio::time::Instant::now() + LEFT_OPEN));
                continue;
            }
            _ = until(ended.as_ref().map(|(_, at)| *at)) => {
                left_open = true;
                None
            }
        };
        let Some(line) = line else { break };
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
    let status = match ended {
        Some((status, _)) => status,
        None => tokio::select! {
            _ = cancel.cancelled() => {
                family.stop(&mut child).await;
                return Ok(false);
            }
            s = child.wait() => s?,
        },
    };
    let stderr = complaints.text().await;
    if left_open {
        family.end_rest();
    } else {
        family.ended();
    }
    if status.success() {
        Ok(true)
    } else {
        bail!(last_error(&stderr))
    }
}
