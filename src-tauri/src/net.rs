use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpSocket, TcpStream, UdpSocket};

pub struct DnsPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub servers: &'static [&'static str],
    pub note: &'static str,
}

pub const DNS_PRESETS: &[DnsPreset] = &[
    DnsPreset {
        id: "cloudflare",
        name: "Cloudflare",
        servers: &["1.1.1.1", "1.0.0.1"],
        note: "Fast, does not keep logs",
    },
    DnsPreset {
        id: "google",
        name: "Google Public DNS",
        servers: &["8.8.8.8", "8.8.4.4"],
        note: "Fast and reliable",
    },
    DnsPreset {
        id: "quad9",
        name: "Quad9",
        servers: &["9.9.9.9", "149.112.112.112"],
        note: "Blocks known malware sites",
    },
    DnsPreset {
        id: "opendns",
        name: "OpenDNS",
        servers: &["208.67.222.222", "208.67.220.220"],
        note: "Cisco, with phishing protection",
    },
    DnsPreset {
        id: "adguard",
        name: "AdGuard DNS",
        servers: &["94.140.14.14", "94.140.15.15"],
        note: "Blocks ads and trackers",
    },
    DnsPreset {
        id: "controld",
        name: "Control D",
        servers: &["76.76.2.0", "76.76.10.0"],
        note: "No filtering",
    },
    DnsPreset {
        id: "comodo",
        name: "Comodo Secure DNS",
        servers: &["8.26.56.26", "8.20.247.20"],
        note: "Blocks known malware sites",
    },
    DnsPreset {
        id: "yandex",
        name: "Yandex DNS",
        servers: &["77.88.8.8", "77.88.8.1"],
        note: "Fast in Eastern Europe and Asia",
    },
];

pub fn parse_servers(list: &str) -> Vec<IpAddr> {
    let mut out: Vec<IpAddr> = Vec::new();
    for ip in list
        .split([',', ';', ' ', '\n', '\t'])
        .filter_map(|s| s.trim().trim_matches(['[', ']']).parse::<IpAddr>().ok())
    {
        if !out.contains(&ip) {
            out.push(ip);
        }
    }
    out
}

pub fn preset_servers(id: &str) -> Option<Vec<IpAddr>> {
    DNS_PRESETS
        .iter()
        .find(|p| p.id == id)
        .map(|p| p.servers.iter().filter_map(|s| s.parse().ok()).collect())
}

const QUERY_TIMEOUT: Duration = Duration::from_millis(1500);
const MIN_TTL: u32 = 30;
const MAX_TTL: u32 = 600;

fn encode_query(id: u16, name: &str, qtype: u16) -> Result<Vec<u8>> {
    let mut q = Vec::with_capacity(32 + name.len());
    q.extend_from_slice(&id.to_be_bytes());
    q.extend_from_slice(&[0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0]);
    for label in name.trim_end_matches('.').split('.') {
        if label.is_empty() || label.len() > 63 {
            bail!("not a valid host name: {name}");
        }
        q.push(label.len() as u8);
        q.extend_from_slice(label.as_bytes());
    }
    q.push(0);
    q.extend_from_slice(&qtype.to_be_bytes());
    q.extend_from_slice(&1u16.to_be_bytes());
    Ok(q)
}

fn skip_name(msg: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let len = *msg.get(at)? as usize;
        if len & 0xC0 == 0xC0 {
            msg.get(at + 1)?;
            return Some(at + 2);
        }
        if len == 0 {
            return Some(at + 1);
        }
        at += 1 + len;
    }
}

#[derive(Debug, PartialEq)]
enum Answer {
    Found(Vec<IpAddr>, u32),
    Missing,
}

