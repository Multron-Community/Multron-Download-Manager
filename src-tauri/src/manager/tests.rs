#[test]
fn list_changes_are_sent_at_a_pace_the_window_can_follow() {
    use super::{Pace, Turn};
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut pace = Pace::default();
    assert_eq!(pace.ask(at(0)), Turn::Now);
    pace.sent(at(0), 800);
    assert_eq!(pace.ask(at(30)), Turn::After(Duration::from_millis(100)));
    assert_eq!(pace.ask(at(40)), Turn::Planned);
    pace.free();
    assert_eq!(pace.ask(at(130)), Turn::Now);
    pace.sent(at(130), 0);
    assert_eq!(pace.ask(at(160)), Turn::Now);
    assert_eq!(Pace::gap(1_000_000), Duration::from_millis(1500));
    let mut sent = 0;
    let mut pace = Pace::default();
    for ms in 0..10_000 {
        if let Turn::Now = pace.ask(at(ms)) {
            pace.sent(at(ms), 1000);
            pace.planned = false;
            sent += 1;
        }
    }
    assert!(
        (50..=70).contains(&sent),
        "{sent} whole lists in ten seconds"
    );
}

#[test]
fn a_new_download_can_go_before_everything_that_waits() {
    let entry = |kind, status, order| {
        let mut rec = blank_record("https://a.example/f");
        rec.kind = kind;
        rec.status = status;
        rec.queue_order = order;
        Entry {
            rec,
            live: Live::default(),
            run: None,
        }
    };
    assert_eq!(first_place(&[], 500), 500);
    let entries = [
        entry(Kind::Http, Status::Queued, 100),
        entry(Kind::Torrent, Status::Active, 90),
        entry(Kind::Torrent, Status::Completed, 5),
        entry(Kind::Http, Status::Completed, 1),
    ];
    assert_eq!(first_place(&entries, 500), 89);
}

fn some_run() -> Running {
    Running {
        cancel: CancellationToken::new(),
        progress: None,
        limiter: Arc::new(Limiter::new(0)),
        last_received: 0,
        last_tick: Instant::now(),
        ema: 0.0,
        handle: None,
        media_attempt: None,
        progress_base: 0,
        progress_total: None,
        peak: 0,
    }
}

#[test]
fn going_on_before_the_pause_is_over_is_not_forgotten() {
    let mut rec = blank_record("https://a.example/f");
    rec.status = Status::Queued;
    let mut e = Entry {
        rec,
        live: Live::default(),
        run: None,
    };
    assert!(e.claim(some_run()) && !e.ends_first());
    e.queue_again();
    assert_eq!(e.rec.status, Status::Active);
    e.rec.status = Status::Paused;
    e.queue_again();
    assert_eq!(e.rec.status, Status::Queued);
    assert!(e.ends_first() && !e.can_start() && !is_waiting(&e));
    assert!(!e.claim(some_run()));
    e.run = None;
    assert!(!e.ends_first() && is_waiting(&e) && e.claim(some_run()));
    e.run = None;
    e.rec.status = Status::Completed;
    e.queue_again();
    assert_eq!(e.rec.status, Status::Completed);
}

fn waiting(url: &str, order: i64, priority: i8) -> Entry {
    let mut rec = blank_record(url);
    rec.status = Status::Queued;
    rec.queue_order = order;
    rec.priority = priority;
    Entry {
        rec,
        live: Live::default(),
        run: None,
    }
}

#[test]
fn a_dead_server_gives_way_to_the_next_download_from_elsewhere() {
    let dead = "https://dead.example";
    let mut list = vec![
        waiting("https://dead.example/2", 1, 1),
        waiting("https://b.example/x", 5, 0),
        waiting("https://a.example/y", 3, 0),
    ];
    let next = next_elsewhere(&list, dead).unwrap();
    assert_eq!(next.origin, "https://a.example");
    assert_eq!((next.priority, next.last), (0, 5));
    list[2].rec.status = Status::Paused;
    list[1].rec.status = Status::Active;
    assert!(next_elsewhere(&list, dead).is_none(), "nobody else waits");
    assert!(next_elsewhere(&[], dead).is_none());
}

