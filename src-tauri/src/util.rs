use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use percent_encoding::percent_decode_str;

use crate::model::Category;

mod moves;
pub use moves::{drop_half_moved, held_by_another, is_taken, move_file, move_to_free, rename_new};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) const RESERVED_WINDOWS_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

const MAX_NAME_CHARS: usize = 200;
const MAX_NAME_BYTES: usize = 240;

pub fn sanitize_filename(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .filter(|c| !is_spoofing_char(*c))
        .collect();
    let replaced = collapse_spaces(&replaced);
    let trimmed = replaced.trim().trim_end_matches(['.', ' ']).to_string();
    let stem = trimmed.split('.').next().unwrap_or("").to_ascii_uppercase();
    let mut out = if RESERVED_WINDOWS_NAMES.contains(&stem.as_str()) {
        format!("_{trimmed}")
    } else {
        trimmed
    };
    if out.chars().count() > MAX_NAME_CHARS || out.len() > MAX_NAME_BYTES {
        let (stem, ext) = split_ext(&out);
        let (stem, ext) = if ext.len() <= 40 {
            (stem, ext)
        } else {
            (out.clone(), String::new())
        };
        let mut keep = String::new();
        let (mut chars, mut bytes) = (ext.chars().count(), ext.len());
        for c in stem.chars() {
            if chars + 1 > MAX_NAME_CHARS || bytes + c.len_utf8() > MAX_NAME_BYTES {
                break;
            }
            keep.push(c);
            chars += 1;
            bytes += c.len_utf8();
        }
        let keep = keep.trim_end_matches(['.', ' ']);
        out = format!("{keep}{ext}");
    }
    if out.is_empty() {
        "download".into()
    } else {
        out
    }
}

fn is_spoofing_char(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2069}'
            | '\u{061C}'
            | '\u{FEFF}'
    )
}

fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = false;
    for c in s.chars() {
        let space = c.is_whitespace();
        if !(space && last_space) {
            out.push(if space { ' ' } else { c });
        }
        last_space = space;
    }
    out
}

pub const LARGEST_TORRENT_FILE: u64 = 256 * 1024 * 1024;
pub const LARGEST_BACKUP: u64 = 1024 * 1024 * 1024;

pub fn read_chosen(path: impl AsRef<Path>, most: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let path = path.as_ref();
    let about = std::fs::metadata(path)?;
    if !about.is_file() {
        return Err(std::io::Error::other("this is not a file"));
    }
    let too_big = || std::io::Error::other("this file is too big");
    if about.len() > most {
        return Err(too_big());
    }
    let mut bytes = Vec::with_capacity(about.len() as usize);
    std::fs::File::open(path)?
        .take(most + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > most {
        return Err(too_big());
    }
    Ok(bytes)
}

pub fn split_ext(name: &str) -> (String, String) {
    match name.rfind('.') {
        Some(idx) if idx > 0 && idx < name.len() - 1 => {
            (name[..idx].to_string(), name[idx..].to_string())
        }
        _ => (name.to_string(), String::new()),
    }
}

pub fn extension(name: &str) -> String {
    split_ext(name)
        .1
        .trim_start_matches('.')
        .to_ascii_lowercase()
}

pub fn part_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

pub fn free_path(dir: &Path, name: &str, taken: impl Fn(&str) -> bool) -> PathBuf {
    let (stem, ext) = split_ext(name);
    for i in 0..10_000 {
        let candidate = if i == 0 {
            name.to_string()
        } else {
            format!("{stem} ({i}){ext}")
        };
        let p = dir.join(&candidate);
        if !taken(&candidate) && !is_taken(&p) && !part_path(&p).exists() {
            return p;
        }
    }
    dir.join(format!("{stem} ({}){ext}", now_ms()))
}

pub fn category_for(name: &str) -> Category {
    match extension(name).as_str() {
        "mp4" | "mkv" | "avi" | "mov" | "webm" | "flv" | "wmv" | "m4v" | "ts" | "3gp" | "mpg"
        | "mpeg" => Category::Video,
        "mp3" | "flac" | "wav" | "aac" | "m4a" | "ogg" | "opus" | "wma" | "alac" => Category::Music,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "epub" | "odt"
        | "ods" | "rtf" | "csv" | "md" => Category::Documents,
        "zip" | "rar" | "7z" | "tar" | "gz" | "xz" | "bz2" | "zst" | "iso" | "dmg" | "img"
        | "tgz" => Category::Archives,
        "exe" | "msi" | "apk" | "deb" | "rpm" | "appimage" | "pkg" | "msix" | "flatpak" => {
            Category::Programs
        }
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "heic" | "avif" => {
            Category::Images
        }
        _ => Category::Other,
    }
}

pub fn visible_name(name: String) -> Option<String> {
    let shown = name.trim().trim_start_matches(['.', ' ']);
    (!shown.is_empty()).then(|| shown.to_string())
}

pub fn filename_from_disposition(value: &str) -> Option<String> {
    let parts: Vec<&str> = value.split(';').map(str::trim).collect();
    for part in &parts {
        if let Some(rest) = strip_prefix_ci(part, "filename*=") {
            let rest = rest.trim_matches('"');
            let encoded = rest.splitn(3, '\'').nth(2).unwrap_or(rest);
            let decoded = percent_decode_str(encoded).decode_utf8_lossy().into_owned();
            if let Some(name) = visible_name(decoded) {
                return Some(name);
            }
        }
    }
    for part in &parts {
        if let Some(rest) = strip_prefix_ci(part, "filename=") {
            let name = rest.trim_matches('"').trim();
            let decoded = percent_decode_str(name).decode_utf8_lossy().into_owned();
            if let Some(name) = visible_name(decoded) {
                return Some(name);
            }
        }
    }
    None
}

fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(ending);
    PathBuf::from(name)
}

