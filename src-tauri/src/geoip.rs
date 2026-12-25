use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use parking_lot::Mutex;

const MARKER: &[u8] = b"\xab\xcd\xefMaxMind.com";
const METADATA_ROOM: u64 = 128 * 1024;
const MAX_VALUE: usize = 16 * 1024;
const MAX_DEPTH: u32 = 12;
const MAX_FIELDS: usize = 512;
const REMEMBERED: usize = 4096;
const MAX_PACKED: usize = 32 * 1024 * 1024;
const MAX_UNPACKED: u64 = 128 * 1024 * 1024;
const FRESH_FOR: Duration = Duration::from_secs(35 * 24 * 3600);
const RETRY_AFTER_MS: i64 = 3 * 3600 * 1000;
const PING_TIMEOUT: Duration = Duration::from_secs(4);
const FILE_NAME: &str = "countries.mmdb";

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Text(String),
    Number(u64),
    Map(Vec<(String, Value)>),
    Other,
}

impl Value {
    fn get(&self, name: &str) -> Option<&Value> {
        match self {
            Value::Map(fields) => fields.iter().find(|(k, _)| k == name).map(|(_, v)| v),
            _ => None,
        }
    }

    fn number(&self) -> Option<u64> {
        match self {
            Value::Number(n) => Some(*n),
            _ => None,
        }
    }

    fn text(&self) -> Option<&str> {
        match self {
            Value::Text(s) => Some(s),
            _ => None,
        }
    }
}

struct Source<R> {
    inner: R,
    len: u64,
}

impl<R: Read + Seek> Source<R> {
    fn new(mut inner: R) -> Result<Self> {
        let len = inner.seek(SeekFrom::End(0))?;
        Ok(Self { inner, len })
    }

    fn bytes(&mut self, at: u64, count: usize) -> Result<Vec<u8>> {
        let end = at
            .checked_add(count as u64)
            .ok_or_else(|| anyhow!("the country list points outside itself"))?;
        if end > self.len {
            bail!("the country list points outside itself");
        }
        self.inner.seek(SeekFrom::Start(at))?;
        let mut buf = vec![0u8; count];
        self.inner.read_exact(&mut buf)?;
        Ok(buf)
    }

    fn number(&mut self, at: u64, count: usize) -> Result<u64> {
        if count > 8 {
            bail!("a number in the country list is too long");
        }
        Ok(self
            .bytes(at, count)?
            .iter()
            .fold(0, |n, b| (n << 8) | u64::from(*b)))
    }

    fn value(
        &mut self,
        base: u64,
        at: u64,
        depth: u32,
        budget: &mut usize,
    ) -> Result<(Value, u64)> {
        if depth > MAX_DEPTH || *budget == 0 {
            bail!("the country list is nested too deeply");
        }
        *budget -= 1;
        let first = self.bytes(at, 1)?[0];
        let mut at = at + 1;
        let mut kind = first >> 5;
        if kind == 1 {
            let size = usize::from((first >> 3) & 3);
            let low = u64::from(first & 7);
            let rest = self.number(at, size + 1)?;
            at += size as u64 + 1;
            let target = match size {
                0 => (low << 8) | rest,
                1 => ((low << 16) | rest) + 2048,
                2 => ((low << 24) | rest) + 526_336,
                _ => rest,
            };
            let to = base
                .checked_add(target)
                .ok_or_else(|| anyhow!("the country list points outside itself"))?;
            let (value, _) = self.value(base, to, depth + 1, budget)?;
            return Ok((value, at));
        }
        if kind == 0 {
            kind = self.bytes(at, 1)?[0].saturating_add(7);
            at += 1;
        }
        let mut size = usize::from(first & 31);
        if size >= 29 {
            let more = size - 28;
            let extra = self.number(at, more)? as usize;
            at += more as u64;
            size = extra + [29, 285, 65_821][more - 1];
        }
        match kind {
            2 | 4 => {
                if size > MAX_VALUE {
                    bail!("a text in the country list is too long");
                }
                let raw = self.bytes(at, size)?;
                let text = String::from_utf8_lossy(&raw).into_owned();
                Ok((Value::Text(text), at + size as u64))
            }
            5 | 6 | 9 => Ok((Value::Number(self.number(at, size)?), at + size as u64)),
            7 => {
                if size > MAX_FIELDS {
                    bail!("a record in the country list is too large");
                }
                let mut fields = Vec::with_capacity(size.min(16));
                for _ in 0..size {
                    let (name, next) = self.value(base, at, depth + 1, budget)?;
                    let (value, next) = self.value(base, next, depth + 1, budget)?;
                    at = next;
                    if let Value::Text(name) = name {
                        fields.push((name, value));
                    }
                }
                Ok((Value::Map(fields), at))
            }
            11 => {
                if size > MAX_FIELDS {
                    bail!("a list in the country list is too large");
                }
                for _ in 0..size {
                    at = self.value(base, at, depth + 1, budget)?.1;
                }
                Ok((Value::Other, at))
            }
            14 => Ok((Value::Other, at)),
            3 | 8 | 10 | 15 => Ok((Value::Other, at + size as u64)),
            _ => bail!("the country list has an unknown kind of value"),
        }
    }
}

