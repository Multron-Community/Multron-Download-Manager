use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use futures::{SinkExt, StreamExt};
use parking_lot::{Mutex, RwLock};
use serde_json::{Value, json};
use str0m::{
    Candidate, Event, IceConnectionState, Input, Output, Rtc,
    change::{SdpAnswer, SdpOffer},
    channel::ChannelId,
    net::{Protocol, Receive},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, DuplexStream},
    net::{TcpStream, UdpSocket},
    sync::{mpsc, oneshot},
};
use tokio_tungstenite::tungstenite::{Message, protocol::WebSocketConfig};
use tokio_util::sync::CancellationToken;
use tracing::debug;
use url::Url;

const PREFIX: [u8; 6] = [0xfd, 0x77, 0x72, 0x74, 0x63, 0x70];
const OFFERS: usize = 5;
const MAX_OFFERS: usize = 15;
const MAX_CONNECTIONS: usize = 200;
const OPEN_TIMEOUT: Duration = Duration::from_secs(60);
const CHUNK: usize = 16 * 1024;
const PIPE: usize = 256 * 1024;
const MAX_WAITING: usize = 2 * 1024 * 1024;
const SEND_BUFFER: usize = 1024 * 1024;
const PING_EVERY: Duration = Duration::from_secs(45);

type Ready = (SocketAddr, DuplexStream);
pub(crate) type Allowed = Arc<dyn Fn(IpAddr) -> bool + Send + Sync>;
pub(crate) type OnPeer = Arc<dyn Fn(SocketAddr, DuplexStream) + Send + Sync>;

static ENABLED: AtomicBool = AtomicBool::new(false);
static STUN: LazyLock<RwLock<String>> = LazyLock::new(Default::default);
static NAMES: LazyLock<RwLock<HashMap<IpAddr, SocketAddr>>> = LazyLock::new(Default::default);
static OPEN: AtomicUsize = AtomicUsize::new(0);

pub fn set_webtorrent(enabled: bool, stun: &str) {
    ENABLED.store(enabled, Ordering::Relaxed);
    *STUN.write() = stun.trim().to_string();
}

pub fn webtorrent_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn is_webtorrent_url(url: &Url) -> bool {
    matches!(url.scheme(), "ws" | "wss")
}

pub fn is_webrtc_address(addr: &SocketAddr) -> bool {
    matches!(addr.ip(), IpAddr::V6(ip) if ip.octets()[..6] == PREFIX)
}

pub fn webrtc_name(addr: &SocketAddr) -> Option<SocketAddr> {
    NAMES.read().get(&addr.ip()).copied()
}

pub(crate) fn addresses_of(real: &HashSet<IpAddr>) -> Vec<IpAddr> {
    NAMES
        .read()
        .iter()
        .filter(|(_, at)| real.contains(&at.ip()))
        .map(|(ip, _)| *ip)
        .collect()
}

struct Slot(IpAddr);

impl Slot {
    fn take() -> Option<Self> {
        let taken = OPEN.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            (n < MAX_CONNECTIONS).then_some(n + 1)
        });
        taken.ok()?;
        let mut octets = [0u8; 16];
        octets[..6].copy_from_slice(&PREFIX);
        octets[6..].copy_from_slice(&rand::random::<[u8; 10]>());
        Some(Self(Ipv6Addr::from(octets).into()))
    }

    fn address(&self) -> SocketAddr {
        SocketAddr::new(self.0, 1)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        NAMES.write().remove(&self.0);
        OPEN.fetch_sub(1, Ordering::Relaxed);
    }
}

pub(crate) struct WebNode {
    ready: Mutex<HashMap<SocketAddr, DuplexStream>>,
    allowed: RwLock<Option<Allowed>>,
    on_peer: RwLock<Option<OnPeer>>,
    usable: bool,
}

impl std::fmt::Debug for WebNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "WebNode(usable: {})", self.usable)
    }
}

