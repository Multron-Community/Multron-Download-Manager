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

async fn text(helper: Option<&Path>, url: &str, o: &Options<'_>) -> Result<(u16, String, String)> {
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
