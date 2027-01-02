use std::sync::Arc;

use axum::body::Body;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path as AxPath, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::asked_once::{Answer, Asked, AskedOnce};
use crate::manager::{BridgeStatus, Manager, Pending};
use crate::model::AddRequest;

const EXTENSION_SCHEMES: [&str; 4] = [
    "chrome-extension://",
    "moz-extension://",
    "safari-web-extension://",
    "extension://",
];

fn origin(headers: &HeaderMap) -> Option<String> {
    headers
        .get("origin")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim_end_matches('/').to_string())
}

fn is_extension(origin: &str) -> bool {
    EXTENSION_SCHEMES.iter().any(|s| origin.starts_with(s))
}

pub fn restart(mgr: Arc<Manager>) {
    let token = CancellationToken::new();
    {
        let mut current = mgr.bridge_cancel.lock();
        current.cancel();
        *current = token.clone();
    }
    let settings = mgr.settings();
    if !settings.bridge_enabled {
        *mgr.bridge.lock() = BridgeStatus {
            running: false,
            port: settings.bridge_port,
            error: None,
        };
        return;
    }
    tauri::async_runtime::spawn(serve(mgr, settings.bridge_port, token));
}

async fn serve(mgr: Arc<Manager>, port: u16, cancel: CancellationToken) {
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    let listener = match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
        Ok(l) => l,
        Err(e) => {
            *mgr.bridge.lock() = BridgeStatus {
                running: false,
                port,
                error: Some(format!("could not listen on 127.0.0.1:{port}: {e}")),
            };
            return;
        }
    };
    *mgr.bridge.lock() = BridgeStatus {
        running: true,
        port,
        error: None,
    };
    let app = Router::new()
        .route("/api/ping", get(ping).post(ping))
        .route("/api/pair", post(pair))
        .route("/api/download", post(download))
        .route("/api/sizes", post(sizes))
        .route("/api/batch", post(batch))
        .route("/stream/{token}/{hash}/{file}", get(stream))
        .route("/play/{token}", get(play_stream))
        .route("/api/play", post(play_start))
        .route("/api/play/{id}", get(play_status))
        .route("/api/play/{id}/cancel", post(play_cancel))
        .route("/api/jobs/next", get(jobs_next))
        .route(
            "/api/jobs/result",
            post(jobs_result).layer(axum::extract::DefaultBodyLimit::max(24 << 20)),
        )
        .layer(middleware::from_fn(guard))
        .with_state(mgr.clone());
    let result = axum::serve(listener, app)
        .with_graceful_shutdown(cancel.clone().cancelled_owned())
        .await;
    let mut status = mgr.bridge.lock();
    if status.port == port {
        status.running = false;
        if let Err(e) = result {
            status.error = Some(e.to_string());
        }
    }
}

async fn guard(req: Request, next: Next) -> Response {
    let origin = origin(req.headers());
    if !crate::clicknload::local_host(req.headers()) {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": "forbidden" }))).into_response();
    }
    if let Some(o) = &origin {
        if !is_extension(o) {
            return (StatusCode::FORBIDDEN, Json(json!({ "error": "forbidden" }))).into_response();
        }
    }
    let (method, path) = (req.method().clone(), redact(req.uri().path()));
    let mut resp = if req.method() == Method::OPTIONS {
        StatusCode::NO_CONTENT.into_response()
    } else {
        next.run(req).await
    };
    tracing::debug!(
        "bridge {method} {path} from {} -> {}",
        origin.as_deref().unwrap_or("no origin"),
        resp.status().as_u16()
    );
    resp.headers_mut().insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    if let Some(o) = origin.and_then(|o| HeaderValue::from_str(&o).ok()) {
        let h = resp.headers_mut();
        h.insert("access-control-allow-origin", o);
        h.insert(
            "access-control-allow-methods",
            HeaderValue::from_static("GET, POST, OPTIONS"),
        );
        h.insert(
            "access-control-allow-headers",
            HeaderValue::from_static("content-type"),
        );
        h.insert("vary", HeaderValue::from_static("origin"));
    }
    resp
}

