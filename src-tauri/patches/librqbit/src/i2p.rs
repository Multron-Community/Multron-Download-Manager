use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, Ipv6Addr, SocketAddr},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, bail};
use base64::{
    Engine,
    alphabet::Alphabet,
    engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig},
};
use bencode::BencodeValue;
use buffers::ByteBuf;
use parking_lot::RwLock;
use sha2::Digest;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};
use url::Url;

pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(90);
pub(crate) const READ_WRITE_TIMEOUT: Duration = Duration::from_secs(60);
const PEER_PORT: u16 = 6881;
const PREFIX: [u8; 6] = [0xfd, 0x69, 0x32, 0x70, 0x73, 0x70];
const MAX_LINE: usize = 8 * 1024;
const MAX_ANSWER: u64 = 2 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct I2pOptions {
    pub host: String,
    pub port: u16,
    pub inbound_quantity: u8,
    pub outbound_quantity: u8,
    pub inbound_length: u8,
    pub outbound_length: u8,
    pub inbound_variance: i8,
    pub outbound_variance: i8,
}

#[derive(Clone, Debug, Default)]
pub struct I2pStatus {
    pub running: bool,
    pub address: Option<String>,
    pub error: Option<String>,
}

#[derive(Default)]
pub(crate) struct I2pNode(RwLock<Option<Sam>>);

impl std::fmt::Debug for I2pNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "I2pNode(connected: {})", self.0.read().is_some())
    }
}

#[derive(Clone)]
struct Sam {
    bridge: (String, u16),
    id: String,
    destination: String,
}

static ENABLED: AtomicBool = AtomicBool::new(false);
static MIXED: AtomicBool = AtomicBool::new(false);
static TORRENTS: LazyLock<RwLock<HashMap<[u8; 20], bool>>> = LazyLock::new(Default::default);
static PEERS: LazyLock<RwLock<HashMap<Ipv6Addr, [u8; 32]>>> = LazyLock::new(Default::default);
static STATUS: LazyLock<RwLock<I2pStatus>> = LazyLock::new(Default::default);

static BASE64: LazyLock<GeneralPurpose> = LazyLock::new(|| {
    GeneralPurpose::new(
        &Alphabet::new("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-~")
            .expect("the I2P alphabet is valid"),
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    )
});

pub fn set_i2p_mode(enabled: bool, mixed: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
    MIXED.store(mixed, Ordering::Relaxed);
}

fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

fn mixed() -> bool {
    enabled() && MIXED.load(Ordering::Relaxed)
}

pub fn i2p_status() -> I2pStatus {
    STATUS.read().clone()
}

pub fn is_i2p_url(url: &Url) -> bool {
    url.host_str().is_some_and(|h| {
        h.trim_end_matches('.')
            .to_ascii_lowercase()
            .ends_with(".i2p")
    })
}

pub(crate) fn classify<'a>(info_hash: [u8; 20], own_trackers: impl Iterator<Item = &'a str>) {
    let (mut inside, mut outside) = (0, 0);
    for tracker in own_trackers {
        match Url::parse(tracker.trim()) {
            Ok(u) if is_i2p_url(&u) => inside += 1,
            Ok(_) => outside += 1,
            Err(_) => {}
        }
    }
    let mut torrents = TORRENTS.write();
    if inside > 0 {
        let only = torrents.entry(info_hash).or_insert(outside == 0);
        *only |= outside == 0;
    }
}

pub(crate) fn forget(info_hash: &[u8; 20]) {
    TORRENTS.write().remove(info_hash);
}

pub fn i2p_only(info_hash: &[u8; 20]) -> bool {
    match TORRENTS.read().get(info_hash) {
        None => false,
        Some(true) => !mixed(),
        Some(false) => enabled() && !mixed(),
    }
}

fn uses_i2p(info_hash: &[u8; 20]) -> bool {
    enabled() && (mixed() || TORRENTS.read().contains_key(info_hash))
}

