use super::*;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProbeInfo {
    pub kind: String,
    pub url: String,
    pub filename: Option<String>,
    pub total: Option<u64>,
    pub resumable: bool,
    pub service: Option<String>,
    pub content_type: Option<String>,
    pub sha256: Option<String>,
    pub sha256_source: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkCheck {
    Keep,
    Browser,
    Busy,
}

pub(super) fn is_html(content_type: Option<&str>) -> bool {
    content_type.is_some_and(|c| c.trim_start().to_ascii_lowercase().starts_with("text/html"))
}

pub(super) const DOWNLOAD_PAGE_HOPS: usize = 4;
pub(super) const DOWNLOAD_PAGE_LIMIT: usize = 2 * 1024 * 1024;

pub(super) async fn read_page(
    client: &reqwest::Client,
    url: &str,
    headers: &HeaderMap,
) -> Option<String> {
    let mut res = tokio::time::timeout(
        Duration::from_secs(20),
        client.get(url).headers(headers.clone()).send(),
    )
    .await
    .ok()?
    .ok()?
    .error_for_status()
    .ok()?;
    if !is_html(
        res.headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
    ) {
        return None;
    }
    let mut body = Vec::new();
    while let Ok(Ok(Some(chunk))) = tokio::time::timeout(Duration::from_secs(20), res.chunk()).await
    {
        body.extend_from_slice(&chunk);
        if body.len() >= DOWNLOAD_PAGE_LIMIT {
            break;
        }
    }
    Some(String::from_utf8_lossy(&body).into_owned())
}

pub(super) async fn follow_download_page(
    client: &reqwest::Client,
    url: &str,
    headers: &mut HeaderMap,
) -> Option<(String, engine::ProbeResult)> {
    let wanted = resolver::wanted_file_name(url);
    let mut page = url.to_string();
    let mut seen = vec![page.clone()];
    for _ in 0..DOWNLOAD_PAGE_HOPS {
        let html = read_page(client, &page, headers).await?;
        let mut next_page = None;
        for target in resolver::download_page_targets(&html, &page, wanted.as_deref()) {
            if seen.contains(&target) {
                continue;
            }
            seen.push(target.clone());
            let mut next = headers.clone();
            if !engine::same_site(&page, &target) {
                next = engine::without_logins(next);
            }
            if let Ok(v) = HeaderValue::from_str(&page) {
                next.insert(REFERER, v);
            }
            match engine::probe_with_fallback(client, &target, &mut next).await {
                Ok(probe) if !is_html(probe.content_type.as_deref()) => {
                    *headers = next;
                    let file = if util::web_link(&probe.final_url) {
                        probe.final_url.clone()
                    } else {
                        target
                    };
                    return Some((file, probe));
                }
                Ok(_) => {
                    next_page.get_or_insert(target);
                }
                Err(e) => {
                    tracing::debug!("download page link {target} did not answer as a file: {e:#}");
                    next_page.get_or_insert(target);
                }
            }
        }
        page = next_page?;
    }
    None
}

pub async fn find_sha256(
    client: &reqwest::Client,
    url: &str,
    filename: Option<&str>,
) -> Option<(String, String)> {
    let parsed = url::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let mut base = parsed.clone();
    base.set_query(None);
    base.set_fragment(None);
    let file_url = base.to_string();
    let name = filename
        .map(str::to_string)
        .or_else(|| util::filename_from_url(url))?;
    let dir = base.join("./").ok()?;
    let mut candidates = vec![
        format!("{file_url}.sha256"),
        format!("{file_url}.sha256sum"),
        format!("{file_url}.sha256.txt"),
    ];
    for n in [
        "SHA256SUMS",
        "SHA256SUMS.txt",
        "sha256sums.txt",
        "sha256sum.txt",
        "checksums.txt",
    ] {
        if let Ok(u) = dir.join(n) {
            candidates.push(u.to_string());
        }
    }
    for c in candidates {
        let resp = match client.get(&c).timeout(Duration::from_secs(6)).send().await {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };
        if resp.content_length().unwrap_or(0) > 2 * 1024 * 1024 {
            continue;
        }
        let Ok(text) = util::limited_text(resp, 2 * 1024 * 1024).await else {
            continue;
        };
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        let hashes: Vec<(&str, &str)> = lines
            .iter()
            .filter_map(|l| {
                let token = l.split_whitespace().find(|t| util::is_sha256_hex(t))?;
                Some((token, *l))
            })
            .collect();
        if let Some((h, _)) = hashes.iter().find(|(_, l)| {
            l.split_whitespace()
                .any(|t| t.trim_start_matches('*').trim_start_matches("./") == name)
        }) {
            return Some((h.to_ascii_lowercase(), c));
        }
        if hashes.len() == 1
            && (c.ends_with(".sha256") || c.ends_with(".sha256sum") || c.ends_with(".sha256.txt"))
        {
            return Some((hashes[0].0.to_ascii_lowercase(), c));
        }
    }
    None
}

impl Manager {
    pub async fn probe_url(
        &self,
        url: &str,
        referrer: Option<String>,
        cookies: &[BrowserCookie],
    ) -> ProbeInfo {
        self.probe(url, referrer, cookies, true).await
    }

    pub async fn scan_page(
        &self,
        url: &str,
        referrer: Option<String>,
        cookies: &[BrowserCookie],
        secs: u64,
    ) -> Result<crate::crawl::PageScan> {
        let url = url.trim();
        if !crate::util::web_link(url) {
            bail!("only http(s) pages can be scanned for links");
        }
        if self.settings().https_only && util::insecure_link(url) {
            bail!("this link is not encrypted (http://). Settings → Security → Only allow encrypted (HTTPS) links blocks it");
        }
        let rec = DownloadRecord {
            referrer,
            cookie_header: cookie_header(cookies, url),
            ..blank_record(url)
        };
        let headers = self.request_headers(&rec);
        let client = self.http.read().clone();
        let settings = self.settings();
        crate::crawl::scan_with_rule(&client, url, headers, settings.site_rule(url), secs).await
    }

    pub async fn check_browser_link(&self, req: &mut AddRequest) -> LinkCheck {
        let url = req.url.trim().to_string();
        if req
            .kind
            .as_deref()
            .is_some_and(|k| k != "auto" && k != "http")
            || req.archive.is_some()
            || detect_kind(&url) != Kind::Http
            || !util::web_link(&url)
            || resolver::service_name(&url).is_some()
        {
            return LinkCheck::Keep;
        }
        let rec = DownloadRecord {
            referrer: req.referrer.clone(),
            user_agent: req.user_agent.clone(),
            cookie_header: cookie_header(&req.cookies, &url),
            ..blank_record(&url)
        };
        let mut headers = self.request_headers(&rec);
        let client = self.http.read().clone();
        let check = async {
            match engine::probe_with_fallback(&client, &url, &mut headers).await {
                Ok(p)
                    if crate::model::is_torrent_file(
                        p.content_type.as_deref(),
                        p.filename.as_deref(),
                    ) =>
                {
                    Ok((None, true))
                }
                Ok(p) if !is_html(p.content_type.as_deref()) => Ok((None, false)),
                Ok(_) => match follow_download_page(&client, &url, &mut headers).await {
                    Some((target, _)) => Ok((Some(target), false)),
                    None => Err(LinkCheck::Browser),
                },
                Err(e) => {
                    tracing::info!("could not open {url} for the browser: {e:#}");
                    Err(if e.is::<engine::Busy>() {
                        LinkCheck::Busy
                    } else {
                        LinkCheck::Browser
                    })
                }
            }
        };
        match tokio::time::timeout(Duration::from_secs(10), check).await {
            Ok(Ok((None, true))) => {
                tracing::info!("browser link {url} is a .torrent file");
                req.kind = Some("torrent".into());
                LinkCheck::Keep
            }
            Ok(Ok((Some(target), _))) => {
                tracing::info!("browser link {url} leads to {target}");
                req.referrer = Some(url);
                req.url = target;
                LinkCheck::Keep
            }
            Ok(Err(left)) if req.browser_fallback => left,
            _ => LinkCheck::Keep,
        }
    }

    pub async fn check_link(
        &self,
        url: &str,
        referrer: Option<String>,
        cookies: &[BrowserCookie],
    ) -> ProbeInfo {
        self.probe(url, referrer, cookies, false).await
    }

    pub(super) async fn probe(
        &self,
        url: &str,
        referrer: Option<String>,
        cookies: &[BrowserCookie],
        sha: bool,
    ) -> ProbeInfo {
        let url = util::reddit_video_url(url.trim());
        let kind = detect_kind(&url);
        let mut info = ProbeInfo {
            kind: format!("{kind:?}").to_lowercase(),
            url: url.clone(),
            service: resolver::service_name(&url).map(str::to_string),
            ..Default::default()
        };
        let torrent_link = kind == Kind::Torrent && util::web_link(&url);
        if kind != Kind::Http && !torrent_link {
            return info;
        }
        let rec = DownloadRecord {
            referrer,
            cookie_header: cookie_header(cookies, &url),
            ..blank_record(&url)
        };
        let mut headers = self.request_headers(&rec);
        let client = self.http.read().clone();
        let result: Result<()> = async {
            if torrent_link {
                let probe = engine::probe_with_fallback(&client, &url, &mut headers).await?;
                info.filename = probe.filename;
                info.total = probe.total;
                info.content_type = probe.content_type;
                return Ok(());
            }
            let resolved = resolver::resolve(&client, &url).await?;
            let probe = engine::probe_with_fallback(&client, &resolved.url, &mut headers).await?;
            if resolved.service.is_none() && is_html(probe.content_type.as_deref()) {
                if let Some((target, file)) =
                    follow_download_page(&client, &resolved.url, &mut headers).await
                {
                    info.url = target;
                    info.filename = file.filename.or_else(|| util::filename_from_url(&info.url));
                    info.total = file.total;
                    info.resumable = file.resumable;
                    info.content_type = file.content_type;
                    return Ok(());
                }
                info.content_type = probe.content_type.clone();
                if resolver::wanted_file_name(&url).is_some() {
                    info.filename = util::filename_from_url(&url);
                    bail!("this link opens a web page instead of the file");
                }
                info.kind = "media".into();
                return Ok(());
            }
            info.filename = resolved.filename.or(probe.filename);
            info.total = resolved.size.or(probe.total);
            info.resumable = probe.resumable;
            info.content_type = probe.content_type.clone();
            if resolved.service.is_none()
                && crate::model::is_torrent_file(
                    info.content_type.as_deref(),
                    info.filename.as_deref(),
                )
            {
                info.kind = "torrent".into();
            }
            Ok(())
        }
        .await;
        if let Err(e) = result {
            info.error = Some(format!("{e:#}"));
            info.filename = util::filename_from_url(&url);
        }
        if sha && info.kind == "http" && self.settings.read().auto_detect_sha256 {
            if let Some((hash, source)) =
                find_sha256(&self.api_client(), &url, info.filename.as_deref()).await
            {
                info.sha256 = Some(hash);
                info.sha256_source = Some(source);
            }
        }
        info
    }

    pub fn find_duplicate(&self, req: &AddRequest) -> Option<crate::model::Duplicate> {
        if req.allow_duplicate {
            return None;
        }
        let url = util::reddit_video_url(req.url.trim());
        let hash = super::adding::asked_hash(req, &url);
        let entries = self.entries.lock();
        entries
            .iter()
            .find(|e| {
                let same_hash = e.is_torrent(&hash);
                let same_entry = e.rec.archive.as_ref().map(|p| &p.entry.path)
                    == req.archive.as_ref().map(|p| &p.entry.path);
                same_hash
                    || (!url.is_empty() && same_entry && crate::model::same_link(&e.rec.url, &url))
            })
            .map(|e| crate::model::Duplicate {
                id: e.rec.id.clone(),
                name: e.rec.name.clone(),
                status: e.rec.status,
                previous: false,
                at: None,
            })
            .or_else(|| {
                let s = self.settings.read();
                if !s.history_enabled || !s.history_warn || req.archive.is_some() {
                    return None;
                }
                let h = self.history.find(&url)?;
                Some(crate::model::Duplicate {
                    id: h.id,
                    name: h.name,
                    status: Status::Completed,
                    previous: true,
                    at: Some(h.at),
                })
            })
    }
}
