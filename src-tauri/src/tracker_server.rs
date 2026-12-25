use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, RawQuery, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use parking_lot::Mutex;
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::manager::Manager;

pub const ANNOUNCE_EVERY: Duration = Duration::from_secs(1800);
const MIN_ANNOUNCE: Duration = Duration::from_secs(60);
const FORGET_AFTER: Duration = Duration::from_secs(3900);
const MAX_TORRENTS: usize = 20_000;
const MAX_PEERS: usize = 4_000;
const DEFAULT_WANT: usize = 50;
const MAX_WANT: usize = 200;

#[derive(Clone, Copy)]
struct Peer {
    addr: SocketAddr,
    seed: bool,
    seen: Instant,
}

#[derive(Default)]
pub struct Swarms {
    torrents: HashMap<[u8; 20], Swarm>,
    pub announces: u64,
}

#[derive(Default)]
struct Swarm {
    peers: HashMap<[u8; 20], Peer>,
    completed: u64,
}

#[derive(Debug, PartialEq)]
pub struct Announce {
    pub info_hash: [u8; 20],
    pub peer_id: [u8; 20],
    pub port: u16,
    pub left: Option<u64>,
    pub event: Option<String>,
    pub numwant: Option<usize>,
    pub compact: bool,
}

#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TrackerStatus {
    pub running: bool,
    pub port: u16,
    pub torrents: usize,
    pub peers: usize,
    pub error: Option<String>,
}

#[derive(Default)]
struct Shared {
    cancel: Option<CancellationToken>,
    generation: u64,
    status: TrackerStatus,
}

static SHARED: std::sync::LazyLock<Mutex<Shared>> =
    std::sync::LazyLock::new(|| Mutex::new(Shared::default()));

pub fn status() -> TrackerStatus {
    SHARED.lock().status.clone()
}

fn unhex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

pub fn percent_decode(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => {
                let hi = unhex(*b.get(i + 1)?)?;
                let lo = unhex(*b.get(i + 2)?)?;
                out.push(hi << 4 | lo);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    Some(out)
}

fn id20(v: &[u8]) -> Option<[u8; 20]> {
    v.try_into().ok()
}

pub fn parse_announce(query: &str) -> Result<Announce, &'static str> {
    let mut info_hash = None;
    let mut peer_id = None;
    let mut port = None;
    let mut left = None;
    let mut event = None;
    let mut numwant = None;
    let mut compact = true;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let Some(v) = percent_decode(v) else {
            return Err("bad encoding");
        };
        match k {
            "info_hash" => info_hash = Some(id20(&v).ok_or("info_hash must be 20 bytes")?),
            "peer_id" => peer_id = Some(id20(&v).ok_or("peer_id must be 20 bytes")?),
            "port" => {
                port = Some(
                    std::str::from_utf8(&v)
                        .ok()
                        .and_then(|p| p.parse::<u16>().ok())
                        .filter(|p| *p != 0)
                        .ok_or("bad port")?,
                )
            }
            "left" => left = std::str::from_utf8(&v).ok().and_then(|p| p.parse().ok()),
            "event" => {
                event = std::str::from_utf8(&v)
                    .ok()
                    .filter(|e| !e.is_empty())
                    .map(str::to_string)
            }
            "numwant" => numwant = std::str::from_utf8(&v).ok().and_then(|p| p.parse().ok()),
            "compact" => compact = v.as_slice() != b"0",
            _ => {}
        }
    }
    Ok(Announce {
        info_hash: info_hash.ok_or("missing info_hash")?,
        peer_id: peer_id.ok_or("missing peer_id")?,
        port: port.ok_or("missing port")?,
        left,
        event,
        numwant,
        compact,
    })
}

fn bstr(out: &mut Vec<u8>, b: &[u8]) {
    out.extend_from_slice(b.len().to_string().as_bytes());
    out.push(b':');
    out.extend_from_slice(b);
}

