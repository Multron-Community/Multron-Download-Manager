use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use sha2::{Digest, Sha256};

use crate::cloudscan::Given;
use crate::unpack::{self, Limits, Visitor};

const MAX_FILES: usize = 20_000;
const MAX_DEPTH: usize = 3;
const MIN_READ: u64 = 4 * 1024 * 1024 * 1024;
const READ_FACTOR: u64 = 60;
const MAX_KEPT: u64 = 20 * 1024 * 1024 * 1024;
const SPACE_LEFT: u64 = 1024 * 1024 * 1024;
pub const BETWEEN: &str = " › ";
pub const NOT_KEPT: &str = "there was not enough free space to unpack it";
pub const NESTED_LOCK: &str = "a password-protected archive inside another archive";
pub const TOO_MANY: &str = "more files than Multron Download Manager checks at once";

pub struct Archive {
    pub path: PathBuf,
    pub shown: String,
}

pub struct Inner {
    pub root: usize,
    pub path: PathBuf,
    pub shown: String,
    pub given: Given,
}

pub struct Rules<'a> {
    pub work: &'a Path,
    pub upload_limit: u64,
    pub uploads: crate::cloudscan::Uploads,
    pub password: &'a str,
    pub wanted: &'a dyn Fn(&str) -> bool,
    pub stop: &'a AtomicBool,
    pub free: u64,
}

struct Todo {
    root: usize,
    path: PathBuf,
    shown: String,
    folder: String,
    depth: usize,
    scan: bool,
}

struct Collector<'a> {
    rules: &'a Rules<'a>,
    at: &'a Todo,
    out: &'a mut Vec<Inner>,
    next: &'a mut VecDeque<Todo>,
    kept: &'a mut u64,
    number: &'a mut usize,
}

pub fn opens(name: &str) -> bool {
    unpack::volume(name).is_some_and(|v| v.first)
}

