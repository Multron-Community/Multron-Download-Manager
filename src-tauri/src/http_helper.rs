use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::http_protocol::{
    header_allowed, HelperRequest, HelperResponse, MAX_REQUEST_BYTES, VERSION,
};

pub const EXE: &str = "multron-http-helper.exe";
const MAX_REDIRECTS: usize = 10;
const USER_AGENT: &str = concat!("Multron-Download-Manager/", env!("CARGO_PKG_VERSION"));

#[derive(Debug)]
pub struct TooLarge(pub usize);

impl std::fmt::Display for TooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the answer is larger than {} KB", self.0 / 1024)
    }
}

impl std::error::Error for TooLarge {}

pub fn is_too_large(e: &anyhow::Error) -> bool {
    e.chain().any(|c| c.is::<TooLarge>())
}

pub struct Reply {
    pub status: u16,
    pub final_url: String,
    pub content_type: Option<String>,
    pub cf_mitigated: Option<String>,
    pub retry_after: Option<String>,
    pub body: Vec<u8>,
}

pub struct Options<'a> {
    pub headers: Vec<(String, String)>,
    pub timeout: Duration,
    pub max_bytes: usize,
    pub allow_redirect: &'a (dyn Fn(&url::Url) -> bool + Sync),
}

pub fn any_redirect(_: &url::Url) -> bool {
    true
}

pub fn helper_path() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let path = crate::util::own_exe().ok()?.parent()?.join(EXE);
    path.is_file().then_some(path)
}

pub async fn get(client: &reqwest::Client, url: &str, opts: &Options<'_>) -> Result<Reply> {
    if crate::net::proxy().is_some() || crate::net::bound().is_some() {
        return direct(client, url, opts).await;
    }
    match helper_path() {
        Some(helper) => get_with(Some(&helper), client, url, opts).await,
        None if cfg!(windows) => direct(client, url, opts).await.with_context(|| {
            format!("{EXE} was not found next to Multron Download Manager, so the app made the request itself")
        }),
        None => direct(client, url, opts).await,
    }
}

pub async fn get_with(
    helper: Option<&Path>,
    client: &reqwest::Client,
    url: &str,
    opts: &Options<'_>,
) -> Result<Reply> {
    let Some(helper) = helper else {
        return direct(client, url, opts).await;
    };
    match through_helper(helper, url, opts).await {
        Ok(reply) => Ok(reply),
        Err(HelperFailure::Network(e)) => Err(e),
        Err(HelperFailure::Unusable(why)) => {
            tracing::warn!("the network helper could not be used: {why:#}");
            direct(client, url, opts).await.with_context(|| {
                format!("the network helper could not be used ({why:#}), so the app made the request itself")
            })
        }
    }
}

enum HelperFailure {
    Network(anyhow::Error),
    Unusable(anyhow::Error),
}

fn headers_for(opts: &Options<'_>) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = opts
        .headers
        .iter()
        .filter(|(k, v)| header_allowed(k) && !v.is_empty())
        .cloned()
        .collect();
    if !headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
    {
        headers.push(("user-agent".into(), USER_AGENT.into()));
    }
    headers
}

fn network_text(kind: &str, message: &str) -> String {
    match kind {
        "timeout" => "the site did not answer in time".into(),
        "connect" => format!("could not connect: {message}"),
        _ => message.to_string(),
    }
}

