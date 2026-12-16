use std::any::TypeId;
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::IoSlice;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Once, OnceLock, Weak};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use librqbit::storage::filesystem::FilesystemStorageFactory;
use librqbit::storage::{BoxStorageFactory, StorageFactory, TorrentStorage};
use librqbit::{ManagedTorrentShared, TorrentMetadata};
use parking_lot::{Mutex, RwLock, RwLockWriteGuard};

pub fn windows_component(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' | '/' | '\\' => '_',
            c if (c as u32) < 0x20 => '_',
            c => c,
        })
        .collect();
    let trimmed = replaced.trim_end_matches(['.', ' ']);
    let mut out = if trimmed.is_empty() {
        "_".to_string()
    } else {
        trimmed.to_string()
    };
    let stem = out
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    if crate::util::RESERVED_WINDOWS_NAMES.contains(&stem.as_str()) {
        out.insert(0, '_');
    }
    out
}

pub fn disk_relative(name: &str) -> PathBuf {
    if cfg!(windows) {
        name.split(['\\', '/'])
            .filter(|c| !c.is_empty())
            .map(windows_component)
            .collect()
    } else {
        PathBuf::from(name)
    }
}

const IDLE_WRITER: Duration = Duration::from_secs(10);
const SWEEP_EVERY: Duration = Duration::from_secs(2);

static FOLDERS: LazyLock<Mutex<HashMap<String, PathBuf>>> = LazyLock::new(Mutex::default);
static DISKS: LazyLock<Mutex<Vec<Weak<Disk>>>> = LazyLock::new(Mutex::default);
static SWEEPER: Once = Once::new();
static CLOCK: OnceLock<Instant> = OnceLock::new();

pub fn remember_folder(info_hash: &str, folder: &Path) {
    FOLDERS
        .lock()
        .insert(info_hash.to_ascii_lowercase(), folder.to_path_buf());
}

pub fn set_file_lengths(info_hash: &str, folder: &Path, file_ids: &[usize]) -> bool {
    let info_hash = info_hash.to_ascii_lowercase();
    let disks: Vec<Arc<Disk>> = DISKS
        .lock()
        .iter()
        .filter_map(Weak::upgrade)
        .filter(|d| d.info_hash == info_hash)
        .collect();
    let disk = disks
        .iter()
        .find(|d| d.root == folder)
        .or_else(|| (disks.len() == 1).then(|| &disks[0]));
    let Some(disk) = disk else {
        return false;
    };
    for &id in file_ids {
        let (Some(Some(file)), Some(&len)) = (disk.files.get(id), disk.lengths.get(id)) else {
            continue;
        };
        if std::fs::metadata(&file.path).is_ok_and(|m| m.is_file() && m.len() == len) {
            continue;
        }
        if let Err(e) = file.with_writer(|f| f.set_len(len)) {
            tracing::warn!("could not set the size of {}: {e}", file.path.display());
        }
    }
    true
}

pub fn set_plain_lengths(files: &[(PathBuf, u64)]) {
    for (path, len) in files {
        let Ok(meta) = std::fs::metadata(path) else {
            continue;
        };
        if !meta.is_file() || meta.len() == *len {
            continue;
        }
        let result = OpenOptions::new()
            .write(true)
            .open(path)
            .and_then(|f| f.set_len(*len));
        if let Err(e) = result {
            tracing::warn!("could not set the size of {}: {e}", path.display());
        }
    }
}

pub fn remember_torrent_folder(torrent: &[u8], folder: &Path) {
    if let Ok(t) = librqbit::torrent_from_bytes(torrent) {
        remember_folder(&t.info_hash.as_string(), folder);
    }
}

