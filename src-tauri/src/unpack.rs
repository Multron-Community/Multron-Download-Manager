use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

use anyhow::{anyhow, bail, Context, Result};

mod budget;
mod formats;
mod shelf;
mod unpackers;
mod volumes;
mod walk;

pub use budget::*;
use formats::*;
use shelf::*;
pub use unpackers::*;
pub use volumes::*;
pub use walk::*;

pub fn lift_single_folder(dest: &Path) -> PathBuf {
    let keep = || dest.to_path_buf();
    let Ok(entries) = std::fs::read_dir(dest) else {
        return keep();
    };
    let entries: Vec<_> = entries.flatten().take(2).collect();
    let [only] = entries.as_slice() else {
        return keep();
    };
    if !only.file_type().is_ok_and(|t| t.is_dir()) {
        return keep();
    }
    let (Some(parent), Some(name)) = (dest.parent(), dest.file_name()) else {
        return keep();
    };
    let root = only.file_name();
    let target = parent.join(&root);
    if target != dest && std::fs::symlink_metadata(&target).is_ok() {
        return keep();
    }
    let mut hidden = std::ffi::OsString::from(".");
    hidden.push(name);
    hidden.push(".unpacking");
    let temp = parent.join(hidden);
    if std::fs::symlink_metadata(&temp).is_ok() || std::fs::rename(dest, &temp).is_err() {
        return keep();
    }
    if std::fs::rename(temp.join(&root), &target).is_err() {
        let _ = std::fs::rename(&temp, dest);
        return keep();
    }
    let _ = std::fs::remove_dir(&temp);
    target
}

pub fn target_dir(archive: &Path, subfolder: bool) -> PathBuf {
    let dir = archive.parent().unwrap_or(Path::new(".")).to_path_buf();
    if !subfolder {
        return dir;
    }
    let name = archive
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("archive");
    let mut stem = name.to_string();
    let lower = name.to_ascii_lowercase();
    if let Some((base, last)) = lower.rsplit_once('.') {
        let numeric = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
        let archive_ext = numeric(last)
            || (last.len() == 3 && last.starts_with('r') && numeric(&last[1..]))
            || matches!(last, "rar" | "zip" | "7z")
            || STREAM_EXTS.contains(&last);
        if archive_ext {
            let cut = base.len();
            stem.truncate(cut);
            let l = stem.to_ascii_lowercase();
            if let Some((b, p)) = l.rsplit_once(".part") {
                if numeric(p) {
                    stem.truncate(b.len());
                }
            }
            for ext in [".rar", ".zip", ".7z", ".tar"] {
                if stem.to_ascii_lowercase().ends_with(ext) {
                    stem.truncate(stem.len() - ext.len());
                    break;
                }
            }
        }
    }
    let stem = crate::util::sanitize_filename(stem.trim());
    dir.join(if stem.is_empty() {
        "extracted".into()
    } else {
        stem
    })
}

#[derive(Debug)]
pub struct WrongPassword;

impl std::fmt::Display for WrongPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the password is wrong")
    }
}

impl std::error::Error for WrongPassword {}

#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    pub files: usize,
    pub password: Option<String>,
}

fn safe_join(dest: &Path, name: &str) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    if name.starts_with('/') {
        return None;
    }
    let mut out = dest.to_path_buf();
    let mut any = false;
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            _ => {
                let cleaned: String = part
                    .chars()
                    .map(|c| {
                        if c.is_control() || "<>:\"|?*".contains(c) {
                            '_'
                        } else {
                            c
                        }
                    })
                    .collect();
                let cleaned = cleaned.trim_end_matches(['.', ' ']);
                if cleaned.is_empty() {
                    continue;
                }
                let stem = cleaned.split('.').next().unwrap_or("").trim_end();
                if crate::util::RESERVED_WINDOWS_NAMES.contains(&stem.to_ascii_uppercase().as_str())
                {
                    out.push(format!("_{cleaned}"));
                } else {
                    out.push(cleaned);
                }
                any = true;
            }
        }
    }
    any.then_some(out)
}

fn extract_with(path: &Path, password: &str, dest: &Path, progress: &Progress) -> Result<usize> {
    std::fs::create_dir_all(dest)?;
    let parts = parts_of(path);
    match detect(path)? {
        Format::Zip => zip_native(&parts, password, dest, progress),
        Format::SevenZip => seven_zip_native(&parts, password, dest, progress),
        Format::Rar => rar_native(path, password, dest, progress),
        Format::Tar(codec) => tar_native(path, codec, dest, progress),
        Format::Stream(codec) => stream_native(path, codec, dest, progress),
    }
}

pub fn extract(
    path: &Path,
    dest: &Path,
    passwords: &[String],
    progress: &Progress,
) -> Result<Outcome> {
    let mut tried: Vec<&str> = vec![""];
    for p in passwords {
        let p = p.trim();
        if !p.is_empty() && !tried.contains(&p) {
            tried.push(p);
        }
    }
    let mut last: Option<anyhow::Error> = None;
    for pw in tried {
        for counter in [&progress.done, &progress.files] {
            counter.store(0, Ordering::Relaxed);
        }
        match extract_with(path, pw, dest, progress) {
            Ok(files) => {
                return Ok(Outcome {
                    files,
                    password: (!pw.is_empty()).then(|| pw.to_string()),
                })
            }
            Err(e) if e.downcast_ref::<WrongPassword>().is_some() => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| WrongPassword.into()))
}

pub fn is_wrong_password(e: &anyhow::Error) -> bool {
    e.downcast_ref::<WrongPassword>().is_some()
}

#[cfg(test)]
mod tests;
