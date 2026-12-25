use super::*;

#[test]
fn reads_how_long_a_host_asks_to_wait() {
    let mut h = HeaderMap::new();
    assert_eq!(host_wait(StatusCode::NOT_FOUND, &h), None);
    assert_eq!(host_wait(StatusCode::TOO_MANY_REQUESTS, &h), Some(30));
    h.insert(reqwest::header::RETRY_AFTER, "120".parse().unwrap());
    assert_eq!(host_wait(StatusCode::SERVICE_UNAVAILABLE, &h), Some(120));
    h.insert(reqwest::header::RETRY_AFTER, "99999".parse().unwrap());
    assert_eq!(
        host_wait(StatusCode::TOO_MANY_REQUESTS, &h),
        Some(MAX_HOST_WAIT)
    );
}

#[test]
fn parses_content_range() {
    assert_eq!(
        parse_content_range("bytes 100-199/1000"),
        Some((100, 199, Some(1000)))
    );
    assert_eq!(parse_content_range("bytes 0-9/*"), Some((0, 9, None)));
    assert_eq!(parse_content_range("items 0-9/10"), None);
}

fn identity(etag: &str, modified: &str, date: &str) -> FileIdentity {
    let mut h = HeaderMap::new();
    for (name, value) in [(ETAG, etag), (LAST_MODIFIED, modified), (DATE, date)] {
        if !value.is_empty() {
            h.insert(name, value.parse().unwrap());
        }
    }
    FileIdentity::of(&h)
}

#[test]
fn another_file_is_told_apart_from_another_server_of_the_same_file() {
    const OLD: &str = "Mon, 01 Dec 2025 00:00:00 GMT";
    const NEW: &str = "Tue, 22 Dec 2026 10:00:00 GMT";
    const NOW: &str = "Wed, 23 Dec 2026 10:00:00 GMT";
    const LATER: &str = "Wed, 23 Dec 2026 10:07:00 GMT";
    let first = identity("\"a\"", OLD, NOW);
    for (etag, modified, date, another) in [
        ("\"a\"", OLD, LATER, false),
        ("\"b\"", NEW, LATER, true),
        ("W/\"b\"", NEW, LATER, true),
        ("", NEW, LATER, true),
        ("\"b\"", OLD, LATER, false),
        ("W/\"a\"", NEW, LATER, false),
        ("\"b\"", "", LATER, false),
        ("\"b\"", LATER, LATER, false),
        ("", "", "", false),
    ] {
        assert_eq!(
            first.is_another_file(&identity(etag, modified, date)),
            another,
            "{etag} {modified}"
        );
    }
    assert!(!identity("", NOW, NOW).is_another_file(&identity("", LATER, LATER)));
    assert!(!identity("", "nonsense", NOW).is_another_file(&identity("", "nonsense", LATER)));
}