#[test]
fn a_torrent_is_known_before_it_reached_the_engine() {
    let hash = |h: &str| Some(h.to_string());
    let mut e = waiting("magnet:?xt=urn:btih:aa", 1, 0);
    assert!(!e.is_torrent(&None) && !e.is_torrent(&hash("aa")));
    e.live.hash = hash("aa");
    assert!(e.is_torrent(&hash("AA")) && !e.is_torrent(&hash("bb")));
    e.rec.torrent = Some(TorrentOptions {
        info_hash: hash("BB"),
        ..Default::default()
    });
    assert!(e.is_torrent(&hash("bb")) && e.is_torrent(&hash("aa")));
}

#[test]
fn a_download_is_started_by_one_starter_only() {
    let run = some_run;
    for _ in 0..200 {
        let mut rec = blank_record("https://a.example/f");
        rec.status = Status::Queued;
        let entry = Mutex::new(Entry {
            rec,
            live: Live::default(),
            run: None,
        });
        let started: usize = std::thread::scope(|s| {
            let starters: Vec<_> = (0..4)
                .map(|_| {
                    s.spawn(|| {
                        let won = entry.lock().claim(run());
                        if won {
                            let mut e = entry.lock();
                            e.run = None;
                            e.rec.status = Status::Completed;
                        }
                        won
                    })
                })
                .collect();
            starters
                .into_iter()
                .map(|t| usize::from(t.join().unwrap()))
                .sum()
        });
        assert_eq!(started, 1);
        assert_eq!(entry.lock().rec.status, Status::Completed);
    }
}

#[test]
fn the_queue_starts_with_the_highest_priority() {
    let entry = |id: &str, priority: i8, order: i64| {
        let mut rec = super::blank_record("https://example.com/a");
        rec.id = id.into();
        rec.priority = priority;
        rec.queue_order = order;
        Entry {
            rec,
            live: Live::default(),
            run: None,
        }
    };
    let entries = [
        entry("low", -1, 1),
        entry("second", 0, 3),
        entry("first", 0, 2),
        entry("high", 1, 9),
    ];
    let places = super::Manager::queue_places(&entries);
    let place = |id: &str| places[id];
    assert_eq!(
        (place("high"), place("first"), place("second"), place("low")),
        (1, 2, 3, 4)
    );
    let old: DownloadRecord =
        serde_json::from_value(serde_json::to_value(&entries[1].rec).unwrap()).unwrap();
    assert_eq!(old.priority, 0);
    assert!(serde_json::to_value(&entries[1].rec)
        .unwrap()
        .get("priority")
        .is_none());
}

#[test]
fn a_moved_download_takes_the_priority_of_its_new_place() {
    let w = |priority: i8| super::Waiting {
        id: String::new(),
        order: 0,
        priority,
    };
    let queue = [w(1), w(0), w(0), w(-1)];
    assert_eq!(super::priority_at(&queue, 0, 0), 1);
    assert_eq!(super::priority_at(&queue, 1, 0), 0);
    assert_eq!(super::priority_at(&queue, 1, 1), 1);
    assert_eq!(super::priority_at(&queue, 2, 1), 0);
    assert_eq!(super::priority_at(&queue, 4, 1), -1);
    assert_eq!(super::priority_at(&[], 0, 1), 1);
}

#[test]
fn only_running_downloads_go_on_after_a_restart() {
    let mut rec = super::blank_record("https://example.com/a");
    rec.status = Status::Active;
    assert!(super::goes_on_later(true, &rec));
    assert!(!super::goes_on_later(false, &rec));
    for status in [
        Status::Paused,
        Status::Failed,
        Status::Completed,
        Status::Queued,
    ] {
        rec.status = status;
        assert!(!super::goes_on_later(true, &rec));
    }
}

