use super::*;

#[test]
fn tracking_codes_are_removed_and_nothing_else() {
    for (link, clean) in [
        (
            "https://a.org/f.zip?utm_source=x&id=5&fbclid=y",
            "https://a.org/f.zip?id=5",
        ),
        ("https://a.org/f.zip?UTM_Medium=x", "https://a.org/f.zip"),
        (
            "https://a.org/f?q=a%20b+c&gclid=1#part",
            "https://a.org/f?q=a%20b+c#part",
        ),
        (
            "https://youtu.be/abc?si=xyz&t=5",
            "https://youtu.be/abc?t=5",
        ),
        ("https://a.org/f?si=xyz", "https://a.org/f?si=xyz"),
        (
            "https://notyoutube.com/f?si=xyz",
            "https://notyoutube.com/f?si=xyz",
        ),
        (
            "https://a.org/f?utm_source=x&X-Amz-Signature=1",
            "https://a.org/f?utm_source=x&X-Amz-Signature=1",
        ),
        (
            "https://a.org/f?utm_source=x&token=1",
            "https://a.org/f?utm_source=x&token=1",
        ),
        (
            "magnet:?xt=urn:btih:1&utm_source=x",
            "magnet:?xt=urn:btih:1&utm_source=x",
        ),
        ("https://a.org/f?", "https://a.org/f?"),
        ("", ""),
    ] {
        let got = strip_tracking(link);
        assert_eq!(
            got.trim_end_matches('?'),
            clean.trim_end_matches('?'),
            "{link}"
        );
    }
}

#[test]
fn a_login_never_stays_in_a_saved_address() {
    assert_eq!(
        without_login("https://me:pw@a.org/f?x=1"),
        "https://a.org/f?x=1"
    );
    assert_eq!(without_login("https://a.org/a b"), "https://a.org/a b");
    assert_eq!(
        site_of("https://me:pw@a.org:8443/x/y?z").as_deref(),
        Some("https://a.org:8443/")
    );
    assert_eq!(site_of("file:///etc/passwd"), None);
}

#[tokio::test]
async fn endless_pages_are_not_kept_in_memory() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", server.local_addr().unwrap());
    let sent = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = sent.clone();
    tokio::spawn(async move {
        let mut small = true;
        loop {
            let (mut conn, _) = server.accept().await.unwrap();
            let _ = conn.read(&mut [0u8; 4096]).await;
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/xml; charset=windows-1251\r\nConnection: close\r\n\r\n";
            conn.write_all(head.as_bytes()).await.unwrap();
            if std::mem::take(&mut small) {
                conn.write_all(&[0xCF, 0xF0, 0xE8]).await.unwrap();
                continue;
            }
            while conn.write_all(&[b'a'; 65536]).await.is_ok() {
                count.fetch_add(65536, std::sync::atomic::Ordering::Relaxed);
            }
        }
    });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let small = client.get(&url).send().await.unwrap();
    assert_eq!(limited_text(small, 1 << 20).await.unwrap(), "При");
    let endless = client.get(&url).send().await.unwrap();
    let refused = limited_text(endless, 1 << 20).await.unwrap_err();
    assert!(refused.to_string().contains("larger than 1 MB"));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(sent.load(std::sync::atomic::Ordering::Relaxed) < 64 << 20);
}

