use super::*;

pub(super) const MAX_CACHED: usize = 50_000;
pub(super) const ANALYZED_FOR: u64 = 24 * 3600;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Cache {
    #[serde(default)]
    pub(super) files: HashMap<String, (u64, u64, String)>,
    #[serde(default)]
    pub(super) analyzed: HashMap<String, u64>,
    #[serde(skip)]
    pub(super) changed: bool,
}

pub(super) static FINGERPRINTS: Mutex<Option<(PathBuf, Cache)>> = Mutex::new(None);

pub(super) fn modified(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64)
}

pub(super) fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub(super) fn write_cache(path: &Path, c: &Cache) {
    if let Ok(bytes) = serde_json::to_vec(c) {
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

pub(super) fn with_cache<T>(cache: &Path, f: impl FnOnce(&mut Cache) -> T) -> Option<T> {
    let mut guard = FINGERPRINTS.lock().ok()?;
    if guard.as_ref().is_none_or(|(p, _)| p != cache) {
        if let Some((old, c)) = guard.as_ref() {
            write_cache(old, c);
        }
        let loaded: Cache = std::fs::read(cache)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        *guard = Some((cache.to_path_buf(), loaded));
    }
    guard.as_mut().map(|(_, c)| f(c))
}

pub(super) fn cached_fingerprint(cache: &Path, path: &Path) -> Option<(String, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let key = path.to_string_lossy().into_owned();
    with_cache(cache, |c| {
        let (size, stamp, sha) = c.files.get(&key)?;
        (*size == meta.len() && *stamp == modified(&meta)).then(|| (sha.clone(), *size))
    })
    .flatten()
}

pub(super) fn remember_fingerprint(cache: &Path, path: &Path, sha256: &str, size: u64) {
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    with_cache(cache, |c| {
        if c.files.len() >= MAX_CACHED {
            let mut keep = false;
            c.files.retain(|_, _| {
                keep = !keep;
                keep
            });
        }
        c.changed = true;
        c.files.insert(
            path.to_string_lossy().into_owned(),
            (size, modified(&meta), sha256.to_string()),
        );
    });
}

pub(super) fn remember_analyzed(cache: &Path, sha256: &str) {
    with_cache(cache, |c| {
        let now = now_secs();
        c.analyzed
            .retain(|_, at| now.saturating_sub(*at) < ANALYZED_FOR);
        c.changed = true;
        c.analyzed.insert(sha256.to_string(), now);
    });
}

pub(super) fn recently_analyzed(cache: &Path, sha256: &str) -> bool {
    with_cache(cache, |c| {
        c.analyzed
            .get(sha256)
            .is_some_and(|at| now_secs().saturating_sub(*at) < ANALYZED_FOR)
    })
    .unwrap_or(false)
}

pub fn learn_fingerprint(cache: &Path, path: &Path, sha256: &str) {
    if let Ok(meta) = std::fs::metadata(path) {
        remember_fingerprint(cache, path, &sha256.to_ascii_uppercase(), meta.len());
    }
}

pub(super) fn save_fingerprints(cache: &Path) {
    if let Ok(mut g) = FINGERPRINTS.lock() {
        if let Some((p, c)) = g.as_mut().filter(|(p, c)| p == cache && c.changed) {
            write_cache(p, c);
            c.changed = false;
        }
    }
}

pub(super) async fn fingerprint(
    path: &Path,
    options: &Options,
    stop: &AtomicBool,
) -> Result<(String, u64)> {
    let (file, cache) = (path.to_path_buf(), options.cache.clone());
    let (known, size) = tokio::task::spawn_blocking(move || {
        let known = cache.as_deref().and_then(|c| cached_fingerprint(c, &file));
        (known, std::fs::metadata(&file).map_or(0, |m| m.len()))
    })
    .await?;
    if let Some(hit) = known {
        return Ok(hit);
    }
    let _turn = tokio::select! {
        p = READING.acquire_many(options.share(size)) => p?,
        _ = until_stopped(stop) => bail!(STOPPED),
    };
    let halt = StopOnDrop(Arc::new(AtomicBool::new(false)));
    let (file, cache, halted) = (path.to_path_buf(), options.cache.clone(), halt.0.clone());
    let work = tokio::task::spawn_blocking(move || {
        let (sha256, size) = hash_file(&file, &halted)?;
        if let Some(c) = cache.as_deref() {
            remember_fingerprint(c, &file, &sha256, size);
        }
        Ok((sha256, size))
    });
    tokio::select! {
        r = work => r?,
        _ = until_stopped(stop) => bail!(STOPPED),
    }
}

pub(super) fn hash_file(path: &Path, stop: &AtomicBool) -> Result<(String, u64)> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let room = file.metadata().map_or(READ_BUFFER as u64, |m| m.len());
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; (room as usize).clamp(CHUNK / 16, READ_BUFFER)];
    let mut size = 0u64;
    loop {
        if stopped(stop) {
            bail!(STOPPED);
        }
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        size += n as u64;
    }
    Ok((hex::encode_upper(hasher.finalize()), size))
}