impl WebNode {
    pub(crate) fn new(usable: bool) -> Arc<Self> {
        Arc::new(Self {
            ready: Default::default(),
            allowed: Default::default(),
            on_peer: Default::default(),
            usable,
        })
    }

    pub(crate) fn set_handlers(&self, allowed: Allowed, on_peer: OnPeer) {
        *self.allowed.write() = Some(allowed);
        *self.on_peer.write() = Some(on_peer);
    }

    fn guard(self: &Arc<Self>) -> Allowed {
        let node = self.clone();
        Arc::new(move |ip| node.allowed.read().as_ref().is_some_and(|ok| ok(ip)))
    }

    pub(crate) fn connect(&self, addr: &SocketAddr) -> anyhow::Result<DuplexStream> {
        self.ready
            .lock()
            .remove(addr)
            .context("this WebRTC peer is gone")
    }

    pub(crate) fn tracker(self: &Arc<Self>) -> Option<tracker_comms::WebTorrentTracker> {
        if !self.usable || !webtorrent_enabled() {
            return None;
        }
        let node = self.clone();
        Some(Arc::new(move |request| {
            let node = node.clone();
            Box::pin(async move { node.talk(request).await })
        }))
    }

    async fn park(self: Arc<Self>, peer: Ready, tell: mpsc::Sender<SocketAddr>) {
        let (addr, stream) = peer;
        self.ready.lock().insert(addr, stream);
        let _ = tell.send(addr).await;
        tokio::time::sleep(OPEN_TIMEOUT).await;
        self.ready.lock().remove(&addr);
    }

