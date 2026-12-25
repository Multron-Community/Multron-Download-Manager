use super::*;

#[test]
fn forced_torrents_skip_the_queue() {
    let mut t = crate::model::TorrentOptions {
        info_hash: Some("ab".repeat(20)),
        ..Default::default()
    };
    assert_eq!(queue_slot(&t, Status::Active, false, true), Some(false));
    assert_eq!(queue_slot(&t, Status::Completed, true, true), Some(true));
    assert_eq!(queue_slot(&t, Status::Completed, true, false), None);
    assert_eq!(queue_slot(&t, Status::Failed, false, true), None);
    t.forced = true;
    assert_eq!(queue_slot(&t, Status::Active, false, true), None);
    assert_eq!(queue_slot(&t, Status::Completed, true, true), None);
    t.forced = false;
    t.user_paused = true;
    assert_eq!(queue_slot(&t, Status::Paused, false, true), None);
    let old: crate::model::TorrentOptions =
        serde_json::from_str(r#"{"infoHash":"x","source":""}"#).unwrap();
    assert!(!old.forced && old.upload_limit == 0);
}

#[test]
fn limits_come_back_soon_after_you_return() {
    assert!(idle_cache_for(Some(600)) <= Duration::from_secs(1));
    assert!(idle_cache_for(Some(5)) + Duration::from_secs(5) < Duration::from_secs(60));
}

#[test]
fn reads_idle_time_from_system_tools() {
    let ioreg = "    |   \"HIDIdleTime\" = 754000000000
    |   \"Other\" = 1";
    assert_eq!(parse_ioreg_idle(ioreg), Some(754));
    assert_eq!(parse_ioreg_idle("nothing"), None);
    assert_eq!(
        parse_gdbus_idle(
            "(uint64 125000,)
"
        ),
        Some(125)
    );
    assert_eq!(parse_gdbus_idle(""), None);
}

#[test]
fn tells_battery_from_mains() {
    assert_eq!(
        parse_pmset(
            "Now drawing from 'Battery Power'
 -InternalBattery-0 80%"
        ),
        Some(true)
    );
    assert_eq!(
        parse_pmset(
            "Now drawing from 'AC Power'
"
        ),
        Some(false)
    );
    assert_eq!(parse_pmset(""), None);
    let s = |k: &str, v: &str| (k.to_string(), v.to_string());
    assert_eq!(power_from_supplies(&[s("Mains", "1")]), None, "a desktop");
    assert_eq!(
        power_from_supplies(&[s("Mains", "0"), s("Battery", "Discharging")]),
        Some(true)
    );
    assert_eq!(
        power_from_supplies(&[s("Mains", "1"), s("Battery", "Charging")]),
        Some(false)
    );
    assert_eq!(
        power_from_supplies(&[s("Battery", "Discharging")]),
        Some(true)
    );
    assert_eq!(power_from_supplies(&[s("Battery", "Full")]), Some(false));
}

#[test]
fn a_failed_or_stopped_scan_keeps_the_last_result() {
    let mut rec = blank_record("https://example.com/setup.exe");
    rec.cloud_state = "clean".into();
    rec.cloud_detail = Some("Multron Cloud".into());
    begin_cloud(&mut rec);
    assert_eq!(rec.cloud_state, "scanning");
    end_cloud(
        &mut rec,
        Some(("error", "Multron Cloud: HTTP error: 502 Bad Gateway".into())),
    );
    assert_eq!(rec.cloud_state, "clean");
    assert_eq!(rec.cloud_detail.as_deref(), Some("Multron Cloud"));
    assert!(rec.cloud_before.is_none());

    begin_cloud(&mut rec);
    end_cloud(&mut rec, None);
    assert_eq!(rec.cloud_state, "clean");

    begin_cloud(&mut rec);
    end_cloud(
        &mut rec,
        Some(("threat", "Multron Cloud: setup.exe: Trojan".into())),
    );
    assert_eq!(rec.cloud_state, "threat");

    let mut fresh = blank_record("https://example.com/new.exe");
    begin_cloud(&mut fresh);
    end_cloud(&mut fresh, Some(("error", "server error".into())));
    assert_eq!(fresh.cloud_state, "error");
    let mut stopped = blank_record("https://example.com/other.exe");
    begin_cloud(&mut stopped);
    end_cloud(&mut stopped, None);
    assert_eq!(stopped.cloud_state, "");
}

#[test]
fn a_restart_during_a_scan_brings_the_last_result_back() {
    let mut rec = blank_record("https://example.com/setup.exe");
    rec.cloud_state = "unknown".into();
    begin_cloud(&mut rec);
    let saved: DownloadRecord =
        serde_json::from_str(&serde_json::to_string(&rec).unwrap()).unwrap();
    let mut loaded = saved;
    end_cloud(&mut loaded, None);
    assert_eq!(loaded.cloud_state, "unknown");
}

#[test]
fn cloud_reports_count_results_and_keep_problems() {
    use crate::cloudscan::FileVerdict;
    let base = Path::new("/d/Movie Pack");
    let mut r = CloudReport {
        total: 4,
        ..Default::default()
    };
    let v = |verdict: &str, detail: &str| FileVerdict::new(verdict, detail);
    let files = [
        base.join("movie.mkv"),
        base.join("extras").join("setup.exe"),
        base.join("codec.dll"),
        base.join("big.iso"),
    ];
    let verdicts = [
        v("clean", ""),
        v("malicious", "Trojan.Fake"),
        v("suspicious", "packed"),
        v("skipped", "larger than the 100 MB upload limit"),
    ];
    for (f, verdict) in files.iter().zip(&verdicts) {
        r.add("x", shown_name(base, f), f, verdict);
    }
    assert_eq!(
        (r.done, r.clean, r.threats, r.suspicious, r.not_checked),
        (4, 1, 1, 1, 1)
    );
    assert_eq!(r.findings.len(), 3);
    assert_eq!(
        r.findings[0].name,
        Path::new("extras").join("setup.exe").to_string_lossy()
    );
    assert_eq!(r.findings[0].detail, "Trojan.Fake");
}

#[test]
fn a_long_scan_sends_only_the_newest_files_while_it_runs() {
    use crate::cloudscan::FileVerdict;
    let mut r = CloudReport::default();
    let skipped = FileVerdict::new("skipped", "too large");
    for i in 0..1000 {
        r.add("x", format!("{i}.iso"), Path::new("a"), &skipped);
    }
    let threat = FileVerdict::new("malicious", "Trojan.Fake");
    r.add("x", "bad.exe".into(), Path::new("a"), &threat);
    assert_eq!((r.done, r.not_checked, r.threats), (1001, 1000, 1));
    assert_eq!(r.recent.len(), 1001);
    assert_eq!(r.findings.len(), OTHER_FINDINGS + 1);
    let live = r.live();
    assert_eq!(live.recent.len(), LIVE_FILES);
    assert_eq!(live.recent.last().unwrap().name, "bad.exe");
    assert_eq!((live.done, live.threats), (1001, 1));
}

#[test]
fn archives_are_found_and_large_ones_wait_for_the_button() {
    let dir = std::env::temp_dir().join(format!("mdm-auto-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["a.zip", "b.part1.rar", "b.part2.rar", "c.exe"] {
        std::fs::write(dir.join(name), [0u8; 600]).unwrap();
    }
    let mut rec = super::super::blank_record("magnet:?xt=urn:btih:1");
    rec.kind = Kind::Torrent;
    rec.name = dir.file_name().unwrap().to_string_lossy().into_owned();
    rec.dir = dir.parent().unwrap().to_string_lossy().into_owned();
    let files = files_of(&rec, 100);
    assert_eq!(files.len(), 4);
    assert_eq!(files_of(&rec, 3).len(), 3);
    assert!(archives_in(&files, false).is_empty());
    let found = archives_in(&files, true);
    assert_eq!(found, [dir.join("a.zip"), dir.join("b.part1.rar")]);
    assert!(quick_to_open(&found[0], 600) && !quick_to_open(&found[0], 599));
    assert!(quick_to_open(&found[1], 1200) && !quick_to_open(&found[1], 1199));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_threat_inside_an_archive_puts_the_archive_in_quarantine_once() {
    let dir = std::env::temp_dir().join(format!("mdm-inside-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let (zip, exe) = (dir.join("pack.zip"), dir.join("plain.exe"));
    std::fs::write(&zip, b"x").unwrap();
    std::fs::write(&exe, b"x").unwrap();
    let row = |path: &Path, name: &str, verdict: &str| CloudFinding {
        path: path.to_string_lossy().into_owned(),
        name: name.into(),
        verdict: verdict.into(),
        detail: "Trojan".into(),
        ..Default::default()
    };
    let found = [
        row(&zip, "pack.zip › bin/a.exe", "malicious"),
        row(&zip, "pack.zip › b.exe", "malicious"),
        row(&exe, "plain.exe", "malicious"),
        row(&dir.join("gone.exe"), "gone.exe", "malicious"),
        row(&dir, "other.exe", "suspicious"),
    ];
    let from = found[0].download.clone();
    let expected = vec![
        (zip.clone(), "bin/a.exe: Trojan".to_string(), String::new()),
        (exe.clone(), "Trojan".to_string(), String::new()),
    ];
    assert_eq!(to_quarantine(&found, &from, false), expected);
    assert!(to_quarantine(&found, "another download", false).is_empty());
    let doubtful = [row(&exe, "plain.exe", "suspicious")];
    assert!(to_quarantine(&doubtful, &from, false).is_empty());
    assert_eq!(to_quarantine(&doubtful, &from, true).len(), 1);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn names_files_in_the_all_downloads_report() {
    let base = Path::new("/d");
    assert_eq!(
        all_name("setup.exe", base, &base.join("setup.exe")),
        "setup.exe"
    );
    let inner = base.join("Movie Pack").join("extras").join("x.exe");
    let shown = all_name("Movie Pack", base, &inner);
    assert!(shown.starts_with("Movie Pack › "));
    assert!(shown.ends_with("x.exe"));
    assert!(!shown.contains("Movie Pack › Movie Pack"));
}

#[test]
fn picks_files_for_the_automatic_cloud_scan() {
    let wanted: Vec<String> = ["exe", "ps1", "dmg", "appimage"]
        .iter()
        .map(|e| e.to_string())
        .collect();
    assert!(matches_extension(Path::new("C:/d/Setup.EXE"), &wanted));
    assert!(matches_extension(Path::new("/d/run.ps1"), &wanted));
    assert!(matches_extension(Path::new("/d/Installer.dmg"), &wanted));
    assert!(matches_extension(Path::new("/d/tool.AppImage"), &wanted));
    assert!(!matches_extension(Path::new("/d/movie.mkv"), &wanted));
    assert!(!matches_extension(Path::new("/d/notes.exe.txt"), &wanted));
    assert!(!matches_extension(Path::new("/d/exe"), &wanted));
    assert!(matches_extension(
        Path::new("/d/photos.zip"),
        &["zip".to_string()]
    ));
    assert!(!crate::settings::DEFAULT_CLOUD_EXTENSIONS.is_empty());
    let all = vec![crate::settings::ALL_FILES.to_string()];
    assert!(matches_extension(Path::new("/d/movie.mkv"), &all));
    assert!(matches_extension(Path::new("/d/README"), &all));
}

#[test]
fn finds_media_files_whose_reported_name_was_mangled() {
    let dir = std::env::temp_dir().join(format!("mdm-id-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let real = dir.join("JİGOLOYA AŞIK [ATiiBYVBUlc].mp4");
    std::fs::write(&real, b"video").unwrap();
    std::fs::write(dir.join("JİGOLOYA AŞIK [ATiiBYVBUlc].f251.webm.part"), b"x").unwrap();
    let reported = dir.join("JGOLOYA AIK [ATiiBYVBUlc].mp4");
    assert_eq!(
        media_id("JGOLOYA AIK [ATiiBYVBUlc].mp4"),
        Some("ATiiBYVBUlc")
    );
    assert_eq!(media_id("holiday.mp4"), None);
    assert_eq!(find_by_media_id(&reported), Some(real));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn finds_every_file_of_a_multi_file_torrent() {
    let dir = std::env::temp_dir().join(format!("mdm-files-{}", uuid::Uuid::new_v4()));
    let top = dir.join("Album");
    std::fs::create_dir_all(top.join("CD2")).unwrap();
    std::fs::write(top.join("setup.exe"), b"x").unwrap();
    std::fs::write(top.join("CD2").join("track.mp3"), b"x").unwrap();
    let mut rec = super::super::blank_record("magnet:?xt=urn:btih:1");
    rec.kind = Kind::Torrent;
    rec.dir = dir.to_string_lossy().into_owned();
    rec.name = "Album".into();
    let files = downloaded_files(&rec);
    assert_eq!(
        files,
        vec![top.join("CD2").join("track.mp3"), top.join("setup.exe")]
    );
    std::fs::remove_dir_all(&dir).ok();
}

fn sched(from: &str, to: &str, days: Vec<u8>) -> Settings {
    Settings {
        alt_schedule_from: from.into(),
        alt_schedule_to: to.into(),
        alt_schedule_days: days,
        ..Default::default()
    }
}

#[test]
fn schedule_windows() {
    let day = sched("08:00", "20:00", vec![0, 1, 2, 3, 4]);
    assert!(in_schedule(&day, 0, 9 * 60));
    assert!(!in_schedule(&day, 0, 21 * 60));
    assert!(!in_schedule(&day, 5, 9 * 60));
    let night = sched("22:00", "07:00", vec![4]);
    assert!(in_schedule(&night, 4, 23 * 60));
    assert!(in_schedule(&night, 5, 6 * 60));
    assert!(!in_schedule(&night, 5, 8 * 60));
    assert!(!in_schedule(&night, 3, 23 * 60));
}

#[test]
fn unpacking_that_was_broken_off_goes_on_but_not_forever() {
    let mut rec = blank_record("https://example.com/a.zip");
    rec.extract_state = "done".into();
    note_broken_unpacking(&mut rec);
    assert_eq!(
        (rec.extract_state.as_str(), rec.extract_breaks),
        ("done", 0)
    );
    for _ in 0..2 {
        rec.extract_state = "extracting".into();
        note_broken_unpacking(&mut rec);
        assert_eq!(rec.extract_state, "interrupted");
    }
    rec.extract_state = "extracting".into();
    note_broken_unpacking(&mut rec);
    assert_eq!(
        (rec.extract_state.as_str(), rec.extract_breaks),
        ("failed", 0)
    );
    assert!(rec.extract_detail.is_some());
}

#[test]
fn an_archive_is_opened_once_at_a_time() {
    let (a, b) = (PathBuf::from("/x/a.zip"), PathBuf::from("/x/b.zip"));
    let first = Opened::new(&[a.clone(), b.clone()]).unwrap();
    assert!(Opened::new(std::slice::from_ref(&b)).is_none());
    assert!(first.close());
    let second = Opened::new(&[b.clone(), a.clone()]).unwrap();
    assert!(!Opened::busy(&[PathBuf::from("/x/c.zip")]));
    assert!(!second.close());
    drop(Opened::new(&[b.clone(), a.clone()]));
    assert!(Opened::new(&[b, a]).is_some());
}
