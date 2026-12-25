use super::*;

#[derive(Debug, Clone)]
pub struct ProbeResult {
    pub final_url: String,
    pub total: Option<u64>,
    pub resumable: bool,
    pub filename: Option<String>,
    pub content_type: Option<String>,
    pub validator: Option<String>,
}

pub(super) fn validator(headers: &HeaderMap) -> Option<String> {
    let get = |name| {
        headers
            .get(name)
            .and_then(|v: &reqwest::header::HeaderValue| v.to_str().ok())
            .map(str::trim)
            .filter(|v| !v.is_empty())
    };
    get(ETAG)
        .filter(|e| !e.starts_with("W/"))
        .or_else(|| get(LAST_MODIFIED))
        .map(str::to_string)
}

fn may_refuse_ranges(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::BAD_REQUEST
            | StatusCode::FORBIDDEN
            | StatusCode::METHOD_NOT_ALLOWED
            | StatusCode::NOT_ACCEPTABLE
            | StatusCode::RANGE_NOT_SATISFIABLE
            | StatusCode::INTERNAL_SERVER_ERROR
            | StatusCode::NOT_IMPLEMENTED
    )
}

pub(super) fn wrapped_parts(resp: &reqwest::Response) -> bool {
    resp.status() == StatusCode::PARTIAL_CONTENT
        && resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|c| {
                c.trim_start()
                    .to_ascii_lowercase()
                    .starts_with("multipart/byteranges")
            })
}

pub async fn probe(client: &Client, url: &str, headers: &HeaderMap) -> Result<ProbeResult> {
    if let Some(info) = held_info(url) {
        return Ok(info);
    }
    let ask = |ranged: bool| {
        let request = client.get(url).headers(headers.clone());
        if ranged {
            request.header(RANGE, "bytes=0-").send()
        } else {
            request.send()
        }
    };
    let mut resp = ask(true)
        .await
        .with_context(|| format!("could not connect to {url}"))?;
    if may_refuse_ranges(resp.status()) || wrapped_parts(&resp) {
        if let Ok(whole) = ask(false).await {
            if whole.status().is_success() {
                resp = whole;
            }
        }
    }
    let status = resp.status();
    if wrapped_parts(&resp) {
        bail!("the server only sends this file in pieces that cannot be put together");
    }
    if !status.is_success() {
        if let Some(wait) = host_wait(status, resp.headers()) {
            return Err(Busy { status, wait }.into());
        }
        bail!("server answered HTTP {status}");
    }
    let final_url = resp.url().to_string();
    let validator = validator(resp.headers());
    let content_type = resp
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(';').next().unwrap_or(s).trim().to_string());
    let mut filename = resp
        .headers()
        .get(CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .and_then(util::filename_from_disposition)
        .or_else(|| util::filename_from_url(&final_url))
        .or_else(|| util::filename_from_url(url));

    let (total, resumable) = if status == StatusCode::PARTIAL_CONTENT {
        let total = resp
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit('/').next())
            .and_then(|v| v.trim().parse::<u64>().ok());
        (total, total.is_some())
    } else {
        (resp.content_length().filter(|l| *l > 0), false)
    };

    if let (Some(name), Some(ct)) = (filename.as_mut(), content_type.as_deref()) {
        if util::extension(name).is_empty() {
            if let Some(ext) = crate::endings::ending_for(ct) {
                name.push('.');
                name.push_str(ext);
            }
        }
    }
    let info = ProbeResult {
        final_url,
        total,
        resumable,
        filename,
        content_type,
        validator,
    };
    if !info
        .content_type
        .as_deref()
        .is_some_and(|c| c.starts_with("text/html"))
    {
        hold(url, &info, resp);
    }
    Ok(info)
}

pub(super) fn is_page(p: &ProbeResult) -> bool {
    p.content_type
        .as_deref()
        .is_some_and(|c| c.starts_with("text/html"))
}

pub(super) fn names_a_file(url: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(url) else {
        return false;
    };
    let name = u
        .path_segments()
        .and_then(|mut s| s.next_back())
        .unwrap_or("");
    let ext = util::extension(name);
    !ext.is_empty()
        && !matches!(
            ext.as_str(),
            "html" | "htm" | "xhtml" | "shtml" | "php" | "asp" | "aspx" | "jsp" | "cgi" | "pl"
        )
}

pub async fn probe_with_fallback(
    client: &Client,
    url: &str,
    headers: &mut HeaderMap,
) -> Result<ProbeResult> {
    let first = probe(client, url, headers).await;
    let retry = match &first {
        Ok(p) => is_page(p) && names_a_file(url),
        Err(_) => true,
    };
    let already = headers
        .get(reqwest::header::USER_AGENT)
        .is_some_and(|v| v == APP_USER_AGENT);
    if !retry || already {
        return first;
    }
    let mut alt = headers.clone();
    alt.insert(
        reqwest::header::USER_AGENT,
        reqwest::header::HeaderValue::from_static(APP_USER_AGENT),
    );
    match probe(client, url, &alt).await {
        Ok(p) if first.is_err() || !is_page(&p) => {
            tracing::info!("{url} only gives the file to non-browser User-Agents");
            *headers = alt;
            Ok(p)
        }
        _ => first,
    }
}

pub(super) fn parse_content_range(v: &str) -> Option<(u64, u64, Option<u64>)> {
    let rest = v.trim().strip_prefix("bytes")?.trim_start();
    let (range, total) = rest.split_once('/')?;
    let (a, b) = range.trim().split_once('-')?;
    let total = match total.trim() {
        "*" => None,
        t => Some(t.parse().ok()?),
    };
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?, total))
}