    async fn talk(
        self: Arc<Self>,
        mut request: tracker_comms::WebTorrentRequest,
    ) -> anyhow::Result<()> {
        let cancel = CancellationToken::new();
        let _stop = cancel.clone().drop_guard();
        let url = request.url.clone();
        let socket = tokio::time::timeout(Duration::from_secs(20), open_socket(&url))
            .await
            .context("the tracker does not answer")??;
        let (mut to_tracker, mut from_tracker) = socket.split();
        let (say, mut said) = mpsc::channel::<Value>(32);
        let mut waiting: HashMap<String, (Instant, oneshot::Sender<SdpAnswer>)> = HashMap::new();
        let mut ping = tokio::time::interval(PING_EVERY);
        let info_hash = binary(&request.info_hash.0);
        let peer_id = binary(&request.peer_id.0);
        loop {
            tokio::select! {
                stats = request.announces.recv() => {
                    let Some(stats) = stats else { return Ok(()) };
                    waiting.retain(|_, (since, tx)| since.elapsed() < OPEN_TIMEOUT && !tx.is_closed());
                    let wanted = OFFERS.min(MAX_OFFERS.saturating_sub(waiting.len()));
                    let made = futures::future::join_all(
                        (0..wanted).map(|_| Pending::offer()),
                    ).await;
                    let mut offers = Vec::new();
                    for (sdp, pending) in made.into_iter().filter_map(|o| {
                        o.inspect_err(|e| debug!("no WebRTC offer: {e:#}")).ok()
                    }) {
                        let id = binary(&rand::random::<[u8; 20]>());
                        let (tx, rx) = oneshot::channel();
                        waiting.insert(id.clone(), (Instant::now(), tx));
                        offers.push(json!({"offer": {"type": "offer", "sdp": sdp}, "offer_id": id}));
                        let node = self.clone();
                        let tell = request.peers.clone();
                        let cancel = cancel.clone();
                        tokio::spawn(async move {
                                                        let (opened, open) = oneshot::channel();
                            let work = pending.run(Some(rx), node.guard(), opened, cancel);
                            let keep = async {
                                if let Ok(peer) = open.await {
                                    tokio::spawn(node.park(peer, tell));
                                }
                            };
                            let (done, ()) = tokio::join!(work, keep);
                            if let Err(e) = done {
                                debug!("WebRTC: {e:#}");
                            }
                        });
                    }
                    let mut message = json!({
                        "action": "announce",
                        "info_hash": info_hash,
                        "peer_id": peer_id,
                        "uploaded": stats.uploaded,
                        "downloaded": stats.downloaded,
                        "left": stats.left,
                        "numwant": offers.len(),
                        "offers": offers,
                    });
                    if let Some(event) = stats.event {
                        message["event"] = json!(event);
                    }
                    to_tracker.send(Message::text(message.to_string())).await?;
                }
                text = said.recv() => {
                    let Some(text) = text else { return Ok(()) };
                    to_tracker.send(Message::text(text.to_string())).await?;
                }
                _ = ping.tick() => to_tracker.send(Message::Ping(Default::default())).await?,
                got = from_tracker.next() => {
                    let message = got.context("the tracker closed the connection")??;
                    let text = match message {
                        Message::Text(t) => t.to_string(),
                        Message::Binary(b) => String::from_utf8_lossy(&b).into_owned(),
                        Message::Close(_) => bail!("the tracker closed the connection"),
                        _ => continue,
                    };
                    let Ok(value) = serde_json::from_str::<Value>(&text) else {
                        continue;
                    };
                    if value["info_hash"].as_str().is_some_and(|h| h != info_hash) {
                        continue;
                    }
                    if let Some(reason) = value["failure reason"].as_str() {
                        bail!("tracker returned failure. Failure reason: {reason}");
                    }
                    if let Some(secs) = value["interval"].as_u64() {
                        let _ = request.interval.send(Some(Duration::from_secs(secs)));
                    }
                    if value["peer_id"].as_str() == Some(peer_id.as_str()) {
                        continue;
                    }
                    let offer_id = value["offer_id"].as_str().unwrap_or_default();
                    if let Some(sdp) = value["answer"]["sdp"].as_str() {
                        if let Some((_, tx)) = waiting.remove(offer_id) {
                            match SdpAnswer::from_sdp_string(&clean_sdp(sdp)) {
                                Ok(answer) => { let _ = tx.send(answer); }
                                Err(e) => debug!("bad WebRTC answer: {e}"),
                            }
                        }
                    } else if let (Some(sdp), Some(from)) =
                        (value["offer"]["sdp"].as_str(), value["peer_id"].as_str())
                    {
                        let offer = match SdpOffer::from_sdp_string(&clean_sdp(sdp)) {
                            Ok(o) => o,
                            Err(e) => {
                                debug!("bad WebRTC offer: {e}");
                                continue;
                            }
                        };
                        let reply = json!({
                            "action": "announce",
                            "info_hash": info_hash,
                            "peer_id": peer_id,
                            "to_peer_id": from,
                            "offer_id": offer_id,
                        });
                        tokio::spawn(self.clone().answer(offer, reply, say.clone(), cancel.clone()));
                    }
                }
            }
        }
    }

    async fn answer(
        self: Arc<Self>,
        offer: SdpOffer,
        mut reply: Value,
        say: mpsc::Sender<Value>,
        cancel: CancellationToken,
    ) {
        let (sdp, pending) = match Pending::answer(offer).await {
            Ok(v) => v,
            Err(e) => {
                debug!("no WebRTC answer: {e:#}");
                return;
            }
        };
        reply["answer"] = json!({"type": "answer", "sdp": sdp});
        if say.send(reply).await.is_err() {
            return;
        }
        let (opened, open) = oneshot::channel();
        let keep = async {
            if let Ok((addr, stream)) = open.await
                && let Some(on_peer) = self.on_peer.read().clone()
            {
                on_peer(addr, stream);
            }
        };
        let (done, ()) = tokio::join!(pending.run(None, self.guard(), opened, cancel), keep);
        if let Err(e) = done {
            debug!("WebRTC: {e:#}");
        }
    }
}

fn binary(bytes: &[u8]) -> String {
    bytes.iter().map(|b| *b as char).collect()
}

