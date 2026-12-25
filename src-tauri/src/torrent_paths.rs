use std::any::TypeId;
use std::collections::HashMap;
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

pub(crate) use crate::util::move_file;

mod names;

use names::key;
pub(crate) use names::with_suffix;
pub use names::{disk_relative, plan_paths};

const IDLE_WRITER: Duration = Duration::from_secs(10);
const SWEEP_EVERY: Duration = Duration::from_secs(2);
const LOOK_EVERY: Duration = Duration::from_secs(1);

static FOLDERS: LazyLock<Mutex<HashMap<String, PathBuf>>> = LazyLock::new(Mutex::default);
static RENAMES: LazyLock<Mutex<HashMap<String, HashMap<usize, PathBuf>>>> =
    LazyLock::new(Mutex::default);
static DISKS: LazyLock<Mutex<Vec<Weak<Disk>>>> = LazyLock::new(Mutex::default);
static SWEEPER: Once = Once::new();
static CLOCK: OnceLock<Instant> = OnceLock::new();
static PART_NAMES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static WITH_PART: LazyLock<Mutex<std::collections::HashSet<String>>> =
    LazyLock::new(Mutex::default);

pub const PART_EXTENSION: &str = ".!mdm";

pub fn set_part_names(on: bool) {
    PART_NAMES.store(on, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(test)]
static FORCED_PART: LazyLock<Mutex<std::collections::HashSet<String>>> =
    LazyLock::new(Mutex::default);

fn part_names_for(info_hash: &str) -> bool {
    #[cfg(test)]
    if FORCED_PART.lock().contains(info_hash) {
        return true;
    }
    let _ = info_hash;
    PART_NAMES.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn has_part_names(info_hash: &str) -> bool {
    WITH_PART.lock().contains(&info_hash.to_ascii_lowercase())
}

pub(crate) fn with_part_extension(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(PART_EXTENSION);
    PathBuf::from(s)
}

fn without_part_extension(path: &Path) -> Option<PathBuf> {
    let s = path.to_str()?;
    s.strip_suffix(PART_EXTENSION)
        .filter(|r| !r.is_empty())
        .map(PathBuf::from)
}

pub(crate) fn plan_part_names(
    root: &Path,
    planned: &mut [PathBuf],
    keep: &dyn Fn(usize) -> bool,
    new_files_too: bool,
) -> bool {
    let mut any = false;
    for (id, rel) in planned.iter_mut().enumerate() {
        if keep(id) {
            continue;
        }
        let done = root.join(&*rel);
        if !names::name_fits(&with_part_extension(rel))
            || done.exists()
            || !(new_files_too || with_part_extension(&done).exists())
        {
            continue;
        }
        *rel = with_part_extension(rel);
        any = true;
    }
    any
}

pub fn finish_part_names(info_hash: &str) -> Result<usize> {
    let disk = live_disk(info_hash)?;
    let mut done = 0;
    for file in disk.files.iter().flatten() {
        let old = file.path();
        let Some(new) = without_part_extension(&old) else {
            continue;
        };
        if new.exists() {
            bail!("{} already exists", new.display());
        }
        file.close();
        if old.exists() {
            move_file(&old, &new).with_context(|| format!("could not rename {}", old.display()))?;
        }
        *file.path.write() = new;
        done += 1;
    }
    WITH_PART.lock().remove(&info_hash.to_ascii_lowercase());
    Ok(done)
}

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
        .find(|d| d.root() == folder)
        .or_else(|| (disks.len() == 1).then(|| &disks[0]));
    let Some(disk) = disk else {
        return false;
    };
    for &id in file_ids {
        let (Some(Some(file)), Some(&len)) = (disk.files.get(id), disk.lengths.get(id)) else {
            continue;
        };
        if std::fs::metadata(file.path()).is_ok_and(|m| m.is_file() && m.len() == len) {
            continue;
        }
        if let Err(e) = file.with_writer(|f| f.set_len(len)) {
            tracing::warn!("could not set the size of {}: {e}", file.path().display());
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
    path: RwLock<PathBuf>,
    seen: AtomicU64,
    gone: AtomicBool,
    read: Handle,
    write: Handle,
    sparse: AtomicBool,
    len: u64,
}

static PREALLOCATE: AtomicBool = AtomicBool::new(false);

pub fn set_preallocate(on: bool) {
    PREALLOCATE.store(on, Ordering::Relaxed);
}

fn preallocate(file: &File, len: u64) -> std::io::Result<()> {
    if file.metadata()?.len() >= len {
        return Ok(());
    }
    fs4::fs_std::FileExt::allocate(file, len)?;
    if file.metadata()?.len() < len {
        file.set_len(len)?;
    }
    Ok(())
}

impl DiskFile {
    fn path(&self) -> PathBuf {
        self.path.read().clone()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        self.read.with(
            || File::open(self.path()),
            |f| read_exact_at(f, offset, buf),
        )
    }

    fn was_deleted(&self) -> std::io::Error {
        self.gone.store(true, Ordering::Relaxed);
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{}{}", librqbit::FILES_MISSING, self.path().display()),
        )
    }

    fn still_there(&self) -> std::io::Result<()> {
        let now = now_ms();
        if now.saturating_sub(self.seen.load(Ordering::Relaxed)) < LOOK_EVERY.as_millis() as u64 {
            return Ok(());
        }
        self.seen.store(now, Ordering::Relaxed);
        match std::fs::symlink_metadata(self.path()) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(self.was_deleted()),
            _ => Ok(()),
        }
    }

    fn with_writer<R>(&self, f: impl FnOnce(&File) -> std::io::Result<R>) -> std::io::Result<R> {
        if self.gone.load(Ordering::Relaxed) {
            return Err(self.was_deleted());
        }
        self.write.with(
            || {
                let path = self.path();
                if self.sparse.load(Ordering::Relaxed) && !path.exists() {
                    return Err(self.was_deleted());
                }
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                let file = OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(&path)?;
                if !self.sparse.swap(true, Ordering::Relaxed) {
                    if PREALLOCATE.load(Ordering::Relaxed) && self.len > 0 {
                        if let Err(e) = preallocate(&file, self.len) {
                            tracing::warn!("could not reserve space for {}: {e}", path.display());
                            mark_sparse(&file);
                        }
                    } else {
                        mark_sparse(&file);
                    }
                }
                self.seen.store(now_ms(), Ordering::Relaxed);
                Ok(file)
            },
            |file| {
                self.still_there()?;
                f(file)
            },
        )
    }

    fn close(&self) {
        self.write.close();
        self.read.close();
    }
}

struct Disk {
    root: RwLock<PathBuf>,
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
                path: RwLock::new(root.join(name)),
                seen: AtomicU64::new(0),
                gone: AtomicBool::new(false),
                read: Handle::default(),
                write: Handle::default(),
                sparse: AtomicBool::new(false),
                len: fi.len,
            }));
        }
        let disk = Arc::new(Self {
            root: RwLock::new(root.to_path_buf()),
            info_hash,
            lengths,
            files,
        });
        track(&disk);
        Ok(disk)
    }

    fn root(&self) -> PathBuf {
        self.root.read().clone()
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
    Some(
        WindowsNamesFactory {
            windows_names: cfg!(windows),
        }
        .clone_box(),
    )
}