fn decode_answer(msg: &[u8], id: u16) -> Option<Answer> {
    if msg.len() < 12 || u16::from_be_bytes([msg[0], msg[1]]) != id || msg[2] & 0x80 == 0 {
        return None;
    }
    let rcode = msg[3] & 0x0F;
    if rcode == 3 {
        return Some(Answer::Missing);
    }
    if rcode != 0 {
        return None;
    }
    let questions = u16::from_be_bytes([msg[4], msg[5]]);
    let answers = u16::from_be_bytes([msg[6], msg[7]]);
    let mut at = 12;
    for _ in 0..questions {
        at = skip_name(msg, at)? + 4;
    }
    let mut ips = Vec::new();
    let mut ttl = MAX_TTL;
    for _ in 0..answers {
        at = skip_name(msg, at)?;
        let head = msg.get(at..at + 10)?;
        let kind = u16::from_be_bytes([head[0], head[1]]);
        let record_ttl = u32::from_be_bytes([head[4], head[5], head[6], head[7]]);
        let len = u16::from_be_bytes([head[8], head[9]]) as usize;
        at += 10;
        let data = msg.get(at..at + len)?;
        at += len;
        let ip = match (kind, len) {
            (1, 4) => IpAddr::from([data[0], data[1], data[2], data[3]]),
            (28, 16) => {
                let mut b = [0u8; 16];
                b.copy_from_slice(data);
                IpAddr::from(b)
            }
            _ => continue,
        };
        ttl = ttl.min(record_ttl);
        ips.push(ip);
    }
    Some(if ips.is_empty() {
        Answer::Missing
    } else {
        Answer::Found(ips, ttl.clamp(MIN_TTL, MAX_TTL))
    })
}

static BIND: parking_lot::RwLock<Option<IpAddr>> = parking_lot::RwLock::new(None);

pub fn set_bind(ip: Option<IpAddr>) {
    *BIND.write() = ip;
}

pub fn bound() -> Option<IpAddr> {
    *BIND.read()
}

#[derive(Default)]
struct Route {
    proxy: Option<String>,
    tor: bool,
}

static ROUTE: parking_lot::RwLock<Route> = parking_lot::RwLock::new(Route {
    proxy: None,
    tor: false,
});

pub fn set_route(proxy: Option<String>, tor: bool) {
    *ROUTE.write() = Route { proxy, tor };
}

pub fn proxy() -> Option<String> {
    ROUTE.read().proxy.clone()
}

pub fn through_tor() -> bool {
    ROUTE.read().tor
}

pub trait Wire: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Wire for T {}

pub async fn dial(host: &str, port: u16) -> Result<Box<dyn Wire>> {
    match proxy() {
        Some(p) => dial_through(&p, host, port).await,
        None => Ok(Box::new(dial_directly(host, port).await?)),
    }
}

async fn dial_directly(host: &str, port: u16) -> Result<TcpStream> {
    let Some(source) = bound() else {
        return Ok(TcpStream::connect((host, port)).await?);
    };
    let mut last = anyhow!("{host} has no address that fits the chosen network connection");
    for addr in tokio::net::lookup_host((host, port)).await? {
        if addr.is_ipv4() != source.is_ipv4() {
            continue;
        }
        let socket = if addr.is_ipv4() {
            TcpSocket::new_v4()?
        } else {
            TcpSocket::new_v6()?
        };
        socket.bind(SocketAddr::new(source, 0))?;
        match socket.connect(addr).await {
            Ok(tcp) => return Ok(tcp),
            Err(e) => last = e.into(),
        }
    }
    Err(last)
}

