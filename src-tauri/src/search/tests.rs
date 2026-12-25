use super::*;

#[test]
fn reads_torrents_csv_answers() {
    let v: Value = serde_json::from_str(r#"{"torrents":[{"infohash":"029830a40e0fd9eca4cabb8f8c0e24a9e8c5a03f","name":"Debian 13 DVD","size_bytes":4392928,"created_unix":1746104157,"seeders":17,"leechers":1},{"infohash":"bad","name":"x"}]}"#).unwrap();
    let r = parse_torrents_csv(&v);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].title, "Debian 13 DVD");
    assert_eq!(r[0].seeders, Some(17));
    assert_eq!(r[0].published.as_deref(), Some("2025-05-01"));
    assert!(r[0].download.starts_with(
        "magnet:?xt=urn:btih:029830a40e0fd9eca4cabb8f8c0e24a9e8c5a03f&dn=Debian+13+DVD&tr="
    ));
    let old: Value = serde_json::from_str(
        r#"[{"infohash":"029830a40e0fd9eca4cabb8f8c0e24a9e8c5a03f","name":"Old"}]"#,
    )
    .unwrap();
    assert_eq!(parse_torrents_csv(&old).len(), 1);
}

#[test]
fn reads_internet_archive_answers() {
    let v: Value = serde_json::from_str(r#"{"response":{"docs":[{"identifier":"linux-debianmanager","title":"Debian manager","item_size":2347201367,"publicdate":"2023-10-18T00:13:52Z"},{"identifier":"../evil"}]}}"#).unwrap();
    let r = parse_archive(&v);
    assert_eq!(r.len(), 1);
    assert_eq!(
        r[0].download,
        "https://archive.org/download/linux-debianmanager/linux-debianmanager_archive.torrent"
    );
    assert_eq!(r[0].published.as_deref(), Some("2023-10-18"));
    assert_eq!(r[0].size, Some(2347201367));
}

#[test]
fn reads_torznab_and_nyaa_style_feeds() {
    let xml = r#"<rss xmlns:torznab="http://torznab.com/schemas/2015/feed" xmlns:nyaa="https://nyaa.si/xmlns/nyaa"><channel><title>x</title>
<item><title>Fedora 43</title><link>https://idx.example/f.torrent</link><torznab:attr name="seeders" value="40"/><torznab:attr name="peers" value="55"/><torznab:attr name="size" value="2048"/></item>
<item><title>Arch</title><link>https://idx.example/a.torrent</link><nyaa:seeders>12</nyaa:seeders><nyaa:leechers>3</nyaa:leechers><nyaa:size>1.5 GiB</nyaa:size></item>
</channel></rss>"#;
    let r = parse_feed("custom", xml);
    assert_eq!(r.len(), 2);
    assert_eq!(
        (r[0].seeders, r[0].leechers, r[0].size),
        (Some(40), Some(15), Some(2048))
    );
    assert_eq!((r[1].seeders, r[1].leechers), (Some(12), Some(3)));
    assert_eq!(r[1].size, Some(1610612736));
}

#[tokio::test]
#[ignore]
async fn live_search_on_built_in_sites() {
    let client = reqwest::Client::builder()
        .user_agent("MultronDM")
        .build()
        .unwrap();
    let mut settings = Settings::default();
    settings.search_enabled.push(JACRED.into());
    let sites = [TORRENTS_CSV, ARCHIVE, JACRED];
    let mut found = [0usize; 3];
    let mut errors: Vec<SiteError> = Vec::new();
    for attempt in 0..3 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(10)).await;
        }
        let out = search(&client, &settings, "debian", &[]).await;
        assert!(out
            .results
            .iter()
            .filter(|r| r.site == JACRED)
            .all(|r| matches_query(&r.title, "debian")));
        for (i, site) in sites.iter().enumerate() {
            found[i] = found[i].max(out.results.iter().filter(|r| r.site == *site).count());
        }
        println!(
            "attempt {attempt}: {:?}, errors {:?}, {:?}",
            found,
            out.errors,
            out.results
                .iter()
                .take(3)
                .map(|r| (&r.title, r.seeders))
                .collect::<Vec<_>>()
        );
        errors = out.errors;
        if found.iter().all(|&n| n > 0) {
            break;
        }
    }
    for (i, site) in sites.iter().enumerate() {
        if found[i] > 0 {
            continue;
        }
        let error = errors
            .iter()
            .find(|e| e.site == *site)
            .map(|e| e.error.clone())
            .unwrap_or_default();
        let refused = ["HTTP 403", "HTTP 429", "HTTP 451"]
            .iter()
            .any(|code| error.contains(code));
        if refused {
            println!("{site} refuses this machine, so it is not checked here: {error}");
            continue;
        }
        panic!("{site} gave no results in three attempts: {error:?}");
    }
    assert!(
        found.iter().any(|&n| n > 0),
        "no search site answered: {errors:?}"
    );
}

