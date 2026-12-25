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
mod tests;