#[test]
fn folder_rules_can_be_for_torrents_downloads_or_both() {
    use crate::settings::FileRule;
    let movies = if cfg!(windows) {
        "D:\\Movies"
    } else {
        "/movies"
    };
    let rule = |applies: &str| FileRule {
        pattern: "mkv, mp4".into(),
        target: movies.into(),
        applies_to: applies.into(),
        ..Default::default()
    };
    let old: FileRule = serde_json::from_str(
        r#"{"enabled":true,"field":"ext","pattern":"mkv","action":"move","target":"/m"}"#,
    )
    .unwrap();
    assert!(old.for_downloads() && !old.for_torrents());
    assert_eq!(
        super::torrent_rule_dir(&[rule("downloads")], "magnet:?x", "film.mkv"),
        None
    );
    assert_eq!(
        super::torrent_rule_dir(&[rule("torrents")], "magnet:?x", "film.mkv").as_deref(),
        Some(movies)
    );
    assert_eq!(
        super::torrent_rule_dir(&[rule("all")], "magnet:?x", "film.MP4").as_deref(),
        Some(movies)
    );
    assert_eq!(
        super::torrent_rule_dir(&[rule("all")], "magnet:?x", "song.flac"),
        None
    );
    assert_eq!(
        super::torrent_rule_dir(&[rule("all")], "magnet:?x", ""),
        None
    );
    assert!(!rule("torrents").for_downloads() && rule("all").for_downloads());
    let relative = FileRule {
        target: "Movies".into(),
        ..rule("all")
    };
    assert_eq!(
        super::torrent_rule_dir(&[relative], "magnet:?x", "film.mkv"),
        None
    );
}

#[test]
fn only_usable_dht_addresses_are_kept() {
    assert_eq!(
        super::torrents::dht_nodes(
            " router.bittorrent.com:6881, bad ;[::1]:7000\n:80 host:99999 a:1"
        ),
        ["router.bittorrent.com:6881", "[::1]:7000", "a:1"]
    );
    assert!(super::torrents::dht_nodes("  ").is_empty());
}

#[test]
fn the_connection_settings_reach_the_engine() {
    let plain = super::engine_tuning(&Settings::default());
    assert_eq!(plain, librqbit::Tuning::default());
    let ports = |from, to| {
        super::engine_tuning(&Settings {
            torrent_out_port_from: from,
            torrent_out_port_to: to,
            ..Settings::default()
        })
        .outgoing_ports
    };
    assert_eq!(ports(0, 0), None);
    assert_eq!(ports(0, 5000), Some((5000, 5000)));
    assert_eq!(ports(5000, 0), Some((5000, 5000)));
    assert_eq!(ports(5000, 5010), Some((5000, 5010)));
    assert_eq!(ports(5010, 5000), Some((5000, 5010)));
    let set = super::engine_tuning(&Settings {
        torrent_dials_per_second: 40,
        torrent_max_connections: 7,
        torrent_request_window: 64,
        torrent_block_low_ports: true,
        torrent_one_per_address: true,
        torrent_limit_local: false,
        torrent_announce_port: 4000,
        ..Settings::default()
    });
    assert_eq!(
        (
            set.dials_per_second,
            set.connections,
            set.request_window,
            set.announced_port
        ),
        (40, 7, 64, 4000)
    );
    assert!(set.block_privileged_ports && set.one_per_address && set.local_unlimited);
}

#[test]
fn trackers_are_shared_only_between_public_copies() {
    let hash = "ab".repeat(20);
    let magnet = format!("magnet:?xt=urn:btih:{hash}&tr=http%3A%2F%2Fa.example%2Fannounce");
    let (found, list) = super::shared_trackers(&magnet, None, None).unwrap();
    assert!(found.eq_ignore_ascii_case(&hash));
    assert_eq!(list, ["http://a.example/announce"]);
    let bare = format!("magnet:?xt=urn:btih:{hash}");
    assert!(super::shared_trackers(&bare, None, None).is_none());
    assert!(super::shared_trackers("https://a.example/x.zip", None, None).is_none());
    let file = |private: &str| {
        format!(
            "d8:announce25:http://b.example/announce4:infod6:lengthi1e4:name1:a12:piece lengthi16384e6:pieces20:{}{private}ee",
            "x".repeat(20)
        )
    };
    let open = file("");
    let (found, list) = super::shared_trackers("", Some(open.as_bytes()), Some(&hash)).unwrap();
    assert_eq!(
        (found, list),
        (hash.clone(), vec!["http://b.example/announce".into()])
    );
    let closed = file("7:privatei1e");
    assert!(super::shared_trackers("", Some(closed.as_bytes()), Some(&hash)).is_none());
    assert!(super::shared_trackers("", Some(b"not a torrent"), Some(&hash)).is_none());
    let own = super::shared_trackers("", Some(open.as_bytes()), None).unwrap();
    assert_eq!(Some(own.0), crate::trackers::info_hash(open.as_bytes()));
}

