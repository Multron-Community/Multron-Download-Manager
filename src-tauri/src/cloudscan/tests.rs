use super::*;
use std::sync::atomic::AtomicUsize;
use tokio::net::TcpListener;
use tokio_tungstenite::accept_async;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mdm-cloud-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[derive(Clone, Default)]
struct Fake {
    known: Option<String>,
    unknown_by_hash: bool,
    hold_first: bool,
    keep_held: bool,
    brotli: bool,
    pipeline: u64,
    drop_uploads: usize,
    result_delay: Duration,
    leave_after: Duration,
    reject: bool,
    silent: bool,
}

#[derive(Default)]
struct Log {
    uploaded: Mutex<Vec<u8>>,
    connections: AtomicUsize,
    pings: AtomicUsize,
    rescans: AtomicUsize,
    compressed: AtomicUsize,
    drops: AtomicUsize,
    finished: tokio::sync::Notify,
}

async fn fake(cfg: Fake) -> (String, Arc<Log>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let log = Arc::new(Log::default());
    let shared = log.clone();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let cfg = cfg.clone();
            let log = shared.clone();
            tokio::spawn(async move {
                let Ok(mut ws) = accept_async(tcp).await else {
                    return;
                };
                log.connections.fetch_add(1, Ordering::Relaxed);
                let mut held: Option<u64> = None;
                let mut first_check = true;
                let mut upload: Option<(u64, usize, bool)> = None;
                let mut buffer: Vec<u8> = Vec::new();
                let mut later: Vec<(Instant, Value)> = Vec::new();
                loop {
                    let next = later.iter().map(|(at, _)| *at).min();
                    let msg = tokio::select! {
                        m = ws.next() => m,
                        _ = log.finished.notified(), if held.is_some() && !cfg.keep_held => {
                            if let Some(h) = held.take() {
                                let r = json!({ "type": "result", "id": h, "antivirus": { "verdict": "clean" } });
                                let _ = ws.send(Message::text(r.to_string())).await;
                            }
                            continue;
                        }
                        _ = tokio::time::sleep_until(next.unwrap_or_else(|| Instant::now() + Duration::from_secs(3600)).into()), if next.is_some() => {
                            let now = Instant::now();
                            let (due, rest): (Vec<_>, Vec<_>) = later.drain(..).partition(|(at, _)| *at <= now);
                            later = rest;
                            for (_, v) in due {
                                let _ = ws.send(Message::text(v.to_string())).await;
                            }
                            continue;
                        }
                    };
                    let Some(Ok(msg)) = msg else { break };
                    if msg.is_ping() && cfg.leave_after > Duration::ZERO {
                        break;
                    }
                    let mut replies: Vec<Value> = Vec::new();
                    match msg {
                        Message::Text(text) => {
                            let v: Value = serde_json::from_str(text.as_str()).unwrap();
                            match v["type"].as_str().unwrap() {
                                "hello" => {
                                    assert_eq!(v["client"], CLIENT);
                                    if cfg.reject {
                                        replies.push(
                                            json!({ "type": "error", "message": "bad token" }),
                                        );
                                    } else {
                                        let mut ok = json!({ "type": "hello_ok", "version": 3 });
                                        if cfg.pipeline > 0 {
                                            ok["pipeline"] = json!(cfg.pipeline);
                                        }
                                        if cfg.brotli {
                                            ok["encodings"] = json!(["br"]);
                                        }
                                        replies.push(ok);
                                    }
                                }
                                "check" if !cfg.silent => {
                                    for item in v["items"].as_array().unwrap() {
                                        let id = item["id"].as_u64().unwrap();
                                        assert!(item.get("path").is_none());
                                        if cfg.hold_first && first_check {
                                            first_check = false;
                                            held = Some(id);
                                            continue;
                                        }
                                        first_check = false;
                                        let sha = item["sha256"].as_str().unwrap();
                                        replies.push(if Some(sha) == cfg.known.as_deref() {
                                            json!({ "type": "result", "id": id, "antivirus": { "verdict": "malicious" }, "threat": { "indicator": { "name": "Test.Eicar" } } })
                                        } else if cfg.unknown_by_hash {
                                            json!({ "type": "result", "id": id, "antivirus": { "verdict": "unknown" } })
                                        } else {
                                            json!({ "type": "need_upload", "id": id })
                                        });
                                    }
                                }
                                "scan" => {
                                    let id = v["id"].as_u64().unwrap();
                                    if v["rescan"] == true {
                                        log.rescans.fetch_add(1, Ordering::Relaxed);
                                    }
                                    let packed = v["encoding"] == "br";
                                    let len = if packed {
                                        log.compressed.fetch_add(1, Ordering::Relaxed);
                                        v["csize"].as_u64().unwrap()
                                    } else {
                                        v["size"].as_u64().unwrap()
                                    };
                                    upload = Some((id, len as usize, packed));
                                    buffer.clear();
                                    replies.push(json!({ "type": "send_file", "id": id }));
                                }
                                _ => {}
                            }
                        }
                        Message::Binary(data) => {
                            if log.drops.load(Ordering::Relaxed) < cfg.drop_uploads {
                                log.drops.fetch_add(1, Ordering::Relaxed);
                                break;
                            }
                            buffer.extend_from_slice(&data);
                            if let Some((id, len, packed)) = upload {
                                if buffer.len() >= len {
                                    let plain = if packed {
                                        let mut out = Vec::new();
                                        brotli::BrotliDecompress(&mut &buffer[..], &mut out)
                                            .unwrap();
                                        out
                                    } else {
                                        buffer.clone()
                                    };
                                    log.uploaded.lock().unwrap().extend_from_slice(&plain);
                                    let result = json!({ "type": "result", "id": id, "antivirus": { "verdict": "clean" } });
                                    if cfg.result_delay > Duration::ZERO {
                                        later.push((Instant::now() + cfg.result_delay, result));
                                    } else {
                                        replies.push(result);
                                    }
                                    if let Some(h) = held.take().filter(|_| !cfg.keep_held) {
                                        replies.push(json!({ "type": "result", "id": h, "antivirus": { "verdict": "clean" } }));
                                    }
                                    log.finished.notify_waiters();
                                    upload = None;
                                }
                            }
                        }
                        Message::Ping(_) => {
                            log.pings.fetch_add(1, Ordering::Relaxed);
                        }
                        Message::Close(_) => break,
                        _ => {}
                    }
                    for r in replies {
                        if ws.send(Message::text(r.to_string())).await.is_err() {
                            return;
                        }
                    }
                }
            });
        }
    });
    (format!("ws://{addr}/ws"), log)
}

