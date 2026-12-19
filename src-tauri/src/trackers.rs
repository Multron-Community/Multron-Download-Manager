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
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WebSeedFile {
    pub path: Vec<String>,
    pub length: u64,
    pub urls: Vec<String>,
}

fn web_seed_url(seed: &str, parts: &[String]) -> Option<String> {
    let mut url = url::Url::parse(seed).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    if !seed.ends_with('/') {
        return (parts.len() == 1).then(|| url.to_string());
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

pub fn web_seed_files(torrent: &[u8]) -> Vec<WebSeedFile> {
    let Some(root) = Bencode::parse(torrent) else {
        return Vec::new();
    };
    let mut seeds: Vec<String> = match root.get("url-list") {
        Some(Bencode::List(l)) => l.iter().filter_map(Bencode::as_str).collect(),
        Some(b) => b.as_str().into_iter().collect(),
        None => Vec::new(),
    };
    seeds.retain(|s| s.starts_with("http://") || s.starts_with("https://"));
    seeds.sort_by_key(|s| !s.contains("archive.org/download/"));
    dedup(&mut seeds);
    let Some(info) = root.get("info") else {
        return Vec::new();
    };
    let Some(name) = info.get("name").and_then(Bencode::as_str) else {
        return Vec::new();
    };
    let entries: Vec<(Vec<String>, u64)> = match info.get("files").and_then(Bencode::as_list) {
        Some(files) => files
            .iter()
            .filter_map(|f| {
                let parts: Vec<String> = f
                    .get("path")?
                    .as_list()?
                    .iter()
                    .filter_map(Bencode::as_str)
                    .collect();
                let len = f.get("length")?.as_int()?;
                (!parts.is_empty()).then_some((parts, len.max(0) as u64))
            })
            .collect(),
        None => match info.get("length").and_then(Bencode::as_int) {
            Some(len) => vec![(Vec::new(), len.max(0) as u64)],
            None => return Vec::new(),
        },
    };
    entries
        .into_iter()
        .map(|(path, length)| {
            let mut full = vec![name.clone()];
            full.extend(path.iter().cloned());
            let urls = seeds
                .iter()
                .filter_map(|s| web_seed_url(s, &full))
                .collect();
            WebSeedFile {
                path: if path.is_empty() {
                    vec![name.clone()]
                } else {
                    path
                },
                length,
                urls,
            }
        })
        .filter(|f| !f.urls.is_empty())
        .collect()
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

pub async fn scrape(
    client: &reqwest::Client,
    tracker: &str,
    info_hash: &[u8; 20],
) -> Result<ScrapeStats> {
    let lower = tracker.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        scrape_http(client, tracker, info_hash).await
    } else if lower.starts_with("udp://") {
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
    let bind: SocketAddr = if addr.is_ipv4() {
        "0.0.0.0:0".parse()?
    } else {
        "[::]:0".parse()?
    };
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

async fn fetch_list(client: &reqwest::Client, url: &str) -> Result<Vec<String>> {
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
mod tests {
    use super::*;

    fn bstr(s: &str) -> String {
        format!("{}:{s}", s.len())
    }

    #[test]
    fn web_seed_files_of_a_multi_file_archive_org_torrent() {
        let t = format!(
            "d8:url-listl{}{}{}e4:infod5:filesld6:lengthi10e4:pathl{}{}eed6:lengthi5e4:pathl{}eee4:name{}12:piece lengthi16384eee",
            bstr("https://archive.org/download/"),
            bstr("http://ia601803.us.archive.org/12/items/"),
            bstr("ftp://example.com/"),
            bstr("disk 1"),
            bstr("setup.exe"),
            bstr("readme.txt"),
            bstr("windows-95-starter-pack")
        );
        let files = web_seed_files(t.as_bytes());
        assert_eq!(files.len(), 2);
        assert_eq!(
            files[0].path,
            vec!["disk 1".to_string(), "setup.exe".to_string()]
        );
        assert_eq!(files[0].length, 10);
        assert_eq!(
            files[0].urls,
            vec![
                "https://archive.org/download/windows-95-starter-pack/disk%201/setup.exe".to_string(),
                "http://ia601803.us.archive.org/12/items/windows-95-starter-pack/disk%201/setup.exe".to_string()
            ]
        );
        assert_eq!(
            files[1].urls[0],
            "https://archive.org/download/windows-95-starter-pack/readme.txt"
        );
    }

    #[test]
    fn web_seed_files_of_a_single_file_torrent() {
        let file_seed = format!(
            "d8:url-list{}4:infod6:lengthi7e4:name{}ee",
            bstr("https://example.com/files/a.iso"),
            bstr("a.iso")
        );
        let files = web_seed_files(file_seed.as_bytes());
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, vec!["a.iso".to_string()]);
        assert_eq!(
            files[0].urls,
            vec!["https://example.com/files/a.iso".to_string()]
        );
        let folder_seed = format!(
            "d8:url-list{}4:infod6:lengthi7e4:name{}ee",
            bstr("https://example.com/files/"),
            bstr("a b.iso")
        );
        assert_eq!(
            web_seed_files(folder_seed.as_bytes())[0].urls[0],
            "https://example.com/files/a%20b.iso"
        );
        let no_seed = format!("d4:infod6:lengthi7e4:name{}ee", bstr("a.iso"));
        assert!(web_seed_files(no_seed.as_bytes()).is_empty());
    }

    #[tokio::test]
    async fn the_fastest_tracker_comes_first_and_silent_ones_are_left_out() {
        async fn tracker(wait: u64) -> String {
            let sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let url = format!("udp://{}/announce", sock.local_addr().unwrap());
            tokio::spawn(async move {
                let mut buf = [0u8; 64];
                while let Ok((n, from)) = sock.recv_from(&mut buf).await {
                    assert_eq!(n, 16);
                    tokio::time::sleep(Duration::from_millis(wait)).await;
                    let mut answer = vec![0u8; 4];
                    answer.extend_from_slice(&buf[12..16]);
                    answer.extend_from_slice(&[7; 8]);
                    let _ = sock.send_to(&answer, from).await;
                }
            });
            url
        }
        let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let slow = tracker(300).await;
        let fast = tracker(0).await;
        let list = vec![
            slow.clone(),
            format!("udp://{}", silent.local_addr().unwrap()),
            "wss://not.supported/announce".to_string(),
            fast.clone(),
        ];
        let found = rank(&reqwest::Client::new(), list, &[], 4).await;
        assert_eq!((found.checked, found.answered), (4, 2));
        let order: Vec<&str> = found.fastest.iter().map(|t| t.url.as_str()).collect();
        assert_eq!(order, [fast.as_str(), slow.as_str()]);
    }

    #[test]
    fn the_number_of_parallel_checks_stays_sensible() {
        assert_eq!(parallel_checks(0), AUTOMATIC_PARALLEL);
        assert_eq!(parallel_checks(32), 32);
        assert_eq!(parallel_checks(100_000), MAX_PARALLEL as usize);
    }

    #[tokio::test]
    #[ignore = "needs network access"]
    async fn live_fastest_public_trackers() {
        let client = reqwest::Client::new();
        let started = Instant::now();
        let found = find_fastest(&client, 0).await.unwrap();
        println!(
            "{:.1} s, {}/{} answered",
            started.elapsed().as_secs_f64(),
            found.answered,
            found.checked
        );
        for t in &found.fastest {
            println!("{:>5} ms  {}", t.ms, t.url);
        }
        assert!(!found.fastest.is_empty());
    }

    #[test]
    fn bencode_roundtrip() {
        let data = b"d8:announce14:http://t/annou4:infod12:piece lengthi16384e7:privatei1eee";
        let root = Bencode::parse(data).unwrap();
        assert_eq!(
            root.get("announce").unwrap().as_str().unwrap(),
            "http://t/annou"
        );
        let m = read_metainfo(data);
        assert_eq!(m.piece_length, Some(16384));
        assert!(m.private);
        assert_eq!(m.trackers, vec!["http://t/annou".to_string()]);
    }

    #[test]
    fn magnets() {
        let m = "magnet:?xt=urn:btih:ABCDEF0123456789ABCDEF0123456789ABCDEF01&tr=udp%3A%2F%2Ft1%3A80&tr=http%3A%2F%2Ft2%2Fannounce";
        assert_eq!(
            magnet_trackers(m),
            vec!["udp://t1:80", "http://t2/announce"]
        );
        assert_eq!(
            magnet_info_hash(m).as_deref(),
            Some("abcdef0123456789abcdef0123456789abcdef01")
        );
    }
}