fn bint(out: &mut Vec<u8>, n: u64) {
    out.push(b'i');
    out.extend_from_slice(n.to_string().as_bytes());
    out.push(b'e');
}

pub fn failure(reason: &str) -> Vec<u8> {
    let mut out = b"d".to_vec();
    bstr(&mut out, b"failure reason");
    bstr(&mut out, reason.as_bytes());
    out.push(b'e');
    out
}

impl Swarms {
    fn forget_old(&mut self, now: Instant) {
        for swarm in self.torrents.values_mut() {
            swarm
                .peers
                .retain(|_, p| now.duration_since(p.seen) < FORGET_AFTER);
        }
        self.torrents
            .retain(|_, s| !s.peers.is_empty() || s.completed > 0);
        if self.torrents.len() > MAX_TORRENTS {
            let mut quiet: Vec<([u8; 20], usize)> = self
                .torrents
                .iter()
                .map(|(k, s)| (*k, s.peers.len()))
                .collect();
            quiet.sort_by_key(|(_, n)| *n);
            for (k, _) in quiet.into_iter().take(self.torrents.len() - MAX_TORRENTS) {
                self.torrents.remove(&k);
            }
        }
    }

    pub fn counts(&self) -> (usize, usize) {
        (
            self.torrents.len(),
            self.torrents.values().map(|s| s.peers.len()).sum(),
        )
    }

    pub fn announce(&mut self, from: IpAddr, a: &Announce, now: Instant) -> Vec<u8> {
        self.announces += 1;
        if !self.torrents.contains_key(&a.info_hash) && self.torrents.len() >= MAX_TORRENTS {
            self.forget_old(now);
            if self.torrents.len() >= MAX_TORRENTS {
                return failure("this tracker is full, try again later");
            }
        }
        let addr = SocketAddr::new(from, a.port);
        let swarm = self.torrents.entry(a.info_hash).or_default();
        let seed = a.left == Some(0);
        match a.event.as_deref() {
            Some("stopped") => {
                swarm.peers.remove(&a.peer_id);
            }
            event => {
                if event == Some("completed") {
                    swarm.completed += 1;
                }
                if swarm.peers.len() >= MAX_PEERS && !swarm.peers.contains_key(&a.peer_id) {
                    swarm
                        .peers
                        .retain(|_, p| now.duration_since(p.seen) < FORGET_AFTER);
                }
                if swarm.peers.len() < MAX_PEERS || swarm.peers.contains_key(&a.peer_id) {
                    swarm.peers.insert(
                        a.peer_id,
                        Peer {
                            addr,
                            seed,
                            seen: now,
                        },
                    );
                }
            }
        }
        let complete = swarm.peers.values().filter(|p| p.seed).count() as u64;
        let incomplete = swarm.peers.len() as u64 - complete;
        let want = a.numwant.unwrap_or(DEFAULT_WANT).min(MAX_WANT);
        let (mut v4, mut v6) = (Vec::new(), Vec::new());
        let mut given = 0;
        for (id, p) in swarm.peers.iter() {
            if given >= want {
                break;
            }
            if *id == a.peer_id || (seed && p.seed) {
                continue;
            }
            match p.addr {
                SocketAddr::V4(s) => {
                    v4.extend_from_slice(&s.ip().octets());
                    v4.extend_from_slice(&s.port().to_be_bytes());
                }
                SocketAddr::V6(s) => {
                    v6.extend_from_slice(&s.ip().octets());
                    v6.extend_from_slice(&s.port().to_be_bytes());
                }
            }
            given += 1;
        }
        let mut out = b"d".to_vec();
        bstr(&mut out, b"complete");
        bint(&mut out, complete);
        bstr(&mut out, b"incomplete");
        bint(&mut out, incomplete);
        bstr(&mut out, b"interval");
        bint(&mut out, ANNOUNCE_EVERY.as_secs());
        bstr(&mut out, b"min interval");
        bint(&mut out, MIN_ANNOUNCE.as_secs());
        bstr(&mut out, b"peers");
        bstr(&mut out, &v4);
        bstr(&mut out, b"peers6");
        bstr(&mut out, &v6);
        out.push(b'e');
        out
    }

