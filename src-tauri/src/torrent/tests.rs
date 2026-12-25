use super::*;

#[test]
fn content_layout_decides_the_torrent_folder() {
    let d = Path::new("dl");
    assert_eq!(output_for(d, "Pack", true, 0), (d.join("Pack"), true));
    assert_eq!(
        output_for(d, "film.mkv", false, 0),
        (d.to_path_buf(), false)
    );
    assert_eq!(
        output_for(d, "film.mkv", false, LAYOUT_SUBFOLDER),
        (d.join("film"), true)
    );
    assert_eq!(
        output_for(d, ".hidden", false, LAYOUT_SUBFOLDER),
        (d.join(".hidden"), true)
    );
    assert_eq!(
        output_for(d, "Pack", true, LAYOUT_SUBFOLDER),
        (d.join("Pack"), true)
    );
    assert_eq!(
        output_for(d, "Pack", true, LAYOUT_NO_SUBFOLDER),
        (d.to_path_buf(), false)
    );
    assert_eq!(
        output_for(d, "film.mkv", false, LAYOUT_NO_SUBFOLDER),
        (d.to_path_buf(), false)
    );
    assert_eq!(layout_code("subfolder"), LAYOUT_SUBFOLDER);
    assert_eq!(layout_code("nosubfolder"), LAYOUT_NO_SUBFOLDER);
    assert_eq!(layout_code("original"), 0);
    assert_eq!(layout_code("anything else"), 0);
}

#[test]
fn a_slow_torrent_names_what_to_change() {
    fn facts() -> SlowFacts {
        SlowFacts {
            speed: 20_000,
            peers: 1,
            limit: None,
            upload_limit: None,
            peer_limit: 100,
            trackers_off: false,
            no_trackers: false,
            silent_trackers: false,
            dht_off: false,
            seeds: Some(3),
        }
    }
    let reason = |change: &dyn Fn(&mut SlowFacts)| {
        let mut f = facts();
        change(&mut f);
        slow_reason(&f)
    };
    assert_eq!(reason(&|_| {}), SlowReason::Few);
    assert_eq!(reason(&|f| f.limit = Some(25_000)), SlowReason::Limit);
    assert_eq!(reason(&|f| f.limit = Some(900_000)), SlowReason::Few);
    assert_eq!(reason(&|f| f.trackers_off = true), SlowReason::TrackersOff);
    assert_eq!(reason(&|f| f.silent_trackers = true), SlowReason::Trackers);
    assert_eq!(reason(&|f| f.no_trackers = true), SlowReason::Trackers);
    assert_eq!(reason(&|f| f.dht_off = true), SlowReason::DhtOff);
    assert_eq!(reason(&|f| f.seeds = Some(0)), SlowReason::NoSeeds);
    assert_eq!(
        reason(&|f| f.upload_limit = Some(1024)),
        SlowReason::UploadLimit
    );
    assert_eq!(
        reason(&|f| {
            f.peers = 10;
            f.peer_limit = 10;
        }),
        SlowReason::PeerLimit
    );
    assert_eq!(
        reason(&|f| {
            f.peers = 40;
            f.silent_trackers = true;
        }),
        SlowReason::Few
    );
}

#[test]
fn reads_the_public_tracker_list() {
    let list = trackers::parse_list(
        "udp://a.example:1337/announce

not a tracker
udp://a.example:1337/announce
https://b.example/announce
",
    );
    assert_eq!(
        list,
        vec![
            "udp://a.example:1337/announce".to_string(),
            "https://b.example/announce".to_string()
        ]
    );
}

#[test]
fn counts_pieces_that_are_still_arriving() {
    let gb = 1_000_000_000;
    assert_eq!(progress_with_unchecked(0, 208 * gb, false, 0), 0);
    assert_eq!(
        progress_with_unchecked(0, 208 * gb, false, 40_000_000),
        40_000_000
    );
    assert_eq!(
        progress_with_unchecked(5 * gb, 208 * gb, false, 20_000_000),
        5 * gb + 20_000_000
    );
    assert_eq!(progress_with_unchecked(0, 1000, false, 5000), 1000);
    assert_eq!(progress_with_unchecked(1000, 1000, true, 5000), 1000);
}

pub(in crate::torrent) struct Rng(u64);

impl Rng {
    pub(in crate::torrent) fn new(seed: u64) -> Self {
        Self((seed ^ 0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len() as u64) as usize]
    }

    pub(in crate::torrent) fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| (self.next() >> 24) as u8).collect()
    }
}

fn test_seed() -> u64 {
    std::env::var("MULTRON_TORRENT_SEED")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1)
        })
}

#[test]
fn the_shown_speed_is_the_average_of_the_last_seconds() {
    let start = Instant::now();
    let mut rate = Rate::default();
    let mut total = 0;
    let mut shown = Vec::new();
    for step in 0..80u64 {
        total += if step % 4 == 0 { 2_000_000 } else { 0 };
        let now = start + Duration::from_millis(250 * step);
        shown.push(rate.add(now, total, 0).0);
    }
    let steady = &shown[24..];
    let (low, high) = (steady.iter().min().unwrap(), steady.iter().max().unwrap());
    assert!(*low >= 1_500_000 && *high <= 2_500_000, "{low} {high}");
    let end = start + Duration::from_millis(250 * 80);
    assert_eq!(rate.add(end, 10, 0), (0, 0));
    assert_eq!(
        rate.add(end + Duration::from_secs(1), 1_000_010, 500_000),
        (1_000_000, 500_000)
    );
    let idle = (2..9).map(|s| rate.add(end + Duration::from_secs(s), 1_000_010, 500_000).0);
    assert_eq!(idle.last(), Some(0));
}

