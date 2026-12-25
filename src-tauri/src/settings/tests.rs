use super::*;

#[test]
fn the_page_address_is_sent_as_chosen() {
    let page = "https://a.org/private/page?user=5";
    let mut s = Settings::default();
    assert_eq!(s.referrer_to_send(page).as_deref(), Some(page));
    s.privacy_referrer_site_only = true;
    assert_eq!(s.referrer_to_send(page).as_deref(), Some("https://a.org/"));
    assert_eq!(s.referrer_to_send("about:blank"), None);
    s.privacy_no_referrer = true;
    assert_eq!(s.referrer_to_send(page), None);
}

#[test]
fn banned_peers_keep_only_their_address_once() {
    assert_eq!(
        ban_ip("203.0.113.5:6881").unwrap().to_string(),
        "203.0.113.5"
    );
    assert_eq!(
        ban_ip("[2001:db8::1]:51413").unwrap().to_string(),
        "2001:db8::1"
    );
    assert_eq!(ban_ip(" 2001:db8::2 ").unwrap().to_string(), "2001:db8::2");
    assert!(ban_ip("not an address").is_none());
    assert!(ban_ip("").is_none());
    let s = Settings {
        torrent_banned_peers: vec![
            "203.0.113.5:6881".into(),
            "203.0.113.5".into(),
            "junk".into(),
            "[2001:db8::1]:1".into(),
        ],
        ..Default::default()
    }
    .normalized();
    assert_eq!(s.torrent_banned_peers, vec!["203.0.113.5", "2001:db8::1"]);
}

#[test]
fn keeps_the_away_time_in_range() {
    let s = Settings {
        away_minutes: 0,
        ..Default::default()
    }
    .normalized();
    assert_eq!(s.away_minutes, 1);
    assert!(!s.full_speed_when_away);
    let s = Settings {
        away_minutes: 9999,
        ..Default::default()
    }
    .normalized();
    assert_eq!(s.away_minutes, 240);
}

#[test]
fn keeps_the_big_file_size_in_range() {
    let s = Settings {
        fast_start_min_mb: 0,
        ..Default::default()
    }
    .normalized();
    assert_eq!(s.fast_start_min_mb, 1);
    assert_eq!(Settings::default().fast_start_min_mb, 32);
}

#[test]
fn keeps_only_a_valid_bind_address() {
    let mut s = Settings {
        bind_address: " 192.168.1.20 ".into(),
        ..Default::default()
    }
    .normalized();
    assert_eq!(s.bind_address, "192.168.1.20");
    assert_eq!(s.bind_ip(), Some("192.168.1.20".parse().unwrap()));
    s.bind_address = "vpn0".into();
    let s = s.normalized();
    assert_eq!(s.bind_address, "");
    assert_eq!(s.bind_ip(), None);
}

#[test]
fn server_exceptions_set_the_connections_of_their_server() {
    let mut s = Settings::default();
    let e = |host: &str, connections, enabled| ServerException {
        host: host.into(),
        connections,
        enabled,
    };
    s.server_exceptions = vec![
        e("https://Example.com/", 300, true),
        e("mirror.example.com", 4, true),
        e("off.org", 50, false),
        e("example.com", 2, true),
        e(" ", 9, true),
    ];
    let s = s.normalized();
    assert_eq!(s.server_exceptions.len(), 3);
    assert_eq!(s.server_exceptions[0].host, "example.com");
    assert_eq!(s.server_exceptions[0].connections, MAX_THREADS);
    assert_eq!(
        s.server_connections("https://dl.example.com/a.iso"),
        Some(100)
    );
    assert_eq!(
        s.server_connections("https://mirror.example.com/a.iso"),
        Some(4)
    );
    assert_eq!(s.server_connections("https://off.org/a.iso"), None);
    assert_eq!(s.server_connections("https://notexample.com/a.iso"), None);
}

