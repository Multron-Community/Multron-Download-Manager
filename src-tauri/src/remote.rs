use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::manager::Manager;
use crate::model::{AddRequest, Kind, Status};

const PAGE: &str = include_str!("remote_ui/index.html");
const SCRIPT: &str = include_str!("remote_ui/app.js");
const SESSION_IDLE: Duration = Duration::from_secs(12 * 3600);
const MAX_FAILURES: u32 = 5;
const LOCKOUT: Duration = Duration::from_secs(600);
const MAX_LINKS: usize = 200;

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatus {
    pub running: bool,
    pub port: u16,
    pub addresses: Vec<String>,
    pub error: Option<String>,
}

#[derive(Default)]
struct Shared {
    cancel: Option<CancellationToken>,
    status: RemoteStatus,
    sessions: HashMap<String, Instant>,
    failures: HashMap<IpAddr, (u32, Instant)>,
}

static SHARED: std::sync::LazyLock<Mutex<Shared>> =
    std::sync::LazyLock::new(|| Mutex::new(Shared::default()));

pub fn status() -> RemoteStatus {
    SHARED.lock().status.clone()
}

pub fn restart(mgr: Arc<Manager>) {
    let token = CancellationToken::new();
    let settings = mgr.settings();
    {
        let mut shared = SHARED.lock();
        if let Some(old) = shared.cancel.replace(token.clone()) {
            old.cancel();
        }
        shared.sessions.clear();
        shared.failures.clear();
        shared.status = RemoteStatus {
            running: false,
            port: settings.remote_port,
            addresses: Vec::new(),
            error: None,
        };
    }
    if !settings.remote_enabled {
        return;
    }
    if settings.remote_password.chars().count() < 8 {
        SHARED.lock().status.error = Some("set a password of at least 8 characters first".into());
        return;
    }
    tauri::async_runtime::spawn(serve(mgr, settings.remote_port, settings.remote_lan, token));
}

fn lan_address() -> Option<IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

async fn serve(mgr: Arc<Manager>, port: u16, lan: bool, cancel: CancellationToken) {
    tokio::time::sleep(Duration::from_millis(150)).await;
    let host: IpAddr = if lan {
        IpAddr::from([0, 0, 0, 0])
    } else {
        IpAddr::from([127, 0, 0, 1])
    };
    let listener = match tokio::net::TcpListener::bind((host, port)).await {
        Ok(l) => l,
        Err(e) => {
            SHARED.lock().status.error = Some(format!("could not listen on port {port}: {e}"));
            return;
        }
    };
    let mut addresses = vec![format!("http://127.0.0.1:{port}")];
    if lan {
        if let Some(ip) = lan_address() {
            addresses.insert(0, format!("http://{ip}:{port}"));
        }
    }
    {
        let mut shared = SHARED.lock();
        if shared.cancel.as_ref().is_some_and(|c| c.is_cancelled()) {
            return;
        }
        shared.status = RemoteStatus {
            running: true,
            port,
            addresses,
            error: None,
        };
    }
    let api = Router::new()
        .route("/api/state", get(state))
        .route("/api/add", post(add))
        .route("/api/action", post(action))
        .route("/api/all", post(all))
        .route("/api/limit", post(limit))
        .route("/api/logout", post(logout))
        .route_layer(middleware::from_fn(require_session));
    let app = Router::new()
        .route("/", get(page))
        .route("/app.js", get(script))
        .route("/api/login", post(login))
        .merge(api);
    let app = if mgr.settings().remote_local_only {
        app.layer(middleware::from_fn(only_near))
    } else {
        app
    };
    let app = app.layer(middleware::from_fn(guard)).with_state(mgr);
    let shutdown = cancel.clone();
    let result = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move { shutdown.cancelled().await })
    .await;
    if let Err(e) = result {
        SHARED.lock().status.error = Some(format!("remote control stopped: {e}"));
    }
    if !cancel.is_cancelled() {
        SHARED.lock().status.running = false;
    }
}

fn host_allowed(headers: &HeaderMap) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let name = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']').next().unwrap_or_default()
    } else {
        host.rsplit_once(':').map_or(host, |(h, _)| h)
    };
    name.eq_ignore_ascii_case("localhost") || name.parse::<IpAddr>().is_ok()
}

async fn guard(req: Request, next: Next) -> Response {
    if !host_allowed(req.headers()) {
        return (
            StatusCode::FORBIDDEN,
            "open the remote control by its IP address",
        )
            .into_response();
    }
    let mut resp = next.run(req).await;
    let h = resp.headers_mut();
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    h.insert("cache-control", HeaderValue::from_static("no-store"));
    h.insert(
        "content-security-policy",
        HeaderValue::from_static(
            "default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; form-action 'none'; frame-ancestors 'none'; base-uri 'none'",
        ),
    );
    resp
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
}