async fn dial_through(proxy: &str, host: &str, port: u16) -> Result<Box<dyn Wire>> {
    let url = url::Url::parse(proxy.trim()).map_err(|e| anyhow!("the proxy address: {e}"))?;
    let proxy_host = url
        .host_str()
        .ok_or_else(|| anyhow!("the proxy address has no host"))?
        .trim_matches(['[', ']'])
        .to_string();
    let default = match url.scheme() {
        "http" => 80,
        "https" => 443,
        _ => 1080,
    };
    let tcp = dial_directly(&proxy_host, url.port().unwrap_or(default)).await?;
    let word = |s: &str| {
        percent_encoding::percent_decode_str(s)
            .decode_utf8_lossy()
            .into_owned()
    };
    let user = word(url.username());
    let password = word(url.password().unwrap_or_default());
    let mut wire: Box<dyn Wire> = if url.scheme() == "https" {
        Box::new(secure(&proxy_host, Box::new(tcp)).await?)
    } else {
        Box::new(tcp)
    };
    match url.scheme() {
        "http" | "https" => http_connect(&mut wire, host, port, &user, &password).await?,
        "socks4" => socks4(&mut wire, host, port, &user).await?,
        "socks5" | "socks5h" => socks5(&mut wire, host, port, &user, &password).await?,
        other => bail!("the proxy type {other} is not supported"),
    }
    Ok(wire)
}

pub async fn secure(
    host: &str,
    wire: Box<dyn Wire>,
) -> Result<tokio_rustls::client::TlsStream<Box<dyn Wire>>> {
    let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?;
    let config = rustls_platform_verifier::BuilderVerifierExt::with_platform_verifier(config)?
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::new(config));
    let name = rustls::pki_types::ServerName::try_from(host.to_string())?;
    Ok(connector.connect(name, wire).await?)
}

const PROXY_ANSWER: usize = 16 * 1024;

async fn http_connect(
    wire: &mut Box<dyn Wire>,
    host: &str,
    port: u16,
    user: &str,
    password: &str,
) -> Result<()> {
    use base64::Engine;
    let target = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let mut ask = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n");
    if !user.is_empty() {
        let login = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"));
        ask.push_str(&format!("Proxy-Authorization: Basic {login}\r\n"));
    }
    ask.push_str("\r\n");
    wire.write_all(ask.as_bytes()).await?;
    wire.flush().await?;
    let mut answer = Vec::new();
    while !answer.ends_with(b"\r\n\r\n") {
        if answer.len() >= PROXY_ANSWER {
            bail!("the proxy sent an answer that is too long");
        }
        answer.push(wire.read_u8().await?);
    }
    let first = String::from_utf8_lossy(&answer);
    let status = first.split_whitespace().nth(1).unwrap_or_default();
    if status != "200" {
        bail!("the proxy refused the connection (HTTP {status})");
    }
    Ok(())
}

fn short(text: &str) -> Result<u8> {
    u8::try_from(text.len()).map_err(|_| anyhow!("a name for the proxy is too long"))
}

async fn socks4(wire: &mut Box<dyn Wire>, host: &str, port: u16, user: &str) -> Result<()> {
    if user.contains('\0') || host.contains('\0') {
        bail!("a name for the proxy is not valid");
    }
    let mut ask = vec![4, 1];
    ask.extend(port.to_be_bytes());
    let literal = host.parse::<std::net::Ipv4Addr>().ok();
    ask.extend(literal.map_or([0, 0, 0, 1], |ip| ip.octets()));
    ask.extend(user.as_bytes());
    ask.push(0);
    if literal.is_none() {
        ask.extend(host.as_bytes());
        ask.push(0);
    }
    wire.write_all(&ask).await?;
    wire.flush().await?;
    let mut answer = [0u8; 8];
    wire.read_exact(&mut answer).await?;
    if answer[1] != 0x5a {
        bail!(
            "the proxy refused the connection (SOCKS4 code {})",
            answer[1]
        );
    }
    Ok(())
}