type Turns = std::sync::Mutex<std::collections::HashMap<PathBuf, Arc<std::sync::Mutex<()>>>>;

fn turn_to_write(path: &Path) -> Arc<std::sync::Mutex<()>> {
    static TURNS: std::sync::LazyLock<Turns> = std::sync::LazyLock::new(Default::default);
    let mut turns = TURNS.lock().unwrap_or_else(|e| e.into_inner());
    turns.entry(path.to_path_buf()).or_default().clone()
}

pub fn write_safely(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let turn = turn_to_write(path);
    let _turn = turn.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = beside(path, ".tmp");
    {
        let mut file = match std::fs::File::create(&tmp) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
                std::fs::File::create(&tmp)?
            }
            other => other?,
        };
        crate::secret::restrict_file(&tmp);
        file.write_all(bytes)?;
        file.sync_data()?;
    }
    std::fs::rename(&tmp, path)
}

fn keep_good_copy(path: &Path, bytes: &[u8]) {
    let copy = beside(path, ".bak");
    if std::fs::read(&copy).is_ok_and(|old| old == bytes) {
        return;
    }
    if let Err(e) = write_safely(&copy, bytes) {
        tracing::warn!("could not keep a copy of {}: {e}", path.display());
    }
}

fn keep_broken(path: &Path, why: &str) {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let keep = beside(path, &format!(".broken-{stamp}"));
    let kept = std::fs::copy(path, &keep).is_ok();
    tracing::warn!(
        "could not read {} ({why}); {}",
        path.display(),
        if kept {
            format!("a copy was kept as {}", keep.display())
        } else {
            "no copy could be kept".to_string()
        }
    );
}

pub fn forget_copies(path: &Path) {
    let _ = std::fs::remove_file(beside(path, ".bak"));
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return;
    };
    let broken = format!("{}.broken-", name.to_string_lossy());
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(&broken) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

pub fn read_json_or_keep<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    read_or_repair(path, |_| None)
}

pub fn read_list_or_keep<T: serde::de::DeserializeOwned>(path: &Path) -> Option<Vec<T>> {
    read_or_repair(path, |bytes| {
        let found: Vec<T> = readable_items(bytes)
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect();
        (!found.is_empty()).then_some(found)
    })
}

