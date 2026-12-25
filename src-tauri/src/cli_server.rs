use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::manager::Manager;
use crate::model::{AddRequest, Kind, Status};

struct Shown {
    path: PathBuf,
    port: u16,
    token: Arc<String>,
    written: bool,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

#[derive(Clone)]
struct Ctx {
    mgr: Arc<Manager>,
    token: Arc<String>,
    port: u16,
}

pub fn start(mgr: Arc<Manager>) {
    tauri::async_runtime::spawn(serve(mgr));
}

pub fn stop() {
    if let Some(shown) = SHOWN.lock().take() {
        let _ = std::fs::remove_file(shown.path);
    }
}

pub fn show_again() -> bool {
    let mut shown = SHOWN.lock();
    let Some(shown) = shown.as_mut() else {
        return true;
    };
    if shown.written && shown.path.exists() {
        return true;
    }
    let done = write_state(&shown.path, shown.port, &shown.token);
    if let Err(e) = &done {
        tracing::warn!(
            "command line: could not write {}: {e}",
            shown.path.display()
        );
    }
    shown.written = done.is_ok();
    shown.written
}

async fn show_until_written() {
    let mut pause = Duration::from_secs(2);
    while !show_again() {
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(Duration::from_secs(60));
    }
}

fn new_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

pub fn write_state(path: &Path, port: u16, token: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let body = json!({
        "port": port,
        "token": token,
        "pid": std::process::id(),
        "version": env!("CARGO_PKG_VERSION"),
    })
    .to_string();
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options
        .open(&tmp)
        .and_then(|mut file| std::io::Write::write_all(&mut file, body.as_bytes()))
        .and_then(|()| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

async fn serve(mgr: Arc<Manager>) {
    let listener = match tokio::net::TcpListener::bind(("127.0.0.1", 0)).await {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("command line: could not listen on 127.0.0.1: {e}");
            return;
        }
    };
    let Ok(port) = listener.local_addr().map(|a| a.port()) else {
        return;
    };
    let token = new_token();
    let path =
        crate::cli::state_path().unwrap_or_else(|| mgr.paths.data.join(crate::cli::STATE_FILE));
    if path.parent() != Some(mgr.paths.data.as_path()) {
        tracing::info!(
            "command line: state file {} is outside the data folder {}",
            path.display(),
            mgr.paths.data.display()
        );
    }
    let token = Arc::new(token);
    *SHOWN.lock() = Some(Shown {
        path,
        port,
        token: token.clone(),
        written: false,
    });
    tauri::async_runtime::spawn(show_until_written());
    let ctx = Ctx { mgr, token, port };
    let app = Router::new()
        .route("/cli/ping", get(ping))
        .route("/cli/state", get(state))
        .route("/cli/add", post(add))
        .route("/cli/action", post(action))
        .route("/cli/all", post(all))
        .route("/cli/limit", post(limit))
        .route("/cli/open", post(open))
        .route("/cli/start", post(start_again))
        .route("/cli/quit", post(quit))
        .layer(middleware::from_fn_with_state(ctx.clone(), guard))
        .with_state(ctx);
    if let Err(e) = axum::serve(listener, app).await {
        tracing::warn!("command line server stopped: {e}");
    }
}

fn same(a: &str, b: &str) -> bool {
    use sha2::{Digest, Sha256};
    let (x, y) = (Sha256::digest(a.as_bytes()), Sha256::digest(b.as_bytes()));
    x.iter()
        .zip(y.iter())
        .fold(0u8, |acc, (p, q)| acc | (p ^ q))
        == 0
}

pub fn allowed(headers: &HeaderMap, port: u16, token: &str) -> Result<(), StatusCode> {
    if headers.contains_key(header::ORIGIN) || headers.contains_key("sec-fetch-site") {
        return Err(StatusCode::FORBIDDEN);
    }
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return Err(StatusCode::FORBIDDEN);
    }
    let given = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or_default();
    if given.is_empty() || !same(given.trim(), token) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(())
}

async fn guard(State(ctx): State<Ctx>, req: Request, next: Next) -> Response {
    match allowed(req.headers(), ctx.port, &ctx.token) {
        Ok(()) => next.run(req).await,
        Err(code) => (code, Json(json!({ "error": "not allowed" }))).into_response(),
    }
}

async fn ping() -> Json<Value> {
    Json(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") }))
}

pub fn status_name(s: Status) -> &'static str {
    match s {
        Status::Queued => "queued",
        Status::Active => "active",
        Status::Paused => "paused",
        Status::Completed => "completed",
        Status::Failed => "failed",
    }
}

async fn state(State(ctx): State<Ctx>) -> Json<Value> {
    let mgr = &ctx.mgr;
    let settings = mgr.settings();
    let stats = mgr.global_stats();
    let mut views = mgr.views();
    views.sort_by_key(|v| v.record.created_at);
    let downloads: Vec<Value> = views
        .iter()
        .map(|v| {
            let r = &v.record;
            json!({
                "id": r.id,
                "name": r.name,
                "status": status_name(r.status),
                "kind": match r.kind { Kind::Http => "http", Kind::Media => "media", Kind::Torrent => "torrent" },
                "url": r.url,
                "dir": r.dir,
                "total": r.total,
                "downloaded": r.downloaded,
                "speed": v.live.speed,
                "eta": v.live.eta,
                "connections": v.live.connections,
                "serverIp": v.live.server_ip,
                "serverCountry": v.live.server_country,
                "serverMs": v.live.server_ms,
                "phase": v.live.phase,
                "error": r.error,
                "createdAt": r.created_at,
                "completedAt": r.completed_at,
                "queuePosition": v.queue_pos,
            })
        })
        .collect();
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "speed": stats.download_speed,
        "active": stats.active,
        "queued": stats.queued,
        "limitKb": settings.speed_limit,
        "count": views.len(),
        "downloads": downloads,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddItem {
    #[serde(default)]
    url: String,
    torrent_file: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddBody {
    items: Vec<AddItem>,
    folder: Option<String>,
    name: Option<String>,
    connections: Option<u32>,
    quality: Option<String>,
    format: Option<String>,
    sha256: Option<String>,
    #[serde(default)]
    paused: bool,
    #[serde(default)]
    again: bool,
}

pub fn request_for(item_url: &str, torrent_file: Option<&str>, body: &AddBodyView) -> AddRequest {
    AddRequest {
        url: item_url.trim().to_string(),
        torrent_file: torrent_file.map(str::to_string),
        dir: body.folder.clone().filter(|f| !f.trim().is_empty()),
        filename: body.name.clone().filter(|n| !n.trim().is_empty()),
        threads: body.connections.map(|c| c.clamp(1, 100)),
        quality: body.quality.clone().filter(|q| !q.is_empty()),
        container: body.format.clone().filter(|f| !f.is_empty()),
        sha256: body.sha256.clone(),
        start_paused: body.paused,
        allow_duplicate: body.again,
        ..Default::default()
    }
}

#[derive(Default, Clone)]
pub struct AddBodyView {
    pub folder: Option<String>,
    pub name: Option<String>,
    pub connections: Option<u32>,
    pub quality: Option<String>,
    pub format: Option<String>,
    pub sha256: Option<String>,
    pub paused: bool,
    pub again: bool,
}

async fn add(State(ctx): State<Ctx>, Json(body): Json<AddBody>) -> Response {
    let view = AddBodyView {
        folder: body.folder,
        name: body.name,
        connections: body.connections,
        quality: body.quality,
        format: body.format,
        sha256: body.sha256,
        paused: body.paused,
        again: body.again,
    };
    let mut added = Vec::new();
    let mut failed = Vec::new();
    for item in body.items.into_iter().take(500) {
        let what = item
            .torrent_file
            .clone()
            .unwrap_or_else(|| item.url.trim().to_string());
        if let Some(file) = &item.torrent_file {
            if !Path::new(file).is_file() {
                failed.push(json!({ "what": what, "error": "the .torrent file was not found" }));
                continue;
            }
        }
        let req = request_for(&item.url, item.torrent_file.as_deref(), &view);
        if let Some(dup) = ctx.mgr.find_duplicate(&req) {
            ctx.mgr.merge_duplicate_trackers(&req);
            failed.push(json!({
                "what": what,
                "error": format!(
                    "already in the list as {} ({}); add --again to add it once more",
                    crate::cli::short_id(&dup.id),
                    status_name(dup.status)
                ),
            }));
            continue;
        }
        match ctx.mgr.add(req).await {
            Ok(id) => added.push(json!({ "what": what, "id": id })),
            Err(e) => failed.push(json!({ "what": what, "error": format!("{e:#}") })),
        }
    }
    if !added.is_empty() {
        ctx.mgr.persisted().await;
    }
    Json(json!({ "added": added, "failed": failed })).into_response()
}

#[derive(Deserialize)]
struct ActionBody {
    ids: Vec<String>,
    action: String,
}

async fn action(State(ctx): State<Ctx>, Json(body): Json<ActionBody>) -> Response {
    let mgr = &ctx.mgr;
    let ids = &body.ids[..body.ids.len().min(5000)];
    let (done, errors) = match body.action.as_str() {
        "remove" | "delete" => {
            mgr.remove_many(ids, body.action == "delete", None, false)
                .await
        }
        "pause" | "resume" => mgr.switch_many(ids, body.action == "resume").await,
        other => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("unknown action {other}") })),
            )
                .into_response()
        }
    };
    let errors: Vec<String> = errors
        .iter()
        .map(|(id, e)| format!("{}: {e:#}", crate::cli::short_id(id)))
        .collect();
    Json(json!({ "done": done, "errors": errors })).into_response()
}