    pub fn scrape(&self, hashes: &[[u8; 20]]) -> Vec<u8> {
        let mut out = b"d".to_vec();
        bstr(&mut out, b"files");
        out.push(b'd');
        let mut sorted: Vec<&[u8; 20]> = hashes.iter().collect();
        sorted.sort();
        sorted.dedup();
        for h in sorted {
            let Some(s) = self.torrents.get(h) else {
                continue;
            };
            let complete = s.peers.values().filter(|p| p.seed).count() as u64;
            bstr(&mut out, h);
            out.push(b'd');
            bstr(&mut out, b"complete");
            bint(&mut out, complete);
            bstr(&mut out, b"downloaded");
            bint(&mut out, s.completed);
            bstr(&mut out, b"incomplete");
            bint(&mut out, s.peers.len() as u64 - complete);
            out.push(b'e');
        }
        out.push(b'e');
        out.push(b'e');
        out
    }
}

type Shared2 = Arc<Mutex<Swarms>>;

fn bencoded(body: Vec<u8>) -> Response {
    let mut r = (StatusCode::OK, body).into_response();
    r.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain"));
    r
}

fn real_ip(addr: SocketAddr) -> IpAddr {
    match addr.ip() {
        IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .map(IpAddr::V4)
            .unwrap_or(IpAddr::V6(v6)),
        ip => ip,
    }
}

async fn announce(
    State(swarms): State<Shared2>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    RawQuery(query): RawQuery,
) -> Response {
    let query = query.unwrap_or_default();
    if query.len() > 4096 {
        return bencoded(failure("request too long"));
    }
    match parse_announce(&query) {
        Ok(a) => {
            let body = swarms.lock().announce(real_ip(from), &a, Instant::now());
            bencoded(body)
        }
        Err(e) => bencoded(failure(e)),
    }
}

async fn scrape(State(swarms): State<Shared2>, RawQuery(query): RawQuery) -> Response {
    let query = query.unwrap_or_default();
    if query.len() > 16_384 {
        return bencoded(failure("request too long"));
    }
    let hashes: Vec<[u8; 20]> = query
        .split('&')
        .filter_map(|p| p.strip_prefix("info_hash="))
        .filter_map(percent_decode)
        .filter_map(|v| id20(&v))
        .take(100)
        .collect();
    bencoded(swarms.lock().scrape(&hashes))
}

pub fn router(swarms: Shared2) -> Router {
    Router::new()
        .route("/announce", get(announce))
        .route("/scrape", get(scrape))
        .with_state(swarms)
}

pub fn restart(mgr: Arc<Manager>) {
    let settings = mgr.settings();
    let token = CancellationToken::new();
    {
        let mut shared = SHARED.lock();
        if let Some(old) = shared.cancel.replace(token.clone()) {
            old.cancel();
        }
        shared.generation += 1;
        shared.status = TrackerStatus {
            port: settings.torrent_tracker_port,
            ..Default::default()
        };
    }
    if !settings.torrent_embedded_tracker {
        return;
    }
    let generation = SHARED.lock().generation;
    tauri::async_runtime::spawn(serve(
        settings.torrent_tracker_port,
        settings.torrent_tracker_forward,
        token,
        generation,
    ));
}

