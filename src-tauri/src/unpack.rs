use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use anyhow::{anyhow, bail, Context, Result};

const MIN_BUDGET: u64 = 4 * 1024 * 1024 * 1024;
const BUDGET_FACTOR: u64 = 60;
const STREAM_EXTS: &[&str] = &[
    "tar", "tgz", "tbz", "tbz2", "txz", "tzst", "tlz", "gz", "bz2", "xz", "zst", "lz",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    pub set: String,
    pub first: bool,
}

pub fn volume(name: &str) -> Option<Volume> {
    let lower = name.to_ascii_lowercase();
    let numbered = |stem: &str, num: &str| -> Option<Volume> {
        let n: u32 = num.parse().ok()?;
        Some(Volume {
            set: stem.to_string(),
            first: n == 1,
        })
    };
    if let Some(stem) = lower.strip_suffix(".rar") {
        if let Some((base, part)) = stem.rsplit_once(".part") {
            if !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()) {
                return numbered(&format!("{base}.rar"), part);
            }
        }
        return Some(Volume {
            set: lower.clone(),
            first: true,
        });
    }
    if let Some((stem, ext)) = lower.rsplit_once('.') {
        if ext.len() == 3 && ext.starts_with('r') && ext[1..].chars().all(|c| c.is_ascii_digit()) {
            return Some(Volume {
                set: format!("{stem}.rar"),
                first: false,
            });
        }
        if ext.len() == 3
            && ext.chars().all(|c| c.is_ascii_digit())
            && (stem.ends_with(".7z") || stem.ends_with(".zip"))
        {
            return numbered(stem, ext);
        }
        if ext == "zip" || ext == "7z" || STREAM_EXTS.contains(&ext) {
            return Some(Volume {
                set: lower.clone(),
                first: true,
            });
        }
    }
    None
}

pub fn parts_of(first: &Path) -> Vec<PathBuf> {
    let Some(name) = first.file_name().and_then(|n| n.to_str()) else {
        return vec![first.to_path_buf()];
    };
    let Some(v) = volume(name) else {
        return vec![first.to_path_buf()];
    };
    let dir = first.parent().unwrap_or(Path::new("."));
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .and_then(volume)
                        .is_some_and(|o| o.set == v.set)
                })
                .collect()
        })
        .unwrap_or_default();
    if out.is_empty() {
        out.push(first.to_path_buf());
    }
    out.sort();
    out
}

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

const BOMB: &str =
    "the archive unpacks to far more than its own size, so it was stopped (possible archive bomb)";

#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub files: AtomicU64,
    pub files_total: AtomicU64,
    current: Mutex<String>,
}

impl Progress {
    fn add(&self, n: u64) {
        self.done.fetch_add(n, Ordering::Relaxed);
    }

    fn file(&self, name: &str) {
        if let Ok(mut c) = self.current.lock() {
            name.clone_into(&mut c);
        }
    }

    fn file_done(&self) {
        self.files.fetch_add(1, Ordering::Relaxed);
    }

    pub fn current(&self) -> String {
        self.current.lock().map(|c| c.clone()).unwrap_or_default()
    }
}

struct Budget<'a> {
    left: u64,
    progress: &'a Progress,
    count_output: bool,
}

impl<'a> Budget<'a> {
    fn new(archive_size: u64, progress: &'a Progress, count_output: bool) -> Self {
        Budget {
            left: archive_size.saturating_mul(BUDGET_FACTOR).max(MIN_BUDGET),
            progress,
            count_output,
        }
    }

    fn check(&self, unpacked: u64) -> Result<()> {
        if unpacked > self.left {
            bail!("{BOMB}");
        }
        Ok(())
    }

    fn copy(&mut self, mut from: impl Read, to: &Path) -> Result<()> {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = std::io::BufWriter::with_capacity(1024 * 1024, File::create(to)?);
        let mut buf = vec![0u8; 1024 * 1024];
        loop {
            let n = match from.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    drop(file);
                    let _ = std::fs::remove_file(to);
                    return Err(e.into());
                }
            };
            if n as u64 > self.left {
                drop(file);
                let _ = std::fs::remove_file(to);
                bail!("{BOMB}");
            }
            self.left -= n as u64;
            file.write_all(&buf[..n])?;
            if self.count_output {
                self.progress.add(n as u64);
            }
        }
        file.flush()?;
        Ok(())
    }
}