pub fn remember_session_folders(state_dir: &Path) {
    let Ok(text) = std::fs::read_to_string(state_dir.join("session.json")) else {
        return;
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    let Some(torrents) = v.get("torrents").and_then(|t| t.as_object()) else {
        return;
    };
    for t in torrents.values() {
        if let (Some(hash), Some(folder)) = (
            t.get("info_hash").and_then(|h| h.as_str()),
            t.get("output_folder").and_then(|f| f.as_str()),
        ) {
            remember_folder(hash, Path::new(folder));
        }
    }
}

fn now_ms() -> u64 {
    CLOCK.get_or_init(Instant::now).elapsed().as_millis() as u64
}

#[derive(Default)]
struct Handle {
    file: RwLock<Option<File>>,
    used: AtomicU64,
}

impl Handle {
    fn with<R>(
        &self,
        open: impl FnOnce() -> std::io::Result<File>,
        f: impl FnOnce(&File) -> std::io::Result<R>,
    ) -> std::io::Result<R> {
        self.used.store(now_ms(), Ordering::Relaxed);
        let mut g = self.file.read();
        if g.is_none() {
            drop(g);
            let mut w = self.file.write();
            if w.is_none() {
                *w = Some(open()?);
            }
            g = RwLockWriteGuard::downgrade(w);
        }
        let result = f(g.as_ref().expect("opened above"));
        self.used.store(now_ms(), Ordering::Relaxed);
        result
    }

    fn close_if_idle(&self, now: u64) {
        let idle = |used: u64| now.saturating_sub(used) >= IDLE_WRITER.as_millis() as u64;
        if self.file.read().is_none() || !idle(self.used.load(Ordering::Relaxed)) {
            return;
        }
        if let Some(mut g) = self.file.try_write() {
            if idle(self.used.load(Ordering::Relaxed)) {
                *g = None;
            }
        }
    }

    fn close(&self) {
        *self.file.write() = None;
    }

    #[cfg(test)]
    fn is_open(&self) -> bool {
        self.file.read().is_some()
    }
}

struct DiskFile {
    path: PathBuf,
    read: Handle,
    write: Handle,
    sparse: AtomicBool,
}

impl DiskFile {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        self.read
            .with(|| File::open(&self.path), |f| read_exact_at(f, offset, buf))
    }

    fn with_writer<R>(&self, f: impl FnOnce(&File) -> std::io::Result<R>) -> std::io::Result<R> {
        self.write.with(
            || {
                if let Some(dir) = self.path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                let file = OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(&self.path)?;
                if !self.sparse.swap(true, Ordering::Relaxed) {
                    mark_sparse(&file);
                }
                Ok(file)
            },
            f,
        )
    }

    fn close(&self) {
        self.write.close();
        self.read.close();
    }
}

struct Disk {
    root: PathBuf,
    info_hash: String,
    lengths: Vec<u64>,
    files: Vec<Option<DiskFile>>,
}

impl Disk {
    fn open(
        root: &Path,
        info_hash: String,
        metadata: &TorrentMetadata,
        names: &[PathBuf],
    ) -> Result<Arc<Self>> {
        let mut files = Vec::with_capacity(names.len());
        let mut lengths = Vec::with_capacity(names.len());
        for (fi, name) in metadata.file_infos.iter().zip(names) {
            lengths.push(fi.len);
            if fi.attrs.padding {
                files.push(None);
                continue;
            }
            files.push(Some(DiskFile {
                path: root.join(name),
                read: Handle::default(),
                write: Handle::default(),
                sparse: AtomicBool::new(false),
            }));
        }
        let disk = Arc::new(Self {
            root: root.to_path_buf(),
            info_hash,
            lengths,
            files,
        });
        track(&disk);
        Ok(disk)
    }

    fn file(&self, id: usize) -> Result<&DiskFile> {
        match self.files.get(id) {
            Some(Some(f)) => Ok(f),
            Some(None) => bail!("file {id} is a padding file"),
            None => bail!("no such file"),
        }
    }
}

fn sweep() {
    loop {
        std::thread::sleep(SWEEP_EVERY);
        let disks: Vec<Arc<Disk>> = {
            let mut v = DISKS.lock();
            v.retain(|d| d.strong_count() > 0);
            v.iter().filter_map(Weak::upgrade).collect()
        };
        let now = now_ms();
        for disk in disks {
            for f in disk.files.iter().flatten() {
                f.write.close_if_idle(now);
                f.read.close_if_idle(now);
            }
        }
    }
}

fn track(disk: &Arc<Disk>) {
    DISKS.lock().push(Arc::downgrade(disk));
    SWEEPER.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("torrent-files".into())
            .spawn(sweep);
    });
}