pub fn planned_files(torrent: &[u8]) -> Result<Vec<(PathBuf, u64)>> {
    let t = librqbit::torrent_from_bytes(torrent)?;
    let info = t.info.data.validate()?;
    let (components, lengths): (Vec<Vec<String>>, Vec<u64>) = info
        .iter_file_details()
        .map(|d| {
            let parts = d.filename.iter_components().map(|c| c.into_owned());
            (parts.collect(), d.len)
        })
        .unzip();
    let mut paths: Vec<PathBuf> = if cfg!(windows) {
        plan_paths(&components)
    } else {
        components
            .iter()
            .map(|parts| parts.iter().map(|p| names::fitting(p)).collect())
            .collect()
    };
    let renames = RENAMES.lock();
    for (&id, path) in renames
        .get(&t.info_hash.as_string().to_ascii_lowercase())
        .into_iter()
        .flatten()
    {
        if let Some(slot) = paths.get_mut(id) {
            slot.clone_from(path);
        }
    }
    Ok(paths.into_iter().zip(lengths).collect())
}

pub fn remember_renames(info_hash: &str, renames: HashMap<usize, PathBuf>) {
    let key = info_hash.to_ascii_lowercase();
    let mut all = RENAMES.lock();
    if renames.is_empty() {
        all.remove(&key);
    } else {
        all.insert(key, renames);
    }
}

pub fn renames_of(info_hash: &str) -> std::collections::BTreeMap<usize, String> {
    RENAMES
        .lock()
        .get(&info_hash.to_ascii_lowercase())
        .map(|m| {
            m.iter()
                .map(|(k, v)| (*k, v.to_string_lossy().replace('\\', "/")))
                .collect()
        })
        .unwrap_or_default()
}

fn live_disk(info_hash: &str) -> Result<Arc<Disk>> {
    let info_hash = info_hash.to_ascii_lowercase();
    DISKS
        .lock()
        .iter()
        .filter_map(Weak::upgrade)
        .find(|d| d.info_hash == info_hash)
        .context("the torrent's files are not open; start the torrent once and try again")
}

fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(any(windows, target_os = "macos")) {
        key(a) == key(b)
    } else {
        a == b
    }
}

pub(crate) fn remove_empty_dirs(mut dir: Option<&Path>, stop: &Path) {
    while let Some(d) = dir {
        if d == stop || !d.starts_with(stop) {
            break;
        }
        if std::fs::remove_dir(d).is_err() {
            break;
        }
        dir = d.parent();
    }
}