async fn socks5(
    wire: &mut Box<dyn Wire>,
    host: &str,
    port: u16,
    user: &str,
    password: &str,
) -> Result<()> {
    let ways: &[u8] = if user.is_empty() {
        &[5, 1, 0]
    } else {
        &[5, 2, 0, 2]
    };
    wire.write_all(ways).await?;
    wire.flush().await?;
    let mut chosen = [0u8; 2];
    wire.read_exact(&mut chosen).await?;
    match chosen {
        [5, 0] => {}
        [5, 2] if !user.is_empty() => {
            let mut login = vec![1, short(user)?];
            login.extend(user.as_bytes());
            login.push(short(password)?);
            login.extend(password.as_bytes());
            wire.write_all(&login).await?;
            wire.flush().await?;
            let mut answer = [0u8; 2];
            wire.read_exact(&mut answer).await?;
            if answer[1] != 0 {
                bail!("the proxy did not accept the user name and password");
            }
        }
        _ => bail!("the proxy asks for a login that is not supported"),
    }
    let mut ask = vec![5, 1, 0];
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            ask.push(1);
            ask.extend(ip.octets());
        }
        Ok(IpAddr::V6(ip)) => {
            ask.push(4);
            ask.extend(ip.octets());
        }
        Err(_) => {
            ask.extend([3, short(host)?]);
            ask.extend(host.as_bytes());
        }
    }
    ask.extend(port.to_be_bytes());
    wire.write_all(&ask).await?;
    wire.flush().await?;
    let mut answer = [0u8; 4];
    wire.read_exact(&mut answer).await?;
    if answer[1] != 0 {
        bail!(
            "the proxy could not open the connection (SOCKS5 code {})",
            answer[1]
        );
    }
    let rest = match answer[3] {
        1 => 4,
        4 => 16,
        3 => usize::from(wire.read_u8().await?),
        other => bail!("the proxy sent an unknown address type {other}"),
    };
    let mut skip = vec![0u8; rest + 2];
    wire.read_exact(&mut skip).await?;
    Ok(())
}

pub fn has_address(ip: IpAddr) -> bool {
    if_addrs::get_if_addrs()
        .map(|list| list.iter().any(|i| i.ip() == ip))
        .unwrap_or(true)
}

pub fn query_source(server: IpAddr, bound: Option<IpAddr>) -> Result<SocketAddr> {
    match bound {
        Some(ip) if ip.is_ipv4() == server.is_ipv4() => Ok(SocketAddr::new(ip, 0)),
        Some(_) => bail!("{server} cannot be reached through the chosen network adapter"),
        None if server.is_ipv4() => Ok("0.0.0.0:0".parse()?),
        None => Ok("[::]:0".parse()?),
    }
}

async fn ask(server: IpAddr, name: &str, qtype: u16) -> Result<Answer> {
    let bind = query_source(server, *BIND.read())?;
    let socket = UdpSocket::bind(bind).await?;
    let id = uuid::Uuid::new_v4().as_u128() as u16;
    socket
        .send_to(&encode_query(id, name, qtype)?, (server, 53))
        .await?;
    let mut buf = [0u8; 1500];
    tokio::time::timeout(QUERY_TIMEOUT, async {
        loop {
            let (n, from) = socket.recv_from(&mut buf).await?;
            if from.ip() != server {
                continue;
            }
            if let Some(answer) = decode_answer(&buf[..n], id) {
                return Ok(answer);
            }
        }
    })
    .await
    .map_err(|_| anyhow!("{server} did not answer"))?
}

async fn query(servers: &[IpAddr], name: &str) -> Result<Answer> {
    let mut last = anyhow!("no DNS server set");
    for &server in servers {
        let (v4, v6) = tokio::join!(ask(server, name, 1), ask(server, name, 28));
        match (v4, v6) {
            (Ok(Answer::Found(mut a, ta)), Ok(Answer::Found(b, tb))) => {
                a.extend(b);
                return Ok(Answer::Found(a, ta.min(tb)));
            }
            (Ok(found @ Answer::Found(..)), _) | (_, Ok(found @ Answer::Found(..))) => {
                return Ok(found)
            }
            (Ok(Answer::Missing), Ok(Answer::Missing)) => return Ok(Answer::Missing),
            (Err(e), _) | (_, Err(e)) => last = e,
        }
    }
    Err(last)
}

type DnsCache = HashMap<(String, Vec<IpAddr>), (Vec<IpAddr>, Instant)>;

static CACHE: std::sync::LazyLock<Mutex<DnsCache>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