fn quick() -> Tuning {
    Tuning {
        check_idle: Duration::from_millis(200),
        give_up: Duration::from_millis(600),
        delays: vec![Duration::from_millis(20)],
        keep_open: Duration::ZERO,
        ..Tuning::default()
    }
}

async fn run_with(
    server: &str,
    files: &[PathBuf],
    limit_mb: u32,
    stop: &AtomicBool,
    tune: &Tuning,
) -> (Summary, Vec<(PathBuf, FileVerdict)>, Vec<(usize, Stage)>) {
    let mut stages = Vec::new();
    let verdicts = run_scan(
        server,
        files,
        limit_mb,
        &Options::default(),
        stop,
        tune,
        |i, s| stages.push((i, s)),
        |_, _| {},
    )
    .await;
    (summarize(&verdicts, limit_mb), verdicts, stages)
}

async fn run(server: &str, files: &[PathBuf], limit_mb: u32) -> Summary {
    run_with(server, files, limit_mb, &AtomicBool::new(false), &quick())
        .await
        .0
}

async fn run_as(
    server: &str,
    files: &[PathBuf],
    options: &Options,
    tune: &Tuning,
) -> Vec<(PathBuf, FileVerdict)> {
    let stop = AtomicBool::new(false);
    run_scan(
        server,
        files,
        15,
        options,
        &stop,
        tune,
        |_, _| {},
        |_, _| {},
    )
    .await
}