struct Counted<'a, R> {
    inner: R,
    progress: &'a Progress,
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.progress.add(n as u64);
        Ok(n)
    }
}

struct Parts {
    files: Vec<(File, u64)>,
    len: u64,
    pos: u64,
}

impl Parts {
    fn open(paths: &[PathBuf]) -> Result<Self> {
        let mut files = Vec::with_capacity(paths.len());
        let mut len = 0u64;
        for p in paths {
            let f = File::open(p).with_context(|| format!("cannot open {}", p.display()))?;
            let size = f.metadata()?.len();
            len += size;
            files.push((f, size));
        }
        Ok(Parts { files, len, pos: 0 })
    }
}

impl Read for Parts {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut start = 0u64;
        for (file, size) in &mut self.files {
            if self.pos < start + *size {
                let offset = self.pos - start;
                file.seek(SeekFrom::Start(offset))?;
                let want = buf.len().min((*size - offset) as usize);
                let n = file.read(&mut buf[..want])?;
                self.pos += n as u64;
                return Ok(n);
            }
            start += *size;
        }
        Ok(0)
    }
}

impl Seek for Parts {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let next = match pos {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::End(n) => self.len as i128 + n as i128,
            SeekFrom::Current(n) => self.pos as i128 + n as i128,
        };
        if next < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "seek before the start",
            ));
        }
        self.pos = next as u64;
        Ok(self.pos)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Codec {
    Plain,
    Gzip,
    Bzip2,
    Xz,
    Zstd,
    Lzip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Zip,
    SevenZip,
    Rar,
    Tar(Codec),
    Stream(Codec),
}

fn codec_of(head: &[u8]) -> Option<Codec> {
    if head.starts_with(&[0x1f, 0x8b]) {
        Some(Codec::Gzip)
    } else if head.starts_with(b"BZh") {
        Some(Codec::Bzip2)
    } else if head.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0]) {
        Some(Codec::Xz)
    } else if head.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        Some(Codec::Zstd)
    } else if head.starts_with(b"LZIP") {
        Some(Codec::Lzip)
    } else {
        None
    }
}

fn is_tar(block: &[u8]) -> bool {
    block.len() >= 262 && &block[257..262] == b"ustar"
}

fn decoder<'a>(codec: Codec, input: Box<dyn Read + 'a>) -> Result<Box<dyn Read + 'a>> {
    Ok(match codec {
        Codec::Plain => input,
        Codec::Gzip => Box::new(flate2::read::MultiGzDecoder::new(input)),
        Codec::Bzip2 => Box::new(bzip2::read::MultiBzDecoder::new(input)),
        Codec::Xz => Box::new(lzma_rust2::XzReader::new(input, true)),
        Codec::Lzip => Box::new(lzma_rust2::LzipReader::new(input)),
        Codec::Zstd => Box::new(
            ruzstd::decoding::StreamingDecoder::new(input)
                .map_err(|e| anyhow!("the zstd stream is damaged: {e}"))?,
        ),
    })
}

fn read_head(mut r: impl Read, len: usize) -> Vec<u8> {
    let mut head = vec![0u8; len];
    let mut got = 0;
    while got < len {
        match r.read(&mut head[got..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => got += n,
        }
    }
    head.truncate(got);
    head
}

fn detect(path: &Path) -> Result<Format> {
    let head = read_head(File::open(path)?, 512);
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        return Ok(Format::Zip);
    }
    if head.starts_with(b"7z\xBC\xAF\x27\x1C") {
        return Ok(Format::SevenZip);
    }
    if head.starts_with(b"Rar!\x1A\x07") {
        return Ok(Format::Rar);
    }
    if is_tar(&head) {
        return Ok(Format::Tar(Codec::Plain));
    }
    let Some(codec) = codec_of(&head) else {
        bail!("this file is not an archive format Multron Download Manager can extract");
    };
    let inner = decoder(codec, Box::new(File::open(path)?))
        .map(|d| read_head(d, 512))
        .unwrap_or_default();
    Ok(if is_tar(&inner) {
        Format::Tar(codec)
    } else {
        Format::Stream(codec)
    })
}