pub fn read_fields_or_keep<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    read_or_repair(path, |bytes| {
        let serde_json::Value::Object(all) = serde_json::from_slice(bytes).ok()? else {
            return None;
        };
        let mut good = serde_json::Map::new();
        for (key, value) in all {
            let alone = serde_json::Map::from_iter([(key.clone(), value.clone())]);
            if serde_json::from_value::<T>(alone.into()).is_ok() {
                good.insert(key, value);
            }
        }
        serde_json::from_value(good.into()).ok()
    })
}

fn read_or_repair<T: serde::de::DeserializeOwned>(
    path: &Path,
    repair: impl Fn(&[u8]) -> Option<T>,
) -> Option<T> {
    let copy = beside(path, ".bak");
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            tracing::warn!("could not open {}: {e}", path.display());
            let bytes = std::fs::read(&copy).ok()?;
            return serde_json::from_slice(&bytes).ok();
        }
    };
    let why = match serde_json::from_slice::<T>(&bytes) {
        Ok(v) => {
            keep_good_copy(path, &bytes);
            return Some(v);
        }
        Err(e) => e.to_string(),
    };
    keep_broken(path, &why);
    let whole = serde_json::from_slice::<serde::de::IgnoredAny>(&bytes).is_ok();
    let saved = || {
        let v = serde_json::from_slice(&std::fs::read(&copy).ok()?).ok()?;
        tracing::warn!("{} was read from its last good copy", path.display());
        Some(v)
    };
    if whole {
        repair(&bytes).or_else(saved)
    } else {
        saved().or_else(|| repair(&bytes))
    }
}

fn readable_items(bytes: &[u8]) -> Vec<serde_json::Value> {
    struct Items<'a>(&'a mut Vec<serde_json::Value>);
    impl<'de> serde::de::Visitor<'de> for Items<'_> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a list")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
            while let Some(v) = seq.next_element()? {
                self.0.push(v);
            }
            Ok(())
        }
    }
    let mut items = Vec::new();
    let mut reader = serde_json::Deserializer::from_slice(bytes);
    let _ = serde::Deserializer::deserialize_seq(&mut reader, Items(&mut items));
    items
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    match (s.get(..prefix.len()), s.get(prefix.len()..)) {
        (Some(head), Some(rest)) if head.eq_ignore_ascii_case(prefix) => Some(rest),
        _ => None,
    }
}

pub fn filename_from_url(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let segment = parsed.path_segments()?.rev().find(|s| !s.is_empty())?;
    visible_name(percent_decode_str(segment).decode_utf8_lossy().into_owned())
}

#[cfg(unix)]
pub fn write_all_at(file: &File, buf: &[u8], offset: u64) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    file.write_all_at(buf, offset)
}

#[cfg(windows)]
pub fn write_all_at(file: &File, mut buf: &[u8], mut offset: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        let n = file.seek_write(buf, offset)?;
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        buf = &buf[n..];
        offset += n as u64;
    }
    Ok(())
}

#[cfg(windows)]
pub fn make_sparse(file: &File) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE;
    use windows_sys::Win32::System::IO::DeviceIoControl;
    let mut returned = 0u32;
    unsafe {
        DeviceIoControl(
            file.as_raw_handle() as _,
            FSCTL_SET_SPARSE,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        );
    }
}

pub fn which(name: &str) -> Option<PathBuf> {
    let exe = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if cfg!(target_os = "macos") {
        dirs.push("/opt/homebrew/bin".into());
        dirs.push("/usr/local/bin".into());
    }
    dirs.into_iter().map(|d| d.join(&exe)).find(|p| p.is_file())
}

pub fn reddit_video_url(url: &str) -> String {
    let Ok(u) = url::Url::parse(url) else {
        return url.to_string();
    };
    if u.host_str() != Some("v.redd.it") {
        return url.to_string();
    }
    let parts: Vec<&str> = u.path().split('/').filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [id] if id.chars().all(|c| c.is_ascii_alphanumeric()) => {
            format!("https://v.redd.it/{id}/HLSPlaylist.m3u8")
        }
        _ => url.to_string(),
    }
}