pub fn i2p_allows_tracker(info_hash: &[u8; 20], url: &Url) -> bool {
    if is_i2p_url(url) {
        uses_i2p(info_hash) && matches!(url.scheme(), "http")
    } else {
        !i2p_only(info_hash)
    }
}

pub(crate) fn allows_peer(info_hash: &[u8; 20], addr: &SocketAddr) -> bool {
    if is_i2p_address(addr) {
        uses_i2p(info_hash)
    } else {
        !i2p_only(info_hash)
    }
}

pub fn is_i2p_address(addr: &SocketAddr) -> bool {
    matches!(addr.ip(), IpAddr::V6(ip) if ip.octets()[..6] == PREFIX)
}

fn address_of(hash: [u8; 32]) -> SocketAddr {
    let mut octets = [0u8; 16];
    octets[..6].copy_from_slice(&PREFIX);
    octets[6..].copy_from_slice(&hash[..10]);
    let ip = Ipv6Addr::from(octets);
    PEERS.write().insert(ip, hash);
    SocketAddr::new(ip.into(), PEER_PORT)
}

fn base32(data: &[u8]) -> String {
    const LETTERS: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut out = String::new();
    let (mut bits, mut count) = (0u32, 0u32);
    for b in data {
        bits = (bits << 8) | *b as u32;
        count += 8;
        while count >= 5 {
            count -= 5;
            out.push(LETTERS[(bits >> count) as usize & 31] as char);
        }
    }
    if count > 0 {
        out.push(LETTERS[(bits << (5 - count)) as usize & 31] as char);
    }
    out
}

fn unbase32(text: &str) -> Option<[u8; 32]> {
    if text.len() != 52 {
        return None;
    }
    let mut out = Vec::with_capacity(33);
    let (mut bits, mut count) = (0u32, 0u32);
    for c in text.bytes() {
        let v = match c.to_ascii_lowercase() {
            c @ b'a'..=b'z' => c - b'a',
            c @ b'2'..=b'7' => c - b'2' + 26,
            _ => return None,
        };
        bits = (bits << 5) | v as u32;
        count += 5;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    out.try_into().ok()
}

fn name_of(hash: &[u8; 32]) -> String {
    format!("{}.b32.i2p", base32(hash))
}

pub fn i2p_name(addr: &SocketAddr) -> Option<String> {
    let IpAddr::V6(ip) = addr.ip() else {
        return None;
    };
    PEERS.read().get(&ip).map(name_of)
}

fn destination_hash(destination: &str) -> anyhow::Result<[u8; 32]> {
    let raw = BASE64
        .decode(destination)
        .context("the I2P destination is not valid")?;
    if raw.len() < 387 {
        bail!("the I2P destination is too short");
    }
    Ok(sha2::Sha256::digest(&raw).into())
}

fn peer_hash(name: &str) -> Option<[u8; 32]> {
    let name = name.trim();
    let bare = name.strip_suffix(".i2p").unwrap_or(name);
    match bare.strip_suffix(".b32") {
        Some(b32) => unbase32(b32),
        None => destination_hash(bare).ok(),
    }
}

fn check_word(word: &str) -> anyhow::Result<&str> {
    if word.is_empty()
        || !word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'~' | b'=' | b'.' | b'_'))
    {
        bail!("the I2P address has characters that are not allowed");
    }
    Ok(word)
}

async fn read_line(stream: &mut TcpStream) -> anyhow::Result<String> {
    let mut line = Vec::new();
    loop {
        let b = stream
            .read_u8()
            .await
            .context("the I2P router closed the connection")?;
        if b == b'\n' {
            break;
        }
        if line.len() >= MAX_LINE {
            bail!("the I2P router sent a line that is too long");
        }
        line.push(b);
    }
    Ok(String::from_utf8_lossy(&line).trim_end().to_string())
}

fn value_of<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.split_ascii_whitespace()
        .find_map(|w| w.strip_prefix(key)?.strip_prefix('='))
        .map(|v| v.trim_matches('"'))
}