#[tokio::test]
async fn many_files_are_read_at_once_and_keep_their_order() {
    let dir = temp("readers");
    let files: Vec<PathBuf> = (0..130)
        .map(|i| {
            let f = dir.join(format!("{i}.exe"));
            std::fs::write(&f, noise(3000 + i * 7, i as u64)).unwrap();
            f
        })
        .collect();
    let (server, _) = fake(Fake::default()).await;
    for readers in [0, 1, 3, 8, 50] {
        let options = Options {
            readers,
            connections: 1,
            ..Options::default()
        };
        let verdicts = run_as(&server, &files, &options, &quick()).await;
        assert_eq!(verdicts.len(), files.len());
        for (file, (path, v)) in files.iter().zip(&verdicts) {
            assert_eq!(file, path);
            let sha = hex::encode(Sha256::digest(std::fs::read(file).unwrap()));
            assert_eq!((v.verdict.as_str(), &v.sha256), ("clean", &sha));
        }
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_large_file_leaves_room_for_only_one_more() {
    let auto = Options::default();
    assert!((1..=4).contains(&auto.at_once()));
    let half = MAX_READERS / 2;
    assert_eq!(
        auto.share(LARGE_FILE + 1) as usize,
        half.max(MAX_READERS / auto.at_once())
    );
    for readers in 1..=MAX_READERS {
        let o = Options {
            readers,
            ..Options::default()
        };
        assert_eq!(o.at_once(), readers);
        assert!(o.share(LARGE_FILE + 1) as usize * readers <= MAX_READERS);
    }
}

#[tokio::test]
async fn the_next_scan_uses_the_open_connection() {
    let dir = temp("parked");
    let file = dir.join("a.exe");
    std::fs::write(&file, b"one").unwrap();
    let files = [file];
    let tune = Tuning {
        keep_open: Duration::from_secs(5),
        ..quick()
    };
    let (server, log) = fake(Fake::default()).await;
    for _ in 0..4 {
        let verdicts = run_as(&server, &files, &Options::default(), &tune).await;
        assert_eq!(verdicts[0].1.verdict, "clean");
    }
    assert_eq!(log.connections.load(Ordering::Relaxed), 1);
    let gone = Fake {
        leave_after: Duration::from_millis(1),
        ..Fake::default()
    };
    let (server, log) = fake(gone).await;
    for _ in 0..3 {
        let verdicts = run_as(&server, &files, &Options::default(), &tune).await;
        assert_eq!(verdicts[0].1.verdict, "clean");
    }
    assert_eq!(log.connections.load(Ordering::Relaxed), 3);
    disconnect().await;
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn uploads_keep_to_the_speed_limit() {
    let dir = temp("slow-upload");
    let file = dir.join("a.exe");
    std::fs::write(&file, noise(96 * 1024, 5)).unwrap();
    let (server, log) = fake(Fake::default()).await;
    let options = Options {
        upload_limit: 64 * 1024,
        ..Options::default()
    };
    let started = Instant::now();
    let verdicts = run_as(&server, std::slice::from_ref(&file), &options, &quick()).await;
    assert_eq!(verdicts[0].1.verdict, "clean");
    assert!(started.elapsed() >= Duration::from_millis(1200));
    assert_eq!(*log.uploaded.lock().unwrap(), std::fs::read(&file).unwrap());
    assert_eq!(chunk_size(0), CHUNK);
    assert_eq!(chunk_size(1), SMALLEST_CHUNK);
    assert_eq!(chunk_size(u64::MAX), CHUNK);
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn unknown_files_stay_here_when_chosen() {
    let dir = temp("no-upload");
    let program = dir.join("tool.EXE");
    let letter = dir.join("letter.docx");
    std::fs::write(&program, b"program").unwrap();
    std::fs::write(&letter, b"private").unwrap();
    let files = [program, letter];
    for (uploads, sent, states) in [
        (Uploads::All, "programprivate", ["clean", "clean"]),
        (Uploads::Programs, "program", ["clean", "skipped"]),
        (Uploads::Nothing, "", ["skipped", "skipped"]),
    ] {
        let (server, log) = fake(Fake::default()).await;
        let options = Options {
            uploads,
            connections: 1,
            ..Options::default()
        };
        let verdicts = run_as(&server, &files, &options, &quick()).await;
        let got: Vec<&str> = verdicts.iter().map(|(_, v)| v.verdict.as_str()).collect();
        assert_eq!(got, states);
        assert_eq!(log.uploaded.lock().unwrap().len(), sent.len());
        let detail = summarize(&verdicts, 15).detail;
        assert_eq!(detail.contains("not uploaded"), uploads != Uploads::All);
        assert!(!detail.contains("larger"), "{detail}");
    }
    let (server, _) = fake(Fake {
        unknown_by_hash: true,
        ..Fake::default()
    })
    .await;
    let options = Options {
        uploads: Uploads::Nothing,
        ..Options::default()
    };
    let verdicts = run_as(&server, &files, &options, &quick()).await;
    assert!(verdicts.iter().all(|(_, v)| v.verdict == "unknown"));
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn checks_every_fingerprint_before_uploading() {
    let dir = temp("stages");
    let first = dir.join("new.exe");
    let second = dir.join("other.exe");
    std::fs::write(&first, noise(CHUNK + 10, 1)).unwrap();
    std::fs::write(&second, b"second").unwrap();
    let (server, log) = fake(Fake::default()).await;
    let files = vec![first, second];
    let (summary, verdicts, stages) =
        run_with(&server, &files, 15, &AtomicBool::new(false), &quick()).await;
    assert_eq!(
        &stages[..3],
        &[
            (0, Stage::Hashing { done: 0, total: 2 }),
            (1, Stage::Hashing { done: 1, total: 2 }),
            (0, Stage::Checking { count: 2 }),
        ]
    );
    assert!(stages[3..]
        .iter()
        .all(|(_, s)| !matches!(s, Stage::Hashing { .. } | Stage::Checking { .. })));
    assert_eq!(summary.state, "clean");
    assert!(verdicts.iter().all(|(_, v)| v.route == "upload"));
    assert_eq!(log.uploaded.lock().unwrap().len(), CHUNK + 10 + 6);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn files_from_an_archive_are_checked_under_their_own_name() {
    use std::io::Write;
    let dir = temp("inside");
    let archive = dir.join("pack.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
    for (name, data) in [("bin/bad.exe", &b"bad"[..]), ("new.exe", b"new file")] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
    let mut inner = crate::scan_inside::open(
        &[crate::scan_inside::Archive {
            path: archive.clone(),
            shown: "pack.zip".into(),
        }],
        &crate::scan_inside::Rules {
            work: &dir.join("work"),
            upload_limit: 1024 * 1024,
            uploads: Uploads::All,
            password: "",
            wanted: &|_| true,
            stop: &AtomicBool::new(false),
            free: u64::MAX,
        },
        |_, _, _| {},
    )
    .unwrap();
    let mut no_room = inner[1].given.clone();
    no_room.missing = Some("no room".into());
    let mut broken = inner[1].given.clone();
    broken.problem = Some("damaged".into());
    for (name, given) in [("gone", no_room), ("broken", broken)] {
        inner.push(crate::scan_inside::Inner {
            root: 0,
            path: dir.join(name),
            shown: name.into(),
            given,
        });
    }
    let files: Vec<PathBuf> = inner.iter().map(|i| i.path.clone()).collect();
    let options = Options {
        given: inner
            .iter()
            .map(|i| (i.path.clone(), i.given.clone()))
            .collect(),
        ..Options::default()
    };
    assert_eq!(options.shown(&files[0]), PathBuf::from("bad.exe"));
    let (server, log) = fake(Fake {
        known: Some(hex::encode_upper(Sha256::digest(b"bad"))),
        ..Fake::default()
    })
    .await;
    let mut stages = Vec::new();
    let verdicts = run_scan(
        &server,
        &files,
        15,
        &options,
        &AtomicBool::new(false),
        &quick(),
        |i, s| stages.push((i, s)),
        |_, _| {},
    )
    .await;
    let of = |i: usize| {
        let (_, v) = &verdicts[i];
        (v.verdict.as_str(), v.detail.as_str())
    };
    assert_eq!(verdicts.len(), 4);
    assert_eq!(of(0).0, "malicious");
    assert_eq!(of(1).0, "clean");
    assert_eq!(of(2), ("error", "no room"));
    assert_eq!(of(3), ("error", "damaged"));
    assert_eq!(*log.uploaded.lock().unwrap(), b"new file");
    assert!(!stages
        .iter()
        .any(|(_, s)| matches!(s, Stage::Hashing { .. })));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_stopped_scan_checks_nothing_more() {
    let dir = temp("stop");
    let file = dir.join("setup.exe");
    std::fs::write(&file, b"hello").unwrap();
    let (server, log) = fake(Fake::default()).await;
    let (summary, _, stages) = run_with(
        &server,
        std::slice::from_ref(&file),
        15,
        &AtomicBool::new(true),
        &quick(),
    )
    .await;
    assert!(stages.is_empty());
    assert_eq!(summary.state, "skipped");
    assert!(log.uploaded.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn stop_does_not_wait_for_a_silent_server() {
    let dir = temp("silent");
    let file = dir.join("setup.exe");
    std::fs::write(&file, b"hello").unwrap();
    let (server, _log) = fake(Fake {
        silent: true,
        ..Fake::default()
    })
    .await;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        flag.store(true, Ordering::Relaxed);
    });
    let tune = Tuning {
        check_idle: Duration::from_secs(30),
        ..quick()
    };
    let started = Instant::now();
    let (summary, _, _) = run_with(&server, std::slice::from_ref(&file), 15, &stop, &tune).await;
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(summary.state, "skipped");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn uploads_unknown_files_and_reports_clean() {
    let dir = temp("clean");
    let file = dir.join("setup.exe");
    std::fs::write(&file, b"hello from multron").unwrap();
    let (server, log) = fake(Fake::default()).await;
    let summary = run(&server, std::slice::from_ref(&file), 15).await;
    assert_eq!(summary.state, "clean");
    assert_eq!(*log.uploaded.lock().unwrap(), b"hello from multron");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn known_hashes_are_not_uploaded() {
    let dir = temp("known");
    let file = dir.join("bad.exe");
    std::fs::write(&file, b"bad").unwrap();
    let (server, log) = fake(Fake {
        known: Some(hex::encode_upper(Sha256::digest(b"bad"))),
        ..Fake::default()
    })
    .await;
    let summary = run(&server, std::slice::from_ref(&file), 15).await;
    assert_eq!(summary.state, "threat");
    assert!(summary.detail.contains("Test.Eicar"));
    assert!(log.uploaded.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn password_protected_archives_are_not_uploaded() {
    use std::io::Write;
    let dir = temp("locked");
    let file = dir.join("files.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
    zip.start_file(
        "setup.exe",
        zip::write::SimpleFileOptions::default()
            .with_aes_encryption(zip::AesMode::Aes256, "secret"),
    )
    .unwrap();
    zip.write_all(b"MZ pretend program").unwrap();
    zip.finish().unwrap();
    let (server, log) = fake(Fake::default()).await;
    let summary = run(&server, std::slice::from_ref(&file), 15).await;
    assert_eq!(summary.state, "locked");
    assert!(summary.detail.contains("password"));
    assert!(log.uploaded.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn files_over_the_limit_are_not_uploaded() {
    let dir = temp("large");
    let file = dir.join("big.bin");
    std::fs::write(&file, vec![7u8; 1024 * 1024 + 1]).unwrap();
    let (server, log) = fake(Fake::default()).await;
    let summary = run(&server, std::slice::from_ref(&file), 1).await;
    assert_eq!(summary.state, "skipped");
    assert!(summary.detail.contains("1 MB"));
    assert!(log.uploaded.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_held_answer_does_not_block_the_other_files() {
    let dir = temp("held");
    let first = dir.join("held.exe");
    let second = dir.join("new.exe");
    std::fs::write(&first, b"held by another upload").unwrap();
    std::fs::write(&second, b"unknown file").unwrap();
    let (server, _log) = fake(Fake {
        hold_first: true,
        ..Fake::default()
    })
    .await;
    let files = vec![first, second];
    let (_, verdicts, _) = run_with(&server, &files, 15, &AtomicBool::new(false), &quick()).await;
    assert_eq!(verdicts.len(), 2);
    assert_eq!(verdicts[0].1.route, "hash");
    assert_eq!(verdicts[0].1.verdict, "clean");
    assert_eq!(verdicts[1].1.route, "upload");
}

#[tokio::test]
async fn files_the_cloud_only_knows_as_unknown_are_uploaded_again() {
    let dir = temp("unknown");
    let file = dir.join("setup.exe");
    std::fs::write(&file, b"seen before, not classified").unwrap();
    let (server, log) = fake(Fake {
        unknown_by_hash: true,
        ..Fake::default()
    })
    .await;
    let summary = run(&server, std::slice::from_ref(&file), 15).await;
    assert_eq!(summary.state, "clean");
    assert_eq!(log.rescans.load(Ordering::Relaxed), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_file_analyzed_recently_is_not_uploaded_again() {
    let dir = temp("recent");
    let file = dir.join("setup.exe");
    std::fs::write(&file, noise(2000, 77)).unwrap();
    let (server, log) = fake(Fake {
        unknown_by_hash: true,
        ..Fake::default()
    })
    .await;
    let options = Options {
        cache: Some(dir.join("cache.json")),
        ..Options::default()
    };
    for _ in 0..2 {
        run_scan(
            &server,
            std::slice::from_ref(&file),
            15,
            &options,
            &AtomicBool::new(false),
            &quick(),
            |_, _| {},
            |_, _| {},
        )
        .await;
    }
    assert_eq!(log.rescans.load(Ordering::Relaxed), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn compressible_files_are_sent_with_brotli() {
    let dir = temp("brotli");
    let file = dir.join("script.ps1");
    let text = "Write-Host 'multron download manager'\r\n".repeat(4000);
    std::fs::write(&file, &text).unwrap();
    let (server, log) = fake(Fake {
        brotli: true,
        ..Fake::default()
    })
    .await;
    let (summary, verdicts, _) = run_with(
        &server,
        std::slice::from_ref(&file),
        15,
        &AtomicBool::new(false),
        &quick(),
    )
    .await;
    assert_eq!(summary.state, "clean");
    assert_eq!(log.compressed.load(Ordering::Relaxed), 1);
    assert_eq!(*log.uploaded.lock().unwrap(), text.as_bytes());
    assert!(verdicts[0].1.uploaded < text.len() as u64 / 4);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn remembers_fingerprints_of_unchanged_files() {
    let dir = temp("cache");
    let file = dir.join("setup.exe");
    let cache = dir.join("cloud-fingerprints.json");
    std::fs::write(&file, b"first").unwrap();
    assert!(cached_fingerprint(&cache, &file).is_none());
    remember_fingerprint(&cache, &file, "AA", 5);
    save_fingerprints(&cache);
    assert_eq!(cached_fingerprint(&cache, &file), Some(("AA".into(), 5)));
    std::fs::write(&file, b"changed!").unwrap();
    assert!(cached_fingerprint(&cache, &file).is_none());
    assert!(cache.is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn already_packed_files_are_not_compressed() {
    assert!(!worth_compressing(Path::new("a.zip"), 1 << 20));
    assert!(!worth_compressing(Path::new("a.exe"), 100));
    assert!(worth_compressing(Path::new("a.exe"), 1 << 20));
    assert!(compress(&noise(100_000, 9)).is_none());
}

#[tokio::test]
async fn a_dropped_connection_is_reopened_and_the_upload_retried() {
    let dir = temp("drop");
    let file = dir.join("setup.exe");
    std::fs::write(&file, noise(300_000, 3)).unwrap();
    let (server, log) = fake(Fake {
        drop_uploads: 1,
        ..Fake::default()
    })
    .await;
    let summary = run(&server, std::slice::from_ref(&file), 15).await;
    assert_eq!(summary.state, "clean");
    assert_eq!(log.drops.load(Ordering::Relaxed), 1);
    assert!(log.connections.load(Ordering::Relaxed) >= 2);
    assert_eq!(log.uploaded.lock().unwrap().len(), 300_000);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn gives_up_after_three_failed_uploads() {
    let dir = temp("drops");
    let file = dir.join("setup.exe");
    std::fs::write(&file, noise(10_000, 4)).unwrap();
    let (server, log) = fake(Fake {
        drop_uploads: 10,
        ..Fake::default()
    })
    .await;
    let summary = run(&server, std::slice::from_ref(&file), 15).await;
    assert_eq!(summary.state, "error");
    assert_eq!(log.drops.load(Ordering::Relaxed), MAX_ATTEMPTS as usize);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn keeps_a_slow_analysis_alive_with_pings() {
    let dir = temp("slow");
    let file = dir.join("setup.exe");
    std::fs::write(&file, b"slow to analyze").unwrap();
    let (server, log) = fake(Fake {
        result_delay: Duration::from_millis(3000),
        ..Fake::default()
    })
    .await;
    let tune = Tuning {
        keepalive: Duration::from_millis(150),
        silent: Duration::from_millis(1500),
        ..quick()
    };
    let (summary, _, _) = run_with(
        &server,
        std::slice::from_ref(&file),
        15,
        &AtomicBool::new(false),
        &tune,
    )
    .await;
    assert_eq!(summary.state, "clean");
    assert!(log.pings.load(Ordering::Relaxed) >= 3);
    assert_eq!(log.connections.load(Ordering::Relaxed), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn scans_many_files_over_several_connections() {
    let dir = temp("many");
    let files: Vec<PathBuf> = (0..40)
        .map(|i| {
            let f = dir.join(format!("f{i}.exe"));
            std::fs::write(&f, noise(5000 + i, i as u64 + 10)).unwrap();
            f
        })
        .collect();
    let (server, log) = fake(Fake {
        pipeline: 4,
        result_delay: Duration::from_millis(50),
        ..Fake::default()
    })
    .await;
    let started = Instant::now();
    let (summary, verdicts, _) =
        run_with(&server, &files, 15, &AtomicBool::new(false), &quick()).await;
    assert_eq!(summary.state, "clean");
    assert_eq!(verdicts.len(), 40);
    assert!(log.connections.load(Ordering::Relaxed) >= 2);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_stuck_analysis_does_not_hold_up_the_scan() {
    let dir = temp("stuck");
    let file = dir.join("setup.exe");
    std::fs::write(&file, b"never analyzed").unwrap();
    let other = dir.join("held.exe");
    std::fs::write(&other, b"held forever").unwrap();
    let (server, _log) = fake(Fake {
        result_delay: Duration::from_secs(3600),
        hold_first: true,
        keep_held: true,
        ..Fake::default()
    })
    .await;
    let tune = Tuning {
        result_timeout: Duration::from_millis(400),
        held_timeout: Duration::from_millis(400),
        ..quick()
    };
    let started = Instant::now();
    let files = vec![other, file];
    let (_, verdicts, _) = run_with(&server, &files, 15, &AtomicBool::new(false), &tune).await;
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(verdicts.len(), 2);
    assert!(
        verdicts[0].1.detail.contains("still analyzing"),
        "{}",
        verdicts[0].1.detail
    );
    assert!(
        verdicts[1].1.detail.contains("scan it again later"),
        "{}",
        verdicts[1].1.detail
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn an_unreachable_server_fails_soon() {
    let dir = temp("down");
    let file = dir.join("setup.exe");
    std::fs::write(&file, b"x").unwrap();
    let free = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = format!("ws://{}/ws", free.local_addr().unwrap());
    drop(free);
    let started = Instant::now();
    let summary = run(&server, std::slice::from_ref(&file), 15).await;
    assert_eq!(summary.state, "error");
    assert!(
        summary.detail.contains("could not reach"),
        "{}",
        summary.detail
    );
    assert!(started.elapsed() < Duration::from_secs(10));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_rejected_connection_is_not_retried() {
    let dir = temp("reject");
    let file = dir.join("setup.exe");
    std::fs::write(&file, b"x").unwrap();
    let (server, log) = fake(Fake {
        reject: true,
        ..Fake::default()
    })
    .await;
    let summary = run(&server, std::slice::from_ref(&file), 15).await;
    assert_eq!(summary.state, "error");
    assert!(summary.detail.contains("bad token"));
    assert_eq!(log.connections.load(Ordering::Relaxed), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn understands_every_server_verdict() {
    assert_eq!(normalize_verdict("CLEAN"), "clean");
    assert_eq!(normalize_verdict("xorfilter_clean"), "possible_clean");
    assert_eq!(normalize_verdict("xorfilter_malicious"), "malicious");
    assert_eq!(normalize_verdict("rejected"), "error");
    assert_eq!(normalize_verdict("unknown"), "unknown");
    assert_eq!(normalize_verdict(""), "unknown");
    let reply = json!({ "type": "result", "id": 1, "antivirus": { "verdict": "unknown", "detail": "Certificate: issued by Sectigo" } });
    let v = verdict_of(&reply);
    assert_eq!(v.verdict, "unknown");
    let summary = summarize(&[(PathBuf::from("/d/setup.exe"), v)], 15);
    assert_eq!(summary.state, "unknown");
    assert!(summary.detail.contains("no threat found"));
}

#[test]
fn files_that_were_checked_count_even_when_others_were_not() {
    let v = |verdict: &str, detail: &str| FileVerdict::new(verdict, detail);
    let mixed = summarize(
        &[
            (PathBuf::from("/d/setup.exe"), v("clean", "")),
            (
                PathBuf::from("/d/data.bin"),
                v("skipped", "larger than the 100 MB upload limit"),
            ),
        ],
        100,
    );
    assert_eq!(mixed.state, "partial");
    assert!(
        mixed.detail.contains("no threat found in 1 of 2 files"),
        "{}",
        mixed.detail
    );
    assert!(mixed.detail.contains("100 MB"), "{}", mixed.detail);
    let failed = summarize(
        &[
            (PathBuf::from("/d/a.exe"), v("unknown", "")),
            (
                PathBuf::from("/d/b.exe"),
                v("error", "the cloud server did not answer in time"),
            ),
        ],
        100,
    );
    assert_eq!(failed.state, "partial");
    assert!(
        failed
            .detail
            .contains("b.exe: the cloud server did not answer in time"),
        "{}",
        failed.detail
    );
    let only_failed = summarize(&[(PathBuf::from("/d/b.exe"), v("error", "timeout"))], 100);
    assert_eq!(only_failed.state, "error");
    let threat = summarize(
        &[
            (PathBuf::from("/d/a.exe"), v("malicious", "Trojan")),
            (PathBuf::from("/d/b.exe"), v("error", "timeout")),
        ],
        100,
    );
    assert_eq!(threat.state, "threat");
}

#[test]
fn long_threat_lists_are_shortened() {
    let verdicts: Vec<(PathBuf, FileVerdict)> = (0..8)
        .map(|i| {
            (
                PathBuf::from(format!("/d/f{i}.exe")),
                FileVerdict::new("malicious", "Trojan"),
            )
        })
        .collect();
    let summary = summarize(&verdicts, 15);
    assert_eq!(summary.state, "threat");
    assert!(summary.detail.contains("f4.exe"));
    assert!(!summary.detail.contains("f5.exe"));
    assert!(summary.detail.ends_with("and 3 more"));
}

#[test]
fn hides_the_user_name_in_folders() {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap();
    let path = PathBuf::from(&home).join("Downloads").join("a.exe");
    let folder = normalize_folder(&path);
    assert!(folder.starts_with("%USERPROFILE%"), "{folder}");
    assert!(!folder.contains(&home));
    let other = normalize_folder(Path::new("/srv/private/team/a.exe"));
    assert_eq!(other, "team");
}

#[test]
fn plain_websocket_is_only_allowed_on_this_computer() {
    let local = |s: &str| is_local(&url::Url::parse(s).unwrap());
    assert!(local("ws://127.0.0.1:5307/ws"));
    assert!(local("ws://localhost:5306/ws"));
    assert!(local("ws://[::1]:5306/ws"));
    assert!(!local("ws://example.org/ws"));
    assert!(!local("ws://10.0.0.5/ws"));
}

#[test]
fn rejects_plain_websocket_servers() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let Err(err) = rt.block_on(connect("ws://example.org/ws")) else {
        panic!("plain ws:// to another computer was accepted");
    };
    assert!(err.to_string().contains("wss://"));
}

fn noise(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect()
}

#[tokio::test]
#[ignore]
async fn live_rescan_after_a_stopped_upload() {
    let dir = temp("live");
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64;
    let files: Vec<PathBuf> = [(0usize, 20 * 1024 * 1024), (1, 3000), (2, 5000)]
        .iter()
        .map(|(i, len)| {
            let f = dir.join(format!("probe{i}.bin"));
            std::fs::write(&f, noise(*len, seed + *i as u64)).unwrap();
            f
        })
        .collect();
    let stop = AtomicBool::new(false);
    let start = Instant::now();
    let first = scan(
        &files[..1],
        100,
        &Options::default(),
        &stop,
        |_, s| {
            if let Stage::Uploading { sent, .. } = s {
                if sent > 4 * 1024 * 1024 {
                    stop.store(true, Ordering::Relaxed);
                }
            }
        },
        |_, _| {},
    )
    .await;
    println!(
        "first scan stopped after {:?}: {:?}",
        start.elapsed(),
        first
    );
    let start = Instant::now();
    let again = AtomicBool::new(false);
    let mut last = String::new();
    let second = scan(
        &files,
        100,
        &Options::default(),
        &again,
        |i, s| {
            let now = format!("{i} {s:?}");
            let kind = now.split([' ', '{']).take(2).collect::<String>();
            if kind != last {
                println!("{:>7.1?} stage {now}", start.elapsed());
                last = kind;
            }
        },
        |i, v| {
            println!(
                "{:>7.1?} file {i}: {} {} via {}",
                start.elapsed(),
                v.verdict,
                v.detail,
                v.route
            )
        },
    )
    .await;
    println!("second scan took {:?}: {:?}", start.elapsed(), second);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
#[ignore]
async fn live_many_files_then_rescan() {
    let dir = temp("many");
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64;
    let files: Vec<PathBuf> = (0..120)
        .map(|i| {
            let f = dir.join(format!("file{i}.bin"));
            std::fs::write(&f, noise(2000 + i, seed + i as u64)).unwrap();
            f
        })
        .collect();
    for round in 1..=2 {
        let start = Instant::now();
        let mut checks = 0;
        let mut routes: HashMap<&'static str, usize> = HashMap::new();
        let summary = scan(
            &files,
            100,
            &Options::default(),
            &AtomicBool::new(false),
            |_, s| {
                if let Stage::Checking { count } = s {
                    checks += 1;
                    println!(
                        "{:>7.1?} round {round}: checking {count} fingerprints",
                        start.elapsed()
                    );
                }
            },
            |_, v| *routes.entry(v.route).or_default() += 1,
        )
        .await;
        println!(
            "round {round}: {:?}, {checks} check messages, routes {routes:?}, {summary:?}",
            start.elapsed()
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
#[ignore]
async fn live_test_folder() {
    let folder = PathBuf::from(std::env::var("MULTRON_TEST_DIR").expect("MULTRON_TEST_DIR"));
    let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_none_or(|e| e != "json"))
        .collect();
    files.sort();
    let permit = CONNECTIONS.acquire().await.unwrap();
    let s = Session::open(&server(), permit).await.unwrap();
    println!(
        "server: check={} brotli={} batch={} pipeline={} rate={:.0}",
        s.check, s.brotli, s.batch, s.pipeline, s.rate
    );
    s.close().await;
    let options = Options {
        cache: Some(folder.join("fingerprints.json")),
        ..Options::default()
    };
    for round in 1..=2 {
        let start = Instant::now();
        let mut seen: HashMap<usize, &'static str> = HashMap::new();
        let summary = scan(
            &files,
            100,
            &options,
            &AtomicBool::new(false),
            |i, st| {
                let kind = match st {
                    Stage::Unpacking { .. } => "unpacking",
                    Stage::Hashing { .. } => "hashing",
                    Stage::Checking { .. } => "checking",
                    Stage::Waiting { .. } => "waiting",
                    Stage::Uploading { .. } => "uploading",
                    Stage::Analyzing => "analyzing",
                    Stage::Reconnecting => "RECONNECTING",
                };
                if seen.insert(i, kind) != Some(kind)
                    && matches!(kind, "uploading" | "analyzing" | "waiting" | "RECONNECTING")
                {
                    println!(
                        "{:>7.1?} [{round}] {} {kind}",
                        start.elapsed(),
                        files[i].file_name().unwrap_or_default().to_string_lossy()
                    );
                }
            },
            |i, v| {
                println!(
                    "{:>7.1?} [{round}] {}: {} via {} ({} bytes, {} sent)",
                    start.elapsed(),
                    files[i].file_name().unwrap_or_default().to_string_lossy(),
                    v.verdict,
                    v.route,
                    v.size,
                    v.uploaded
                )
            },
        )
        .await;
        println!(
            "[{round}] finished in {:?}: {} - {}",
            start.elapsed(),
            summary.state,
            summary.detail
        );
    }
}

#[tokio::test]
#[ignore]
async fn live_check_latency() {
    for round in 0..3u64 {
        let permit = CONNECTIONS.acquire().await.unwrap();
        let started = Instant::now();
        let mut s = Session::open(&server(), permit).await.unwrap();
        let opened = started.elapsed();
        let items: Vec<Value> = (0..3u64)
            .map(|i| json!({ "id": i + 1, "name": "probe.bin", "size": 10, "sha256": hex::encode_upper(Sha256::digest(noise(64, round * 10 + i + 999))), "folder": "" }))
            .collect();
        let sent = Instant::now();
        s.send(json!({ "type": "check", "items": items }))
            .await
            .unwrap();
        let mut times = Vec::new();
        for _ in 0..3 {
            let m = s
                .next_answer(&AtomicBool::new(false), &Tuning::default())
                .await
                .unwrap();
            times.push(format!(
                "{} {:?}",
                m["type"].as_str().unwrap_or(""),
                sent.elapsed()
            ));
        }
        println!("connect {opened:?}; answers: {}", times.join(", "));
        s.close().await;
    }
}

#[test]
fn only_public_addresses_without_secrets_are_shared() {
    assert_eq!(
        shareable_url("https://user:pass@cdn.example.com/files/setup.exe?token=abc#x").as_deref(),
        Some("https://cdn.example.com/files/setup.exe")
    );
    assert_eq!(
        shareable_url("http://93.184.216.34:8080/a.exe").as_deref(),
        Some("http://93.184.216.34:8080/a.exe")
    );
    for local in [
        "http://localhost/a.exe",
        "http://127.0.0.1/a.exe",
        "http://192.168.1.10/a.exe",
        "http://10.0.0.2/a.exe",
        "http://172.20.0.1/a.exe",
        "http://169.254.1.1/a.exe",
        "http://100.64.0.1/a.exe",
        "http://[::1]/a.exe",
        "http://[fd00::1]/a.exe",
        "http://[fe80::1]/a.exe",
        "http://nas/a.exe",
        "http://printer.local/a.exe",
        "http://router.lan/a.exe",
        "ftp://example.com/a.exe",
        "magnet:?xt=urn:btih:abc",
        "file:///C:/a.exe",
        "not a url",
    ] {
        assert_eq!(shareable_url(local), None, "{local}");
    }
}

async fn report_server(features: Value) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let log = log.clone();
            let features = features.clone();
            tokio::spawn(async move {
                let Ok(mut ws) = accept_async(tcp).await else {
                    return;
                };
                while let Some(Ok(Message::Text(text))) = ws.next().await {
                    let v: Value = serde_json::from_str(text.as_str()).unwrap();
                    let reply = match v["type"].as_str().unwrap() {
                        "hello" => {
                            json!({ "type": "hello_ok", "version": 3, "engine": "OPEN-EDR", "features": features })
                        }
                        "report_url" => json!({ "type": "report_result", "id": v["id"] }),
                        "report_fp" => {
                            json!({ "type": "report_result", "id": v["id"], "status": "completed", "verdict": "clean" })
                        }
                        "report_fn" if v["name"] == "never-seen.exe" => {
                            json!({ "type": "error", "id": v["id"], "message": "scan the file first" })
                        }
                        "report_fn" => {
                            json!({ "type": "report_result", "id": v["id"], "status": "pending", "verdict": null })
                        }
                        "scan_url" if v["url"].as_str().unwrap().contains("slow") => continue,
                        "scan_url" if v["url"].as_str().unwrap().contains("malware") => {
                            json!({ "type": "url_result", "id": v["id"], "result": { "antivirus": { "verdict": "malicious", "reason": "known malware site" } } })
                        }
                        "scan_url" => {
                            json!({ "type": "url_result", "id": v["id"], "result": {} })
                        }
                        _ => json!({ "type": "error", "id": v["id"], "message": "unexpected" }),
                    };
                    if v["type"] != "hello" {
                        log.lock().unwrap().push(v);
                    }
                    let _ = ws.send(Message::text(reply.to_string())).await;
                }
            });
        }
    });
    (format!("ws://{addr}/ws"), seen)
}

fn threat(url: &str) -> SourceReport {
    SourceReport {
        sha256: "ab".repeat(32),
        name: "setup.exe".into(),
        verdict: "malicious".into(),
        url: url.into(),
        page: Some("https://example.com/download?session=1".into()),
    }
}

#[tokio::test]
async fn wrong_results_are_reported_to_the_analysts() {
    let (server, seen) = report_server(json!(["report_fp", "report_fn"])).await;
    let sha = "AB".repeat(32);
    let note = "x".repeat(900);
    let clean = report_wrong_to(
        &server,
        &sha,
        "C:\\me\\pack.zip › in/tool.exe",
        false,
        &note,
    )
    .await
    .unwrap();
    assert_eq!(
        (clean.status.as_str(), clean.verdict.as_str()),
        ("completed", "clean")
    );
    let missed = report_wrong_to(&server, &sha, "bad.exe", true, "")
        .await
        .unwrap();
    assert_eq!(
        (missed.status.as_str(), missed.verdict.as_str()),
        ("pending", "")
    );
    let unknown = report_wrong_to(&server, &sha, "never-seen.exe", true, "").await;
    assert_eq!(unknown.unwrap_err().to_string(), "scan the file first");
    for bad in ["", "abc", &"zz".repeat(32)] {
        assert!(report_wrong_to(&server, bad, "a", false, "").await.is_err());
    }
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[0]["name"], "tool.exe");
    assert_eq!(seen[0]["sha256"], "ab".repeat(32));
    assert_eq!(seen[0]["note"].as_str().unwrap().len(), NOTE_LENGTH);
    assert_eq!(seen[1]["type"], "report_fn");
    let (old, seen) = report_server(json!([])).await;
    assert!(report_wrong_to(&old, &sha, "a.exe", false, "")
        .await
        .is_err());
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn addresses_are_checked_without_their_secrets() {
    let (server, seen) = report_server(json!([])).await;
    let limit = Duration::from_secs(5);
    let bad = link_verdict(&server, "https://malware.example/a.exe?token=secret", limit)
        .await
        .unwrap();
    assert_eq!(
        (bad.verdict.as_str(), bad.detail.as_str()),
        ("malicious", "known malware site")
    );
    let fine = link_verdict(&server, "https://fine.example/a.exe", limit)
        .await
        .unwrap();
    assert_eq!(fine.verdict, "unknown");
    for private in [
        "http://192.168.1.2/a.exe",
        "http://localhost/a",
        "magnet:?xt=urn:btih:ab",
    ] {
        assert!(
            link_verdict(&server, private, limit).await.is_none(),
            "{private}"
        );
    }
    let short = Duration::from_millis(300);
    assert!(link_verdict(&server, "https://slow.example/a", short)
        .await
        .is_none());
    assert!(
        link_verdict("ws://127.0.0.1:1/ws", "https://a.example/a", limit)
            .await
            .is_none()
    );
    let seen = serde_json::to_string(&*seen.lock().unwrap()).unwrap();
    assert!(
        !seen.contains("secret") && !seen.contains("192.168"),
        "{seen}"
    );
}

#[tokio::test]
async fn the_server_status_says_whether_it_answers() {
    let (server, _) = report_server(json!(["report_fp"])).await;
    let up = status_of(&server).await;
    assert!(up.online && up.reports && up.message.is_empty());
    assert_eq!(up.engine, "OPEN-EDR");
    assert!((1..2_000).contains(&up.ms), "{} ms", up.ms);
    let down = status_of("ws://127.0.0.1:1/ws").await;
    assert!(!down.online && !down.message.is_empty());
}

#[tokio::test]
async fn the_server_is_left_alone_while_the_cloud_is_off() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = format!("ws://{}/ws", listener.local_addr().unwrap());
    let off = status_unless_off(&server, false).await;
    assert!(!off.online && !off.reports && off.ms == 0 && off.message.is_empty());
    let asked = tokio::time::timeout(Duration::from_millis(300), listener.accept()).await;
    assert!(
        asked.is_err(),
        "the server was contacted while the cloud is off"
    );
}

#[test]
fn excluded_folders_and_types_are_left_out() {
    let list: Vec<String> = ["C:\\Games\\Mods\\", "*.ISO", "/srv/data", "*.", " "]
        .map(String::from)
        .to_vec();
    let out = |p: &str| excluded(Path::new(p), &list);
    assert!(out("C:\\Games\\Mods\\a.exe") && out("C:/Games/Mods/x/b.dll"));
    assert!(out("C:/Games/Mods") && out("D:/x/disk.iso") && out("/srv/data/a"));
    assert!(!out("C:/Games/Mods2/a.exe") && !out("C:/Games/a.exe"));
    assert!(!out("/srv/database/a") && !out("D:/iso") && !out("D:/a."));
    if !cfg!(target_os = "linux") {
        assert!(out("c:/games/MODS/a.exe"));
    }
}

#[tokio::test]
async fn sends_threat_addresses_with_report_url_when_offered() {
    let (server, seen) = report_server(json!(["report_fp", "report_url"])).await;
    let reports = vec![
        threat("https://bad.example.net/setup.exe?sig=secret"),
        threat("http://192.168.0.5/setup.exe"),
        SourceReport {
            sha256: String::new(),
            ..threat("https://bad.example.net/other.exe")
        },
    ];
    let sent = report_sources_to(&server, reports, &Tuning::default()).await;
    assert_eq!(sent, 1);
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0]["type"], "report_url");
    assert_eq!(seen[0]["url"], "https://bad.example.net/setup.exe");
    assert_eq!(seen[0]["page"], "https://example.com/download");
    assert_eq!(seen[0]["sha256"], "ab".repeat(32));
    assert_eq!(seen[0]["verdict"], "malicious");
}

#[tokio::test]
async fn falls_back_to_scan_url_on_older_servers() {
    let (server, seen) = report_server(json!(["report_fp"])).await;
    let sent = report_sources_to(
        &server,
        vec![threat("https://bad.example.net/setup.exe")],
        &Tuning::default(),
    )
    .await;
    assert_eq!(sent, 1);
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0]["type"], "scan_url");
    assert_eq!(seen[0]["url"], "https://bad.example.net/setup.exe");
}

#[tokio::test]
async fn nothing_is_sent_without_a_shareable_address() {
    let sent = report_sources_to(
        "ws://127.0.0.1:9/ws",
        vec![threat("http://localhost/setup.exe")],
        &Tuning::default(),
    )
    .await;
    assert_eq!(sent, 0);
}
