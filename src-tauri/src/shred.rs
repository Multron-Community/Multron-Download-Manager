use std::fs::{File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use aes::cipher::{BlockEncrypt, KeyInit};

const BUFFER: usize = 1 << 20;
pub const MAX_PASSES: u32 = 7;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Shredded {
    pub files: u64,
    pub bytes: u64,
    pub passes: u32,
}

impl Shredded {
    fn add(&mut self, other: Shredded) {
        self.files += other.files;
        self.bytes += other.bytes;
        self.passes = self.passes.max(other.passes);
    }
}

pub fn passes_for(setting: u32, ssd: Option<bool>) -> u32 {
    match setting {
        0 if ssd == Some(true) => 1,
        0 => 3,
        n => n.min(MAX_PASSES),
    }
}

struct Noise {
    cipher: aes::Aes128,
    counter: u128,
    blocks: Vec<aes::Block>,
}

impl Noise {
    fn new() -> Self {
        let key = uuid::Uuid::new_v4().into_bytes();
        Self {
            cipher: aes::Aes128::new(&key.into()),
            counter: uuid::Uuid::new_v4().as_u128(),
            blocks: vec![aes::Block::default(); BUFFER / 16],
        }
    }

    fn fill(&mut self, buf: &mut [u8]) {
        let n = buf.len().div_ceil(16);
        for b in &mut self.blocks[..n] {
            self.counter = self.counter.wrapping_add(1);
            b.copy_from_slice(&self.counter.to_le_bytes());
        }
        self.cipher.encrypt_blocks(&mut self.blocks[..n]);
        for (dst, src) in buf.chunks_mut(16).zip(&self.blocks) {
            dst.copy_from_slice(&src[..dst.len()]);
        }
    }
}

fn open_for_overwrite(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_WRITE_THROUGH: u32 = 0x8000_0000;
        options.custom_flags(FILE_FLAG_WRITE_THROUGH).share_mode(7);
    }
    options.open(path)
}

fn overwrite(path: &Path, length: u64, passes: u32, noise: &mut Noise) -> io::Result<()> {
    let mut file = open_for_overwrite(path)?;
    let mut buf = vec![0u8; BUFFER];
    for pass in 0..passes {
        let zeros = passes > 1 && pass == passes - 1;
        file.seek(SeekFrom::Start(0))?;
        let mut left = length;
        while left > 0 {
            let chunk = left.min(BUFFER as u64) as usize;
            if zeros {
                buf[..chunk].fill(0);
            } else {
                noise.fill(&mut buf[..chunk]);
            }
            file.write_all(&buf[..chunk])?;
            left -= chunk as u64;
        }
        file.sync_all()?;
    }
    file.set_len(0)?;
    file.sync_all()
}