fn stands_alone(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let last = lower.rsplit('.').next().unwrap_or_default();
    let numbered = last.chars().all(|c| c.is_ascii_digit());
    let part = lower
        .strip_suffix(".rar")
        .and_then(|s| s.rsplit_once(".part"))
        .is_some_and(|(_, n)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    opens(name) && !numbered && !part
}

fn base_name(name: &str) -> &str {
    name.rsplit(['/', '\\'])
        .find(|p| !p.is_empty())
        .unwrap_or("file")
}

fn tidy(name: &str) -> String {
    let parts: Vec<&str> = name
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    parts
        .join("/")
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}

fn disk_name(number: usize, name: &str) -> String {
    let ext: String = Path::new(base_name(name))
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(10)
        .collect();
    format!("{number}.{}", if ext.is_empty() { "bin" } else { &ext })
}

impl Visitor for Collector<'_> {
    fn wants(&mut self, name: &str) -> bool {
        (self.rules.wanted)(base_name(name))
            || (self.at.depth < MAX_DEPTH && stands_alone(base_name(name)))
    }

    fn full(&self) -> bool {
        self.out.len() + self.next.len() >= MAX_FILES
    }

    fn file(&mut self, name: &str, data: &mut dyn Read) -> Result<()> {
        *self.number += 1;
        let short = base_name(name).to_string();
        let nested = self.at.depth < MAX_DEPTH && stands_alone(&short);
        let path = if nested {
            let own = self.rules.work.join(self.number.to_string());
            std::fs::create_dir_all(&own)?;
            own.join(crate::util::sanitize_filename(&short))
        } else {
            self.rules.work.join(disk_name(*self.number, name))
        };
        let scan = (self.rules.wanted)(&short);
        let room = self.rules.free.min(MAX_KEPT).saturating_sub(*self.kept);
        let needed = nested || self.rules.uploads.allows(&short);
        let most = if nested {
            room
        } else {
            room.min(self.rules.upload_limit)
        };
        let mut file = needed.then(|| std::fs::File::create(&path)).transpose()?;
        let mut hasher = Sha256::new();
        let mut size = 0u64;
        let mut buf = vec![0u8; 256 * 1024];
        let read = loop {
            match data.read(&mut buf) {
                Ok(0) => break Ok(()),
                Ok(n) => {
                    hasher.update(&buf[..n]);
                    size += n as u64;
                    if size > most {
                        file = None;
                    } else if let Some(f) = file.as_mut() {
                        if f.write_all(&buf[..n]).is_err() {
                            file = None;
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => break Err(e),
            }
        };
        let on_disk = file.take().is_some() && read.is_ok();
        if !on_disk && needed {
            let _ = std::fs::remove_file(&path);
        }
        read?;
        if on_disk {
            *self.kept += size;
        }
        let shown = format!("{}{BETWEEN}{}", self.at.shown, tidy(name));
        let locked = on_disk && nested && crate::archive::locked(&path).is_some();
        let missing = if locked {
            Some(NESTED_LOCK)
        } else if !on_disk && needed && size <= self.rules.upload_limit {
            Some(NOT_KEPT)
        } else {
            None
        };
        if scan {
            self.out.push(Inner {
                root: self.at.root,
                path: path.clone(),
                shown: shown.clone(),
                given: Given {
                    name: short.clone(),
                    folder: self.at.folder.clone(),
                    sha256: hex::encode_upper(hasher.finalize()),
                    size,
                    missing: missing.map(str::to_string),
                    problem: None,
                },
            });
        }
        if nested && on_disk && !locked {
            self.next.push_back(Todo {
                root: self.at.root,
                path,
                shown,
                folder: format!("{}\\{short}", self.at.folder),
                depth: self.at.depth + 1,
                scan,
            });
        }
        Ok(())
    }
}

fn problem(root: usize, path: PathBuf, shown: &str, folder: &str, why: String) -> Inner {
    Inner {
        root,
        path,
        shown: shown.to_string(),
        given: Given {
            name: shown
                .rsplit(BETWEEN)
                .next()
                .map(|n| base_name(n).to_string())
                .unwrap_or_default(),
            folder: folder.to_string(),
            problem: Some(why),
            ..Default::default()
        },
    }
}

pub fn open(
    archives: &[Archive],
    rules: &Rules<'_>,
    mut on_archive: impl FnMut(usize, usize, &str),
) -> Result<Vec<Inner>> {
    std::fs::create_dir_all(rules.work)?;
    let total: u64 = archives
        .iter()
        .flat_map(|a| unpack::parts_of(&a.path))
        .filter_map(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .fold(0, u64::saturating_add);
    let mut limits = Limits {
        left: total.saturating_mul(READ_FACTOR).max(MIN_READ),
        stop: rules.stop,
        fatal: None,
    };
    let mut next: VecDeque<Todo> = archives
        .iter()
        .enumerate()
        .filter(|(_, a)| a.path.is_file())
        .map(|(root, a)| Todo {
            root,
            path: a.path.clone(),
            shown: a.shown.clone(),
            folder: crate::cloudscan::folder_inside(&a.path),
            depth: 1,
            scan: true,
        })
        .collect();
    let mut out: Vec<Inner> = Vec::new();
    let (mut kept, mut number, mut done) = (0u64, 0usize, 0usize);
    while let Some(at) = next.pop_front() {
        on_archive(done, done + next.len() + 1, &at.shown);
        done += 1;
        let result = unpack::walk(
            &at.path,
            rules.password,
            rules.work,
            &mut limits,
            &mut Collector {
                rules,
                at: &at,
                out: &mut out,
                next: &mut next,
                kept: &mut kept,
                number: &mut number,
            },
        );
        if at.depth > 1 {
            let size = std::fs::metadata(&at.path).map(|m| m.len()).unwrap_or(0);
            if !at.scan || size > rules.upload_limit {
                let _ = std::fs::remove_file(&at.path);
                if let Some(own) = at.path.parent() {
                    let _ = std::fs::remove_dir(own);
                }
                kept = kept.saturating_sub(size);
            }
        }
        let full = out.len() + next.len() >= MAX_FILES;
        if let Err(e) = result {
            if limits.stop.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            if unpack::is_wrong_password(&e) {
                if at.depth == 1 && !rules.password.is_empty() {
                    return Err(e);
                }
            } else {
                number += 1;
                out.push(problem(
                    at.root,
                    rules.work.join(format!("{number}.none")),
                    &at.shown,
                    &at.folder,
                    format!("{e:#}"),
                ));
            }
            if limits.fatal.is_some() {
                break;
            }
        }
        if full {
            number += 1;
            out.push(problem(
                at.root,
                rules.work.join(format!("{number}.none")),
                &at.shown,
                &at.folder,
                TOO_MANY.into(),
            ));
            break;
        }
    }
    Ok(out)
}

pub fn free_for(work: &Path) -> u64 {
    fs4::available_space(work)
        .unwrap_or(MAX_KEPT)
        .saturating_sub(SPACE_LEFT)
}

#[cfg(test)]
mod tests;
