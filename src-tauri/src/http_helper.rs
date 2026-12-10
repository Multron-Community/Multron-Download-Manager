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
    let path = std::env::current_exe().ok()?.parent()?.join(EXE);
    path.is_file().then_some(path)
}

pub async fn get(client: &reqwest::Client, url: &str, opts: &Options<'_>) -> Result<Reply> {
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
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    async fn serve() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        match sock.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                    }
                    let head = String::from_utf8_lossy(&buf).to_string();
                    let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let cookie = head
                        .lines()
                        .find_map(|l| {
                            l.strip_prefix("cookie: ")
                                .or_else(|| l.strip_prefix("Cookie: "))
                        })
                        .unwrap_or("none")
                        .to_string();
                    let ua = head
                        .lines()
                        .find_map(|l| l.strip_prefix("user-agent: "))
                        .unwrap_or("none")
                        .to_string();
                    let (status, extra, body) = match path.as_str() {
                        "/ok" => ("200 OK", String::new(), format!("cookie={cookie};ua={ua}")),
                        "/redir" => ("302 Found", "Location: /ok\r\n".into(), String::new()),
                        "/cross" => (
                            "302 Found",
                            format!("Location: http://localhost:{port}/ok\r\n"),
                            String::new(),
                        ),
                        "/evil" => ("302 Found", "Location: /blocked\r\n".into(), String::new()),
                        "/big" => ("200 OK", String::new(), "x".repeat(100_000)),
                        "/limited" => (
                            "429 Too Many Requests",
                            "Retry-After: 7\r\n".into(),
                            "slow down".into(),
                        ),
                        _ => ("404 Not Found", String::new(), String::new()),
                    };
                    let reply = format!(
                        "HTTP/1.1 {status}\r\n{extra}Content-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(reply.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        port
    }

    fn built_helper() -> Option<PathBuf> {
        let name = if cfg!(windows) {
            "multron-http-helper.exe"
        } else {
            "multron-http-helper"
        };
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("debug")
            .join(name);
        if path.is_file() {
            Some(path)
        } else {
            eprintln!("skipped: build the helper first with cargo build -p multron-http-helper");
            None
        }
    }

    fn no_blocked(u: &url::Url) -> bool {
        u.path() != "/blocked"
    }

    fn opts(max_bytes: usize, headers: Vec<(String, String)>) -> Options<'static> {
        Options {
            headers,
            timeout: Duration::from_secs(20),
            max_bytes,
            allow_redirect: &no_blocked,
        }
    }

    fn client() -> reqwest::Client {
        reqwest::Client::builder().no_proxy().build().unwrap()
    }

    async fn text(
        helper: Option<&Path>,
        url: &str,
        o: &Options<'_>,
    ) -> Result<(u16, String, String)> {
        let r = get_with(helper, &client(), url, o).await?;
        Ok((
            r.status,
            r.final_url,
            String::from_utf8_lossy(&r.body).into_owned(),
        ))
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_helper_follows_checked_redirects_and_keeps_cookies_on_the_same_site() {
        let Some(helper) = built_helper() else { return };
        let port = serve().await;
        let cookie = vec![("Cookie".to_string(), "sid=1".to_string())];
        let (status, url, body) = text(
            Some(&helper),
            &format!("http://127.0.0.1:{port}/redir"),
            &opts(1 << 20, cookie.clone()),
        )
        .await
        .unwrap();
        assert_eq!(status, 200);
        assert_eq!(url, format!("http://127.0.0.1:{port}/ok"));
        assert_eq!(body, format!("cookie=sid=1;ua={USER_AGENT}"));

        let (_, url, body) = text(
            Some(&helper),
            &format!("http://127.0.0.1:{port}/cross"),
            &opts(1 << 20, cookie),
        )
        .await
        .unwrap();
        assert_eq!(url, format!("http://localhost:{port}/ok"));
        assert!(body.starts_with("cookie=none;"), "{body}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_helper_reports_refused_redirects_limits_and_http_errors() {
        let Some(helper) = built_helper() else { return };
        let port = serve().await;
        let refused = text(
            Some(&helper),
            &format!("http://127.0.0.1:{port}/evil"),
            &opts(1 << 20, vec![]),
        )
        .await
        .unwrap_err();
        assert!(format!("{refused:#}").contains("refused a redirect to 127.0.0.1"));

        let big = get_with(
            Some(&helper),
            &client(),
            &format!("http://127.0.0.1:{port}/big"),
            &opts(10_000, vec![]),
        )
        .await
        .err()
        .unwrap();
        assert!(is_too_large(&big), "{big:#}");

        let limited = get_with(
            Some(&helper),
            &client(),
            &format!("http://127.0.0.1:{port}/limited"),
            &opts(1 << 20, vec![]),
        )
        .await
        .unwrap();
        assert_eq!(limited.status, 429);
        assert_eq!(limited.retry_after.as_deref(), Some("7"));

        let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let dead = closed.local_addr().unwrap().port();
        drop(closed);
        let refused = text(
            Some(&helper),
            &format!("http://127.0.0.1:{dead}/ok"),
            &opts(1 << 20, vec![]),
        )
        .await
        .unwrap_err();
        assert!(
            format!("{refused:#}").starts_with("could not connect"),
            "{refused:#}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn without_a_working_helper_the_app_makes_the_request_itself() {
        let port = serve().await;
        let url = format!("http://127.0.0.1:{port}/redir");
        let (status, _, body) = text(None, &url, &opts(1 << 20, vec![])).await.unwrap();
        assert_eq!((status, body.starts_with("cookie=none;")), (200, true));
        let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("no-such-helper.exe");
        let (status, _, _) = text(Some(&missing), &url, &opts(1 << 20, vec![]))
            .await
            .unwrap();
        assert_eq!(status, 200);
        let big = get_with(
            None,
            &client(),
            &format!("http://127.0.0.1:{port}/big"),
            &opts(10_000, vec![]),
        )
        .await
        .err()
        .unwrap();
        assert!(is_too_large(&big));
    }

    #[test]
    fn only_known_headers_are_forwarded_and_a_user_agent_is_added() {
        let o = Options {
            headers: vec![
                ("Cookie".into(), "a=1".into()),
                ("Authorization".into(), "secret".into()),
                ("Referer".into(), String::new()),
            ],
            timeout: Duration::from_secs(1),
            max_bytes: 1,
            allow_redirect: &any_redirect,
        };
        assert_eq!(
            headers_for(&o),
            vec![
                ("Cookie".to_string(), "a=1".to_string()),
                ("user-agent".to_string(), USER_AGENT.to_string())
            ]
        );
    }
}