fn paired(mgr: &Manager, origin: Option<&str>) -> bool {
    let s = mgr.settings();
    if !s.bridge_require_pairing {
        return true;
    }
    origin
        .map(|o| s.trusted_extensions.iter().any(|t| t == o))
        .unwrap_or(false)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Ping {
    browser: String,
}

async fn ping(
    State(mgr): State<Arc<Manager>>,
    asked: Result<Query<Ping>, QueryRejection>,
    headers: HeaderMap,
) -> Json<Value> {
    let o = origin(&headers);
    let s = mgr.settings();
    let uninstall = o
        .as_deref()
        .map(|o| mgr.uninstall_requests.lock().remove(o))
        .unwrap_or(false);
    let is_paired = paired(&mgr, o.as_deref());
    if let Some(o) = o.as_deref().filter(|o| !uninstall && is_extension(o)) {
        let text = |name: &str| {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
        };
        let named = asked.map(|q| q.0.browser).unwrap_or_default();
        let brands = if named.is_empty() {
            text("sec-ch-ua")
        } else {
            &named
        };
        mgr.extensions.seen(
            o,
            text("user-agent"),
            brands,
            &s.trusted_extensions,
            crate::util::now_ms(),
        );
    }
    if let Some(o) = o
        .as_deref()
        .filter(|o| !is_paired && !uninstall && is_extension(o))
    {
        if mgr.pair_asked.lock().insert(o.to_string()) {
            mgr.push_pending(Pending::Pair {
                origin: o.to_string(),
            });
        }
    }
    Json(json!({
        "name": "multron",
        "version": env!("CARGO_PKG_VERSION"),
        "uninstall": uninstall,
        "paired": is_paired,
        "askSha256": s.ask_sha256,
        "mediaEnabled": s.media_enabled,
        "torrentEnabled": s.torrent_enabled,
        "fullscreenButton": s.fullscreen_video_button,
        "availableQualities": s.media_available_qualities,
        "preloadSizes": s.media_preload_sizes,
        "siteOptions": s.site_options,
        "videoContainer": s.media_container,
        "minSizeKB": s.browser_min_size_kb,
        "language": crate::i18n::resolve(&s.language),
        "theme": s.theme,
        "browserJobs": s.search_enabled.iter().any(|id| crate::providers::get(id).is_some_and(|p| p.protected)),
        "appearance": {
            "theme": s.theme,
            "accent": s.accent_hex(),
            "revision": format!("{}:{}", s.theme, s.accent_hex()),
        },
        "extensionBuild": crate::browsers::extension_build(&mgr.app),
        "canStart": crate::nativehost::can_start_app(),
    }))
}

async fn pair(State(mgr): State<Arc<Manager>>, headers: HeaderMap) -> (StatusCode, Json<Value>) {
    let Some(o) = origin(&headers) else {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "missing origin" })),
        );
    };
    if paired(&mgr, Some(&o)) {
        return (StatusCode::OK, Json(json!({ "paired": true })));
    }
    mgr.push_pending(Pending::Pair { origin: o });
    (
        StatusCode::ACCEPTED,
        Json(
            json!({ "paired": false, "message": "Approve the connection in Multron Download Manager" }),
        ),
    )
}

async fn stream(
    State(mgr): State<Arc<Manager>>,
    AxPath((token, hash, file)): AxPath<(String, String, usize)>,
    headers: HeaderMap,
) -> Response {
    if token != mgr.stream_token() {
        return StatusCode::NOT_FOUND.into_response();
    }
    serve_torrent_file(&mgr, &hash, file, &headers, None).await
}

async fn play_stream(
    State(mgr): State<Arc<Manager>>,
    AxPath(token): AxPath<String>,
    headers: HeaderMap,
) -> Response {
    let Some(grant) = mgr.playback_grant(&token) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let keep = mgr.playback_stream_opened(&grant.hash);
    serve_torrent_file(&mgr, &grant.hash, grant.file, &headers, keep).await
}