#[derive(Deserialize)]
struct AllBody {
    action: String,
}

async fn all(State(ctx): State<Ctx>, Json(body): Json<AllBody>) -> Response {
    match body.action.as_str() {
        "pause" => ctx.mgr.pause_all().await,
        "resume" => ctx.mgr.resume_all().await,
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "unknown action" })),
            )
                .into_response()
        }
    }
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
struct LimitBody {
    kb: u64,
}

async fn limit(State(ctx): State<Ctx>, Json(body): Json<LimitBody>) -> Response {
    let wanted = body.kb.min(10_000_000);
    match ctx
        .mgr
        .change_settings(move |s| s.speed_limit = wanted)
        .await
    {
        Ok(saved) => Json(json!({ "limitKb": saved.speed_limit })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("{e:#}") })),
        )
            .into_response(),
    }
}

async fn open(State(ctx): State<Ctx>) -> Json<Value> {
    crate::show_main_window(&ctx.mgr.app);
    Json(json!({ "ok": true }))
}

#[derive(Deserialize)]
struct StartBody {
    #[serde(default)]
    args: Vec<String>,
}

async fn start_again(State(ctx): State<Ctx>, Json(body): Json<StartBody>) -> Json<Value> {
    crate::started_again(&ctx.mgr.app, body.args);
    Json(json!({ "ok": true }))
}

