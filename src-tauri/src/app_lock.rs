use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const ROUNDS: u32 = 210_000;
const SHORTEST: usize = 4;
const BLOCK: usize = 64;

#[derive(Serialize, Deserialize)]
struct Saved {
    rounds: u32,
    salt: String,
    hash: String,
}

struct Tries {
    wrong: u32,
    until: Option<Instant>,
}

static TRIES: parking_lot::Mutex<Tries> = parking_lot::Mutex::new(Tries {
    wrong: 0,
    until: None,
});

fn file(data: &Path) -> PathBuf {
    data.join("lock.json")
}

fn keyed(inner: &Sha256, outer: &Sha256, data: &[&[u8]]) -> [u8; 32] {
    let mut first = inner.clone();
    for d in data {
        first.update(d);
    }
    let mut second = outer.clone();
    second.update(first.finalize());
    second.finalize().into()
}

fn stretch(password: &str, salt: &[u8], rounds: u32) -> [u8; 32] {
    let mut key = [0u8; BLOCK];
    if password.len() > BLOCK {
        key[..32].copy_from_slice(&Sha256::digest(password));
    } else {
        key[..password.len()].copy_from_slice(password.as_bytes());
    }
    let mut inner = Sha256::new();
    inner.update(key.map(|b| b ^ 0x36));
    let mut outer = Sha256::new();
    outer.update(key.map(|b| b ^ 0x5c));
    let mut last = keyed(&inner, &outer, &[salt, &1u32.to_be_bytes()]);
    let mut sum = last;
    for _ in 1..rounds.max(1) {
        last = keyed(&inner, &outer, &[&last]);
        for (s, l) in sum.iter_mut().zip(last) {
            *s ^= l;
        }
    }
    sum
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

pub fn is_set(data: &Path) -> bool {
    file(data).is_file()
}

pub fn check(data: &Path, password: &str) -> Result<bool> {
    {
        let tries = TRIES.lock();
        if let Some(until) = tries.until.filter(|u| *u > Instant::now()) {
            let left = (until - Instant::now()).as_secs() + 1;
            bail!("too many wrong passwords, try again in {left} seconds");
        }
    }
    let saved: Saved = serde_json::from_slice(&std::fs::read(file(data))?)
        .context("the saved app lock is damaged")?;
    let salt = hex::decode(&saved.salt)?;
    let good = same(
        &stretch(password, &salt, saved.rounds.min(ROUNDS * 10)),
        &hex::decode(&saved.hash)?,
    );
    let mut tries = TRIES.lock();
    if good {
        *tries = Tries {
            wrong: 0,
            until: None,
        };
    } else {
        tries.wrong = tries.wrong.saturating_add(1);
        if tries.wrong >= 5 {
            let wait = 5u64 << (tries.wrong - 5).min(6);
            tries.until = Some(Instant::now() + Duration::from_secs(wait));
        }
    }
    Ok(good)
}

fn allowed(data: &Path, current: &str) -> Result<()> {
    if is_set(data) && !check(data, current)? {
        bail!("the current password is wrong");
    }
    Ok(())
}

pub fn set(data: &Path, current: &str, password: &str) -> Result<()> {
    allowed(data, current)?;
    if password.chars().count() < SHORTEST {
        bail!("use at least {SHORTEST} characters");
    }
    let mut salt = Vec::with_capacity(32);
    salt.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    salt.extend_from_slice(uuid::Uuid::new_v4().as_bytes());
    let saved = Saved {
        rounds: ROUNDS,
        hash: hex::encode(stretch(password, &salt, ROUNDS)),
        salt: hex::encode(salt),
    };
    let text = serde_json::to_vec_pretty(&saved)?;
    crate::util::write_private(&file(data), &text)
}

pub fn remove(data: &Path, current: &str) -> Result<()> {
    allowed(data, current)?;
    match std::fs::remove_file(file(data)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stretches_like_the_published_examples() {
        assert_eq!(
            hex::encode(stretch("passwd", b"salt", 1)),
            "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc"
        );
        assert_eq!(
            hex::encode(stretch("Password", b"NaCl", 80_000)),
            "4ddcd8f60b98be21830cee5ef22701f9641a4418d04c0414aeff08876b34ab56"
        );
    }

    #[test]
    fn only_the_right_password_opens_changes_or_removes_the_lock() {
        let dir = std::env::temp_dir().join(format!("mdm-lock-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!is_set(&dir));
        assert!(set(&dir, "", "abc").is_err(), "too short");
        set(&dir, "", "kırmızı şemsiye").unwrap();
        let text = std::fs::read_to_string(file(&dir)).unwrap();
        assert!(!text.contains("şemsiye"));
        assert!(check(&dir, "kırmızı şemsiye").unwrap());
        assert!(!check(&dir, "kirmizi semsiye").unwrap());
        assert!(set(&dir, "wrong", "new password").is_err());
        assert!(remove(&dir, "").is_err());
        assert!(is_set(&dir));
        assert!(check(&dir, "kırmızı şemsiye").unwrap());
        for _ in 0..5 {
            assert!(!check(&dir, "guess").unwrap());
        }
        let e = check(&dir, "kırmızı şemsiye").unwrap_err();
        assert!(e.to_string().contains("try again in"), "{e:#}");
        *TRIES.lock() = Tries {
            wrong: 0,
            until: None,
        };
        set(&dir, "kırmızı şemsiye", "second one").unwrap();
        assert!(!check(&dir, "kırmızı şemsiye").unwrap());
        remove(&dir, "second one").unwrap();
        assert!(!is_set(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
