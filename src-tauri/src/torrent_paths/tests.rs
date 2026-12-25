use super::names::windows_component;
use super::*;

fn received(torrent: &librqbit::ManagedTorrent) -> u64 {
    match torrent.live() {
        Some(_) => torrent.stats().progress_bytes,
        None => 0,
    }
}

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
        default_storage_factory: Some(
            WindowsNamesFactory {
                windows_names: true,
            }
            .clone_box(),
        ),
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
        default_storage_factory: Some(
            WindowsNamesFactory {
                windows_names: true,
            }
            .clone_box(),
        ),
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
async fn files_damaged_while_the_app_was_closed_are_not_taken_for_whole() {
    use librqbit::{
        AddTorrent, AddTorrentOptions, Session, SessionOptions, SessionPersistenceConfig,
        TorrentStatsState,
    };

    let root = std::env::temp_dir().join(format!("mdm-damaged-{}", uuid::Uuid::new_v4()));
    let pack = root.join("Pack");
    std::fs::create_dir_all(&pack).unwrap();
    for i in 0..3u8 {
        std::fs::write(pack.join(format!("{i}.bin")), vec![i + 1; 400_000]).unwrap();
    }
    let created = crate::torrent::create_torrent_file(&pack, vec![], Some(16))
        .await
        .unwrap();
    remember_torrent_folder(&created.bytes, &pack);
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
        default_storage_factory: Some(
            WindowsNamesFactory {
                windows_names: true,
            }
            .clone_box(),
        ),
        ..Default::default()
    };
    async fn checked(handle: &Arc<librqbit::ManagedTorrent>) -> u64 {
        for _ in 0..200 {
            let stats = handle.stats();
            assert_eq!(stats.error, None);
            if !matches!(stats.state, TorrentStatsState::Initializing { .. }) {
                return stats.progress_bytes;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("the check did not end");
    }

    let session = Session::new_with_opts(root.clone(), options())
        .await
        .unwrap();
    let handle = session
        .add_torrent(
            AddTorrent::from_bytes(created.bytes.clone()),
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
    assert_eq!(checked(&handle).await, 1_200_000);
    let hash = handle.info_hash();
    drop(handle);
    session.stop().await;
    drop(session);

    for (damage, left) in [(false, 1_200_000), (true, 1_200_000 - 16_384)] {
        if damage {
            let mut data = std::fs::read(pack.join("1.bin")).unwrap();
            data[100] ^= 0xff;
            std::fs::write(pack.join("1.bin"), data).unwrap();
        }
        let session = Session::new_with_opts(root.clone(), options())
            .await
            .unwrap();
        let handle = session.get(hash.into()).expect("the torrent is restored");
        assert_eq!(checked(&handle).await, left);
        session.stop().await;
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn preallocating_reserves_the_whole_file_once() {
    let dir = std::env::temp_dir().join(format!("mdm-prealloc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("big.bin");
    let file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .read(true)
        .open(&path)
        .unwrap();
    preallocate(&file, 3_000_000).unwrap();
    assert_eq!(file.metadata().unwrap().len(), 3_000_000);
    write_all_at(&file, 2_999_996, b"tail").unwrap();
    preallocate(&file, 1_000).unwrap();
    assert_eq!(
        file.metadata().unwrap().len(),
        3_000_000,
        "a smaller size never shrinks the file"
    );
    drop(file);
    let data = std::fs::read(&path).unwrap();
    assert_eq!(&data[2_999_996..], b"tail");
    assert!(data[..2_999_996].iter().all(|b| *b == 0));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn part_names_are_planned_only_where_safe() {
    let root = std::env::temp_dir().join(format!("mdm-partplan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("d")).unwrap();
    std::fs::write(root.join("done.bin"), b"x").unwrap();
    std::fs::write(root.join("d").join("half.bin.!mdm"), b"x").unwrap();
    let names = || {
        vec![
            PathBuf::from("done.bin"),
            PathBuf::from("d").join("half.bin"),
            PathBuf::from("new.bin"),
            PathBuf::from("kept.bin"),
        ]
    };
    let mut on = names();
    assert!(plan_part_names(&root, &mut on, &|id| id == 3, true));
    assert_eq!(
        on[0],
        PathBuf::from("done.bin"),
        "a finished file keeps its name"
    );
    assert_eq!(on[1], PathBuf::from("d").join("half.bin.!mdm"));
    assert_eq!(on[2], PathBuf::from("new.bin.!mdm"));
    assert_eq!(
        on[3],
        PathBuf::from("kept.bin"),
        "a renamed file keeps the name it was given"
    );
    let mut off = names();
    assert!(plan_part_names(&root, &mut off, &|_| false, false));
    assert_eq!(
        off[1],
        PathBuf::from("d").join("half.bin.!mdm"),
        "an unfinished file is found with the setting off"
    );
    assert_eq!(off[2], PathBuf::from("new.bin"));
    assert_eq!(
        without_part_extension(Path::new("a.bin.!mdm")),
        Some(PathBuf::from("a.bin"))
    );
    assert_eq!(without_part_extension(Path::new(".!mdm")), None);
    assert_eq!(without_part_extension(Path::new("a.bin")), None);
    std::fs::remove_dir_all(&root).ok();
}

static ENCRYPTION_TESTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn seeder_for_test(
    root: &Path,
    size: u32,
    upload_bps: u32,
) -> (
    Arc<librqbit::Session>,
    Arc<librqbit::ManagedTorrent>,
    Vec<u8>,
    Vec<u8>,
    std::net::SocketAddr,
) {
    use librqbit::limits::LimitsConfig;
    use librqbit::{
        AddTorrent, AddTorrentOptions, ListenerMode, ListenerOptions, Session, SessionOptions,
    };
    let seed = root.join("seed").join("Data");
    std::fs::create_dir_all(&seed).unwrap();
    let data: Vec<u8> = (0..size).map(|i| (i % 227) as u8).collect();
    std::fs::write(seed.join("data.bin"), &data).unwrap();
    std::fs::write(seed.join("note.txt"), b"seeded").unwrap();
    let bytes = crate::torrent::create_torrent_file(&seed, vec![], Some(16))
        .await
        .unwrap()
        .bytes
        .to_vec();
    let session = Session::new_with_opts(
        root.join("seed"),
        SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: Some(ListenerOptions {
                mode: ListenerMode::TcpOnly,
                listen_addr: "127.0.0.1:0".parse().unwrap(),
                enable_upnp_port_forwarding: false,
                ..Default::default()
            }),
            ratelimits: LimitsConfig {
                upload_bps: std::num::NonZeroU32::new(upload_bps),
                download_bps: None,
            },
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let handle = session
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
    for _ in 0..400 {
        if handle.stats().finished {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert!(handle.stats().finished);
    let addr = session.listen_addr().expect("the seeder listens");
    (session, handle, bytes, data, addr)
}

async fn leecher_for_test(
    dir: &Path,
    bytes: &[u8],
    addr: std::net::SocketAddr,
) -> (Arc<librqbit::Session>, Arc<librqbit::ManagedTorrent>) {
    use librqbit::{AddTorrent, AddTorrentOptions, Session, SessionOptions};
    let session = Session::new_with_opts(
        dir.to_path_buf(),
        SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let handle = session
        .add_torrent(
            AddTorrent::from_bytes(bytes.to_vec()),
            Some(AddTorrentOptions {
                overwrite: true,
                output_folder: Some(dir.join("Data").to_string_lossy().into_owned()),
                initial_peers: Some(vec![addr]),
                ..Default::default()
            }),
        )
        .await
        .unwrap()
        .into_handle()
        .unwrap();
    (session, handle)
}

async fn wait_finished(handle: &Arc<librqbit::ManagedTorrent>, secs: u64) -> bool {
    for _ in 0..secs * 20 {
        if handle.stats().finished {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    false
}

#[tokio::test(flavor = "multi_thread")]
async fn every_encryption_mode_still_downloads() {
    let _guard = ENCRYPTION_TESTS.lock().await;
    for (name, mode) in [
        ("require", librqbit::ENCRYPTION_REQUIRE),
        ("off", librqbit::ENCRYPTION_OFF),
        ("allow", librqbit::ENCRYPTION_ALLOW),
    ] {
        librqbit::set_encryption_mode(mode);
        let root = std::env::temp_dir().join(format!("mdm-enc-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (seeder, _seeding, bytes, data, addr) =
            seeder_for_test(&root, 700_000, 50_000_000).await;
        let (a, ha) = leecher_for_test(&root.join("a"), &bytes, addr).await;
        assert!(wait_finished(&ha, 40).await, "{name}: {:?}", ha.stats());
        assert_eq!(
            std::fs::read(root.join("a").join("Data").join("data.bin")).unwrap(),
            data,
            "{name}"
        );
        a.stop().await;
        seeder.stop().await;
        std::fs::remove_dir_all(&root).ok();
    }
    librqbit::set_encryption_mode(librqbit::ENCRYPTION_ALLOW);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_leechers_finish_from_one_seeder() {
    let root = std::env::temp_dir().join(format!("mdm-plain-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (seeder, _seeding, bytes, data, addr) = seeder_for_test(&root, 1_500_000, 50_000_000).await;
    let (a, ha) = leecher_for_test(&root.join("a"), &bytes, addr).await;
    let (b, hb) = leecher_for_test(&root.join("b"), &bytes, addr).await;
    assert!(wait_finished(&ha, 60).await, "{:?}", ha.stats());
    assert!(wait_finished(&hb, 60).await, "{:?}", hb.stats());
    assert_eq!(
        std::fs::read(root.join("b").join("Data").join("data.bin")).unwrap(),
        data
    );
    a.stop().await;
    b.stop().await;
    seeder.stop().await;
    std::fs::remove_dir_all(&root).ok();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_without_dht_pex_and_lsd_still_downloads_from_its_known_peers() {
    let root = std::env::temp_dir().join(format!("mdm-sources-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (seeder, seeding, bytes, data, addr) = seeder_for_test(&root, 900_000, 0).await;
    let id = seeding.info_hash();
    librqbit::set_sources_off(
        id.0,
        librqbit::SourcesOff {
            dht: true,
            pex: true,
            lsd: true,
        },
    );
    let (a, ha) = leecher_for_test(&root.join("a"), &bytes, addr).await;
    let done = wait_finished(&ha, 40).await;
    librqbit::set_sources_off(id.0, Default::default());
    assert!(done, "{:?}", ha.stats());
    assert_eq!(
        std::fs::read(root.join("a").join("Data").join("data.bin")).unwrap(),
        data
    );
    a.stop().await;
    seeder.stop().await;
    std::fs::remove_dir_all(&root).ok();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ssl_torrent_downloads_only_over_ssl() {
    use crate::hostile_tests::pem;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let root = std::env::temp_dir().join(format!("mdm-ssl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let certs = root.join("certs");
    std::fs::create_dir_all(&certs).unwrap();
    let mut root_params = rcgen::CertificateParams::default();
    root_params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    let root_key = rcgen::KeyPair::generate().unwrap();
    let root_cert = root_params.self_signed(&root_key).unwrap();
    std::fs::write(certs.join("ca.pem"), pem("CERTIFICATE", root_cert.der())).unwrap();
    let issuer = rcgen::Issuer::new(root_params, root_key);
    for name in ["a", "b"] {
        let key = rcgen::KeyPair::generate().unwrap();
        let cert = rcgen::CertificateParams::new(vec!["*".to_string()])
            .unwrap()
            .signed_by(&key, &issuer)
            .unwrap();
        std::fs::write(
            certs.join(format!("{name}.pem")),
            pem("CERTIFICATE", cert.der()),
        )
        .unwrap();
        std::fs::write(
            certs.join(format!("{name}.key")),
            pem("PRIVATE KEY", &key.serialize_der()),
        )
        .unwrap();
    }
    let (seeder, _plain, plain_bytes, data, plain_addr) = seeder_for_test(&root, 700_000, 0).await;
    let info = crate::trackers::info_bytes(&plain_bytes).unwrap();
    let ca = std::fs::read(certs.join("ca.pem")).unwrap();
    let mut bytes = b"d4:info".to_vec();
    bytes.extend_from_slice(&info[..info.len() - 1]);
    bytes.extend_from_slice(format!("8:ssl-cert{}:", ca.len()).as_bytes());
    bytes.extend_from_slice(&ca);
    bytes.extend_from_slice(b"ee");
    let seeding = seeder
        .add_torrent(
            librqbit::AddTorrent::from_bytes(bytes.clone()),
            Some(librqbit::AddTorrentOptions {
                overwrite: true,
                output_folder: Some(
                    root.join("seed")
                        .join("Data")
                        .to_string_lossy()
                        .into_owned(),
                ),
                ..Default::default()
            }),
        )
        .await
        .unwrap()
        .into_handle()
        .unwrap();
    assert!(wait_finished(&seeding, 20).await);
    let hash = seeding.info_hash().as_string();
    assert_eq!(crate::torrent_ssl::state(&hash), Some(false));
    let port = seeder.start_ssl_listener(0).await.unwrap();
    let ssl_addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));

    let (first, leech) = leecher_for_test(&root.join("none"), &bytes, ssl_addr).await;
    assert!(
        !wait_finished(&leech, 2).await,
        "it downloaded without a certificate"
    );
    first.stop().await;

    let store = root.join("ssl");
    let wrong =
        crate::torrent_ssl::install(&store, &hash, &certs.join("a.pem"), &certs.join("b.key"));
    assert!(wrong.is_err(), "a key of another certificate was taken");
    crate::torrent_ssl::install(&store, &hash, &certs.join("a.pem"), &certs.join("a.key")).unwrap();
    assert_eq!(crate::torrent_ssl::state(&hash), Some(true));
    let saved = std::fs::read_to_string(store.join(format!("{hash}.json"))).unwrap();
    assert_eq!(cfg!(windows), !saved.contains("PRIVATE KEY"));

    let mut hello = vec![19u8];
    hello.extend_from_slice(b"BitTorrent protocol");
    hello.extend_from_slice(&[0; 8]);
    hello.extend_from_slice(&seeding.info_hash().0);
    hello.extend_from_slice(b"-XX0000-abcdefghijkl");
    for addr in [plain_addr, ssl_addr] {
        let mut raw = tokio::net::TcpStream::connect(addr).await.unwrap();
        raw.write_all(&hello).await.unwrap();
        let mut answer = Vec::new();
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(12),
            raw.read_to_end(&mut answer),
        )
        .await;
        assert!(
            !answer.starts_with(b"\x13BitTorrent"),
            "a plain peer was answered on {addr}"
        );
    }

    let _ = librqbit::set_ssl_credentials(seeding.info_hash().0, None);
    assert_eq!(crate::torrent_ssl::state(&hash), Some(false));
    crate::torrent_ssl::load_all(&store);
    assert_eq!(crate::torrent_ssl::state(&hash), Some(true));

    let to = root.join("leech");
    let (second, leech) = leecher_for_test(&to, &bytes, ssl_addr).await;
    assert!(wait_finished(&leech, 40).await, "{:?}", leech.stats());
    assert_eq!(
        std::fs::read(to.join("Data").join("data.bin")).unwrap(),
        data
    );
    second.stop().await;
    crate::torrent_ssl::remove(&store, &hash);
    assert!(!store.join(format!("{hash}.json")).exists());
    seeder.stop().await;
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test(flavor = "multi_thread")]
async fn peers_find_each_other_through_the_embedded_tracker() {
    use librqbit::{
        AddTorrent, AddTorrentOptions, ListenerMode, ListenerOptions, Session, SessionOptions,
    };
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_env("MDM_TEST_LOG"))
        .with_test_writer()
        .try_init();
    let root = std::env::temp_dir().join(format!("mdm-etrk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let swarms = Arc::new(parking_lot::Mutex::new(
        crate::tracker_server::Swarms::default(),
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let app = crate::tracker_server::router(swarms.clone())
        .into_make_service_with_connect_info::<std::net::SocketAddr>();
    let server = tokio::spawn(async move { axum::serve(listener, app).await });
    let seed = root.join("seed").join("Data");
    std::fs::create_dir_all(&seed).unwrap();
    let data: Vec<u8> = (0..900_000u32).map(|i| (i % 241) as u8).collect();
    std::fs::write(seed.join("data.bin"), &data).unwrap();
    let bytes = crate::torrent::create_torrent_file(
        &seed,
        vec![format!("http://127.0.0.1:{port}/announce")],
        Some(16),
    )
    .await
    .unwrap()
    .bytes
    .to_vec();
    let session = |dir: std::path::PathBuf| async move {
        let free = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        Session::new_with_opts(
            dir,
            SessionOptions {
                dht: None,
                disable_local_service_discovery: true,
                listen: Some(ListenerOptions {
                    mode: ListenerMode::TcpOnly,
                    listen_addr: std::net::SocketAddr::from(([127, 0, 0, 1], free)),
                    announce_port: Some(free),
                    enable_upnp_port_forwarding: false,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap()
    };
    let seeder = session(root.join("seed")).await;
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
    assert!(wait_finished(&seeding, 20).await);
    for _ in 0..100 {
        if swarms.lock().counts().1 > 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(
        swarms.lock().counts(),
        (1, 1),
        "the seeder announced itself"
    );
    let id = seeding.info_hash();
    let mut next = None;
    for _ in 0..100 {
        next = librqbit_tracker_comms::next_announce(&id);
        if next.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let next = next.expect("the next announce time is known");
    assert!(
        next.as_secs() > 1000,
        "the tracker asked for 1800 s, got {next:?}"
    );
    let before = swarms.lock().announces;
    assert!(librqbit_tracker_comms::reannounce(&id));
    let mut again = false;
    for _ in 0..100 {
        if swarms.lock().announces > before {
            again = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(again, "a forced reannounce reached the tracker");
    let leecher = session(root.join("leech")).await;
    let leeching = leecher
        .add_torrent(
            AddTorrent::from_bytes(bytes),
            Some(AddTorrentOptions {
                overwrite: true,
                output_folder: Some(
                    root.join("leech")
                        .join("Data")
                        .to_string_lossy()
                        .into_owned(),
                ),
                ..Default::default()
            }),
        )
        .await
        .unwrap()
        .into_handle()
        .unwrap();
    assert!(wait_finished(&leeching, 60).await, "{:?}", leeching.stats());
    assert_eq!(
        std::fs::read(root.join("leech").join("Data").join("data.bin")).unwrap(),
        data
    );
    leecher.stop().await;
    seeder.stop().await;
    server.abort();
    std::fs::remove_dir_all(&root).ok();
}

#[tokio::test(flavor = "multi_thread")]
async fn removed_trackers_are_no_longer_announced_to() {
    use librqbit::{AddTorrent, AddTorrentOptions, Session, SessionOptions};
    let root = std::env::temp_dir().join(format!("mdm-trk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let data = root.join("Data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("a.bin"), vec![7u8; 40_000]).unwrap();
    let keep = "udp://keep.invalid:1337/announce";
    let gone = "udp://gone.invalid:1337/announce";
    let bytes = crate::torrent::create_torrent_file(
        &data,
        vec![keep.to_string(), gone.to_string()],
        Some(16),
    )
    .await
    .unwrap()
    .bytes
    .to_vec();
    let session = Session::new_with_opts(
        root.clone(),
        SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: None,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let h = session
        .add_torrent(
            AddTorrent::from_bytes(bytes),
            Some(AddTorrentOptions {
                overwrite: true,
                paused: true,
                output_folder: Some(data.to_string_lossy().into_owned()),
                ..Default::default()
            }),
        )
        .await
        .unwrap()
        .into_handle()
        .unwrap();
    let names = |h: &Arc<librqbit::ManagedTorrent>| {
        let mut v: Vec<String> = h
            .announced_trackers()
            .iter()
            .map(|u| u.to_string())
            .collect();
        v.sort();
        v
    };
    assert_eq!(names(&h), vec![gone.to_string(), keep.to_string()]);
    let skip: std::collections::HashSet<url::Url> = [url::Url::parse(gone).unwrap()].into();
    assert!(
        h.set_skipped_trackers(skip.clone()),
        "the first change is reported"
    );
    assert!(
        !h.set_skipped_trackers(skip),
        "setting the same list again changes nothing"
    );
    assert_eq!(names(&h), vec![keep.to_string()]);
    assert!(h.set_skipped_trackers(Default::default()));
    assert_eq!(
        names(&h).len(),
        2,
        "a tracker added back is announced to again"
    );
    session.stop().await;
    std::fs::remove_dir_all(&root).ok();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_banned_peer_is_dropped_and_not_let_back_in() {
    let root = std::env::temp_dir().join(format!("mdm-ban-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (seeder, seeding, bytes, _data, addr) = seeder_for_test(&root, 6_000_000, 300_000).await;
    let (a, ha) = leecher_for_test(&root.join("a"), &bytes, addr).await;
    for _ in 0..100 {
        if received(&ha) > 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(
        received(&ha) > 0,
        "the peer starts downloading before the ban"
    );
    seeder.set_banned_ips(["127.0.0.1".parse().unwrap()]);
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let live = seeding.live().unwrap();
    assert_eq!(
        live.stats_snapshot().peer_stats.live,
        0,
        "the banned peer is disconnected"
    );
    let before = ha.stats().progress_bytes;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    assert_eq!(
        ha.stats().progress_bytes,
        before,
        "nothing more arrives after the ban"
    );
    assert!(!ha.stats().finished);
    seeder.set_banned_ips([]);
    a.stop().await;
    seeder.stop().await;
    std::fs::remove_dir_all(&root).ok();
}

#[tokio::test(flavor = "multi_thread")]
async fn one_upload_slot_serves_one_peer_at_a_time_and_both_finish() {
    let root = std::env::temp_dir().join(format!("mdm-slots-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (seeder, seeding, bytes, data, addr) = seeder_for_test(&root, 3_000_000, 1_000_000).await;
    seeding.set_upload_slots(1);
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let (a, ha) = leecher_for_test(&root.join("a"), &bytes, addr).await;
    let (b, hb) = leecher_for_test(&root.join("b"), &bytes, addr).await;
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let (pa, pb) = (ha.stats().progress_bytes, hb.stats().progress_bytes);
    assert!(
        (pa > 0) != (pb > 0),
        "only one peer is served while there is one slot: {pa} and {pb}"
    );
    assert!(wait_finished(&ha, 60).await, "{:?}", ha.stats());
    assert!(
        wait_finished(&hb, 60).await,
        "the waiting peer gets the slot later: {:?}",
        hb.stats()
    );
    assert_eq!(
        std::fs::read(root.join("a").join("Data").join("data.bin")).unwrap(),
        data
    );
    assert_eq!(
        std::fs::read(root.join("b").join("Data").join("data.bin")).unwrap(),
        data
    );
    a.stop().await;
    b.stop().await;
    seeder.stop().await;
    std::fs::remove_dir_all(&root).ok();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_super_seeding_seeder_still_delivers_the_whole_torrent() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_env("MDM_TEST_LOG"))
        .with_test_writer()
        .try_init();
    let root = std::env::temp_dir().join(format!("mdm-super-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (seeder, seeding, bytes, data, addr) = seeder_for_test(&root, 1_500_000, 50_000_000).await;
    seeding.set_super_seed(true);
    let (a, ha) = leecher_for_test(&root.join("a"), &bytes, addr).await;
    let (b, hb) = leecher_for_test(&root.join("b"), &bytes, addr).await;
    assert!(wait_finished(&ha, 90).await, "{:?}", ha.stats());
    assert!(wait_finished(&hb, 90).await, "{:?}", hb.stats());
    assert_eq!(
        std::fs::read(root.join("a").join("Data").join("data.bin")).unwrap(),
        data
    );
    assert_eq!(
        std::fs::read(root.join("b").join("Data").join("data.bin")).unwrap(),
        data
    );
    a.stop().await;
    b.stop().await;
    seeder.stop().await;
    std::fs::remove_dir_all(&root).ok();
}

#[tokio::test(flavor = "multi_thread")]
async fn unfinished_files_carry_an_extension_until_done_even_across_a_restart() {
    use librqbit::limits::LimitsConfig;
    use librqbit::{
        AddTorrent, AddTorrentOptions, ListenerMode, ListenerOptions, Session, SessionOptions,
        TorrentStatsState,
    };

    let root = std::env::temp_dir().join(format!("mdm-part-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let seed = root.join("seed").join("Pack");
    std::fs::create_dir_all(seed.join("Disc 1")).unwrap();
    let movie: Vec<u8> = (0..3_000_000u32).map(|i| (i % 239) as u8).collect();
    let extra: Vec<u8> = (0..1_000_000u32).map(|i| (i % 233) as u8).collect();
    std::fs::write(seed.join("Disc 1").join("movie.bin"), &movie).unwrap();
    std::fs::write(seed.join("extra.bin"), &extra).unwrap();
    let created = crate::torrent::create_torrent_file(&seed, vec![], Some(16))
        .await
        .unwrap();
    let bytes = created.bytes.to_vec();
    let total = 4_000_000u64;
    let factory = || {
        Some(
            WindowsNamesFactory {
                windows_names: cfg!(windows),
            }
            .clone_box(),
        )
    };
    let seeder = Session::new_with_opts(
        root.join("seed"),
        SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: Some(ListenerOptions {
                mode: ListenerMode::TcpOnly,
                listen_addr: "127.0.0.1:0".parse().unwrap(),
                enable_upnp_port_forwarding: false,
                ..Default::default()
            }),
            ratelimits: LimitsConfig {
                upload_bps: std::num::NonZeroU32::new(1_000_000),
                download_bps: None,
            },
            default_storage_factory: factory(),
            ..Default::default()
        },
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
    for _ in 0..400 {
        if seeding.stats().progress_bytes == total {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(seeding.stats().progress_bytes, total);
    let addr = seeder.listen_addr().expect("the seeder listens");
    let hash = seeding.info_hash().as_string().to_ascii_lowercase();
    assert!(!has_part_names(&hash));

    let got = root.join("got").join("Pack");
    remember_torrent_folder(&bytes, &got);
    FORCED_PART.lock().insert(hash.clone());
    let leecher_options = || SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        listen: None,
        default_storage_factory: factory(),
        ..Default::default()
    };
    let add = |paused: bool| AddTorrentOptions {
        paused,
        overwrite: true,
        output_folder: Some(got.to_string_lossy().into_owned()),
        initial_peers: Some(vec![addr]),
        ..Default::default()
    };
    let leecher = Session::new_with_opts(root.join("got"), leecher_options())
        .await
        .unwrap();
    let handle = leecher
        .add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(add(false)))
        .await
        .unwrap()
        .into_handle()
        .unwrap();
    for _ in 0..400 {
        if received(&handle) > 300_000 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert!(has_part_names(&hash));
    leecher.pause(&handle).await.unwrap();
    let halfway = handle.stats().progress_bytes;
    assert!(halfway > 0 && halfway < total, "{halfway}");
    assert!(!got.join("Disc 1").join("movie.bin").exists());
    assert!(!got.join("extra.bin").exists());
    assert!(
        got.join("Disc 1").join("movie.bin.!mdm").exists() || got.join("extra.bin.!mdm").exists(),
        "the unfinished files carry the extension"
    );
    drop(handle);
    leecher
        .delete(librqbit::api::TorrentIdOrHash::parse(&hash).unwrap(), false)
        .await
        .unwrap();
    leecher.stop().await;

    FORCED_PART.lock().remove(&hash);
    WITH_PART.lock().remove(&hash);
    remember_folder(&hash, &got);
    let again = Session::new_with_opts(root.join("got"), leecher_options())
        .await
        .unwrap();
    let handle = again
        .add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(add(true)))
        .await
        .unwrap()
        .into_handle()
        .unwrap();
    for _ in 0..400 {
        if !matches!(handle.stats().state, TorrentStatsState::Initializing { .. }) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let resumed = handle.stats().progress_bytes;
    assert!(
        resumed + 64 * 1024 >= halfway,
        "the unfinished files are found with the setting off: {resumed} of {halfway}"
    );
    assert!(has_part_names(&hash));
    again.unpause(&handle).await.unwrap();
    for _ in 0..600 {
        if handle.stats().finished {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let stats = handle.stats();
    assert_eq!(stats.error, None);
    assert!(stats.finished, "{stats:?}");
    again.pause(&handle).await.unwrap();
    assert_eq!(finish_part_names(&hash).unwrap(), 2);
    assert!(!has_part_names(&hash));
    assert_eq!(
        std::fs::read(got.join("Disc 1").join("movie.bin")).unwrap(),
        movie
    );
    assert_eq!(std::fs::read(got.join("extra.bin")).unwrap(), extra);
    assert!(!got.join("Disc 1").join("movie.bin.!mdm").exists());
    assert!(!got.join("extra.bin.!mdm").exists());
    again.unpause(&handle).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(
        handle.stats().error,
        None,
        "seeding goes on from the final names"
    );
    assert_eq!(handle.stats().progress_bytes, total);

    again.stop().await;
    seeder.stop().await;
    std::fs::remove_dir_all(&root).ok();
}

#[tokio::test(flavor = "multi_thread")]
async fn files_renamed_and_moved_halfway_finish_correctly_and_survive_a_restart() {
    use librqbit::limits::LimitsConfig;
    use librqbit::{
        AddTorrent, AddTorrentOptions, ListenerMode, ListenerOptions, Session, SessionOptions,
        TorrentStatsState,
    };

    let root = std::env::temp_dir().join(format!("mdm-move-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let seed = root.join("seed").join("Pack");
    std::fs::create_dir_all(seed.join("Disc 1")).unwrap();
    let movie: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    let extra: Vec<u8> = (0..1_000_000u32).map(|i| (i % 241) as u8).collect();
    std::fs::write(seed.join("Disc 1").join("movie.bin"), &movie).unwrap();
    std::fs::write(seed.join("extra.bin"), &extra).unwrap();
    let created = crate::torrent::create_torrent_file(&seed, vec![], Some(16))
        .await
        .unwrap();
    let bytes = created.bytes.to_vec();
    let info = librqbit::torrent_from_bytes(&bytes).unwrap();
    let movie_id = info
        .info
        .data
        .files
        .as_ref()
        .unwrap()
        .iter()
        .position(|f| f.length == 3_000_000)
        .unwrap();
    let total = 4_000_000u64;
    let factory = || {
        Some(
            WindowsNamesFactory {
                windows_names: cfg!(windows),
            }
            .clone_box(),
        )
    };
    let seeder = Session::new_with_opts(
        root.join("seed"),
        SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: Some(ListenerOptions {
                mode: ListenerMode::TcpOnly,
                listen_addr: "127.0.0.1:0".parse().unwrap(),
                enable_upnp_port_forwarding: false,
                ..Default::default()
            }),
            ratelimits: LimitsConfig {
                upload_bps: std::num::NonZeroU32::new(1_000_000),
                download_bps: None,
            },
            default_storage_factory: factory(),
            ..Default::default()
        },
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
    for _ in 0..400 {
        if seeding.stats().progress_bytes == total {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(seeding.stats().progress_bytes, total);
    let addr = seeder.listen_addr().expect("the seeder listens");

    let first = root.join("first").join("Pack");
    remember_torrent_folder(&bytes, &first);
    let leecher_options = || SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        listen: None,
        default_storage_factory: factory(),
        ..Default::default()
    };
    let leecher = Session::new_with_opts(root.join("first"), leecher_options())
        .await
        .unwrap();
    let handle = leecher
        .add_torrent(
            AddTorrent::from_bytes(bytes.clone()),
            Some(AddTorrentOptions {
                overwrite: true,
                output_folder: Some(first.to_string_lossy().into_owned()),
                initial_peers: Some(vec![addr]),
                ..Default::default()
            }),
        )
        .await
        .unwrap()
        .into_handle()
        .unwrap();
    for _ in 0..400 {
        if received(&handle) > 300_000 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let halfway = handle.stats().progress_bytes;
    assert!(halfway > 0 && halfway < total, "{halfway}");
    let hash = handle.info_hash().as_string();

    leecher.pause(&handle).await.unwrap();
    let renamed = PathBuf::from("Renamed").join("film.bin");
    rename_file(&hash, movie_id, &renamed).unwrap();
    assert!(!first.join("Disc 1").exists());
    assert!(
        rename_file(&hash, 1 - movie_id, &renamed).is_err(),
        "two files of a torrent cannot get the same name"
    );
    assert!(rename_file(&hash, movie_id, Path::new("../outside.bin")).is_err());
    let second = root.join("second").join("Pack 2");
    let deeper = first.join("inside");
    move_root(&hash, &deeper).unwrap();
    assert!(deeper.join(&renamed).exists() && !first.join("Renamed").exists());
    move_root(&hash, &second).unwrap();
    leecher.set_output_folder(&handle, second.clone()).await;
    assert!(
        !deeper.exists(),
        "the old folder is removed when it is empty"
    );
    leecher.unpause(&handle).await.unwrap();
    for _ in 0..600 {
        if handle.stats().finished {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let stats = handle.stats();
    assert_eq!(stats.error, None);
    assert!(stats.finished, "{stats:?}");
    assert_eq!(std::fs::read(second.join(&renamed)).unwrap(), movie);
    assert_eq!(std::fs::read(second.join("extra.bin")).unwrap(), extra);
    assert_eq!(handle.output_folder(), second);
    assert_eq!(
        renames_of(&hash).get(&movie_id).map(String::as_str),
        Some("Renamed/film.bin")
    );

    let kept = renames_of(&hash);
    drop(handle);
    leecher
        .delete(librqbit::api::TorrentIdOrHash::parse(&hash).unwrap(), false)
        .await
        .unwrap();
    leecher.stop().await;
    RENAMES.lock().clear();
    remember_renames(
        &hash,
        kept.iter().map(|(k, v)| (*k, PathBuf::from(v))).collect(),
    );
    remember_folder(&hash, &second);
    let again = Session::new_with_opts(root.join("second"), leecher_options())
        .await
        .unwrap();
    let handle = again
        .add_torrent(
            AddTorrent::from_bytes(bytes.clone()),
            Some(AddTorrentOptions {
                paused: true,
                overwrite: true,
                output_folder: Some(second.to_string_lossy().into_owned()),
                ..Default::default()
            }),
        )
        .await
        .unwrap()
        .into_handle()
        .unwrap();
    for _ in 0..400 {
        if !matches!(handle.stats().state, TorrentStatsState::Initializing { .. }) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(handle.stats().error, None);
    assert_eq!(
        handle.stats().progress_bytes,
        total,
        "the renamed files are found after a restart"
    );
    assert!(
        !second.join("Disc 1").exists(),
        "no file is downloaded again under the old name"
    );

    again.stop().await;
    seeder.stop().await;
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
            default_storage_factory: Some(
                WindowsNamesFactory {
                    windows_names: true,
                }
                .clone_box(),
            ),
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
        path: RwLock::new(path.clone()),
        seen: AtomicU64::new(0),
        gone: AtomicBool::new(false),
        read: Handle::default(),
        write: Handle::default(),
        sparse: AtomicBool::new(false),
        len: 16,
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

#[cfg(unix)]
#[test]
fn a_file_deleted_while_it_is_written_is_noticed() {
    let dir = std::env::temp_dir().join(format!("mdm-deleted-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("part.bin");
    let file = DiskFile {
        path: RwLock::new(path.clone()),
        seen: AtomicU64::new(0),
        gone: AtomicBool::new(false),
        read: Handle::default(),
        write: Handle::default(),
        sparse: AtomicBool::new(false),
        len: 16,
    };
    let write = || file.with_writer(|f| write_all_at(f, 4, b"abcd"));
    write().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    std::thread::sleep(LOOK_EVERY + Duration::from_millis(50));
    let why = write().unwrap_err().to_string();
    assert!(why.contains(librqbit::FILES_MISSING), "{why}");
    file.close();
    assert!(write().is_err());
    assert!(!dir.exists());
}

#[test]
fn a_file_deleted_between_two_writes_is_not_made_again_with_holes() {
    let dir = std::env::temp_dir().join(format!("mdm-holes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("part.bin");
    let file = DiskFile {
        path: RwLock::new(path.clone()),
        seen: AtomicU64::new(0),
        gone: AtomicBool::new(false),
        read: Handle::default(),
        write: Handle::default(),
        sparse: AtomicBool::new(false),
        len: 16,
    };
    file.with_writer(|f| write_all_at(f, 0, b"abcd")).unwrap();
    file.close();
    std::fs::remove_file(&path).unwrap();
    let why = file
        .with_writer(|f| write_all_at(f, 4, b"efgh"))
        .unwrap_err()
        .to_string();
    assert!(why.contains(librqbit::FILES_MISSING), "{why}");
    assert!(!path.exists());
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
            default_storage_factory: Some(
                WindowsNamesFactory {
                    windows_names: true,
                }
                .clone_box(),
            ),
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
        opens_for_shared_reading(f).unwrap_or_else(|e| panic!("{} is locked: {e}", f.display()));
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

#[test]
fn names_too_long_for_the_disk_are_shortened() {
    let short = "ş".repeat(120) + ".mkv";
    assert_eq!(names::fitting(&short), short);
    let one = names::fitting(&("ş".repeat(300) + " 1.mkv"));
    let two = names::fitting(&("ş".repeat(300) + " 2.mkv"));
    assert_ne!(one, two);
    assert_eq!(one, names::fitting(&("ş".repeat(300) + " 1.mkv")));
    for name in [&one, &two] {
        assert!(name.ends_with(".mkv"), "{name}");
        assert!(name.len() + PART_EXTENSION.len() <= 255 || cfg!(windows));
        assert!(names::name_fits(Path::new(name)));
    }
    let path = disk_relative(&format!("{}/{}.txt", "д".repeat(260), "a".repeat(400)));
    assert_eq!(path.iter().count(), 2);
    let dir = std::env::temp_dir().join(format!("mdm-long-{}", std::process::id()));
    std::fs::create_dir_all(dir.join(path.parent().unwrap())).unwrap();
    std::fs::write(dir.join(&path), b"x").unwrap();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_unfinished_name_that_would_be_too_long_stays_plain() {
    let dir = std::env::temp_dir().join(format!("mdm-longpart-{}", std::process::id()));
    let mut planned = vec![PathBuf::from("a".repeat(253)), PathBuf::from("b.bin")];
    plan_part_names(&dir, &mut planned, &|_| false, true);
    assert_eq!(planned[0], PathBuf::from("a".repeat(253)));
    assert_eq!(planned[1], with_part_extension(Path::new("b.bin")));
}