pub fn rename_file(info_hash: &str, file_id: usize, relative: &Path) -> Result<PathBuf> {
    if relative.as_os_str().is_empty()
        || relative.is_absolute()
        || relative
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        bail!("the new name is not a valid file name");
    }
    let disk = live_disk(info_hash)?;
    let file = disk.file(file_id)?;
    let root = disk.root();
    let old = file.path();
    let new = root.join(relative);
    if same_path(&old, &new) && old == new {
        return Ok(new);
    }
    if !same_path(&old, &new) && new.exists() {
        bail!("{} already exists", new.display());
    }
    if disk
        .files
        .iter()
        .flatten()
        .any(|f| !std::ptr::eq(f, file) && same_path(&f.path(), &new))
    {
        bail!("another file of this torrent already has that name");
    }
    file.close();
    if old.exists() {
        move_file(&old, &new).with_context(|| format!("could not rename {}", old.display()))?;
        remove_empty_dirs(old.parent(), &root);
    }
    *file.path.write() = new.clone();
    RENAMES
        .lock()
        .entry(info_hash.to_ascii_lowercase())
        .or_default()
        .insert(file_id, relative.to_path_buf());
    Ok(new)
}

pub fn move_root(info_hash: &str, new_root: &Path) -> Result<()> {
    let disk = live_disk(info_hash)?;
    let old_root = disk.root();
    if same_path(&old_root, new_root) && old_root == new_root {
        return Ok(());
    }
    let mut plan = Vec::new();
    for f in disk.files.iter().flatten() {
        let old = f.path();
        let Ok(rel) = old.strip_prefix(&old_root) else {
            bail!("{} is outside the torrent's folder", old.display());
        };
        let new = new_root.join(rel);
        if !same_path(&old, &new) && new.exists() && old.exists() {
            bail!("{} already exists", new.display());
        }
        plan.push((f, old, new));
    }
    for (f, _, _) in &plan {
        f.close();
    }
    let mut moved: Vec<(&DiskFile, PathBuf, PathBuf)> = Vec::new();
    for (f, old, new) in plan {
        if old.exists() {
            if let Err(e) = move_file(&old, &new) {
                for (back, from, to) in moved.iter().rev() {
                    let _ = move_file(to, from);
                    *back.path.write() = from.clone();
                }
                return Err(
                    anyhow::Error::new(e).context(format!("could not move {}", old.display()))
                );
            }
            remove_empty_dirs(old.parent(), &old_root);
        }
        *f.path.write() = new.clone();
        moved.push((f, old, new));
    }
    if old_root.is_dir() && std::fs::read_dir(&old_root).is_ok_and(|mut d| d.next().is_none()) {
        let _ = std::fs::remove_dir(&old_root);
    }
    *disk.root.write() = new_root.to_path_buf();
    remember_folder(info_hash, new_root);
    Ok(())
}

#[derive(Clone, Copy)]
struct WindowsNamesFactory {
    windows_names: bool,
}

impl StorageFactory for WindowsNamesFactory {
    type Storage = Box<dyn TorrentStorage>;

    fn create(
        &self,
        shared: &ManagedTorrentShared,
        metadata: &TorrentMetadata,
    ) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(WindowsNamesStorage {
            windows_names: self.windows_names,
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
    windows_names: bool,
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
            .map(|f| f.path().display().to_string())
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
        let mut planned = if self.windows_names {
            plan_paths(&components)
        } else {
            components
                .iter()
                .map(|parts| parts.iter().map(|p| names::fitting(p)).collect::<PathBuf>())
                .collect()
        };
        if let Some(renames) = RENAMES
            .lock()
            .get(&shared.info_hash.as_string().to_ascii_lowercase())
        {
            for (&id, path) in renames {
                if let Some(slot) = planned.get_mut(id) {
                    *slot = path.clone();
                }
            }
        }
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
        let hash = shared.info_hash.as_string().to_ascii_lowercase();
        if let Some(root) = &folder {
            let renamed: std::collections::HashSet<usize> = RENAMES
                .lock()
                .get(&hash)
                .map(|r| r.keys().copied().collect())
                .unwrap_or_default();
            let on = part_names_for(&hash);
            if plan_part_names(root, &mut planned, &|id| renamed.contains(&id), on) {
                WITH_PART.lock().insert(hash.clone());
            }
        }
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
                match std::fs::remove_file(file.path()) {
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
                let dir = disk.root().join(safe);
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
                if std::fs::metadata(file.path()).is_ok_and(|m| m.len() == length) {
                    return Ok(());
                }
                file.with_writer(|f| f.set_len(length))
                    .map_err(|e| Self::io(file_id, e, disk))
            }
        }
    }

    fn take(&self) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(WindowsNamesStorage {
            windows_names: self.windows_names,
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
mod tests;