async fn quit(State(ctx): State<Ctx>) -> Json<Value> {
    let app = ctx.mgr.app.clone();
    crate::closing::announce();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        crate::closing::ask(&app, 0);
    });
    Json(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(*k, HeaderValue::from_str(v).unwrap());
        }
        h
    }

    #[test]
    fn only_the_local_command_line_with_the_key_is_let_in() {
        let token = "k".repeat(64);
        let bearer = format!("Bearer {token}");
        let ok = headers(&[("host", "127.0.0.1:6123"), ("authorization", &bearer)]);
        assert_eq!(allowed(&ok, 6123, &token), Ok(()));
        let localhost = headers(&[("host", "localhost:6123"), ("authorization", &bearer)]);
        assert_eq!(allowed(&localhost, 6123, &token), Ok(()));
        let wrong_key = headers(&[("host", "127.0.0.1:6123"), ("authorization", "Bearer nope")]);
        assert_eq!(
            allowed(&wrong_key, 6123, &token),
            Err(StatusCode::UNAUTHORIZED)
        );
        let no_key = headers(&[("host", "127.0.0.1:6123")]);
        assert_eq!(
            allowed(&no_key, 6123, &token),
            Err(StatusCode::UNAUTHORIZED)
        );
        let browser = headers(&[
            ("host", "127.0.0.1:6123"),
            ("authorization", &bearer),
            ("origin", "https://evil.example"),
        ]);
        assert_eq!(allowed(&browser, 6123, &token), Err(StatusCode::FORBIDDEN));
        let fetch = headers(&[
            ("host", "127.0.0.1:6123"),
            ("authorization", &bearer),
            ("sec-fetch-site", "cross-site"),
        ]);
        assert_eq!(allowed(&fetch, 6123, &token), Err(StatusCode::FORBIDDEN));
        let rebound = headers(&[("host", "evil.example:6123"), ("authorization", &bearer)]);
        assert_eq!(allowed(&rebound, 6123, &token), Err(StatusCode::FORBIDDEN));
        let other_port = headers(&[("host", "127.0.0.1:9"), ("authorization", &bearer)]);
        assert_eq!(
            allowed(&other_port, 6123, &token),
            Err(StatusCode::FORBIDDEN)
        );
    }

    #[test]
    fn state_file_is_readable_by_the_command_line() {
        let dir = std::env::temp_dir().join(format!("mdm-cli-{}", uuid::Uuid::new_v4().simple()));
        let path = dir.join(crate::cli::STATE_FILE);
        let token = new_token();
        write_state(&path, 6123, &token).unwrap();
        let read = crate::cli::parse_state(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(read.port, 6123);
        assert_eq!(read.token, token);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let taken = dir.join("taken");
        std::fs::create_dir_all(taken.join("x")).unwrap();
        assert!(write_state(&taken, 6123, &token).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_options_reach_the_download_request() {
        let view = AddBodyView {
            folder: Some("D:\\Downloads".into()),
            name: Some("x.zip".into()),
            connections: Some(500),
            quality: Some("1080".into()),
            format: Some("mkv".into()),
            sha256: Some("a".repeat(64)),
            paused: true,
            again: true,
        };
        let req = request_for(" https://example.org/x ", None, &view);
        assert_eq!(req.url, "https://example.org/x");
        assert_eq!(req.dir.as_deref(), Some("D:\\Downloads"));
        assert_eq!(req.filename.as_deref(), Some("x.zip"));
        assert_eq!(req.threads, Some(100));
        assert_eq!(req.quality.as_deref(), Some("1080"));
        assert_eq!(req.container.as_deref(), Some("mkv"));
        assert!(req.start_paused && req.allow_duplicate);
        let plain = request_for("", Some("/t/a.torrent"), &AddBodyView::default());
        assert_eq!(plain.torrent_file.as_deref(), Some("/t/a.torrent"));
        assert_eq!(plain.dir, None);
        assert_eq!(plain.threads, None);
        assert!(!plain.start_paused && !plain.allow_duplicate);
    }
}