async fn require_session(req: Request, next: Next) -> Response {
    let ok = bearer(req.headers()).is_some_and(|token| {
        let mut shared = SHARED.lock();
        let now = Instant::now();
        shared
            .sessions
            .retain(|_, used| now.duration_since(*used) < SESSION_IDLE);
        match shared.sessions.get_mut(token) {
            Some(used) => {
                *used = now;
                true
            }
            None => false,
        }
    });
    if !ok {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "log in again" })),
        )
            .into_response();
    }
    next.run(req).await
}

async fn page() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], PAGE)
}

async fn script() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        SCRIPT,
    )
}

fn same(a: &str, b: &str) -> bool {
    use sha2::{Digest, Sha256};
    let (x, y) = (Sha256::digest(a.as_bytes()), Sha256::digest(b.as_bytes()));
    x.iter()
        .zip(y.iter())
        .fold(0u8, |acc, (p, q)| acc | (p ^ q))
        == 0
}

fn attempt(
    failures: &mut HashMap<IpAddr, (u32, Instant)>,
    ip: IpAddr,
    now: Instant,
) -> Result<(), u64> {
    failures.retain(|_, (_, since)| now.duration_since(*since) < LOCKOUT);
    let (count, since) = failures.entry(ip).or_insert((0, now));
    if *count >= MAX_FAILURES {
        return Err((LOCKOUT - now.duration_since(*since)).as_secs() / 60 + 1);
    }
    *count += 1;
    Ok(())
}

fn near(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => crate::util::private_v4(v4),
        IpAddr::V6(v6) => crate::util::private_v6(v6),
    }
}

async fn only_near(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request,
    next: Next,
) -> Response {
    if !near(peer.ip()) {
        tracing::warn!(
            "remote control: refused {} from outside this network",
            peer.ip()
        );
        return (
            StatusCode::FORBIDDEN,
            "remote control only answers devices in your own network",
        )
            .into_response();
    }
    next.run(req).await
}

#[derive(Deserialize)]
struct Login {
    password: String,
}

async fn login(
    State(mgr): State<Arc<Manager>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(body): Json<Login>,
) -> Response {
    let ip = peer.ip();
    if let Err(wait) = attempt(&mut SHARED.lock().failures, ip, Instant::now()) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({ "error": format!("too many wrong passwords; try again in {wait} min") })),
        )
            .into_response();
    }
    let password = mgr.settings().remote_password.clone();
    if password.chars().count() < 8 || !same(&body.password, &password) {
        tokio::time::sleep(Duration::from_millis(600)).await;
        tracing::warn!("remote control: wrong password from {ip}");
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "wrong password" })),
        )
            .into_response();
    }
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let mut shared = SHARED.lock();
    shared.failures.remove(&ip);
    if shared.sessions.len() > 64 {
        shared.sessions.clear();
    }
    shared.sessions.insert(token.clone(), Instant::now());
    tracing::info!("remote control: {ip} logged in");
    Json(json!({ "token": token })).into_response()
}

async fn logout(headers: HeaderMap) -> Json<Value> {
    if let Some(token) = bearer(&headers) {
        SHARED.lock().sessions.remove(token);
    }
    Json(json!({ "ok": true }))
}

fn status_name(s: Status) -> &'static str {
    match s {
        Status::Queued => "queued",
        Status::Active => "active",
        Status::Paused => "paused",
        Status::Completed => "completed",
        Status::Failed => "failed",
    }
}

async fn state(State(mgr): State<Arc<Manager>>) -> Json<Value> {
    let settings = mgr.settings();
    let stats = mgr.global_stats();
    let mut views = mgr.views();
    let rank = |s: Status| match s {
        Status::Active => 0,
        Status::Queued => 1,
        Status::Paused => 2,
        Status::Failed => 3,
        Status::Completed => 4,
    };
    views.sort_by(|a, b| {
        rank(a.record.status)
            .cmp(&rank(b.record.status))
            .then(b.record.created_at.cmp(&a.record.created_at))
    });
    let downloads: Vec<Value> = views
        .iter()
        .take(400)
        .map(|v| {
            let r = &v.record;
            json!({
                "id": r.id,
                "name": r.name,
                "status": status_name(r.status),
                "kind": match r.kind { Kind::Http => "http", Kind::Media => "media", Kind::Torrent => "torrent" },
                "total": r.total,
                "downloaded": r.downloaded,
                "speed": v.live.speed,
                "eta": v.live.eta,
                "connections": v.live.connections,
                "phase": v.live.phase,
                "error": r.error,
                "host": url::Url::parse(&r.url).ok().and_then(|u| u.host_str().map(str::to_string)),
            })
        })
        .collect();
    Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "speed": stats.download_speed,
        "active": stats.active,
        "queued": stats.queued,
        "limitKb": settings.speed_limit,
        "canAdd": settings.remote_allow_add,
        "canDelete": settings.remote_allow_delete,
        "count": views.len(),
        "downloads": downloads,
    }))
}