fn clean_sdp(sdp: &str) -> String {
    let mut out = String::with_capacity(sdp.len());
    for line in sdp.lines() {
        if line.starts_with("a=candidate:") {
            let words: Vec<&str> = line.split_ascii_whitespace().collect();
            let usable = words.get(4).is_some_and(|a| a.parse::<IpAddr>().is_ok())
                && words.get(2).is_some_and(|p| p.eq_ignore_ascii_case("udp"));
            if !usable {
                continue;
            }
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    out
}

trait Stream: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + Unpin {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + Unpin> Stream for T {}

async fn open_socket(
    url: &Url,
) -> anyhow::Result<tokio_tungstenite::WebSocketStream<Box<dyn Stream>>> {
    use rustls_platform_verifier::BuilderVerifierExt;
    let host = url.host_str().context("the tracker has no host")?;
    let port = url
        .port_or_known_default()
        .context("the tracker has no port")?;
    let tcp = TcpStream::connect((host.trim_matches(['[', ']']), port)).await?;
    let _ = tcp.set_nodelay(true);
    let stream: Box<dyn Stream> = if url.scheme() == "wss" {
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()?
        .with_platform_verifier()?
        .with_no_client_auth();
        let name = rustls::pki_types::ServerName::try_from(host.to_string())?;
        Box::new(
            tokio_rustls::TlsConnector::from(Arc::new(config))
                .connect(name, tcp)
                .await?,
        )
    } else {
        Box::new(tcp)
    };
    let limits = WebSocketConfig::default()
        .max_message_size(Some(1024 * 1024))
        .max_frame_size(Some(1024 * 1024));
    let (socket, _) =
        tokio_tungstenite::client_async_with_config(url.as_str(), stream, Some(limits)).await?;
    Ok(socket)
}

fn local_ip(probe: SocketAddr) -> Option<IpAddr> {
    let bind: IpAddr = match probe {
        SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
        SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
    };
    let socket = std::net::UdpSocket::bind((bind, 0)).ok()?;
    socket.connect(probe).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified()).then_some(ip)
}

pub(crate) fn read_untrusted(data: &[u8]) {
    let text = String::from_utf8_lossy(data);
    let _ = serde_json::from_str::<Value>(&text);
    let clean = clean_sdp(&text);
    let _ = SdpAnswer::from_sdp_string(&clean);
    if let Ok(offer) = SdpOffer::from_sdp_string(&clean) {
        let mut rtc = Rtc::builder()
            .clear_codecs()
            .set_crypto_provider(Arc::new(str0m::crypto::from_feature_flags()))
            .build(Instant::now());
        let _ = rtc.sdp_api().accept_offer(offer);
    }
    if let Some(id) = data.get(8..20).and_then(|id| id.try_into().ok()) {
        let _ = stun_answer(data, id);
    }
}

pub(crate) fn sample_offer() -> String {
    let mut rtc = Rtc::builder()
        .clear_codecs()
        .set_crypto_provider(Arc::new(str0m::crypto::from_feature_flags()))
        .build(Instant::now());
    if let Ok(c) = Candidate::host(([192, 0, 2, 7], 40000).into(), "udp") {
        rtc.add_local_candidate(c);
    }
    let mut change = rtc.sdp_api();
    change.add_channel("sample".to_string());
    change
        .apply()
        .map(|(offer, _)| offer.to_sdp_string())
        .unwrap_or_default()
}

fn stun_request(id: &[u8; 12]) -> [u8; 20] {
    let mut out = [0u8; 20];
    out[1] = 1;
    out[4..8].copy_from_slice(&[0x21, 0x12, 0xa4, 0x42]);
    out[8..].copy_from_slice(id);
    out
}

fn stun_answer(data: &[u8], id: &[u8; 12]) -> Option<SocketAddr> {
    if data.len() < 20 || data[..2] != [1, 1] || data[8..20] != *id {
        return None;
    }
    let mut rest = &data[20..];
    while rest.len() >= 4 {
        let kind = u16::from_be_bytes([rest[0], rest[1]]);
        let len = u16::from_be_bytes([rest[2], rest[3]]) as usize;
        let value = rest.get(4..4 + len)?;
        if kind == 0x0020 && len >= 8 {
            let port = u16::from_be_bytes([value[2], value[3]]) ^ 0x2112;
            let mask = &data[4..20];
            let plain: Vec<u8> = value[4..].iter().zip(mask).map(|(a, b)| a ^ b).collect();
            let ip: IpAddr = match value[1] {
                1 => <[u8; 4]>::try_from(plain.get(..4)?).ok()?.into(),
                2 => <[u8; 16]>::try_from(plain.get(..16)?).ok()?.into(),
                _ => return None,
            };
            return Some(SocketAddr::new(ip, port));
        }
        rest = rest.get(4 + len.next_multiple_of(4)..)?;
    }
    None
}

async fn outside_address(socket: &UdpSocket, server: &str) -> Option<SocketAddr> {
    let v4 = socket.local_addr().ok()?.is_ipv4();
    let at = tokio::net::lookup_host(server)
        .await
        .ok()?
        .find(|a| a.is_ipv4() == v4)?;
    let id = rand::random::<[u8; 12]>();
    let mut buf = [0u8; 1500];
    for wait in [400, 800, 1200] {
        socket.send_to(&stun_request(&id), at).await.ok()?;
        let until = tokio::time::Instant::now() + Duration::from_millis(wait);
        while let Ok(got) = tokio::time::timeout_at(until, socket.recv_from(&mut buf)).await {
            if let Ok((n, from)) = got
                && from == at
                && let Some(addr) = stun_answer(&buf[..n], &id)
            {
                return Some(addr);
            }
        }
    }
    None
}

struct Pending {
    slot: Slot,
    rtc: Rtc,
    offered: Option<str0m::change::SdpPendingOffer>,
    socket: UdpSocket,
    local: SocketAddr,
}

impl Pending {
    async fn prepare() -> anyhow::Result<Self> {
        let slot = Slot::take().context("too many WebRTC connections")?;
        let ip = local_ip(([8, 8, 8, 8], 53).into())
            .or_else(|| {
                local_ip(
                    (
                        Ipv6Addr::new(0x2001, 0x4860, 0x4860, 0, 0, 0, 0, 0x8888),
                        53,
                    )
                        .into(),
                )
            })
            .unwrap_or(Ipv4Addr::LOCALHOST.into());
        let socket = UdpSocket::bind((ip, 0)).await?;
        let local = socket.local_addr()?;
        let mut rtc = Rtc::builder()
            .clear_codecs()
            .set_crypto_provider(Arc::new(str0m::crypto::from_feature_flags()))
            .set_sctp_max_buffered_amount(SEND_BUFFER)
            .build(Instant::now());
        rtc.add_local_candidate(Candidate::host(local, "udp")?);
        let server = STUN.read().clone();
        if !server.is_empty()
            && !ip.is_loopback()
            && let Some(outside) = outside_address(&socket, &server).await
            && outside != local
        {
            rtc.add_local_candidate(Candidate::server_reflexive(outside, local, "udp")?);
        }
        Ok(Self {
            slot,
            rtc,
            offered: None,
            socket,
            local,
        })
    }

    async fn offer() -> anyhow::Result<(String, Self)> {
        let mut this = Self::prepare().await?;
        let mut change = this.rtc.sdp_api();
        change.add_channel(format!("{:016x}", rand::random::<u64>()));
        let (offer, pending) = change.apply().context("no offer was made")?;
        this.offered = Some(pending);
        Ok((offer.to_sdp_string(), this))
    }

    async fn answer(offer: SdpOffer) -> anyhow::Result<(String, Self)> {
        let mut this = Self::prepare().await?;
        let answer = this.rtc.sdp_api().accept_offer(offer)?;
        Ok((answer.to_sdp_string(), this))
    }

    async fn run(
        mut self,
        answer: Option<oneshot::Receiver<SdpAnswer>>,
        allowed: Allowed,
        opened: oneshot::Sender<Ready>,
        cancel: CancellationToken,
    ) -> anyhow::Result<()> {
        let deadline = tokio::time::Instant::now() + OPEN_TIMEOUT;
        if let Some(answer) = answer {
            let answer = tokio::select! {
                a = answer => a.context("nobody took the offer")?,
                _ = cancel.cancelled() => return Ok(()),
                _ = tokio::time::sleep_until(deadline) => return Ok(()),
            };
            let offered = self.offered.take().context("no offer was made")?;
            self.rtc.sdp_api().accept_answer(offered, answer)?;
        }
        let mut opened = Some(opened);
        let mut channel: Option<ChannelId> = None;
        let mut pipe: Option<(
            tokio::io::ReadHalf<DuplexStream>,
            tokio::io::WriteHalf<DuplexStream>,
        )> = None;
        let mut incoming = bytes::BytesMut::new();
        let mut outgoing = vec![0u8; CHUNK];
        let mut held: Option<usize> = None;
        let mut buf = vec![0u8; 2048];
        let mut remote = None;
        loop {
            let timeout = loop {
                match self.rtc.poll_output()? {
                    Output::Timeout(t) => break t,
                    Output::Transmit(t) => {
                        let _ = self.socket.send_to(&t.contents, t.destination).await;
                    }
                    Output::Event(Event::IceConnectionStateChange(
                        IceConnectionState::Disconnected,
                    )) => return Ok(()),
                    Output::Event(Event::ChannelOpen(id, _)) if channel.is_none() => {
                        let at: SocketAddr = remote.context("the peer has no address")?;
                        if !allowed(at.ip().to_canonical()) {
                            bail!("{at} is blocked");
                        }
                        channel = Some(id);
                        let (ours, theirs) = tokio::io::duplex(PIPE);
                        pipe = Some(tokio::io::split(ours));
                        let address = self.slot.address();
                        NAMES.write().insert(address.ip(), at);
                        if let Some(tx) = opened.take()
                            && tx.send((address, theirs)).is_err()
                        {
                            return Ok(());
                        }
                    }
                    Output::Event(Event::ChannelData(d)) if Some(d.id) == channel => {
                        incoming.extend_from_slice(&d.data);
                    }
                    Output::Event(Event::ChannelClose(id)) if Some(id) == channel => {
                        if let Some((_, w)) = pipe.as_mut() {
                            let _ = tokio::time::timeout(
                                Duration::from_secs(5),
                                w.write_all(&incoming),
                            )
                            .await;
                        }
                        return Ok(());
                    }
                    Output::Event(_) => {}
                }
            };
            if !self.rtc.is_alive() {
                return Ok(());
            }
            if let (Some(id), Some(n)) = (channel, held) {
                let mut open = self.rtc.channel(id).context("the channel is gone")?;
                if open.write(true, &outgoing[..n])? {
                    held = None;
                    continue;
                }
            }
            let is_open = pipe.is_some();
            let (reader, writer) = match pipe.as_mut() {
                Some((r, w)) => (Some(r), Some(w)),
                None => (None, None),
            };
            tokio::select! {
                biased;
                _ = cancel.cancelled(), if !is_open => return Ok(()),
                _ = tokio::time::sleep_until(deadline), if !is_open => return Ok(()),
                n = async { writer.expect("open").write(&incoming).await },
                    if is_open && !incoming.is_empty() =>
                {
                    let n = n?;
                    if n == 0 {
                        self.rtc.disconnect();
                        return Ok(());
                    }
                    bytes::Buf::advance(&mut incoming, n);
                }
                got = self.socket.recv_from(&mut buf), if incoming.len() < MAX_WAITING => {
                    let Ok((n, source)) = got else { continue };
                    let Ok(contents) = buf[..n].try_into() else { continue };
                    let input = Input::Receive(
                        Instant::now(),
                        Receive { proto: Protocol::Udp, source, destination: self.local, contents },
                    );
                    if self.rtc.accepts(&input) {
                        remote = Some(source);
                        self.rtc.handle_input(input)?;
                    }
                }
                n = async { reader.expect("open").read(&mut outgoing).await },
                    if is_open && held.is_none() =>
                {
                    match n {
                        Ok(n) if n > 0 => held = Some(n),
                        _ => {
                            self.rtc.disconnect();
                            return Ok(());
                        }
                    }
                }
                _ = tokio::time::sleep_until(timeout.into()) => {
                    self.rtc.handle_input(Input::Timeout(Instant::now()))?;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_and_tcp_candidates_are_left_out() {
        let sdp = "v=0\r\na=candidate:1 1 udp 2113937151 0a1b.local 5000 typ host\r\na=candidate:2 1 udp 1677729535 1.2.3.4 5001 typ srflx raddr 0.0.0.0 rport 0\r\na=candidate:3 1 tcp 1 1.2.3.4 9 typ host tcptype active\r\na=end-of-candidates\r\n";
        let clean = clean_sdp(sdp);
        assert!(!clean.contains(".local"));
        assert!(!clean.contains("tcptype"));
        assert!(clean.contains("1.2.3.4 5001"));
        assert!(clean.ends_with("a=end-of-candidates\r\n"));
    }

    #[test]
    fn stun_answers_are_read_and_foreign_ones_ignored() {
        let id = [9u8; 12];
        let request = stun_request(&id);
        assert_eq!(request.len(), 20);
        let mut answer = vec![1, 1, 0, 12, 0x21, 0x12, 0xa4, 0x42];
        answer.extend_from_slice(&id);
        answer.extend_from_slice(&[0, 0x20, 0, 8, 0, 1]);
        answer.extend_from_slice(&(5000u16 ^ 0x2112).to_be_bytes());
        answer.extend_from_slice(&[1 ^ 0x21, 2 ^ 0x12, 3 ^ 0xa4, 4 ^ 0x42]);
        assert_eq!(
            stun_answer(&answer, &id),
            Some("1.2.3.4:5000".parse().unwrap())
        );
        assert_eq!(stun_answer(&answer, &[8; 12]), None);
        for cut in 0..answer.len() {
            assert_eq!(stun_answer(&answer[..cut], &id), None);
        }
    }

    #[test]
    fn binary_strings_keep_every_byte() {
        let all: Vec<u8> = (0..=255).collect();
        let text = binary(&all);
        assert_eq!(text.chars().count(), 256);
        assert_eq!(
            text.chars().map(|c| c as u32 as u8).collect::<Vec<_>>(),
            all
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn two_peers_exchange_data_over_webrtc() {
        let (sdp, first) = Pending::offer().await.unwrap();
        let offer = SdpOffer::from_sdp_string(&clean_sdp(&sdp)).unwrap();
        let (sdp, second) = Pending::answer(offer).await.unwrap();
        let answer = SdpAnswer::from_sdp_string(&clean_sdp(&sdp)).unwrap();
        let (tx, rx) = oneshot::channel();
        tx.send(answer).ok().unwrap();
        let (a_open, a) = oneshot::channel();
        let (b_open, b) = oneshot::channel();
        let never = CancellationToken::new();
        tokio::spawn(first.run(Some(rx), Arc::new(|_| true), a_open, never.clone()));
        tokio::spawn(second.run(None, Arc::new(|_| true), b_open, never));
        let wait = Duration::from_secs(20);
        let (addr, mut a) = tokio::time::timeout(wait, a).await.unwrap().unwrap();
        let (_, mut b) = tokio::time::timeout(wait, b).await.unwrap().unwrap();
        assert!(is_webrtc_address(&addr));
        assert!(webrtc_name(&addr).is_some());
        let data: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        let copy = data.clone();
        let sender = tokio::spawn(async move {
            a.write_all(&copy).await.unwrap();
            let mut back = [0u8; 4];
            a.read_exact(&mut back).await.unwrap();
            back
        });
        let mut got = vec![0u8; data.len()];
        tokio::time::timeout(Duration::from_secs(40), b.read_exact(&mut got))
            .await
            .expect("the data arrived in time")
            .unwrap();
        assert!(got == data, "the data changed on the way");
        b.write_all(b"done").await.unwrap();
        assert_eq!(&sender.await.unwrap(), b"done");
    }
}