pub fn media_title(title: Option<&str>, url: &str) -> Option<String> {
    let squash = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_lowercase()
    };
    let site = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .map(|h| {
            let labels: Vec<&str> = h.split('.').collect();
            let n = labels.len();
            if n >= 2 {
                labels[n - 2].to_string()
            } else {
                h
            }
        })
        .map(|s| squash(&s))
        .unwrap_or_default();
    let mut t = title?.trim().to_string();
    if t.starts_with('(') {
        if let Some(end) = t.find(')') {
            if t[1..end].chars().all(|c| c.is_ascii_digit() || c == '+') {
                t = t[end + 1..].trim_start().to_string();
            }
        }
    }
    for sep in [" - ", " | ", " • ", " · ", " – ", " — "] {
        if let Some(idx) = t.rfind(sep) {
            let suffix = squash(&t[idx + sep.len()..]);
            if !site.is_empty() && suffix.contains(&site) {
                t = t[..idx].trim().to_string();
                break;
            }
        }
    }
    let flat = squash(&t);
    if flat.is_empty() || flat == site || (!site.is_empty() && flat == format!("{site}com")) {
        return None;
    }
    Some(t)
}

pub const MAX_PAGE: usize = 8 * 1024 * 1024;

pub use crate::own_exe::own_exe;

const TRACKING: &[&str] = &[
    "fbclid",
    "gclid",
    "dclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "yclid",
    "twclid",
    "ttclid",
    "igshid",
    "igsh",
    "mc_cid",
    "mc_eid",
    "mkt_tok",
    "vero_id",
    "li_fat_id",
    "oly_enc_id",
    "oly_anon_id",
    "_hsenc",
    "_hsmi",
    "_openstat",
];

const SIGNED: &[&str] = &["sig", "hmac", "policy", "token", "expires", "hash", "auth"];

