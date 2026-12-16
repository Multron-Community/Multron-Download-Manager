use std::time::Duration;

use anyhow::{bail, Result};
use futures_util::future::join_all;
use serde::Serialize;
use serde_json::Value;

use crate::settings::Settings;

pub const TORRENTS_CSV: &str = "torrents-csv";
pub const ARCHIVE: &str = "archive";
pub const JACRED: &str = "jacred";
pub const JACRED_URL: &str = "https://jac.red/torznab/api?t=search&q={query}";
const JACRED_MIRROR: &str = "https://jac-red.ru/torznab/api?t=search&q={query}";
const JACRED_HOSTS: [&str; 2] = ["jac-red.ru", "jac.red"];
pub const BUILTIN: [(&str, &str, &str); 3] = [
    (
        TORRENTS_CSV,
        "Torrents-CSV",
        "https://torrents-csv.com/service/search?q={query}&size=100",
    ),
    (
        ARCHIVE,
        "Internet Archive",
        "https://archive.org/advancedsearch.php?q=title%3A({query})+AND+btih%3A*&fl%5B%5D=identifier&fl%5B%5D=title&fl%5B%5D=item_size&fl%5B%5D=publicdate&rows=100&output=json",
    ),
    (JACRED, "JacRed", JACRED_URL),
];
const TRACKERS: [&str; 4] = [
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.demonii.com:1337/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://exodus.desync.com:6969/announce",
];
const MAX_RESULTS: usize = 100;
const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_ANSWER_BYTES: usize = 8 << 20;

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub site: String,
    pub title: String,
    pub download: String,
    pub page: Option<String>,
    pub size: Option<u64>,
    pub seeders: Option<u64>,
    pub leechers: Option<u64>,
    pub published: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct SiteError {
    pub site: String,
    pub error: String,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct SearchOutcome {
    pub results: Vec<SearchResult>,
    pub errors: Vec<SiteError>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SiteView {
    pub id: String,
    pub name: String,
    pub url: String,
    pub builtin: bool,
    pub enabled: bool,
    pub protected: bool,
    pub match_titles: bool,
}

fn on_by_default(id: &str, s: &Settings) -> bool {
    id != JACRED || crate::i18n::resolve(&s.language) == "ru"
}

fn builtin_enabled(id: &str, s: &Settings) -> bool {
    if s.search_enabled.iter().any(|d| d == id) {
        true
    } else if s.search_disabled.iter().any(|d| d == id) {
        false
    } else {
        on_by_default(id, s)
    }
}

pub fn sites(s: &Settings) -> Vec<SiteView> {
    let mut out: Vec<SiteView> = BUILTIN
        .iter()
        .map(|(id, name, url)| SiteView {
            id: id.to_string(),
            name: name.to_string(),
            url: url.to_string(),
            builtin: true,
            enabled: builtin_enabled(id, s),
            protected: false,
            match_titles: match_titles(s, id),
        })
        .collect();
    out.extend(crate::providers::ALL.iter().map(|p| SiteView {
        id: p.id.to_string(),
        name: p.name.to_string(),
        url: p.origin.to_string(),
        builtin: true,
        enabled: if p.protected {
            s.search_enabled.iter().any(|d| d == p.id)
        } else {
            !s.search_disabled.iter().any(|d| d == p.id)
        },
        protected: p.protected,
        match_titles: match_titles(s, p.id),
    }));
    out.extend(s.search_sites.iter().map(|c| SiteView {
        id: c.url.clone(),
        name: c.name.clone(),
        url: c.url.clone(),
        builtin: false,
        enabled: c.enabled,
        protected: false,
        match_titles: match_titles(s, &c.url),
    }));
    out
}

pub fn match_titles(s: &Settings, site: &str) -> bool {
    s.search_match_titles.iter().any(|m| m == site)
}

pub fn keep_matching(found: &mut Vec<SearchResult>, query: &str) {
    found.retain(|r| matches_query(&r.title, query));
}

pub fn is_jacred(url: &str) -> bool {
    url::Url::parse(&url.trim().replace("{query}", "x"))
        .ok()
        .filter(|u| u.path().trim_end_matches('/') == "/torznab/api")
        .and_then(|u| {
            u.host_str()
                .map(|h| h.trim_start_matches("www.").to_ascii_lowercase())
        })
        .is_some_and(|h| JACRED_HOSTS.contains(&h.as_str()))
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('ё', "е")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn matches_query(title: &str, query: &str) -> bool {
    let wanted = words(query);
    if wanted.is_empty() {
        return true;
    }
    let have = words(title);
    let joined = wanted.concat();
    wanted
        .iter()
        .all(|q| have.iter().any(|w| w.starts_with(q.as_str())))
        || have.iter().any(|w| w.starts_with(joined.as_str()))
}

pub fn valid_template(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && url.contains("{query}")
        && url::Url::parse(&url.replace("{query}", "x")).is_ok()
}

pub fn fill(template: &str, query: &str) -> String {
    let encoded: String = url::form_urlencoded::byte_serialize(query.trim().as_bytes()).collect();
    template.replace("{query}", &encoded)
}

fn magnet(hash: &str, name: &str) -> String {
    let mut m = format!("magnet:?xt=urn:btih:{hash}");
    let dn: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect();
    m.push_str("&dn=");
    m.push_str(&dn);
    for t in TRACKERS {
        let tr: String = url::form_urlencoded::byte_serialize(t.as_bytes()).collect();
        m.push_str("&tr=");
        m.push_str(&tr);
    }
    m
}

fn num(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
        Value::Array(a) => a.first().and_then(text),
        _ => None,
    }
}

pub fn parse_torrents_csv(v: &Value) -> Vec<SearchResult> {
    let list = v
        .get("torrents")
        .and_then(Value::as_array)
        .or_else(|| v.as_array());
    let Some(list) = list else { return Vec::new() };
    list.iter()
        .filter_map(|t| {
            let hash = t.get("infohash").and_then(Value::as_str)?.trim();
            if hash.len() != 40 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            let title = t.get("name").and_then(text)?;
            Some(SearchResult {
                site: TORRENTS_CSV.into(),
                download: magnet(hash, &title),
                title,
                page: None,
                size: t.get("size_bytes").and_then(num),
                seeders: t.get("seeders").and_then(num),
                leechers: t.get("leechers").and_then(num),
                published: t
                    .get("created_unix")
                    .and_then(Value::as_i64)
                    .and_then(|s| chrono::DateTime::from_timestamp(s, 0))
                    .map(|d| d.format("%Y-%m-%d").to_string()),
            })
        })
        .collect()
}

pub fn parse_archive(v: &Value) -> Vec<SearchResult> {
    let Some(docs) = v.pointer("/response/docs").and_then(Value::as_array) else {
        return Vec::new();
    };
    docs.iter()
        .filter_map(|d| {
            let id = d.get("identifier").and_then(Value::as_str)?.trim();
            if id.is_empty()
                || !id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
            {
                return None;
            }
            Some(SearchResult {
                site: ARCHIVE.into(),
                title: d
                    .get("title")
                    .and_then(text)
                    .unwrap_or_else(|| id.to_string()),
                download: format!("https://archive.org/download/{id}/{id}_archive.torrent"),
                page: Some(format!("https://archive.org/details/{id}")),
                size: d.get("item_size").and_then(num),
                seeders: None,
                leechers: None,
                published: d
                    .get("publicdate")
                    .and_then(text)
                    .map(|p| p.chars().take(10).collect()),
            })
        })
        .collect()
}

pub fn parse_feed(site: &str, body: &str) -> Vec<SearchResult> {
    crate::rss::parse(body)
        .1
        .into_iter()
        .map(|i| SearchResult {
            site: site.to_string(),
            title: i.title,
            download: i.download,
            page: i.page,
            size: i.size,
            seeders: i.seeders,
            leechers: i.leechers,
            published: i.published,
        })
        .collect()
}

async fn query_site(
    client: &reqwest::Client,
    site: &SiteView,
    query: &str,
) -> Result<Vec<SearchResult>> {
    let body = match fetch_answer(client, &site.url, query).await {
        Ok(body) => body,
        Err(first) if site.id == JACRED => fetch_answer(client, JACRED_MIRROR, query)
            .await
            .map_err(|second| anyhow::anyhow!("jac.red: {first:#}; jac-red.ru: {second:#}"))?,
        Err(e) => return Err(e),
    };
    parse_answer(site, &body, query)
}

async fn fetch_answer(client: &reqwest::Client, url: &str, query: &str) -> Result<String> {
    let reply = crate::http_helper::get_with(
        None,
        client,
        &fill(url, query),
        &crate::http_helper::Options {
            headers: Vec::new(),
            timeout: TIMEOUT,
            max_bytes: MAX_ANSWER_BYTES,
            allow_redirect: &crate::http_helper::any_redirect,
        },
    )
    .await?;
    if !(200..300).contains(&reply.status) {
        match reqwest::StatusCode::from_u16(reply.status) {
            Ok(status) => bail!("the site answered HTTP {status}"),
            Err(_) => bail!("the site answered HTTP {}", reply.status),
        }
    }
    Ok(String::from_utf8_lossy(&reply.body).into_owned())
}

fn parse_answer(site: &SiteView, body: &str, query: &str) -> Result<Vec<SearchResult>> {
    let mut found = match site.id.as_str() {
        TORRENTS_CSV => parse_torrents_csv(&serde_json::from_str(body)?),
        ARCHIVE => parse_archive(&serde_json::from_str(body)?),
        _ => {
            let trimmed = body.trim_start();
            if !trimmed.starts_with('<') {
                bail!("the site did not answer with an RSS or Torznab feed");
            }
            parse_feed(&site.id, body)
        }
    };
    if site.match_titles {
        keep_matching(&mut found, query);
    }
    found.truncate(MAX_RESULTS);
    Ok(found)
}

pub async fn search(
    client: &reqwest::Client,
    s: &Settings,
    query: &str,
    only: &[String],
) -> SearchOutcome {
    let query = query.trim();
    let mut out = SearchOutcome::default();
    if query.is_empty() {
        return out;
    }
    let chosen: Vec<SiteView> = sites(s)
        .into_iter()
        .filter(|v| v.enabled && (only.is_empty() || only.contains(&v.id)))
        .filter(|v| crate::providers::get(&v.id).is_none())
        .collect();
    let answers = join_all(chosen.iter().map(|site| query_site(client, site, query))).await;
    for (site, answer) in chosen.iter().zip(answers) {
        match answer {
            Ok(found) => out.results.extend(found),
            Err(e) => out.errors.push(SiteError {
                site: site.id.clone(),
                error: format!("{e:#}"),
            }),
        }
    }
    out.results
        .sort_by_key(|r| std::cmp::Reverse(r.seeders.unwrap_or(0)));
    out
}

#[cfg(test)]
mod tests {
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
}
