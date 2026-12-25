use super::*;

#[test]
fn the_server_of_a_download_is_described() {
    let d = serde_json::json!({ "serverIp": "203.0.113.9", "serverCountry": "DE", "serverMs": 42 });
    assert_eq!(server_text(&d), "203.0.113.9, DE, 42 ms");
    let d = serde_json::json!({ "serverIp": null, "serverCountry": null, "serverMs": null });
    assert_eq!(server_text(&d), "");
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

#[test]
fn recognises_commands_but_not_links_or_gui_flags() {
    assert!(is_invocation(&s(&["app", "list"])));
    assert!(is_invocation(&s(&["app", "add", "https://x.test/a"])));
    assert!(is_invocation(&s(&["app", "--help"])));
    assert!(is_invocation(&s(&["app", "--version"])));
    assert!(is_invocation(&s(&["app", "--no-start", "status"])));
    assert!(is_invocation(&s(&["app", "status", "--no-start"])));
    assert!(!is_invocation(&s(&["app", "--no-start"])));
    assert!(!is_invocation(&s(&["app"])));
    assert!(!is_invocation(&s(&["app", "--minimized"])));
    assert!(!is_invocation(&s(&["app", "--setup-extensions"])));
    assert!(!is_invocation(&s(&["app", "https://x.test/list"])));
    assert!(!is_invocation(&s(&["app", "magnet:?xt=urn:btih:abc"])));
    assert!(!is_invocation(&s(&["app", "C:\\files\\list.torrent"])));
}

#[test]
fn parses_flags_values_and_positionals() {
    let p = parse(
        &s(&[
            "a",
            "--folder",
            "D",
            "--paused",
            "b",
            "--name=x y",
            "--",
            "--c",
        ]),
        &["paused"],
        &["folder", "name"],
    )
    .unwrap();
    assert_eq!(p.positional, s(&["a", "b", "--c"]));
    assert!(p.flag("paused"));
    assert_eq!(p.value("folder"), Some("D"));
    assert_eq!(p.value("name"), Some("x y"));
    assert_eq!(
        parse(&s(&["--folder"]), &[], &["folder"]),
        Err(CliError::Usage("--folder needs a value".into()))
    );
    assert!(matches!(
        parse(&s(&["--bogus"]), &[], &[]),
        Err(CliError::Usage(_))
    ));
    assert!(matches!(
        parse(&s(&["--paused=yes"]), &["paused"], &[]),
        Err(CliError::Usage(_))
    ));
}

#[test]
fn reads_only_complete_state_files() {
    let token = "a".repeat(64);
    assert_eq!(
        parse_state(&format!(r#"{{"port":6123,"token":"{token}","pid":1}}"#)),
        Some(Connection {
            port: 6123,
            token: token.clone()
        })
    );
    assert_eq!(
        parse_state(&format!(r#"{{"port":0,"token":"{token}"}}"#)),
        None
    );
    assert_eq!(parse_state(r#"{"port":6123,"token":"short"}"#), None);
    assert_eq!(
        parse_state(&format!(r#"{{"port":70000,"token":"{token}"}}"#)),
        None
    );
    assert_eq!(parse_state("not json"), None);
}

#[test]
fn parses_plain_and_chunked_answers() {
    let plain = b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 11\r\n\r\n{\"ok\":true}";
    assert_eq!(parse_response(plain), Some((200, json!({ "ok": true }))));
    let chunked = b"HTTP/1.1 403 Forbidden\r\nTransfer-Encoding: chunked\r\n\r\n5\r\n{\"err\r\n9\r\nor\":\"no\"}\r\n0\r\n\r\n";
    assert_eq!(
        parse_response(chunked),
        Some((403, json!({ "error": "no" })))
    );
    assert_eq!(
        parse_response(b"HTTP/1.1 204 No Content\r\n\r\n"),
        Some((204, Value::Null))
    );
    assert_eq!(parse_response(b"garbage"), None);
    assert_eq!(decode_chunked(b"5\r\nab"), None);
}

#[test]
fn resolves_unique_id_prefixes() {
    let all = vec![
        json!({ "id": "3f2a9c1e-0000-4000-8000-000000000001" }),
        json!({ "id": "3f2b0000-0000-4000-8000-000000000002" }),
        json!({ "id": "a0000000-0000-4000-8000-000000000003" }),
    ];
    assert_eq!(
        resolve(&all, "3F2A").unwrap(),
        "3f2a9c1e-0000-4000-8000-000000000001"
    );
    assert_eq!(
        resolve(&all, "a").unwrap(),
        "a0000000-0000-4000-8000-000000000003"
    );
    assert!(matches!(resolve(&all, "3f2"), Err(CliError::Failed(_))));
    assert!(matches!(resolve(&all, "ff"), Err(CliError::Failed(_))));
    assert!(matches!(resolve(&all, " "), Err(CliError::Usage(_))));
}

#[test]
fn formats_sizes_durations_and_progress() {
    assert_eq!(size(512.0), "512 B");
    assert_eq!(size(1536.0), "1.5 KB");
    assert_eq!(size(1288490188.8), "1.2 GB");
    assert_eq!(duration(42), "42s");
    assert_eq!(duration(125), "2m 05s");
    assert_eq!(duration(3725), "1h 02m");
    assert_eq!(
        progress(&json!({ "downloaded": 50, "total": 200 })),
        " 25% of 200 B"
    );
    assert_eq!(progress(&json!({ "downloaded": 2048 })), "2.0 KB");
    assert_eq!(progress(&json!({ "downloaded": 0 })), "-");
    assert_eq!(
        progress(&json!({ "downloaded": 999, "total": 1000 })),
        " 99% of 1000 B"
    );
}

#[test]
fn parses_speed_limits() {
    assert_eq!(parse_limit("off"), Some(0));
    assert_eq!(parse_limit("0"), Some(0));
    assert_eq!(parse_limit("500"), Some(500));
    assert_eq!(parse_limit("500K"), Some(500));
    assert_eq!(parse_limit("2M"), Some(2048));
    assert_eq!(parse_limit("1.5MB/s"), Some(1536));
    assert_eq!(parse_limit("1g"), Some(1024 * 1024));
    assert_eq!(parse_limit("fast"), None);
    assert_eq!(parse_limit("-3"), None);
}

#[test]
fn sorts_arguments_into_links_magnets_and_torrent_files() {
    assert_eq!(link_kind("https://example.org/f.zip"), Some("link"));
    assert_eq!(link_kind("HTTP://example.org"), Some("link"));
    assert_eq!(link_kind("magnet:?xt=urn:btih:abc"), Some("magnet"));
    assert_eq!(link_kind("Ubuntu.TORRENT"), Some("torrent"));
    assert_eq!(link_kind("https://"), None);
    assert_eq!(link_kind("ftp://example.org/f"), None);
    assert_eq!(link_kind("notes.txt"), None);
}

#[test]
fn lists_downloads_in_columns() {
    let table = list_table(&[json!({
        "id": "3f2a9c1e-0000-4000-8000-000000000001",
        "status": "active",
        "downloaded": 512,
        "total": 1024,
        "speed": 2048,
        "name": "file.zip"
    })]);
    let lines: Vec<&str> = table.lines().collect();
    assert!(lines[0].starts_with("ID        STATUS"));
    assert!(lines[1].starts_with("3f2a9c1e  active"));
    assert!(lines[1].contains(" 50% of 1.0 KB"));
    assert!(lines[1].contains("2.0 KB/s"));
    assert!(lines[1].ends_with("file.zip"));
}

#[test]
fn finds_the_data_folder_like_the_app() {
    let dir = data_dir().expect("a data folder");
    assert!(dir.ends_with(APP_ID) || dir.ends_with("data"));
    assert_eq!(state_path().unwrap(), dir.join(STATE_FILE));
}

#[test]
fn knows_the_app_version() {
    let v = app_version();
    assert_eq!(v.split('.').count(), 3, "{v}");
    assert!(help_text("multron").contains(&v));
}

#[test]
fn help_lists_every_command() {
    let help = help_text("multron");
    for c in COMMANDS {
        assert!(help.contains(&format!("  {c}")), "{c} missing from help");
    }
    assert!(help.contains("multron <link> without a command"));
    assert!(!help_text("multron-download-manager").contains("without a command"));
}