fn redact(path: &str) -> String {
    for prefix in ["/stream/", "/play/"] {
        if let Some(rest) = path.strip_prefix(prefix) {
            let tail = rest
                .split_once('/')
                .map(|(_, t)| format!("/{t}"))
                .unwrap_or_default();
            return format!("{prefix}…{tail}");
        }
    }
    path.to_string()
}

async fn play_start(
    State(mgr): State<Arc<Manager>>,
    headers: HeaderMap,
    Json(mut req): Json<crate::manager::playback::PlaybackRequest>,
) -> (StatusCode, Json<Value>) {
    let o = origin(&headers);
    if !paired(&mgr, o.as_deref()) {
        if let Some(o) = o {
            mgr.push_pending(Pending::Pair { origin: o });
        }
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "pairing_required" })),
        );
    }
    if refused(&mgr, &req.source).await {
        return local_network_error();
    }
    req.download_id = None;
    req.torrent_file = None;
    match mgr.playback_start(req) {
        Ok(view) => (StatusCode::OK, Json(json!(view))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": format!("{e:#}") })),
        ),
    }
}

async fn play_status(
    State(mgr): State<Arc<Manager>>,
    headers: HeaderMap,
    AxPath(id): AxPath<String>,
) -> (StatusCode, Json<Value>) {
    if !paired(&mgr, origin(&headers).as_deref()) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "pairing_required" })),
        );
    }
    match mgr.playback_status(&id) {
        Some(view) => (StatusCode::OK, Json(json!(view))),
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))),
    }
}

async fn play_cancel(
    State(mgr): State<Arc<Manager>>,
    headers: HeaderMap,
    AxPath(id): AxPath<String>,
) -> (StatusCode, Json<Value>) {
    if !paired(&mgr, origin(&headers).as_deref()) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "pairing_required" })),
        );
    }
    mgr.playback_cancel(&id);
    (StatusCode::OK, Json(json!({ "ok": true })))
}

async fn jobs_next(State(mgr): State<Arc<Manager>>, headers: HeaderMap) -> Response {
    if !paired(&mgr, origin(&headers).as_deref()) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "pairing_required" })),
        )
            .into_response();
    }
    let browser = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("browser")
        .chars()
        .take(200)
        .collect::<String>();
    match mgr.broker.next(&browser).await {
        Some(job) => Json(json!(job)).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    }
}

async fn jobs_result(
    State(mgr): State<Arc<Manager>>,
    headers: HeaderMap,
    Json(result): Json<crate::browserjobs::JobResult>,
) -> (StatusCode, Json<Value>) {
    if !paired(&mgr, origin(&headers).as_deref()) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "pairing_required" })),
        );
    }
    let known = mgr.broker.complete(result);
    (StatusCode::OK, Json(json!({ "ok": known })))
}

fn stream_type(name: &str) -> String {
    let mime = mime_guess::from_path(name).first_or_octet_stream();
    let active = ["html", "xml", "svg", "javascript", "ecmascript", "pdf"]
        .iter()
        .any(|a| mime.essence_str().contains(a));
    if active {
        "application/octet-stream".into()
    } else {
        mime.to_string()
    }
}

async fn refused(mgr: &Manager, url: &str) -> bool {
    mgr.settings().block_private_links && crate::util::leads_to_private_network(url).await
}

fn local_network_error() -> (StatusCode, Json<Value>) {
    (
        StatusCode::FORBIDDEN,
        Json(json!({ "error": "links to your local network are blocked in Settings → Security" })),
    )
}

