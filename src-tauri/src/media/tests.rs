use super::*;

fn cookie(name: &str, value: &str, domain: &str) -> crate::model::BrowserCookie {
    serde_json::from_value(serde_json::json!({
        "name": name, "value": value, "domain": domain
    }))
    .unwrap()
}

#[test]
fn a_redirect_circle_is_not_tried_again() {
    for error in [
        "could not connect to http://a/b: error following redirect: too many redirects",
        "refused a redirect to your own network",
    ] {
        assert!(matches!(classify_failure(error), Failure::Other), "{error}");
    }
}

#[test]
fn a_cookie_cannot_smuggle_in_another_line() {
    let dir = std::env::temp_dir().join(format!("mdm-cookies-{}", std::process::id()));
    let path = dir.join("probe-a.txt");
    let cookies = [
        cookie("good", "one two", ".a.example"),
        cookie(
            "bad",
            "x\n.bank.example\tTRUE\t/\tTRUE\t0\tsession\tstolen",
            "a.example",
        ),
        cookie("bad\tname", "x", "a.example"),
        cookie("bad", "x", "a.example\r\nb.example"),
        cookie("last", "ok", "a.example"),
    ];
    write_cookie_file(&path, &cookies).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = text.lines().skip(1).collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(lines.iter().all(|l| l.split('\t').count() == 7), "{text}");
    assert!(!text.contains("bank.example"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "other people on this computer can read it");
    }
    std::fs::write(dir.join("keep.txt"), "x").unwrap();
    assert_eq!(forget_lookup_cookies(&dir), 1);
    assert!(dir.join("keep.txt").exists() && !path.exists());
    {
        let file = CookieFile(dir.join("probe-b.txt"));
        write_cookie_file(&file.0, &cookies).unwrap();
    }
    assert!(!dir.join("probe-b.txt").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mp4_prefers_codecs_every_player_supports() {
    assert_eq!(video_sort(None, "mp4"), "res,vcodec:h264,fps,acodec:aac");
    assert_eq!(
        video_sort(Some(1080), "mp4"),
        "res:1080,vcodec:h264,fps,acodec:aac"
    );
    assert_eq!(video_sort(None, "mkv"), "res,fps,ext:mp4:m4a");
    let args = format_args("best", true, "mp4");
    assert!(args.contains(&"res,vcodec:h264,fps,acodec:aac".to_string()));
    assert!(args.contains(&video_selector(None, "mp4")));
    assert_eq!(
        format_args("720", false, "mp4"),
        vec!["-f", "b[height<=720]/b"]
    );
}

#[test]
fn reads_the_codecs_ffmpeg_reports() {
    let story = "  Stream #0:0[0x1](und): Video: vp9 (Profile 0) (vp09 / 0x39307076), yuv420p, 720x1280, 18 kb/s, 1 fps\n  Stream #0:1[0x2](und): Audio: aac (HE-AAC) (mp4a / 0x6134706D), 48000 Hz";
    assert_eq!(codec_of(story, "Video").as_deref(), Some("vp9"));
    assert_eq!(codec_of(story, "Audio").as_deref(), Some("aac"));
    let cover = "  Stream #0:0: Audio: opus, 48000 Hz\n  Stream #0:1: Video: mjpeg, yuvj420p (attached pic)";
    assert_eq!(codec_of(cover, "Video"), None);
    assert_eq!(
        codec_of("  Stream #0:0: Video: h264 (High), yuv420p", "Video").as_deref(),
        Some("h264")
    );
}

#[test]
fn spots_files_without_a_picture() {
    let audio_only = "Input #0, mov,mp4\n  Stream #0:0[0x1](und): Audio: aac (LC), 44100 Hz\n  Stream #0:1[0x2]: Video: mjpeg, yuvj420p, 320x320 (attached pic)";
    assert!(!streams_have_video(audio_only));
    let video =
        "  Stream #0:0[0x1](und): Video: h264 (High), yuv420p, 720x1280\n  Stream #0:1: Audio: aac";
    assert!(streams_have_video(video));
    assert!(is_video_file(Path::new("a/b.MP4")));
    assert!(!is_video_file(Path::new("a/b.m4a")));
    let safe = format_args(SAFE_VIDEO, true, "mp4");
    assert!(safe[1].starts_with("bv*[height>0][vcodec!=none]+ba"));
}

#[test]
fn a_refused_certificate_is_named_and_not_taken_for_a_lost_connection() {
    let refused = "error sending request for url (https://localhost/x): client error (Connect): invalid peer certificate: Expired";
    assert!(secure_connection_refused(refused).is_some_and(|w| w.contains("certificate")));
    let plain = "client error (Connect): received corrupt message of type InvalidContentType";
    assert!(secure_connection_refused(plain).is_some_and(|w| w.contains("http://")));
    let old = "client error (Connect): received fatal alert: ProtocolVersion";
    assert!(secure_connection_refused(old).is_some_and(|w| w.contains("TLS 1.3")));
    for error in [
        "client error (Connect): tcp connect error: Connection refused (os error 111)",
        "connection interrupted: tls handshake eof",
        "server answered HTTP 503 Service Unavailable",
    ] {
        assert_eq!(secure_connection_refused(error), None, "{error}");
    }
}

#[test]
fn a_missing_ffmpeg_does_not_throw_the_download_away() {
    for error in [
        "Postprocessing: ffmpeg not found. Please install or provide the path using --ffmpeg-location",
        "ERROR: Postprocessing: ffprobe and ffmpeg not found. Please install or provide the path using --ffmpeg-location",
        "ERROR: Postprocessing: ffprobe not found. Please install",
    ] {
        assert_eq!(classify_failure(error), Failure::Helper, "{error}");
    }
}

#[test]
fn classifies_failures() {
    assert_eq!(
        classify_failure(
            "Postprocessing: Error opening input files: Invalid data found when processing input"
        ),
        Failure::Corrupt
    );
    assert_eq!(
        classify_failure("ERROR: unable to download video data: <urlopen error [WinError 10054] An existing connection was forcibly closed>"),
        Failure::Network
    );
    assert_eq!(
        classify_failure("ERROR: unable to download video data: HTTP Error 403: Forbidden"),
        Failure::Network
    );
    assert_eq!(
        classify_failure("could not connect to https://x"),
        Failure::Network
    );
    assert_eq!(
        classify_failure("server answered HTTP 404 Not Found"),
        Failure::Other
    );
    assert_eq!(
        classify_failure("ERROR: [youtube] x: Video unavailable"),
        Failure::Other
    );
}

#[test]
fn video_size_comes_from_exact_sizes_only() {
    let mut m = MediaTotals::default();
    assert_eq!(m.update(20, None, Some(2_900_000)), (20, None));
    assert_eq!(m.update(400, None, Some(1500)), (400, Some(1500)));
    assert_eq!(m.update(300, None, Some(1200)), (400, Some(1500)));
    assert_eq!(m.update(900, None, Some(1550)), (900, Some(1500)));
    assert_eq!(m.update(1480, None, Some(1600)), (1480, Some(1600)));
    assert_eq!(m.update(1550, None, Some(1600)), (1550, Some(1600)));

    let mut exact = MediaTotals::default();
    exact.set_exact(1000);
    assert_eq!(exact.update(100, None, Some(9000)), (100, Some(1000)));
    assert_eq!(exact.update(800, Some(800), None), (800, Some(1000)));
    assert_eq!(exact.update(10, None, Some(50)), (810, Some(1000)));
    assert_eq!(exact.update(200, Some(200), None), (1000, Some(1000)));

    let mut parts = MediaTotals::default();
    assert_eq!(parts.update(500, Some(500), None), (500, Some(500)));
    assert_eq!(parts.update(20, Some(100), None), (520, Some(600)));
    assert_eq!(parts.update(100, Some(100), None), (600, Some(600)));
}

#[test]
fn plans_the_total_from_approximate_sizes() {
    assert_eq!(
        planned_sizes("[null, null]|[\"v\", \"a\"]|NA|[16317000, 882903]"),
        Some(vec![16317000, 882903])
    );
    assert_eq!(
        planned_sizes("[1000, null]|[\"v\", \"a\"]|NA|[900, 50.5]"),
        Some(vec![1000, 50])
    );
    assert_eq!(
        planned_sizes("[null, null]|[\"v\", \"a\"]|NA|[16317000, null]"),
        None
    );
    assert_eq!(planned_sizes("NA|NA|NA|NA"), None);
    assert_eq!(
        planned_sizes("[]|[\"v\", \"a\"]|NA|[]|[1242.478, 67.226]|105.067"),
        Some(vec![16_317_929, 882_904])
    );
    assert_eq!(
        planned_sizes("[]|[\"v\", \"a\"]|NA|[]|[1242.478, 67.226]|NA"),
        None
    );
    assert_eq!(
        exact_size("[700, 300]|[\"137\", \"140\"]|NA|[1, 2]"),
        Some(1000)
    );

    let mut t = MediaTotals::default();
    t.set_plan(vec![16_000_000, 880_000]);
    let first = t.update(1_000, Some(16_317_376), None).1.unwrap();
    assert_eq!(first, 16_317_376 + 888_800);
    assert_eq!(t.update(16_317_376, Some(16_317_376), None).1, Some(first));
    assert_eq!(t.update(1_000, Some(884_397), None).1, Some(first));
    assert_eq!(t.update(884_397, Some(884_397), None).1, Some(first));

    let mut bigger = MediaTotals::default();
    bigger.set_plan(vec![1_000, 1_000]);
    let start = bigger.update(10, Some(1_000), None).1.unwrap();
    assert_eq!(start, 2_010);
    assert_eq!(bigger.update(1_000, Some(1_000), None).1, Some(2_010));
    assert_eq!(bigger.update(10, Some(3_000), None).1, Some(4_000));
}

#[test]
fn reads_exact_sizes_only_when_every_part_has_one() {
    assert_eq!(exact_size("[700, 300]|[\"137\", \"140\"]|NA"), Some(1000));
    assert_eq!(exact_size("[300]|[\"270\", \"140\"]|NA"), None);
    assert_eq!(exact_size("NA|NA|4096"), Some(4096));
    assert_eq!(exact_size("NA|NA|NA"), None);
}

#[test]
fn finds_videos_that_can_be_downloaded_with_several_connections() {
    let merged = serde_json::json!({
        "requested_formats": [
            { "format_id": "hd", "protocol": "https", "url": "https://cdn.example/v.mp4" },
            { "format_id": "a", "protocol": "https", "url": "https://cdn.example/a.m4a" }
        ]
    });
    assert_eq!(direct_formats(&merged).map(|f| f.len()), Some(2));
    let single = serde_json::json!({ "format_id": "720", "protocol": "https", "url": "https://cdn.example/v.mp4" });
    assert_eq!(direct_formats(&single).map(|f| f.len()), Some(1));
    let hls = serde_json::json!({ "format_id": "hls-1", "protocol": "m3u8_native", "url": "https://cdn.example/v.m3u8" });
    assert!(direct_formats(&hls).is_none());
    let live = serde_json::json!({ "format_id": "1", "protocol": "https", "url": "https://x/v", "is_live": true });
    assert!(direct_formats(&live).is_none());
    assert!(direct_formats(&serde_json::json!({ "_type": "playlist" })).is_none());
}

#[test]
fn hands_downloaded_parts_back_to_yt_dlp() {
    let dir = std::env::temp_dir();
    let video = dir.join("v.part");
    let mut info = serde_json::json!({
        "formats": [
            { "format_id": "hd", "protocol": "https", "url": "https://cdn.example/v.mp4" },
            { "format_id": "sd", "protocol": "https", "url": "https://cdn.example/s.mp4" }
        ],
        "requested_formats": [
            { "format_id": "hd", "protocol": "https", "url": "https://cdn.example/v.mp4" }
        ]
    });
    use_local_files(&mut info, &[("hd".into(), video.clone())]);
    let expected = url::Url::from_file_path(&video).unwrap().to_string();
    assert_eq!(info["formats"][0]["url"], expected.as_str());
    assert_eq!(info["formats"][1]["url"], "https://cdn.example/s.mp4");
    assert_eq!(info["requested_formats"][0]["url"], expected.as_str());

    let headers = format_headers(&serde_json::json!({
        "http_headers": { "User-Agent": "UA", "Referer": "https://site.example/" },
        "cookies": "sid=abc; Domain=.site.example; Path=/; Secure; lang=en; Expires=123"
    }));
    assert_eq!(headers["user-agent"], "UA");
    assert_eq!(headers["cookie"], "sid=abc; lang=en");
}

#[test]
fn splits_youtube_videos_into_parts_for_several_connections() {
    let yt = "https://www.youtube.com/watch?v=1";
    assert_eq!(
        youtube_split_args(yt, 8),
        &["--extractor-args", "youtube:formats=dashy"]
    );
    assert!(youtube_split_args(yt, 1).is_empty());
    assert!(youtube_split_args("https://vimeo.com/1", 8).is_empty());
}

#[test]
fn reads_the_deno_version() {
    assert_eq!(
        parse_deno_version("deno 2.5.4 (stable, release, x86_64-pc-windows-msvc)\nv8 14.0\n")
            .as_deref(),
        Some("2.5.4")
    );
    assert_eq!(parse_deno_version("node v22"), None);
    assert!(deno_auto_install() == (!SYSTEM_TOOLS && deno_asset().is_some()));
}

#[test]
fn reads_the_ffmpeg_version() {
    assert_eq!(
        parse_ffmpeg_version(
            "ffmpeg version N-121234-gabc1234-20261127 Copyright (c) 2000-2026\nbuilt with gcc\n"
        )
        .as_deref(),
        Some("N-121234-gabc1234-20261127")
    );
    assert_eq!(
        parse_ffmpeg_version("ffmpeg version 7.1.2 Copyright").as_deref(),
        Some("7.1.2")
    );
    assert_eq!(parse_ffmpeg_version("ffprobe version 7.1"), None);
}

#[tokio::test]
async fn answers_a_recent_lookup_from_memory() {
    let dir = std::env::temp_dir().join(format!("multron-probe-cache-{}", std::process::id()));
    let tools = Tools::new(dir.clone(), reqwest::Client::new());
    let url = "https://example.com/watch?v=abc";
    tools.remember_info(
        url,
        serde_json::json!({ "title": "Cached video", "formats": [{ "format_id": "18", "height": 360, "vcodec": "avc1", "acodec": "mp4a" }] }),
    );
    let info = tools
        .probe(url, None, "")
        .await
        .expect("answered from memory");
    assert_eq!(info.title, "Cached video");
    assert!(tools.probing.lock().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_cancelled_reuse_removes_its_temp_file() {
    let dir = std::env::temp_dir().join(format!("multron-reuse-temp-{}", std::process::id()));
    let path = dir.join("info.json");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&path, b"{}").unwrap();
    let guarded = async {
        let _file = TempFile(path.clone());
        std::future::pending::<()>().await;
    };
    assert!(tokio::time::timeout(Duration::from_millis(20), guarded)
        .await
        .is_err());
    assert!(!path.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_cancelled_lookup_leaves_nothing_behind() {
    let dir = std::env::temp_dir().join(format!("multron-probe-gate-{}", std::process::id()));
    let tools = Tools::new(dir.clone(), reqwest::Client::new());
    let url = "https://example.com/watch?v=gate";
    let first = ProbeTurn::new(&tools.probing, url);
    let held = first.gate.lock().await;
    let waited = tokio::time::timeout(Duration::from_millis(50), tools.probe(url, None, "")).await;
    assert!(waited.is_err());
    assert_eq!(tools.probing.lock().len(), 1);
    drop(held);
    drop(first);
    assert!(tools.probing.lock().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads yt-dlp from GitHub"]
async fn live_installs_and_updates_ytdlp() {
    let dir = std::env::temp_dir().join(format!("multron-ytdlp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let tools = Tools::new(dir.clone(), reqwest::Client::new());
    let first = tools.install_ytdlp(|_| {}).await.expect("first install");
    assert!(tools.ytdlp_path().is_file());
    assert_eq!(tools.ytdlp_version().await.as_deref(), Some(first.as_str()));
    let again = tools
        .install_ytdlp(|_| {})
        .await
        .expect("update over the old copy");
    assert_eq!(first, again);
    assert!(!dir.join("yt-dlp.new").exists() && !dir.join("yt-dlp.old").exists());
    println!("yt-dlp {first} at {}", tools.ytdlp_path().display());
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(all(feature = "distro", target_os = "linux"))]
#[tokio::test]
async fn distro_builds_only_use_the_system_tools() {
    let dir = std::env::temp_dir().join(format!("multron-distro-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("ffmpeg")).unwrap();
    std::fs::create_dir_all(dir.join("deno")).unwrap();
    std::fs::write(dir.join("ffmpeg").join("ffmpeg"), b"old").unwrap();
    std::fs::write(dir.join("deno").join("deno"), b"old").unwrap();
    let tools = Tools::new(dir.clone(), reqwest::Client::new());
    assert!(!tools.ytdlp_path().starts_with(&dir));
    assert_ne!(tools.ffmpeg_location(), Some(dir.join("ffmpeg")));
    assert_ne!(tools.deno_location(), Some(dir.join("deno").join("deno")));
    assert!(!ffmpeg_auto_install());
    assert!(!deno_auto_install());
    let status = tools.status().await;
    assert!(status.system_tools && !status.ffmpeg_managed && !status.deno_managed);
    let cancel = CancellationToken::new();
    for err in [
        tools.install_ytdlp(|_| {}).await.unwrap_err(),
        tools.install_ffmpeg(|_| {}, &cancel).await.unwrap_err(),
        tools.install_deno(|_| {}, &cancel).await.unwrap_err(),
    ] {
        assert!(format!("{err:#}").contains("package manager"), "{err:#}");
    }
    assert!(!tools.update_ffmpeg(|_| {}).await.unwrap());
    assert!(!tools.update_deno(|_| {}).await.unwrap());
    let update = tools.ytdlp_update().await;
    assert!(!update.managed && update.latest.is_none() && !update.update_available);
    assert!(crate::sandbox::store_managed());
    let app = crate::updates::check_app(&reqwest::Client::new(), &Default::default()).await;
    assert!(app.latest.is_none() && app.error.is_none() && !app.has_update);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(not(all(feature = "distro", target_os = "linux")))]
#[tokio::test]
async fn a_silent_ytdlp_is_not_installed_again_and_again() {
    let dir = std::env::temp_dir().join(format!("multron-ytdlp-stamp-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let tools = Tools::new(dir.clone(), reqwest::Client::new());
    std::fs::write(tools.ytdlp_stamp_path(), "2026.12.06").unwrap();
    assert_eq!(tools.ytdlp_installed_version().await, None);
    std::fs::create_dir_all(tools.ytdlp_path().parent().unwrap()).unwrap();
    std::fs::write(tools.ytdlp_path(), b"does not run").unwrap();
    assert_eq!(
        tools.ytdlp_installed_version().await.as_deref(),
        Some("2026.12.06")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(not(all(feature = "distro", target_os = "linux")))]
#[test]
fn moves_old_tools_into_their_own_folders() {
    let dir = std::env::temp_dir().join(format!("multron-tools-move-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for name in [exe("ffmpeg"), exe("ffprobe"), exe("deno"), exe("yt-dlp")] {
        std::fs::write(dir.join(&name), name.as_bytes()).unwrap();
    }
    std::fs::write(dir.join("ffmpeg-version.json"), b"{}").unwrap();
    let tools = Tools::new(dir.clone(), reqwest::Client::new());
    assert_eq!(
        std::fs::read(tools.managed_ffmpeg()).unwrap(),
        exe("ffmpeg").as_bytes()
    );
    assert!(dir.join("ffmpeg").join(exe("ffprobe")).is_file());
    assert!(dir.join("ffmpeg").join("ffmpeg-version.json").is_file());
    assert_eq!(
        std::fs::read(tools.managed_deno()).unwrap(),
        exe("deno").as_bytes()
    );
    assert_eq!(tools.ffmpeg_location(), Some(dir.join("ffmpeg")));
    if !cfg!(windows) {
        assert_eq!(
            std::fs::read(tools.ytdlp_path()).unwrap(),
            exe("yt-dlp").as_bytes()
        );
    } else {
        assert!(!tools.ytdlp_path().exists());
    }
    Tools::new(dir.clone(), reqwest::Client::new());
    assert!(tools.managed_ffmpeg().is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn finds_a_file_in_a_checksum_list() {
    let list = "622ed48023cac1daa52a3bf3a6ac38f03514de214b5f0fa069389fd0f6d17e5c  yt-dlp.exe
824860984b96ca01de09f98f7bfd74ed7bbdce72a3340b51af8b9dc5ee037a5f  yt-dlp_win.zip
";
    assert_eq!(
        parse_checksum(list, "yt-dlp_win.zip").as_deref(),
        Some("824860984b96ca01de09f98f7bfd74ed7bbdce72a3340b51af8b9dc5ee037a5f")
    );
    assert_eq!(parse_checksum(list, "yt-dlp_win_arm64.zip"), None);
    assert_eq!(parse_checksum("ABC  yt-dlp.exe", "yt-dlp.exe"), None);
}

#[test]
fn reads_ytdlp_version_and_rejects_empty_output() {
    assert_eq!(
        parse_ytdlp_version(
            "2026.11.23
"
        )
        .as_deref(),
        Some("2026.11.23")
    );
    assert_eq!(
        parse_ytdlp_version("2026.11.23.235000 (nightly)").as_deref(),
        Some("2026.11.23.235000")
    );
    assert_eq!(
        parse_ytdlp_version(
            "[debug] note
2026.01.02
"
        )
        .as_deref(),
        Some("2026.01.02")
    );
    assert_eq!(parse_ytdlp_version(""), None);
    assert_eq!(
        parse_ytdlp_version(
            "   
"
        ),
        None
    );
    assert_eq!(parse_ytdlp_version("Usage: yt-dlp [OPTIONS]"), None);
}

#[test]
fn recognizes_instagram_profiles() {
    assert!(instagram_profile("https://www.instagram.com/instagram/"));
    assert!(instagram_profile("https://instagram.com/natgeo"));
    assert!(instagram_profile("https://www.instagram.com/natgeo/reels/"));
    assert!(!instagram_profile(
        "https://www.instagram.com/reel/Chunk8-jurw/"
    ));
    assert!(!instagram_profile(
        "https://www.instagram.com/natgeo/reel/Chunk8-jurw/"
    ));
    assert!(!instagram_profile(
        "https://www.instagram.com/p/aye83DjauH/"
    ));
    assert!(!instagram_profile(
        "https://www.instagram.com/stories/natgeo/3412345678901234567/"
    ));
    assert!(!instagram_profile("https://www.instagram.com/explore/"));
    assert!(!instagram_profile("https://www.youtube.com/natgeo"));
    assert!(needs_sign_in(
        "ERROR: [instagram:story] You need to log in to access this content."
    ));
}

fn test_ffmpeg() -> Option<PathBuf> {
    let managed = std::env::var_os("APPDATA")
        .map(|a| {
            PathBuf::from(a)
                .join("com.multron.downloadmanager")
                .join("tools")
        })
        .map(|d| d.join("ffmpeg"))
        .filter(|d| d.join(exe("ffmpeg")).is_file());
    managed.or_else(|| util::which("ffmpeg").and_then(|p| p.parent().map(Path::to_path_buf)))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "reads a YouTube video's formats"]
async fn live_quality_sizes() {
    let tools = PathBuf::from(std::env::var("MULTRON_TOOLS_DIR").expect("MULTRON_TOOLS_DIR"));
    let url = std::env::var("MULTRON_TEST_URL").expect("MULTRON_TEST_URL");
    let info = Tools::new(tools, reqwest::Client::new())
        .probe(&url, None, "")
        .await
        .unwrap();
    for (id, s) in &info.sizes {
        println!(
            "size {id}: {}{:.1} MB",
            if s.exact { "" } else { "~" },
            s.size as f64 / 1048576.0
        );
    }
    assert!(info.sizes.contains_key("best"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "looks a video up with yt-dlp"]
async fn live_reuses_the_size_info() {
    let tools = PathBuf::from(std::env::var("MULTRON_TOOLS_DIR").expect("MULTRON_TOOLS_DIR"));
    let url = std::env::var("MULTRON_REUSE_URL")
        .unwrap_or_else(|_| "https://archive.org/details/BigBuckBunny_124".into());
    let dir = std::env::temp_dir().join(format!("multron-reuse-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let lookup = Tools::new(tools.clone(), reqwest::Client::new());
    let started = std::time::Instant::now();
    let sizes = lookup.probe(&url, None, "").await.unwrap();
    println!("size lookup: {:?}", started.elapsed());
    assert!(!sizes.sizes.is_empty());
    let cached = lookup.cached_info(&url).expect("the lookup is kept");
    let job = MediaJob {
        exe: tools.join("yt-dlp").join(exe("yt-dlp")),
        url: url.clone(),
        dir: dir.clone(),
        quality: "best".into(),
        container: "mp4".into(),
        playlist: false,
        fragments: 1,
        rate_limit: 0,
        ffmpeg: None,
        cookies_file: None,
        cookies_browser: String::new(),
        embed_metadata: false,
        embed_thumbnail: false,
        filename: None,
        copy: 0,
        js_runtime: None,
        local_info: None,
        referer: None,
        user_agent: None,
    };
    let started = std::time::Instant::now();
    let reused = extract_from(&job, &cached).await.unwrap();
    println!("from the kept info: {:?}", started.elapsed());
    let formats = direct_formats(&reused).expect("direct formats from the kept info");
    assert!(!formats.is_empty());
    let via_extract = extract(&job, Some(&cached)).await.unwrap();
    assert_eq!(via_extract.get("id"), reused.get("id"));
    assert!(std::fs::read_dir(std::env::temp_dir())
        .unwrap()
        .flatten()
        .all(|e| !e.file_name().to_string_lossy().starts_with("mdm-info-")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "downloads a YouTube video with the multi-connection engine"]
async fn live_youtube_engine_qualities() {
    let tools = PathBuf::from(std::env::var("MULTRON_TOOLS_DIR").expect("MULTRON_TOOLS_DIR"));
    let out = PathBuf::from(std::env::var("MULTRON_TEST_DIR").expect("MULTRON_TEST_DIR"));
    let url = std::env::var("MULTRON_TEST_URL").expect("MULTRON_TEST_URL");
    let qualities = std::env::var("MULTRON_QUALITIES").unwrap_or_else(|_| "1080".into());
    let client = reqwest::Client::builder().http1_only().build().unwrap();
    for quality in qualities.split(',') {
        let dir = out.join(format!("engine-{quality}"));
        std::fs::create_dir_all(&dir).unwrap();
        let mut job = MediaJob {
            exe: tools.join("yt-dlp").join(exe("yt-dlp")),
            url: url.clone(),
            dir: dir.clone(),
            quality: quality.into(),
            container: std::env::var("MULTRON_CONTAINER").unwrap_or_else(|_| "mp4".into()),
            playlist: false,
            fragments: 8,
            rate_limit: 0,
            ffmpeg: Some(tools.join("ffmpeg")),
            cookies_file: None,
            cookies_browser: String::new(),
            embed_metadata: true,
            embed_thumbnail: false,
            filename: None,
            copy: 0,
            js_runtime: Some(tools.join("deno").join(exe("deno"))),
            local_info: None,
            referer: None,
            user_agent: None,
        };
        let started = std::time::Instant::now();
        let mut info = extract(&job, None).await.unwrap();
        let formats = direct_formats(&info).expect("formats are not direct");
        if let Some(wait) = available_in(&formats, unix_now()) {
            tokio::time::sleep(wait).await;
        }
        let found = started.elapsed().as_secs_f64();
        let mut local = Vec::new();
        let mut bytes = 0u64;
        let dl = std::time::Instant::now();
        for f in &formats {
            let id = f["format_id"].as_str().unwrap().to_string();
            let headers = format_headers(f);
            let probe = crate::engine::probe(&client, f["url"].as_str().unwrap(), &headers)
                .await
                .unwrap();
            let part = dir.join(format!(".f{id}.mdmpart"));
            let progress = crate::engine::Progress::new(probe.total, &[], 8);
            let done = crate::engine::run(Arc::new(crate::engine::Job {
                client: client.clone(),
                url: probe.final_url.clone(),
                headers,
                part: part.clone(),
                resumable: probe.resumable,
                progress: progress.clone(),
                cancel: CancellationToken::new(),
                limiters: Vec::new(),
                retries: 4,
                transform: None,
                if_range: probe.validator.clone(),
                max_request: Some(8 << 20),
                window: None,
            }))
            .await
            .unwrap();
            assert!(done);
            bytes += std::fs::metadata(&part).unwrap().len();
            local.push((id, part));
        }
        let secs = dl.elapsed().as_secs_f64();
        use_local_files(&mut info, &local);
        let info_path = dir.join(".info.json");
        std::fs::write(&info_path, serde_json::to_vec(&info).unwrap()).unwrap();
        job.local_info = Some(info_path);
        let mut file = None;
        let finish = std::time::Instant::now();
        assert!(run(job, CancellationToken::new(), |ev| {
            if let MediaEvent::File(f) = ev {
                file = Some(f);
            }
        })
        .await
        .unwrap());
        let file = file.expect("no file");
        println!(
            "{quality}: formats {:?}, found in {found:.1}s, {:.1} MB downloaded in {secs:.1}s = {:.2} MB/s, joined in {:.1}s, file {:.1} MB",
            local.iter().map(|(i, _)| i.as_str()).collect::<Vec<_>>(),
            bytes as f64 / 1048576.0,
            bytes as f64 / 1048576.0 / secs,
            finish.elapsed().as_secs_f64(),
            std::fs::metadata(&file).unwrap().len() as f64 / 1048576.0
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads a YouTube video in every quality"]
async fn live_youtube_qualities() {
    let tools = PathBuf::from(std::env::var("MULTRON_TOOLS_DIR").expect("MULTRON_TOOLS_DIR"));
    let out = PathBuf::from(std::env::var("MULTRON_TEST_DIR").expect("MULTRON_TEST_DIR"));
    let url = std::env::var("MULTRON_TEST_URL")
        .unwrap_or_else(|_| "https://www.youtube.com/watch?v=o6ALnu6XZEo".into());
    let qualities = std::env::var("MULTRON_QUALITIES")
        .unwrap_or_else(|_| "best,1080,720,480,audio-m4a,audio-mp3".into());
    for quality in qualities.split(',') {
        let dir = out.join(quality);
        std::fs::create_dir_all(&dir).unwrap();
        let job = MediaJob {
            exe: tools.join("yt-dlp").join(exe("yt-dlp")),
            url: url.clone(),
            dir: dir.clone(),
            quality: quality.into(),
            container: std::env::var("MULTRON_CONTAINER").unwrap_or_else(|_| "mp4".into()),
            playlist: false,
            fragments: 8,
            rate_limit: 0,
            ffmpeg: Some(tools.join("ffmpeg")),
            cookies_file: None,
            cookies_browser: String::new(),
            embed_metadata: true,
            embed_thumbnail: false,
            filename: None,
            copy: 0,
            js_runtime: Some(tools.join("deno").join(exe("deno"))),
            local_info: None,
            referer: None,
            user_agent: None,
        };
        let mut totals = MediaTotals::default();
        let mut exact = None;
        let mut seen_totals: Vec<u64> = Vec::new();
        let mut last_shown = 0u64;
        let mut backwards = 0;
        let mut first_total_at: Option<u64> = None;
        let mut file = None;
        let mut phases: Vec<String> = Vec::new();
        let started = std::time::Instant::now();
        let ok = run(job, CancellationToken::new(), |ev| match ev {
            MediaEvent::Plan(p) => totals.set_plan(p),
            MediaEvent::Size(n) => {
                exact = Some(n);
                totals.set_exact(n);
            }
            MediaEvent::Progress {
                downloaded,
                total,
                estimate,
                ..
            } => {
                let (shown, size) = totals.update(downloaded, total, estimate);
                if shown < last_shown {
                    backwards += 1;
                }
                last_shown = shown;
                if let Some(t) = size {
                    if first_total_at.is_none() {
                        first_total_at = Some(shown);
                    }
                    if seen_totals.last() != Some(&t) {
                        seen_totals.push(t);
                    }
                }
            }
            MediaEvent::File(f) => file = Some(f),
            MediaEvent::Phase(p) if phases.last() != Some(&p) => phases.push(p),
            _ => {}
        })
        .await
        .unwrap();
        let secs = started.elapsed().as_secs_f64();
        let file = file.expect("no file reported");
        let len = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
        println!(
            "{quality}: ok={ok} file={:?} {:.1} MB in {secs:.1}s, exact={exact:?}, totals shown={seen_totals:?}, first total after {:?} bytes, backwards={backwards}, steps={phases:?}",
            file.file_name().unwrap_or_default(),
            len as f64 / 1048576.0,
            first_total_at
        );
        assert!(ok && len > 0, "{quality} produced no file");
        assert_eq!(backwards, 0, "{quality} went backwards");
        assert!(
            seen_totals.len() <= 1,
            "{quality} total changed: {seen_totals:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads Deno from GitHub"]
async fn live_installs_deno() {
    let dir = PathBuf::from(std::env::var("MULTRON_TOOLS_DIR").expect("MULTRON_TOOLS_DIR"));
    let tools = Tools::new(dir, reqwest::Client::new());
    let version = tools
        .install_deno(|_| {}, &CancellationToken::new())
        .await
        .unwrap();
    println!("deno {version} at {:?}", tools.deno_location());
    assert!(tools.managed_deno().is_file());
    let status = tools.status().await;
    assert_eq!(status.deno_version.as_deref(), Some(version.as_str()));
}

#[cfg(all(target_os = "linux", not(feature = "distro")))]
#[tokio::test]
async fn a_lookup_works_when_the_browser_cookies_cannot_be_read() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("multron-lookup-{}", uuid::Uuid::new_v4()));
    let tools = Tools::new(dir.clone(), reqwest::Client::new());
    let exe = tools.ytdlp_path();
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(
        &exe,
        "#!/bin/sh\ncase \"$*\" in\n*private*--cookies*|*--cookies*private*) echo '{\"title\":\"signed in\"}' ;;\n*private*) echo 'ERROR: login required' >&2; exit 1 ;;\n*--cookies-from-browser*) echo 'ERROR: Could not copy cookie database' >&2; exit 1 ;;\n*broken*) echo 'ERROR: no video' >&2; exit 1 ;;\n*) echo '{\"title\":\"open\"}' ;;\nesac\n",
    )
    .unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    for (url, title) in [
        ("https://video.example/a", "open"),
        ("https://www.youtube.com/watch?v=open", "open"),
        ("https://video.example/private", "signed in"),
        ("https://www.youtube.com/watch?v=private", "signed in"),
    ] {
        assert_eq!(
            tools.probe(url, None, "brave").await.unwrap().title,
            title,
            "{url}"
        );
    }
    let e = tools
        .probe("https://video.example/broken", None, "brave")
        .await
        .unwrap_err();
    assert!(format!("{e:#}").contains("cookie database"), "{e:#}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(not(all(feature = "distro", target_os = "linux")))]
#[tokio::test]
async fn updating_ffmpeg_by_hand_never_pretends_that_it_worked() {
    let dir = std::env::temp_dir().join(format!("multron-renew-{}", uuid::Uuid::new_v4()));
    let offline = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all("http://127.0.0.1:1").unwrap())
        .build()
        .unwrap();
    let tools = Tools::new(dir.clone(), offline);
    std::fs::create_dir_all(tools.managed_ffmpeg().parent().unwrap()).unwrap();
    std::fs::write(tools.managed_ffmpeg(), b"old").unwrap();
    tools.write_ffmpeg_stamp("2026-12-01");
    let cancel = CancellationToken::new();
    assert_eq!(
        tools.working_ffmpeg().await,
        util::which("ffmpeg").and_then(|p| p.parent().map(Path::to_path_buf))
    );
    tools.install_ffmpeg(|_| {}, &cancel).await.unwrap_err();
    tools.renew_ffmpeg(|_| {}, &cancel).await.unwrap_err();
    assert_eq!(std::fs::read(tools.managed_ffmpeg()).unwrap(), b"old");
    assert_eq!(tools.read_ffmpeg_stamp().unwrap().0, "2026-12-01");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "downloads FFmpeg from GitHub"]
async fn live_installs_ffmpeg() {
    let dir = PathBuf::from(std::env::var("MULTRON_TOOLS_DIR").expect("MULTRON_TOOLS_DIR"));
    let tools = Tools::new(dir, reqwest::Client::new());
    tools
        .install_ffmpeg(|_| {}, &CancellationToken::new())
        .await
        .unwrap();
    assert!(tools.managed_ffmpeg().is_file());
    assert!(ffmpeg_version_of(&tools.managed_ffmpeg()).await.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn downloads_a_caught_stream_with_the_page_address() {
    let Some(tools) = test_ffmpeg() else {
        return;
    };
    let ytdlp = tools
        .parent()
        .map(|root| root.join("yt-dlp").join(exe("yt-dlp")))
        .filter(|p| p.is_file());
    let Some(ytdlp) = ytdlp else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("mdm-stream-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let served = dir.join("served");
    std::fs::create_dir_all(&served).unwrap();
    let ok = std::process::Command::new(tools.join(exe("ffmpeg")))
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
        ])
        .arg("testsrc=duration=3:size=160x120:rate=10")
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=3"])
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-f",
            "hls",
            "-hls_time",
            "1",
            "-hls_list_size",
            "0",
        ])
        .arg(served.join("live.m3u8"))
        .status()
        .unwrap()
        .success();
    assert!(ok, "could not make the test stream");
    const PAGE: &str = "http://site.example/watch/1";
    let files = served.clone();
    let app = axum::Router::new()
        .route(
            "/{file}",
            axum::routing::get(
                move |axum::extract::Path(file): axum::extract::Path<String>| {
                    let files = files.clone();
                    async move {
                        std::fs::read(files.join(file))
                            .map_err(|_| axum::http::StatusCode::NOT_FOUND)
                    }
                },
            ),
        )
        .layer(axum::middleware::from_fn(
            |req: axum::extract::Request, next: axum::middleware::Next| async move {
                let referer = req.headers().get("referer").and_then(|v| v.to_str().ok());
                let agent = req
                    .headers()
                    .get("user-agent")
                    .and_then(|v| v.to_str().ok());
                if referer != Some(PAGE) || agent != Some("Mozilla/5.0 test") {
                    return axum::response::IntoResponse::into_response(
                        axum::http::StatusCode::FORBIDDEN,
                    );
                }
                next.run(req).await
            },
        ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/live.m3u8", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let job = |out: &str, headers: bool| MediaJob {
        exe: ytdlp.clone(),
        url: url.clone(),
        dir: dir.join(out),
        quality: "best".into(),
        container: "mp4".into(),
        playlist: false,
        fragments: 4,
        rate_limit: 0,
        ffmpeg: Some(tools.clone()),
        cookies_file: None,
        cookies_browser: String::new(),
        embed_metadata: false,
        embed_thumbnail: false,
        filename: Some("stream".into()),
        copy: 0,
        js_runtime: None,
        local_info: None,
        referer: headers.then(|| PAGE.to_string()),
        user_agent: headers.then(|| "Mozilla/5.0 test".to_string()),
    };
    let refused = run(job("without", false), CancellationToken::new(), |_| {}).await;
    assert!(
        !matches!(refused, Ok(true)),
        "the stream should need the page address"
    );
    let mut saved = Vec::new();
    let done = run(job("with", true), CancellationToken::new(), |ev| {
        if let MediaEvent::File(p) = ev {
            saved.push(p);
        }
    })
    .await
    .unwrap();
    assert!(done);
    let file = dir.join("with").join("stream.mp4");
    assert!(
        file.is_file(),
        "no file in {:?}: {saved:?}",
        dir.join("with")
    );
    assert!(std::fs::metadata(&file).unwrap().len() > 10_000);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn joins_separate_picture_and_sound_into_one_file() {
    let Some(ffmpeg) = test_ffmpeg() else { return };
    let dir = std::env::temp_dir().join(format!("mdm-merge-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let make = |args: &[&str], out: &str| {
        let ok = std::process::Command::new(ffmpeg.join(exe("ffmpeg")))
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(args)
            .arg(dir.join(out))
            .status()
            .unwrap()
            .success();
        assert!(ok, "could not make {out}");
        std::fs::read(dir.join(out)).unwrap()
    };
    let video = make(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=160x120:rate=10",
            "-an",
            "-c:v",
            "mpeg4",
        ],
        "v.mp4",
    );
    let audio = make(
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-vn",
            "-c:a",
            "aac",
        ],
        "a.m4a",
    );
    let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let log = seen.clone();
    let app = axum::Router::new()
        .route(
            "/v.mp4",
            axum::routing::get(move || async move { video.clone() }),
        )
        .route(
            "/a.m4a",
            axum::routing::get(move || async move { audio.clone() }),
        )
        .layer(axum::middleware::from_fn(
            move |req: axum::extract::Request, next: axum::middleware::Next| {
                let log = log.clone();
                async move {
                    let referer = req
                        .headers()
                        .get("referer")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_string();
                    log.lock().unwrap().push(referer);
                    next.run(req).await
                }
            },
        ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let dest = dir.join("someone_story_1.mp4");
    let mut files = Vec::new();
    let done = merge(
        &ffmpeg,
        &format!("{base}/v.mp4"),
        &format!("{base}/a.m4a"),
        Some("https://www.instagram.com/stories/someone/1/"),
        Some("Mozilla/5.0 test"),
        &dest,
        CancellationToken::new(),
        |ev| {
            if let MediaEvent::File(p) = ev {
                files.push(p);
            }
        },
    )
    .await
    .unwrap();
    assert!(done);
    assert_eq!(files, vec![dest.clone()]);
    assert!(!dest.with_extension("part.mp4").exists());
    let probe = std::process::Command::new(ffmpeg.join(exe("ffprobe")))
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type",
            "-of",
            "csv=p=0",
        ])
        .arg(&dest)
        .output()
        .unwrap();
    let streams = String::from_utf8_lossy(&probe.stdout);
    assert!(
        streams.contains("video") && streams.contains("audio"),
        "{streams}"
    );
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .all(|r| r == "https://www.instagram.com/stories/someone/1/"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn decides_when_cookies_help() {
    assert!(is_youtube("https://www.youtube.com/watch?v=1"));
    assert!(is_youtube("https://youtu.be/1"));
    assert!(is_youtube("https://music.youtube.com/watch?v=1"));
    assert!(!is_youtube("https://notyoutube.com/watch?v=1"));
    assert!(cookies_rejected(
        "ERROR: [youtube] 0jZHOv2BxdU: The page needs to be reloaded."
    ));
    assert!(!cookies_rejected("ERROR: HTTP Error 404"));
    assert!(needs_sign_in(
        "ERROR: [youtube] x: Sign in to confirm your age."
    ));
    assert!(needs_sign_in("Sign in to confirm you’re not a bot"));
    assert!(needs_sign_in(
        "ERROR: Private video. Sign in if you have been granted access"
    ));
    assert!(!needs_sign_in(
        "ERROR: [youtube] x: The page needs to be reloaded."
    ));
}

#[test]
fn output_names_are_safe_file_names() {
    assert_eq!(
        output_name("That small heart attack."),
        "That small heart attack"
    );
    assert_eq!(output_name("a/b: c? 100%"), "a_b_ c_ 100%%");
    assert_eq!(output_name("   "), "");
}

#[test]
fn names_each_processing_step() {
    assert_eq!(post_phase("Merger started"), "merging");
    assert_eq!(post_phase("ExtractAudio processing"), "converting");
    assert_eq!(post_phase("FFmpegMetadata started"), "tagging");
    assert_eq!(post_phase("EmbedThumbnail started"), "thumbnail");
    assert_eq!(post_phase("MoveFiles started"), "finishing");
}

#[test]
fn works_out_the_size_of_every_quality() {
    let info = serde_json::json!({
        "duration": 100.0,
        "formats": [
            { "format_id": "140", "vcodec": "none", "acodec": "mp4a.40.2", "abr": 128, "filesize": 1000 },
            { "format_id": "251", "vcodec": "none", "acodec": "opus", "abr": 140, "filesize": 1100 },
            { "format_id": "137", "vcodec": "avc1.640028", "acodec": "none", "height": 1080, "fps": 30, "filesize": 30000 },
            { "format_id": "299", "vcodec": "avc1.64002a", "acodec": "none", "height": 1080, "fps": 60, "filesize": 50000 },
            { "format_id": "313", "vcodec": "vp9", "acodec": "none", "height": 2160, "fps": 30, "filesize_approx": 200000 },
            { "format_id": "136", "vcodec": "avc1.4d401f", "acodec": "none", "height": 720, "fps": 30, "filesize": 15000 }
        ]
    });
    let sizes = quality_sizes(&info);
    assert_eq!(
        sizes["best"],
        QualitySize {
            size: 201000,
            exact: false
        }
    );
    assert_eq!(sizes["4320"], sizes["best"]);
    assert_eq!(sizes[BEST_H264], sizes["1080"]);
    let told = parse_info(&info);
    assert_eq!((told.heights[0], told.h264_height), (2160, Some(1080)));
    assert_eq!(
        sizes["1080"],
        QualitySize {
            size: 51000,
            exact: true
        }
    );
    assert_eq!(
        sizes["720"],
        QualitySize {
            size: 16000,
            exact: true
        }
    );
    assert_eq!(
        sizes["144"],
        QualitySize {
            size: 16000,
            exact: true
        }
    );
    assert_eq!(
        sizes["audio-m4a"],
        QualitySize {
            size: 1000,
            exact: true
        }
    );
    assert_eq!(sizes["audio-opus"].size, 1100);
    assert_eq!(sizes["audio-mp3"].size, 3_062_500);
}

#[test]
fn leaves_no_size_empty_that_can_be_worked_out() {
    let look = |formats: Value| {
        quality_sizes(&serde_json::json!({ "duration": 100.0, "formats": formats }))
    };
    let plain = look(serde_json::json!([
        { "format_id": "0", "width": 640, "height": 360, "filesize": 5000 },
        { "format_id": "1", "width": 1280, "height": 720, "filesize": 9000 }
    ]));
    assert_eq!((plain["best"].size, plain["best"].exact), (9000, true));
    assert_eq!(plain["360"].size, 5000);
    let single = look(serde_json::json!([{ "format_id": "mp4", "filesize": 7000 }]));
    assert_eq!((single["best"].size, single["best"].exact), (7000, true));
    assert_eq!(single["1080"].size, 7000);
    let silent = look(serde_json::json!([
        { "format_id": "gif", "vcodec": "avc1", "acodec": "none", "height": 480, "filesize": 300 }
    ]));
    assert_eq!((silent["best"].size, silent["best"].exact), (300, true));
    let untold = look(serde_json::json!([
        { "format_id": "a", "vcodec": "none", "acodec": "mp4a.40.2" },
        { "format_id": "v", "vcodec": "avc1", "acodec": "none", "height": 480, "filesize": 300 }
    ]));
    assert_eq!(
        (untold["best"].size, untold["best"].exact),
        (1_600_300, false)
    );
    for id in ["m4a", "aac", "opus", "mp3", "vorbis", "wav", "flac", "alac"] {
        assert!(untold[&format!("audio-{id}")].size > 0, "{id}");
        assert!(!untold[&format!("audio-{id}")].exact, "{id}");
    }
    let picture = look(serde_json::json!([
        { "format_id": "sb0", "vcodec": "none", "acodec": "none", "height": 90, "filesize": 1 }
    ]));
    assert!(!picture.contains_key("best"));
    assert!(!picture.contains_key(BEST_H264));
    assert!(!plain.contains_key(BEST_H264));
}

#[test]
fn converts_audio_to_every_format() {
    for f in ["aac", "flac", "wav", "alac", "vorbis", "opus", "m4a"] {
        let args = format_args(&format!("audio-{f}"), true, "mp4");
        let at = args.iter().position(|a| a == "--audio-format").unwrap();
        assert_eq!(args[at + 1], f);
        assert!(args.contains(&"-x".to_string()));
    }
    assert_eq!(
        format_args("audio-wav", false, "mp4"),
        vec!["-f", "ba[ext=m4a]/ba/b"]
    );
    assert!(format_args("audio-alac", true, "mp4").contains(&"ExtractAudio:-c:a alac".to_string()));
}

#[test]
fn webm_keeps_to_formats_webm_can_hold() {
    let args = format_args("best", true, "webm");
    assert!(args.contains(&"res,fps,ext:webm:webm".to_string()));
    assert!(args
        .iter()
        .any(|a| a.contains("bv*[height>=2160][ext=webm][filesize>0]+ba[ext=webm][filesize>0]")));
    assert!(args.iter().any(|a| a.ends_with("bv*+ba/b")));
    assert!(
        format_args("best", true, "mov").contains(&"res,vcodec:h264,fps,acodec:aac".to_string())
    );
    assert!(format_args("best", true, "mov").contains(&"mov/mkv".to_string()));
}

#[test]
fn plays_everywhere_mp4_takes_only_h264_and_aac() {
    let args = format_args("best", true, "mp4-h264");
    let selector = &args[1];
    assert!(selector
        .starts_with("bv*[height>=6480][vcodec^=avc][filesize>0]+ba[acodec^=mp4a][filesize>0]"));
    assert!(selector.ends_with("bv*+ba/b"));
    let at = args
        .iter()
        .position(|a| a == "--merge-output-format")
        .unwrap();
    assert_eq!(args[at + 1], "mp4");
    assert!(format_args("1080", true, "mp4")
        .contains(&"res:1080,vcodec:h264,fps,acodec:aac".to_string()));
}

#[test]
fn a_picked_4k_is_not_turned_into_1080p() {
    for (quality, container, want) in [
        ("2160", "mp4-h264", "mp4"),
        ("1440p", "mp4-h264", "mp4"),
        ("1080", "mp4-h264", "mp4-h264"),
        ("best", "mp4-h264", "mp4-h264"),
        ("audio-mp3", "mp4-h264", "mp4-h264"),
        ("2160", "webm", "webm"),
    ] {
        assert_eq!(container_for(quality, container), want, "{quality}");
    }
    let args = format_args("2160", true, &container_for("2160", "mp4-h264"));
    assert!(!args[1].contains("avc"), "{}", args[1]);
    assert!(args.contains(&"res:2160,vcodec:h264,fps,acodec:aac".to_string()));
}

#[test]
fn reads_the_height_of_a_picture() {
    let line = |size: &str| {
        format!("  Stream #0:0[0x1](und): Video: vp9 (Profile 0) (vp09 / 0x39307076), yuv420p(tv, bt709), {size} [SAR 1:1 DAR 16:9], 60 fps\n")
    };
    assert_eq!(picture_height(&line("3840x2160")), Some(2160));
    assert_eq!(picture_height(&line("640x360,")), Some(360));
    assert_eq!(
        picture_height("  Stream #0:1: Audio: aac, 44100 Hz\n"),
        None
    );
}

#[tokio::test]
async fn a_checked_ffmpeg_is_not_started_again() {
    let dir = std::env::temp_dir().join(format!("multron-ran-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let tools = Tools::new(dir.clone(), reqwest::Client::new());
    let file = dir.join("ffmpeg");
    std::fs::write(&file, b"no program").unwrap();
    assert!(!tools.ffmpeg_runs(&file).await);
    assert!(!tools.ffmpeg_runs(&dir.join("missing")).await);
    let meta = std::fs::metadata(&file).unwrap();
    *tools.ffmpeg_ran.lock() = Some((file.clone(), meta.len(), meta.modified().ok()));
    assert!(tools.ffmpeg_runs(&file).await);
    std::fs::write(&file, b"another program").unwrap();
    assert!(!tools.ffmpeg_runs(&file).await);
    *tools.ffmpeg_ran.lock() = Some((file.clone(), meta.len(), meta.modified().ok()));
    tools.check_ffmpeg_again();
    assert!(tools.ffmpeg_ran.lock().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_slow_ffmpeg_does_not_count_as_broken() {
    let me = std::env::current_exe().unwrap();
    assert!(matches!(
        start_ffmpeg(&me, Duration::ZERO).await,
        Start::Slow
    ));
    assert!(matches!(
        start_ffmpeg(&me, Duration::from_secs(60)).await,
        Start::Broken
    ));
    assert!(matches!(
        start_ffmpeg(
            &me.with_file_name("missing-ffmpeg"),
            Duration::from_secs(60)
        )
        .await,
        Start::Broken
    ));
}

#[test]
fn waits_until_youtube_makes_the_formats_available() {
    let formats = vec![
        serde_json::json!({ "format_id": "134", "available_at": 1000 }),
        serde_json::json!({ "format_id": "140", "available_at": 1004 }),
    ];
    assert_eq!(
        available_in(&formats, 1001.0),
        Some(Duration::from_secs_f64(3.5))
    );
    assert_eq!(available_in(&formats, 1005.0), None);
    assert_eq!(available_in(&formats, 900.0), Some(Duration::from_secs(30)));
    assert_eq!(
        available_in(&[serde_json::json!({ "format_id": "18" })], 1.0),
        None
    );
}

#[test]
fn webm_falls_back_when_the_streams_do_not_fit() {
    let args = format_args("720", true, "webm");
    let at = args
        .iter()
        .position(|a| a == "--merge-output-format")
        .unwrap();
    assert_eq!(args[at + 1], "webm/mp4/mkv");
    assert_eq!(merge_format("MOV"), "mov/mkv");
    assert_eq!(merge_format("mkv"), "mkv");
    assert_eq!(merge_format("mp4-h264"), "mp4");
}

#[test]
fn opus_stays_audio_without_ffmpeg() {
    assert_eq!(
        format_args("audio-opus", false, "mp4"),
        vec!["-f", "ba[ext=m4a]/ba/b"]
    );
    assert!(format_args("audio-opus", true, "mp4").contains(&"opus".to_string()));
}

#[test]
fn picks_the_highest_resolution_before_a_known_size() {
    let best = video_selector(None, "mp4");
    assert!(best.starts_with("bv*[height>=6480][filesize>0]+ba[filesize>0]/bv*[height>=6480]+ba/"));
    let p4320 = best.find("[height>=4320]").unwrap();
    let p1080 = best.find("[height>=1080]").unwrap();
    assert!(p4320 < p1080);
    let capped = video_selector(Some(2160), "mp4");
    assert!(!capped.contains("height>=4320"));
    assert!(capped.starts_with("bv*[height>=2160][height<=?2160][filesize>0]"));
    assert!(capped.ends_with("bv*+ba/b"));
}

#[test]
fn recognizes_host_waits_and_expired_links() {
    assert_eq!(
        classify_failure("server answered HTTP 429 Too Many Requests; the site asks to wait 45 s"),
        Failure::Wait(45)
    );
    assert_eq!(
        classify_failure("server answered HTTP 403 Forbidden"),
        Failure::Expired
    );
    assert_eq!(classify_failure("HTTP 410 Gone"), Failure::Expired);
    assert_eq!(
        classify_failure("ERROR: HTTP Error 403: Forbidden"),
        Failure::Network
    );
    assert_eq!(classify_failure("something else"), Failure::Other);
}

#[test]
fn progress_lines() {
    match parse_progress("[MDM] 1024 NA 4096.0 512.5 3 2 10") {
        Some(MediaEvent::Progress {
            downloaded,
            total,
            estimate,
            speed,
            eta,
            index,
            count,
        }) => {
            assert_eq!(downloaded, 1024);
            assert_eq!(total, None);
            assert_eq!(estimate, Some(4096));
            assert_eq!(speed, Some(512));
            assert_eq!(eta, Some(3));
            assert_eq!(index, Some(2));
            assert_eq!(count, Some(10));
        }
        other => panic!("unexpected {other:?}"),
    }
    assert!(parse_progress("[download] 10%").is_none());
}

#[test]
fn formats() {
    let a = format_args("1080", true, "mkv");
    assert!(a.contains(&"res:1080,fps,ext:mp4:m4a".to_string()));
    let b = format_args("720", false, "mp4");
    assert_eq!(b, vec!["-f", "b[height<=720]/b"]);
}