#[cfg(windows)]
fn read_exact_at(f: &File, mut offset: u64, mut buf: &mut [u8]) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        match f.seek_read(buf, offset)? {
            0 => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            n => {
                buf = &mut buf[n..];
                offset += n as u64;
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
fn write_all_at(f: &File, mut offset: u64, mut buf: &[u8]) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        match f.seek_write(buf, offset)? {
            0 => return Err(std::io::ErrorKind::WriteZero.into()),
            n => {
                buf = &buf[n..];
                offset += n as u64;
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
fn read_exact_at(f: &File, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(f, buf, offset)
}

#[cfg(unix)]
fn write_all_at(f: &File, offset: u64, buf: &[u8]) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(f, buf, offset)
}

#[cfg(windows)]
fn mark_sparse(f: &File) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE;
    use windows_sys::Win32::System::IO::DeviceIoControl;
    let mut returned = 0u32;
    unsafe {
        DeviceIoControl(
            f.as_raw_handle() as _,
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

#[cfg(not(windows))]
fn mark_sparse(_f: &File) {}

pub fn storage_factory() -> Option<BoxStorageFactory> {
    cfg!(windows).then(|| WindowsNamesFactory.clone_box())
}

fn with_suffix(path: &Path, n: usize) -> PathBuf {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let renamed = match name.rfind('.').filter(|&i| i > 0) {
        Some(i) => format!("{} ({n}){}", &name[..i], &name[i..]),
        None => format!("{name} ({n})"),
    };
    path.with_file_name(renamed)
}

fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

pub fn plan_paths(components: &[Vec<String>]) -> Vec<PathBuf> {
    let mapped: Vec<(PathBuf, bool)> = components
        .iter()
        .map(|parts| {
            let safe: Vec<String> = parts.iter().map(|p| windows_component(p)).collect();
            let changed = safe != *parts;
            (safe.iter().collect(), changed)
        })
        .collect();
    let mut out = vec![PathBuf::new(); mapped.len()];
    let mut seen = HashSet::new();
    for pass_changed in [false, true] {
        for (i, (path, changed)) in mapped.iter().enumerate() {
            if *changed != pass_changed {
                continue;
            }
            let mut candidate = path.clone();
            let mut n = 2;
            while !seen.insert(key(&candidate)) {
                candidate = with_suffix(path, n);
                n += 1;
            }
            out[i] = candidate;
        }
    }
    out
}

#[derive(Clone, Copy)]
struct WindowsNamesFactory;

impl StorageFactory for WindowsNamesFactory {
    type Storage = Box<dyn TorrentStorage>;

    fn create(
        &self,
        shared: &ManagedTorrentShared,
        metadata: &TorrentMetadata,
    ) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(WindowsNamesStorage {
            backend: Backend::Inner(Box::new(
                FilesystemStorageFactory::default().create(shared, metadata)?,
            )),
            files: Arc::default(),
            dirs: Arc::default(),
        }))
    }

    fn is_type_id(&self, type_id: TypeId) -> bool {
        type_id == TypeId::of::<FilesystemStorageFactory>() || type_id == TypeId::of::<Self>()
    }

    fn clone_box(&self) -> BoxStorageFactory {
        Box::new(*self)
    }
}

enum Backend {
    Inner(Box<dyn TorrentStorage>),
    Disk(Arc<Disk>),
}

struct WindowsNamesStorage {
    backend: Backend,
    files: Arc<Vec<PathBuf>>,
    dirs: Arc<HashMap<PathBuf, PathBuf>>,
}

impl WindowsNamesStorage {
    fn io(file_id: usize, e: std::io::Error, disk: &Disk) -> anyhow::Error {
        let name = disk
            .files
            .get(file_id)
            .and_then(|f| f.as_ref())
            .map(|f| f.path.display().to_string())
            .unwrap_or_default();
        anyhow::Error::new(e).context(name)
    }
}

impl TorrentStorage for WindowsNamesStorage {
    fn init(&mut self, shared: &ManagedTorrentShared, metadata: &TorrentMetadata) -> Result<()> {
        let components: Vec<Vec<String>> = metadata
            .info
            .iter_file_details()
            .map(|d| {
                d.filename
                    .iter_components()
                    .map(|c| c.into_owned())
                    .collect()
            })
            .collect();
        let planned = plan_paths(&components);
        let mut file_infos = metadata.file_infos.clone();
        let mut dirs = HashMap::new();
        for (fi, path) in file_infos.iter_mut().zip(&planned) {
            let mut raw = fi.relative_filename.parent();
            let mut safe = path.parent();
            while let (Some(r), Some(s)) = (raw, safe) {
                if r.as_os_str().is_empty() || s.as_os_str().is_empty() {
                    break;
                }
                dirs.entry(r.to_path_buf())
                    .or_insert_with(|| s.to_path_buf());
                raw = r.parent();
                safe = s.parent();
            }
            fi.relative_filename = path.clone();
        }
        let folder = FOLDERS
            .lock()
            .get(&shared.info_hash.as_string().to_ascii_lowercase())
            .cloned();
        match folder {
            Some(root) => {
                self.backend = Backend::Disk(Disk::open(
                    &root,
                    shared.info_hash.as_string().to_ascii_lowercase(),
                    metadata,
                    &planned,
                )?);
            }
            None => {
                let renamed = TorrentMetadata {
                    info: metadata.info.clone(),
                    torrent_bytes: metadata.torrent_bytes.clone(),
                    info_bytes: metadata.info_bytes.clone(),
                    file_infos,
                };
                let Backend::Inner(inner) = &mut self.backend else {
                    bail!("bug: storage was already set up");
                };
                inner.init(shared, &renamed)?;
            }
        }
        self.files = Arc::new(planned);
        self.dirs = Arc::new(dirs);
        Ok(())
    }

    fn pread_exact(&self, file_id: usize, offset: u64, buf: &mut [u8]) -> Result<()> {
        match &self.backend {
            Backend::Inner(inner) => inner.pread_exact(file_id, offset, buf),
            Backend::Disk(disk) => disk
                .file(file_id)?
                .read_at(offset, buf)
                .map_err(|e| Self::io(file_id, e, disk)),
        }
    }

    fn pwrite_all(&self, file_id: usize, offset: u64, buf: &[u8]) -> Result<()> {
        match &self.backend {
            Backend::Inner(inner) => inner.pwrite_all(file_id, offset, buf),
            Backend::Disk(disk) => disk
                .file(file_id)?
                .with_writer(|f| write_all_at(f, offset, buf))
                .map_err(|e| Self::io(file_id, e, disk)),
        }
    }

    fn pwrite_all_vectored(
        &self,
        file_id: usize,
        offset: u64,
        bufs: [IoSlice<'_>; 2],
    ) -> Result<usize> {
        match &self.backend {
            Backend::Inner(inner) => inner.pwrite_all_vectored(file_id, offset, bufs),
            Backend::Disk(disk) => disk
                .file(file_id)?
                .with_writer(|f| {
                    write_all_at(f, offset, &bufs[0])?;
                    write_all_at(f, offset + bufs[0].len() as u64, &bufs[1])?;
                    Ok(bufs[0].len() + bufs[1].len())
                })
                .map_err(|e| Self::io(file_id, e, disk)),
        }
    }

    fn remove_file(&self, file_id: usize, _filename: &Path) -> Result<()> {
        let path = self.files.get(file_id).context("no such file")?;
        match &self.backend {
            Backend::Inner(inner) => inner.remove_file(file_id, path),
            Backend::Disk(disk) => {
                let file = disk.file(file_id)?;
                file.close();
                match std::fs::remove_file(&file.path) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    other => Ok(other?),
                }
            }
        }
    }

    fn remove_directory_if_empty(&self, path: &Path) -> Result<()> {
        let safe = if path.as_os_str().is_empty() {
            path
        } else {
            match self.dirs.get(path) {
                Some(safe) => safe.as_path(),
                None => return Ok(()),
            }
        };
        match &self.backend {
            Backend::Inner(inner) => inner.remove_directory_if_empty(safe),
            Backend::Disk(disk) => {
                let dir = disk.root.join(safe);
                if !dir.is_dir() {
                    bail!("cannot remove dir: {dir:?} is not a directory");
                }
                if std::fs::read_dir(&dir)?.next().is_none() {
                    std::fs::remove_dir(&dir).with_context(|| format!("error removing {dir:?}"))?;
                }
                Ok(())
            }
        }
    }

    fn ensure_file_length(&self, file_id: usize, length: u64) -> Result<()> {
        match &self.backend {
            Backend::Inner(inner) => inner.ensure_file_length(file_id, length),
            Backend::Disk(disk) => {
                let file = disk.file(file_id)?;
                if std::fs::metadata(&file.path).is_ok_and(|m| m.len() == length) {
                    return Ok(());
                }
                file.with_writer(|f| f.set_len(length))
                    .map_err(|e| Self::io(file_id, e, disk))
            }
        }
    }

    fn take(&self) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(WindowsNamesStorage {
            backend: match &self.backend {
                Backend::Inner(inner) => Backend::Inner(inner.take()?),
                Backend::Disk(disk) => Backend::Disk(disk.clone()),
            },
            files: self.files.clone(),
            dirs: self.dirs.clone(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(v: &[&[&str]]) -> Vec<Vec<String>> {
        v.iter()
            .map(|p| p.iter().map(|s| s.to_string()).collect())
            .collect()
    }

    #[test]
    fn replaces_characters_windows_refuses() {
        assert_eq!(
            windows_component("Show: Episode 01.mkv"),
            "Show_ Episode 01.mkv"
        );
        assert_eq!(windows_component("a<b>c\"d|e?f*g"), "a_b_c_d_e_f_g");
        assert_eq!(windows_component("tab\there"), "tab_here");
        assert_eq!(windows_component("trailing. . "), "trailing");
        assert_eq!(windows_component("..."), "_");
        assert_eq!(windows_component("CON.txt"), "_CON.txt");
        assert_eq!(windows_component("nul"), "_nul");
        assert_eq!(windows_component("Console.txt"), "Console.txt");
    }

    #[test]
    fn keeps_valid_names_unchanged() {
        for name in [
            "Episode 01.mkv",
            "  double  spaces  .mkv",
            "Ünïcödé — 日本語.mp4",
            ".hidden",
            "a.b.c",
        ] {
            assert_eq!(windows_component(name), name);
        }
    }

    #[test]
    fn plans_unique_paths_and_keeps_existing_ones() {
        let planned = plan_paths(&parts(&[
            &["Season 1", "A: Pilot.mkv"],
            &["Season 1", "A_ Pilot.mkv"],
            &["Season 1", "A? Pilot.mkv"],
            &["Season: 2", "b.mkv"],
            &["README"],
            &["readme"],
        ]));
        let expect: Vec<PathBuf> = [
            vec!["Season 1", "A_ Pilot (2).mkv"],
            vec!["Season 1", "A_ Pilot.mkv"],
            vec!["Season 1", "A_ Pilot (3).mkv"],
            vec!["Season_ 2", "b.mkv"],
            vec!["README"],
            vec!["readme (2)"],
        ]
        .iter()
        .map(|p| p.iter().collect())
        .collect();
        assert_eq!(planned, expect);
    }

    #[cfg(windows)]
    fn replace_once(bytes: &mut [u8], from: &[u8], to: &[u8]) {
        assert_eq!(from.len(), to.len());
        let at = bytes
            .windows(from.len())
            .position(|w| w == from)
            .expect("pattern not found");
        bytes[at..at + to.len()].copy_from_slice(to);
    }

    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_peer_download_writes_real_files_under_windows_names() {
        use librqbit::{
            AddTorrent, AddTorrentOptions, ListenerMode, ListenerOptions, Session, SessionOptions,
        };

        let root = std::env::temp_dir().join(format!("mdm-peer-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let seed = root.join("seed").join("Pack");
        std::fs::create_dir_all(seed.join("Season_ 1")).unwrap();
        let video: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(seed.join("Season_ 1").join("Ep_ 1.bin"), &video).unwrap();
        std::fs::write(seed.join("readme.txt"), b"hello").unwrap();
        let created = crate::torrent::create_torrent_file(&seed, vec![], Some(16))
            .await
            .unwrap();
        let mut bytes = created.bytes.to_vec();
        replace_once(&mut bytes, b"9:Season_ 1", b"9:Season: 1");
        replace_once(&mut bytes, b"9:Ep_ 1.bin", b"9:Ep: 1.bin");

        let options = |listen: Option<ListenerOptions>| SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen,
            default_storage_factory: Some(WindowsNamesFactory.clone_box()),
            ..Default::default()
        };
        let seeder = Session::new_with_opts(
            root.join("seed"),
            options(Some(ListenerOptions {
                mode: ListenerMode::TcpOnly,
                listen_addr: "127.0.0.1:0".parse().unwrap(),
                enable_upnp_port_forwarding: false,
                ..Default::default()
            })),
        )
        .await
        .unwrap();
        let seeding = seeder
            .add_torrent(
                AddTorrent::from_bytes(bytes.clone()),
                Some(AddTorrentOptions {
                    overwrite: true,
                    output_folder: Some(seed.to_string_lossy().into_owned()),
                    ..Default::default()
                }),
            )
            .await
            .unwrap()
            .into_handle()
            .unwrap();
        let total = 300_005;
        for _ in 0..200 {
            if seeding.stats().progress_bytes == total {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(seeding.stats().progress_bytes, total);
        let addr = seeder.listen_addr().expect("the seeder listens");

        let leech = root.join("leech").join("Pack");
        remember_torrent_folder(&bytes, &leech);
        let leecher = Session::new_with_opts(root.join("leech"), options(None))
            .await
            .unwrap();
        let download = |leecher: Arc<Session>| {
            let bytes = bytes.clone();
            let leech = leech.clone();
            async move {
                let handle = leecher
                    .add_torrent(
                        AddTorrent::from_bytes(bytes),
                        Some(AddTorrentOptions {
                            overwrite: true,
                            output_folder: Some(leech.to_string_lossy().into_owned()),
                            initial_peers: Some(vec![addr]),
                            ..Default::default()
                        }),
                    )
                    .await
                    .unwrap()
                    .into_handle()
                    .unwrap();
                for _ in 0..600 {
                    if handle.stats().finished {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                let stats = handle.stats();
                assert_eq!(stats.error, None);
                assert!(stats.finished, "the download did not finish: {stats:?}");
                handle
            }
        };
        let handle = download(leecher.clone()).await;

        let mut names: Vec<String> = std::fs::read_dir(&leech)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["Season_ 1", "readme.txt"]);
        let episode = leech.join("Season_ 1").join("Ep_ 1.bin");
        assert_eq!(std::fs::metadata(&episode).unwrap().len(), 300_000);
        assert_eq!(std::fs::read(&episode).unwrap(), video);
        assert_eq!(std::fs::read(leech.join("readme.txt")).unwrap(), b"hello");

        tokio::time::sleep(IDLE_WRITER + std::time::Duration::from_secs(3)).await;
        opens_for_shared_reading(&episode).unwrap();
        {
            use std::os::windows::fs::FileExt;
            let f = OpenOptions::new().write(true).open(&episode).unwrap();
            f.seek_write(&[0xEE; 64], 150_000).unwrap();
        }
        let hash = handle.info_hash();
        drop(handle);
        leecher.delete(hash.into(), false).await.unwrap();
        let handle = download(leecher.clone()).await;
        assert_eq!(handle.stats().progress_bytes, total);
        assert_eq!(std::fs::read(&episode).unwrap(), video);

        leecher.stop().await;
        seeder.stop().await;
        std::fs::remove_dir_all(&root).ok();
    }

    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread")]
    async fn librqbit_uses_windows_names_for_checking_and_deleting() {
        use librqbit::{
            AddTorrent, AddTorrentOptions, Session, SessionOptions, SessionPersistenceConfig,
            TorrentStatsState,
        };

        let root = std::env::temp_dir().join(format!("mdm-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let pack = root.join("Pack");
        std::fs::create_dir_all(pack.join("Season_ 1")).unwrap();
        std::fs::write(pack.join("Season_ 1").join("Ep_ 1.bin"), vec![3u8; 70_000]).unwrap();
        std::fs::write(pack.join("readme.txt"), b"hello").unwrap();
        let created = crate::torrent::create_torrent_file(&pack, vec![], Some(16))
            .await
            .unwrap();
        let mut bytes = created.bytes.to_vec();
        replace_once(&mut bytes, b"9:Season_ 1", b"9:Season: 1");
        replace_once(&mut bytes, b"9:Ep_ 1.bin", b"9:Ep: 1.bin");

        remember_torrent_folder(&bytes, &pack);
        let state = root.join("state");
        let options = || SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: None,
            fastresume: true,
            persistence: Some(SessionPersistenceConfig::Json {
                folder: Some(state.clone()),
            }),
            default_storage_factory: Some(WindowsNamesFactory.clone_box()),
            ..Default::default()
        };
        let session = Session::new_with_opts(root.clone(), options())
            .await
            .unwrap();
        let handle = session
            .add_torrent(
                AddTorrent::from_bytes(bytes),
                Some(AddTorrentOptions {
                    paused: true,
                    overwrite: true,
                    output_folder: Some(pack.to_string_lossy().into_owned()),
                    ..Default::default()
                }),
            )
            .await
            .unwrap()
            .into_handle()
            .unwrap();
        let mut stats = handle.stats();
        for _ in 0..200 {
            if !matches!(stats.state, TorrentStatsState::Initializing { .. }) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            stats = handle.stats();
        }
        assert_eq!(stats.error, None);
        assert_eq!(stats.total_bytes, 70_005);
        assert_eq!(stats.progress_bytes, 70_005);
        let mut names: Vec<String> = std::fs::read_dir(&pack)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["Season_ 1", "readme.txt"]);

        let hash = handle.info_hash();
        drop(handle);
        session.stop().await;
        drop(session);
        FOLDERS.lock().remove(&hash.as_string());
        remember_session_folders(&state);
        assert_eq!(FOLDERS.lock().get(&hash.as_string()), Some(&pack));
        let session = Session::new_with_opts(root.clone(), options())
            .await
            .unwrap();
        let handle = session
            .get(hash.into())
            .expect("the torrent is restored after a restart");
        let mut stats = handle.stats();
        for _ in 0..200 {
            if !matches!(stats.state, TorrentStatsState::Initializing { .. }) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            stats = handle.stats();
        }
        assert_eq!(stats.error, None);
        assert_eq!(stats.progress_bytes, 70_005);

        session
            .delete(handle.info_hash().into(), true)
            .await
            .unwrap();
        assert!(!pack.join("Season_ 1").exists());
        assert!(!pack.join("readme.txt").exists());
        std::fs::remove_dir_all(&root).ok();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn files_left_out_of_a_torrent_are_not_created() {
        use librqbit::{AddTorrent, AddTorrentOptions, Session, SessionOptions, TorrentStatsState};

        let root = std::env::temp_dir().join(format!("mdm-skip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let source = root.join("source").join("Pack");
        std::fs::create_dir_all(source.join("Extras")).unwrap();
        std::fs::write(source.join("Extras").join("sample.bin"), vec![1u8; 30_000]).unwrap();
        std::fs::write(source.join("movie.bin"), vec![2u8; 40_000]).unwrap();
        let created = crate::torrent::create_torrent_file(&source, vec![], Some(16))
            .await
            .unwrap();
        let bytes = created.bytes.to_vec();
        let info = librqbit::torrent_from_bytes(&bytes).unwrap();
        let movie = info
            .info
            .data
            .files
            .as_ref()
            .unwrap()
            .iter()
            .position(|f| f.length == 40_000)
            .unwrap();

        let target = root.join("Pack");
        remember_torrent_folder(&bytes, &target);
        let session = Session::new_with_opts(
            root.clone(),
            SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                listen: None,
                persistence: None,
                default_storage_factory: Some(WindowsNamesFactory.clone_box()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let handle = session
            .add_torrent(
                AddTorrent::from_bytes(bytes),
                Some(AddTorrentOptions {
                    paused: true,
                    overwrite: true,
                    only_files: Some(vec![movie]),
                    output_folder: Some(target.to_string_lossy().into_owned()),
                    ..Default::default()
                }),
            )
            .await
            .unwrap()
            .into_handle()
            .unwrap();
        let mut stats = handle.stats();
        for _ in 0..200 {
            if !matches!(stats.state, TorrentStatsState::Initializing { .. }) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            stats = handle.stats();
        }
        assert_eq!(stats.error, None);
        assert!(target.join("movie.bin").is_file());
        assert!(!target.join("Extras").exists());

        session
            .delete(handle.info_hash().into(), true)
            .await
            .unwrap();
        assert!(!target.join("movie.bin").exists());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn file_handles_close_when_idle_and_reopen_on_use() {
        let dir = std::env::temp_dir().join(format!("mdm-handles-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("part.bin");
        std::fs::write(&path, [0u8; 16]).unwrap();
        let file = DiskFile {
            path: path.clone(),
            read: Handle::default(),
            write: Handle::default(),
            sparse: AtomicBool::new(false),
        };
        file.with_writer(|f| write_all_at(f, 4, b"abcd")).unwrap();
        let mut buf = [0u8; 4];
        file.read_at(4, &mut buf).unwrap();
        assert_eq!(&buf, b"abcd");
        assert!(file.write.is_open() && file.read.is_open());

        let now = now_ms();
        file.write.close_if_idle(now);
        assert!(file.write.is_open());
        file.write
            .close_if_idle(now + IDLE_WRITER.as_millis() as u64);
        file.read
            .close_if_idle(now + IDLE_WRITER.as_millis() as u64);
        assert!(!file.write.is_open() && !file.read.is_open());
        std::fs::remove_file(&path).unwrap_or_else(|e| panic!("still open: {e}"));

        std::fs::write(&path, [0u8; 16]).unwrap();
        file.with_writer(|f| write_all_at(f, 12, b"wxyz")).unwrap();
        file.read_at(12, &mut buf).unwrap();
        assert_eq!(&buf, b"wxyz");
        assert!(file.read_at(14, &mut buf).is_err());
        file.close();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn disk_relative_matches_the_storage_mapping() {
        let sep = std::path::MAIN_SEPARATOR;
        let name = format!("Season: 1{sep}A: Pilot.mkv");
        let path = disk_relative(&name);
        if cfg!(windows) {
            assert_eq!(path, PathBuf::from("Season_ 1").join("A_ Pilot.mkv"));
        } else {
            assert_eq!(path, PathBuf::from(&name));
        }
    }

    #[cfg(windows)]
    fn opens_for_shared_reading(path: &Path) -> std::io::Result<()> {
        use std::io::Read;
        use std::os::windows::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(path)?;
        let mut first = [0u8; 1];
        f.read_exact(&mut first)
    }

    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread")]
    async fn finished_files_open_in_other_programs_and_survive_a_recheck() {
        use librqbit::api::TorrentIdOrHash;
        use librqbit::{
            AddTorrent, AddTorrentOptions, Session, SessionOptions, SessionPersistenceConfig,
        };

        let root = std::env::temp_dir().join(format!("mdm-recheck-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let pack = root.join("data").join("Pack");
        std::fs::create_dir_all(pack.join("Season 1")).unwrap();
        let mut files = Vec::new();
        for (i, name) in ["Season 1/Ep 1.mkv", "Season 1/Ep 2.mkv", "poster.jpg"]
            .iter()
            .enumerate()
        {
            let data: Vec<u8> = (0..(3_000_000 + i as u32 * 77_777))
                .map(|b| (b.wrapping_mul(31).wrapping_add(i as u32)) as u8)
                .collect();
            std::fs::write(pack.join(name), &data).unwrap();
            files.push(pack.join(name));
        }
        let created = crate::torrent::create_torrent_file(&pack, vec![], Some(256))
            .await
            .unwrap();
        let hash = created.info_hash.clone();
        remember_folder(&hash, &pack);
        let state = root.join("state");
        let session = Session::new_with_opts(
            root.join("data"),
            SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                listen: None,
                fastresume: true,
                persistence: Some(SessionPersistenceConfig::Json {
                    folder: Some(state.clone()),
                }),
                default_storage_factory: Some(WindowsNamesFactory.clone_box()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let add = |session: Arc<Session>| {
            let bytes = created.bytes.clone();
            let pack = pack.clone();
            async move {
                let h = session
                    .add_torrent(
                        AddTorrent::from_bytes(bytes),
                        Some(AddTorrentOptions {
                            overwrite: true,
                            output_folder: Some(pack.to_string_lossy().into_owned()),
                            ..Default::default()
                        }),
                    )
                    .await
                    .unwrap()
                    .into_handle()
                    .unwrap();
                for _ in 0..400 {
                    if h.stats().finished {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                h
            }
        };
        let handle = add(session.clone()).await;
        let stats = handle.stats();
        assert!(stats.finished, "{stats:?}");
        tokio::time::sleep(IDLE_WRITER + std::time::Duration::from_secs(3)).await;
        for f in &files {
            opens_for_shared_reading(f)
                .unwrap_or_else(|e| panic!("{} is locked: {e}", f.display()));
        }
        session
            .delete(TorrentIdOrHash::parse(&hash).unwrap(), false)
            .await
            .unwrap();
        let handle = add(session.clone()).await;
        let stats = handle.stats();
        assert!(stats.finished, "after the recheck: {stats:?}");
        assert_eq!(stats.progress_bytes, stats.total_bytes);
        session.stop().await;
        drop(handle);
        std::fs::remove_dir_all(&root).ok();
    }
}
