use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};

const MAX_PEM: u64 = 256 * 1024;

#[derive(Serialize, Deserialize)]
struct Saved {
    certificate: String,
    key: String,
}

fn hash_bytes(hash: &str) -> Option<[u8; 20]> {
    use std::str::FromStr;
    librqbit_core::hash_id::Id20::from_str(hash)
        .ok()
        .map(|id| id.0)
}

fn file_of(dir: &Path, hash: &str) -> Result<PathBuf> {
    hash_bytes(hash).ok_or_else(|| anyhow!("{hash} is not an info hash"))?;
    Ok(dir.join(format!("{}.json", hash.to_ascii_lowercase())))
}

fn read_pem(path: &Path) -> Result<String> {
    let size = std::fs::metadata(path)
        .with_context(|| format!("{} cannot be read", path.display()))?
        .len();
    if size > MAX_PEM {
        bail!("{} is too big to be a certificate or a key", path.display());
    }
    String::from_utf8(crate::util::read_chosen(path, MAX_PEM)?)
        .map_err(|_| anyhow!("{} is not a PEM text file", path.display()))
}

pub fn install(dir: &Path, hash: &str, certificate: &Path, key: &Path) -> Result<()> {
    let certificate = read_pem(certificate)?;
    let key = read_pem(key)?;
    let id = hash_bytes(hash).ok_or_else(|| anyhow!("{hash} is not an info hash"))?;
    librqbit::set_ssl_credentials(
        id,
        Some((certificate.clone().into_bytes(), key.clone().into_bytes())),
    )?;
    std::fs::create_dir_all(dir)?;
    let saved = Saved {
        certificate,
        key: crate::secret::protect(&key).unwrap_or(key),
    };
    crate::util::write_private(&file_of(dir, hash)?, &serde_json::to_vec(&saved)?)
}

pub fn remove(dir: &Path, hash: &str) {
    if let Some(id) = hash_bytes(hash) {
        let _ = librqbit::set_ssl_credentials(id, None);
    }
    if let Ok(file) = file_of(dir, hash) {
        let _ = std::fs::remove_file(file);
    }
}

fn load(path: &Path) -> Result<()> {
    let hash = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(hash_bytes)
        .ok_or_else(|| anyhow!("the file name is not an info hash"))?;
    let saved: Saved = serde_json::from_slice(&std::fs::read(path)?)?;
    let key = if saved.key.starts_with(crate::secret::PREFIX) {
        crate::secret::unprotect(&saved.key)
            .ok_or_else(|| anyhow!("the key was saved by another user or computer"))?
    } else {
        saved.key
    };
    librqbit::set_ssl_credentials(
        hash,
        Some((saved.certificate.into_bytes(), key.into_bytes())),
    )
}

pub fn load_all(dir: &Path) {
    let Ok(list) = std::fs::read_dir(dir) else {
        return;
    };
    for path in list.flatten().map(|e| e.path()) {
        if path.extension().is_some_and(|e| e == "json") {
            if let Err(e) = load(&path) {
                tracing::warn!("could not load the certificate {}: {e:#}", path.display());
            }
        }
    }
}

pub fn state(hash: &str) -> Option<bool> {
    librqbit::ssl_ready(&hash_bytes(hash)?)
}