async fn serve_torrent_file(
    mgr: &Arc<Manager>,
    hash: &str,
    file: usize,
    headers: &HeaderMap,
    keep: Option<crate::manager::playback::PlaybackStream>,
) -> Response {
    use futures_util::StreamExt;
    use tokio::io::{AsyncReadExt, AsyncSeekExt};
    let (mut reader, len, name) = match mgr.open_stream(hash, file).await {
        Ok(v) => v,
        Err(e) => return (StatusCode::NOT_FOUND, format!("{e:#}")).into_response(),
    };
    if len == 0 {
        return StatusCode::NO_CONTENT.into_response();
    }
    let range = headers
        .get(axum::http::header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("bytes="))
        .filter(|v| !v.contains(','))
        .and_then(|v| {
            let (a, b) = v.split_once('-')?;
            match (a.trim().parse::<u64>().ok(), b.trim().parse::<u64>().ok()) {
                (Some(start), end) => Some((start, end.unwrap_or(len - 1).min(len - 1))),
                (None, Some(suffix)) => Some((len.saturating_sub(suffix), len - 1)),
                _ => None,
            }
        });
    if let Some((start, end)) = range {
        if start > end || start >= len {
            return Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header("content-range", format!("bytes */{len}"))
                .body(Body::empty())
                .unwrap_or_else(|_| StatusCode::RANGE_NOT_SATISFIABLE.into_response());
        }
    }
    let (start, end) = range.unwrap_or((0, len - 1));
    if start > 0 && reader.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let body = Body::from_stream(
        tokio_util::io::ReaderStream::new(reader.take(end - start + 1)).map(move |chunk| {
            let _ = &keep;
            chunk
        }),
    );
    let mime = stream_type(&name);
    let mut builder = Response::builder()
        .status(if range.is_some() {
            StatusCode::PARTIAL_CONTENT
        } else {
            StatusCode::OK
        })
        .header("content-type", mime)
        .header("accept-ranges", "bytes")
        .header("content-length", (end - start + 1).to_string());
    if range.is_some() {
        builder = builder.header("content-range", format!("bytes {start}-{end}/{len}"));
    }
    builder
        .body(body)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

static ASKED: AskedOnce = AskedOnce::new();

async fn batch(
    State(mgr): State<Arc<Manager>>,
    headers: HeaderMap,
    Json(asked): Json<Asked<crate::model::PageBatch>>,
) -> (StatusCode, Json<Value>) {
    let from = origin(&headers);
    let work = async { plain(take_batch(&mgr, from.clone(), asked.request)) };
    let (status, value) = ASKED.answer(from.as_deref(), asked.request_id, work).await;
    (status, Json(value))
}

fn plain((status, Json(value)): (StatusCode, Json<Value>)) -> Answer {
    (status, value)
}

fn take_batch(
    mgr: &Manager,
    o: Option<String>,
    mut batch: crate::model::PageBatch,
) -> (StatusCode, Json<Value>) {
    if !paired(mgr, o.as_deref()) {
        if let Some(o) = o {
            mgr.push_pending(Pending::Pair { origin: o });
        }
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "pairing_required" })),
        );
    }
    if batch.items.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "nothing to download on this page" })),
        );
    }
    if mgr.settings().block_private_links {
        batch
            .items
            .retain(|i| !crate::util::private_network_link(&i.url));
        if batch.items.is_empty() {
            return local_network_error();
        }
    }
    let count = batch.items.len();
    mgr.push_pending(Pending::Batch {
        batch: Box::new(batch),
    });
    (StatusCode::OK, Json(json!({ "ok": true, "items": count })))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SizesRequest {
    url: String,
    #[serde(default)]
    cookies: Vec<crate::model::BrowserCookie>,
    referrer: Option<String>,
    user_agent: Option<String>,
}

async fn sizes(
    State(mgr): State<Arc<Manager>>,
    headers: HeaderMap,
    Json(req): Json<SizesRequest>,
) -> (StatusCode, Json<Value>) {
    if !paired(&mgr, origin(&headers).as_deref()) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "pairing_required" })),
        );
    }
    if refused(&mgr, &req.url).await {
        return local_network_error();
    }
    let browser = mgr.settings().cookies_from_browser.clone();
    let look = mgr.tools.probe_with_cookies(
        req.url.trim(),
        &req.cookies,
        &mgr.paths.cookies,
        &browser,
        req.referrer.as_deref(),
        req.user_agent.as_deref(),
    );
    match look.await {
        Ok(info) => (
            StatusCode::OK,
            Json(json!({
                "sizes": info.sizes,
                "heights": info.heights,
                "h264Height": info.h264_height,
                "audioOnly": info.audio_only,
            })),
        ),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": format!("{e:#}") })),
        ),
    }
}