async fn through_helper(
    helper: &Path,
    url: &str,
    opts: &Options<'_>,
) -> std::result::Result<Reply, HelperFailure> {
    let net = |e: anyhow::Error| HelperFailure::Network(e);
    let deadline = Instant::now() + opts.timeout;
    let mut current =
        url::Url::parse(url).map_err(|e| net(anyhow!("the address is not valid: {e}")))?;
    let mut headers = headers_for(opts);
    for _ in 0..=MAX_REDIRECTS {
        let left = deadline.saturating_duration_since(Instant::now());
        if left < Duration::from_millis(500) {
            return Err(net(anyhow!("the site did not answer in time")));
        }
        let request = HelperRequest {
            version: VERSION,
            url: current.to_string(),
            timeout_ms: left.as_millis() as u64,
            max_bytes: opts.max_bytes,
            headers: headers.clone(),
        };
        if serde_json::to_vec(&request).map_or(true, |b| b.len() > MAX_REQUEST_BYTES) {
            return Err(net(anyhow!("the request is too large")));
        }
        let resp = call(helper, &request, left)
            .await
            .map_err(HelperFailure::Unusable)?;
        if let Some(err) = resp.error {
            return Err(match err.kind.as_str() {
                "invalid" | "version" | "internal" => HelperFailure::Unusable(anyhow!(err.message)),
                "too_large" => net(TooLarge(opts.max_bytes).into()),
                kind => net(anyhow!(network_text(kind, &err.message))),
            });
        }
        if (300..400).contains(&resp.status) {
            if let Some(location) = resp.location.as_deref() {
                let next = current
                    .join(location)
                    .map_err(|e| net(anyhow!("the site redirected to an invalid address: {e}")))?;
                let host = next.host_str().unwrap_or("?").to_string();
                if !matches!(next.scheme(), "http" | "https") {
                    return Err(net(anyhow!(
                        "refused a redirect to a {} address",
                        next.scheme()
                    )));
                }
                if current.scheme() == "https" && next.scheme() == "http" {
                    return Err(net(anyhow!(
                        "refused a redirect from HTTPS to unencrypted HTTP ({host})"
                    )));
                }
                if !(opts.allow_redirect)(&next) {
                    return Err(net(anyhow!("refused a redirect to {host}")));
                }
                if next.host_str() != current.host_str()
                    || next.port_or_known_default() != current.port_or_known_default()
                {
                    headers.retain(|(k, _)| !k.eq_ignore_ascii_case("cookie"));
                }
                current = next;
                continue;
            }
        }
        let body = base64::engine::general_purpose::STANDARD
            .decode(resp.body.as_bytes())
            .map_err(|e| HelperFailure::Unusable(anyhow!("unreadable body: {e}")))?;
        return Ok(Reply {
            status: resp.status,
            final_url: current.to_string(),
            content_type: resp.content_type,
            cf_mitigated: resp.cf_mitigated,
            retry_after: resp.retry_after,
            body,
        });
    }
    Err(net(anyhow!("too many redirects")))
}

async fn call(helper: &Path, request: &HelperRequest, wait: Duration) -> Result<HelperResponse> {
    let mut cmd = tokio::process::Command::new(helper);
    cmd.arg("--stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let mut child = cmd.spawn().context("it could not be started")?;
    let mut stdin = child.stdin.take().context("no input pipe")?;
    let mut stdout = child.stdout.take().context("no output pipe")?;
    stdin.write_all(&serde_json::to_vec(request)?).await?;
    drop(stdin);
    let limit = request.max_bytes / 3 * 4 + 64 * 1024;
    let mut out = Vec::new();
    tokio::time::timeout(
        wait + Duration::from_secs(5),
        (&mut stdout).take(limit as u64 + 1).read_to_end(&mut out),
    )
    .await
    .map_err(|_| anyhow!("it did not answer in time"))??;
    let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
    if out.len() > limit {
        bail!("its answer was too large");
    }
    let resp: HelperResponse =
        serde_json::from_slice(&out).context("its answer could not be read")?;
    if resp.version != VERSION {
        bail!("it speaks version {}, expected {VERSION}", resp.version);
    }
    Ok(resp)
}

async fn direct(client: &reqwest::Client, url: &str, opts: &Options<'_>) -> Result<Reply> {
    let mut request = client.get(url).timeout(opts.timeout);
    for (name, value) in headers_for(opts) {
        request = request.header(name, value);
    }
    let mut resp = request.send().await.map_err(|e| {
        if e.is_timeout() {
            anyhow!("the site did not answer in time")
        } else {
            anyhow!("could not connect: {e}")
        }
    })?;
    let header = |name: &str| {
        resp.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    if !(opts.allow_redirect)(resp.url()) {
        bail!(
            "refused a redirect to {}",
            resp.url().host_str().unwrap_or("?")
        );
    }
    let mut reply = Reply {
        status: resp.status().as_u16(),
        final_url: resp.url().to_string(),
        content_type: header("content-type"),
        cf_mitigated: header("cf-mitigated"),
        retry_after: header("retry-after"),
        body: Vec::new(),
    };
    while let Some(chunk) = resp.chunk().await? {
        if reply.body.len() + chunk.len() > opts.max_bytes {
            return Err(TooLarge(opts.max_bytes).into());
        }
        reply.body.extend_from_slice(&chunk);
    }
    Ok(reply)
}

#[cfg(test)]
mod tests;