struct Countries<R> {
    source: Source<R>,
    nodes: u64,
    record_bits: u64,
    v6: bool,
    v4_start: u64,
    known: HashMap<IpAddr, Option<String>>,
}

impl<R: Read + Seek> Countries<R> {
    fn open(inner: R) -> Result<Self> {
        let mut source = Source::new(inner)?;
        let room = source.len.min(METADATA_ROOM);
        let start = source.len - room;
        let tail = source.bytes(start, room as usize)?;
        let marker = tail
            .windows(MARKER.len())
            .rposition(|w| w == MARKER)
            .ok_or_else(|| anyhow!("this is not a country list"))?;
        let meta_at = start + (marker + MARKER.len()) as u64;
        let (meta, _) = source.value(meta_at, meta_at, 0, &mut 4096)?;
        let number = |name: &str| {
            meta.get(name)
                .and_then(Value::number)
                .ok_or_else(|| anyhow!("the country list has no {name}"))
        };
        let nodes = number("node_count")?;
        let record_bits = number("record_size")?;
        if !matches!(record_bits, 24 | 28 | 32) {
            bail!("the country list uses an unknown record size");
        }
        let tree = nodes
            .checked_mul(record_bits / 4)
            .ok_or_else(|| anyhow!("the country list is damaged"))?;
        if nodes == 0 || tree + 16 > source.len {
            bail!("the country list is not complete");
        }
        let mut list = Self {
            source,
            nodes,
            record_bits,
            v6: number("ip_version")? == 6,
            v4_start: 0,
            known: HashMap::new(),
        };
        if list.v6 {
            let mut node = 0;
            for _ in 0..96 {
                if node >= list.nodes {
                    break;
                }
                node = list.child(node, false)?;
            }
            list.v4_start = node;
        }
        Ok(list)
    }

    fn child(&mut self, node: u64, right: bool) -> Result<u64> {
        let width = self.record_bits / 4;
        let raw = self.source.bytes(node * width, width as usize)?;
        let n = |b: &[u8]| b.iter().fold(0u64, |n, b| (n << 8) | u64::from(*b));
        Ok(match (self.record_bits, right) {
            (24, false) => n(&raw[..3]),
            (24, true) => n(&raw[3..6]),
            (28, false) => (u64::from(raw[3] >> 4) << 24) | n(&raw[..3]),
            (28, true) => (u64::from(raw[3] & 15) << 24) | n(&raw[4..7]),
            (_, false) => n(&raw[..4]),
            (_, true) => n(&raw[4..8]),
        })
    }

    fn search(&mut self, ip: IpAddr) -> Result<Option<String>> {
        let (bits, count, mut node) = match ip {
            IpAddr::V4(ip) => (u128::from(u32::from(ip)) << 96, 32, self.v4_start),
            IpAddr::V6(_) if !self.v6 => return Ok(None),
            IpAddr::V6(ip) => (u128::from(ip), 128, 0),
        };
        for i in 0..count {
            if node >= self.nodes {
                break;
            }
            node = self.child(node, (bits >> (127 - i)) & 1 == 1)?;
        }
        if node <= self.nodes {
            return Ok(None);
        }
        let base = self.nodes * (self.record_bits / 4) + 16;
        let offset = (node - self.nodes)
            .checked_sub(16)
            .ok_or_else(|| anyhow!("the country list is damaged"))?;
        let (record, _) = self.source.value(base, base + offset, 0, &mut 4096)?;
        Ok(["country", "registered_country"].iter().find_map(|name| {
            record
                .get(name)?
                .get("iso_code")?
                .text()
                .and_then(country_code)
        }))
    }

    fn country(&mut self, ip: IpAddr) -> Option<String> {
        let ip = ip.to_canonical();
        if let Some(found) = self.known.get(&ip) {
            return found.clone();
        }
        let found = self.search(ip).unwrap_or_default();
        if self.known.len() >= REMEMBERED {
            self.known.clear();
        }
        self.known.insert(ip, found.clone());
        found
    }
}

fn country_code(text: &str) -> Option<String> {
    (text.len() == 2 && text.bytes().all(|b| b.is_ascii_alphabetic()) && text != "ZZ")
        .then(|| text.to_ascii_uppercase())
}

static LIST: Mutex<Option<Countries<File>>> = Mutex::new(None);
static FETCHING: AtomicBool = AtomicBool::new(false);
static TRIED_AT: AtomicI64 = AtomicI64::new(0);