#[test]
fn fills_search_templates() {
    assert!(valid_template("https://idx.example/api?t=search&q={query}"));
    assert!(!valid_template("https://idx.example/api?q="));
    assert!(!valid_template("file:///c/{query}"));
    assert_eq!(
        fill("https://idx.example/s?q={query}", " debian 13 & more "),
        "https://idx.example/s?q=debian+13+%26+more"
    );
}

fn jacred(s: &Settings) -> bool {
    sites(s).iter().find(|v| v.id == JACRED).unwrap().enabled
}

#[test]
fn jacred_is_on_by_default_only_for_russian() {
    let mut s = Settings {
        language: "ru".into(),
        ..Default::default()
    };
    assert!(jacred(&s));
    s.language = "en".into();
    assert!(!jacred(&s));
    s.search_enabled.push(JACRED.into());
    assert!(jacred(&s));
    s.language = "ru".into();
    s.search_enabled.clear();
    s.search_disabled.push(JACRED.into());
    assert!(!jacred(&s));
    assert!(sites(&s)
        .iter()
        .filter(|v| v.id == TORRENTS_CSV)
        .all(|v| v.enabled));
}

#[test]
fn jacred_answers_only_keep_matching_titles() {
    let titles = [
        ("Debian 13.1 DVD amd64", true),
        ("How Skolelinux works (Debian Edu)", true),
        ("19th Strade Bianche 2025 / Men Elite", false),
        ("Strade Bianche 2026 / Страде Бьянке 2026", false),
    ];
    for (title, keep) in titles {
        assert_eq!(matches_query(title, "debian"), keep, "{title}");
    }
    assert!(matches_query(
        "Spider-Man: No Way Home (2021)",
        "spider man"
    ));
    assert!(matches_query("Spiderman.2002.1080p", "spider man"));
    assert!(matches_query("Ёлки 2 (2011) BDRip", "елки"));
    assert!(matches_query("Матрица / The Matrix (1999)", "матрица 1999"));
    assert!(!matches_query(
        "Матрица / The Matrix (1999)",
        "матрица 2003"
    ));
}

#[test]
fn every_site_can_hide_titles_that_do_not_match() {
    let mut s = Settings::default();
    s.search_sites.push(crate::settings::SearchSite {
        name: "Mine".into(),
        url: "https://idx.example/api?t=search&q={query}".into(),
        enabled: true,
    });
    let on: Vec<String> = sites(&s)
        .into_iter()
        .filter(|v| v.match_titles)
        .map(|v| v.id)
        .collect();
    assert_eq!(on, [JACRED]);

    s.search_match_titles = vec![
        ARCHIVE.into(),
        "https://idx.example/api?t=search&q={query}".into(),
    ];
    let views = sites(&s);
    let flag = |id: &str| views.iter().find(|v| v.id == id).unwrap().match_titles;
    assert!(!flag(JACRED));
    assert!(flag(ARCHIVE));
    assert!(flag("https://idx.example/api?t=search&q={query}"));
    let provider = crate::providers::ALL[0].id;
    assert!(!flag(provider));
    s.search_match_titles.push(provider.into());
    assert!(match_titles(&s, provider));

    let mut found: Vec<SearchResult> = ["Debian 13 DVD", "Strade Bianche"]
        .iter()
        .map(|t| SearchResult {
            title: t.to_string(),
            ..Default::default()
        })
        .collect();
    keep_matching(&mut found, "debian");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].title, "Debian 13 DVD");

    let old: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(old.search_match_titles, [JACRED]);
    let none: Settings = serde_json::from_str(r#"{"searchMatchTitles":[]}"#).unwrap();
    assert!(none.search_match_titles.is_empty());
}

#[test]
fn recognizes_jacred_addresses() {
    assert!(is_jacred(JACRED_URL));
    assert!(is_jacred("https://jac.red/torznab/api?t=search&q={query}"));
    assert!(is_jacred(
        "http://www.jac-red.ru/torznab/api/?apikey=1&t=search&q={query}"
    ));
    assert!(!is_jacred(
        "https://jac-red.ru/api/v1.0/torrents?search={query}"
    ));
    assert!(!is_jacred("https://example.com/torznab/api?q={query}"));
}

#[test]
fn a_custom_jacred_entry_becomes_the_builtin_one() {
    let custom = |enabled| crate::settings::SearchSite {
        name: "jac.red".into(),
        url: format!(" {} ", JACRED_URL),
        enabled,
    };
    let s = Settings {
        language: "en".into(),
        search_sites: vec![custom(true)],
        ..Default::default()
    }
    .normalized();
    assert!(s.search_sites.is_empty());
    assert!(jacred(&s));
    let s = Settings {
        language: "ru".into(),
        search_sites: vec![custom(false)],
        ..Default::default()
    }
    .normalized();
    assert!(s.search_sites.is_empty());
    assert!(!jacred(&s));
    assert_eq!(sites(&s).iter().filter(|v| v.url == JACRED_URL).count(), 1);
}
