use std::net::SocketAddr;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use percent_encoding::{percent_encode, NON_ALPHANUMERIC};
use serde::Serialize;
use tokio::net::UdpSocket;

#[derive(Debug, Clone, PartialEq)]
pub enum Bencode<'a> {
    Int(i64),
    Bytes(&'a [u8]),
    List(Vec<Bencode<'a>>),
    Dict(Vec<(&'a [u8], Bencode<'a>)>),
}

impl<'a> Bencode<'a> {
    pub fn parse(data: &'a [u8]) -> Option<Self> {
        let mut i = 0;
        parse_at(data, &mut i, 0)
    }

    pub fn get(&self, key: &str) -> Option<&Bencode<'a>> {
        match self {
            Bencode::Dict(items) => items
                .iter()
                .find(|(k, _)| *k == key.as_bytes())
                .map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Bencode::Int(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&'a [u8]> {
        match self {
            Bencode::Bytes(b) => Some(b),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<String> {
        self.as_bytes()
            .map(|b| String::from_utf8_lossy(b).into_owned())
    }

    pub fn as_list(&self) -> Option<&[Bencode<'a>]> {
        match self {
            Bencode::List(v) => Some(v),
            _ => None,
        }
    }
}

fn parse_at<'a>(d: &'a [u8], i: &mut usize, depth: usize) -> Option<Bencode<'a>> {
    if depth > 64 {
        return None;
    }
    match *d.get(*i)? {
        b'i' => {
            let end = d[*i..].iter().position(|&c| c == b'e')? + *i;
            let v = std::str::from_utf8(&d[*i + 1..end]).ok()?.parse().ok()?;
            *i = end + 1;
            Some(Bencode::Int(v))
        }
        b'l' => {
            *i += 1;
            let mut items = Vec::new();
            while *d.get(*i)? != b'e' {
                items.push(parse_at(d, i, depth + 1)?);
            }
            *i += 1;
            Some(Bencode::List(items))
        }
        b'd' => {
            *i += 1;
            let mut items = Vec::new();
            while *d.get(*i)? != b'e' {
                let key = parse_at(d, i, depth + 1)?.as_bytes()?;
                let value = parse_at(d, i, depth + 1)?;
                items.push((key, value));
            }
            *i += 1;
            Some(Bencode::Dict(items))
        }
        b'0'..=b'9' => {
            let colon = d[*i..].iter().position(|&c| c == b':')? + *i;
            let len: usize = std::str::from_utf8(&d[*i..colon]).ok()?.parse().ok()?;
            let start = colon + 1;
            let end = start.checked_add(len)?;
            if end > d.len() {
                return None;
            }
            *i = end;
            Some(Bencode::Bytes(&d[start..end]))
        }
        _ => None,
    }
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct TorrentMetaInfo {
    pub trackers: Vec<String>,
    pub piece_length: Option<u64>,
    pub private: bool,
    pub comment: Option<String>,
    pub created_by: Option<String>,
    pub creation_date: Option<i64>,
    pub info_hash_v2: Option<String>,
}

pub fn read_metainfo(torrent: &[u8]) -> TorrentMetaInfo {
    let Some(root) = Bencode::parse(torrent) else {
        return TorrentMetaInfo::default();
    };
    let mut trackers: Vec<String> = Vec::new();
    if let Some(list) = root.get("announce-list").and_then(Bencode::as_list) {
        for tier in list {
            for t in tier.as_list().unwrap_or_default() {
                if let Some(s) = t.as_str() {
                    trackers.push(s);
                }
            }
        }
    }
    if let Some(a) = root.get("announce").and_then(Bencode::as_str) {
        trackers.insert(0, a);
    }
    dedup(&mut trackers);
    let info = root.get("info");
    TorrentMetaInfo {
        trackers,
        piece_length: info
            .and_then(|i| i.get("piece length"))
            .and_then(Bencode::as_int)
            .map(|v| v as u64),
        private: info
            .and_then(|i| i.get("private"))
            .and_then(Bencode::as_int)
            == Some(1),
        comment: root.get("comment").and_then(Bencode::as_str),
        created_by: root.get("created by").and_then(Bencode::as_str),
        creation_date: root.get("creation date").and_then(Bencode::as_int),
        info_hash_v2: info_hash_v2(torrent),
    }
}

pub fn info_bytes(torrent: &[u8]) -> Option<&[u8]> {
    if torrent.first() != Some(&b'd') {
        return None;
    }
    let mut i = 1;
    while *torrent.get(i)? != b'e' {
        let key = parse_at(torrent, &mut i, 1)?.as_bytes()?;
        let start = i;
        parse_at(torrent, &mut i, 1)?;
        if key == b"info" {
            return Some(&torrent[start..i]);
        }
    }
    None
}

pub fn info_hash(torrent: &[u8]) -> Option<String> {
    use sha1::Digest;
    let hash = sha1::Sha1::digest(info_bytes(torrent)?);
    Some(hash.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn info_hash_v2(torrent: &[u8]) -> Option<String> {
    use sha2::Digest;
    let info = info_bytes(torrent)?;
    if Bencode::parse(info)?.get("meta version")?.as_int()? != 2 {
        return None;
    }
    Some(
        sha2::Sha256::digest(info)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    )
}

pub fn magnet_v2_hash(magnet: &str) -> Option<String> {
    magnet
        .split(['?', '&'])
        .filter_map(|p| p.strip_prefix("xt="))
        .find_map(|v| {
            let v = v.to_ascii_lowercase();
            let hex = v.strip_prefix("urn:btmh:1220")?.to_string();
            (hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit())).then_some(hex)
        })
}

pub fn main_file_name(torrent: &[u8]) -> Option<String> {
    let root = Bencode::parse(torrent)?;
    let info = root.get("info")?;
    let name = info.get("name").and_then(Bencode::as_str);
    let Some(files) = info.get("files").and_then(Bencode::as_list) else {
        return name;
    };
    files
        .iter()
        .filter_map(|f| {
            let length = f.get("length").and_then(Bencode::as_int).unwrap_or(0);
            let last = f.get("path").and_then(Bencode::as_list)?.last()?.as_str()?;
            Some((length, last))
        })
        .max_by_key(|(length, _)| *length)
        .map(|(_, n)| n)
        .or(name)
}

#[derive(Debug, Clone, PartialEq)]
pub struct WebSeedFile {
    pub path: Vec<String>,
    pub length: u64,
    pub url: Option<String>,
    pub pad: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WebSeedLayout {
    pub piece_length: u64,
    pub files: Vec<WebSeedFile>,
}

fn web_seed_url(seed: &str, parts: &[String]) -> Option<String> {
    let mut url = url::Url::parse(seed).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    if parts.len() == 1 && !seed.ends_with('/') {
        return Some(url.to_string());
    }
    {
        let mut segs = url.path_segments_mut().ok()?;
        segs.pop_if_empty();
        for p in parts {
            segs.push(p);
        }
    }
    Some(url.to_string())
}

fn listed_seeds(root: &Bencode) -> Vec<String> {
    let mut seeds: Vec<String> = match root.get("url-list") {
        Some(Bencode::List(l)) => l.iter().filter_map(Bencode::as_str).collect(),
        Some(b) => b.as_str().into_iter().collect(),
        None => Vec::new(),
    };
    seeds.retain(|s| s.starts_with("http://") || s.starts_with("https://"));
    dedup(&mut seeds);
    seeds
}

pub fn web_seeds(torrent: &[u8]) -> Vec<String> {
    Bencode::parse(torrent)
        .map(|root| listed_seeds(&root))
        .unwrap_or_default()
}

pub fn parse_web_seeds(list: &[String]) -> Result<Vec<String>> {
    let mut seeds = Vec::new();
    for line in list.iter().flat_map(|l| l.lines()).map(str::trim) {
        if line.is_empty() {
            continue;
        }
        let ok = url::Url::parse(line)
            .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some());
        if !ok {
            anyhow::bail!("{line} is not a web address");
        }
        seeds.push(line.to_string());
    }
    dedup(&mut seeds);
    if seeds.len() > 200 {
        anyhow::bail!("too many web sources");
    }
    Ok(seeds)
}

pub fn web_seed_layout(torrent: &[u8], seed: &str) -> Option<WebSeedLayout> {
    let root = Bencode::parse(torrent)?;
    let info = root.get("info")?;
    let name = info.get("name").and_then(Bencode::as_str)?;
    let size = |b: &Bencode| b.get("length")?.as_int().map(|l| l.max(0) as u64);
    let files = match info.get("files").and_then(Bencode::as_list) {
        Some(files) => files
            .iter()
            .map(|f| {
                let path: Vec<String> = f
                    .get("path")
                    .and_then(Bencode::as_list)
                    .map(|l| l.iter().filter_map(Bencode::as_str).collect())
                    .unwrap_or_default();
                let mut full = vec![name.clone()];
                full.extend(path.iter().cloned());
                let pad = f
                    .get("attr")
                    .and_then(Bencode::as_str)
                    .is_some_and(|a| a.contains('p'));
                Some(WebSeedFile {
                    url: (!path.is_empty() && !pad)
                        .then(|| web_seed_url(seed, &full))
                        .flatten(),
                    length: size(f)?,
                    path,
                    pad,
                })
            })
            .collect::<Option<Vec<_>>>()?,
        None => vec![WebSeedFile {
            url: web_seed_url(seed, std::slice::from_ref(&name)),
            length: size(info)?,
            path: vec![name],
            pad: false,
        }],
    };
    Some(WebSeedLayout {
        piece_length: info.get("piece length")?.as_int()?.max(0) as u64,
        files,
    })
}

pub fn magnet_web_sources(magnet: &str) -> Vec<String> {
    let Ok(url) = url::Url::parse(magnet) else {
        return Vec::new();
    };
    let mut v: Vec<String> = url
        .query_pairs()
        .filter(|(k, _)| k == "ws" || k == "as")
        .map(|(_, v)| v.into_owned())
        .filter(|v| v.starts_with("http://") || v.starts_with("https://"))
        .collect();
    dedup(&mut v);
    v
}

pub fn magnet_trackers(magnet: &str) -> Vec<String> {
    let Ok(url) = url::Url::parse(magnet) else {
        return Vec::new();
    };
    let mut v: Vec<String> = url
        .query_pairs()
        .filter(|(k, _)| k == "tr")
        .map(|(_, v)| v.into_owned())
        .collect();
    dedup(&mut v);
    v
}

pub fn magnet_info_hash(magnet: &str) -> Option<String> {
    let url = url::Url::parse(magnet).ok()?;
    url.query_pairs()
        .filter(|(k, _)| k == "xt")
        .find_map(|(_, v)| {
            v.strip_prefix("urn:btih:")
                .filter(|h| h.len() == 40)
                .map(str::to_ascii_lowercase)
        })
}

pub fn dedup(v: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    v.retain(|t| seen.insert(t.trim().to_string()));
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct ScrapeStats {
    pub seeds: u32,
    pub leechers: u32,
    pub completed: u32,
}

pub fn is_web(tracker: &str) -> bool {
    url::Url::parse(tracker.trim()).is_ok_and(|u| librqbit::is_webtorrent_url(&u))
}

pub fn is_i2p(tracker: &str) -> bool {
    url::Url::parse(tracker.trim()).is_ok_and(|u| librqbit::is_i2p_url(&u))
}

pub async fn scrape(
    client: &reqwest::Client,
    tracker: &str,
    info_hash: &[u8; 20],
) -> Result<ScrapeStats> {
    if is_i2p(tracker) {
        bail!("I2P trackers are not asked for statistics");
    }
    let lower = tracker.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        scrape_http(client, tracker, info_hash).await
    } else if lower.starts_with("udp://") {
        if crate::net::through_tor() {
            bail!("UDP trackers cannot be asked through Tor");
        }
        scrape_udp(tracker, info_hash).await
    } else {
        bail!("unsupported tracker protocol")
    }
}

async fn scrape_http(
    client: &reqwest::Client,
    tracker: &str,
    info_hash: &[u8; 20],
) -> Result<ScrapeStats> {
    let (base, query) = match tracker.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (tracker, None),
    };
    let slash = base.rfind('/').ok_or_else(|| anyhow!("bad tracker URL"))?;
    let last = &base[slash + 1..];
    if !last.starts_with("announce") {
        bail!("tracker does not support scrape");
    }
    let mut url = format!(
        "{}/{}",
        &base[..slash],
        last.replacen("announce", "scrape", 1)
    );
    let encoded = percent_encode(info_hash, NON_ALPHANUMERIC).to_string();
    match query {
        Some(q) => url.push_str(&format!("?{q}&info_hash={encoded}")),
        None => url.push_str(&format!("?info_hash={encoded}")),
    }
    let body = client
        .get(&url)
        .timeout(Duration::from_secs(12))
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    let root = Bencode::parse(&body).ok_or_else(|| anyhow!("invalid scrape answer"))?;
    if let Some(reason) = root.get("failure reason").and_then(Bencode::as_str) {
        bail!(reason);
    }
    let files = root
        .get("files")
        .ok_or_else(|| anyhow!("empty scrape answer"))?;
    let entry = match files {
        Bencode::Dict(items) => items
            .iter()
            .find(|(k, _)| *k == info_hash.as_slice())
            .or_else(|| items.first())
            .map(|(_, v)| v),
        _ => None,
    }
    .ok_or_else(|| anyhow!("torrent not registered on tracker"))?;
    let n = |k: &str| entry.get(k).and_then(Bencode::as_int).unwrap_or(0).max(0) as u32;
    Ok(ScrapeStats {
        seeds: n("complete"),
        leechers: n("incomplete"),
        completed: n("downloaded"),
    })
}

async fn scrape_udp(tracker: &str, info_hash: &[u8; 20]) -> Result<ScrapeStats> {
    let url = url::Url::parse(tracker)?;
    let host = url.host_str().ok_or_else(|| anyhow!("missing host"))?;
    let port = url.port().ok_or_else(|| anyhow!("missing port"))?;
    let addr: SocketAddr = tokio::net::lookup_host((host, port))
        .await?
        .next()
        .ok_or_else(|| anyhow!("could not resolve {host}"))?;
    let bind = crate::net::query_source(addr.ip(), crate::net::bound())?;
    let sock = UdpSocket::bind(bind).await?;
    sock.connect(addr).await?;

    let tid: u32 = rand_u32();
    let mut req = Vec::with_capacity(16);
    req.extend_from_slice(&0x0417_2710_1980u64.to_be_bytes());
    req.extend_from_slice(&0u32.to_be_bytes());
    req.extend_from_slice(&tid.to_be_bytes());
    let resp = udp_roundtrip(&sock, &req)
        .await
        .context("no answer from tracker")?;
    if resp.len() < 16 || u32::from_be_bytes(resp[0..4].try_into()?) != 0 {
        bail!(udp_error(&resp));
    }
    if u32::from_be_bytes(resp[4..8].try_into()?) != tid {
        bail!("transaction mismatch");
    }
    let conn_id = &resp[8..16];

    let tid2 = rand_u32();
    let mut req = Vec::with_capacity(36);
    req.extend_from_slice(conn_id);
    req.extend_from_slice(&2u32.to_be_bytes());
    req.extend_from_slice(&tid2.to_be_bytes());
    req.extend_from_slice(info_hash);
    let resp = udp_roundtrip(&sock, &req)
        .await
        .context("no scrape answer")?;
    if resp.len() < 20 || u32::from_be_bytes(resp[0..4].try_into()?) != 2 {
        bail!(udp_error(&resp));
    }
    let u = |o: usize| u32::from_be_bytes(resp[o..o + 4].try_into().unwrap_or_default());
    Ok(ScrapeStats {
        seeds: u(8),
        completed: u(12),
        leechers: u(16),
    })
}

fn udp_error(resp: &[u8]) -> String {
    if resp.len() > 8 && u32::from_be_bytes(resp[0..4].try_into().unwrap_or_default()) == 3 {
        String::from_utf8_lossy(&resp[8..]).into_owned()
    } else {
        "unexpected tracker answer".into()
    }
}

async fn udp_roundtrip(sock: &UdpSocket, req: &[u8]) -> Result<Vec<u8>> {
    let mut buf = vec![0u8; 2048];
    for attempt in 0..3u64 {
        sock.send(req).await?;
        match tokio::time::timeout(Duration::from_secs(3 + attempt * 2), sock.recv(&mut buf)).await
        {
            Ok(Ok(n)) => return Ok(buf[..n].to_vec()),
            Ok(Err(e)) => return Err(e.into()),
            Err(_) => continue,
        }
    }
    bail!("timed out")
}

fn rand_u32() -> u32 {
    let b = uuid::Uuid::new_v4();
    u32::from_be_bytes(b.as_bytes()[0..4].try_into().unwrap_or_default())
}

pub const PUBLIC_TRACKERS_URL: &str =
    "https://raw.githubusercontent.com/ngosang/trackerslist/master/trackers_best.txt";
pub const ALL_TRACKERS_URL: &str =
    "https://raw.githubusercontent.com/ngosang/trackerslist/master/trackers_all.txt";

const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(6);
const FASTEST_KEPT: usize = 25;
pub const MAX_PARALLEL: u32 = 128;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackerSpeed {
    pub url: String,
    pub ms: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FastestTrackers {
    pub checked: usize,
    pub answered: usize,
    pub fastest: Vec<TrackerSpeed>,
}

pub fn parse_list(text: &str) -> Vec<String> {
    let mut v: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && l.contains("://"))
        .map(str::to_string)
        .collect();
    dedup(&mut v);
    v
}

pub async fn fetch_list(client: &reqwest::Client, url: &str) -> Result<Vec<String>> {
    let text = client
        .get(url)
        .timeout(Duration::from_secs(15))
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    Ok(parse_list(&text))
}

pub async fn fetch_public_trackers(client: &reqwest::Client) -> Result<Vec<String>> {
    fetch_list(client, PUBLIC_TRACKERS_URL).await
}

pub const AUTOMATIC_PARALLEL: usize = 16;

pub fn parallel_checks(chosen: u32) -> usize {
    match chosen {
        0 => AUTOMATIC_PARALLEL,
        n => n.min(MAX_PARALLEL) as usize,
    }
}

async fn answer_time(client: &reqwest::Client, tracker: &str) -> Option<Duration> {
    let url = url::Url::parse(tracker).ok()?;
    match url.scheme() {
        "udp" if crate::net::through_tor() => None,
        "udp" => {
            let addr = tokio::time::timeout(
                LOOKUP_TIMEOUT,
                tokio::net::lookup_host((url.host_str()?, url.port()?)),
            )
            .await
            .ok()?
            .ok()?
            .min_by_key(|a| !a.is_ipv4())?;
            udp_answer_time(addr).await
        }
        "http" | "https" => {
            let started = Instant::now();
            let answer = client
                .get(url)
                .timeout(PROBE_TIMEOUT)
                .send()
                .await
                .ok()?
                .bytes()
                .await
                .ok()?;
            matches!(Bencode::parse(&answer), Some(Bencode::Dict(_))).then(|| started.elapsed())
        }
        _ => None,
    }
}

pub async fn locate(tracker: &str) -> Option<(std::net::IpAddr, Option<u32>)> {
    if crate::net::through_tor() {
        return None;
    }
    let url = url::Url::parse(tracker).ok()?;
    let port = url.port_or_known_default()?;
    let host = url.host_str()?.trim_matches(['[', ']']).to_string();
    let addr = tokio::time::timeout(LOOKUP_TIMEOUT, tokio::net::lookup_host((host, port)))
        .await
        .ok()?
        .ok()?
        .min_by_key(|a| !a.is_ipv4())?;
    let ms = if url.scheme() == "udp" {
        udp_answer_time(addr).await.map(crate::geoip::whole_ms)
    } else {
        crate::geoip::connect_time(addr).await
    };
    Some((addr.ip(), ms))
}

async fn udp_answer_time(addr: SocketAddr) -> Option<Duration> {
    let bind = crate::net::query_source(addr.ip(), crate::net::bound()).ok()?;
    let sock = UdpSocket::bind(bind).await.ok()?;
    sock.connect(addr).await.ok()?;
    let mut buf = [0u8; 64];
    for wait in [1000, 2000] {
        let tid = rand_u32();
        let mut req = [0u8; 16];
        req[..8].copy_from_slice(&0x0417_2710_1980u64.to_be_bytes());
        req[12..].copy_from_slice(&tid.to_be_bytes());
        let started = Instant::now();
        sock.send(&req).await.ok()?;
        if let Ok(Ok(n)) =
            tokio::time::timeout(Duration::from_millis(wait), sock.recv(&mut buf)).await
        {
            if n >= 16 && buf[..4] == [0; 4] && buf[4..8] == tid.to_be_bytes() {
                return Some(started.elapsed());
            }
        }
    }
    None
}

async fn check(
    client: &reqwest::Client,
    trackers: Vec<String>,
    parallel: usize,
) -> (Vec<TrackerSpeed>, Vec<String>) {
    use futures_util::StreamExt;
    let results: Vec<(String, Option<Duration>)> = futures_util::stream::iter(trackers)
        .map(|url| async move {
            let took = answer_time(client, &url).await;
            (url, took)
        })
        .buffer_unordered(parallel.max(1))
        .collect()
        .await;
    let mut answered = Vec::new();
    let mut silent = Vec::new();
    for (url, took) in results {
        match took {
            Some(t) => answered.push(TrackerSpeed {
                url,
                ms: t.as_millis().min(u32::MAX as u128) as u32,
            }),
            None => silent.push(url),
        }
    }
    (answered, silent)
}

pub async fn rank(
    client: &reqwest::Client,
    trackers: Vec<String>,
    known: &[String],
    parallel: usize,
) -> FastestTrackers {
    let checked = trackers.len();
    let (mut fastest, silent) = check(client, trackers, parallel).await;
    if !silent.is_empty() {
        let (late, _) = check(client, silent, (parallel / 2).clamp(1, 12)).await;
        fastest.extend(late);
    }
    let answered = fastest.len();
    fastest.sort_by_key(|t| (!known.contains(&t.url), t.ms));
    fastest.truncate(FASTEST_KEPT);
    fastest.sort_by_key(|t| t.ms);
    FastestTrackers {
        checked,
        answered,
        fastest,
    }
}

impl FastestTrackers {
    pub fn unmeasured(list: Vec<String>) -> Self {
        Self {
            checked: list.len(),
            answered: 0,
            fastest: list
                .into_iter()
                .map(|url| TrackerSpeed { url, ms: 0 })
                .collect(),
        }
    }
}

pub async fn find_fastest(client: &reqwest::Client, parallel: u32) -> Result<FastestTrackers> {
    let (all, best) = tokio::join!(
        fetch_list(client, ALL_TRACKERS_URL),
        fetch_list(client, PUBLIC_TRACKERS_URL)
    );
    let (mut list, known) = match (all, best) {
        (Ok(a), Ok(b)) => ([b.clone(), a].concat(), b),
        (Ok(a), Err(_)) => (a, Vec::new()),
        (Err(_), Ok(b)) => (b, Vec::new()),
        (Err(e), Err(_)) => return Err(e),
    };
    dedup(&mut list);
    Ok(rank(client, list, &known, parallel_checks(parallel)).await)
}

#[cfg(test)]
mod tests;