async fn command(stream: &mut TcpStream, text: &str) -> anyhow::Result<String> {
    stream.write_all(text.as_bytes()).await?;
    let line = read_line(stream).await?;
    match value_of(&line, "RESULT") {
        Some("OK") => Ok(line),
        Some(other) => {
            let detail = line
                .split_once("MESSAGE=")
                .map(|(_, m)| format!(": {}", m.trim_matches('"')))
                .unwrap_or_default();
            bail!("the I2P router answered {other}{detail}")
        }
        None => bail!("the program on this port is not an I2P SAM bridge"),
    }
}

async fn bridge(at: &(String, u16)) -> anyhow::Result<TcpStream> {
    let mut stream = tokio::time::timeout(
        Duration::from_secs(10),
        TcpStream::connect((at.0.as_str(), at.1)),
    )
    .await
    .context("the I2P router does not answer")?
    .context("could not reach the I2P router")?;
    let _ = stream.set_nodelay(true);
    tokio::time::timeout(
        Duration::from_secs(15),
        command(&mut stream, "HELLO VERSION MIN=3.0 MAX=3.1\n"),
    )
    .await
    .context("the I2P router does not answer")??;
    Ok(stream)
}

async fn lookup(stream: &mut TcpStream, name: &str) -> anyhow::Result<String> {
    let line = command(
        stream,
        &format!("NAMING LOOKUP NAME={}\n", check_word(name)?),
    )
    .await?;
    let value = value_of(&line, "VALUE").context("the I2P router sent no destination")?;
    Ok(check_word(value)?.to_string())
}

impl I2pNode {
    fn sam(&self) -> anyhow::Result<Sam> {
        self.0
            .read()
            .clone()
            .context("I2P is not connected; turn it on and start your I2P router")
    }

    pub(crate) async fn connect(&self, addr: &SocketAddr) -> anyhow::Result<TcpStream> {
        let name = i2p_name(addr).context("this I2P peer is not known any more")?;
        open_stream(&self.sam()?, &name).await
    }

    pub(crate) fn announcer(self: &Arc<Self>) -> tracker_comms::I2pAnnounce {
        let node = self.clone();
        Arc::new(move |url, query| {
            let sam = node.sam();
            Box::pin(async move { announce(sam?, url, query).await })
        })
    }
}

async fn open_stream(sam: &Sam, name: &str) -> anyhow::Result<TcpStream> {
    tokio::time::timeout(CONNECT_TIMEOUT, async {
        let destination = lookup(&mut bridge(&sam.bridge).await?, name).await?;
        let mut stream = bridge(&sam.bridge).await?;
        command(
            &mut stream,
            &format!(
                "STREAM CONNECT ID={} DESTINATION={destination} SILENT=false\n",
                sam.id
            ),
        )
        .await?;
        Ok(stream)
    })
    .await
    .context("the I2P peer does not answer")?
}

pub(crate) fn read_untrusted(data: &[u8]) {
    if let Ok(body) = body_of(data) {
        let _ = parse_answer(&body, None);
    }
    let known = PEERS.read().len();
    let _ = parse_answer(data, None);
    if known > 100_000 {
        PEERS.write().clear();
    }
    let text = String::from_utf8_lossy(data);
    for line in text.lines() {
        let _ = value_of(line, "RESULT");
        let _ = check_word(line);
        let _ = peer_hash(line);
    }
}