pub fn strip_tracking(url: &str) -> String {
    let (rest, fragment) = match url.split_once('#') {
        Some((a, b)) => (a, Some(b)),
        None => (url, None),
    };
    let Some((page, query)) = rest.split_once('?') else {
        return url.to_string();
    };
    if !page.starts_with("http://") && !page.starts_with("https://") {
        return url.to_string();
    }
    let name = |part: &str| {
        part.split('=')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    let signed = query.split('&').map(name).any(|n| {
        n.starts_with("x-amz-") || n.starts_with("x-goog-") || SIGNED.iter().any(|s| n.contains(s))
    });
    if signed {
        return url.to_string();
    }
    let host = page
        .split("//")
        .nth(1)
        .and_then(|h| h.split('/').next())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let video = ["youtube.com", "youtu.be", "spotify.com"]
        .iter()
        .any(|h| host == *h || host.ends_with(&format!(".{h}")));
    let kept: Vec<&str> = query
        .split('&')
        .filter(|part| {
            let n = name(part);
            !(n.starts_with("utm_") || TRACKING.contains(&n.as_str()) || (video && n == "si"))
        })
        .collect();
    let mut out = page.to_string();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(f) = fragment {
        out.push('#');
        out.push_str(f);
    }
    out
}

pub fn site_of(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    matches!(u.scheme(), "http" | "https").then(|| format!("{}/", u.origin().ascii_serialization()))
}

#[cfg(any(windows, test))]
pub fn without_login(url: &str) -> String {
    let Ok(mut u) = url::Url::parse(url) else {
        return url.to_string();
    };
    if u.username().is_empty() && u.password().is_none() {
        return url.to_string();
    }
    let _ = u.set_username("");
    let _ = u.set_password(None);
    u.to_string()
}

pub fn write_private(path: &std::path::Path, data: &[u8]) -> anyhow::Result<()> {
    write_own(path, data, true)
}

pub fn write_note(path: &std::path::Path, data: &[u8]) -> anyhow::Result<()> {
    write_own(path, data, false)
}

fn write_own(path: &std::path::Path, data: &[u8], sync: bool) -> anyhow::Result<()> {
    use std::io::Write;
    let part = path.with_extension("tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&part)?;
    crate::secret::restrict_file(&part);
    file.write_all(data)?;
    if sync {
        file.sync_all()?;
    }
    drop(file);
    std::fs::rename(&part, path)?;
    Ok(())
}

#[cfg(windows)]
pub fn system_tool(name: &str) -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .filter(|r| r.is_absolute())
        .unwrap_or_else(|| "C:\\Windows".into());
    let folder = root.join("System32");
    if name.eq_ignore_ascii_case("powershell.exe") {
        return folder.join("WindowsPowerShell").join("v1.0").join(name);
    }
    first_there(folder.join(name), root.join("SysWOW64").join(name))
}

#[cfg(windows)]
fn first_there(usual: std::path::PathBuf, other: std::path::PathBuf) -> std::path::PathBuf {
    if !usual.is_file() && other.is_file() {
        return other;
    }
    usual
}

pub async fn bytes_up_to(mut resp: reqwest::Response, max: usize) -> anyhow::Result<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if body.len() + chunk.len() > max {
            anyhow::bail!("the page is larger than {} MB", max / 1024 / 1024);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

pub async fn limited_text(resp: reqwest::Response, max: usize) -> anyhow::Result<String> {
    let kind = resp.headers().get(reqwest::header::CONTENT_TYPE).cloned();
    let body = bytes_up_to(resp, max).await?;
    let mut whole = axum::http::Response::new(body);
    if let Some(kind) = kind {
        whole
            .headers_mut()
            .insert(reqwest::header::CONTENT_TYPE, kind);
    }
    Ok(reqwest::Response::from(whole).text().await?)
}

pub fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn same_dir(a: &str, b: &str) -> bool {
    let norm = |p: &str| {
        p.trim()
            .trim_end_matches(['/', '\\'])
            .replace('\\', "/")
            .to_lowercase()
    };
    norm(a) == norm(b)
}

pub fn web_link(url: &str) -> bool {
    url::Url::parse(url.trim()).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
}

pub fn private_v4(ip: std::net::Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 0
        || ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || (a == 100 && (64..128).contains(&b))
}

pub fn private_v6(ip: std::net::Ipv6Addr) -> bool {
    let seg = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || (seg[0] & 0xfe00) == 0xfc00
        || (seg[0] & 0xffc0) == 0xfe80
        || ip.to_ipv4_mapped().is_some_and(private_v4)
        || (seg[..6] == [0x64, 0xff9b, 0, 0, 0, 0]
            && private_v4(std::net::Ipv4Addr::from(
                (u32::from(seg[6]) << 16) | u32::from(seg[7]),
            )))
}

pub async fn leads_to_private_network(url: &str) -> bool {
    if private_network_link(url) {
        return true;
    }
    let Ok(u) = url::Url::parse(url.trim()) else {
        return false;
    };
    let Some(url::Host::Domain(host)) = u.host() else {
        return false;
    };
    if crate::net::proxy().is_some() {
        return false;
    }
    let port = u.port_or_known_default().unwrap_or(443);
    let found = tokio::time::timeout(
        std::time::Duration::from_secs(4),
        tokio::net::lookup_host((host, port)),
    )
    .await;
    let Ok(Ok(mut list)) = found else {
        return false;
    };
    list.any(|a| match a.ip() {
        std::net::IpAddr::V4(ip) => private_v4(ip),
        std::net::IpAddr::V6(ip) => private_v6(ip),
    })
}

pub fn private_network_link(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url.trim()) else {
        return false;
    };
    match u.host() {
        Some(url::Host::Ipv4(ip)) => private_v4(ip),
        Some(url::Host::Ipv6(ip)) => private_v6(ip),
        Some(url::Host::Domain(d)) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            d == "localhost"
                || d.ends_with(".localhost")
                || d.ends_with(".local")
                || d.ends_with(".lan")
                || d.ends_with(".home.arpa")
                || d.ends_with(".internal")
                || !d.contains('.')
        }
        None => false,
    }
}

pub fn insecure_link(url: &str) -> bool {
    url.trim()
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
}

#[cfg(test)]
mod tests;
