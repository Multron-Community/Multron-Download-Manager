use super::*;

fn cache(limit_mb: u32, piece: u64, total: u64) -> Arc<MemoryCache> {
    let c = MemoryCache::new(limit_mb);
    c.set_layout(piece, total, vec![0]);
    c
}

fn fill(c: &MemoryCache, index: u32) {
    let g = c.inner.lock();
    let len = g.piece_len(index) as usize;
    let at = index as u64 * g.piece;
    drop(g);
    c.write(0, at, &vec![index as u8; len]).unwrap();
    c.completed(index);
}

#[test]
fn reads_back_what_was_written_across_pieces() {
    let c = cache(64, 1 << 20, 3 << 20);
    let data: Vec<u8> = (0..(3u32 << 20)).map(|i| (i % 251) as u8).collect();
    c.write(0, 0, &data).unwrap();
    let mut out = vec![0u8; 100];
    c.read(0, (1 << 20) - 50, &mut out).unwrap();
    assert_eq!(&out[..], &data[(1 << 20) - 50..(1 << 20) + 50]);
    assert_eq!(c.used(), 3 << 20);
    let mut missing = vec![0u8; 10];
    let empty = cache(64, 1 << 20, 3 << 20);
    assert!(empty.read(0, 0, &mut missing).is_err());
}

#[test]
fn keeps_the_last_piece_short() {
    let c = cache(64, 1 << 20, (2 << 20) + 10);
    c.write(0, 2 << 20, &[7u8; 10]).unwrap();
    assert_eq!(c.used(), 10);
    assert!(c.write(0, (2 << 20) + 5, &[0u8; 10]).is_err());
}

#[test]
fn drops_watched_parts_first_and_stays_under_the_limit() {
    let piece = 8 << 20;
    let c = cache(64, piece, 40 * piece);
    let reader = c.add_reader(0);
    for i in 0..8 {
        fill(&c, i);
    }
    c.move_reader(reader, 6 * piece);
    fill(&c, 8);
    fill(&c, 9);
    assert!(c.used() <= c.limit_bytes());
    assert!(!c.has_at(0) && !c.has_at(piece));
    assert!(c.is_stale_at(0));
    for i in 2..10 {
        assert!(c.has_at(i * piece), "piece {i}");
    }
    assert!(c.has_stale());
    let bits = c.have_bits();
    assert_eq!(bits.len(), 5);
    assert_eq!(bits[0], 0b0011_1111);
    assert_eq!(bits[1], 0b1100_0000);
    assert!(!c.has_stale());
}

#[test]
fn far_ahead_parts_go_before_the_ones_just_behind() {
    let piece = 8 << 20;
    let c = cache(64, piece, 100 * piece);
    let reader = c.add_reader(0);
    c.move_reader(reader, 10 * piece);
    for i in [9, 10, 11, 12, 13, 14, 15, 90] {
        fill(&c, i);
    }
    fill(&c, 16);
    assert!(!c.has_at(90 * piece));
    assert!(c.has_at(9 * piece));
}

#[test]
fn counts_data_ahead_of_the_player() {
    let piece = 1 << 20;
    let c = cache(64, piece, 100 * piece);
    let reader = c.add_reader(0);
    for i in 0..10 {
        fill(&c, i);
    }
    c.move_reader(reader, 4 * piece);
    assert_eq!(c.ahead_bytes(), 6 * piece);
    assert!(!c.reader_waiting());
    c.move_reader(reader, 20 * piece);
    assert!(c.reader_waiting());
    c.remove_reader(reader);
    assert!(!c.reader_waiting());
    assert_eq!(c.ahead_bytes(), 10 * piece);
}

#[test]
fn the_limit_holds_at_least_a_few_pieces() {
    let c = cache(64, 16 << 20, 1 << 30);
    assert_eq!(c.limit_bytes(), 128 << 20);
    assert_eq!(MemoryCache::new(1).limit_bytes_raw(), 64 << 20);
}