pub async fn lookup(name: &str, servers: &[IpAddr]) -> std::io::Result<Vec<SocketAddr>> {
    let system = || async {
        tokio::net::lookup_host((name, 0))
            .await
            .map(|a| a.collect::<Vec<_>>())
    };
    if servers.is_empty() || !name.contains('.') || name.ends_with(".local") {
        return system().await;
    }
    let key = (name.to_ascii_lowercase(), servers.to_vec());
    if let Some((ips, until)) = CACHE.lock().get(&key) {
        if Instant::now() < *until {
            return Ok(ips.iter().map(|ip| SocketAddr::new(*ip, 0)).collect());
        }
    }
    match query(servers, name).await {
        Ok(Answer::Found(ips, ttl)) => {
            let mut cache = CACHE.lock();
            if cache.len() > 2048 {
                cache.clear();
            }
            cache.insert(
                key,
                (
                    ips.clone(),
                    Instant::now() + Duration::from_secs(ttl.into()),
                ),
            );
            Ok(ips.into_iter().map(|ip| SocketAddr::new(ip, 0)).collect())
        }
        Ok(Answer::Missing) => system().await,
        Err(e) => {
            tracing::info!(
                "the chosen DNS server could not resolve {name}, using the system's: {e:#}"
            );
            system().await
        }
    }
}

#[derive(Deserialize)]
pub struct DnsTestTarget {
    pub id: String,
    pub servers: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DnsTestResult {
    pub id: String,
    pub ms: Option<f64>,
    pub answered: u32,
    pub asked: u32,
}

const TEST_NAMES: [&str; 4] = [
    "github.com",
    "www.google.com",
    "cloudflare.com",
    "download.microsoft.com",
];

async fn time_server(servers: &[IpAddr]) -> (Option<f64>, u32, u32) {
    let mut times = Vec::new();
    let mut asked = 0;
    for round in 0..2 {
        for name in TEST_NAMES {
            let Some(&server) = servers.get(round % servers.len().max(1)) else {
                break;
            };
            asked += 1;
            let started = Instant::now();
            if matches!(ask(server, name, 1).await, Ok(Answer::Found(..))) {
                times.push(started.elapsed().as_secs_f64() * 1000.0);
            }
        }
    }
    let answered = times.len() as u32;
    if times.is_empty() {
        return (None, 0, asked);
    }
    times.sort_by(f64::total_cmp);
    (Some(times[times.len() / 2]), answered, asked)
}

pub async fn test_dns(targets: Vec<DnsTestTarget>) -> Vec<DnsTestResult> {
    let runs = targets.into_iter().map(|t| async move {
        let servers = parse_servers(&t.servers);
        let (ms, answered, asked) = if servers.is_empty() {
            (None, 0, 0)
        } else {
            time_server(&servers).await
        };
        DnsTestResult {
            id: t.id,
            ms,
            answered,
            asked,
        }
    });
    futures_util::future::join_all(runs).await
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Adapter {
    pub name: String,
    pub ip: String,
}

pub fn adapters() -> Vec<Adapter> {
    let mut list: Vec<Adapter> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback() && !i.is_link_local())
        .map(|i| Adapter {
            ip: i.ip().to_string(),
            name: i.name,
        })
        .collect();
    list.sort_by(|a, b| a.name.cmp(&b.name).then(a.ip.len().cmp(&b.ip.len())));
    list.dedup();
    list
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyCheck {
    pub ms: u64,
    pub ip: Option<String>,
    pub country: Option<String>,
}

pub async fn test_proxy(client: reqwest::Client) -> Result<ProxyCheck> {
    let started = Instant::now();
    let text = client
        .get("https://www.cloudflare.com/cdn-cgi/trace")
        .timeout(Duration::from_secs(15))
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let field = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    Ok(ProxyCheck {
        ms: started.elapsed().as_millis() as u64,
        ip: field("ip="),
        country: field("loc="),
    })
}

#[cfg(test)]
mod tests;