#[tokio::test]
async fn a_file_that_changes_on_the_server_is_not_mixed() {
    use axum::http::{HeaderMap as H, StatusCode as S};
    use std::sync::atomic::AtomicUsize;
    const TOTAL: u64 = 24 << 20;
    let asked = Arc::new(AtomicUsize::new(0));
    let app = axum::Router::new().route(
        "/file.bin",
        axum::routing::get(move |headers: H| {
            let n = asked.fetch_add(1, Ordering::SeqCst);
            async move {
                let (a, b) = headers["range"]
                    .to_str()
                    .unwrap()
                    .strip_prefix("bytes=")
                    .unwrap()
                    .split_once('-')
                    .map(|(a, b)| (a.parse::<u64>().unwrap(), b.parse::<u64>().unwrap()))
                    .unwrap();
                let new = n >= 6;
                let end = b.min(a + (1 << 20) - 1);
                let day = if new { "Tue, 02" } else { "Mon, 01" };
                (
                    S::PARTIAL_CONTENT,
                    [
                        ("etag", format!("\"{new}\"")),
                        ("last-modified", format!("{day} Dec 2025 00:00:00 GMT")),
                        ("content-range", format!("bytes {a}-{end}/{TOTAL}")),
                    ],
                    vec![new as u8; (end - a + 1) as usize],
                )
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/file.bin", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let part = std::env::temp_dir().join(format!("mdm-changed-{}", uuid::Uuid::new_v4()));
    let result = run(local_job(&url, part.clone(), TOTAL, None)).await;
    let _ = std::fs::remove_file(&part);
    assert!(result.unwrap_err().is::<Changed>());
}

#[test]
fn prefers_strong_etags() {
    let mut h = HeaderMap::new();
    h.insert(
        LAST_MODIFIED,
        "Wed, 21 Oct 2015 07:28:00 GMT".parse().unwrap(),
    );
    h.insert(ETAG, "W/\"weak\"".parse().unwrap());
    assert_eq!(
        validator(&h).as_deref(),
        Some("Wed, 21 Oct 2015 07:28:00 GMT")
    );
    h.insert(ETAG, "\"strong\"".parse().unwrap());
    assert_eq!(validator(&h).as_deref(), Some("\"strong\""));
}

pub(crate) async fn range_server(data: Arc<Vec<u8>>, etag: &'static str) -> String {
    use axum::http::{HeaderMap as H, StatusCode as S};
    let app = axum::Router::new().route(
        "/file.bin",
        axum::routing::get(move |headers: H| {
            let data = data.clone();
            async move {
                let total = data.len() as u64;
                let range = headers
                    .get("range")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.strip_prefix("bytes="))
                    .and_then(|v| v.split_once('-'))
                    .and_then(|(a, b)| {
                        Some((
                            a.parse::<u64>().ok()?,
                            b.parse::<u64>().unwrap_or(total - 1),
                        ))
                    });
                let if_range_ok = headers
                    .get("if-range")
                    .map(|v| v.to_str().unwrap_or("") == etag)
                    .unwrap_or(true);
                match range {
                    Some((a, b)) if if_range_ok => {
                        let b = b.min(total - 1);
                        (
                            S::PARTIAL_CONTENT,
                            [
                                ("content-range", format!("bytes {a}-{b}/{total}")),
                                ("etag", etag.to_string()),
                            ],
                            data[a as usize..=b as usize].to_vec(),
                        )
                    }
                    _ => (
                        S::OK,
                        [
                            ("content-length", total.to_string()),
                            ("etag", etag.to_string()),
                        ],
                        data.to_vec(),
                    ),
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/file.bin")
}

#[tokio::test]
async fn logins_never_reach_the_server_a_redirect_leads_to() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    async fn server(answer: String, heard: Arc<Mutex<String>>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                let (answer, heard) = (answer.clone(), heard.clone());
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    while let Ok(n) = s.read(&mut buf).await {
                        if n == 0 {
                            return;
                        }
                        heard
                            .lock()
                            .push_str(&String::from_utf8_lossy(&buf[..n]).to_lowercase());
                        if s.write_all(answer.as_bytes()).await.is_err() {
                            return;
                        }
                    }
                });
            }
        });
        at
    }
    let (asked, reached) = (Arc::default(), Arc::default());
    let file = "HTTP/1.1 200 OK\r\ncontent-length: 5\r\ncontent-type: application/zip\r\n\r\nhello";
    let other = server(file.into(), Arc::clone(&reached)).await;
    let first = server(
        format!("HTTP/1.1 302 Found\r\nlocation: {other}/f.zip\r\ncontent-length: 0\r\n\r\n"),
        Arc::clone(&asked),
    )
    .await;
    let mut headers = HeaderMap::new();
    headers.insert(reqwest::header::COOKIE, "sid=secret".parse().unwrap());
    headers.insert(
        reqwest::header::AUTHORIZATION,
        "Basic c2VjcmV0".parse().unwrap(),
    );
    headers.insert(
        reqwest::header::REFERER,
        "https://a.example/".parse().unwrap(),
    );
    let client = Client::builder().no_proxy().build().unwrap();
    let url = format!("{first}/get");
    let probe = probe_with_fallback(&client, &url, &mut headers)
        .await
        .unwrap();
    assert_eq!(probe.final_url, format!("{other}/f.zip"));
    let headers = headers_after_redirect(headers, &url, &probe.final_url);
    client
        .get(&probe.final_url)
        .headers(headers)
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert!(asked.lock().contains("sid=secret") && asked.lock().contains("c2vjcmv0"));
    let reached = reached.lock();
    assert!(reached.matches("get /f.zip").count() >= 2);
    assert!(reached.contains("referer: https://a.example/"));
    assert!(
        !reached.contains("secret") && !reached.contains("c2vjcmv0"),
        "{reached}"
    );
}

#[test]
fn logins_stay_on_their_own_site() {
    assert!(same_server(
        "https://a.example/x",
        "https://A.example:443/y"
    ));
    for other in [
        "http://a.example/",
        "https://a.example:8443/",
        "https://b.a.example/",
        "junk",
    ] {
        assert!(!same_server("https://a.example/", other), "{other}");
    }
    for (page, target) in [
        ("https://www.a.example/", "https://dl.a.example/f"),
        ("https://a.example/", "https://a.example/f"),
        ("http://a.example/", "https://cdn.a.example/f"),
    ] {
        assert!(same_site(page, target), "{page} {target}");
    }
    for (page, target) in [
        ("https://a.example/", "https://nota.example/f"),
        ("https://a.example/", "https://a.example.evil.test/f"),
        ("https://a.example/", "http://a.example/f"),
        ("https://dl.a.example/", "https://a.example/f"),
    ] {
        assert!(!same_site(page, target), "{page} {target}");
    }
}

#[tokio::test]
async fn probe_hands_its_connection_to_the_first_request() {
    use std::net::SocketAddr;
    let peers = Arc::new(std::sync::Mutex::new(Vec::<SocketAddr>::new()));
    let seen = peers.clone();
    let app = axum::Router::new().route(
        "/file.bin",
        axum::routing::get(
            move |axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<SocketAddr>| {
                let seen = seen.clone();
                async move {
                    seen.lock().unwrap().push(peer);
                    let late = futures_util::stream::once(async {
                        tokio::time::sleep(Duration::from_millis(80)).await;
                        Ok::<_, std::io::Error>(bytes::Bytes::from_static(&[7]))
                    });
                    (
                        axum::http::StatusCode::PARTIAL_CONTENT,
                        [("content-range", "bytes 0-0/1000"), ("content-length", "1")],
                        axum::body::Body::from_stream(late),
                    )
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    let url = format!("http://{addr}/file.bin");
    let client = Client::builder().http1_only().build().unwrap();
    let probe = probe(&client, &url, &HeaderMap::new()).await.unwrap();
    assert_eq!(probe.total, Some(1000));
    let held = take_held(&url).expect("the probe answer was not kept");
    assert_eq!(held.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(held.bytes().await.unwrap().as_ref(), &[7]);
    assert_eq!(peers.lock().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_link_that_works_once_with_ranges_is_downloaded_on_the_first_connection() {
    let data: Arc<Vec<u8>> = Arc::new(
        (0..3 * 1024 * 1024u32)
            .map(|i| (i.wrapping_mul(2654435761) >> 11) as u8)
            .collect(),
    );
    let used = Arc::new(AtomicU32::new(0));
    let (body, count) = (data.clone(), used.clone());
    let app = axum::Router::new().route(
        "/d/token/big.bin",
        axum::routing::get(move |headers: axum::http::HeaderMap| {
            let (body, count) = (body.clone(), count.clone());
            async move {
                if count.fetch_add(1, Ordering::SeqCst) > 0 {
                    return axum::response::Response::builder()
                        .header("content-type", "text/plain")
                        .body(axum::body::Body::from(
                            "This download link has already been used.",
                        ))
                        .unwrap();
                }
                let total = body.len() as u64;
                let (a, b) = headers
                    .get("range")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.strip_prefix("bytes="))
                    .and_then(|v| v.split_once('-'))
                    .map(|(a, b)| {
                        (
                            a.parse::<u64>().unwrap_or(0),
                            b.parse::<u64>().unwrap_or(total - 1),
                        )
                    })
                    .unwrap_or((0, total - 1));
                let slow = futures_util::stream::iter(
                    body[a as usize..=b as usize]
                        .chunks(64 * 1024)
                        .map(|c| Ok::<_, std::io::Error>(bytes::Bytes::copy_from_slice(c)))
                        .collect::<Vec<_>>(),
                )
                .then(|c| async {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                    c
                });
                axum::response::Response::builder()
                    .status(206)
                    .header("content-type", "application/octet-stream")
                    .header("content-range", format!("bytes {a}-{b}/{total}"))
                    .header("content-length", (b - a + 1).to_string())
                    .body(axum::body::Body::from_stream(slow))
                    .unwrap()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let url = format!("http://{addr}/d/token/big.bin");
    let client = Client::new();
    let first = probe(&client, &url, &HeaderMap::new()).await.unwrap();
    assert!(first.resumable);
    assert_eq!(first.total, Some(data.len() as u64));
    let part = std::env::temp_dir().join(format!("mdm-once-ranges-{}.part", std::process::id()));
    let _ = std::fs::remove_file(&part);
    let job = Arc::new(Job {
        client,
        url,
        headers: HeaderMap::new(),
        part: part.clone(),
        resumable: true,
        progress: Progress::new(first.total, &[], 8),
        cancel: CancellationToken::new(),
        limiters: Vec::new(),
        retries: 3,
        transform: None,
        if_range: first.validator.clone(),
        max_request: None,
        window: None,
    });
    assert!(run(job).await.unwrap());
    assert!(
        std::fs::read(&part).unwrap() == *data,
        "the file is not the same"
    );
    let _ = std::fs::remove_file(&part);
}

#[derive(Clone, Copy, Debug)]
enum Serve {
    Normal,
    Capped(u64),
    DropAfter(u64),
    StallFirst,
    RefuseEvery(usize),
    IgnoreRange,
    OnceWhole,
    OnceRanges,
    ChunkedNoLength,
    BrowsersOnce,
}

struct Mix(u64);

impl Mix {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

async fn behaving_server(data: Arc<Vec<u8>>, serve: Serve) -> String {
    use axum::response::Response;
    let count = Arc::new(AtomicU32::new(0));
    let app = axum::Router::new().route(
        "/f/file.bin",
        axum::routing::get(move |headers: axum::http::HeaderMap| {
            let (data, count) = (data.clone(), count.clone());
            async move {
                let n = count.fetch_add(1, Ordering::SeqCst) as usize;
                let total = data.len() as u64;
                let used = "This download link has already been used.";
                let text = |status: u16, body: &'static str| {
                    Response::builder()
                        .status(status)
                        .header("content-type", "text/plain")
                        .body(axum::body::Body::from(body))
                        .unwrap()
                };
                match serve {
                    Serve::RefuseEvery(k) if n > 0 && n % k == 0 => {
                        return Response::builder()
                            .status(503)
                            .header("retry-after", "1")
                            .body(axum::body::Body::empty())
                            .unwrap();
                    }
                    Serve::OnceWhole | Serve::OnceRanges if n > 0 => return text(200, used),
                    Serve::BrowsersOnce
                        if n > 0
                            && headers
                                .get("user-agent")
                                .and_then(|v| v.to_str().ok())
                                .is_some_and(|v| v.starts_with("Mozilla/")) =>
                    {
                        return text(429, "Your request does not comply with our robot policy");
                    }
                    _ => {}
                }
                let range = headers
                    .get("range")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.strip_prefix("bytes="))
                    .and_then(|v| v.split_once('-'))
                    .and_then(|(a, b)| {
                        Some((
                            a.parse::<u64>().ok()?,
                            b.parse::<u64>().unwrap_or(total - 1).min(total - 1),
                        ))
                    });
                let whole = matches!(
                    serve,
                    Serve::IgnoreRange | Serve::OnceWhole | Serve::ChunkedNoLength
                );
                let (a, b, partial) = match range {
                    Some((a, b)) if !whole && a <= b => (a, b, true),
                    _ => (0, total - 1, false),
                };
                let rate = match serve {
                    Serve::Capped(r) => r,
                    _ => 0,
                };
                let drop_after = match serve {
                    Serve::DropAfter(d) if n > 0 => Some(d),
                    _ => None,
                };
                let stall = matches!(serve, Serve::StallFirst) && n == 1;
                let step = 32 * 1024u64;
                let body = futures_util::stream::unfold(a, move |at| {
                    let data = data.clone();
                    async move {
                        if at > b {
                            return None;
                        }
                        if stall && at >= a + step {
                            std::future::pending::<()>().await;
                        }
                        if drop_after.is_some_and(|d| at >= a + d) {
                            return Some((Err(std::io::Error::other("dropped")), b + 1));
                        }
                        let next = (at + step).min(b + 1);
                        if rate > 0 {
                            tokio::time::sleep(Duration::from_secs_f64(
                                (next - at) as f64 / rate as f64,
                            ))
                            .await;
                        }
                        Some((
                            Ok::<_, std::io::Error>(bytes::Bytes::copy_from_slice(
                                &data[at as usize..next as usize],
                            )),
                            next,
                        ))
                    }
                });
                let mut builder = Response::builder()
                    .status(if partial { 206 } else { 200 })
                    .header("content-type", "application/octet-stream")
                    .header("etag", "\"r1\"");
                if partial {
                    builder = builder.header("content-range", format!("bytes {a}-{b}/{total}"));
                }
                if !matches!(serve, Serve::ChunkedNoLength) {
                    builder = builder.header("content-length", (b - a + 1).to_string());
                }
                builder.body(axum::body::Body::from_stream(body)).unwrap()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/f/file.bin")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "long random run; MULTRON_ENGINE_CASES sets how many, MULTRON_ENGINE_SEED repeats one"]
async fn random_servers_download_correctly() {
    let seed: u64 = std::env::var("MULTRON_ENGINE_SEED")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1)
        })
        | 1;
    let cases: u64 = std::env::var("MULTRON_ENGINE_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30);
    println!("engine seed {seed} (MULTRON_ENGINE_SEED={seed} repeats this run), {cases} cases");
    let mut mix = Mix(seed);
    let mut failed = Vec::new();
    for case in 0..cases {
        let size = match mix.below(4) {
            0 => 1 + mix.below(64 * 1024),
            1 => 64 * 1024 + mix.below(2 << 20),
            2 => (2 << 20) + mix.below(12 << 20),
            _ => (12 << 20) + mix.below(20 << 20),
        } as usize;
        let serve = match mix.below(10) {
            0 => Serve::Normal,
            1 => Serve::Capped((1 << 20) + mix.below(8 << 20)),
            2 => Serve::DropAfter(128 * 1024 + mix.below(2 << 20)),
            3 => Serve::StallFirst,
            4 => Serve::RefuseEvery(2 + mix.below(4) as usize),
            5 => Serve::IgnoreRange,
            6 => Serve::OnceWhole,
            7 => Serve::OnceRanges,
            8 => Serve::BrowsersOnce,
            _ => Serve::ChunkedNoLength,
        };
        let threads = 1 + mix.below(16) as u32;
        let grow = if mix.below(2) == 0 { 0 } else { threads * 2 };
        let data: Arc<Vec<u8>> = Arc::new((0..size).map(|_| (mix.next() >> 32) as u8).collect());
        let expected = {
            use sha2::Digest;
            hex::encode(sha2::Sha256::digest(data.as_slice()))
        };
        let url = behaving_server(data.clone(), serve).await;
        let what =
            format!("case {case}: {size} bytes, {serve:?}, {threads} connections, grow to {grow}");
        let client = Client::builder()
            .user_agent(crate::settings::DEFAULT_USER_AGENT)
            .read_timeout(Duration::from_secs(20))
            .build()
            .unwrap();
        let dir = std::env::temp_dir().join(format!("mdm-random-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let part = dir.join("file.part");
        let outcome = tokio::time::timeout(Duration::from_secs(180), async {
            let p = probe(&client, &url, &HeaderMap::new()).await?;
            let job = Arc::new(Job {
                client: client.clone(),
                url: url.clone(),
                headers: HeaderMap::new(),
                part: part.clone(),
                resumable: p.resumable,
                progress: Progress::new(p.total, &[], threads),
                cancel: CancellationToken::new(),
                limiters: Vec::new(),
                retries: 6,
                transform: None,
                if_range: p.validator.clone(),
                max_request: None,
                window: None,
            });
            job.progress.allow_growth(grow);
            run(job).await
        })
        .await;
        let verdict = match outcome {
            Err(_) => Some("hung for 180 s".to_string()),
            Ok(Err(e)) => Some(format!("failed: {e:#}")),
            Ok(Ok(false)) => Some("stopped without finishing".to_string()),
            Ok(Ok(true)) if sha256(&part) != expected => Some("wrong bytes".to_string()),
            Ok(Ok(true)) => None,
        };
        let _ = std::fs::remove_dir_all(&dir);
        match verdict {
            Some(v) => {
                println!("FAIL {what}: {v}");
                failed.push(format!("{what}: {v}"));
            }
            None => println!("ok   {what}"),
        }
    }
    assert!(
        failed.is_empty(),
        "seed {seed}: {} of {cases} failed:\n{}",
        failed.len(),
        failed.join("\n")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_that_turns_away_browser_connections_is_downloaded_as_the_app() {
    let data: Arc<Vec<u8>> = Arc::new((0..3_000_000u32).map(|i| (i % 253) as u8).collect());
    let url = behaving_server(data.clone(), Serve::BrowsersOnce).await;
    let client = Client::builder()
        .user_agent(crate::settings::DEFAULT_USER_AGENT)
        .build()
        .unwrap();
    let p = probe(&client, &url, &HeaderMap::new()).await.unwrap();
    assert!(p.resumable);
    drop(take_held(&url));
    let part = std::env::temp_dir().join(format!("mdm-agent-{}.part", uuid::Uuid::new_v4()));
    let job = Arc::new(Job {
        client: client.clone(),
        url: url.clone(),
        headers: HeaderMap::new(),
        part: part.clone(),
        resumable: true,
        progress: Progress::new(p.total, &[], 8),
        cancel: CancellationToken::new(),
        limiters: Vec::new(),
        retries: 2,
        transform: None,
        if_range: p.validator.clone(),
        max_request: None,
        window: None,
    });
    let progress = job.progress.clone();
    assert!(run(job).await.unwrap());
    assert_eq!(std::fs::read(&part).unwrap(), *data);
    assert!(progress.app_agent.load(Ordering::Relaxed));
    let _ = std::fs::remove_file(&part);
}

fn browser_check_server() -> String {
    let app = axum::Router::new()
        .route(
            "/files/data.zip",
            axum::routing::get(|headers: axum::http::HeaderMap| async move {
                let agent = headers
                    .get("user-agent")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if agent.starts_with("Mozilla/") {
                    (
                        [("content-type", "text/html; charset=utf-8")],
                        b"<html><title>Making sure you're not a bot!</title></html>".to_vec(),
                    )
                } else {
                    ([("content-type", "application/zip")], vec![9u8; 4000])
                }
            }),
        )
        .route(
            "/page",
            axum::routing::get(|| async {
                (
                    [("content-type", "text/html")],
                    b"<html>page</html>".to_vec(),
                )
            }),
        );
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(tokio::net::TcpListener::from_std(listener).unwrap(), app)
            .await
            .unwrap()
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn a_file_link_that_shows_browsers_a_check_page_is_probed_as_the_app() {
    let base = browser_check_server();
    let client = Client::builder()
        .user_agent(crate::settings::DEFAULT_USER_AGENT)
        .build()
        .unwrap();
    let mut headers = HeaderMap::new();
    let file = probe_with_fallback(&client, &format!("{base}/files/data.zip"), &mut headers)
        .await
        .unwrap();
    assert_eq!(file.content_type.as_deref(), Some("application/zip"));
    assert_eq!(file.total, Some(4000));
    assert_eq!(
        headers
            .get(reqwest::header::USER_AGENT)
            .and_then(|v| v.to_str().ok()),
        Some(APP_USER_AGENT)
    );
    let mut headers = HeaderMap::new();
    let page = probe_with_fallback(&client, &format!("{base}/page"), &mut headers)
        .await
        .unwrap();
    assert_eq!(page.content_type.as_deref(), Some("text/html"));
    assert!(headers.get(reqwest::header::USER_AGENT).is_none());
    assert!(names_a_file("https://h/a/party%20congress%20data.zip?x=1"));
    assert!(!names_a_file("https://h/view.php?id=3"));
    assert!(!names_a_file("https://h/download/"));
}

#[tokio::test]
async fn a_server_that_refuses_ranges_is_asked_for_the_whole_file() {
    for status in [400u16, 403, 416, 500, 501] {
        let app = axum::Router::new().route(
            "/{*path}",
            axum::routing::get(
                move |axum::extract::Path(path): axum::extract::Path<String>,
                      h: axum::http::HeaderMap| async move {
                    use axum::response::IntoResponse;
                    if path.starts_with("always") || h.contains_key("range") {
                        axum::http::StatusCode::from_u16(status)
                            .unwrap()
                            .into_response()
                    } else {
                        vec![7u8; 5000].into_response()
                    }
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = Client::new();
        let file = probe(&client, &format!("http://{addr}/a.bin"), &HeaderMap::new())
            .await
            .unwrap_or_else(|e| panic!("{status}: {e:#}"));
        assert_eq!(file.total, Some(5000), "{status}");
        assert!(!file.resumable, "{status}");
        let refused = probe(
            &client,
            &format!("http://{addr}/always.bin"),
            &HeaderMap::new(),
        )
        .await;
        assert!(refused.is_err(), "{status}");
    }
}

#[tokio::test]
async fn parts_wrapped_in_a_multipart_answer_are_not_taken_for_the_file() {
    let app =
        axum::Router::new().route(
            "/{*path}",
            axum::routing::get(
                |axum::extract::Path(path): axum::extract::Path<String>,
                 h: axum::http::HeaderMap| async move {
                    use axum::response::IntoResponse;
                    if path.starts_with("always") || h.contains_key("range") {
                        (
                            StatusCode::PARTIAL_CONTENT,
                            [("content-type", "Multipart/ByteRanges; boundary=zz")],
                            vec![1u8; 5079],
                        )
                            .into_response()
                    } else {
                        vec![7u8; 5000].into_response()
                    }
                },
            ),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = Client::new();
    let file = probe(&client, &format!("http://{addr}/a.bin"), &HeaderMap::new())
        .await
        .unwrap();
    assert_eq!((file.total, file.resumable), (Some(5000), false));
    let only_parts = probe(
        &client,
        &format!("http://{addr}/always.bin"),
        &HeaderMap::new(),
    )
    .await;
    assert!(only_parts.is_err());
}

fn one_time_link() -> (String, Arc<AtomicU32>, Vec<u8>) {
    let data: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
    let body = data.clone();
    let used = Arc::new(AtomicU32::new(0));
    let count = used.clone();
    let app = axum::Router::new().route(
        "/d/token/test.bin",
        axum::routing::get(move || {
            let body = body.clone();
            let count = count.clone();
            async move {
                if count.fetch_add(1, Ordering::SeqCst) == 0 {
                    (
                        [("content-type", "application/octet-stream")],
                        body,
                    )
                } else {
                    (
                        [("content-type", "text/plain")],
                        b"This download link has already been used. Each free-user link can be accessed only once.".to_vec(),
                    )
                }
            }
        }),
    );
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(tokio::net::TcpListener::from_std(listener).unwrap(), app)
            .await
            .unwrap()
    });
    (format!("http://{addr}/d/token/test.bin"), used, data)
}

#[tokio::test]
async fn a_link_that_works_once_is_downloaded_from_the_probe_answer() {
    let (url, used, data) = one_time_link();
    let client = Client::new();
    let first = probe(&client, &url, &HeaderMap::new()).await.unwrap();
    assert_eq!(first.total, Some(data.len() as u64));
    assert!(!first.resumable);
    let again = probe(&client, &url, &HeaderMap::new()).await.unwrap();
    assert_eq!(again.total, first.total);
    assert_eq!(used.load(Ordering::SeqCst), 1);
    let part = std::env::temp_dir().join(format!("mdm-once-{}.part", std::process::id()));
    let _ = std::fs::remove_file(&part);
    let job = Arc::new(Job {
        client: client.clone(),
        url: url.clone(),
        headers: HeaderMap::new(),
        part: part.clone(),
        resumable: false,
        progress: Progress::new(first.total, &[], 8),
        cancel: CancellationToken::new(),
        limiters: Vec::new(),
        retries: 0,
        transform: None,
        if_range: None,
        max_request: None,
        window: None,
    });
    assert!(run(job).await.unwrap());
    assert_eq!(std::fs::read(&part).unwrap(), data);
    assert_eq!(used.load(Ordering::SeqCst), 1);

    let retry = Arc::new(Job {
        client,
        url,
        headers: HeaderMap::new(),
        part: part.clone(),
        resumable: false,
        progress: Progress::new(first.total, &[], 8),
        cancel: CancellationToken::new(),
        limiters: Vec::new(),
        retries: 0,
        transform: None,
        if_range: None,
        max_request: None,
        window: None,
    });
    let err = format!("{:#}", run(retry).await.unwrap_err());
    assert!(err.contains("already been used"), "{err}");
    let _ = std::fs::remove_file(&part);
}

fn local_job(url: &str, part: PathBuf, total: u64, if_range: Option<String>) -> Arc<Job> {
    Arc::new(Job {
        client: Client::new(),
        url: url.to_string(),
        headers: HeaderMap::new(),
        part,
        resumable: true,
        progress: Progress::new(Some(total), &[], 8),
        cancel: CancellationToken::new(),
        limiters: Vec::new(),
        retries: 0,
        transform: None,
        if_range,
        max_request: None,
        window: None,
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn segmented_download_writes_every_byte_at_its_offset() {
    let data: Vec<u8> = (0..12 * 1024 * 1024u32)
        .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
        .collect();
    let expected = {
        use sha2::Digest;
        hex::encode(sha2::Sha256::digest(&data))
    };
    let total = data.len() as u64;
    let url = range_server(Arc::new(data), "\"v1\"").await;
    let p = probe(&Client::new(), &url, &HeaderMap::new())
        .await
        .unwrap();
    assert!(p.resumable);
    assert_eq!(p.total, Some(total));
    assert_eq!(p.validator.as_deref(), Some("\"v1\""));

    let dir = std::env::temp_dir().join(format!("mdm-engine-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let part = dir.join("file.bin.part");
    let job = local_job(&url, part.clone(), total, p.validator.clone());
    assert!(run(job.clone()).await.unwrap());
    assert!(job.progress.segments().len() >= 8);
    assert_eq!(sha256(&part), expected);

    let changed = local_job(&url, dir.join("changed.part"), total, Some("\"v0\"".into()));
    let err = run(changed).await.unwrap_err().to_string();
    assert!(err.contains("changed on the server"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn window_downloads_only_a_slice_of_the_remote_file() {
    let data: Vec<u8> = (0..6 * 1024 * 1024u32).map(|i| (i % 253) as u8).collect();
    let total = data.len() as u64;
    let (from, len) = (1_234_567u64, 3_000_001u64);
    let expected = data[from as usize..(from + len) as usize].to_vec();
    let url = range_server(Arc::new(data), "\"w1\"").await;
    let dir = std::env::temp_dir().join(format!("mdm-window-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let part = dir.join("slice.part");
    let job = Arc::new(Job {
        window: Some((from, total)),
        if_range: Some("\"w1\"".into()),
        ..Arc::try_unwrap(local_job(&url, part.clone(), len, None))
            .ok()
            .unwrap()
    });
    assert!(run(job.clone()).await.unwrap());
    assert!(job.progress.segments().len() > 1);
    assert_eq!(std::fs::read(&part).unwrap(), expected);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn busy_and_expired_hosts_are_recognized_end_to_end() {
    use axum::http::StatusCode as S;
    let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = hits.clone();
    let app = axum::Router::new().route(
        "/file.bin",
        axum::routing::get(move || {
            let n = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async move {
                match n {
                    0 => (
                        S::TOO_MANY_REQUESTS,
                        [("retry-after", "7".to_string())],
                        Vec::new(),
                    ),
                    1 | 2 => (S::FORBIDDEN, [("x-n", "1".to_string())], Vec::new()),
                    _ => (
                        S::OK,
                        [("content-length", "4".to_string())],
                        b"done".to_vec(),
                    ),
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let url = format!("http://{addr}/file.bin");
    let client = Client::new();

    let busy = probe(&client, &url, &HeaderMap::new()).await.unwrap_err();
    assert_eq!(
        crate::media::classify_failure(&format!("{busy:#}")),
        crate::media::Failure::Wait(7)
    );
    let expired = probe(&client, &url, &HeaderMap::new()).await.unwrap_err();
    assert_eq!(
        crate::media::classify_failure(&format!("{expired:#}")),
        crate::media::Failure::Expired
    );
    let ok = probe(&client, &url, &HeaderMap::new()).await.unwrap();
    assert_eq!(ok.total, Some(4));
}

#[test]
fn refuses_downloads_bigger_than_the_drive() {
    let part = std::env::temp_dir().join("mdm-space-check.part");
    assert!(ensure_space(&part, 1).is_ok());
    assert!(ensure_space(&part, u64::MAX / 2).is_err());
}

#[test]
fn spreads_connections_over_the_addresses_of_one_family() {
    let a = |s: &str| s.parse::<std::net::SocketAddr>().unwrap();
    let mut addrs = vec![a("1.1.1.1:0"), a("2.2.2.2:0"), a("3.3.3.3:0"), a("[::1]:0")];
    spread(&mut addrs, 1);
    assert_eq!(
        addrs,
        [a("2.2.2.2:0"), a("3.3.3.3:0"), a("1.1.1.1:0"), a("[::1]:0")]
    );
    let mut one = vec![a("1.1.1.1:0")];
    spread(&mut one, 7);
    assert_eq!(one, [a("1.1.1.1:0")]);
    spread(&mut [], 3);
}

#[tokio::test]
#[ignore = "needs network access"]
async fn engine_network_spread_resolver_connects() {
    let client = reqwest::Client::builder()
        .dns_resolver(Arc::new(SpreadResolver::default()))
        .build()
        .unwrap();
    for _ in 0..3 {
        let r = client
            .get("https://github.com/robots.txt")
            .send()
            .await
            .unwrap();
        assert!(r.status().is_success());
        println!("{:?}", r.remote_addr());
    }
}

#[test]
fn reconnects_only_a_connection_far_slower_than_the_others() {
    let mb = 1024 * 1024;
    let p = Progress::new(Some(400 * mb), &[], 4);
    let started = Instant::now() - Duration::from_secs(10);
    {
        let mut segs = p.segs.lock();
        for i in 0..4u64 {
            let start = i * 100 * mb;
            let done = if i == 3 { mb } else { 30 * mb };
            segs.push(Seg {
                start,
                end: start + 100 * mb,
                pos: start + done,
                written: start + done,
                busy: true,
                since: Some((started, start)),
            });
        }
    }
    assert!(!p.lagging(0));
    assert!(p.lagging(3));
    assert!(!p.lagging(3), "measured again after the reconnect");
}

#[test]
fn claims_and_steals() {
    let p = Progress::new(Some(64 * 1024 * 1024), &[], 4);
    p.init_segments(64 * 1024 * 1024);
    assert_eq!(p.segs.lock().len(), 4);
    for _ in 0..4 {
        assert!(p.claim(None).is_some());
    }
    let stolen = p.claim(None).unwrap();
    let segs = p.segs.lock();
    assert_eq!(segs.len(), 5);
    assert_eq!(segs[stolen].end - segs[stolen].start, 8 * 1024 * 1024);
    let covered: u64 = segs.iter().map(|s| s.end - s.start).sum();
    assert_eq!(covered, 64 * 1024 * 1024);
}

#[test]
fn slow_connections_hand_most_of_their_work_to_fast_ones() {
    let now = Instant::now();
    let started = now - Duration::from_secs(2);
    let seg = |start: u64, pos: u64, end: u64| Seg {
        start,
        end,
        pos,
        written: pos,
        busy: true,
        since: Some((started, start)),
    };
    let mb = 1024 * 1024;
    let segs = [
        seg(0, 4 * mb, 8 * mb),
        seg(8 * mb, 8 * mb + mb / 8, 16 * mb),
    ];
    let (victim, at) = split_plan(&segs, now, Some(4.0 * mb as f64)).unwrap();
    assert_eq!(victim, 1);
    let kept = at - segs[1].pos;
    assert!(kept < mb / 4, "slow connection kept {kept} bytes");

    let segs = [seg(0, 6 * mb, 8 * mb)];
    let (_, at) = split_plan(&segs, now, Some(64.0 * 1024.0)).unwrap();
    assert!(at - segs[0].pos > 2 * mb * 9 / 10);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stalled_connection_does_not_hold_up_the_download() {
    let took = paced_download(4 << 20, |n| {
        if n == 2 {
            Pace::StallAfter(64 << 10)
        } else {
            Pace::Rate(0)
        }
    })
    .await;
    assert!(took < Duration::from_secs(30), "took {took:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn caps_each_request_and_continues_on_the_same_connection() {
    let data: Vec<u8> = (0..6 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
    let expected = {
        use sha2::Digest;
        hex::encode(sha2::Sha256::digest(&data))
    };
    let total = data.len() as u64;
    let url = range_server(Arc::new(data), "\"v1\"").await;
    let dir = std::env::temp_dir().join(format!("mdm-cap-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let part = dir.join("file.bin.part");
    let mut job = local_job(&url, part.clone(), total, None);
    Arc::get_mut(&mut job).unwrap().max_request = Some(512 * 1024);
    assert!(run(job).await.unwrap());
    assert_eq!(sha256(&part), expected);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn small_files_get_one_segment() {
    let p = Progress::new(Some(1000), &[], 8);
    p.init_segments(1000);
    assert_eq!(p.segs.lock().len(), 1);
    assert!(p.claim(None).is_some());
    assert!(p.claim(None).is_none());
}

#[test]
fn adds_connections_only_while_the_download_gets_faster() {
    let mb = 1024 * 1024;
    let job = local_job(
        "http://127.0.0.1:9/x",
        PathBuf::from("x.part"),
        400 * mb,
        None,
    );
    let p = &job.progress;
    p.set_target(4);
    p.allow_growth(16);
    let mut g = Grower::new(0);
    let window = |g: &mut Grower, bytes: u64| {
        let running = p.target.load(Ordering::Relaxed);
        if g.settle.is_some() {
            g.settle = Some(Instant::now() - Duration::from_millis(1));
            g.tick(&job, running, 0);
        }
        g.at -= GROW_WINDOW;
        p.received.fetch_add(bytes, Ordering::Relaxed);
        g.tick(&job, running, 0);
        p.target.load(Ordering::Relaxed)
    };
    assert_eq!(
        window(&mut g, 12 * mb),
        4,
        "waits while the connections start"
    );
    assert_eq!(window(&mut g, 12 * mb), 8, "doubles while there are few");
    assert_eq!(
        window(&mut g, 24 * mb),
        16,
        "8 connections were twice as fast, so try 16"
    );
    assert_eq!(
        window(&mut g, 30 * mb),
        8,
        "16 were not fast enough, so back to 8"
    );
    assert_eq!(window(&mut g, 60 * mb), 8, "and it rests for a while");
    for (from, to) in [(30, 8), (30, 8)] {
        g.rest = None;
        assert_eq!(window(&mut g, 24 * mb), 16, "then it tries once more");
        assert_eq!(window(&mut g, from * mb), to, "still no faster");
    }
    g.rest = None;
    assert_eq!(window(&mut g, 60 * mb), 8, "and it stops trying");

    p.set_target(4);
    p.allow_growth(16);
    let mut g = Grower::new(p.received.load(Ordering::Relaxed));
    window(&mut g, 12 * mb);
    assert_eq!(window(&mut g, 12 * mb), 8);
    p.set_target(3);
    assert_eq!(
        window(&mut g, 40 * mb),
        3,
        "a change by hand ends the growth"
    );
}

#[test]
fn big_files_start_with_more_connections() {
    let mb = 1024 * 1024;
    let min = 32 * mb;
    assert_eq!(fast_start(8, Some(200 * mb), min), FAST_START);
    assert_eq!(fast_start(8, Some(32 * mb), min), FAST_START);
    assert_eq!(fast_start(8, Some(31 * mb), min), 8);
    assert_eq!(fast_start(8, Some(31 * mb), 10 * mb), FAST_START);
    assert_eq!(fast_start(8, None, min), 8);
    assert_eq!(fast_start(1, Some(200 * mb), min), 1);
    assert_eq!(fast_start(32, Some(200 * mb), min), 32);
    assert_eq!(fast_start(100, Some(200 * mb), min), 100);
}

#[test]
fn a_silent_download_halves_its_connections_down_to_the_default() {
    let p = Progress::new(Some(1 << 30), &[], 100);
    p.allow_growth(100);
    assert_eq!(p.ease_off(100), Some(50));
    assert_eq!(p.ceiling.load(Ordering::Relaxed), 0, "growth stops");
    assert_eq!(p.ease_off(50), Some(25));
    assert_eq!(p.ease_off(25), Some(12));
    assert_eq!(p.ease_off(12), Some(QUIET_FLOOR));
    assert_eq!(p.ease_off(QUIET_FLOOR), None);
    let few = Progress::new(Some(1 << 30), &[], 4);
    assert_eq!(
        few.ease_off(4),
        None,
        "a download with few connections keeps them"
    );
}

#[test]
fn grows_in_big_steps_first_and_asks_for_a_fair_gain() {
    assert_eq!(grow_step(1), 2);
    assert_eq!(grow_step(8), 8);
    assert_eq!(grow_step(16), 16);
    assert_eq!(grow_step(32), 16);
    assert_eq!(grow_step(40), 20);
    assert!((grow_needed(8, 16) - 1.5).abs() < 1e-9);
    assert!((grow_needed(32, 48) - 1.25).abs() < 1e-9);
    assert!((grow_needed(60, 64) - GROW_MIN_GAIN).abs() < 1e-9);
}

#[test]
fn a_full_drive_is_named_in_plain_words() {
    let full = DiskError(std::io::Error::from(std::io::ErrorKind::StorageFull));
    assert!(full.to_string().contains("drive is full"));
    let other = DiskError(std::io::Error::other("locked"));
    assert!(other.to_string().contains("could not write the file"));
    let any: anyhow::Error = full.into();
    assert!(any.is::<DiskError>());
}

#[test]
fn a_refused_connection_lowers_the_count_while_others_work() {
    let p = Progress::new(Some(64 * 1024 * 1024), &[], 6);
    p.init_segments(64 * 1024 * 1024);
    p.allow_growth(12);
    assert!(!p.give_way(), "nothing else is downloading");
    for _ in 0..3 {
        p.claim(None);
    }
    assert!(p.give_way());
    assert_eq!(p.target.load(Ordering::Relaxed), 5);
    assert_eq!(p.ceiling.load(Ordering::Relaxed), 0);
    p.target.store(3, Ordering::Relaxed);
    assert!(!p.give_way(), "the refused one tries again later");
    assert_eq!(
        p.target.load(Ordering::Relaxed),
        3,
        "never below the working ones"
    );
    p.target.store(5, Ordering::Relaxed);
    for _ in 0..4 {
        p.started_working();
    }
    p.stopped_working();
    assert!(p.give_way());
    assert_eq!(
        p.target.load(Ordering::Relaxed),
        4,
        "never below what already worked side by side"
    );
    assert!(!p.give_way());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_site_that_allows_fewer_connections_is_not_hammered() {
    let data: Vec<u8> = (0..4 * 1024 * 1024u32).map(|i| (i % 253) as u8).collect();
    let expected = {
        use sha2::Digest;
        hex::encode(sha2::Sha256::digest(&data))
    };
    let total = data.len() as u64;
    let url = paced_server(Arc::new(data), |n| {
        if (2..=4).contains(&n) {
            Pace::Refuse
        } else {
            Pace::Rate(2 << 20)
        }
    })
    .await;
    probe(&Client::new(), &url, &HeaderMap::new())
        .await
        .unwrap();
    let dir = std::env::temp_dir().join(format!("mdm-refuse-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let part = dir.join("file.bin.part");
    let mut job = local_job(&url, part.clone(), total, None);
    Arc::get_mut(&mut job).unwrap().retries = 6;
    let progress = job.progress.clone();
    progress.set_target(4);
    let started = Instant::now();
    assert!(run(job).await.unwrap());
    assert_eq!(sha256(&part), expected);
    let target = progress.target.load(Ordering::Relaxed);
    assert!((1..=2).contains(&target), "{target}");
    assert!(
        started.elapsed() < Duration::from_secs(12),
        "{:?}",
        started.elapsed()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_that_ignores_ranges_after_the_probe_is_downloaded_in_one_go() {
    let data: Vec<u8> = (0..3 * 1024 * 1024u32).map(|i| (i % 241) as u8).collect();
    let expected = {
        use sha2::Digest;
        hex::encode(sha2::Sha256::digest(&data))
    };
    let total = data.len() as u64;
    let url = paced_server(Arc::new(data), |_| Pace::IgnoreRange).await;
    let dir = std::env::temp_dir().join(format!("mdm-norange-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let part = dir.join("file.bin.part");
    let mut job = local_job(&url, part.clone(), total, None);
    {
        let j = Arc::get_mut(&mut job).unwrap();
        j.retries = 6;
        j.if_range = Some("\"v1\"".into());
    }
    job.progress.set_target(8);
    let started = Instant::now();
    let done = tokio::time::timeout(Duration::from_secs(20), run(job)).await;
    assert!(done.expect("the download hung").unwrap());
    assert_eq!(sha256(&part), expected);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

async fn choking_server(data: Arc<Vec<u8>>, limit: usize) -> String {
    use axum::http::{HeaderMap as H, StatusCode as S};
    use axum::response::IntoResponse;
    use std::sync::atomic::AtomicUsize;
    struct Open(Arc<AtomicUsize>);
    impl Drop for Open {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }
    let open = Arc::new(AtomicUsize::new(0));
    let clock = Instant::now();
    let choked_until = Arc::new(AtomicU64::new(0));
    let app = axum::Router::new().route(
        "/file.bin",
        axum::routing::get(move |headers: H| {
            let data = data.clone();
            let open = open.clone();
            let choked_until = choked_until.clone();
            async move {
                let total = data.len() as u64;
                let (a, b) = headers
                    .get("range")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.strip_prefix("bytes="))
                    .and_then(|v| v.split_once('-'))
                    .and_then(|(a, b)| {
                        Some((
                            a.parse::<u64>().ok()?,
                            b.parse::<u64>().unwrap_or(total - 1).min(total - 1),
                        ))
                    })
                    .unwrap_or((0, total - 1));
                open.fetch_add(1, Ordering::SeqCst);
                let guard = Arc::new(Open(open.clone()));
                loop {
                    let now = clock.elapsed().as_millis() as u64;
                    if open.load(Ordering::SeqCst) > limit {
                        choked_until.fetch_max(now + 4000, Ordering::SeqCst);
                    } else if now >= choked_until.load(Ordering::SeqCst) {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                const STEP: u64 = 16 * 1024;
                let body = futures_util::stream::unfold(a, move |at| {
                    let data = data.clone();
                    let open = open.clone();
                    let choked_until = choked_until.clone();
                    let _guard = guard.clone();
                    async move {
                        if at > b {
                            return None;
                        }
                        loop {
                            let now = clock.elapsed().as_millis() as u64;
                            if open.load(Ordering::SeqCst) > limit {
                                choked_until.fetch_max(now + 4000, Ordering::SeqCst);
                            } else if now >= choked_until.load(Ordering::SeqCst) {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(50)).await;
                        }
                        tokio::time::sleep(Duration::from_millis(2)).await;
                        let next = (at + STEP).min(b + 1);
                        let chunk =
                            bytes::Bytes::copy_from_slice(&data[at as usize..next as usize]);
                        Some((Ok::<_, std::io::Error>(chunk), next))
                    }
                });
                (
                    S::PARTIAL_CONTENT,
                    [
                        ("content-range", format!("bytes {a}-{b}/{total}")),
                        ("content-length", (b + 1 - a).to_string()),
                    ],
                    axum::body::Body::from_stream(body),
                )
                    .into_response()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/file.bin")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_that_chokes_on_too_many_connections_gets_fewer() {
    let data: Vec<u8> = (0..16 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
    let expected = {
        use sha2::Digest;
        hex::encode(sha2::Sha256::digest(&data))
    };
    let total = data.len() as u64;
    let url = choking_server(Arc::new(data), 16).await;
    let dir = std::env::temp_dir().join(format!("mdm-choke-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let part = dir.join("file.bin.part");
    let mut job = local_job(&url, part.clone(), total, None);
    Arc::get_mut(&mut job).unwrap().retries = 6;
    let progress = job.progress.clone();
    progress.set_target(40);
    let started = Instant::now();
    let done = tokio::time::timeout(Duration::from_secs(60), run(job)).await;
    assert!(done.expect("the download hung").unwrap());
    assert_eq!(sha256(&part), expected);
    let target = progress.target.load(Ordering::Relaxed);
    assert!((QUIET_FLOOR..=16).contains(&target), "{target}");
    assert!(
        started.elapsed() < Duration::from_secs(40),
        "{:?}",
        started.elapsed()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[derive(Clone, Copy)]
enum Pace {
    Rate(u64),
    StallAfter(u64),
    DropAfter(u64),
    Refuse,
    IgnoreRange,
}

struct InFlight(Arc<std::sync::atomic::AtomicUsize>);

impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

async fn paced_server(data: Arc<Vec<u8>>, pace: fn(usize) -> Pace) -> String {
    paced_server_limited(
        data,
        pace,
        usize::MAX,
        Arc::new(std::sync::atomic::AtomicUsize::new(0)),
    )
    .await
}

async fn paced_server_limited(
    data: Arc<Vec<u8>>,
    pace: fn(usize) -> Pace,
    limit: usize,
    refused: Arc<std::sync::atomic::AtomicUsize>,
) -> String {
    use axum::http::{HeaderMap as H, StatusCode as S};
    use axum::response::IntoResponse;
    use std::sync::atomic::AtomicUsize;
    let requests = Arc::new(AtomicUsize::new(0));
    let open = Arc::new(AtomicUsize::new(0));
    let app = axum::Router::new().route(
        "/file.bin",
        axum::routing::get(move |headers: H| {
            let data = data.clone();
            let n = requests.fetch_add(1, Ordering::SeqCst);
            let open = open.clone();
            let refused = refused.clone();
            async move {
                if open.fetch_add(1, Ordering::SeqCst) >= limit {
                    open.fetch_sub(1, Ordering::SeqCst);
                    refused.fetch_add(1, Ordering::SeqCst);
                    return (S::SERVICE_UNAVAILABLE, [("retry-after", "1")]).into_response();
                }
                let slot = Arc::new(InFlight(open.clone()));
                let total = data.len() as u64;
                let (a, b) = headers
                    .get("range")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.strip_prefix("bytes="))
                    .and_then(|v| v.split_once('-'))
                    .and_then(|(a, b)| {
                        Some((
                            a.parse::<u64>().ok()?,
                            b.parse::<u64>().unwrap_or(total - 1).min(total - 1),
                        ))
                    })
                    .unwrap_or((0, total - 1));
                let pace = match pace(n) {
                    Pace::Rate(r) => Pace::Rate(r),
                    _ if n == 0 => Pace::Rate(0),
                    p => p,
                };
                if matches!(pace, Pace::Refuse) {
                    return (S::SERVICE_UNAVAILABLE, [("retry-after", "1")]).into_response();
                }
                if matches!(pace, Pace::IgnoreRange) {
                    return (
                        S::OK,
                        [
                            ("etag", "\"v1\"".to_string()),
                            ("content-length", total.to_string()),
                        ],
                        data.to_vec(),
                    )
                        .into_response();
                }
                const STEP: u64 = 16 * 1024;
                let began = tokio::time::Instant::now();
                let body = futures_util::stream::unfold(a, move |at| {
                    let data = data.clone();
                    let _slot = slot.clone();
                    async move {
                        if at > b {
                            return None;
                        }
                        let next = (at + STEP).min(b + 1);
                        match pace {
                            Pace::Rate(0) => {}
                            Pace::Rate(r) => {
                                tokio::time::sleep_until(
                                    began + Duration::from_secs_f64((next - a) as f64 / r as f64),
                                )
                                .await
                            }
                            Pace::StallAfter(n) if at >= a + n => {
                                std::future::pending::<()>().await
                            }
                            Pace::DropAfter(n) if at >= a + n => {
                                return Some((Err(std::io::Error::other("dropped")), b + 1));
                            }
                            Pace::StallAfter(_)
                            | Pace::DropAfter(_)
                            | Pace::Refuse
                            | Pace::IgnoreRange => {}
                        }
                        let chunk =
                            bytes::Bytes::copy_from_slice(&data[at as usize..next as usize]);
                        Some((Ok::<_, std::io::Error>(chunk), next))
                    }
                });
                (
                    S::PARTIAL_CONTENT,
                    [
                        ("content-range", format!("bytes {a}-{b}/{total}")),
                        ("content-length", (b + 1 - a).to_string()),
                    ],
                    axum::body::Body::from_stream(body),
                )
                    .into_response()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/file.bin")
}

async fn paced_download(total: usize, pace: fn(usize) -> Pace) -> Duration {
    paced_download_with(total, pace, 8, 0).await.0
}

async fn paced_download_with(
    total: usize,
    pace: fn(usize) -> Pace,
    threads: u32,
    grow_to: u32,
) -> (Duration, u32) {
    let (took, reached, _) =
        paced_download_limited(total, pace, threads, grow_to, usize::MAX).await;
    (took, reached)
}

async fn paced_download_limited(
    total: usize,
    pace: fn(usize) -> Pace,
    threads: u32,
    grow_to: u32,
    limit: usize,
) -> (Duration, u32, usize) {
    let refused = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let data: Vec<u8> = (0..total as u32)
        .map(|i| (i.wrapping_mul(2654435761) >> 11) as u8)
        .collect();
    let expected = {
        use sha2::Digest;
        hex::encode(sha2::Sha256::digest(&data))
    };
    let url = paced_server_limited(Arc::new(data), pace, limit, refused.clone()).await;
    let client = Client::builder()
        .http1_only()
        .read_timeout(Duration::from_secs(30))
        .build()
        .unwrap();
    let p = probe(&client, &url, &HeaderMap::new()).await.unwrap();
    let dir = std::env::temp_dir().join(format!("mdm-paced-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let part = dir.join("file.bin.part");
    let mut job = local_job(&url, part.clone(), p.total.unwrap(), None);
    Arc::get_mut(&mut job).unwrap().client = client;
    Arc::get_mut(&mut job).unwrap().retries = 4;
    let progress = job.progress.clone();
    progress.set_target(threads);
    progress.allow_growth(grow_to);
    let started = std::time::Instant::now();
    let watch = std::env::var_os("MDM_BENCH_TRACE").map(|_| {
        let p = progress.clone();
        let r = refused.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                let busy = p.segs.lock().iter().filter(|s| s.busy).count();
                println!(
                    "  {:>3.0} s: target {}, busy {busy}, proven {}, ceiling {}, refused {}, {} MB",
                    started.elapsed().as_secs_f64(),
                    p.target.load(Ordering::Relaxed),
                    p.proven.load(Ordering::Relaxed),
                    p.ceiling.load(Ordering::Relaxed),
                    r.load(Ordering::SeqCst),
                    p.downloaded() >> 20
                );
            }
        })
    });
    assert!(run(job).await.unwrap());
    let took = started.elapsed();
    if let Some(w) = watch {
        w.abort();
    }
    assert_eq!(sha256(&part), expected);
    let _ = std::fs::remove_dir_all(&dir);
    (
        took,
        progress.target.load(Ordering::Relaxed),
        refused.load(Ordering::SeqCst),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "timing benchmark"]
async fn bench_readme_table() {
    let capped = |_| Pace::Rate(2 << 20);
    let defaults = crate::settings::Settings::default();
    let first = |size: usize| {
        fast_start(
            defaults.threads,
            Some(size as u64),
            defaults.fast_start_min_mb as u64 * 1024 * 1024,
        )
    };
    let (a, a_conn, _) =
        paced_download_limited(200 << 20, capped, first(200 << 20), GROW_CAP, usize::MAX).await;
    println!(
        "README 200 MB file: {:.1} s, ended with {a_conn} connections",
        a.as_secs_f64()
    );
    let third = |n| Pace::Rate(if n % 3 == 2 { 200 << 10 } else { 2 << 20 });
    let (b, _, _) =
        paced_download_limited(200 << 20, third, first(200 << 20), GROW_CAP, usize::MAX).await;
    println!(
        "README 200 MB, every third connection 10x slower: {:.1} s",
        b.as_secs_f64()
    );
    let (c, c_conn, refused) =
        paced_download_limited(200 << 20, capped, first(200 << 20), GROW_CAP, 4).await;
    println!(
        "README 200 MB, the server allows only 4 connections: {:.1} s, {refused} requests refused, ended with {c_conn} connections",
        c.as_secs_f64()
    );
    let (m, m_conn, _) = paced_download_limited(1 << 30, capped, 100, 0, usize::MAX).await;
    println!(
        "README 1 GB file, 100 connections: {:.1} s ({m_conn})",
        m.as_secs_f64()
    );
    assert!(a < Duration::from_secs(50));
    assert!(c >= Duration::from_secs(20));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "timing benchmark"]
async fn bench_four_connection_server() {
    let capped = |_| Pace::Rate(2 << 20);
    let (c, c_conn, refused) = paced_download_limited(100 << 20, capped, 8, GROW_CAP, 4).await;
    println!(
        "100 MB, the server allows only 4 connections: {:.1} s, {refused} refused, ended with {c_conn}",
        c.as_secs_f64()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_server_that_allows_few_connections_is_not_hammered() {
    for limit in [2u32, 3, 4] {
        let capped = |_| Pace::Rate(4 << 20);
        let (_, kept, refused) =
            paced_download_limited(24 << 20, capped, 8, 16, limit as usize).await;
        println!(
            "24 MB from a server that allows {limit} connections: {refused} requests refused, {kept} connections kept"
        );
        assert!(refused <= 24, "{refused} requests were refused");
        assert_eq!(kept, limit, "every connection the server allows is used");
    }
}

#[test]
fn connections_that_stream_at_the_same_time_are_proven() {
    let p = Progress::new(Some(64 * 1024 * 1024), &[], 8);
    p.init_segments(64 * 1024 * 1024);
    let a = p.streaming();
    let b = p.streaming();
    drop(a);
    assert_eq!(p.proven.load(Ordering::Relaxed), 2);
    assert_eq!(p.streaming.load(Ordering::Relaxed), 1);
    drop(b);
    p.claim(None);
    while p.give_way() {}
    assert_eq!(
        p.target.load(Ordering::Relaxed),
        2,
        "never below what streamed together"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_line_that_keeps_dropping_still_finishes() {
    let (took, _) = paced_download_with(16 << 20, |_| Pace::DropAfter(300 << 10), 8, 0).await;
    println!("16 MB with every connection dropped after 300 KB: {took:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs MDM_BENCH_URL, a server to measure against"]
async fn bench_external_server() {
    let url = std::env::var("MDM_BENCH_URL").expect("MDM_BENCH_URL");
    let threads: u32 = std::env::var("MDM_BENCH_THREADS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8);
    let grow: u32 = std::env::var("MDM_BENCH_GROW")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(GROW_CAP);
    let client = Client::builder()
        .http1_only()
        .read_timeout(Duration::from_secs(30))
        .build()
        .unwrap();
    let started = std::time::Instant::now();
    let p = probe(&client, &url, &HeaderMap::new()).await.unwrap();
    let dir = std::env::temp_dir().join(format!("mdm-bench-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut job = local_job(&url, dir.join("file.part"), p.total.unwrap(), None);
    Arc::get_mut(&mut job).unwrap().client = client;
    let progress = job.progress.clone();
    progress.set_target(threads);
    progress.allow_growth(grow);
    assert!(run(job).await.unwrap());
    println!(
        "{url}: {:?}, ended with {} connections",
        started.elapsed(),
        progress.target.load(Ordering::Relaxed)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "timing benchmark"]
async fn bench_like_the_readme_comparison() {
    let capped = |_| Pace::Rate(2 << 20);
    let (fixed, _) = paced_download_with(200 << 20, capped, 8, 0).await;
    println!("200 MB, 2 MB/s per connection, 8 connections: {fixed:?}");
    let (grown, reached) = paced_download_with(200 << 20, capped, 8, GROW_CAP).await;
    println!("200 MB, starting with 8 and adding while it helps: {grown:?}, ended with {reached}");
    assert!(grown < fixed);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "timing benchmark"]
async fn bench_growing_connections() {
    let capped = |_| Pace::Rate(512 << 10);
    let (fixed, _) = paced_download_with(48 << 20, capped, 4, 0).await;
    println!("4 connections, each capped by the site: {fixed:?}");
    let (grown, reached) = paced_download_with(48 << 20, capped, 4, 8).await;
    println!("starting with 4 and adding while it helps: {grown:?}, ended with {reached}");
    assert!(reached > 4);
    assert!(grown < fixed);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "timing benchmark"]
async fn bench_paced_connections() {
    let slow = paced_download(16 << 20, |n| {
        Pace::Rate(if n % 4 == 1 { 64 << 10 } else { 2 << 20 })
    })
    .await;
    println!("one slow connection in four: {slow:?}");
    let stalled = paced_download(16 << 20, |n| {
        if n == 2 {
            Pace::StallAfter(64 << 10)
        } else {
            Pace::Rate(2 << 20)
        }
    })
    .await;
    println!("one stalled connection: {stalled:?}");
    let even = paced_download(16 << 20, |_| Pace::Rate(2 << 20)).await;
    println!("even connections: {even:?}");
}

fn sha256(path: &std::path::Path) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(std::fs::read(path).unwrap()))
}

fn sha256_streamed(path: &std::path::Path) -> String {
    use sha2::Digest;
    use std::io::Read;
    let mut file = std::fs::File::open(path).unwrap();
    let mut hasher = sha2::Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf).unwrap();
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    hex::encode(hasher.finalize())
}

async fn download_site(client: &Client, url: &str, dir: &std::path::Path) -> serde_json::Value {
    let started = std::time::Instant::now();
    let mut headers = HeaderMap::new();
    let probe = match probe_with_fallback(client, url, &mut headers).await {
        Ok(p) => p,
        Err(e) => {
            return serde_json::json!({ "url": url, "ok": false, "stage": "probe", "error": format!("{e:#}") })
        }
    };
    let threads = if probe.resumable && probe.total.is_some() {
        8
    } else {
        1
    };
    let part = dir.join(format!("{}.part", uuid::Uuid::new_v4()));
    let job = Arc::new(Job {
        client: client.clone(),
        url: probe.final_url.clone(),
        headers,
        part: part.clone(),
        resumable: probe.resumable && probe.total.is_some(),
        progress: Progress::new(probe.total, &[], threads),
        cancel: CancellationToken::new(),
        limiters: Vec::new(),
        retries: 4,
        transform: None,
        if_range: probe.validator.clone(),
        max_request: None,
        window: None,
    });
    let outcome = tokio::time::timeout(Duration::from_secs(300), run(job)).await;
    let report = match outcome {
        Err(_) => {
            serde_json::json!({ "url": url, "ok": false, "stage": "download", "error": "did not finish in 300 seconds" })
        }
        Ok(Err(e)) => {
            serde_json::json!({ "url": url, "ok": false, "stage": "download", "error": format!("{e:#}") })
        }
        Ok(Ok(false)) => {
            serde_json::json!({ "url": url, "ok": false, "stage": "download", "error": "the download stopped before the end" })
        }
        Ok(Ok(true)) => {
            let size = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            let complete = probe.total.is_none_or(|t| t == size);
            serde_json::json!({
                "url": url,
                "ok": complete,
                "stage": "download",
                "error": if complete { serde_json::Value::Null } else { format!("{size} bytes written, the server reported {:?}", probe.total).into() },
                "size": size,
                "reported": probe.total,
                "sha256": sha256_streamed(&part),
                "connections": threads,
                "resumable": probe.resumable,
                "final_url": probe.final_url,
                "seconds": started.elapsed().as_secs_f64(),
            })
        }
    };
    let _ = std::fs::remove_file(&part);
    report
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "needs MULTRON_SITES, a list of addresses from scripts/site-check.mjs"]
async fn download_from_discovered_sites() {
    let list = std::env::var("MULTRON_SITES").expect("MULTRON_SITES");
    let out = std::env::var("MULTRON_SITES_REPORT").expect("MULTRON_SITES_REPORT");
    let client = reqwest::Client::builder()
        .http1_only()
        .user_agent(crate::settings::DEFAULT_USER_AGENT)
        .tcp_nodelay(true)
        .pool_max_idle_per_host(64)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
        .unwrap();
    let dir = std::env::temp_dir().join(format!("multron-sites-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut lines = Vec::new();
    for url in std::fs::read_to_string(&list)
        .unwrap()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
    {
        let report = download_site(&client, url, &dir).await;
        println!("{report}");
        lines.push(report.to_string());
    }
    std::fs::write(&out, lines.join("\n") + "\n").unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "needs network access"]
async fn engine_network_segmented_matches_single() {
    let url = std::env::var("MULTRON_TEST_URL")
        .unwrap_or_else(|_| "https://nbg1-speed.hetzner.com/100MB.bin".into());
    let client = reqwest::Client::builder()
        .http1_only()
        .user_agent(crate::settings::DEFAULT_USER_AGENT)
        .tcp_nodelay(true)
        .pool_max_idle_per_host(64)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
        .unwrap();
    let mut headers = HeaderMap::new();
    let probe = probe_with_fallback(&client, &url, &mut headers)
        .await
        .unwrap();
    println!("probe: {probe:?}");
    let total = probe.total.expect("server must report a size");
    assert!(probe.resumable, "server must support ranges");

    let dir = std::env::temp_dir().join(format!("multron-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut results = Vec::new();
    for (threads, resumable) in [(8u32, true), (1u32, false)] {
        let part = dir.join(format!("t{threads}.part"));
        let progress = Progress::new(Some(total), &[], threads);
        let job = Arc::new(Job {
            client: client.clone(),
            url: probe.final_url.clone(),
            headers: headers.clone(),
            part: part.clone(),
            resumable,
            progress: progress.clone(),
            cancel: CancellationToken::new(),
            limiters: Vec::new(),
            retries: 4,
            transform: None,
            if_range: probe.validator.clone(),
            max_request: None,
            window: None,
        });
        let started = std::time::Instant::now();
        assert!(run(job).await.unwrap(), "download did not complete");
        let secs = started.elapsed().as_secs_f64();
        let len = std::fs::metadata(&part).unwrap().len();
        assert_eq!(len, total);
        println!(
            "{threads} connection(s): {:.1} MB in {secs:.2}s = {:.2} MB/s",
            total as f64 / 1048576.0,
            total as f64 / 1048576.0 / secs
        );
        results.push(sha256(&part));
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        results[0], results[1],
        "segmented and single downloads differ"
    );
    println!("sha256 {}", results[0]);
}

#[tokio::test]
async fn a_file_the_server_always_cuts_short_is_not_fetched_forever() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/file.bin", listener.local_addr().unwrap());
    let asked = Arc::new(AtomicU32::new(0));
    let count = asked.clone();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            count.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf).await;
                let _ = s
                    .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 50000\r\n\r\n")
                    .await;
                let _ = s.write_all(&[7u8; 30000]).await;
                let _ = s.shutdown().await;
            });
        }
    });
    let part = std::env::temp_dir().join(format!("mdm-short-{}.part", uuid::Uuid::new_v4()));
    let job = Arc::new(Job {
        client: Client::new(),
        url,
        headers: HeaderMap::new(),
        part: part.clone(),
        resumable: false,
        progress: Progress::new(Some(50000), &[], 1),
        cancel: CancellationToken::new(),
        limiters: Vec::new(),
        retries: 20,
        transform: None,
        if_range: None,
        max_request: None,
        window: None,
    });
    let e = run(job).await.unwrap_err();
    assert!(e.is::<AlwaysCutShort>(), "{e:#}");
    assert!(asked.load(Ordering::SeqCst) <= 4);
    let _ = std::fs::remove_file(&part);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_sends_the_wrong_part_is_asked_for_the_whole_file() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let data = Arc::new((0..3_000_000u32).map(|i| (i / 7) as u8).collect::<Vec<_>>());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/file.bin", listener.local_addr().unwrap());
    let body = data.clone();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let body = body.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_lowercase();
                let asked = head
                    .lines()
                    .find_map(|l| l.strip_prefix("range: bytes="))
                    .and_then(|r| r.split('-').next()?.trim().parse::<usize>().ok());
                let (top, from) = match asked {
                    Some(at) => {
                        let from = at.saturating_sub(1);
                        let last = body.len() - 1;
                        (
                            format!(
                                "206 Partial Content\r\ncontent-range: bytes {from}-{last}/{}",
                                body.len()
                            ),
                            from,
                        )
                    }
                    None => ("200 OK".to_string(), 0),
                };
                let top = format!(
                    "HTTP/1.1 {top}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len() - from
                );
                let _ = s.write_all(top.as_bytes()).await;
                let _ = s.write_all(&body[from..]).await;
                let _ = s.shutdown().await;
            });
        }
    });
    let part = std::env::temp_dir().join(format!("mdm-shift-{}.part", uuid::Uuid::new_v4()));
    let job = Arc::new(Job {
        client: Client::new(),
        url,
        headers: HeaderMap::new(),
        part: part.clone(),
        resumable: true,
        progress: Progress::new(Some(data.len() as u64), &[], 4),
        cancel: CancellationToken::new(),
        limiters: Vec::new(),
        retries: 8,
        transform: None,
        if_range: None,
        max_request: None,
        window: None,
    });
    let started = Instant::now();
    assert!(run(job).await.unwrap());
    assert!(started.elapsed() < Duration::from_secs(15));
    assert!(std::fs::read(&part).unwrap() == *data);
    let _ = std::fs::remove_file(&part);
}