fn without_local_paths(req: AddRequest) -> AddRequest {
    AddRequest {
        dir: None,
        torrent_file: None,
        ..req
    }
}

async fn download(
    State(mgr): State<Arc<Manager>>,
    headers: HeaderMap,
    Json(asked): Json<Asked<AddRequest>>,
) -> (StatusCode, Json<Value>) {
    let from = origin(&headers);
    let work = async { plain(take_download(&mgr, from.clone(), asked.request).await) };
    let (status, value) = ASKED.answer(from.as_deref(), asked.request_id, work).await;
    (status, Json(value))
}

async fn take_download(
    mgr: &Arc<Manager>,
    o: Option<String>,
    req: AddRequest,
) -> (StatusCode, Json<Value>) {
    if !paired(mgr, o.as_deref()) {
        if let Some(o) = o {
            mgr.push_pending(Pending::Pair { origin: o });
        }
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "pairing_required" })),
        );
    }
    let mut req = without_local_paths(req);
    if req.url.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "missing url" })),
        );
    }
    if refused(mgr, &req.url).await {
        return local_network_error();
    }
    let check = mgr.check_browser_link(&mut req).await;
    if check != crate::manager::LinkCheck::Keep {
        return (
            StatusCode::OK,
            Json(json!({
                "ok": false,
                "browser": true,
                "busy": check == crate::manager::LinkCheck::Busy,
            })),
        );
    }
    if let Some(id) = mgr.take_browser_link(&req).await {
        return (StatusCode::OK, Json(json!({ "ok": true, "id": id })));
    }
    if let Some(existing) = mgr.find_duplicate(&req) {
        mgr.merge_duplicate_trackers(&req);
        mgr.push_pending(Pending::Duplicate {
            request: Box::new(req),
            existing,
        });
        return (StatusCode::OK, Json(json!({ "ok": true, "confirm": true })));
    }
    let s = mgr.settings();
    let program = s.ask_for_programs
        && req
            .filename
            .clone()
            .filter(|f| !f.trim().is_empty())
            .or_else(|| crate::util::filename_from_url(&req.url))
            .is_some_and(|f| crate::security::is_program(std::path::Path::new(&f)));
    if s.confirm_browser_downloads || s.ask_sha256 || program {
        crate::askwin::open(&mgr.app, req);
        return (StatusCode::OK, Json(json!({ "ok": true, "confirm": true })));
    }
    match mgr.add(req).await {
        Ok(id) => {
            if s.progress_window && !id.is_empty() {
                crate::askwin::open_progress(&mgr.app, &id);
            }
            (StatusCode::OK, Json(json!({ "ok": true, "id": id })))
        }
        Err(e) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "error": format!("{e:#}") })),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_cannot_name_files_on_this_computer() {
        let asked: AddRequest = serde_json::from_value(json!({
            "url": "https://example.com/a.zip",
            "filename": "a.zip",
            "dir": "C:\\Users\\me\\Startup",
            "torrentFile": "C:\\Users\\me\\secret.txt",
        }))
        .unwrap();
        assert!(asked.dir.is_some() && asked.torrent_file.is_some());
        let kept = without_local_paths(asked);
        assert!(kept.dir.is_none() && kept.torrent_file.is_none());
        assert_eq!(kept.url, "https://example.com/a.zip");
        assert_eq!(kept.filename.as_deref(), Some("a.zip"));
    }

    #[test]
    fn pages_inside_torrents_are_never_shown_as_pages() {
        for name in [
            "a.html", "a.HTM", "a.svg", "a.xhtml", "a.xml", "a.js", "a.pdf",
        ] {
            assert_eq!(stream_type(name), "application/octet-stream", "{name}");
        }
        assert!(stream_type("film.mp4").starts_with("video/"));
    }
}