#[test]
fn damaged_lists_keep_every_entry_that_can_still_be_read() {
    let dir = std::env::temp_dir().join(format!("mdm-repair-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let list = dir.join("list.json");
    std::fs::write(&list, b"[1, \"two\", 3]").unwrap();
    assert_eq!(read_list_or_keep::<u8>(&list), Some(vec![1, 3]));
    std::fs::write(&list, b"[1, 2, 3").unwrap();
    assert_eq!(read_list_or_keep::<u8>(&list), Some(vec![1, 2, 3]));
    std::fs::write(&list, b"[5, 6, 7]").unwrap();
    assert_eq!(read_list_or_keep::<u8>(&list), Some(vec![5, 6, 7]));
    for damaged in [&b""[..], b"\0\0\0\0\0\0", b"[5, 6", b"{}"] {
        std::fs::write(&list, damaged).unwrap();
        assert_eq!(
            read_list_or_keep::<u8>(&list),
            Some(vec![5, 6, 7]),
            "{damaged:?}"
        );
    }
    std::fs::remove_file(&list).unwrap();
    assert_eq!(read_list_or_keep::<u8>(&list), None);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_file_is_replaced_as_a_whole() {
    let dir = std::env::temp_dir().join(format!("mdm-safe-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.json");
    write_safely(&file, b"first").unwrap();
    write_safely(&file, b"second").unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"second");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn keeps_a_copy_of_files_it_cannot_read() {
    let dir = std::env::temp_dir().join(format!("mdm-keep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let good = dir.join("good.json");
    std::fs::write(&good, b"[1, 2]").unwrap();
    assert_eq!(read_json_or_keep::<Vec<u8>>(&good), Some(vec![1, 2]));
    let bad = dir.join("bad.json");
    std::fs::write(&bad, b"{ not json").unwrap();
    assert_eq!(read_json_or_keep::<Vec<u8>>(&bad), None);
    let kept: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("bad.json.broken-")
        })
        .collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(std::fs::read(kept[0].path()).unwrap(), b"{ not json");
    assert_eq!(
        read_json_or_keep::<Vec<u8>>(&dir.join("missing.json")),
        None
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reads_file_names_from_headers_with_any_characters() {
    assert_eq!(
        strip_prefix_ci("FILENAME=a.zip", "filename="),
        Some("a.zip")
    );
    assert_eq!(strip_prefix_ci("ğğğğğğğğğğ", "filename="), None);
    assert_eq!(strip_prefix_ci("fileğ", "filename="), None);
    assert_eq!(strip_prefix_ci("", "filename="), None);
}

#[test]
fn spots_links_to_the_local_network() {
    for url in [
        "http://192.168.1.1/admin",
        "http://10.0.0.5/file.zip",
        "http://172.20.1.1/",
        "http://127.0.0.1:8080/x",
        "http://localhost/x",
        "http://router/",
        "http://nas.local/share/a.iso",
        "http://[::1]/x",
        "http://[fd00::1]/x",
        "http://169.254.1.1/",
    ] {
        assert!(private_network_link(url), "{url}");
    }
    for url in [
        "https://example.com/file.zip",
        "http://8.8.8.8/x",
        "https://172.32.0.1/",
        "https://[2001:db8::1]/",
        "magnet:?xt=urn:btih:abc",
    ] {
        assert!(!private_network_link(url), "{url}");
    }
}

#[test]
fn compares_folders_loosely() {
    assert!(same_dir(
        "C:\\Users\\a\\Downloads\\",
        "c:/users/a/downloads"
    ));
    assert!(!same_dir(
        "C:\\Users\\a\\Downloads",
        "C:\\Users\\a\\Torrents"
    ));
}

#[test]
fn only_web_links_count() {
    assert!(web_link("https://a.example/x"));
    assert!(web_link("http://a.example"));
    assert!(!web_link("file:///C:/Windows/system32/calc.exe"));
    assert!(!web_link("javascript:alert(1)"));
    assert!(!web_link("ms-settings:"));
}

#[test]
fn spots_unencrypted_links() {
    assert!(insecure_link("http://example.com/a.zip"));
    assert!(insecure_link(" HTTP://example.com"));
    assert!(!insecure_link("https://example.com/a.zip"));
    assert!(!insecure_link("magnet:?xt=urn:btih:abc"));
    assert!(!insecure_link("ftp"));
}

#[test]
fn disposition_parsing() {
    assert_eq!(
        filename_from_disposition("attachment; filename=\"a b.zip\"").as_deref(),
        Some("a b.zip")
    );
    assert_eq!(
        filename_from_disposition("attachment; filename=x.bin; filename*=UTF-8''%C3%A7.zip")
            .as_deref(),
        Some("ç.zip")
    );
}

#[test]
fn sanitizing() {
    assert_eq!(sanitize_filename("a/b:c?.txt"), "a_b_c_.txt");
    assert_eq!(sanitize_filename("CON.txt"), "_CON.txt");
    assert_eq!(sanitize_filename("  "), "download");
    assert_eq!(
        sanitize_filename("invoice\u{202E}fdp.exe"),
        "invoicefdp.exe"
    );
    assert_eq!(
        sanitize_filename("report.pdf                    .exe"),
        "report.pdf .exe"
    );
    assert_eq!(sanitize_filename("a\u{200B}b.zip"), "ab.zip");
    let cjk = sanitize_filename(&format!("{}.mp4", "動画".repeat(150)));
    assert!(cjk.len() <= 240 && cjk.ends_with(".mp4"), "{}", cjk.len());
    let long_ext = sanitize_filename(&format!("a.{}", "x".repeat(400)));
    assert!(long_ext.len() <= 240 && long_ext.chars().count() <= 200);
    let latin = sanitize_filename(&format!("{}.zip", "a".repeat(300)));
    assert_eq!(latin.chars().count(), 200);
    assert!(latin.ends_with(".zip"));
}

#[test]
fn reddit_links_become_playlists() {
    assert_eq!(
        reddit_video_url("https://v.redd.it/2kmciqy1xxuh1"),
        "https://v.redd.it/2kmciqy1xxuh1/HLSPlaylist.m3u8"
    );
    assert_eq!(
        reddit_video_url("https://v.redd.it/abc/HLSPlaylist.m3u8?a=1"),
        "https://v.redd.it/abc/HLSPlaylist.m3u8?a=1"
    );
    assert_eq!(
        reddit_video_url("https://www.youtube.com/watch?v=1"),
        "https://www.youtube.com/watch?v=1"
    );
}

#[test]
fn media_titles() {
    let yt = "https://www.youtube.com/watch?v=abc";
    assert_eq!(media_title(Some("YouTube"), yt), None);
    assert_eq!(media_title(Some("(3) YouTube"), yt), None);
    assert_eq!(
        media_title(Some("(12) Big Buck Bunny 4K - YouTube"), yt).as_deref(),
        Some("Big Buck Bunny 4K")
    );
    assert_eq!(
        media_title(Some("Song | Instagram"), "https://www.instagram.com/p/x/").as_deref(),
        Some("Song")
    );
    assert_eq!(
        media_title(Some("Live - Twitch"), "https://m.youtube.com/watch?v=1").as_deref(),
        Some("Live - Twitch")
    );
    assert_eq!(media_title(Some("  "), yt), None);
    assert_eq!(media_title(None, yt), None);
}

#[test]
fn url_names() {
    assert_eq!(
        filename_from_url("https://x.org/dir/file%20name.iso?x=1").as_deref(),
        Some("file name.iso")
    );
    assert_eq!(filename_from_url("https://x.org/"), None);
    assert_eq!(
        filename_from_url("https://x.org/a/.bashrc").as_deref(),
        Some("bashrc")
    );
    assert_eq!(filename_from_url("https://x.org/a/..%2E"), None);
    for hidden in [
        "attachment; filename=\".bashrc\"",
        "attachment; filename*=UTF-8''%2Ebashrc",
        "attachment; filename*=UTF-8''%2E%2E; filename=\" . bashrc\"",
    ] {
        assert_eq!(
            filename_from_disposition(hidden).as_deref(),
            Some("bashrc"),
            "{hidden}"
        );
    }
    assert_eq!(
        filename_from_disposition("attachment; filename=\"..\""),
        None
    );
}

#[test]
fn deleting_traces_also_removes_the_backup_copies() {
    let dir = std::env::temp_dir().join(format!("multron-copies-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let list = dir.join("downloads.json");
    let gone = [
        "downloads.json.bak",
        "downloads.json.broken-1",
        "downloads.json.broken-22",
    ];
    let stays = [
        "downloads.json",
        "settings.json.bak",
        "downloads.json.broken",
        "other.json.broken-1",
    ];
    for name in gone.iter().chain(&stays) {
        std::fs::write(dir.join(name), "[]").unwrap();
    }
    forget_copies(&list);
    for name in gone {
        assert!(!dir.join(name).exists(), "{name} is still there");
    }
    for name in stays {
        assert!(dir.join(name).exists(), "{name} is gone");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn saving_works_after_the_data_folder_was_deleted() {
    let dir = std::env::temp_dir().join(format!("mdm-nodata-{}", uuid::Uuid::new_v4()));
    let file = dir.join("deep").join("downloads.json");
    write_safely(&file, b"[1]").unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    write_safely(&file, b"[2]").unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"[2]");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn many_writers_of_one_file_never_disturb_each_other() {
    let dir = std::env::temp_dir().join(format!("mdm-writers-{}", uuid::Uuid::new_v4()));
    let file = dir.join("settings.json");
    std::thread::scope(|s| {
        for n in 0..8u8 {
            let file = &file;
            s.spawn(move || {
                for _ in 0..25 {
                    write_safely(file, &vec![b'a' + n; 3000]).unwrap();
                }
            });
        }
    });
    let kept = std::fs::read(&file).unwrap();
    assert!(kept.len() == 3000 && kept.iter().all(|b| *b == kept[0]));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(windows)]
#[test]
fn a_moved_windows_tool_is_found_in_its_second_place() {
    let dir = std::env::temp_dir().join(format!("mdm-tools-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let (usual, other) = (dir.join("a.exe"), dir.join("b.exe"));
    assert_eq!(first_there(usual.clone(), other.clone()), usual);
    std::fs::write(&other, b"b").unwrap();
    assert_eq!(first_there(usual.clone(), other.clone()), other);
    std::fs::write(&usual, b"a").unwrap();
    assert_eq!(first_there(usual.clone(), other), usual);
    std::fs::remove_dir_all(dir).unwrap();
    assert!(system_tool("cmd.exe").is_absolute());
}

#[test]
fn a_chosen_file_that_is_too_big_or_no_file_is_not_read() {
    let dir = std::env::temp_dir().join(format!("mdm-chosen-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.bin");
    std::fs::write(&file, [7u8; 100]).unwrap();
    assert_eq!(read_chosen(&file, 100).unwrap().len(), 100);
    assert!(read_chosen(&file, 99).is_err());
    assert!(read_chosen(&dir, 100).is_err());
    assert!(read_chosen(dir.join("none"), 100).is_err());
    #[cfg(target_os = "linux")]
    assert!(read_chosen("/dev/zero", 100).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
