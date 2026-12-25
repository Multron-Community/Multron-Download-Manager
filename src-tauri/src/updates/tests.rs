use super::*;

#[tokio::test]
async fn falls_back_to_the_release_page_when_the_api_refuses() {
    use axum::{http::StatusCode, response::Redirect, routing::get};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = axum::Router::new()
        .route(
            "/api/latest",
            get(|| async { (StatusCode::FORBIDDEN, "API rate limit exceeded") }),
        )
        .route(
            "/repo/releases/latest",
            get(|| async { Redirect::temporary("/repo/releases/tag/v9.9.9") }),
        )
        .route("/repo/releases/tag/v9.9.9", get(|| async { "release page" }))
        .route(
            "/repo/releases/download/v9.9.9/update.json",
            get(|| async {
                r#"{"name":"multron-download-manager","version":"9.9.9","files":{"Multron-Download-Manager-9.9.9-x64-Setup.exe":"aa","Multron.Download.Manager_9.9.9_amd64.deb":"bb"}}"#
            }),
        )
        .route(
            "/repo/raw/v9.9.9/release-notes/v9.9.9.md",
            get(|| async { "## Multron Download Manager v9.9.9" }),
        );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::new();
    let api = format!("{base}/api/latest");
    let web = format!("{base}/repo");

    let only_api = check_app_from(&client, &api, None, "1.0.0", &Choice::default()).await;
    assert!(only_api.error.as_deref().is_some_and(|e| e.contains("403")));

    let info = check_app_from(&client, &api, Some(&web), "1.0.0", &Choice::default()).await;
    assert_eq!(info.error, None);
    assert!(info.has_update);
    assert_eq!(info.latest.as_deref(), Some("9.9.9"));
    assert_eq!(info.url, format!("{web}/releases/tag/v9.9.9"));
    assert_eq!(
        info.notes.as_deref(),
        Some("## Multron Download Manager v9.9.9")
    );
    assert_eq!(
        info.manifest_url,
        Some(format!("{web}/releases/download/v9.9.9/update.json"))
    );
    assert_eq!(
        info.signature_url,
        Some(format!("{web}/releases/download/v9.9.9/update.json.sig"))
    );
    if let Some(asset) = &info.asset {
        assert!(asset
            .browser_download_url
            .starts_with(&format!("{web}/releases/download/v9.9.9/")));
    }

    let same = check_app_from(&client, &api, Some(&web), "9.9.9", &Choice::default()).await;
    assert!(same.error.is_none() && !same.has_update);

    let lost = check_app_from(
        &client,
        &api,
        Some(&format!("{base}/missing")),
        "1.0.0",
        &Choice::default(),
    )
    .await;
    assert!(lost.error.as_deref().is_some_and(|e| e.contains("403")));
}

#[tokio::test]
#[ignore]
async fn live_reads_the_latest_release_from_the_release_page() {
    let client = reqwest::Client::builder()
        .user_agent(crate::settings::DEFAULT_USER_AGENT)
        .build()
        .unwrap();
    let web = format!("https://github.com/{REPO}");
    let info = check_app_web(&client, &web, "0.0.1", &Choice::default())
        .await
        .unwrap();
    println!("{:?} {:?} {:?}", info.latest, info.manifest_url, info.asset);
    assert!(info.has_update);
    let latest = info.latest.clone().unwrap();
    assert!(parse_version(&latest).is_some(), "{latest}");
    assert!(info
        .notes
        .as_deref()
        .is_some_and(|n| n.contains(&format!("v{latest}"))));
    let manifest = info.manifest_url.clone().unwrap();
    let signature = info.signature_url.clone().unwrap();
    for url in [&manifest, &signature] {
        client
            .get(url)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .unwrap_or_else(|e| panic!("{url}: {e}"));
    }
    if let Some(asset) = &info.asset {
        let resp = client
            .head(&asset.browser_download_url)
            .send()
            .await
            .and_then(|r| r.error_for_status());
        assert!(resp.is_ok(), "{}: {resp:?}", asset.browser_download_url);
    }
}

fn release(tag: &str, day: u32) -> Release {
    Release {
        tag_name: tag.into(),
        html_url: format!("https://example.com/{tag}"),
        published_at: Some(format!("2026-12-{day:02}T00:00:00Z")),
        ..Default::default()
    }
}

fn picked(releases: &[(&str, u32)], choice: &Choice, day: u32) -> (String, String) {
    let now = release("", day).published_ms().unwrap();
    let list = releases.iter().map(|(t, d)| release(t, *d)).collect();
    let pick = choose(list, "1.4.0", choice, now);
    (
        pick.release.map(|r| r.tag_name).unwrap_or_default(),
        pick.held
            .map(|h| format!("{} {:?} {:?}", h.version, h.kind, h.why))
            .unwrap_or_default(),
    )
}