fn body_of(answer: &[u8]) -> anyhow::Result<Vec<u8>> {
    let end = answer
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .context("the I2P tracker sent no HTTP answer")?;
    let head = String::from_utf8_lossy(&answer[..end]).to_ascii_lowercase();
    let status = head.split_ascii_whitespace().nth(1).unwrap_or_default();
    if status != "200" {
        bail!("the I2P tracker answered with status {status}");
    }
    let mut body = &answer[end + 4..];
    if !head
        .lines()
        .any(|l| l.starts_with("transfer-encoding:") && l.contains("chunked"))
    {
        return Ok(body.to_vec());
    }
    let mut out = Vec::new();
    loop {
        let line = body
            .windows(2)
            .position(|w| w == b"\r\n")
            .context("the I2P tracker sent a broken answer")?;
        let size = std::str::from_utf8(&body[..line])
            .ok()
            .and_then(|s| usize::from_str_radix(s.split(';').next()?.trim(), 16).ok())
            .context("the I2P tracker sent a broken answer")?;
        body = &body[line + 2..];
        if size == 0 {
            return Ok(out);
        }
        if size > body.len() {
            bail!("the I2P tracker sent a broken answer");
        }
        out.extend_from_slice(&body[..size]);
        body = body[size..].strip_prefix(b"\r\n").unwrap_or(&body[size..]);
    }
}

fn parse_answer(body: &[u8], own: Option<[u8; 32]>) -> anyhow::Result<tracker_comms::I2pAnswer> {
    let Ok(BencodeValue::Dict(dict)) = bencode::dyn_from_bytes::<ByteBuf>(body) else {
        bail!("the I2P tracker sent something that is not an announce answer");
    };
    if let Some(BencodeValue::Bytes(reason)) = dict.get(&ByteBuf(b"failure reason")) {
        bail!(
            "tracker returned failure. Failure reason: {}",
            String::from_utf8_lossy(reason.0)
        );
    }
    let number = |key: &[u8]| match dict.get(&ByteBuf(key)) {
        Some(BencodeValue::Integer(n)) => u64::try_from(*n).ok(),
        _ => None,
    };
    let mut hashes: HashSet<[u8; 32]> = HashSet::new();
    match dict.get(&ByteBuf(b"peers")) {
        Some(BencodeValue::Bytes(raw)) => {
            hashes.extend(raw.0.as_chunks::<32>().0.iter().copied());
        }
        Some(BencodeValue::List(list)) => {
            for peer in list {
                if let BencodeValue::Dict(peer) = peer
                    && let Some(BencodeValue::Bytes(ip)) = peer.get(&ByteBuf(b"ip"))
                    && let Ok(ip) = std::str::from_utf8(ip.0)
                    && let Some(hash) = peer_hash(ip)
                {
                    hashes.insert(hash);
                }
            }
        }
        _ => {}
    }
    if let Some(own) = own {
        hashes.remove(&own);
    }
    Ok(tracker_comms::I2pAnswer {
        peers: hashes.into_iter().map(address_of).collect(),
        interval: number(b"interval").unwrap_or(1800),
        min_interval: number(b"min interval"),
    })
}

async fn announce(sam: Sam, url: Url, query: String) -> anyhow::Result<tracker_comms::I2pAnswer> {
    if !enabled() || !is_i2p_url(&url) || url.scheme() != "http" {
        bail!("I2P is turned off");
    }
    let host = url.host_str().context("the tracker has no host")?;
    let mut stream = open_stream(&sam, host).await?;
    let extra = url.query().map(|q| format!("&{q}")).unwrap_or_default();
    let request = format!(
        "GET {}?{query}&ip={}.i2p{extra} HTTP/1.1\r\nHost: {host}\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
        url.path(),
        sam.destination
    );
    let answer = tokio::time::timeout(CONNECT_TIMEOUT, async {
        stream.write_all(request.as_bytes()).await?;
        let mut answer = Vec::new();
        stream.take(MAX_ANSWER).read_to_end(&mut answer).await?;
        anyhow::Ok(answer)
    })
    .await
    .context("the I2P tracker does not answer")??;
    parse_answer(&body_of(&answer)?, destination_hash(&sam.destination).ok())
}