#[tokio::test]
async fn a_closed_peer_does_not_stop_the_udp_socket() {
    use librqbit_dualstack_sockets::{BindOpts, UdpSocket};
    let closed = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let sock = UdpSocket::bind_udp("127.0.0.1:0".parse().unwrap(), BindOpts::default()).unwrap();
    for _ in 0..3 {
        sock.send_to(b"hello", closed).await.unwrap();
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let other = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    other
        .send_to(b"still here", sock.bind_addr())
        .await
        .unwrap();
    let mut buf = [0u8; 64];
    let got = tokio::time::timeout(Duration::from_secs(5), sock.recv_from(&mut buf))
        .await
        .unwrap();
    assert_eq!(got.unwrap().0, 10);
}

pub(in crate::torrent) fn quiet_config(base: &Path) -> EngineConfig {
    EngineConfig {
        default_dir: base.join("downloads"),
        state_dir: base.join("state"),
        port: 0,
        dht: false,
        upnp: false,
        utp: false,
        lsd: false,
        ipv4_only: true,
        peer_limit: 20,
        download_kbps: 0,
        upload_kbps: 0,
        trackers: Vec::new(),
        proxy: String::new(),
        proxy_only: true,
        bind_interface: String::new(),
        blocklist: None,
        allowlist: None,
        disable_trackers: true,
        hide_client: false,
        scrape: false,
        public_trackers: false,
        tracker_parallel: 0,
        i2p: None,
        i2p_mixed: false,
        webtorrent: false,
        stun: String::new(),
        tcp: true,
        dht_nodes: Vec::new(),
        max_checking: 3,
        check_tracker_cert: true,
        guard_trackers: false,
        filter_trackers: false,
        announce_ip: String::new(),
        tracker_url: String::new(),
    }
}

fn online_config(base: &Path) -> EngineConfig {
    let mut cfg = quiet_config(base);
    cfg.dht = true;
    cfg.disable_trackers = false;
    cfg.public_trackers = true;
    cfg.peer_limit = 100;
    cfg
}

struct Planned {
    rel: PathBuf,
    data: Vec<u8>,
}

fn plan_files(rng: &mut Rng, multi: bool, piece: u64) -> Vec<Planned> {
    const NAMES: [&str; 8] = [
        "readme.txt",
        "Ses Kaydı 01.mp3",
        "ünïcode şğı.bin",
        "日本語 ファイル.dat",
        "a b c.iso",
        "data.part",
        "notes (1).md",
        "x",
    ];
    const DIRS: [&str; 5] = ["", "Disc 1", "extras/sub dir", "ç/ğ", "deep/a/b/c"];
    let count = if multi { 1 + rng.below(10) } else { 1 };
    let mut budget: u64 = 8_000_000;
    let mut files = Vec::new();
    for i in 0..count {
        let mut size = match rng.below(7) {
            0 => 0,
            1 => 1 + rng.below(4095),
            2 => piece - 1,
            3 => piece,
            4 => piece + 1,
            5 => piece * (1 + rng.below(4)) + rng.below(piece),
            _ => rng.below(1_500_000),
        };
        if size > budget {
            size = rng.below(4096);
        }
        budget = budget.saturating_sub(size);
        let name = format!("{i:02} {}", rng.pick(&NAMES));
        let rel = if multi {
            Path::new(rng.pick(&DIRS)).join(name)
        } else {
            PathBuf::from(name)
        };
        files.push(Planned {
            rel,
            data: rng.bytes(size as usize),
        });
    }
    if files.iter().all(|f| f.data.is_empty()) {
        let len = 1 + rng.below(piece * 2) as usize;
        files[0].data = rng.bytes(len);
    }
    files
}

fn same_name(a: &str, b: &Path) -> bool {
    a.replace('\\', "/") == b.to_string_lossy().replace('\\', "/")
}

async fn run_case(
    rng: &mut Rng,
    seeder: &TorrentEngine,
    leecher: &TorrentEngine,
    port: u16,
    dir: &Path,
    ctx: &str,
) {
    let hard = std::env::var("MULTRON_TORRENT_HARD").is_ok_and(|v| v == "1");
    let multi = hard || rng.chance(70);
    let piece_kib = if hard {
        1024
    } else {
        *rng.pick(&[16u32, 32, 64, 128, 256, 1024])
    };
    let files = plan_files(rng, multi, piece_kib as u64 * 1024);
    let shared = dir.join("shared");
    let fetched = dir.join("fetched");
    let content_name = format!("Torrent {} çğ", rng.below(1_000_000));
    let content = if multi {
        shared.join(&content_name)
    } else {
        shared.join(&files[0].rel)
    };
    for f in &files {
        let path = if multi {
            content.join(&f.rel)
        } else {
            content.clone()
        };
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &f.data).unwrap();
    }
    std::fs::create_dir_all(&fetched).unwrap();
    let created = create_torrent_file(&content, Vec::new(), Some(piece_kib))
        .await
        .unwrap_or_else(|e| panic!("{ctx}: creating the torrent failed: {e:#}"));
    let torrent = dir.join("case.torrent");
    std::fs::write(&torrent, &created.bytes).unwrap();
    let hash = created.info_hash.clone();
    let seeded = seeder
        .add(
            &TorrentSource::File(torrent),
            None,
            &shared,
            None,
            false,
            Vec::new(),
        )
        .await
        .unwrap_or_else(|e| panic!("{ctx}: the seeder could not add the torrent: {e:#}"));
    let plan: Vec<String> = files
        .iter()
        .map(|f| format!("{} {}", f.rel.display(), f.data.len()))
        .collect();
    let check = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        let snap = seeder.snapshot(&hash);
        if snap.as_ref().is_some_and(|s| s.finished) {
            break;
        }
        assert!(
            std::time::Instant::now() < check,
            "{ctx}: the seeder did not finish checking its own files ({piece_kib} KiB pieces, files {plan:?}, listed {:?}, state {:?})",
            seeded.files.iter().map(|f| (f.name.clone(), f.length)).collect::<Vec<_>>(),
            snap.map(|s| (s.state, s.progress, s.total, s.error))
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    let listed: Vec<String> = seeded.files.iter().map(|f| f.name.clone()).collect();
    let index: Vec<Option<usize>> = seeded
        .files
        .iter()
        .map(|tf| files.iter().position(|f| same_name(&tf.name, &f.rel)))
        .collect();
    for f in files.iter().filter(|f| !f.data.is_empty()) {
        assert!(
            seeded.files.iter().any(|tf| same_name(&tf.name, &f.rel)),
            "{ctx}: {} is missing from the torrent, which lists {listed:?}",
            f.rel.display()
        );
    }

    let n = seeded.files.len();
    let mut only: Option<Vec<usize>> = None;
    if n > 1 && (hard || rng.chance(40)) {
        let mut pick: Vec<usize> = (0..n).filter(|_| rng.chance(50)).collect();
        if !pick.iter().any(|&i| seeded.files[i].length > 0) {
            if let Some(i) = (0..n).find(|&i| seeded.files[i].length > 0) {
                pick.push(i);
                pick.sort_unstable();
            }
        }
        only = Some(pick);
    }
    let widen = only.is_some() && (hard || rng.chance(50));
    let pause = hard || rng.chance(50);
    let wanted: Vec<usize> = match (&only, widen) {
        (Some(o), false) => o.clone(),
        _ => (0..n).collect(),
    };
    let output = if multi {
        fetched.join(&content_name)
    } else {
        fetched.clone()
    };
    let out_path = |i: usize| output.join(&seeded.files[i].name);

    let mut corrupted = None;
    let damageable: Vec<usize> = wanted
        .iter()
        .copied()
        .filter(|&i| seeded.files[i].length > 0 && index[i].is_some())
        .collect();
    if !damageable.is_empty() && rng.chance(35) {
        let i = *rng.pick(&damageable);
        let mut bad = files[index[i].unwrap()].data.clone();
        let how = rng.below(3);
        match how {
            0 => {
                for _ in 0..1 + rng.below(8) {
                    let at = rng.below(bad.len() as u64) as usize;
                    bad[at] ^= 0x5a;
                }
            }
            1 => bad.truncate(rng.below(bad.len() as u64) as usize),
            _ => {
                let len = 1 + rng.below(5000) as usize;
                let extra = rng.bytes(len);
                bad.extend(extra);
            }
        }
        let path = out_path(i);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &bad).unwrap();
        corrupted = Some((i, ["changed bytes", "cut short", "too long"][how as usize]));
    }
    println!(
        "{ctx}: {} files ({} bytes), {piece_kib} KiB pieces, selected {only:?}, widen {widen}, pause {pause}, damaged {corrupted:?}",
        n,
        files.iter().map(|f| f.data.len()).sum::<usize>()
    );

    if pause || widen {
        leecher.apply_limits(2048, 0);
    }
    crate::torrent_paths::remember_folder(&hash, &output);
    leecher
        .session
        .add_torrent(
            AddTorrent::from_bytes(created.bytes.clone()),
            Some(AddTorrentOptions {
                only_files: only.clone(),
                overwrite: true,
                output_folder: Some(output.to_string_lossy().into_owned()),
                initial_peers: Some(vec![(Ipv4Addr::LOCALHOST, port).into()]),
                ..Default::default()
            }),
        )
        .await
        .unwrap_or_else(|e| panic!("{ctx}: the downloader could not add the torrent: {e:#}"));

    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    let mut paused = !pause;
    let mut widened = !widen;
    loop {
        let snap = leecher
            .snapshot(&hash)
            .unwrap_or_else(|| panic!("{ctx}: the torrent disappeared"));
        assert!(snap.error.is_none(), "{ctx}: {:?}", snap.error);
        assert!(
            snap.progress <= snap.total,
            "{ctx}: progress {} is above the size {}",
            snap.progress,
            snap.total
        );
        let started = snap.progress > 0 || snap.finished;
        if !paused && started {
            leecher.pause(&hash).await.unwrap();
            let until = std::time::Instant::now() + Duration::from_secs(60);
            loop {
                let state = leecher.snapshot(&hash).map(|s| s.state).unwrap_or_default();
                if state == "paused" {
                    break;
                }
                assert!(
                    std::time::Instant::now() < until,
                    "{ctx}: after pausing, the torrent is still {state}"
                );
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
            let state = leecher.snapshot(&hash).map(|s| s.state).unwrap_or_default();
            assert_eq!(state, "paused", "{ctx}: the torrent did not stay paused");
            leecher.resume(&hash).await.unwrap();
            paused = true;
            continue;
        }
        if !widened && started {
            leecher.set_only_files(&hash, &wanted).await.unwrap();
            tokio::time::sleep(Duration::from_millis(300)).await;
            widened = true;
            continue;
        }
        if snap.finished && paused && widened {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "{ctx}: the download did not finish ({} of {} bytes, state {}, {} peers, {} B/s, selected {:?})",
            snap.progress,
            snap.total,
            snap.state,
            snap.peers,
            snap.download_speed,
            leecher.handle(&hash).and_then(|h| h.only_files())
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    leecher.apply_limits(0, 0);
    leecher.remove(&hash, false).await.ok();
    seeder.remove(&hash, false).await.ok();

    for &i in &wanted {
        let Some(p) = index[i] else {
            continue;
        };
        let expected = &files[p].data;
        let path = out_path(i);
        let got = std::fs::read(&path).unwrap_or_else(|e| {
            panic!(
                "{ctx}: {} ({} bytes) was not written: {e}",
                seeded.files[i].name,
                expected.len()
            )
        });
        let damaged = corrupted
            .filter(|(c, _)| *c == i)
            .map(|(_, how)| format!(", the file on disk was {how} before the download"))
            .unwrap_or_default();
        assert!(
            &got == expected,
            "{ctx}: {} differs from the shared file ({} bytes instead of {}){damaged}",
            seeded.files[i].name,
            got.len(),
            expected.len()
        );
    }
}

async fn until(what: &str, secs: u64, mut done: impl FnMut() -> bool) {
    let end = std::time::Instant::now() + Duration::from_secs(secs);
    while !done() {
        assert!(std::time::Instant::now() < end, "{what} took too long");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn pausing_keeps_the_unfinished_pieces() {
    let base = std::env::temp_dir().join(format!("mdm-keep-parts-{}", std::process::id()));
    std::fs::remove_dir_all(&base).ok();
    let shared = base.join("shared");
    std::fs::create_dir_all(&shared).unwrap();
    let data = Rng::new(7).bytes(12 * 1024 * 1024);
    std::fs::write(shared.join("big.bin"), &data).unwrap();
    let created = create_torrent_file(&shared.join("big.bin"), Vec::new(), Some(8192))
        .await
        .unwrap();
    let torrent = base.join("big.torrent");
    std::fs::write(&torrent, &created.bytes).unwrap();
    let hash = created.info_hash.clone();
    let client = reqwest::Client::new();
    let seeder = TorrentEngine::start(quiet_config(&base.join("seeder")), client.clone())
        .await
        .unwrap();
    seeder
        .add(
            &TorrentSource::File(torrent),
            None,
            &shared,
            None,
            false,
            Vec::new(),
        )
        .await
        .unwrap();
    until("checking", 60, || {
        seeder.snapshot(&hash).is_some_and(|s| s.finished)
    })
    .await;
    let port = seeder.session.announce_port().unwrap();
    let leecher = TorrentEngine::start(quiet_config(&base.join("leecher")), client.clone())
        .await
        .unwrap();
    leecher.apply_limits(2048, 0);
    let output = base.join("got");
    crate::torrent_paths::remember_folder(&hash, &output);
    leecher
        .session
        .add_torrent(
            AddTorrent::from_bytes(created.bytes.clone()),
            Some(AddTorrentOptions {
                overwrite: true,
                output_folder: Some(output.to_string_lossy().into_owned()),
                initial_peers: Some(vec![(Ipv4Addr::LOCALHOST, port).into()]),
                ..Default::default()
            }),
        )
        .await
        .unwrap();
    let progress = || leecher.snapshot(&hash).map_or(0, |s| s.progress);
    until("the first part", 60, || {
        leecher
            .snapshot(&hash)
            .is_some_and(|s| s.state == "live" && s.progress > 3_000_000)
    })
    .await;
    let before = progress();
    leecher.pause(&hash).await.unwrap();
    until("pausing", 30, || {
        leecher.snapshot(&hash).is_some_and(|s| s.state == "paused")
    })
    .await;
    let kept = progress();
    assert!(kept >= before, "{kept} of {before} bytes were kept");
    leecher.resume(&hash).await.unwrap();
    until("resuming", 30, || {
        leecher.snapshot(&hash).is_some_and(|s| s.state == "live")
    })
    .await;
    assert!(progress() >= kept);
    leecher.stop().await;
    drop(leecher);
    let leecher = TorrentEngine::start(quiet_config(&base.join("leecher")), client)
        .await
        .unwrap();
    until("starting again", 30, || {
        leecher.snapshot(&hash).is_some_and(|s| s.state == "live")
    })
    .await;
    let after = leecher.snapshot(&hash).map_or(0, |s| s.progress);
    assert!(after >= kept, "{after} of {kept} bytes were kept");
    let kept = after;
    leecher
        .handle(&hash)
        .and_then(|h| h.live())
        .unwrap()
        .add_remembered_peers(&[(Ipv4Addr::LOCALHOST, port).into()]);
    leecher.apply_limits(0, 0);
    until("finishing", 60, || {
        leecher.snapshot(&hash).is_some_and(|s| s.finished)
    })
    .await;
    let fetched = leecher
        .handle(&hash)
        .and_then(|h| h.live())
        .map(|l| l.stats_snapshot().fetched_bytes)
        .unwrap();
    assert!(
        fetched + kept <= data.len() as u64 + 1024 * 1024,
        "{fetched} bytes were fetched after {kept} were there already"
    );
    assert!(std::fs::read(output.join("big.bin")).unwrap() == data);
    leecher.stop().await;
    seeder.stop().await;
    std::fs::remove_dir_all(&base).ok();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn udp_trackers_are_not_asked_around_a_proxy() {
    for (proxy, proxy_only, asked) in [
        ("socks5://127.0.0.1:9", true, false),
        ("socks5://127.0.0.1:9", false, true),
        ("", true, true),
    ] {
        let base = std::env::temp_dir().join(format!("mdm-route-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        let tracker = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let address = format!("udp://{}/announce", tracker.local_addr().unwrap());
        let engine = TorrentEngine::start(
            EngineConfig {
                proxy: proxy.into(),
                proxy_only,
                disable_trackers: false,
                scrape: true,
                ..quiet_config(&base)
            },
            reqwest::Client::new(),
        )
        .await
        .unwrap();
        assert_eq!(engine.config.scrape, proxy.is_empty());
        let torrent = format!(
            "d8:announce{}:{address}4:infod6:lengthi1024e4:name9:route.bin12:piece lengthi16384e6:pieces20:{:020}ee",
            address.len(),
            7
        );
        let file = base.join("route.torrent");
        std::fs::write(&file, torrent).unwrap();
        let added = engine
            .add(
                &TorrentSource::File(file),
                None,
                &base.join("down"),
                None,
                false,
                Vec::new(),
            )
            .await
            .unwrap();
        let mut buf = [0u8; 64];
        let wait = Duration::from_secs(if asked { 20 } else { 4 });
        let heard = tokio::time::timeout(wait, tracker.recv_from(&mut buf)).await;
        assert_eq!(heard.is_ok(), asked, "proxy {proxy:?}, only {proxy_only}");
        let _ = added;
        engine.stop().await;
        std::fs::remove_dir_all(&base).ok();
    }
}

#[test]
fn a_proxy_turns_off_everything_that_would_show_the_own_address() {
    let open = |proxy: &str, only: bool, adapter: &str| {
        let c = EngineConfig {
            proxy: proxy.into(),
            proxy_only: only,
            bind_interface: adapter.into(),
            dht: true,
            lsd: true,
            upnp: true,
            scrape: true,
            ..quiet_config(Path::new("x"))
        }
        .keep_to_its_route();
        (c.dht, c.lsd, c.upnp, c.scrape, c.proxy_only)
    };
    assert_eq!(open("", true, ""), (true, true, true, true, false));
    assert_eq!(open("  ", true, "wg0"), (true, true, true, false, false));
    assert_eq!(
        open("socks5://127.0.0.1:1", false, ""),
        (true, true, true, false, false)
    );
    assert_eq!(
        open("socks5://127.0.0.1:1", true, ""),
        (false, false, false, false, true)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn torrents_added_at_the_same_moment_are_not_mixed_up() {
    let base = std::env::temp_dir().join(format!("mdm-many-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&base).unwrap();
    let engine = Arc::new(
        TorrentEngine::start(quiet_config(&base), reqwest::Client::new())
            .await
            .unwrap(),
    );
    let mut adding = tokio::task::JoinSet::new();
    for n in 0..60 {
        let name = format!("many{n}.bin");
        let torrent = format!(
            "d4:infod6:lengthi1024e4:name{}:{name}12:piece lengthi16384e6:pieces20:{:020}ee",
            name.len(),
            n
        );
        let file = base.join(format!("{name}.torrent"));
        std::fs::write(&file, torrent).unwrap();
        let (engine, dir) = (engine.clone(), base.join("down"));
        adding.spawn(async move {
            let added = engine
                .add(
                    &TorrentSource::File(file),
                    None,
                    &dir,
                    None,
                    true,
                    Vec::new(),
                )
                .await
                .unwrap();
            (name, added.name, added.info_hash)
        });
    }
    let mut hashes = std::collections::HashSet::new();
    while let Some(done) = adding.join_next().await {
        let (asked, got, hash) = done.unwrap();
        assert_eq!(asked, got, "another torrent was returned");
        assert!(hashes.insert(hash), "{asked} shares its hash");
    }
    assert_eq!(engine.torrents_under(&base).len(), 60);
    engine.stop().await;
    drop(engine);
    let again = TorrentEngine::start(quiet_config(&base), reqwest::Client::new())
        .await
        .unwrap();
    assert_eq!(again.torrents_under(&base).len(), 60, "after a restart");
    again.stop().await;
    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_torrent_is_saved_only_once() {
    let base = std::env::temp_dir().join(format!("mdm-once-{}", std::process::id()));
    std::fs::remove_dir_all(&base).ok();
    let shared = base.join("shared");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(shared.join("big.bin"), Rng::new(10).bytes(300_000)).unwrap();
    let created = create_torrent_file(&shared.join("big.bin"), Vec::new(), None)
        .await
        .unwrap();
    let torrent = base.join("big.torrent");
    std::fs::write(&torrent, &created.bytes).unwrap();
    let hash = created.info_hash.clone();
    let config = quiet_config(&base.join("app"));
    let saved = config.state_dir.join("session.json");
    let read = || -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(&saved).unwrap()).unwrap()
    };
    let start = || TorrentEngine::start(quiet_config(&base.join("app")), reqwest::Client::new());
    let engine = start().await.unwrap();
    engine
        .restore(Some(&torrent), "", &shared, None, false)
        .await
        .unwrap();
    engine.stop().await;
    drop(engine);
    let mut db = read();
    let mut old = db["torrents"]["0"].clone();
    old["is_paused"] = true.into();
    let newer = std::mem::replace(&mut db["torrents"]["0"], old);
    db["torrents"]["1"] = newer;
    std::fs::write(&saved, db.to_string()).unwrap();
    let engine = start().await.unwrap();
    until("starting again", 30, || {
        engine
            .snapshot(&hash)
            .is_some_and(|s| s.state == "live" && s.finished)
    })
    .await;
    engine.stop().await;
    let db = read();
    let left: Vec<&String> = db["torrents"].as_object().unwrap().keys().collect();
    assert_eq!(left, ["1"]);
    std::fs::remove_dir_all(&base).ok();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_comes_back_when_its_drive_does() {
    let base = std::env::temp_dir().join(format!("mdm-drive-{}", std::process::id()));
    std::fs::remove_dir_all(&base).ok();
    let shared = base.join("shared");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(shared.join("big.bin"), Rng::new(9).bytes(300_000)).unwrap();
    let created = create_torrent_file(&shared.join("big.bin"), Vec::new(), None)
        .await
        .unwrap();
    let torrent = base.join("big.torrent");
    std::fs::write(&torrent, &created.bytes).unwrap();
    let drive = base.join("drive");
    let away = base.join("away");
    let dir = drive.join("games");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(shared.join("big.bin"), dir.join("big.bin")).unwrap();
    let hash = created.info_hash.clone();
    let start = || TorrentEngine::start(quiet_config(&base.join("app")), reqwest::Client::new());
    let finished = |e: &TorrentEngine| e.snapshot(&hash).is_some_and(|s| s.finished);
    let state = |e: &TorrentEngine| e.snapshot(&hash).map(|s| s.state).unwrap_or_default();
    for paused in [false, true] {
        let engine = start().await.unwrap();
        if engine.handle(&hash).is_none() {
            engine
                .restore(Some(&torrent), "", &dir, None, false)
                .await
                .unwrap();
        }
        until("checking", 30, || finished(&engine)).await;
        if paused {
            engine.pause(&hash).await.unwrap();
        }
        engine.stop().await;
        drop(engine);
        std::fs::rename(&drive, &away).unwrap();
        std::fs::write(&drive, b"not mounted").unwrap();
        let engine = start().await.unwrap();
        until("noticing", 30, || state(&engine) == "error").await;
        engine.resume(&hash).await.unwrap();
        until("noticing again", 30, || state(&engine) == "error").await;
        if paused {
            engine.stop().await;
            drop(engine);
            std::fs::remove_file(&drive).unwrap();
            std::fs::rename(&away, &drive).unwrap();
            let engine = start().await.unwrap();
            until("starting again", 30, || finished(&engine)).await;
            engine.stop().await;
        } else {
            std::fs::remove_file(&drive).unwrap();
            std::fs::rename(&away, &drive).unwrap();
            engine.resume(&hash).await.unwrap();
            until("continuing", 30, || {
                finished(&engine) && state(&engine) == "live"
            })
            .await;
            engine.stop().await;
        }
    }
    std::fs::remove_dir_all(&base).ok();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_resumed_during_its_check_really_runs() {
    let base = std::env::temp_dir().join(format!("mdm-check-{}", uuid::Uuid::new_v4()));
    let shared = base.join("shared");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(shared.join("a.bin"), Rng::new(9).bytes(48_000_000)).unwrap();
    let created = create_torrent_file(&shared.join("a.bin"), Vec::new(), None)
        .await
        .unwrap();
    let torrent = base.join("a.torrent");
    std::fs::write(&torrent, &created.bytes).unwrap();
    let hash = created.info_hash.clone();
    for (round, wait) in [0u64, 1, 5, 20, 60, 150].into_iter().enumerate() {
        let app = base.join(format!("app{round}"));
        let engine = TorrentEngine::start(quiet_config(&app), reqwest::Client::new())
            .await
            .unwrap();
        let source = TorrentSource::File(torrent.clone());
        engine
            .add(&source, None, &*shared, None, true, Vec::new())
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(wait)).await;
        engine.resume(&hash).await.unwrap();
        until("running after the check", 60, || {
            let s = engine.snapshot(&hash).unwrap();
            assert_ne!(s.state, "error", "{:?}", s.error);
            s.finished && s.state == "live"
        })
        .await;
        engine.stop().await;
    }
    let engine = TorrentEngine::start(quiet_config(&base.join("quick")), reqwest::Client::new())
        .await
        .unwrap();
    let source = TorrentSource::File(torrent.clone());
    engine
        .add(&source, None, &*shared, None, false, Vec::new())
        .await
        .unwrap();
    let handle = engine.handle(&hash).unwrap();
    for wait in [0u64, 1, 3, 10, 0, 0, 30, 2] {
        if !handle.is_paused() {
            engine.session.pause(&handle).await.ok();
        }
        tokio::time::sleep(Duration::from_millis(wait)).await;
        engine.resume(&hash).await.unwrap();
        tokio::time::sleep(Duration::from_millis(wait / 2)).await;
    }
    until("running after quick pauses", 60, || {
        let s = engine.snapshot(&hash).unwrap();
        assert_ne!(s.state, "error", "{:?}", s.error);
        s.finished && s.state == "live"
    })
    .await;
    engine.stop().await;
    std::fs::remove_dir_all(&base).ok();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_finished_torrent_is_not_downloaded_again_by_itself() {
    let base = std::env::temp_dir().join(format!("mdm-gone-{}", std::process::id()));
    std::fs::remove_dir_all(&base).ok();
    let shared = base.join("shared/pack");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(shared.join("a.bin"), Rng::new(3).bytes(200_000)).unwrap();
    std::fs::write(shared.join("b.bin"), Rng::new(4).bytes(300_000)).unwrap();
    let created = create_torrent_file(&shared, Vec::new(), None)
        .await
        .unwrap();
    let torrent = base.join("pack.torrent");
    std::fs::write(&torrent, &created.bytes).unwrap();
    let hash = created.info_hash.clone();
    let start = || TorrentEngine::start(quiet_config(&base.join("app")), reqwest::Client::new());
    let snap = |e: &TorrentEngine| e.snapshot(&hash).unwrap();
    let engine = start().await.unwrap();
    engine
        .restore(Some(&torrent), "", &shared, None, false)
        .await
        .unwrap();
    until("checking", 30, || snap(&engine).finished).await;
    engine.stop().await;
    drop(engine);
    let away = base.join("away.bin");
    std::fs::rename(shared.join("b.bin"), &away).unwrap();
    let engine = start().await.unwrap();
    until("noticing", 30, || snap(&engine).state == "error").await;
    let why = snap(&engine).error.unwrap_or_default();
    assert!(why.contains(librqbit::FILES_MISSING), "{why}");
    assert!(why.contains("b.bin"), "{why}");
    assert!(!shared.join("b.bin").exists());
    std::fs::rename(&away, shared.join("b.bin")).unwrap();
    engine.resume(&hash).await.unwrap();
    until("continuing", 30, || {
        let s = snap(&engine);
        s.finished && s.state == "live"
    })
    .await;
    engine.stop().await;
    drop(engine);
    std::fs::remove_file(shared.join("a.bin")).unwrap();
    let engine = start().await.unwrap();
    until("noticing again", 30, || snap(&engine).state == "error").await;
    engine.resume(&hash).await.unwrap();
    until("downloading again", 30, || {
        let s = snap(&engine);
        !s.finished && s.state == "live"
    })
    .await;
    engine.stop().await;
    std::fs::remove_dir_all(&base).ok();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restarted_app_goes_back_to_the_peers_it_knew() {
    let base = std::env::temp_dir().join(format!("mdm-known-peers-{}", std::process::id()));
    std::fs::remove_dir_all(&base).ok();
    let shared = base.join("shared");
    std::fs::create_dir_all(&shared).unwrap();
    let data = Rng::new(8).bytes(12 * 1024 * 1024);
    std::fs::write(shared.join("big.bin"), &data).unwrap();
    let created = create_torrent_file(&shared.join("big.bin"), Vec::new(), Some(8192))
        .await
        .unwrap();
    let torrent = base.join("big.torrent");
    std::fs::write(&torrent, &created.bytes).unwrap();
    let hash = created.info_hash.clone();
    let client = reqwest::Client::new();
    let seeder = TorrentEngine::start(quiet_config(&base.join("seeder")), client.clone())
        .await
        .unwrap();
    seeder
        .add(
            &TorrentSource::File(torrent),
            None,
            &shared,
            None,
            false,
            Vec::new(),
        )
        .await
        .unwrap();
    until("checking", 60, || {
        seeder.snapshot(&hash).is_some_and(|s| s.finished)
    })
    .await;
    let port = seeder.session.announce_port().unwrap();
    let leecher = TorrentEngine::start(quiet_config(&base.join("leecher")), client.clone())
        .await
        .unwrap();
    leecher.apply_limits(2048, 0);
    let output = base.join("got");
    crate::torrent_paths::remember_folder(&hash, &output);
    leecher
        .session
        .add_torrent(
            AddTorrent::from_bytes(created.bytes.clone()),
            Some(AddTorrentOptions {
                overwrite: true,
                output_folder: Some(output.to_string_lossy().into_owned()),
                initial_peers: Some(vec![(Ipv4Addr::LOCALHOST, port).into()]),
                ..Default::default()
            }),
        )
        .await
        .unwrap();
    until("the first part", 60, || {
        leecher
            .snapshot(&hash)
            .is_some_and(|s| s.state == "live" && s.progress > 3_000_000)
    })
    .await;
    leecher.stop().await;
    let file = leecher.peers_file(&hash);
    assert!(file.exists());
    drop(leecher);
    let leecher = TorrentEngine::start(quiet_config(&base.join("leecher")), client)
        .await
        .unwrap();
    until("finishing", 60, || {
        leecher.snapshot(&hash).is_some_and(|s| s.finished)
    })
    .await;
    assert!(std::fs::read(output.join("big.bin")).unwrap() == data);
    leecher.remove(&hash, false).await.unwrap();
    assert!(!file.exists());
    leecher.stop().await;
    seeder.stop().await;
    std::fs::remove_dir_all(&base).ok();
}

#[tokio::test(flavor = "multi_thread")]
async fn peers_that_stay_silent_are_not_all_dialed_at_once() {
    let dir = std::env::temp_dir().join(format!("mdm-silent-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    let shared = dir.join("shared");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(shared.join("a.bin"), Rng::new(3).bytes(64 * 1024)).unwrap();
    let created = create_torrent_file(&shared.join("a.bin"), Vec::new(), None)
        .await
        .unwrap();
    let mut cfg = quiet_config(&dir.join("engine"));
    cfg.peer_limit = 500;
    let engine = TorrentEngine::start(cfg, reqwest::Client::new())
        .await
        .unwrap();
    let silent = (0..1000u32)
        .map(|n| {
            let ip = std::net::Ipv4Addr::new(198, 51, 100, (n % 250) as u8 + 1);
            std::net::SocketAddr::from((ip, 20_000 + n as u16))
        })
        .collect();
    engine
        .session
        .add_torrent(
            AddTorrent::from_bytes(created.bytes.clone()),
            Some(AddTorrentOptions {
                overwrite: true,
                output_folder: Some(dir.join("out").to_string_lossy().into_owned()),
                initial_peers: Some(silent),
                ..Default::default()
            }),
        )
        .await
        .unwrap();
    let dialed = || {
        let stats = engine.session.stats_snapshot();
        stats.connections.tcp.v4.attempts
    };
    until("the first dials", 20, || dialed() >= 100).await;
    let before = dialed();
    tokio::time::sleep(Duration::from_secs(5)).await;
    let after = dialed();
    assert!(after > before, "{before} then {after}");
    assert!(after - before <= 25, "{before} then {after}");
    assert!(after <= 200, "{after}");
    engine.stop().await;
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the two networks of scripts/torrent-line-test.sh"]
async fn upload_over_a_narrow_line() {
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let dir = PathBuf::from(var("MULTRON_LINE_DIR"));
    let role = var("MULTRON_LINE_ROLE");
    let torrent = dir.join("line.torrent");
    let mut cfg = quiet_config(&dir.join(&role));
    cfg.utp = var("MULTRON_LINE_UTP") == "1";
    cfg.port = 22255;
    let engine = TorrentEngine::start(cfg, reqwest::Client::new())
        .await
        .unwrap();
    if role == "seed" {
        let shared = dir.join("shared");
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::write(
            shared.join("line.bin"),
            Rng::new(9).bytes(128 * 1024 * 1024),
        )
        .unwrap();
        let created = create_torrent_file(&shared.join("line.bin"), Vec::new(), Some(1024))
            .await
            .unwrap();
        std::fs::write(dir.join("part"), &created.bytes).unwrap();
        engine.set_spare_line(var("MULTRON_LINE_SPARE") == "1");
        engine
            .add(
                &TorrentSource::File(dir.join("part")),
                None,
                &shared,
                None,
                false,
                Vec::new(),
            )
            .await
            .unwrap();
        until("checking", 60, || {
            engine
                .snapshot(&created.info_hash)
                .is_some_and(|s| s.finished)
        })
        .await;
        std::fs::rename(dir.join("part"), &torrent).unwrap();
        for _ in 0..75 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let up = engine
                .snapshot(&created.info_hash)
                .map_or(0, |s| s.upload_speed);
            println!(
                "up {} KB/s, held at {:?} KB/s",
                up / 1024,
                engine.session.line_upload_bps().map(|b| b.get() / 1024)
            );
        }
    } else {
        until("the torrent", 90, || torrent.is_file()).await;
        let seed: std::net::SocketAddr = var("MULTRON_LINE_SEED").parse().unwrap();
        engine
            .session
            .add_torrent(
                AddTorrent::from_bytes(std::fs::read(&torrent).unwrap()),
                Some(AddTorrentOptions {
                    overwrite: true,
                    output_folder: Some(dir.join(&role).to_string_lossy().into_owned()),
                    initial_peers: Some(vec![seed]),
                    ..Default::default()
                }),
            )
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_secs(74)).await;
    }
    engine.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn random_torrents_download_correctly() {
    let seed = test_seed();
    let cases: u64 = std::env::var("MULTRON_TORRENT_CASES")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(6);
    println!("torrent seed {seed} (MULTRON_TORRENT_SEED={seed} repeats this run), {cases} cases");
    let mut rng = Rng::new(seed);
    let base = std::env::temp_dir().join(format!("mdm-random-{}-{seed}", std::process::id()));
    std::fs::remove_dir_all(&base).ok();
    let seeder = TorrentEngine::start(quiet_config(&base.join("seeder")), reqwest::Client::new())
        .await
        .unwrap();
    let leecher = TorrentEngine::start(quiet_config(&base.join("leecher")), reqwest::Client::new())
        .await
        .unwrap();
    let port = seeder.session.announce_port().expect("seeder port");
    for case in 0..cases {
        let ctx = format!("seed {seed}, case {case}");
        run_case(
            &mut rng,
            &seeder,
            &leecher,
            port,
            &base.join(format!("case{case}")),
            &ctx,
        )
        .await;
    }
    leecher.stop().await;
    seeder.stop().await;
    std::fs::remove_dir_all(&base).ok();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs MULTRON_TORRENT_FILE and MULTRON_TORRENT_PEER or MULTRON_TORRENT_PORT"]
async fn live_exchange_with_one_peer() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init();
    let var = |k: &str| std::env::var(k).ok();
    let file = PathBuf::from(var("MULTRON_TORRENT_FILE").expect("a .torrent file"));
    let peer: Option<SocketAddr> = var("MULTRON_TORRENT_PEER").map(|v| v.parse().unwrap());
    let seed_dir = var("MULTRON_TORRENT_SEED_DIR").map(PathBuf::from);
    let stop_file = var("MULTRON_TORRENT_STOP").map(PathBuf::from);
    let add = match var("MULTRON_TORRENT_MAGNET") {
        Some(magnet) => AddTorrent::from_url(magnet),
        None => AddTorrent::from_bytes(std::fs::read(&file).unwrap()),
    };
    let base = std::env::temp_dir().join(format!("mdm-peer-{}", std::process::id()));
    let mut cfg = quiet_config(&base);
    cfg.utp = var("MULTRON_TORRENT_UTP").is_some();
    if let Some(port) = var("MULTRON_TORRENT_PORT") {
        cfg.port = port.parse().unwrap();
    }
    let engine = TorrentEngine::start(cfg, reqwest::Client::new())
        .await
        .unwrap();
    if let Some(window) = var("MULTRON_TORRENT_WINDOW") {
        librqbit::set_tuning(librqbit::Tuning {
            request_window: window.parse().unwrap(),
            ..Default::default()
        });
    }
    let folder = seed_dir.clone().unwrap_or_else(|| base.join("out"));
    let begin = Instant::now();
    let handle = engine
        .session
        .add_torrent(
            add,
            Some(AddTorrentOptions {
                output_folder: Some(folder.to_string_lossy().into_owned()),
                initial_peers: peer.map(|p| vec![p]),
                overwrite: true,
                ..Default::default()
            }),
        )
        .await
        .unwrap()
        .into_handle()
        .unwrap();
    if seed_dir.is_some() {
        let checked =
            tokio::time::timeout(Duration::from_secs(60), handle.wait_until_completed()).await;
        assert!(
            matches!(checked, Ok(Ok(()))),
            "the file to seed did not check out"
        );
        println!("seeding ready");
        let until = Instant::now() + Duration::from_secs(180);
        while Instant::now() < until && !stop_file.as_ref().is_some_and(|f| f.exists()) {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        println!("seeded {} bytes", handle.stats().uploaded_bytes);
        engine.stop().await;
        std::fs::remove_dir_all(&base).ok();
        return;
    }
    let done = tokio::time::timeout(Duration::from_secs(300), handle.wait_until_completed()).await;
    println!(
        "finished {} after {:.1} s, {} bytes",
        matches!(done, Ok(Ok(()))),
        begin.elapsed().as_secs_f64(),
        handle.stats().progress_bytes
    );
    engine.stop().await;
    std::fs::remove_dir_all(&base).ok();
    assert!(matches!(done, Ok(Ok(()))));
}

async fn wait_until_done(
    engine: &TorrentEngine,
    added: &AddedTorrent,
    file: &TorrentFile,
    secs: u64,
) -> Result<PathBuf> {
    let deadline = std::time::Instant::now() + Duration::from_secs(secs);
    loop {
        let snap = engine
            .snapshot(&added.info_hash)
            .ok_or_else(|| anyhow!("the torrent disappeared"))?;
        if let Some(e) = snap.error {
            bail!("{e}");
        }
        if snap.progress > snap.total {
            bail!(
                "progress {} is above the size {}",
                snap.progress,
                snap.total
            );
        }
        if snap.finished {
            break;
        }
        if std::time::Instant::now() > deadline {
            bail!(
                "not finished from torrent peers after {secs} s ({} of {} bytes, {} peers)",
                snap.progress,
                snap.total,
                snap.peers
            );
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let path = added.output_folder.join(&file.name);
    let len = std::fs::metadata(&path)?.len();
    if len != file.length {
        bail!(
            "{} has {len} bytes instead of {}",
            path.display(),
            file.length
        );
    }
    Ok(path)
}

async fn download_one_file(
    engine: &TorrentEngine,
    src: &TorrentSource,
    dir: &Path,
    ctx: &str,
    secs: u64,
    choose: impl FnOnce(&[TorrentFile]) -> Option<usize>,
) -> Result<(TorrentFile, Result<PathBuf>)> {
    let preview = engine.inspect(src).await?;
    let i = choose(&preview.files).ok_or_else(|| anyhow!("no file to download"))?;
    let file = preview.files[i].clone();
    println!(
        "{ctx}: {} ({} files), downloading {} ({} bytes)",
        preview.name,
        preview.files.len(),
        file.name,
        file.length
    );
    let added = engine
        .add(
            src,
            Some(&preview.info_hash),
            dir,
            Some(vec![i]),
            false,
            Vec::new(),
        )
        .await?;
    let result = wait_until_done(engine, &added, &file, secs).await;
    engine.remove(&added.info_hash, false).await.ok();
    Ok((file, result))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn live_downloads_from_a_random_open_movie_torrent() {
    let seed = test_seed();
    let mut rng = Rng::new(seed);
    let movies = [
        ("08ada5a7a6183aae1e09d831df6748d566095a10", "Sintel"),
        ("dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c", "Big Buck Bunny"),
        ("209c8226b299b308beaf2b9cd3fb49212dbd13ec", "Tears of Steel"),
        (
            "c9e15763f722f23e98a29decdfae341b98d53056",
            "Cosmos Laundromat",
        ),
    ];
    let (hash, name) = *rng.pick(&movies);
    let ctx = format!("seed {seed}, {name}");
    let magnet = format!(
        "magnet:?xt=urn:btih:{hash}&dn={}&tr=udp%3A%2F%2Ftracker.opentrackr.org%3A1337%2Fannounce&tr=udp%3A%2F%2Fopen.demonii.com%3A1337%2Fannounce&tr=udp%3A%2F%2Ftracker.torrent.eu.org%3A451%2Fannounce",
        urlencode(name)
    );
    let base = std::env::temp_dir().join(format!("mdm-movie-{}-{seed}", std::process::id()));
    std::fs::remove_dir_all(&base).ok();
    let engine = TorrentEngine::start(online_config(&base), reqwest::Client::new())
        .await
        .unwrap();
    let result = download_one_file(
        &engine,
        &TorrentSource::Url(magnet),
        &base.join("downloads"),
        &ctx,
        180,
        |files| {
            (0..files.len())
                .filter(|&i| files[i].length > 0)
                .min_by_key(|&i| files[i].length)
        },
    )
    .await;
    engine.stop().await;
    std::fs::remove_dir_all(&base).ok();
    let (_, path) = result.unwrap_or_else(|e| panic!("{ctx}: {e:#}"));
    path.unwrap_or_else(|e| panic!("{ctx}: {e:#}"));
}

async fn random_archive_item(
    client: &reqwest::Client,
    rng: &mut Rng,
) -> Result<(String, HashMap<String, String>)> {
    let query = "collection:gutenberg AND item_size:[200000 TO 20000000]";
    let search = |page: u64| {
        let url = url::Url::parse_with_params(
            "https://archive.org/advancedsearch.php",
            &[
                ("q", query.to_string()),
                ("fl[]", "identifier".to_string()),
                ("rows", "50".to_string()),
                ("page", page.to_string()),
                ("output", "json".to_string()),
            ],
        )
        .expect("search address");
        client.get(url).send()
    };
    let first: Value = search(1).await?.error_for_status()?.json().await?;
    let found = first
        .pointer("/response/numFound")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let page = 1 + rng.below((found / 50).clamp(1, 200));
    let list: Value = search(page).await?.error_for_status()?.json().await?;
    let ids: Vec<String> = list
        .pointer("/response/docs")
        .and_then(Value::as_array)
        .map(|d| {
            d.iter()
                .filter_map(|x| x.get("identifier").and_then(Value::as_str))
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty() {
        bail!("the search found nothing on page {page}");
    }
    let id = rng.pick(&ids).clone();
    let meta: Value = client
        .get(format!("https://archive.org/metadata/{id}"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let hashes = meta
        .get("files")
        .and_then(Value::as_array)
        .map(|files| {
            files
                .iter()
                .filter_map(|f| {
                    Some((
                        f.get("name")?.as_str()?.to_string(),
                        f.get("sha1")?.as_str()?.to_ascii_lowercase(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok((id, hashes))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn live_downloads_a_random_internet_archive_torrent() {
    use sha1::Digest;
    let seed = test_seed();
    let mut rng = Rng::new(seed);
    let client = reqwest::Client::builder()
        .user_agent(crate::settings::DEFAULT_USER_AGENT)
        .build()
        .unwrap();
    let base = std::env::temp_dir().join(format!("mdm-archive-{}-{seed}", std::process::id()));
    std::fs::remove_dir_all(&base).ok();
    let engine = TorrentEngine::start(online_config(&base), client.clone())
        .await
        .unwrap();
    let mut failures = Vec::new();
    let mut done = false;
    for attempt in 0..4 {
        let (id, hashes) = match random_archive_item(&client, &mut rng).await {
            Ok(item) => item,
            Err(e) => {
                failures.push(format!("search: {e:#}"));
                continue;
            }
        };
        let ctx = format!("seed {seed}, attempt {attempt}, archive.org item {id}");
        let src = TorrentSource::Url(format!(
            "https://archive.org/download/{id}/{id}_archive.torrent"
        ));
        let pick = rng.next();
        let result = download_one_file(&engine, &src, &base.join(&id), &ctx, 60, |files| {
            let known: Vec<usize> = (0..files.len())
                .filter(|&i| {
                    files[i].length > 0
                        && files[i].length < 5_000_000
                        && hashes.contains_key(&files[i].name.replace('\\', "/"))
                })
                .collect();
            (!known.is_empty()).then(|| known[(pick % known.len() as u64) as usize])
        })
        .await;
        let (file, from_peers) = match result {
            Ok(r) => r,
            Err(e) => {
                println!("{ctx}: {e:#}");
                failures.push(format!("{ctx}: {e:#}"));
                continue;
            }
        };
        let name = file.name.replace('\\', "/");
        let (data, how) = match from_peers {
            Ok(path) => (std::fs::read(&path).unwrap(), "torrent peers".to_string()),
            Err(e) => {
                println!("{ctx}: {e:#}; trying the web seed of the torrent");
                let torrent = match client
                    .get(format!(
                        "https://archive.org/download/{id}/{id}_archive.torrent"
                    ))
                    .send()
                    .await
                    .and_then(|r| r.error_for_status())
                {
                    Ok(r) => r.bytes().await.unwrap_or_default(),
                    Err(e) => {
                        failures.push(format!("{ctx}: the torrent file: {e:#}"));
                        continue;
                    }
                };
                let seeds = trackers::web_seeds(&torrent)
                    .first()
                    .and_then(|seed| trackers::web_seed_layout(&torrent, seed))
                    .map(|l| l.files)
                    .unwrap_or_default();
                let Some(seed) = seeds.iter().find(|w| w.path.join("/") == name) else {
                    panic!(
                        "{ctx}: the web seed has no address for {name}, it lists {:?}",
                        seeds.iter().map(|w| w.path.join("/")).collect::<Vec<_>>()
                    );
                };
                assert_eq!(seed.length, file.length, "{ctx}: {name}");
                let url = seed
                    .url
                    .as_ref()
                    .unwrap_or_else(|| panic!("{ctx}: no web seed address for {name}"));
                match client
                    .get(url)
                    .send()
                    .await
                    .and_then(|r| r.error_for_status())
                {
                    Ok(r) => (
                        r.bytes().await.unwrap_or_default().to_vec(),
                        format!("web seed {url}"),
                    ),
                    Err(e) => {
                        failures.push(format!("{ctx}: web seed {url}: {e:#}"));
                        continue;
                    }
                }
            }
        };
        let got = hex::encode(sha1::Sha1::digest(&data));
        assert_eq!(
            &got, &hashes[&name],
            "{ctx}: {name} from {how} has the wrong SHA-1"
        );
        println!("{ctx}: {name} from {how} matches the SHA-1 published by archive.org");
        done = true;
        break;
    }
    engine.stop().await;
    std::fs::remove_dir_all(&base).ok();
    assert!(
        done,
        "no Internet Archive torrent could be downloaded:\n{}",
        failures.join("\n")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn created_torrents_hash_every_piece_of_their_files() {
    use sha1::Digest;
    let base = std::env::temp_dir().join(format!("mdm-create-edges-{}", std::process::id()));
    std::fs::remove_dir_all(&base).ok();
    let cases: [(u32, &[usize]); 8] = [
        (16, &[16384, 16384]),
        (16, &[5000, 0]),
        (16, &[0, 0, 7]),
        (16, &[16384, 0, 0]),
        (32, &[1]),
        (16, &[16383, 1, 16385]),
        (64, &[200_000]),
        (16, &[0, 32768, 0]),
    ];
    let mut rng = Rng::new(7);
    for (n, (piece_kib, sizes)) in cases.iter().enumerate() {
        let dir = base.join(format!("case {n}"));
        std::fs::create_dir_all(&dir).unwrap();
        let mut all = Vec::new();
        for (i, size) in sizes.iter().enumerate() {
            let data = rng.bytes(*size);
            std::fs::write(dir.join(format!("f{i}.bin")), &data).unwrap();
            all.extend(data);
        }
        let created = create_torrent_file(
            &dir,
            vec!["udp://a.example:1/announce".into()],
            Some(*piece_kib),
        )
        .await
        .unwrap();
        let parsed = librqbit::torrent_from_bytes(&created.bytes)
            .unwrap_or_else(|e| panic!("case {n}: librqbit cannot read the torrent: {e:#}"));
        assert_eq!(parsed.info_hash.as_string(), created.info_hash, "case {n}");
        let root = trackers::Bencode::parse(&created.bytes).unwrap();
        let info = root.get("info").unwrap();
        let pieces = info.get("pieces").and_then(|p| p.as_bytes()).unwrap();
        let piece = *piece_kib as usize * 1024;
        let chunks: Vec<&[u8]> = all.chunks(piece).collect();
        assert_eq!(
            pieces.len(),
            chunks.len() * 20,
            "case {n}: wrong number of pieces"
        );
        for (i, chunk) in chunks.iter().enumerate() {
            assert_eq!(
                &pieces[i * 20..i * 20 + 20],
                sha1::Sha1::digest(chunk).as_slice(),
                "case {n}: piece {i} has the wrong hash"
            );
        }
        let listed = info.get("files").and_then(|f| f.as_list()).unwrap();
        assert_eq!(listed.len(), sizes.len(), "case {n}");
        assert_eq!(
            trackers::read_metainfo(&created.bytes).trackers,
            vec!["udp://a.example:1/announce".to_string()]
        );
    }
    let empty = base.join("empty");
    std::fs::create_dir_all(empty.join("sub")).unwrap();
    std::fs::write(empty.join("sub").join("zero.bin"), b"").unwrap();
    assert!(create_torrent_file(&empty, Vec::new(), None).await.is_err());
    let single = base.join("single.bin");
    std::fs::write(&single, rng.bytes(3_000_000)).unwrap();
    let created = create_torrent_file(&single, Vec::new(), None)
        .await
        .unwrap();
    let meta = trackers::read_metainfo(&created.bytes);
    assert_eq!(meta.piece_length, Some(256 * 1024));
    assert!(meta.trackers.is_empty());
    assert_eq!(created.name, "single.bin");
    std::fs::remove_dir_all(&base).ok();
}

#[tokio::test(flavor = "multi_thread")]
async fn creates_a_valid_torrent_file() {
    let dir = std::env::temp_dir().join(format!("mdm-create-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("sample.bin");
    std::fs::write(&file, vec![7u8; 600_000]).unwrap();
    let created = create_torrent_file(
        &file,
        vec!["udp://tracker.opentrackr.org:1337/announce".into()],
        Some(256),
    )
    .await
    .unwrap();
    let meta = crate::trackers::read_metainfo(&created.bytes);
    assert_eq!(created.info_hash.len(), 40);
    assert_eq!(created.name, "sample.bin");
    assert_eq!(meta.piece_length, Some(256 * 1024));
    assert!(meta.trackers.iter().any(|t| t.contains("opentrackr")));
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn live_speed_of_a_torrent_file() {
    let file = PathBuf::from(std::env::var("MULTRON_TORRENT_FILE").expect("a .torrent file"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init();
    let secs: u64 = std::env::var("MULTRON_TORRENT_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(60);
    let base = std::env::temp_dir().join(format!("mdm-speed-{}", std::process::id()));
    std::fs::remove_dir_all(&base).ok();
    let mut cfg = online_config(&base);
    if std::env::var("MULTRON_TORRENT_APP").is_ok_and(|v| v == "1") {
        cfg.utp = true;
        cfg.lsd = true;
        cfg.ipv4_only = false;
        cfg.peer_limit = 500;
    }
    let engine = Arc::new(
        TorrentEngine::start(cfg, reqwest::Client::new())
            .await
            .unwrap(),
    );
    engine.set_web_client(Some(reqwest::Client::new()), None);
    tokio::time::sleep(Duration::from_secs(3)).await;
    let added = engine
        .add(
            &TorrentSource::File(file),
            None,
            &base.join("out"),
            None,
            false,
            Vec::new(),
        )
        .await
        .unwrap();
    let mut last = 0;
    for second in 1..=secs {
        tokio::time::sleep(Duration::from_secs(1)).await;
        engine.keep_up(&added.info_hash, &TorrentTuning::default(), &[]);
        let snap = engine.snapshot(&added.info_hash).unwrap();
        let stats = engine.handle(&added.info_hash).unwrap().stats();
        let peers = stats
            .live
            .as_ref()
            .map(|l| serde_json::to_string(&l.snapshot.peer_stats).unwrap())
            .unwrap_or_default();
        println!(
            "{second:>3}s  real {:>6} KB/s  shown {:>6} KB/s  total {:>5} MB  {peers}",
            snap.progress.saturating_sub(last) / 1024,
            snap.download_speed / 1024,
            snap.progress / 1_048_576,
        );
        last = snap.progress;
    }
    engine.stop().await;
    std::fs::remove_dir_all(&base).ok();
}
