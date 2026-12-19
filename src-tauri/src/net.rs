use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;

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
mod tests {
    use super::*;

    #[test]
    fn lists_adapters_without_loopback() {
        for a in adapters() {
            let ip: std::net::IpAddr = a.ip.parse().unwrap();
            assert!(!ip.is_loopback());
            assert!(!a.name.is_empty());
        }
    }

    #[test]
    fn builds_a_standard_query() {
        let q = encode_query(0x1234, "github.com", 1).unwrap();
        assert_eq!(&q[..4], &[0x12, 0x34, 0x01, 0x00]);
        assert_eq!(&q[12..], b"\x06github\x03com\x00\x00\x01\x00\x01");
        assert!(encode_query(1, "a..b", 1).is_err());
    }

    #[test]
    fn reads_addresses_and_follows_name_pointers() {
        let mut m = vec![0x12, 0x34, 0x81, 0x80, 0, 1, 0, 3, 0, 0, 0, 0];
        m.extend_from_slice(b"\x03www\x07example\x03com\x00\x00\x01\x00\x01");
        m.extend_from_slice(&[0xC0, 12, 0, 5, 0, 1, 0, 0, 0, 60, 0, 2, 0xC0, 16]);
        m.extend_from_slice(&[0xC0, 16, 0, 1, 0, 1, 0, 0, 1, 0, 0, 4, 93, 184, 216, 34]);
        m.extend_from_slice(&[0xC0, 16, 0, 1, 0, 1, 0, 0, 0, 5, 0, 4, 1, 2, 3, 4]);
        assert_eq!(
            decode_answer(&m, 0x1234),
            Some(Answer::Found(
                vec![IpAddr::from([93, 184, 216, 34]), IpAddr::from([1, 2, 3, 4])],
                MIN_TTL
            ))
        );
        assert_eq!(decode_answer(&m, 0x9999), None);
        let mut missing = m[..12].to_vec();
        missing[3] = 0x83;
        assert_eq!(decode_answer(&missing, 0x1234), Some(Answer::Missing));
        assert_eq!(decode_answer(&m[..40], 0x1234), None);
    }

    #[test]
    fn parses_server_lists() {
        assert_eq!(
            parse_servers("1.1.1.1, 1.0.0.1;1.1.1.1 [2606:4700:4700::1111] nope"),
            vec![
                "1.1.1.1".parse::<IpAddr>().unwrap(),
                "1.0.0.1".parse().unwrap(),
                "2606:4700:4700::1111".parse().unwrap()
            ]
        );
        assert_eq!(preset_servers("google").unwrap().len(), 2);
        assert!(preset_servers("nope").is_none());
    }

    #[tokio::test]
    #[ignore = "needs network access"]
    async fn net_resolves_through_public_dns() {
        let servers = preset_servers("cloudflare").unwrap();
        let addrs = lookup("github.com", &servers).await.unwrap();
        println!("{addrs:?}");
        assert!(!addrs.is_empty());
        let results = test_dns(vec![DnsTestTarget {
            id: "cloudflare".into(),
            servers: "1.1.1.1 1.0.0.1".into(),
        }])
        .await;
        println!("{:?} ms", results[0].ms);
        assert!(results[0].ms.is_some());
    }
}
