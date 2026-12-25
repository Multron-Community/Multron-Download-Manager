use super::*;
use axum::http::{HeaderMap as Headers, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use serde_json::json;

fn piece(size: usize, headers: &Headers) -> axum::response::Response {
    if headers.get("x-pass").is_none_or(|v| v != "yes") {
        return StatusCode::FORBIDDEN.into_response();
    }
    match headers.get("range") {
        Some(_) => (
            StatusCode::PARTIAL_CONTENT,
            [("content-range", format!("bytes 0-0/{size}"))],
            "x",
        )
            .into_response(),
        None => vec![0u8; size].into_response(),
    }
}

async fn site() -> String {
    let playlist =
        "#EXTM3U\n#EXTINF:4.0,\na.ts\n#EXTINF:4.0,\nb.ts\n#EXTINF:2.0,\na.ts\n#EXT-X-ENDLIST\n";
    let app = Router::new()
        .route("/v.mp4", get(|h: Headers| async move { piece(5000, &h) }))
        .route("/a.ts", get(|h: Headers| async move { piece(600, &h) }))
        .route("/b.ts", get(|h: Headers| async move { piece(400, &h) }))
        .route("/v.m3u8", get(move || async move { playlist }))
        .route("/whole.mp4", get(|| async { vec![1u8; 777] }))
        .route(
            "/error.mp4",
            get(|| async { ([("content-type", "text/html")], "<p>sign in</p>") }),
        )
        .route(
            "/slow.mp4",
            get(|| async {
                tokio::time::sleep(Duration::from_secs(60)).await;
                "late"
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{address}")
}

fn format(url: String, protocol: &str) -> Value {
    json!({ "url": url, "protocol": protocol, "http_headers": { "X-Pass": "yes" } })
}

#[tokio::test]
async fn asks_the_server_for_sizes_the_site_does_not_tell() {
    let base = site().await;
    let mut info = json!({ "formats": [
        format(format!("{base}/v.mp4"), "https"),
        format(format!("{base}/whole.mp4"), "http"),
        format(format!("{base}/v.m3u8"), "m3u8_native"),
        format(format!("{base}/error.mp4"), "https"),
        format(format!("{base}/none.mp4"), "https"),
        format(format!("{base}/v.mp4"), "mhtml"),
        { "url": format!("{base}/v.mp4"), "protocol": "https", "filesize": 9 },
        { "url": "not a link", "protocol": "https" }
    ] });
    fill_sizes(&reqwest::Client::new(), &base, &mut info).await;
    let size = |i: usize, k: &str| info["formats"][i].get(k).and_then(Value::as_u64);
    assert_eq!(size(0, "filesize"), Some(5000));
    assert_eq!(size(1, "filesize"), Some(777));
    assert_eq!(size(2, "filesize"), None);
    assert_eq!(size(2, "filesize_approx"), Some(1600));
    for i in [3, 4, 5, 7] {
        assert_eq!(size(i, "filesize"), None, "format {i}");
    }
    assert_eq!(size(6, "filesize"), Some(9));
}

#[tokio::test]
async fn a_public_page_cannot_make_the_app_look_into_the_home_network() {
    let base = site().await;
    let mut info = json!({ "formats": [format(format!("{base}/v.mp4"), "https")] });
    fill_sizes(&reqwest::Client::new(), "https://93.184.216.34/", &mut info).await;
    assert!(info["formats"][0].get("filesize").is_none());
}

#[tokio::test]
async fn a_slow_server_does_not_hold_the_other_sizes_back() {
    let base = site().await;
    let mut info = json!({ "formats": [
        format(format!("{base}/v.mp4"), "https"),
        format(format!("{base}/slow.mp4"), "https")
    ] });
    let started = std::time::Instant::now();
    fill_sizes(&reqwest::Client::new(), &base, &mut info).await;
    assert!(started.elapsed() < PATIENCE + Duration::from_secs(3));
    assert_eq!(info["formats"][0]["filesize"], 5000);
    assert!(info["formats"][1].get("filesize").is_none());
}

#[test]
fn reads_only_finished_lists_of_parts() {
    let base = Url::parse("https://cdn.example/v/list.m3u8").unwrap();
    let parts = parts_of(
        &base,
        "#EXTM3U\n#EXTINF:3.5,title\n#EXT-X-BYTERANGE:100@0\nall.ts\n#EXTINF:bad,\n#EXT-X-BYTERANGE:50\n/all.ts\n#EXT-X-ENDLIST",
    )
    .unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].url.as_str(), "https://cdn.example/v/all.ts");
    assert_eq!((parts[0].seconds, parts[0].bytes), (3.5, Some(100)));
    assert_eq!(parts[1].url.as_str(), "https://cdn.example/all.ts");
    assert_eq!((parts[1].seconds, parts[1].bytes), (0.0, Some(50)));
    for other in [
        "",
        "<html>",
        "#EXTM3U\n#EXT-X-ENDLIST",
        "#EXTM3U\n#EXTINF:3,\na.ts",
        "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\na.m3u8\n#EXT-X-ENDLIST",
    ] {
        assert_eq!(parts_of(&base, other), None, "{other}");
    }
}

#[test]
fn samples_are_spread_and_never_invent_a_size() {
    assert_eq!(spread(3, 5), vec![0, 1, 2]);
    assert_eq!(spread(100, 5), vec![10, 30, 50, 70, 90]);
    assert_eq!(estimate(100.0, &[(4.0, 400), (6.0, 600)]), Some(10_000));
    assert_eq!(estimate(100.0, &[]), None);
    assert_eq!(estimate(100.0, &[(0.0, 5)]), None);
    assert_eq!(estimate(0.0, &[(4.0, 400)]), None);
    assert_eq!(total_of("bytes 0-0/123"), Some(123));
    assert_eq!(total_of("bytes 0-0/*"), None);
}

#[test]
fn hostile_lists_give_no_size_instead_of_a_wrong_one() {
    let base = Url::parse("https://cdn.example/v/list.m3u8").unwrap();
    let list = |range: &str, count: usize| {
        let part = format!("#EXTINF:1,\n#EXT-X-BYTERANGE:{range}\na.ts\n");
        format!("#EXTM3U\n{}#EXT-X-ENDLIST\n", part.repeat(count))
    };
    let size = |range: &str, count| total(&parts_of(&base, &list(range, count)).unwrap());
    assert_eq!(size("100", 3), Some(300));
    assert_eq!(size("18446744073709551615", 2), None);
    assert_eq!(size("9223372036854775807", 3), None);
    assert_eq!(size("1125899906842624", 1), None);
    assert_eq!(size("-5", 2), None);
    assert_eq!(size("99999999999999999999999", 2), None);
    assert!(parts_of(&base, &list("1", PARTS_MAX)).is_some());
    assert!(parts_of(&base, &list("1", PARTS_MAX + 1)).is_none());
    for time in ["1e308", "inf", "-1", "NaN", "1e-320", ""] {
        let text = format!("#EXTM3U\n#EXTINF:{time},\na.ts\n#EXTINF:{time},\nb.ts\n#EXT-X-ENDLIST");
        let parts = parts_of(&base, &text).unwrap();
        assert!(parts
            .iter()
            .all(|p| p.seconds >= 0.0 && p.seconds.is_finite()));
        let samples: Vec<_> = parts.iter().map(|p| (p.seconds, u64::MAX)).collect();
        let sum = parts.iter().map(|p| p.seconds).sum();
        assert!(
            estimate(sum, &samples).is_none_or(|n| n < BIGGEST),
            "{time}"
        );
    }
    assert_eq!(estimate(f64::MAX, &[(1.0, u64::MAX)]), None);
    assert_eq!(estimate(f64::INFINITY, &[(1.0, 1)]), None);
}

#[tokio::test]
async fn hostile_servers_cannot_hold_the_lookup_up_or_fill_the_memory() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let sent = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let counter = sent.clone();
    tokio::spawn(async move {
        while let Ok((mut tcp, _)) = listener.accept().await {
            let counter = counter.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = tcp.read(&mut buf).await.unwrap_or(0);
                let asked = String::from_utf8_lossy(&buf[..n]).into_owned();
                let head = if asked.contains("/huge") {
                    "HTTP/1.1 206 Partial Content\r\ncontent-range: bytes 0-0/18446744073709551615\r\ncontent-length: 1\r\n\r\nx"
                } else if asked.contains("/wrong") {
                    "HTTP/1.1 206 Partial Content\r\ncontent-range: nonsense\r\ncontent-length: 1\r\n\r\nx"
                } else if asked.contains("/loop") {
                    "HTTP/1.1 302 Found\r\nlocation: /loop\r\ncontent-length: 0\r\n\r\n"
                } else if asked.contains("/list") {
                    "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n#EXTM3U\n"
                } else {
                    "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n"
                };
                let _ = tcp.write_all(head.as_bytes()).await;
                if asked.contains("/list") || asked.contains("/endless") {
                    let block = b"#EXTINF:1,\na.ts\n".repeat(4096);
                    while tcp.write_all(&block).await.is_ok() {
                        counter.fetch_add(block.len() as u64, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            });
        }
    });
    let mut info = json!({ "formats": [
        format(format!("{base}/huge"), "https"),
        format(format!("{base}/wrong"), "https"),
        format(format!("{base}/loop"), "https"),
        format(format!("{base}/endless"), "https"),
        format(format!("{base}/list.m3u8"), "m3u8"),
        { "url": "file:///etc/passwd", "protocol": "https" },
        { "url": "data:text/plain,x", "protocol": "http" }
    ] });
    let started = std::time::Instant::now();
    fill_sizes(&reqwest::Client::new(), &base, &mut info).await;
    assert!(started.elapsed() < PATIENCE + Duration::from_secs(3));
    for f in info["formats"].as_array().unwrap() {
        assert!(
            f.get("filesize").is_none() && f.get("filesize_approx").is_none(),
            "{f}"
        );
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let after = sent.load(std::sync::atomic::Ordering::Relaxed);
    assert!(after < 64 << 20, "{after} bytes were taken");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(after, sent.load(std::sync::atomic::Ordering::Relaxed));
}

#[tokio::test]
async fn a_public_list_cannot_send_the_app_into_the_home_network() {
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = asked.clone();
    let app = Router::new().fallback(move || {
        counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        async { "secret" }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let home = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    let client = reqwest::Client::new();
    let headers = HeaderMap::new();
    for link in [format!("{home}/x"), home.replace("127.0.0.1", "localhost")] {
        let url = Url::parse(&link).unwrap();
        assert!(file_length(&client, &url, &headers, false).await.is_none());
        assert!(playlist_length(&client, &url, &headers, false)
            .await
            .is_none());
    }
    assert_eq!(asked.load(std::sync::atomic::Ordering::Relaxed), 0);
}