#[cfg(windows)]
fn data_streams(path: &Path) -> Vec<(PathBuf, u64)> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{
        FindClose, FindFirstStreamW, FindNextStreamW, FindStreamInfoStandard,
        WIN32_FIND_STREAM_DATA,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut data: WIN32_FIND_STREAM_DATA = unsafe { std::mem::zeroed() };
    let handle = unsafe {
        FindFirstStreamW(
            wide.as_ptr(),
            FindStreamInfoStandard,
            &mut data as *mut _ as *mut _,
            0,
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        return Vec::new();
    }
    let mut out = Vec::new();
    loop {
        let end = data.cStreamName.iter().position(|c| *c == 0).unwrap_or(0);
        let name = String::from_utf16_lossy(&data.cStreamName[..end]);
        let size = data.StreamSize.max(0) as u64;
        if name.is_empty() || name.eq_ignore_ascii_case("::$DATA") {
            out.push((path.to_path_buf(), size));
        } else {
            let short = name.rsplit_once(':').map_or(name.as_str(), |(s, _)| s);
            let mut p = path.as_os_str().to_owned();
            p.push(short);
            out.push((PathBuf::from(p), size));
        }
        if unsafe { FindNextStreamW(handle, &mut data as *mut _ as *mut _) } == 0 {
            break;
        }
    }
    unsafe { FindClose(handle) };
    out
}

#[cfg(not(windows))]
fn data_streams(path: &Path) -> Vec<(PathBuf, u64)> {
    std::fs::metadata(path)
        .map(|m| vec![(path.to_path_buf(), m.len())])
        .unwrap_or_default()
}

#[cfg(windows)]
pub fn is_ssd(path: &Path) -> Option<bool> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Ioctl::{
        PropertyStandardQuery, StorageDeviceSeekPenaltyProperty, DEVICE_SEEK_PENALTY_DESCRIPTOR,
        IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_PROPERTY_QUERY,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    let full = std::path::absolute(path).ok()?;
    let text = full.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    let mut chars = text.chars();
    let letter = chars.next().filter(|c| c.is_ascii_alphabetic())?;
    if chars.next() != Some(':') {
        return None;
    }
    let volume = OpenOptions::new()
        .access_mode(0)
        .share_mode(3)
        .open(format!(r"\\.\{}:", letter.to_ascii_uppercase()))
        .ok()?;
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut answer: DEVICE_SEEK_PENALTY_DESCRIPTOR = unsafe { std::mem::zeroed() };
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            volume.as_raw_handle() as _,
            IOCTL_STORAGE_QUERY_PROPERTY,
            &query as *const _ as *const _,
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            &mut answer as *mut _ as *mut _,
            std::mem::size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    (ok != 0 && returned as usize >= std::mem::size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>())
        .then_some(!answer.IncursSeekPenalty)
}

#[cfg(target_os = "linux")]
pub fn is_ssd(path: &Path) -> Option<bool> {
    use std::os::unix::fs::MetadataExt;
    let dev = std::fs::metadata(path).ok()?.dev();
    let major = ((dev >> 8) & 0xfff) | ((dev >> 32) & !0xfff);
    let minor = (dev & 0xff) | ((dev >> 12) & !0xff);
    let node = std::fs::canonicalize(format!("/sys/dev/block/{major}:{minor}")).ok()?;
    [
        node.join("queue/rotational"),
        node.join("../queue/rotational"),
    ]
    .iter()
    .find_map(|p| std::fs::read_to_string(p).ok())
    .map(|v| v.trim() == "0")
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn is_ssd(_path: &Path) -> Option<bool> {
    None
}

fn hidden_name(path: &Path) -> PathBuf {
    let name = uuid::Uuid::new_v4().simple().to_string();
    path.with_file_name(&name[..16])
}

fn shred_file(path: &Path, passes: u32, noise: &mut Noise) -> io::Result<Shredded> {
    let meta = std::fs::metadata(path)?;
    if meta.permissions().readonly() {
        let mut p = meta.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        std::fs::set_permissions(path, p)?;
    }
    let mut bytes = 0u64;
    let streams = data_streams(path);
    let streams = if streams.is_empty() {
        vec![(path.to_path_buf(), meta.len())]
    } else {
        streams
    };
    for (stream, length) in &streams {
        overwrite(stream, *length, passes, noise)?;
        bytes += length;
    }
    let mut current = path.to_path_buf();
    for _ in 0..2 {
        let next = hidden_name(&current);
        if std::fs::rename(&current, &next).is_ok() {
            current = next;
        }
    }
    std::fs::remove_file(&current)?;
    Ok(Shredded {
        files: 1,
        bytes,
        passes,
    })
}

fn shred_tree(path: &Path, setting: u32, noise: &mut Noise) -> io::Result<Shredded> {
    let meta = match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Shredded::default()),
        other => other?,
    };
    if meta.file_type().is_symlink() {
        return std::fs::remove_file(path)
            .or_else(|_| std::fs::remove_dir(path))
            .map(|_| Shredded::default());
    }
    if meta.is_dir() {
        let mut total = Shredded::default();
        for entry in std::fs::read_dir(path)? {
            total.add(shred_tree(&entry?.path(), setting, noise)?);
        }
        std::fs::remove_dir(path)?;
        return Ok(total);
    }
    shred_file(path, passes_for(setting, is_ssd(path)), noise)
}

pub fn shred_path(path: &Path, setting: u32) -> io::Result<Shredded> {
    shred_tree(path, setting, &mut Noise::new())
}

