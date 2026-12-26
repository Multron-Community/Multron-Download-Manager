use super::*;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub title: String,
    pub thumbnail: Option<String>,
    pub duration: Option<f64>,
    pub uploader: Option<String>,
    pub site: Option<String>,
    pub heights: Vec<u32>,
    pub h264_height: Option<u32>,
    pub audio_only: bool,
    pub is_playlist: bool,
    pub entries: Option<u32>,
    pub filesize: Option<u64>,
    pub sizes: std::collections::BTreeMap<String, QualitySize>,
}

pub(super) const INFO_CACHE_TTL: Duration = Duration::from_secs(15 * 60);

pub(super) type ProbeGates =
    parking_lot::Mutex<std::collections::HashMap<String, Arc<tokio::sync::Mutex<()>>>>;

pub(super) struct ProbeTurn<'a> {
    pub(super) gates: &'a ProbeGates,
    pub(super) key: String,
    pub(super) gate: Arc<tokio::sync::Mutex<()>>,
}

impl<'a> ProbeTurn<'a> {
    pub(super) fn new(gates: &'a ProbeGates, key: &str) -> Self {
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

pub(super) const INFO_CACHE_MAX: usize = 32;

pub(super) fn cacheable_info(v: &Value) -> bool {
    v.get("_type").and_then(Value::as_str) != Some("playlist")
        && v.get("is_live").and_then(Value::as_bool) != Some(true)
        && v.get("formats")
            .and_then(Value::as_array)
            .is_some_and(|f| !f.is_empty())
}

pub(super) fn apply_cookies(cmd: &mut Command, cookies: Option<&Path>, browser: &str) {
    if let Some(proxy) = crate::net::proxy() {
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

pub(super) fn parse_info(v: &Value) -> MediaInfo {
    let is_playlist = v.get("_type").and_then(Value::as_str) == Some("playlist");
    let height = |f: &Value| f.get("height").and_then(Value::as_u64).map(|h| h as u32);
    let h264_height = v
        .get("formats")
        .and_then(Value::as_array)
        .and_then(|formats| {
            formats
                .iter()
                .filter(|f| plays_everywhere(f))
                .filter_map(height)
                .max()
        });
    let mut heights: Vec<u32> = v
        .get("formats")
        .and_then(Value::as_array)
        .map(|formats| {
            formats
                .iter()
                .filter(|f| f.get("vcodec").and_then(Value::as_str) != Some("none"))
                .filter_map(height)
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
        h264_height,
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

pub(super) struct CookieFile(pub(super) PathBuf);

pub fn forget_lookup_cookies(folder: &Path) -> usize {
    let Ok(dir) = std::fs::read_dir(folder) else {
        return 0;
    };
    dir.flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("probe-"))
        .filter(|entry| std::fs::remove_file(entry.path()).is_ok())
        .count()
}

impl Drop for CookieFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn write_cookie_file(path: &Path, cookies: &[crate::model::BrowserCookie]) -> Result<()> {
    let mut out = String::from("# Netscape HTTP Cookie File\n");
    for c in cookies {
        let broken = |s: &String| s.contains(|ch: char| ch.is_control());
        if [&c.name, &c.value, &c.domain, &c.path]
            .into_iter()
            .any(broken)
        {
            continue;
        }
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
    crate::util::write_private(path, out.as_bytes())
}

impl Tools {
    pub(super) fn remember_info(&self, url: &str, info: Value) {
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

    pub async fn probe(
        &self,
        url: &str,
        cookies: Option<&Path>,
        browser: &str,
    ) -> Result<MediaInfo> {
        self.probe_stream(url, cookies, browser, None, None).await
    }

    pub async fn probe_with_cookies(
        &self,
        url: &str,
        cookies: &[crate::model::BrowserCookie],
        folder: &Path,
        browser: &str,
        referer: Option<&str>,
        user_agent: Option<&str>,
    ) -> Result<MediaInfo> {
        if cookies.is_empty() {
            return self
                .probe_stream(url, None, browser, referer, user_agent)
                .await;
        }
        let file = CookieFile(folder.join(format!("probe-{}.txt", uuid::Uuid::new_v4())));
        write_cookie_file(&file.0, cookies)?;
        self.probe_stream(url, Some(&file.0), browser, referer, user_agent)
            .await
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
            None if cookies.is_none() && !browser.trim().is_empty() => {
                let order = match is_youtube(url) {
                    true => ["", browser],
                    false => [browser, ""],
                };
                let first = self
                    .run_probe(url, None, order[0], referer, user_agent)
                    .await;
                let Err(e) = first else {
                    return first;
                };
                tracing::info!("looking {url} up again with other cookies: {e:#}");
                self.run_probe(url, None, order[1], referer, user_agent)
                    .await
                    .map_err(|_| e)
            }
            None => {
                self.run_probe(url, cookies, browser, referer, user_agent)
                    .await
            }
        }
    }

    pub(super) async fn run_probe(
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
            .env("PYTHONIOENCODING", "utf-8");
        let out = answer(cmd, Duration::from_secs(90))
            .await?
            .ok_or_else(|| anyhow!("yt-dlp took too long to answer"))?;
        if !out.status.success() {
            bail!(last_error(&String::from_utf8_lossy(&out.stderr)));
        }
        let mut v: Value =
            serde_json::from_slice(&out.stdout).context("yt-dlp returned invalid JSON")?;
        let client = self.client.read().clone();
        crate::measure::fill_sizes(&client, url, &mut v).await;
        let info = parse_info(&v);
        self.remember_info(url, v);
        Ok(info)
    }
}