async fn open_session(options: &I2pOptions) -> anyhow::Result<(TcpStream, Sam)> {
    let at = (options.host.clone(), options.port);
    let mut control = bridge(&at).await?;
    let id = format!("mdm{:016x}", rand::random::<u64>());
    let text = format!(
        "SESSION CREATE STYLE=STREAM ID={id} DESTINATION=TRANSIENT SIGNATURE_TYPE=7 inbound.quantity={} outbound.quantity={} inbound.length={} outbound.length={} inbound.lengthVariance={} outbound.lengthVariance={} i2cp.leaseSetEncType=4\n",
        options.inbound_quantity.clamp(1, 16),
        options.outbound_quantity.clamp(1, 16),
        options.inbound_length.min(7),
        options.outbound_length.min(7),
        options.inbound_variance.clamp(-7, 7),
        options.outbound_variance.clamp(-7, 7),
    );
    tokio::time::timeout(Duration::from_secs(300), command(&mut control, &text))
        .await
        .context("the I2P router needs too long to build its tunnels")??;
    let destination = tokio::time::timeout(Duration::from_secs(30), lookup(&mut control, "ME"))
        .await
        .context("the I2P router does not answer")??;
    destination_hash(&destination)?;
    Ok((
        control,
        Sam {
            bridge: at,
            id,
            destination,
        },
    ))
}

pub async fn check_i2p(options: &I2pOptions) -> anyhow::Result<()> {
    open_session(options).await.map(|_| ())
}

async fn accept(sam: &Sam) -> anyhow::Result<(SocketAddr, TcpStream)> {
    let mut stream = bridge(&sam.bridge).await?;
    command(
        &mut stream,
        &format!("STREAM ACCEPT ID={} SILENT=false\n", sam.id),
    )
    .await?;
    let line = read_line(&mut stream).await?;
    let from = line
        .split_ascii_whitespace()
        .next()
        .context("the I2P router did not say who connected")?;
    Ok((address_of(destination_hash(from)?), stream))
}