#[test]
fn matches_site_logins_by_host() {
    let l = SiteLogin {
        host: clean_host("https://www.Files.example/dir?x=1"),
        ..Default::default()
    };
    assert_eq!(l.host, "files.example");
    assert!(l.matches("files.example"));
    assert!(l.matches("cdn.files.example"));
    assert!(!l.matches("evilfiles.example"));
    let strict = SiteLogin {
        subdomains: false,
        ..l.clone()
    };
    assert!(!strict.matches("cdn.files.example"));
    let off = SiteLogin {
        enabled: false,
        ..l
    };
    assert!(!off.matches("files.example"));
}

#[test]
fn never_writes_the_virustotal_key_in_plain_text_on_windows() {
    let dir = std::env::temp_dir().join(format!("mdm-settings-{}", std::process::id()));
    let file = dir.join("settings.json");
    let s = Settings {
        virustotal_key: "secret-key-42".into(),
        ..Settings::default()
    };
    s.save(&file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    if cfg!(windows) {
        assert!(!text.contains("secret-key-42"));
    }
    assert_eq!(Settings::load(&file).virustotal_key, "secret-key-42");
    assert!(Settings::load(&file).virustotal_key_protected.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn raises_the_old_default_peer_limit_once() {
    let old = Settings {
        settings_version: 1,
        torrent_peer_limit: 200,
        ..Default::default()
    };
    assert_eq!(old.normalized().torrent_peer_limit, DEFAULT_PEER_LIMIT);
    let chosen = Settings {
        settings_version: 1,
        torrent_peer_limit: 80,
        ..Default::default()
    };
    assert_eq!(chosen.normalized().torrent_peer_limit, 80);
    let current = Settings {
        settings_version: SETTINGS_VERSION,
        torrent_peer_limit: 200,
        ..Default::default()
    };
    assert_eq!(current.normalized().torrent_peer_limit, 200);
    let quiet = Settings {
        settings_version: 1,
        notifications: false,
        ..Default::default()
    };
    assert!(quiet.normalized().notifications);
    let chosen_quiet = Settings {
        settings_version: SETTINGS_VERSION,
        notifications: false,
        ..Default::default()
    };
    assert!(!chosen_quiet.normalized().notifications);
    assert!(Settings::default().notifications);
}

#[test]
fn asks_again_for_a_changed_cloud_agreement() {
    let dir = std::env::temp_dir().join(format!("mdm-agreement-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("settings.json");
    let mut old: serde_json::Value = serde_json::to_value(Settings::default()).unwrap();
    old["cloudScanAccepted"] = true.into();
    old.as_object_mut().unwrap().remove("cloudAgreement");
    std::fs::write(&file, old.to_string()).unwrap();
    let loaded = Settings::load(&file);
    assert!(!loaded.cloud_scan_accepted);
    assert!(loaded.cloud_send_threat_urls);
    let accepted = Settings {
        cloud_scan_accepted: true,
        ..loaded
    }
    .normalized();
    assert_eq!(accepted.cloud_agreement, crate::cloudscan::AGREEMENT);
    accepted.save(&file).unwrap();
    assert!(Settings::load(&file).cloud_scan_accepted);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scans_downloads_in_the_cloud_by_default() {
    let fresh = Settings::default();
    assert!(fresh.cloud_scan && !fresh.cloud_scan_accepted);
    assert!(fresh.cloud_compress_uploads && fresh.cloud_fingerprint_cache);
    let old = Settings {
        settings_version: 3,
        cloud_scan: false,
        ..Default::default()
    };
    assert!(old.normalized().cloud_scan);
    let chosen = Settings {
        settings_version: SETTINGS_VERSION,
        cloud_scan: false,
        cloud_connections: 40,
        ..Default::default()
    };
    let chosen = chosen.normalized();
    assert!(!chosen.cloud_scan);
    assert_eq!(
        chosen.cloud_connections,
        crate::cloudscan::MAX_CONNECTIONS as u32
    );
}

#[test]
fn accepts_a_custom_accent_color() {
    let custom = Settings {
        accent_color: "custom".into(),
        accent_custom: "#FF8800".into(),
        ..Default::default()
    }
    .normalized();
    assert_eq!(custom.accent_color, "custom");
    assert_eq!(custom.accent_custom, "#ff8800");
    let broken = Settings {
        accent_custom: "orange".into(),
        ..Default::default()
    }
    .normalized();
    assert_eq!(broken.accent_custom, "#2f8cf0");
    assert!(Settings::default().glass_effect);
    assert!(Settings::default().rounded_corners);
}

#[test]
fn keeps_english_folder_names_for_existing_installs() {
    let old = Settings {
        settings_version: 5,
        category_folder_language: String::new(),
        ..Default::default()
    };
    assert_eq!(old.normalized().category_folder_language, "en");
    assert_eq!(
        Settings::default().normalized().category_folder_language,
        ""
    );
    let messy = Settings {
        custom_categories: vec![
            CustomCategory {
                name: " E-books ".into(),
                extensions: vec![".EPUB".into(), " mobi".into(), "".into()],
                folder: " /books ".into(),
                icon: "book; rm".into(),
                share: None,
            },
            CustomCategory {
                name: "  ".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    }
    .normalized();
    assert_eq!(messy.custom_categories.len(), 1);
    assert_eq!(messy.custom_categories[0].icon, "");
    assert_eq!(messy.custom_categories[0].name, "E-books");
    assert_eq!(messy.custom_categories[0].extensions, vec!["epub", "mobi"]);
    assert_eq!(messy.custom_categories[0].folder, "/books");
}

#[test]
fn saves_videos_that_play_everywhere_by_default() {
    assert_eq!(Settings::default().media_container, "mp4-h264");
    let old = Settings {
        settings_version: 4,
        media_container: "mp4".into(),
        ..Default::default()
    };
    assert_eq!(old.normalized().media_container, "mp4-h264");
    let chosen = Settings {
        settings_version: 4,
        media_container: "mkv".into(),
        ..Default::default()
    };
    assert_eq!(chosen.normalized().media_container, "mkv");
    let later = Settings {
        settings_version: SETTINGS_VERSION,
        media_container: "mp4".into(),
        ..Default::default()
    };
    assert_eq!(later.normalized().media_container, "mp4");
}

#[test]
fn shows_the_fullscreen_video_button_by_default() {
    assert!(Settings::default().fullscreen_video_button);
    let old: Settings = serde_json::from_str("{}").unwrap();
    assert!(old.fullscreen_video_button);
}

#[test]
#[ignore = "reads a copied data folder"]
fn live_loads_an_existing_data_folder() {
    let dir =
        std::path::PathBuf::from(std::env::var("MULTRON_TEST_DIR").expect("MULTRON_TEST_DIR"));
    let raw = std::fs::read(dir.join("settings.json")).unwrap();
    let parsed: Settings = serde_json::from_slice(&raw).expect("settings.json is readable");
    let before = parsed.settings_version;
    let s = parsed.normalized();
    assert_eq!(s.settings_version, SETTINGS_VERSION);
    let again: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(again.normalized().settings_version, SETTINGS_VERSION);
    let list: Vec<crate::model::DownloadRecord> =
        serde_json::from_slice(&std::fs::read(dir.join("downloads.json")).unwrap())
            .expect("downloads.json is readable");
    let back: Vec<crate::model::DownloadRecord> =
        serde_json::from_str(&serde_json::to_string(&list).unwrap()).unwrap();
    assert_eq!(back.len(), list.len());
    println!(
        "settings v{before} -> v{}, language {}, theme {}, download dir set: {}, {} downloads read and written back",
        s.settings_version,
        s.language,
        s.theme,
        !s.download_dir.is_empty(),
        list.len()
    );
}

#[test]
fn brightness_defaults_to_zero_and_stays_in_range() {
    let s = Settings::default();
    assert_eq!((s.light_brightness, s.dark_brightness), (0, 0));
    let wild = Settings {
        light_brightness: -90,
        dark_brightness: 75,
        ..Settings::default()
    }
    .normalized();
    assert_eq!((wild.light_brightness, wild.dark_brightness), (-30, 30));
}

#[test]
fn looping_effects_are_off_by_default() {
    let quiet: Vec<String> = QUIET_EFFECTS.iter().map(|e| e.to_string()).collect();
    assert_eq!(Settings::default().effects_off, quiet);
    let old = Settings {
        settings_version: 7,
        effects_off: vec!["cards".into()],
        ..Settings::default()
    }
    .normalized();
    assert!(old.effects_off.contains(&"cards".to_string()));
    assert!(quiet.iter().all(|e| old.effects_off.contains(e)));
    let chosen = Settings {
        effects_off: Vec::new(),
        ..Settings::default()
    }
    .normalized();
    assert!(chosen.effects_off.is_empty());
}

#[test]
fn remembered_folder_is_kept_only_while_the_option_is_on() {
    let on = Settings {
        remember_dir: true,
        remembered_dir: "  D:\\Videos  ".into(),
        ..Settings::default()
    }
    .normalized();
    assert!(on.remember_dir);
    assert_eq!(on.remembered_dir, "D:\\Videos");
    let off = Settings {
        remember_dir: false,
        remembered_dir: "D:\\Videos".into(),
        remembered_torrent_dir: "E:\\Torrents".into(),
        ..Settings::default()
    }
    .normalized();
    assert!(!off.remember_dir && off.remembered_dir.is_empty());
    assert!(off.remembered_torrent_dir.is_empty());
    let both = Settings {
        remember_dir: true,
        remembered_dir: "D:\\Videos".into(),
        remembered_torrent_dir: " E:\\Torrents ".into(),
        ..Settings::default()
    }
    .normalized();
    assert_eq!(both.remembered_dir, "D:\\Videos");
    assert_eq!(both.remembered_torrent_dir, "E:\\Torrents");
    let empty = Settings {
        remember_dir: true,
        remembered_dir: " ".into(),
        ..Settings::default()
    }
    .normalized();
    assert!(empty.remember_dir && empty.remembered_dir.is_empty());
}

#[test]
fn background_blur_keeps_the_old_look() {
    let s = Settings::default();
    assert!(s.background_blur_on && s.background_blur == 14);
    let blur = |b: u8| {
        Settings {
            settings_version: 8,
            background_blur: b,
            background_blur_on: false,
            ..Settings::default()
        }
        .normalized()
    };
    assert_eq!(blur(0).background_blur, 14);
    assert_eq!(blur(10).background_blur, 17);
    assert_eq!(blur(30).background_blur, 30);
    assert!(blur(0).background_blur_on);
    let chosen = Settings {
        background_blur: 0,
        background_blur_on: false,
        ..Settings::default()
    }
    .normalized();
    assert!(!chosen.background_blur_on && chosen.background_blur == 14);
}

#[test]
fn browser_windows_and_security_defaults() {
    let s = Settings::default();
    assert!(s.confirm_browser_downloads && s.progress_window && s.site_options);
    assert!(!s.block_insecure_programs && !s.block_private_links && !s.ask_before_opening_files);
    let old = Settings {
        settings_version: 6,
        confirm_browser_downloads: false,
        progress_window: false,
        ..Settings::default()
    }
    .normalized();
    assert!(old.confirm_browser_downloads && old.progress_window);
}

#[test]
fn asks_before_starting_programs_by_default() {
    assert!(Settings::default().ask_before_starting_programs);
    let old = Settings {
        settings_version: 2,
        ask_before_starting_programs: false,
        ..Default::default()
    };
    assert!(old.normalized().ask_before_starting_programs);
    let chosen = Settings {
        settings_version: SETTINGS_VERSION,
        ask_before_starting_programs: false,
        ..Default::default()
    };
    assert!(!chosen.normalized().ask_before_starting_programs);
}

fn keys(v: &serde_json::Value, prefix: &str, out: &mut Vec<String>) {
    if let serde_json::Value::Object(map) = v {
        for (k, child) in map {
            let path = format!("{prefix}{k}");
            out.push(path.clone());
            keys(child, &format!("{path}."), out);
        }
    }
}

#[test]
fn new_torrent_settings_stay_in_their_limits() {
    let mut wild = Settings {
        torrent_tcp: false,
        torrent_utp: false,
        torrent_dials_per_second: 0,
        torrent_dscp: 200,
        torrent_request_window: 1_000_000,
        torrent_max_checking: 0,
        torrent_slow_secs: 0,
        torrent_i2p_variance_in: -100,
        torrent_i2p_variance_out: 100,
        torrent_announce_ip: "not an address".into(),
        torrent_tracker_url: "file:///etc/passwd".into(),
        ..Settings::default()
    };
    wild = wild.normalized();
    assert!(wild.torrent_tcp);
    assert_eq!(
        (
            wild.torrent_dials_per_second,
            wild.torrent_dscp,
            wild.torrent_request_window,
            wild.torrent_max_checking,
            wild.torrent_slow_secs,
            wild.torrent_i2p_variance_in,
            wild.torrent_i2p_variance_out
        ),
        (1, 63, 2000, 1, 10, -7, 7)
    );
    assert_eq!(wild.torrent_announce_ip, "");
    assert_eq!(wild.torrent_tracker_url, "");
    let mut fine = Settings {
        torrent_tcp: false,
        torrent_utp: true,
        torrent_announce_ip: "2001:db8::1".into(),
        torrent_tracker_url: "https://example.org/trackers.txt".into(),
        ..Settings::default()
    };
    fine = fine.normalized();
    assert!(!fine.torrent_tcp);
    assert_eq!(fine.torrent_announce_ip, "2001:db8::1");
    assert_eq!(fine.torrent_tracker_url, "https://example.org/trackers.txt");
}

#[test]
fn the_ui_smoke_test_settings_match_the_defaults() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/ui-smoke-settings.json");
    let defaults = serde_json::to_value(Settings::default()).unwrap();
    if std::env::var_os("MULTRON_WRITE_FIXTURES").is_some() {
        std::fs::write(
            &path,
            serde_json::to_string_pretty(&defaults).unwrap() + "\n",
        )
        .unwrap();
    }
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let (mut want, mut have) = (Vec::new(), Vec::new());
    keys(&defaults, "", &mut want);
    keys(&saved, "", &mut have);
    want.sort();
    have.sort();
    assert_eq!(
        want, have,
        "scripts/ui-smoke-settings.json is out of date; run MULTRON_WRITE_FIXTURES=1 cargo test the_ui_smoke_test_settings"
    );
}

#[test]
fn own_shortcuts_are_kept_and_junk_is_not() {
    let mut s = Settings::default();
    assert!(s.shortcut_keys.is_empty());
    for (id, keys) in [
        ("new", "Ctrl+B"),
        ("quit", ""),
        ("no spaces", "Ctrl+C"),
        ("line", "Ctrl+\n"),
        ("long", "x".repeat(41).as_str()),
    ] {
        s.shortcut_keys.insert(id.into(), keys.into());
    }
    let s = s.normalized();
    assert_eq!(
        s.shortcut_keys.keys().cloned().collect::<Vec<_>>(),
        ["new", "quit"]
    );
    let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(back.shortcut_keys, s.shortcut_keys);
    let mut many = Settings::default();
    for n in 0..500 {
        many.shortcut_keys.insert(format!("a{n}"), "Ctrl+B".into());
    }
    assert_eq!(many.normalized().shortcut_keys.len(), 100);
}