pub(crate) fn size_text(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

fn ensure_space(dest: &Path, need: u64) -> Result<()> {
    if need == 0 {
        return Ok(());
    }
    let Ok(free) = fs4::available_space(dest) else {
        return Ok(());
    };
    if need > free {
        bail!(
            "not enough free space: the archive unpacks to {} but only {} is free on that drive",
            size_text(need),
            size_text(free)
        );
    }
    Ok(())
}

fn zip_native(
    parts: &[PathBuf],
    password: &str,
    dest: &Path,
    progress: &Progress,
) -> Result<usize> {
    let source = Parts::open(parts)?;
    let archive_size = source.len;
    let mut zip = zip::ZipArchive::new(source).context("the ZIP archive is damaged")?;
    let mut total = 0u64;
    let mut files = 0u64;
    for i in 0..zip.len() {
        let raw = zip.by_index_raw(i)?;
        if !raw.is_dir() {
            total = total.saturating_add(raw.size());
            files += 1;
        }
    }
    let mut budget = Budget::new(archive_size, progress, true);
    budget.check(total)?;
    ensure_space(dest, total)?;
    progress.total.store(total, Ordering::Relaxed);
    progress.files_total.store(files, Ordering::Relaxed);
    let mut count = 0;
    for i in 0..zip.len() {
        let (is_dir, encrypted, name) = {
            let raw = zip.by_index_raw(i)?;
            (
                raw.is_dir(),
                raw.encrypted(),
                raw.name().map(|n| n.into_owned()).unwrap_or_default(),
            )
        };
        let Some(out) = safe_join(dest, &name) else {
            continue;
        };
        if is_dir {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        progress.file(&name);
        let entry = if encrypted {
            match zip.by_index_decrypt(i, password.as_bytes()) {
                Ok(e) => e,
                Err(zip::result::ZipError::InvalidPassword) => return Err(WrongPassword.into()),
                Err(e) => return Err(e.into()),
            }
        } else {
            zip.by_index(i)?
        };
        match budget.copy(entry, &out) {
            Ok(()) => {
                count += 1;
                progress.file_done();
            }
            Err(_) if encrypted => {
                let _ = std::fs::remove_file(&out);
                return Err(WrongPassword.into());
            }
            Err(e) => return Err(e),
        }
    }
    Ok(count)
}

fn seven_zip_native(
    parts: &[PathBuf],
    password: &str,
    dest: &Path,
    progress: &Progress,
) -> Result<usize> {
    let wrong = |e: &sevenz_rust2::Error| {
        let s = e.to_string().to_ascii_lowercase();
        matches!(
            e,
            sevenz_rust2::Error::PasswordRequired | sevenz_rust2::Error::MaybeBadPassword(_)
        ) || s.contains("password")
    };
    let source = Parts::open(parts)?;
    let archive_size = source.len;
    let mut reader =
        match sevenz_rust2::ArchiveReader::new(source, sevenz_rust2::Password::from(password)) {
            Ok(r) => r,
            Err(e) if wrong(&e) => return Err(WrongPassword.into()),
            Err(e) => return Err(anyhow!("the 7z archive cannot be opened: {e}")),
        };
    let (total, files) = reader
        .archive()
        .files
        .iter()
        .filter(|f| !f.is_directory && f.has_stream)
        .fold((0u64, 0u64), |(t, n), f| (t.saturating_add(f.size), n + 1));
    let mut budget = Budget::new(archive_size, progress, true);
    budget.check(total)?;
    ensure_space(dest, total)?;
    progress.total.store(total, Ordering::Relaxed);
    progress.files_total.store(files, Ordering::Relaxed);
    let mut count = 0;
    let mut failure: Option<anyhow::Error> = None;
    let result = reader.for_each_entries(|entry, data| {
        let Some(out) = safe_join(dest, &entry.name) else {
            std::io::copy(data, &mut std::io::sink())?;
            return Ok(true);
        };
        if entry.is_directory {
            let _ = std::fs::create_dir_all(&out);
            return Ok(true);
        }
        if !entry.has_stream {
            return Ok(true);
        }
        progress.file(&entry.name);
        match budget.copy(data, &out) {
            Ok(()) => {
                count += 1;
                progress.file_done();
                Ok(true)
            }
            Err(e) => {
                failure = Some(e);
                Ok(false)
            }
        }
    });
    match result {
        Err(e) if wrong(&e) => return Err(WrongPassword.into()),
        Err(e) => return Err(anyhow!("the 7z archive cannot be read: {e}")),
        Ok(()) => {}
    }
    if let Some(e) = failure {
        if !password.is_empty()
            || e.to_string().contains("archive bomb")
            || e.to_string().contains("free space")
        {
            return Err(e);
        }
        return Err(WrongPassword.into());
    }
    Ok(count)
}

#[cfg(feature = "rar")]
fn rar_wrong(e: &unrar_ng::error::UnrarError) -> bool {
    matches!(
        e.code,
        unrar_ng::error::Code::MissingPassword | unrar_ng::error::Code::BadPassword
    )
}

pub fn can_open(path: &Path) -> bool {
    cfg!(feature = "rar") || !matches!(detect(path), Ok(Format::Rar))
}

#[cfg(not(feature = "rar"))]
fn rar_native(_: &Path, _: &str, _: &Path, _: &Progress) -> Result<usize> {
    bail!("this build of Multron Download Manager cannot open RAR archives; open it with your system's unrar tool")
}

#[cfg(feature = "rar")]
fn rar_native(first: &Path, password: &str, dest: &Path, progress: &Progress) -> Result<usize> {
    let archive_size: u64 = parts_of(first)
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .sum();
    let archive = || {
        if password.is_empty() {
            unrar_ng::Archive::new(first)
        } else {
            unrar_ng::Archive::with_password(first, password)
        }
    };
    let listing = match archive().open_for_listing() {
        Ok(l) => l,
        Err(e) if rar_wrong(&e) => return Err(WrongPassword.into()),
        Err(e) => return Err(anyhow!("the RAR archive cannot be opened: {e}")),
    };
    let mut total = 0u64;
    let mut files = 0u64;
    for entry in listing {
        match entry {
            Ok(h) if h.is_file() => {
                total = total.saturating_add(h.unpacked_size);
                files += 1;
            }
            Ok(_) => {}
            Err(e) if rar_wrong(&e) => return Err(WrongPassword.into()),
            Err(e) => return Err(anyhow!("the RAR archive cannot be read: {e}")),
        }
    }
    Budget::new(archive_size, progress, false).check(total)?;
    ensure_space(dest, total)?;
    progress.total.store(total, Ordering::Relaxed);
    progress.files_total.store(files, Ordering::Relaxed);
    let mut cursor = match archive().open_for_processing() {
        Ok(p) => p,
        Err(e) if rar_wrong(&e) => return Err(WrongPassword.into()),
        Err(e) => return Err(anyhow!("the RAR archive cannot be opened: {e}")),
    };
    let watching: std::sync::Arc<Mutex<Option<(PathBuf, u64)>>> = Default::default();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    std::thread::scope(move |scope| {
        let (w, s) = (watching.clone(), stop.clone());
        scope.spawn(move || {
            while !s.load(Ordering::Relaxed) {
                if let Some((path, base)) = w.lock().ok().and_then(|g| g.clone()) {
                    if let Ok(m) = std::fs::metadata(&path) {
                        progress.done.store(base + m.len(), Ordering::Relaxed);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(400));
            }
        });
        let mut count = 0usize;
        let mut written = 0u64;
        let result: Result<usize> = loop {
            let header = match cursor.read_header() {
                Ok(Some(h)) => h,
                Ok(None) => break Ok(count),
                Err(e) if rar_wrong(&e) => break Err(WrongPassword.into()),
                Err(e) => break Err(anyhow!("the RAR archive cannot be read: {e}")),
            };
            let (name, size, is_file, encrypted) = {
                let entry = header.entry();
                (
                    entry.filename.to_string_lossy().into_owned(),
                    entry.unpacked_size,
                    entry.is_file(),
                    entry.is_encrypted(),
                )
            };
            let next = match safe_join(dest, &name) {
                Some(out) if is_file => {
                    if let Some(parent) = out.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    progress.file(&name);
                    if let Ok(mut g) = watching.lock() {
                        *g = Some((out.clone(), written));
                    }
                    let r = header.extract_to(&out);
                    if let Ok(mut g) = watching.lock() {
                        *g = None;
                    }
                    if r.is_err() {
                        let _ = std::fs::remove_file(&out);
                    } else {
                        written = written.saturating_add(size);
                        progress.done.store(written, Ordering::Relaxed);
                        progress.file_done();
                        count += 1;
                    }
                    r
                }
                Some(out) => {
                    let _ = std::fs::create_dir_all(&out);
                    header.skip()
                }
                None => header.skip(),
            };
            cursor = match next {
                Ok(c) => c,
                Err(e) if rar_wrong(&e) => break Err(WrongPassword.into()),
                Err(e) if encrypted && e.code == unrar_ng::error::Code::BadData => {
                    break Err(WrongPassword.into())
                }
                Err(e) => break Err(anyhow!("the RAR archive cannot be extracted: {e}")),
            };
        };
        stop.store(true, Ordering::Relaxed);
        result
    })
}

fn stream_name(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("archive");
    let lower = name.to_ascii_lowercase();
    for (ext, keep) in [
        (".tgz", ".tar"),
        (".tbz2", ".tar"),
        (".tbz", ".tar"),
        (".txz", ".tar"),
        (".tzst", ".tar"),
        (".tlz", ".tar"),
        (".gz", ""),
        (".bz2", ""),
        (".xz", ""),
        (".zst", ""),
        (".lz", ""),
    ] {
        if lower.ends_with(ext) && lower.len() > ext.len() {
            return format!("{}{keep}", &name[..name.len() - ext.len()]);
        }
    }
    format!("{name}.out")
}

fn tar_native(path: &Path, codec: Codec, dest: &Path, progress: &Progress) -> Result<usize> {
    let size = std::fs::metadata(path)?.len();
    progress.total.store(size, Ordering::Relaxed);
    let input = Counted {
        inner: std::io::BufReader::with_capacity(1024 * 1024, File::open(path)?),
        progress,
    };
    let mut archive = tar::Archive::new(decoder(codec, Box::new(input))?);
    let mut budget = Budget::new(size, progress, false);
    let mut count = 0;
    for entry in archive.entries().context("the tar archive is damaged")? {
        let mut entry = entry.context("the tar archive is damaged")?;
        let name = entry.path()?.to_string_lossy().into_owned();
        let Some(out) = safe_join(dest, &name) else {
            continue;
        };
        match entry.header().entry_type() {
            tar::EntryType::Directory => {
                std::fs::create_dir_all(&out)?;
            }
            tar::EntryType::Regular | tar::EntryType::Continuous | tar::EntryType::GNUSparse => {
                progress.file(&name);
                budget.copy(&mut entry, &out)?;
                progress.file_done();
                count += 1;
            }
            _ => {}
        }
    }
    progress.done.store(size, Ordering::Relaxed);
    Ok(count)
}

fn stream_native(path: &Path, codec: Codec, dest: &Path, progress: &Progress) -> Result<usize> {
    let size = std::fs::metadata(path)?.len();
    progress.total.store(size, Ordering::Relaxed);
    progress.files_total.store(1, Ordering::Relaxed);
    let name = stream_name(path);
    let out = safe_join(dest, &name).ok_or_else(|| anyhow!("the file name is not usable"))?;
    let input = Counted {
        inner: std::io::BufReader::with_capacity(1024 * 1024, File::open(path)?),
        progress,
    };
    progress.file(&name);
    Budget::new(size, progress, false).copy(decoder(codec, Box::new(input))?, &out)?;
    progress.file_done();
    progress.done.store(size, Ordering::Relaxed);
    Ok(1)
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
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mdm-unpack-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn rar_files_are_extracted_only_by_builds_with_rar() {
        let dir = scratch("can-open");
        let rar = dir.join("version.rar");
        std::fs::write(&rar, include_bytes!("../tests/fixtures/rar/version.rar")).unwrap();
        assert_eq!(can_open(&rar), cfg!(feature = "rar"));
        let zip = dir.join("plain.zip");
        std::fs::write(&zip, b"PK\x05\x06").unwrap();
        assert!(can_open(&zip));
        assert!(can_open(&dir.join("missing.rar")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_single_folder_in_an_archive_is_not_nested_again() {
        let dir = scratch("lift");
        let same = dir.join("photos");
        std::fs::create_dir_all(same.join("photos")).unwrap();
        std::fs::write(same.join("photos").join("a.txt"), b"a").unwrap();
        assert_eq!(lift_single_folder(&same), same);
        assert!(same.join("a.txt").is_file());
        assert!(!same.join("photos").exists());

        let other = dir.join("release");
        std::fs::create_dir_all(other.join("Game v1.2")).unwrap();
        std::fs::write(other.join("Game v1.2").join("b.txt"), b"b").unwrap();
        assert_eq!(lift_single_folder(&other), dir.join("Game v1.2"));
        assert!(dir.join("Game v1.2").join("b.txt").is_file());
        assert!(!other.exists());

        let taken = dir.join("taken");
        std::fs::create_dir_all(taken.join("Game v1.2")).unwrap();
        assert_eq!(lift_single_folder(&taken), taken);
        assert!(taken.join("Game v1.2").is_dir());

        let two = dir.join("two");
        std::fs::create_dir_all(two.join("inner")).unwrap();
        std::fs::write(two.join("readme.txt"), b"r").unwrap();
        assert_eq!(lift_single_folder(&two), two);

        let file = dir.join("file");
        std::fs::create_dir_all(&file).unwrap();
        std::fs::write(file.join("only.txt"), b"o").unwrap();
        assert_eq!(lift_single_folder(&file), file);

        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".unpacking"))
            .collect();
        assert!(leftovers.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recognizes_archive_volumes() {
        assert_eq!(
            volume("Movie.part1.rar"),
            Some(Volume {
                set: "movie.rar".into(),
                first: true
            })
        );
        assert_eq!(
            volume("Movie.part02.rar"),
            Some(Volume {
                set: "movie.rar".into(),
                first: false
            })
        );
        assert_eq!(
            volume("movie.r00"),
            Some(Volume {
                set: "movie.rar".into(),
                first: false
            })
        );
        assert_eq!(volume("a.7z.001").map(|v| v.first), Some(true));
        assert_eq!(volume("a.7z.002").map(|v| v.first), Some(false));
        assert_eq!(volume("a.zip").map(|v| v.first), Some(true));
        assert_eq!(volume("a.mp4"), None);
        assert_eq!(volume("linux-6.12.tar.xz").map(|v| v.first), Some(true));
        assert_eq!(volume("data.tgz").map(|v| v.first), Some(true));
        assert_eq!(volume("dump.sql.gz").map(|v| v.first), Some(true));
        assert_eq!(volume("ubuntu.iso"), None);
        assert_eq!(volume("a.001"), None);
    }

    #[test]
    fn picks_a_folder_named_after_the_archive() {
        let base = Path::new("downloads");
        assert_eq!(
            target_dir(&base.join("Holiday Photos.zip"), true),
            base.join("Holiday Photos")
        );
        assert_eq!(
            target_dir(&base.join("Big.Show.part1.rar"), true),
            base.join("Big.Show")
        );
        assert_eq!(target_dir(&base.join("x.7z.001"), true), base.join("x"));
        assert_eq!(
            target_dir(&base.join("linux-6.12.tar.xz"), true),
            base.join("linux-6.12")
        );
        assert_eq!(target_dir(&base.join("site.tgz"), true), base.join("site"));
        assert_eq!(target_dir(&base.join("x.zip"), false), base.to_path_buf());
    }

    #[test]
    fn refuses_paths_that_leave_the_folder() {
        let d = Path::new("out");
        assert_eq!(safe_join(d, "a/b.txt"), Some(d.join("a").join("b.txt")));
        assert_eq!(safe_join(d, "../evil.txt"), None);
        assert_eq!(safe_join(d, "/etc/passwd"), None);
        assert_eq!(safe_join(d, "a\\..\\..\\evil"), None);
        assert_eq!(safe_join(d, "\\\\server\\share\\x"), None);
        assert_eq!(
            safe_join(d, "C:\\Windows\\x.dll"),
            Some(d.join("C_").join("Windows").join("x.dll"))
        );
    }

    #[test]
    fn keeps_names_that_look_like_drive_letters() {
        let d = Path::new("out");
        assert_eq!(
            safe_join(d, "Show/A: Story.txt"),
            Some(d.join("Show").join("A_ Story.txt"))
        );
        assert_eq!(
            safe_join(d, "B: Side/x.mkv"),
            Some(d.join("B_ Side").join("x.mkv"))
        );
        assert_eq!(safe_join(d, "./a/./b. . "), Some(d.join("a").join("b")));
        assert_eq!(safe_join(d, "x/CON"), Some(d.join("x").join("_CON")));
        assert_eq!(safe_join(d, "aux.txt"), Some(d.join("_aux.txt")));
        assert_eq!(safe_join(d, "console.txt"), Some(d.join("console.txt")));
    }

    fn write_parts(path: &Path, bytes: &[u8], ext: &str) -> PathBuf {
        let half = bytes.len() / 2;
        let first = PathBuf::from(format!("{}{ext}.001", path.display()));
        std::fs::write(&first, &bytes[..half]).unwrap();
        std::fs::write(format!("{}{ext}.002", path.display()), &bytes[half..]).unwrap();
        first
    }

    fn tar_bytes() -> Vec<u8> {
        let mut b = tar::Builder::new(Vec::new());
        let body = "hello from tar\n".repeat(2000);
        let mut h = tar::Header::new_gnu();
        h.set_size(body.len() as u64);
        h.set_mode(0o644);
        h.set_cksum();
        b.append_data(&mut h, "inner/hello.txt", body.as_bytes())
            .unwrap();
        b.into_inner().unwrap()
    }

    #[test]
    fn extracts_every_supported_format() {
        let dir = scratch("formats");
        let tar = tar_bytes();
        let expect = "hello from tar\n".repeat(2000);
        let gz = {
            let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            e.write_all(&tar).unwrap();
            e.finish().unwrap()
        };
        let bz = {
            let mut e = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
            e.write_all(&tar).unwrap();
            e.finish().unwrap()
        };
        let xz = {
            let mut e =
                lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(1))
                    .unwrap();
            e.write_all(&tar).unwrap();
            e.finish().unwrap()
        };
        let lz = {
            let mut e =
                lzma_rust2::LzipWriter::new(Vec::new(), lzma_rust2::LzipOptions::with_preset(1));
            e.write_all(&tar).unwrap();
            e.finish().unwrap()
        };
        let zst = ruzstd::encoding::compress_to_vec(
            &tar[..],
            ruzstd::encoding::CompressionLevel::Fastest,
        );
        for (name, bytes) in [
            ("plain.tar", &tar),
            ("site.tar.gz", &gz),
            ("site.tgz", &gz),
            ("data.tar.bz2", &bz),
            ("data.tar.xz", &xz),
            ("data.tar.lz", &lz),
            ("data.tar.zst", &zst),
        ] {
            let archive = dir.join(name);
            std::fs::write(&archive, bytes).unwrap();
            assert!(
                volume(name).is_some_and(|v| v.first),
                "{name} not recognized"
            );
            let dest = target_dir(&archive, true);
            let progress = Progress::default();
            let out = extract(&archive, &dest, &[], &progress)
                .unwrap_or_else(|e| panic!("{name}: {e:#}"));
            assert_eq!(out.files, 1, "{name}");
            assert_eq!(
                std::fs::read_to_string(dest.join("inner").join("hello.txt")).unwrap(),
                expect,
                "{name}"
            );
            assert_eq!(progress.files.load(Ordering::Relaxed), 1);
            assert_eq!(
                progress.done.load(Ordering::Relaxed),
                bytes.len() as u64,
                "{name} progress"
            );
        }

        let single = dir.join("notes.txt.xz");
        let xz_single = {
            let mut e =
                lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(1))
                    .unwrap();
            e.write_all(b"just one file").unwrap();
            e.finish().unwrap()
        };
        std::fs::write(&single, xz_single).unwrap();
        let dest = target_dir(&single, false);
        extract(&single, &dest, &[], &Progress::default()).unwrap();
        assert_eq!(
            std::fs::read(dir.join("notes.txt")).unwrap(),
            b"just one file"
        );

        let src = dir.join("seven-src");
        std::fs::create_dir_all(src.join("a")).unwrap();
        std::fs::write(src.join("a").join("big.bin"), vec![7u8; 300_000]).unwrap();
        let seven = dir.join("whole.7z");
        sevenz_rust2::compress_to_path(&src, &seven).unwrap();
        let first = write_parts(&dir.join("split"), &std::fs::read(&seven).unwrap(), ".7z");
        assert_eq!(parts_of(&first).len(), 2);
        let progress = Progress::default();
        let dest = target_dir(&first, true);
        extract(&first, &dest, &[], &progress).unwrap();
        assert_eq!(
            std::fs::read(dest.join("a").join("big.bin")).unwrap().len(),
            300_000
        );
        assert_eq!(progress.total.load(Ordering::Relaxed), 300_000);
        assert_eq!(progress.done.load(Ordering::Relaxed), 300_000);

        let zip_path = dir.join("whole.zip");
        {
            let mut w = zip::ZipWriter::new(File::create(&zip_path).unwrap());
            w.start_file("z/one.txt", zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(&vec![b'z'; 200_000]).unwrap();
            w.finish().unwrap();
        }
        let first = write_parts(
            &dir.join("pack"),
            &std::fs::read(&zip_path).unwrap(),
            ".zip",
        );
        let dest = target_dir(&first, true);
        extract(&first, &dest, &[], &Progress::default()).unwrap();
        assert_eq!(
            std::fs::read(dest.join("z").join("one.txt")).unwrap().len(),
            200_000
        );

        #[cfg(feature = "rar")]
        {
            let rar = dir.join("version.rar");
            std::fs::write(&rar, include_bytes!("../tests/fixtures/rar/version.rar")).unwrap();
            let progress = Progress::default();
            let dest = target_dir(&rar, true);
            extract(&rar, &dest, &[], &progress).unwrap();
            assert_eq!(
                std::fs::read_to_string(dest.join("VERSION")).unwrap(),
                "unrar-0.4.0"
            );
            assert_eq!(progress.files.load(Ordering::Relaxed), 1);

            let locked = dir.join("crypted.rar");
            std::fs::write(&locked, include_bytes!("../tests/fixtures/rar/crypted.rar")).unwrap();
            let dest = target_dir(&locked, true);
            let wrong =
                extract(&locked, &dest, &["nope".into()], &Progress::default()).unwrap_err();
            assert!(is_wrong_password(&wrong), "{wrong:#}");
            let out = extract(
                &locked,
                &dest,
                &["nope".into(), "unrar".into()],
                &Progress::default(),
            )
            .unwrap();
            assert_eq!(out.password.as_deref(), Some("unrar"));
            assert!(dest.join(".gitignore").is_file());
        }

        let not_archive = dir.join("movie.gz");
        std::fs::write(&not_archive, b"this is not compressed").unwrap();
        assert!(extract(&not_archive, &dir.join("x"), &[], &Progress::default()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "writes and extracts a 6 GB ZIP64 archive"]
    fn extracts_a_zip64_archive_larger_than_4_gb() {
        const SIZE: u64 = 6 * 1024 * 1024 * 1024;
        let dir = std::env::var("MULTRON_BIG_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| scratch("zip64"));
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("big.zip");
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut chunk = vec![0u8; 4 * 1024 * 1024];
        {
            let mut w =
                zip::ZipWriter::new(std::io::BufWriter::new(File::create(&archive).unwrap()));
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored)
                .large_file(true);
            w.start_file("huge/payload.bin", opts).unwrap();
            let mut left = SIZE;
            while left > 0 {
                for b in chunk.chunks_mut(8) {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    b.copy_from_slice(&state.to_le_bytes()[..b.len()]);
                }
                let n = left.min(chunk.len() as u64) as usize;
                w.write_all(&chunk[..n]).unwrap();
                left -= n as u64;
            }
            w.finish().unwrap();
        }
        let progress = Progress::default();
        let dest = target_dir(&archive, true);
        let started = std::time::Instant::now();
        let out = extract(&archive, &dest, &[], &progress).unwrap();
        let got = std::fs::metadata(dest.join("huge").join("payload.bin"))
            .unwrap()
            .len();
        println!("extracted {got} bytes in {:?}", started.elapsed());
        assert_eq!(out.files, 1);
        assert_eq!(got, SIZE);
        assert_eq!(progress.total.load(Ordering::Relaxed), SIZE);
        assert_eq!(progress.done.load(Ordering::Relaxed), SIZE);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_to_extract_without_enough_free_space() {
        let err = ensure_space(&std::env::temp_dir(), u64::MAX / 2).unwrap_err();
        assert!(err.to_string().contains("not enough free space"), "{err}");
        assert!(ensure_space(&std::env::temp_dir(), 1).is_ok());
    }

    #[test]
    fn extracts_a_zip_with_folders_and_a_password_from_the_list() {
        let dir = scratch("zip");
        let archive = dir.join("pack.zip");
        {
            let mut w = zip::ZipWriter::new(File::create(&archive).unwrap());
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored)
                .with_aes_encryption(zip::AesMode::Aes256, "secret");
            w.start_file("inner/hello.txt", opts).unwrap();
            w.write_all(b"hello").unwrap();
            w.finish().unwrap();
        }
        let dest = target_dir(&archive, true);
        let progress = Progress::default();
        let wrong = extract(&archive, &dest, &["nope".into()], &progress).unwrap_err();
        assert!(is_wrong_password(&wrong));
        let out = extract(
            &archive,
            &dest,
            &["nope".into(), "secret".into()],
            &progress,
        )
        .unwrap();
        assert_eq!(
            out,
            Outcome {
                files: 1,
                password: Some("secret".into())
            }
        );
        assert_eq!(
            std::fs::read(dest.join("inner").join("hello.txt")).unwrap(),
            b"hello"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