pub(crate) async fn run(
    node: Arc<I2pNode>,
    options: I2pOptions,
    cancel: CancellationToken,
    on_peer: impl Fn(SocketAddr, TcpStream) + Send + Sync + 'static,
) {
    let work = async {
        loop {
            match open_session(&options).await {
                Err(e) => {
                    debug!("I2P: {e:#}");
                    *STATUS.write() = I2pStatus {
                        error: Some(format!("{e:#}")),
                        ..Default::default()
                    };
                }
                Ok((mut control, sam)) => {
                    *STATUS.write() = I2pStatus {
                        running: true,
                        address: destination_hash(&sam.destination).ok().map(|h| name_of(&h)),
                        error: None,
                    };
                    *node.0.write() = Some(sam.clone());
                    let listen = async {
                        let mut failed = 0u32;
                        loop {
                            match accept(&sam).await {
                                Ok((addr, stream)) => {
                                    failed = 0;
                                    on_peer(addr, stream);
                                }
                                Err(e) => {
                                    failed += 1;
                                    debug!("I2P accept: {e:#}");
                                    tokio::time::sleep(Duration::from_secs(failed.min(30) as u64))
                                        .await;
                                }
                            }
                        }
                    };
                    let closed = async {
                        let mut buf = [0u8; 1024];
                        while !matches!(control.read(&mut buf).await, Ok(0) | Err(_)) {}
                    };
                    tokio::select! {
                        _ = listen => {}
                        _ = closed => {}
                    }
                    *node.0.write() = None;
                    warn!("the I2P router closed the session");
                    *STATUS.write() = I2pStatus {
                        error: Some("the I2P router closed the session".into()),
                        ..Default::default()
                    };
                }
            }
            tokio::time::sleep(Duration::from_secs(15)).await;
        }
    };
    tokio::select! {
        _ = cancel.cancelled() => {}
        _ = work => {}
    }
    *node.0.write() = None;
    *STATUS.write() = I2pStatus::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: [u8; 32] = [
        0x9f, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
        24, 25, 26, 27, 28, 29, 30, 0xf1,
    ];

    #[test]
    fn names_and_addresses_round_trip() {
        let name = base32(&HASH);
        assert_eq!(name.len(), 52);
        assert_eq!(unbase32(&name), Some(HASH));
        assert_eq!(unbase32("short"), None);
        assert_eq!(unbase32(&"1".repeat(52)), None);
        let addr = address_of(HASH);
        assert!(is_i2p_address(&addr));
        assert_eq!(i2p_name(&addr), Some(format!("{name}.b32.i2p")));
        assert!(!is_i2p_address(&"[fd00::1]:6881".parse().unwrap()));
        assert!(!is_i2p_address(&"1.2.3.4:6881".parse().unwrap()));
    }

    #[test]
    fn a_name_cannot_smuggle_a_command_to_the_router() {
        assert!(check_word("tracker.i2p").is_ok());
        assert!(check_word("x.i2p\nSESSION CREATE").is_err());
        assert!(check_word("x.i2p ID=other").is_err());
        assert!(check_word("").is_err());
    }

    #[test]
    fn tracker_answers_are_read_in_both_forms() {
        let own = [7u8; 32];
        let mut compact = b"d8:intervali90e5:peers64:".to_vec();
        compact.extend_from_slice(&HASH);
        compact.extend_from_slice(&own);
        compact.push(b'e');
        let a = parse_answer(&compact, Some(own)).unwrap();
        assert_eq!(a.peers, vec![address_of(HASH)]);
        assert_eq!(a.interval, 90);
        let name = format!("{}.b32.i2p", base32(&HASH));
        let list = format!("d5:peersld2:ip{}:{name}eed2:ip9:127.0.0.1eee", name.len());
        let list = list.replace("eed2:ip9", "ed2:ip9");
        let a = parse_answer(list.as_bytes(), None).unwrap();
        assert_eq!(a.peers, vec![address_of(HASH)]);
        assert_eq!(a.interval, 1800);
        assert!(parse_answer(b"d14:failure reason4:nopee", None).is_err());
        assert!(parse_answer(b"<html>", None).is_err());
    }

    #[test]
    fn http_bodies_are_unpacked() {
        let plain = b"HTTP/1.0 200 OK\r\nA: b\r\n\r\nhello";
        assert_eq!(body_of(plain).unwrap(), b"hello");
        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nhel\r\n2;x=1\r\nlo\r\n0\r\n\r\n";
        assert_eq!(body_of(chunked).unwrap(), b"hello");
        assert!(body_of(b"HTTP/1.1 404 Not Found\r\n\r\n").is_err());
        assert!(body_of(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nff\r\nx").is_err());
        assert!(body_of(b"junk").is_err());
    }

    #[test]
    fn only_own_trackers_decide_where_a_torrent_may_go() {
        let clear: Url = "http://a.example/announce".parse().unwrap();
        let hidden: Url = "http://a.i2p/announce".parse().unwrap();
        let datagram: Url = "udp://a.i2p:6969/announce".parse().unwrap();
        let normal: SocketAddr = "1.2.3.4:5".parse().unwrap();
        let hash = [0xc1; 20];
        classify(hash, ["http://a.i2p/announce"].into_iter());
        assert!(i2p_only(&hash));
        assert!(!i2p_allows_tracker(&hash, &clear));
        assert!(!allows_peer(&hash, &normal));
        assert!(!i2p_allows_tracker(&hash, &datagram));
        classify(hash, std::iter::empty());
        classify(hash, ["http://a.example/announce"].into_iter());
        assert!(i2p_only(&hash), "adding it again took the protection away");
        assert!(!allows_peer(&hash, &normal));
        forget(&hash);
        classify(hash, ["http://a.example/announce"].into_iter());
        assert!(!i2p_only(&hash));
        assert!(i2p_allows_tracker(&hash, &clear));
        assert!(!i2p_allows_tracker(&hash, &hidden));
        assert!(allows_peer(&hash, &normal));
        assert!(!allows_peer(&hash, &address_of(HASH)));
    }
}
