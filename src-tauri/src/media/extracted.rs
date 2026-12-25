use super::*;

pub(super) const INSTAGRAM_PAGES: &[&str] = &[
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

pub(super) struct TempFile(pub(super) PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(super) async fn extract_from(job: &MediaJob, info: &Value) -> Result<Value> {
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
        .env("PYTHONUTF8", "1");
    let out = answer(cmd, Duration::from_secs(30)).await;
    drop(file);
    let out = out?.ok_or_else(|| anyhow!("yt-dlp took too long to answer"))?;
    if !out.status.success() {
        bail!(last_error(&String::from_utf8_lossy(&out.stderr)));
    }
    serde_json::from_slice(&out.stdout).context("yt-dlp returned invalid JSON")
}

pub(super) async fn extract_from_site(job: &MediaJob) -> Result<Value> {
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
        .env("PYTHONUTF8", "1");
    let out = answer(cmd, Duration::from_secs(90))
        .await?
        .ok_or_else(|| anyhow!("yt-dlp took too long to answer"))?;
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