fn listen_everywhere(port: u16) -> std::io::Result<tokio::net::TcpListener> {
    use socket2::{Domain, Protocol, Socket, Type};
    let dual = (|| {
        let s = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))?;
        s.set_only_v6(false)?;
        s.set_reuse_address(true)?;
        s.bind(&SocketAddr::from(([0u16; 8], port)).into())?;
        s.listen(1024)?;
        Ok::<_, std::io::Error>(s)
    })();
    let socket = match dual {
        Ok(s) => s,
        Err(_) => {
            let s = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
            s.set_reuse_address(true)?;
            s.bind(&SocketAddr::from(([0u8; 4], port)).into())?;
            s.listen(1024)?;
            s
        }
    };
    socket.set_nonblocking(true)?;
    tokio::net::TcpListener::from_std(socket.into())
}

async fn serve(port: u16, forward: bool, cancel: CancellationToken, generation: u64) {
    tokio::time::sleep(Duration::from_millis(150)).await;
    let listener = match listen_everywhere(port) {
        Ok(l) => l,
        Err(e) => {
            let mut shared = SHARED.lock();
            if shared.generation == generation {
                shared.status.error = Some(format!("could not listen on port {port}: {e}"));
            }
            return;
        }
    };
    let swarms: Shared2 = Arc::new(Mutex::new(Swarms::default()));
    {
        let mut shared = SHARED.lock();
        if cancel.is_cancelled() || shared.generation != generation {
            return;
        }
        shared.status.running = true;
        shared.status.error = None;
    }
    if forward {
        let cancel = cancel.clone();
        tauri::async_runtime::spawn(async move {
            match librqbit_upnp::UpnpPortForwarder::new(vec![port], None, None) {
                Ok(pf) => {
                    tokio::select! {
                        _ = pf.run_forever() => {},
                        _ = cancel.cancelled() => {},
                    }
                }
                Err(e) => tracing::warn!("could not forward the tracker port: {e:#}"),
            }
        });
    }
    let counter = {
        let swarms = swarms.clone();
        let cancel = cancel.clone();
        async move {
            let mut tick = tokio::time::interval(Duration::from_secs(60));
            loop {
                tokio::select! {
                    _ = tick.tick() => {},
                    _ = cancel.cancelled() => return,
                }
                let (torrents, peers) = {
                    let mut s = swarms.lock();
                    s.forget_old(Instant::now());
                    s.counts()
                };
                let mut shared = SHARED.lock();
                if shared.generation == generation {
                    shared.status.torrents = torrents;
                    shared.status.peers = peers;
                }
            }
        }
    };
    tauri::async_runtime::spawn(counter);
    let app = router(swarms).into_make_service_with_connect_info::<SocketAddr>();
    let stop = cancel.clone();
    if let Err(e) = axum::serve(listener, app)
        .with_graceful_shutdown(async move { stop.cancelled().await })
        .await
    {
        let mut shared = SHARED.lock();
        if shared.generation == generation {
            shared.status.error = Some(e.to_string());
        }
    }
    let mut shared = SHARED.lock();
    if shared.generation == generation {
        shared.status.running = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc(b: &[u8]) -> String {
        b.iter().map(|c| format!("%{c:02X}")).collect()
    }

    fn q(hash: u8, peer: u8, port: u16, left: u64, event: &str) -> Announce {
        parse_announce(&format!(
            "info_hash={}&peer_id={}&port={port}&uploaded=0&downloaded=0&left={left}&compact=1{}",
            enc(&[hash; 20]),
            enc(&[peer; 20]),
            if event.is_empty() {
                String::new()
            } else {
                format!("&event={event}")
            }
        ))
        .unwrap()
    }

    fn peers_in(body: &[u8]) -> Vec<SocketAddr> {
        let s = body;
        let key = b"5:peers";
        let at = s.windows(key.len()).position(|w| w == key).unwrap() + key.len();
        let colon = at + s[at..].iter().position(|c| *c == b':').unwrap();
        let len: usize = std::str::from_utf8(&s[at..colon]).unwrap().parse().unwrap();
        s[colon + 1..colon + 1 + len]
            .chunks(6)
            .map(|c| SocketAddr::from(([c[0], c[1], c[2], c[3]], u16::from_be_bytes([c[4], c[5]]))))
            .collect()
    }

    #[test]
    fn announce_queries_are_read_from_raw_bytes() {
        let a = q(0xAB, 0x2D, 6881, 100, "started");
        assert_eq!(a.info_hash, [0xAB; 20]);
        assert_eq!(a.peer_id, [0x2D; 20]);
        assert_eq!(a.port, 6881);
        assert_eq!(a.left, Some(100));
        assert_eq!(a.event.as_deref(), Some("started"));
        assert!(parse_announce("peer_id=x&port=1").is_err());
        assert!(parse_announce(&format!(
            "info_hash={}&peer_id={}&port=0",
            enc(&[1; 20]),
            enc(&[2; 20])
        ))
        .is_err());
        assert!(parse_announce(&format!(
            "info_hash={}&peer_id={}&port=5",
            enc(&[1; 19]),
            enc(&[2; 20])
        ))
        .is_err());
        assert!(parse_announce("info_hash=%G1").is_err());
    }

    #[test]
    fn peers_find_each_other_and_seeds_are_counted() {
        let mut s = Swarms::default();
        let now = Instant::now();
        let first = s.announce(
            "10.0.0.1".parse().unwrap(),
            &q(1, 1, 1001, 0, "started"),
            now,
        );
        assert!(
            peers_in(&first).is_empty(),
            "the first peer gets nobody back, not itself"
        );
        assert!(first.starts_with(b"d8:completei1e10:incompletei0e8:intervali1800e"));
        let second = s.announce(
            "10.0.0.2".parse().unwrap(),
            &q(1, 2, 1002, 50, "started"),
            now,
        );
        assert_eq!(peers_in(&second), vec!["10.0.0.1:1001".parse().unwrap()]);
        let other = s.announce("10.0.0.3".parse().unwrap(), &q(9, 3, 1003, 50, ""), now);
        assert!(peers_in(&other).is_empty(), "torrents do not mix");
        let seed_view = s.announce("10.0.0.1".parse().unwrap(), &q(1, 1, 1001, 0, ""), now);
        assert_eq!(peers_in(&seed_view), vec!["10.0.0.2:1002".parse().unwrap()]);
        s.announce(
            "10.0.0.2".parse().unwrap(),
            &q(1, 2, 1002, 0, "completed"),
            now,
        );
        let scraped = s.scrape(&[[1; 20]]);
        let mut want = b"d5:filesd20:".to_vec();
        want.extend_from_slice(&[1; 20]);
        want.extend_from_slice(b"d8:completei2e10:downloadedi1e10:incompletei0eeee");
        assert_eq!(scraped, want);
        s.announce(
            "10.0.0.2".parse().unwrap(),
            &q(1, 2, 1002, 0, "stopped"),
            now,
        );
        assert_eq!(s.counts(), (2, 2));
    }

    #[test]
    fn quiet_peers_are_forgotten_and_lists_stay_small() {
        let mut s = Swarms::default();
        let start = Instant::now();
        for i in 0..250u32 {
            let mut a = q(4, 0, 2000, 10, "");
            a.peer_id[..4].copy_from_slice(&i.to_be_bytes());
            s.announce(IpAddr::from([10, 1, (i >> 8) as u8, i as u8]), &a, start);
        }
        let mut ask = q(4, 0xEE, 3000, 10, "");
        ask.numwant = Some(10_000);
        let got = peers_in(&s.announce("10.9.9.9".parse().unwrap(), &ask, start));
        assert_eq!(
            got.len(),
            MAX_WANT,
            "nobody gets more than {MAX_WANT} peers at once"
        );
        s.forget_old(start + FORGET_AFTER + Duration::from_secs(1));
        assert_eq!(s.counts(), (0, 0), "peers that stop announcing are dropped");
    }

    #[test]
    fn failures_are_bencoded() {
        assert_eq!(failure("no"), b"d14:failure reason2:noe".to_vec());
    }
}