pub fn public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => !crate::util::private_v4(ip) && !ip.is_multicast() && !ip.is_broadcast(),
        IpAddr::V6(ip) => !crate::util::private_v6(ip) && !ip.is_multicast(),
    }
}

pub fn country(ip: IpAddr) -> Option<String> {
    if !public(ip) {
        return None;
    }
    LIST.lock().as_mut()?.country(ip)
}

pub async fn country_when_ready(ip: IpAddr) -> Option<String> {
    for _ in 0..60 {
        if !FETCHING.load(Ordering::Acquire) {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    country(ip)
}

fn unload() {
    *LIST.lock() = None;
}

fn file_in(dir: &Path) -> PathBuf {
    dir.join(FILE_NAME)
}

fn fresh(path: &Path) -> bool {
    path.metadata()
        .and_then(|m| m.modified())
        .is_ok_and(|at| at.elapsed().map_or(true, |age| age < FRESH_FOR))
}

fn list_urls(year: i32, month: u32) -> [String; 2] {
    let before = if month == 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    };
    [(year, month), before].map(|(y, m)| {
        format!("https://download.db-ip.com/free/dbip-country-lite-{y:04}-{m:02}.mmdb.gz")
    })
}

fn unpack(packed: &[u8]) -> Result<Vec<u8>> {
    if packed.get(..2) != Some(&[0x1f, 0x8b]) {
        return Ok(packed.to_vec());
    }
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(packed)
        .take(MAX_UNPACKED + 1)
        .read_to_end(&mut out)?;
    if out.len() as u64 > MAX_UNPACKED {
        bail!("the country list is too large");
    }
    Ok(out)
}

fn store(dir: &Path, packed: &[u8]) -> Result<()> {
    let raw = unpack(packed)?;
    Countries::open(std::io::Cursor::new(&raw))?;
    std::fs::create_dir_all(dir)?;
    let target = file_in(dir);
    let part = target.with_extension("part");
    std::fs::write(&part, &raw)?;
    unload();
    std::fs::rename(&part, &target)?;
    Ok(())
}

async fn fetch(client: &reqwest::Client, url: &str) -> Result<Vec<u8>> {
    let mut resp = client
        .get(url)
        .timeout(Duration::from_secs(300))
        .send()
        .await?
        .error_for_status()?;
    let mut out = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if out.len() + chunk.len() > MAX_PACKED {
            bail!("the country list is too large");
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

fn load(dir: &Path) -> bool {
    let mut list = LIST.lock();
    if list.is_none() {
        *list = File::open(file_in(dir))
            .context("no country list yet")
            .and_then(Countries::open)
            .ok();
    }
    list.is_some()
}

pub fn prepare(client: reqwest::Client, dir: PathBuf) {
    let loaded = load(&dir);
    if loaded && fresh(&file_in(&dir)) {
        return;
    }
    let now = chrono::Utc::now();
    let stamp = now.timestamp_millis();
    if stamp - TRIED_AT.load(Ordering::Relaxed) < RETRY_AFTER_MS
        || FETCHING.swap(true, Ordering::AcqRel)
    {
        return;
    }
    TRIED_AT.store(stamp, Ordering::Relaxed);
    tauri::async_runtime::spawn(async move {
        use chrono::Datelike;
        for url in list_urls(now.year(), now.month()) {
            let stored = match fetch(&client, &url).await {
                Ok(packed) => {
                    let dir = dir.clone();
                    tokio::task::spawn_blocking(move || store(&dir, &packed))
                        .await
                        .map_err(anyhow::Error::from)
                        .and_then(|r| r)
                }
                Err(e) => Err(e),
            };
            match stored {
                Ok(()) => {
                    load(&dir);
                    break;
                }
                Err(e) => tracing::info!("the country list was not updated: {e:#}"),
            }
        }
        FETCHING.store(false, Ordering::Release);
    });
}

pub async fn connect_time(addr: SocketAddr) -> Option<u32> {
    let from = crate::net::query_source(addr.ip(), crate::net::bound()).ok()?;
    let socket = if addr.is_ipv4() {
        tokio::net::TcpSocket::new_v4()
    } else {
        tokio::net::TcpSocket::new_v6()
    }
    .ok()?;
    if crate::net::bound().is_some() {
        socket.bind(from).ok()?;
    }
    let started = Instant::now();
    tokio::time::timeout(PING_TIMEOUT, socket.connect(addr))
        .await
        .ok()?
        .ok()?;
    Some(whole_ms(started.elapsed()))
}

pub fn whole_ms(took: Duration) -> u32 {
    took.as_millis().clamp(1, u128::from(u32::MAX)) as u32
}

#[cfg(test)]
mod tests;
