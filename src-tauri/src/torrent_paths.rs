use std::any::TypeId;
use std::collections::{HashMap, HashSet};
use std::io::IoSlice;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use librqbit::storage::filesystem::FilesystemStorageFactory;
use librqbit::storage::{BoxStorageFactory, StorageFactory, TorrentStorage};
use librqbit::{ManagedTorrentShared, TorrentMetadata};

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
            inner: Box::new(FilesystemStorageFactory::default().create(shared, metadata)?),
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

struct WindowsNamesStorage {
    inner: Box<dyn TorrentStorage>,
    files: Arc<Vec<PathBuf>>,
    dirs: Arc<HashMap<PathBuf, PathBuf>>,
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
        let renamed = TorrentMetadata {
            info: metadata.info.clone(),
            torrent_bytes: metadata.torrent_bytes.clone(),
            info_bytes: metadata.info_bytes.clone(),
            file_infos,
        };
        self.inner.init(shared, &renamed)?;
        self.files = Arc::new(planned);
        self.dirs = Arc::new(dirs);
        Ok(())
    }

    fn pread_exact(&self, file_id: usize, offset: u64, buf: &mut [u8]) -> Result<()> {
        self.inner.pread_exact(file_id, offset, buf)
    }

    fn pwrite_all(&self, file_id: usize, offset: u64, buf: &[u8]) -> Result<()> {
        self.inner.pwrite_all(file_id, offset, buf)
    }

    fn pwrite_all_vectored(
        &self,
        file_id: usize,
        offset: u64,
        bufs: [IoSlice<'_>; 2],
    ) -> Result<usize> {
        self.inner.pwrite_all_vectored(file_id, offset, bufs)
    }

    fn remove_file(&self, file_id: usize, _filename: &Path) -> Result<()> {
        let path = self.files.get(file_id).context("no such file")?;
        self.inner.remove_file(file_id, path)
    }

    fn remove_directory_if_empty(&self, path: &Path) -> Result<()> {
        if path.as_os_str().is_empty() {
            return self.inner.remove_directory_if_empty(path);
        }
        match self.dirs.get(path) {
            Some(safe) => self.inner.remove_directory_if_empty(safe),
            None => Ok(()),
        }
    }

    fn ensure_file_length(&self, file_id: usize, length: u64) -> Result<()> {
        self.inner.ensure_file_length(file_id, length)
    }

    fn take(&self) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(WindowsNamesStorage {
            inner: self.inner.take()?,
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
        let leecher = Session::new_with_opts(root.join("leech"), options(None))
            .await
            .unwrap();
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
}