#[tokio::test]
async fn redirects_never_lead_into_the_own_network() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut tcp, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = tcp.read(&mut buf).await.unwrap_or(0);
                let asked = String::from_utf8_lossy(&buf[..n]).into_owned();
                let reply = if asked.starts_with("GET /in ") {
                    format!("HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:{}/end\r\ncontent-length: 0\r\nconnection: close\r\n\r\n", addr.port())
                } else if asked.starts_with("GET /out ") {
                    format!("HTTP/1.1 302 Found\r\nlocation: http://other.example:{}/end\r\ncontent-length: 0\r\nconnection: close\r\n\r\n", addr.port())
                } else {
                    "HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok"
                        .to_string()
                };
                let _ = tcp.write_all(reply.as_bytes()).await;
            });
        }
    });
    let client = |private: bool| {
        reqwest::Client::builder()
            .no_proxy()
            .resolve("outside.example", addr)
            .resolve("other.example", addr)
            .redirect(super::redirect_policy(
                true,
                private.then(|| std::sync::Arc::new(super::HomeGuard::default())),
            ))
            .build()
            .unwrap()
    };
    let outside = |path: &str| format!("http://outside.example:{}/{path}", addr.port());
    let refused = client(true).get(outside("in")).send().await.unwrap_err();
    assert!(refused.is_redirect(), "{refused:?}");
    struct Names(std::sync::Arc<super::HomeGuard>, std::net::SocketAddr);
    impl reqwest::dns::Resolve for Names {
        fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
            let found = match name.as_str() {
                "outside.example" => Ok(()),
                host => self.0.found(host, &[self.1]),
            };
            let address = self.1;
            Box::pin(async move {
                found?;
                Ok(Box::new(std::iter::once(address)) as reqwest::dns::Addrs)
            })
        }
    }
    let guard = std::sync::Arc::new(super::HomeGuard::default());
    let by_name = reqwest::Client::builder()
        .no_proxy()
        .dns_resolver(std::sync::Arc::new(Names(guard.clone(), addr)))
        .redirect(super::redirect_policy(true, Some(guard)))
        .build()
        .unwrap();
    let refused = by_name.get(outside("out")).send().await.unwrap_err();
    assert!(
        format!("{:?}", refused).contains("local network"),
        "{refused:?}"
    );
    assert!(client(false)
        .get(outside("in"))
        .send()
        .await
        .unwrap()
        .status()
        .is_success());
    assert!(client(true)
        .get(outside("out"))
        .send()
        .await
        .unwrap()
        .status()
        .is_success());
    let inside = format!("http://127.0.0.1:{}/in", addr.port());
    assert!(client(true)
        .get(inside)
        .send()
        .await
        .unwrap()
        .status()
        .is_success());
}

#[test]
fn torrents_get_their_own_folder_and_a_copy_of_the_torrent_file() {
    let base = std::env::temp_dir().join(format!("mdm-copy-{}", std::process::id()));
    let downloads = base.join("Downloads");
    let dir = super::default_torrent_dir(&downloads.to_string_lossy());
    assert_eq!(Path::new(&dir), downloads.join("Torrents"));
    assert_eq!(super::default_torrent_dir("  "), "");
    let copies = base.join("copies");
    let hash = "ab".repeat(20);
    let first =
        super::torrents::copy_torrent_file(&copies.to_string_lossy(), "Big: file?", &hash, b"one")
            .unwrap();
    assert_eq!(std::fs::read(&first).unwrap(), b"one");
    let same =
        super::torrents::copy_torrent_file(&copies.to_string_lossy(), "Big: file?", &hash, b"one")
            .unwrap();
    assert_eq!(first, same);
    let other =
        super::torrents::copy_torrent_file(&copies.to_string_lossy(), "Big: file?", &hash, b"two")
            .unwrap();
    assert_ne!(first, other);
    assert_eq!(std::fs::read(&first).unwrap(), b"one");
    assert_eq!(std::fs::read(&other).unwrap(), b"two");
    assert!(super::torrents::copy_torrent_file("", "x", &hash, b"one").is_none());
    let empty =
        super::torrents::copy_torrent_file(&copies.to_string_lossy(), "", &hash, b"three").unwrap();
    assert!(empty
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with(&hash));
    std::fs::remove_dir_all(&base).ok();
}