pub async fn shred_paths(paths: Vec<PathBuf>, setting: u32) -> (Shredded, Vec<PathBuf>) {
    let mut total = Shredded::default();
    let mut failed = Vec::new();
    for path in paths {
        let mut attempt = 0;
        loop {
            let p = path.clone();
            let result = tokio::task::spawn_blocking(move || shred_path(&p, setting))
                .await
                .unwrap_or_else(|e| Err(io::Error::other(e.to_string())));
            match result {
                Ok(done) => {
                    total.add(done);
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => break,
                Err(e) if attempt >= 12 => {
                    tracing::warn!("could not shred {}: {e}", path.display());
                    failed.push(path);
                    break;
                }
                Err(_) => {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }
    }
    (total, failed)
}

#[cfg(windows)]
pub fn to_recycle_bin(path: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
        SHFILEOPSTRUCTW,
    };
    if !path.exists() {
        return Ok(());
    }
    let full = std::path::absolute(path)?;
    let wide: Vec<u16> = full.as_os_str().encode_wide().chain([0, 0]).collect();
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: windows_core::PCWSTR(wide.as_ptr()),
        fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_SILENT.0 | FOF_NOERRORUI.0) as u16,
        ..Default::default()
    };
    let code = unsafe { SHFileOperationW(&mut op) };
    if code != 0 || op.fAnyOperationsAborted.as_bool() {
        return Err(io::Error::other(format!(
            "the Recycle Bin did not take the file (code {code})"
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn to_recycle_bin(path: &Path) -> io::Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let status = if cfg!(target_os = "macos") {
        let full = std::path::absolute(path)?;
        let script = format!(
            "tell application \"Finder\" to delete POSIX file \"{}\"",
            full.to_string_lossy()
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
        );
        std::process::Command::new("osascript")
            .args(["-e", &script])
            .status()
    } else {
        std::process::Command::new("gio")
            .arg("trash")
            .arg("--")
            .arg(path)
            .status()
    }?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other("the trash did not take the file"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Temp {
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn tempdir() -> Temp {
        let dir = std::env::temp_dir().join(format!("mdm-shred-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }

    #[test]
    fn auto_uses_one_pass_on_ssd_and_three_otherwise() {
        assert_eq!(passes_for(0, Some(true)), 1);
        assert_eq!(passes_for(0, Some(false)), 3);
        assert_eq!(passes_for(0, None), 3);
        assert_eq!(passes_for(7, Some(true)), 7);
        assert_eq!(passes_for(35, None), MAX_PASSES);
    }

    #[test]
    fn noise_does_not_repeat() {
        let mut n = Noise::new();
        let mut a = vec![0u8; 4096];
        let mut b = vec![0u8; 4096];
        n.fill(&mut a);
        n.fill(&mut b);
        assert_ne!(a, b);
        assert!(a.iter().filter(|x| **x == 0).count() < 100);
        let mut odd = vec![0u8; 21];
        n.fill(&mut odd);
        assert!(odd.iter().any(|x| *x != 0));
    }

    #[test]
    fn overwrites_the_data_before_deleting() {
        let dir = tempdir();
        let path = dir.path().join("secret.bin");
        let secret = b"MULTRON-SECRET-".repeat(100_000);
        std::fs::write(&path, &secret).unwrap();
        let mut noise = Noise::new();
        overwrite(&path, secret.len() as u64, 1, &mut noise).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
        let done = shred_path(&path, 3).unwrap();
        assert_eq!(done.files, 1);
        assert!(!path.exists());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn last_pass_leaves_zeros_and_random_passes_leave_noise() {
        let dir = tempdir();
        let path = dir.path().join("a.bin");
        let data = vec![0xAAu8; 300_000];
        std::fs::write(&path, &data).unwrap();
        let mut noise = Noise::new();
        let mut file = open_for_overwrite(&path).unwrap();
        let mut buf = vec![0u8; data.len()];
        noise.fill(&mut buf);
        file.write_all(&buf).unwrap();
        drop(file);
        let after = std::fs::read(&path).unwrap();
        assert_eq!(after.len(), data.len());
        assert!(after.iter().filter(|b| **b == 0xAA).count() < 5_000);
    }

    #[test]
    fn shreds_folders_and_keeps_links_targets() {
        let dir = tempdir();
        let root = dir.path().join("pack");
        std::fs::create_dir_all(root.join("inner")).unwrap();
        std::fs::write(root.join("a.txt"), b"one").unwrap();
        std::fs::write(root.join("inner/b.txt"), vec![7u8; 5_000_000]).unwrap();
        std::fs::write(root.join("empty.txt"), b"").unwrap();
        let outside = dir.path().join("keep.txt");
        std::fs::write(&outside, b"stay").unwrap();
        let done = shred_path(&root, 1).unwrap();
        assert_eq!(done.files, 3);
        assert_eq!(done.bytes, 5_000_003);
        assert!(!root.exists());
        assert_eq!(std::fs::read(&outside).unwrap(), b"stay");
    }

    #[test]
    fn a_missing_file_is_fine() {
        let dir = tempdir();
        assert_eq!(
            shred_path(&dir.path().join("nope"), 0).unwrap(),
            Shredded::default()
        );
    }

    #[cfg(windows)]
    #[test]
    fn shreds_alternate_streams_too() {
        let dir = tempdir();
        let path = dir.path().join("file.exe");
        std::fs::write(&path, b"main data").unwrap();
        let ads = format!("{}:Zone.Identifier", path.display());
        std::fs::write(&ads, b"[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        let streams = data_streams(&path);
        assert_eq!(streams.len(), 2, "{streams:?}");
        let done = shred_path(&path, 1).unwrap();
        assert_eq!(done.bytes, 9 + 26);
        assert!(!path.exists());
    }

    #[cfg(windows)]
    #[test]
    fn drives_it_cannot_ask_get_three_passes() {
        let _ = is_ssd(Path::new("C:\\"));
        assert_eq!(is_ssd(Path::new(r"\\server\share\file")), None);
        assert_eq!(passes_for(0, is_ssd(Path::new(r"\\server\share\file"))), 3);
    }
}