#[test]
fn the_user_chooses_big_or_small_updates() {
    let all = [
        ("v1.3.9", 1),
        ("v1.4.1", 2),
        ("v1.4.10", 3),
        ("v1.5.0", 4),
        ("v2.0.0-beta.1", 5),
        ("nightly", 6),
    ];
    let only = |k| Choice {
        only: Some(k),
        ..Default::default()
    };
    let got = |c: &Choice| picked(&all, c, 20);
    assert_eq!(got(&Choice::default()), ("v1.5.0".into(), "".into()));
    assert_eq!(
        got(&only(Kind::Small)),
        ("v1.4.10".into(), "1.5.0 Big Kind".into())
    );
    assert_eq!(got(&only(Kind::Big)), ("v1.5.0".into(), "".into()));
    assert_eq!(
        picked(&all[..3], &only(Kind::Big), 20),
        ("".into(), "1.4.10 Small Kind".into())
    );
    assert_eq!(picked(&[], &only(Kind::Big), 20), ("".into(), "".into()));
}

#[test]
fn a_version_can_be_skipped_or_wait_some_days() {
    let all = [("v1.4.1", 2), ("v1.4.2", 10)];
    let skip = Choice {
        skipped: "1.4.2".into(),
        ..Default::default()
    };
    assert_eq!(
        picked(&all, &skip, 20),
        ("v1.4.1".into(), "1.4.2 Small Skipped".into())
    );
    let newer = [("v1.4.2", 10), ("v1.4.3", 12)];
    assert_eq!(picked(&newer, &skip, 20), ("v1.4.3".into(), "".into()));
    let wait = Choice {
        wait_days: 7,
        ..Default::default()
    };
    assert_eq!(
        picked(&all, &wait, 16),
        ("v1.4.1".into(), "1.4.2 Small New".into())
    );
    assert_eq!(picked(&all, &wait, 17), ("v1.4.2".into(), "".into()));
    assert!(!skip.allows("1.4.2", "1.4.0") && skip.allows("1.4.3", "1.4.0"));
}

#[test]
fn hidden_releases_are_never_offered() {
    let mut draft = release("v1.9.0", 1);
    draft.draft = true;
    let mut early = release("v1.8.0", 1);
    early.prerelease = true;
    let pick = choose(vec![draft, early], "1.4.0", &Choice::default(), i64::MAX);
    assert!(pick.release.is_none() && pick.held.is_none());
}

#[test]
fn the_settings_become_a_choice() {
    let mut s = crate::settings::Settings::default();
    assert!(Choice::from_settings(&s).is_plain());
    s.update_kinds = "nonsense".into();
    s.update_wait_days = 900;
    let s = s.normalized();
    assert_eq!((s.update_kinds.as_str(), s.update_wait_days), ("all", 30));
    for (text, only) in [("big", Some(Kind::Big)), ("small", Some(Kind::Small))] {
        let s = crate::settings::Settings {
            update_kinds: text.into(),
            skipped_update: "v1.5.0".into(),
            ..Default::default()
        };
        let choice = Choice::from_settings(&s);
        assert_eq!((choice.only, choice.skipped.as_str()), (only, "1.5.0"));
    }
}

#[tokio::test]
async fn the_choice_works_through_the_api_and_the_release_page() {
    use axum::{http::StatusCode, routing::get};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let list = serde_json::json!([
        {"tag_name":"v1.5.0","html_url":"https://example.com/5","body":"five","published_at":"2026-12-02T00:00:00Z","assets":[]},
        {"tag_name":"v1.4.3","html_url":"https://example.com/3","body":"three","published_at":"2026-12-01T00:00:00Z","assets":[]}
    ])
    .to_string();
    let feed = r#"<feed><entry><updated>2026-12-02T00:00:00Z</updated><link href="https://x/releases/tag/v1.5.0"/></entry><entry><updated>2026-12-01T00:00:00Z</updated><link href="https://x/releases/tag/v1.4.3"/></entry></feed>"#;
    let app = axum::Router::new()
        .route("/good/releases", get(move || async move { list }))
        .route(
            "/bad/releases",
            get(|| async { (StatusCode::FORBIDDEN, "API rate limit exceeded") }),
        )
        .route("/repo/releases.atom", get(move || async move { feed }))
        .route(
            "/repo/releases/download/{tag}/update.json",
            get(|| async { r#"{"files":{"a.exe":"aa"}}"# }),
        );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::new();
    let small = Choice {
        only: Some(Kind::Small),
        ..Default::default()
    };
    let web = format!("{base}/repo");
    for api in ["good", "bad"] {
        let api = format!("{base}/{api}/releases/latest");
        let info = check_app_from(&client, &api, Some(&web), "1.4.0", &small).await;
        assert_eq!(info.error, None);
        assert_eq!(info.latest.as_deref(), Some("1.4.3"));
        assert_eq!((info.has_update, info.kind), (true, Some(Kind::Small)));
        assert_eq!(info.held.unwrap().version, "1.5.0");
        let info = check_app_from(&client, &api, Some(&web), "1.4.3", &small).await;
        assert!(!info.has_update && info.error.is_none());
        assert_eq!(info.held.unwrap().version, "1.5.0");
    }
}

#[test]
fn versions() {
    assert!(parse_version("v1.2.10").unwrap() > parse_version("1.2.9").unwrap());
    assert!(parse_version("nightly").is_none());
}