use super::*;

#[test]
fn a_stale_window_does_not_undo_other_settings() {
    let saved = Settings {
        remember_dir: true,
        remembered_dir: "D:\\Games".into(),
        ..Settings::default()
    };
    let stale = serde_json::to_value(Settings::default()).unwrap();
    let mut next = stale.clone();
    next["askRememberFinish"] = true.into();
    let merged = merge_setting_changes(&saved, &stale, &next).unwrap();
    assert!(merged.remember_dir);
    assert_eq!(merged.remembered_dir, "D:\\Games");
    assert!(merged.ask_remember_finish);
    let mut unticked = serde_json::to_value(&saved).unwrap();
    unticked["rememberDir"] = false.into();
    let merged =
        merge_setting_changes(&saved, &serde_json::to_value(&saved).unwrap(), &unticked).unwrap();
    assert!(!merged.remember_dir);
    assert!(merge_setting_changes(&saved, &stale, &serde_json::json!([1])).is_err());
}

#[test]
fn missing_torrent_files_are_named_in_the_users_language() {
    let error = format!("x: {}a/b.mkv", librqbit::FILES_MISSING);
    let en = missing_files(Some(&error), "en").unwrap();
    let tr = missing_files(Some(&error), "tr").unwrap();
    assert!(en.contains("(a/b.mkv)") && tr.contains("(a/b.mkv)"));
    assert_ne!(en, tr);
    assert!(missing_files(Some("disk full"), "en").is_none());
    assert!(missing_files(None, "en").is_none());
}