#[derive(Deserialize)]
struct AddBody {
    links: String,
    #[serde(default)]
    paused: bool,
}

async fn add(State(mgr): State<Arc<Manager>>, Json(body): Json<AddBody>) -> Response {
    if !mgr.settings().remote_allow_add {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "adding downloads from the remote control is turned off" })),
        )
            .into_response();
    }
    let links: Vec<String> = body
        .links
        .split_whitespace()
        .filter(|l| {
            let lower = l.to_ascii_lowercase();
            lower.starts_with("http://")
                || lower.starts_with("https://")
                || lower.starts_with("magnet:")
        })
        .take(MAX_LINKS)
        .map(str::to_string)
        .collect();
    let mut added = 0;
    let mut failed = Vec::new();
    for url in links {
        let req = AddRequest {
            url: url.clone(),
            start_paused: body.paused,
            ..Default::default()
        };
        match mgr.add(req).await {
            Ok(_) => added += 1,
            Err(e) => failed.push(json!({ "url": url, "error": format!("{e:#}") })),
        }
    }
    if added > 0 {
        mgr.persisted().await;
    }
    Json(json!({ "added": added, "failed": failed })).into_response()
}

#[derive(Deserialize)]
struct ActionBody {
    ids: Vec<String>,
    action: String,
}

async fn action(State(mgr): State<Arc<Manager>>, Json(body): Json<ActionBody>) -> Response {
    let delete = matches!(body.action.as_str(), "remove" | "delete");
    if delete && !mgr.settings().remote_allow_delete {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "removing downloads from the remote control is turned off" })),
        )
            .into_response();
    }
    let ids = &body.ids[..body.ids.len().min(1000)];
    let (done, errors) = match body.action.as_str() {
        "pause" | "resume" => mgr.switch_many(ids, body.action == "resume").await,
        action if delete => mgr.remove_many(ids, action == "delete", None, false).await,
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "unknown action" })),
            )
                .into_response()
        }
    };
    let errors: Vec<String> = errors.iter().map(|(_, e)| format!("{e:#}")).collect();
    Json(json!({ "done": done, "errors": errors })).into_response()
}

#[derive(Deserialize)]
struct AllBody {
    action: String,
}

async fn all(State(mgr): State<Arc<Manager>>, Json(body): Json<AllBody>) -> Response {
    match body.action.as_str() {
        "pause" => mgr.pause_all().await,
        "resume" => mgr.resume_all().await,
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

async fn limit(State(mgr): State<Arc<Manager>>, Json(body): Json<LimitBody>) -> Response {
    let wanted = body.kb.min(10_000_000);
    match mgr.change_settings(move |s| s.speed_limit = wanted).await {
        Ok(saved) => Json(json!({ "limitKb": saved.speed_limit })).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("{e:#}") })),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ip_and_localhost_hosts_are_served() {
        let with = |host: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::HOST, HeaderValue::from_str(host).unwrap());
            host_allowed(&h)
        };
        assert!(with("127.0.0.1:6810"));
        assert!(with("192.168.1.20:6810"));
        assert!(with("localhost:6810"));
        assert!(with("[::1]:6810"));
        assert!(!with("evil.example.com:6810"));
        assert!(!with("evil.example.com"));
        assert!(!host_allowed(&HeaderMap::new()));
    }

    #[test]
    fn passwords_tried_at_the_same_time_are_all_counted() {
        let mut failures = HashMap::new();
        let ip = IpAddr::from([192, 168, 1, 9]);
        let now = Instant::now();
        let passed = (0..500)
            .filter(|_| attempt(&mut failures, ip, now).is_ok())
            .count();
        assert_eq!(passed as u32, MAX_FAILURES);
        assert_eq!(attempt(&mut failures, ip, now), Err(11));
        assert!(attempt(&mut failures, IpAddr::from([192, 168, 1, 10]), now).is_ok());
        assert!(attempt(&mut failures, ip, now + LOCKOUT).is_ok());
        assert_eq!(failures.len(), 1);
    }

    #[test]
    fn only_devices_nearby_reach_the_remote_control() {
        for ip in [
            "127.0.0.1",
            "192.168.1.4",
            "10.1.2.3",
            "172.20.0.5",
            "100.101.1.1",
            "::ffff:192.168.1.4",
            "fe80::1",
            "fd00::2",
        ] {
            assert!(near(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "8.8.8.8",
            "172.32.0.1",
            "100.128.0.1",
            "2001:4860:4860::8888",
            "::ffff:8.8.8.8",
        ] {
            assert!(!near(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn compares_passwords_fully() {
        assert!(same("correct horse", "correct horse"));
        assert!(!same("correct horse", "correct hors"));
        assert!(!same("", "x"));
    }
}