#[tokio::test(flavor = "multi_thread")]
async fn plays_a_torrent_from_memory_and_reloads_dropped_parts() {
    use librqbit::api::{Api, TorrentIdOrHash};
    use librqbit::{
        AddTorrent, AddTorrentOptions, ListenerMode, ListenerOptions, Session, SessionOptions,
        SessionPersistenceConfig,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncSeekExt};

    let root = std::env::temp_dir().join(format!("mdm-memory-watch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let seed = root.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    let size = 100 << 20;
    let video: Vec<u8> = (0..size as u32)
        .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
        .collect();
    let file = seed.join("movie.mkv");
    std::fs::write(&file, &video).unwrap();
    let created = crate::torrent::create_torrent_file(&file, vec![], Some(1024))
        .await
        .unwrap();
    let bytes = created.bytes.to_vec();
    let hash = created.info_hash.clone();

    let seeder = Session::new_with_opts(
        seed.clone(),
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
    for _ in 0..600 {
        if seeding.stats().finished {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(seeding.stats().finished);
    let addr = seeder.listen_addr().unwrap();

    let state = root.join("state");
    let leecher = Session::new_with_opts(
        root.join("leech"),
        SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: None,
            fastresume: true,
            persistence: Some(SessionPersistenceConfig::Json {
                folder: Some(state.clone()),
            }),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let api = Api::new(leecher.clone(), None);
    let cache = MemoryCache::new(MIN_MB);
    let out = root.join("leech").join("cache");
    let add = {
        let leecher = leecher.clone();
        let cache = cache.clone();
        let bytes = bytes.clone();
        let out = out.to_string_lossy().into_owned();
        move || {
            let leecher = leecher.clone();
            let cache = cache.clone();
            let bytes = bytes.clone();
            let out = out.clone();
            async move {
                let h = leecher
                    .add_torrent(
                        AddTorrent::from_bytes(bytes),
                        Some(AddTorrentOptions {
                            overwrite: true,
                            output_folder: Some(out),
                            initial_peers: Some(vec![addr]),
                            storage_factory: Some(cache.factory()),
                            ..Default::default()
                        }),
                    )
                    .await
                    .unwrap()
                    .into_handle()
                    .unwrap();
                for _ in 0..600 {
                    if h.live().is_some() {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
                assert!(h.live().is_some());
            }
        }
    };
    add().await;
    assert!(!std::fs::read_dir(&out)
        .map(|d| d.count() > 0)
        .unwrap_or(false));

    let reloads = Arc::new(AtomicUsize::new(0));
    let reopen: Reopen = {
        let leecher = leecher.clone();
        let cache = cache.clone();
        let hash = hash.clone();
        let state = state.clone();
        let reloads = reloads.clone();
        let lock = Arc::new(tokio::sync::Mutex::new(()));
        Arc::new(move |pos| {
            let leecher = leecher.clone();
            let cache = cache.clone();
            let hash = hash.clone();
            let state = state.clone();
            let reloads = reloads.clone();
            let lock = lock.clone();
            let add = add.clone();
            Box::pin(async move {
                if cache.is_stale_at(pos) {
                    let _g = lock.lock().await;
                    if cache.has_stale() {
                        reloads.fetch_add(1, Ordering::SeqCst);
                        leecher
                            .delete(TorrentIdOrHash::parse(&hash).unwrap(), false)
                            .await
                            .unwrap();
                        std::fs::write(state.join(format!("{hash}.bitv")), cache.have_bits())
                            .unwrap();
                        add().await;
                        cache.next_generation();
                    }
                }
                let api = Api::new(leecher.clone(), None);
                let mut s = api
                    .api_stream(TorrentIdOrHash::parse(&hash).unwrap(), 0)
                    .await
                    .map_err(|e| io::Error::other(format!("{e:#}")))?;
                s.seek(io::SeekFrom::Start(pos)).await?;
                Ok(Box::new(s) as Box<dyn ReadSeek>)
            })
        })
    };
    let inner = api
        .api_stream(TorrentIdOrHash::parse(&hash).unwrap(), 0)
        .await
        .unwrap();
    let mut stream = CacheStream::new(Box::new(inner), cache.clone(), 0, size as u64, reopen);
    let mut got = vec![0u8; size];
    let mut at = 0;
    let mut most = 0;
    while at < size {
        let end = (at + (4 << 20)).min(size);
        tokio::time::timeout(
            std::time::Duration::from_secs(60),
            stream.read_exact(&mut got[at..end]),
        )
        .await
        .expect("the stream stalled")
        .unwrap();
        assert_eq!(&got[at..end], &video[at..end], "bytes at {at}");
        most = most.max(cache.used());
        at = end;
    }
    assert!(most <= cache.limit_bytes() + (4 << 20), "{most}");
    assert!(cache.used() <= cache.limit_bytes());
    assert!(!cache.has_at(0));

    let before = reloads.load(Ordering::SeqCst);
    stream.seek(io::SeekFrom::Start(0)).await.unwrap();
    let mut start = vec![0u8; 2 << 20];
    tokio::time::timeout(
        std::time::Duration::from_secs(60),
        stream.read_exact(&mut start),
    )
    .await
    .expect("seeking back stalled")
    .unwrap();
    assert_eq!(&start[..], &video[..2 << 20]);
    assert!(reloads.load(Ordering::SeqCst) > before);
    drop(stream);

    assert!(std::fs::read_to_string(state.join("session.json"))
        .unwrap()
        .contains(&hash));
    leecher
        .delete(TorrentIdOrHash::parse(&hash).unwrap(), true)
        .await
        .unwrap();
    assert!(!state.join(format!("{hash}.bitv")).exists());
    assert!(!std::fs::read_to_string(state.join("session.json"))
        .unwrap()
        .contains(&hash));
    leecher.stop().await;
    seeder.stop().await;
    std::fs::remove_dir_all(&root).ok();
}

impl MemoryCache {
    fn limit_bytes_raw(&self) -> u64 {
        self.limit_bytes
    }
}