#[test]
fn a_missing_download_folder_is_named() {
    let dir = std::env::temp_dir().join(format!("mdm-missing-{}", std::process::id()));
    let name = dir.to_string_lossy().into_owned();
    assert!(missing_folder(&name, "en").is_some_and(|m| m.contains(&name)));
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(missing_folder(&name, "en"), None);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_upload_counter_survives_a_pause() {
    let mut total = 500u64;
    let mut last = 0;
    for now in [100, 250, 0, 0, 40, 90] {
        total += super::newly_sent(last, now);
        last = now;
    }
    assert_eq!(total, 500 + 250 + 90);
}

#[tokio::test]
async fn recycling_reports_only_the_files_that_stayed() {
    fn fake(p: &Path) -> std::io::Result<()> {
        if p.ends_with("stuck") {
            return Err(std::io::Error::other("in use"));
        }
        Ok(())
    }
    let failed = recycle_paths(vec!["gone".into(), "stuck".into()], fake).await;
    assert_eq!(failed, vec![PathBuf::from("stuck")]);
}

#[test]
fn small_files_start_beside_the_queue_limit() {
    let q = |list: &[(&str, bool)]| -> Vec<(String, bool)> {
        list.iter().map(|(i, s)| (i.to_string(), *s)).collect()
    };
    let queued = q(&[("big1", false), ("s1", true), ("big2", false), ("s2", true)]);
    assert_eq!(
        pick_queued(&[false, false], queued.clone(), 2, 4),
        ["s1", "s2"]
    );
    assert_eq!(
        pick_queued(&[false, false], queued.clone(), 2, 0),
        Vec::<String>::new()
    );
    assert_eq!(pick_queued(&[], queued.clone(), 2, 0), ["big1", "s1"]);
    assert_eq!(
        pick_queued(&[true; 6], queued.clone(), 2, 4),
        Vec::<String>::new()
    );
    assert_eq!(
        pick_queued(&[true; 4], queued.clone(), 2, 4),
        ["big1", "s1"]
    );
    assert_eq!(
        pick_queued(&[true, false], queued, 2, 4),
        ["big1", "s1", "s2"]
    );

    let mut rec = blank_record("https://example.com/a.jpg");
    rec.total = Some(3 * 1024 * 1024);
    assert!(is_small_file(&rec));
    rec.total = Some(SMALL_FILE + 1);
    assert!(!is_small_file(&rec));
    rec.total = None;
    assert!(!is_small_file(&rec));
}

fn view(id: &str, downloaded: u64) -> DownloadView {
    let mut record = blank_record(&format!("https://example.com/{id}"));
    record.id = id.into();
    record.downloaded = downloaded;
    record.created_at = 0;
    record.queue_order = 0;
    DownloadView {
        record,
        live: Live::default(),
        queue_pos: None,
    }
}

#[test]
fn saves_asked_for_together_are_written_once_and_miss_nothing() {
    let dir = std::env::temp_dir().join(format!("multron-save-group-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("downloads.json");
    let (written, tickets) = (Mutex::new(0), AtomicU64::new(0));
    let list = Mutex::new(Vec::new());
    let writes = AtomicU64::new(0);
    let saved =
        || -> Vec<DownloadRecord> { serde_json::from_slice(&std::fs::read(&db).unwrap()).unwrap() };
    std::thread::scope(|s| {
        for t in 0..8 {
            let (written, tickets, list, writes, db, saved) =
                (&written, &tickets, &list, &writes, &db, &saved);
            s.spawn(move || {
                for n in 0..10 {
                    let id = format!("{t}-{n}");
                    list.lock().push(view(&id, 0).record);
                    write_together(written, db, tickets, || {
                        let list = list.lock();
                        let seq = tickets.fetch_add(1, Ordering::SeqCst) + 1;
                        let copy = list.clone();
                        drop(list);
                        writes.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(5));
                        (seq, copy)
                    });
                    let _held = written.lock();
                    assert!(saved().iter().any(|r| r.id == id), "{id} was not saved");
                }
            });
        }
    });
    assert_eq!(saved().len(), 80);
    let writes = writes.load(Ordering::SeqCst);
    assert!(writes < 60, "{writes} writes for 80 requests");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_older_save_never_overwrites_a_newer_one() {
    let dir = std::env::temp_dir().join(format!("multron-save-order-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("downloads.json");
    let written = Mutex::new(0);
    let newer = vec![view("b", 0).record];
    let older = vec![view("a", 0).record, view("b", 0).record];
    write_newer(&written, &db, 2, &newer);
    write_newer(&written, &db, 1, &older);
    let saved: Vec<DownloadRecord> = serde_json::from_slice(&std::fs::read(&db).unwrap()).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].id, "b");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sends_only_downloads_that_changed() {
    let mut sent = SentViews::default();
    let first = [view("a", 0), view("b", 0), view("c", 0)];
    assert_eq!(sent.update(&first), Changes::All);
    assert_eq!(sent.update(&first), Changes::None);
    let progress = [view("a", 0), view("b", 512), view("c", 0)];
    assert_eq!(sent.update(&progress), Changes::Some(vec![1]));
    let mut live = progress.clone();
    live[2].live.speed = 100;
    assert_eq!(sent.update(&live), Changes::Some(vec![2]));
    let removed = [live[0].clone(), live[2].clone()];
    assert_eq!(sent.update(&removed), Changes::All);
    let reordered = [removed[1].clone(), removed[0].clone()];
    assert_eq!(sent.update(&reordered), Changes::All);
    assert_eq!(sent.update(&reordered), Changes::None);
}

#[test]
fn a_borrowed_view_is_sent_exactly_like_a_copied_one() {
    let mut v = view("a", 512);
    v.record.cookie_header = Some("x=1".into());
    v.record.tags = vec!["one".into(), "two".into()];
    v.live.speed = 77;
    v.queue_pos = Some(3);
    let copied = serde_json::to_vec(&v).unwrap();
    let borrowed = serde_json::to_vec(&crate::model::ViewRef {
        record: &v.record,
        live: &v.live,
        queue_pos: v.queue_pos,
    })
    .unwrap();
    assert_eq!(copied, borrowed);
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    h.write(&copied);
    assert_eq!(view_hash(&v), h.finish());
}

#[test]
fn finding_changes_in_a_long_list_is_quick() {
    let list: Vec<DownloadView> = (0..3000)
        .map(|i| {
            let mut v = view(&format!("d{i}"), i);
            v.record.segments = (0..32)
                .map(|n| crate::model::SegmentState {
                    start: n * 1000,
                    end: n * 1000 + 999,
                    pos: n * 1000 + 500,
                })
                .collect();
            v
        })
        .collect();
    let mut sent = SentViews::default();
    assert_eq!(sent.update(&list), Changes::All);
    let each = (0..10)
        .map(|_| {
            let started = std::time::Instant::now();
            assert_eq!(sent.update(&list), Changes::None);
            started.elapsed()
        })
        .min()
        .unwrap();
    println!("3000 downloads checked for changes in {each:?}");
    assert!(each < std::time::Duration::from_millis(250), "{each:?}");
}

#[tokio::test]
async fn every_request_of_the_app_uses_the_chosen_route() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let asked = tokio::spawn(async move {
        let mut names = Vec::new();
        for _ in 0..3 {
            let (mut tcp, _) = listener.accept().await.unwrap();
            let mut hello = [0u8; 2];
            tcp.read_exact(&mut hello).await.unwrap();
            let mut ways = vec![0u8; hello[1].into()];
            tcp.read_exact(&mut ways).await.unwrap();
            tcp.write_all(&[5, 0]).await.unwrap();
            let mut head = [0u8; 5];
            tcp.read_exact(&mut head).await.unwrap();
            assert_eq!(head[3], 3, "the site name must be looked up by Tor");
            let mut name = vec![0u8; head[4].into()];
            tcp.read_exact(&mut name).await.unwrap();
            names.push(String::from_utf8(name).unwrap());
            let _ = tcp.shutdown().await;
        }
        names
    });
    let mut s = Settings {
        tor_enabled: true,
        tor_proxy: format!("socks5h://127.0.0.1:{port}"),
        ..Default::default()
    };
    for client in [super::build_api_client(&s), super::build_engine_client(&s)] {
        assert!(client.get("http://site.invalid/").send().await.is_err());
    }
    s.tor_enabled = false;
    s.proxy_mode = "manual".into();
    s.proxy_type = "socks5h".into();
    s.proxy_host = "127.0.0.1".into();
    s.proxy_port = port;
    assert!(super::build_api_client(&s)
        .get("http://site.invalid/")
        .send()
        .await
        .is_err());
    assert_eq!(asked.await.unwrap(), ["site.invalid"; 3]);
    assert!(!s.tor_stops_torrents());
    s.tor_enabled = true;
    assert!(s.tor_stops_torrents());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "opens real download pages (VideoLAN, Eclipse, Apache)"]
async fn live_download_pages_lead_to_files() {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()
        .unwrap();
    let ua = Settings::default().user_agent;
    let pages = [
        ("https://get.videolan.org/vlc/3.0.24/win64/vlc-3.0.24-win64.exe", "vlc-3.0.24-win64.exe"),
        ("https://get.videolan.org/vlc/3.0.24/macosx/vlc-3.0.24-universal.dmg", "vlc-3.0.24-universal.dmg"),
        ("https://www.eclipse.org/downloads/download.php?file=/oomph/epp/2025-09/R/eclipse-inst-jre-win64.exe", "eclipse-inst-jre-win64.exe"),
        ("https://www.apache.org/dyn/closer.lua/maven/maven-3/3.9.11/binaries/apache-maven-3.9.11-bin.zip", "apache-maven-3.9.11-bin.zip"),
        ("https://www.gezginler.net/indir/i/1740/x64/", ".exe"),
        ("https://www.gezginler.net/indir/i/2247/", ".exe"),
        ("https://www.gezginler.net/indir/i/4182/", ".exe"),
    ];
    for (page, name) in pages {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_str(&ua).unwrap());
        let (target, file) = follow_download_page(&client, page, &mut headers)
            .await
            .unwrap_or_else(|| panic!("no file found behind {page}"));
        println!(
            "{page}\n  -> {target} {:?} {:?} resumable={}",
            file.total, file.content_type, file.resumable
        );
        assert!(target.ends_with(name), "{target}");
        assert!(!is_html(file.content_type.as_deref()));
        assert!(file.total.unwrap_or(0) > 1_000_000);
    }
}

#[test]
fn sha_normalization() {
    let h = "A".repeat(64);
    assert_eq!(normalize_sha(Some(&h)).unwrap(), Some("a".repeat(64)));
    assert_eq!(
        normalize_sha(Some(&format!("{h}  file.iso"))).unwrap(),
        Some("a".repeat(64))
    );
    assert!(normalize_sha(Some("abc")).is_err());
    assert_eq!(normalize_sha(Some("  ")).unwrap(), None);
}

#[test]
fn a_second_address_gets_no_secrets_of_the_first() {
    let mut rec = blank_record("https://files.example/a.bin");
    assert!(rec.may_send_secrets());
    let old = rec.move_to("https://mirror.example/a.bin".into());
    assert_eq!(old, "https://files.example/a.bin");
    assert!(!rec.may_send_secrets());
    rec.move_to("https://other.example/a.bin".into());
    assert!(!rec.may_send_secrets());
    rec.move_to("http://files.example/a.bin".into());
    assert!(!rec.may_send_secrets());
    rec.move_to("https://cdn.files.example/a.bin".into());
    assert!(rec.may_send_secrets());
    rec.move_to(old);
    assert!(rec.may_send_secrets());
}

#[test]
fn a_torrent_has_a_name_before_its_file_list_is_known() {
    let magnet = |rest: &str| {
        first_torrent_name(
            &format!("magnet:?xt=urn:btih:{}{rest}", "a".repeat(40)),
            None,
        )
    };
    assert_eq!(magnet("&dn=My+Disk%20%C4%B1").as_deref(), Some("My Disk ı"));
    assert_eq!(magnet("&dn=%20"), None);
    assert_eq!(magnet(""), None);
    assert_eq!(
        magnet(&format!("&dn={}", "x".repeat(900))).unwrap().len(),
        200
    );
    let file = |f: &str| first_torrent_name("", Some(f));
    assert_eq!(file("/tmp/Disk 1.2.torrent").as_deref(), Some("Disk 1.2"));
    assert_eq!(file("/data/incoming-12ab.torrent"), None);
    assert_eq!(
        first_torrent_name("https://a.example/x.torrent", None),
        None
    );
}

#[test]
fn cookies_for_host() {
    let c = vec![
        BrowserCookie {
            name: "a".into(),
            value: "1".into(),
            domain: ".example.com".into(),
            path: "/".into(),
            secure: false,
            http_only: false,
            expiration_date: None,
        },
        BrowserCookie {
            name: "b".into(),
            value: "2".into(),
            domain: "other.org".into(),
            path: "/".into(),
            secure: false,
            http_only: false,
            expiration_date: None,
        },
    ];
    assert_eq!(
        cookie_header(&c, "https://dl.example.com/x").as_deref(),
        Some("a=1")
    );
}

#[test]
fn overall_progress_percent() {
    assert_eq!(OverallProgress::Fraction(0.456).percent(), Some(45));
    assert_eq!(OverallProgress::Fraction(1.2).percent(), Some(100));
    assert_eq!(OverallProgress::Unknown.percent(), None);
    assert_eq!(OverallProgress::Idle.percent(), None);
}

#[tokio::test]
async fn deletes_unfinished_media_leftovers() {
    let dir = std::env::temp_dir().join(format!("mdm-del-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let dest = dir.join("Clip [abc].f137.mp4");
    for name in [
        "Clip [abc].f137.mp4.part",
        "Clip [abc].f137.mp4.ytdl",
        "Clip [abc].f137.mp4.part-Frag12",
        "Clip [abc].f137.mp4.part-Frag13.part",
        "keep.mp4",
    ] {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    let failed = delete_paths(media_leftovers(&dest)).await;
    assert!(failed.is_empty());
    let left: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, vec!["keep.mp4".to_string()]);
    std::fs::remove_dir_all(&dir).ok();
}
