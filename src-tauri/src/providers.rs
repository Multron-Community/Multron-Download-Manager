use regex::Regex;
use serde::Serialize;

use crate::search::SearchResult;

#[derive(Clone, Copy, Debug)]
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    pub origin: &'static str,
    pub protected: bool,
    pub windows_1251: bool,
}

pub const RUTRACKER: Provider = Provider {
    id: "rutracker",
    name: "RuTracker",
    origin: "https://rutracker.org",
    protected: true,
    windows_1251: true,
};
pub const NNMCLUB: Provider = Provider {
    id: "nnmclub",
    name: "NNM-Club",
    origin: "https://nnmclub.to",
    protected: true,
    windows_1251: true,
};
pub const RUTOR: Provider = Provider {
    id: "rutor",
    name: "RuTor",
    origin: "https://rutor.info",
    protected: false,
    windows_1251: false,
};
pub const ALL: [Provider; 3] = [RUTRACKER, NNMCLUB, RUTOR];

pub fn get(id: &str) -> Option<Provider> {
    ALL.into_iter().find(|p| p.id == id)
}

fn encode_query(p: &Provider, query: &str) -> String {
    if p.windows_1251 {
        let (bytes, _, _) = encoding_rs::WINDOWS_1251.encode(query.trim());
        url::form_urlencoded::byte_serialize(&bytes).collect()
    } else {
        let mut out = String::new();
        for seg in query.trim().split('/') {
            if !out.is_empty() {
                out.push_str("%2F");
            }
            out.extend(
                url::form_urlencoded::byte_serialize(seg.as_bytes()).map(|s| s.replace('+', "%20")),
            );
        }
        out
    }
}

pub fn search_url(p: &Provider, query: &str) -> String {
    let q = encode_query(p, query);
    match p.id {
        "rutracker" => format!("{}/forum/tracker.php?nm={q}", p.origin),
        "nnmclub" => format!("{}/forum/tracker.php?nm={q}", p.origin),
        _ => format!("{}/search/0/0/100/2/{q}", p.origin),
    }
}

pub fn check_url(p: &Provider) -> String {
    match p.id {
        "rutor" => format!("{}/", p.origin),
        _ => format!("{}/forum/index.php", p.origin),
    }
}

pub fn allowed(p: &Provider, op: &str, url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else {
        return false;
    };
    let origin = url::Url::parse(p.origin).ok();
    if u.scheme() != "https"
        || origin.as_ref().and_then(|o| o.host_str()) != u.host_str()
        || u.port().is_some()
    {
        return false;
    }
    let path = u.path();
    match (p.id, op) {
        ("rutracker" | "nnmclub", "search") => path == "/forum/tracker.php",
        ("rutracker" | "nnmclub", "check") => path == "/forum/index.php",
        ("rutracker", "torrent") => {
            path == "/forum/dl.php" && u.query_pairs().any(|(k, _)| k == "t")
        }
        ("nnmclub", "torrent") => {
            path == "/forum/download.php" && u.query_pairs().any(|(k, _)| k == "id")
        }
        ("rutor", "search") => path.starts_with("/search/"),
        ("rutor", "check") => path == "/",
        _ => false,
    }
}

pub fn allowed_redirect(p: &Provider, u: &url::Url) -> bool {
    let origin = url::Url::parse(p.origin).ok();
    let (Some(site), Some(host)) = (origin.as_ref().and_then(|o| o.host_str()), u.host_str())
    else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    u.scheme() == "https"
        && u.port().is_none()
        && (host == site
            || host
                .strip_suffix(site)
                .is_some_and(|rest| rest.ends_with('.')))
}

pub fn decode(p: &Provider, bytes: &[u8], content_type: Option<&str>) -> String {
    let declared = content_type.and_then(|t| {
        t.to_ascii_lowercase()
            .split("charset=")
            .nth(1)
            .map(|c| c.trim().to_string())
    });
    let use_1251 = match declared.as_deref() {
        Some(c) if c.contains("1251") => true,
        Some(c) if c.contains("utf-8") || c.contains("utf8") => false,
        _ => p.windows_1251 && std::str::from_utf8(bytes).is_err(),
    };
    if use_1251 {
        encoding_rs::WINDOWS_1251.decode(bytes).0.into_owned()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AccessView {
    pub site: String,
    pub state: String,
    pub message: String,
    pub checked_at: Option<i64>,
    pub confirmed_at: Option<i64>,
    pub browser: Option<String>,
}

pub fn classify(
    p: &Provider,
    status: u16,
    final_url: &str,
    cf_mitigated: Option<&str>,
    body: &str,
) -> (&'static str, String) {
    let lower = body.to_ascii_lowercase();
    if cf_mitigated.is_some_and(|v| v.eq_ignore_ascii_case("challenge"))
        || (status == 403 || status == 503)
            && (lower.contains("cf-chl")
                || lower.contains("challenge-platform")
                || lower.contains("just a moment"))
    {
        return ("challenge", "The site asks for a browser check. Open it in your browser, complete the check, then check again.".into());
    }
    if status == 429 {
        return (
            "limited",
            "The site limits requests right now. Try again later.".into(),
        );
    }
    if final_url.contains("login.php") || lower.contains("name=\"login_username\"") {
        return (
            "signin",
            format!("Sign in to {} in your browser, then check again.", p.name),
        );
    }
    if status >= 400 {
        return ("network", format!("The site answered with HTTP {status}."));
    }
    if p.protected {
        let signed_in = lower.contains("logged-in-username")
            || lower.contains("login.php?logout")
            || lower.contains("mode=logout")
            || lower.contains("logout=1");
        if !signed_in {
            return (
                "signin",
                format!("Sign in to {} in your browser, then check again.", p.name),
            );
        }
    }
    ("ready", String::new())
}

fn strip(html: &str) -> String {
    let no_tags = Regex::new(r"(?s)<[^>]*>").unwrap().replace_all(html, "");
    no_tags
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn rows(html: &str) -> Vec<&str> {
    html.split("<tr")
        .skip(1)
        .map(|r| r.split("</tr>").next().unwrap_or(r))
        .collect()
}

fn cap<'a>(re: &Regex, s: &'a str) -> Option<regex::Captures<'a>> {
    re.captures(s)
}

fn int(re: &Regex, s: &str) -> Option<u64> {
    cap(re, s)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse().ok())
}

fn date_from_unix(secs: u64) -> Option<String> {
    chrono::DateTime::from_timestamp(secs as i64, 0).map(|d| d.format("%Y-%m-%d").to_string())
}

pub fn has_results_table(p: &Provider, html: &str) -> bool {
    match p.id {
        "rutracker" => html.contains("id=\"tor-tbl\""),
        "nnmclub" => html.contains("forumline tablesorter") || html.contains("class=\"forumline\""),
        _ => html.contains("id=\"index\""),
    }
}

pub fn parse(p: &Provider, html: &str) -> Vec<SearchResult> {
    match p.id {
        "rutracker" => parse_rutracker(html),
        "nnmclub" => parse_nnmclub(html),
        _ => parse_rutor(html),
    }
}

pub fn parse_rutracker(html: &str) -> Vec<SearchResult> {
    let title = Regex::new(r#"(?s)<a[^>]*class="[^"]*tLink[^"]*"[^>]*href="viewtopic\.php\?t=(\d+)"[^>]*>(.*?)</a>|<a[^>]*href="viewtopic\.php\?t=(\d+)"[^>]*class="[^"]*tLink[^"]*"[^>]*>(.*?)</a>"#).unwrap();
    let size = Regex::new(r#"(?s)tor-size[^>]*data-ts_text="(\d+)""#).unwrap();
    let seeds = Regex::new(r#"(?s)class="[^"]*seedmed[^"]*"[^>]*>\s*(?:<b>)?\s*(\d+)"#).unwrap();
    let leech = Regex::new(r#"(?s)class="[^"]*leechmed[^"]*"[^>]*>\s*(?:<b>)?\s*(\d+)"#).unwrap();
    let when = Regex::new(r#"data-ts_text="(\d{9,11})""#).unwrap();
    rows(html)
        .into_iter()
        .filter_map(|r| {
            let c = cap(&title, r)?;
            let id = c.get(1).or_else(|| c.get(3))?.as_str();
            let name = strip(c.get(2).or_else(|| c.get(4))?.as_str());
            if name.is_empty() {
                return None;
            }
            let published = when
                .captures_iter(r)
                .filter_map(|m| m[1].parse::<u64>().ok())
                .filter(|v| *v > 1_000_000_000)
                .last()
                .and_then(date_from_unix);
            Some(SearchResult {
                site: RUTRACKER.id.into(),
                title: name,
                download: format!("{}/forum/dl.php?t={id}", RUTRACKER.origin),
                page: Some(format!("{}/forum/viewtopic.php?t={id}", RUTRACKER.origin)),
                size: int(&size, r),
                seeders: int(&seeds, r),
                leechers: int(&leech, r),
                published,
            })
        })
        .collect()
}

pub fn parse_nnmclub(html: &str) -> Vec<SearchResult> {
    let title = Regex::new(r#"(?s)<a[^>]*class="[^"]*topictitle[^"]*"[^>]*href="viewtopic\.php\?t=(\d+)"[^>]*>(.*?)</a>|<a[^>]*href="viewtopic\.php\?t=(\d+)"[^>]*class="[^"]*topictitle[^"]*"[^>]*>(.*?)</a>"#).unwrap();
    let dl = Regex::new(r#"href="download\.php\?id=(\d+)""#).unwrap();
    let hidden = Regex::new(r"<u>(\d+)</u>").unwrap();
    let seeds = Regex::new(r#"(?s)class="[^"]*seedmed[^"]*"[^>]*>\s*(?:<b>)?\s*(\d+)"#).unwrap();
    let leech = Regex::new(r#"(?s)class="[^"]*leechmed[^"]*"[^>]*>\s*(?:<b>)?\s*(\d+)"#).unwrap();
    rows(html)
        .into_iter()
        .filter_map(|r| {
            let c = cap(&title, r)?;
            let topic = c.get(1).or_else(|| c.get(3))?.as_str();
            let name = strip(c.get(2).or_else(|| c.get(4))?.as_str());
            let id = cap(&dl, r)?.get(1)?.as_str().to_string();
            let numbers: Vec<u64> = hidden
                .captures_iter(r)
                .filter_map(|m| m[1].parse().ok())
                .collect();
            let size = numbers
                .iter()
                .copied()
                .find(|n| *n < 1_000_000_000 || *n > 2_000_000_000)
                .filter(|n| *n > 0);
            let published = numbers
                .iter()
                .copied()
                .rev()
                .find(|n| (1_000_000_000..2_000_000_000).contains(n))
                .and_then(date_from_unix);
            (!name.is_empty()).then(|| SearchResult {
                site: NNMCLUB.id.into(),
                title: name,
                download: format!("{}/forum/download.php?id={id}", NNMCLUB.origin),
                page: Some(format!("{}/forum/viewtopic.php?t={topic}", NNMCLUB.origin)),
                size,
                seeders: int(&seeds, r),
                leechers: int(&leech, r),
                published,
            })
        })
        .collect()
}

fn human_size(text: &str) -> Option<u64> {
    let re = Regex::new(r"(?i)([\d.]+)\s*(TB|GB|MB|KB|B)\b").unwrap();
    let c = re.captures(text)?;
    let n: f64 = c[1].parse().ok()?;
    let mul = match c[2].to_ascii_uppercase().as_str() {
        "TB" => 1u64 << 40,
        "GB" => 1 << 30,
        "MB" => 1 << 20,
        "KB" => 1 << 10,
        _ => 1,
    };
    Some((n * mul as f64) as u64)
}

fn rutor_date(row: &str) -> Option<String> {
    let re =
        Regex::new(r"<td>(\d{1,2})(?:&nbsp;|\s)+([А-Яа-я]{3})(?:&nbsp;|\s)+(\d{2})</td>").unwrap();
    let c = re.captures(row)?;
    let month = [
        "Янв", "Фев", "Мар", "Апр", "Май", "Июн", "Июл", "Авг", "Сен", "Окт", "Ноя", "Дек",
    ]
    .iter()
    .position(|m| *m == &c[2])?
        + 1;
    let day: u32 = c[1].parse().ok()?;
    chrono::NaiveDate::from_ymd_opt(2000 + c[3].parse::<i32>().ok()?, month as u32, day)
        .map(|d| d.format("%Y-%m-%d").to_string())
}

pub fn parse_rutor(html: &str) -> Vec<SearchResult> {
    let magnet = Regex::new(r#"href="(magnet:\?xt=urn:btih:[^"]+)""#).unwrap();
    let title = Regex::new(r#"(?s)<a href="/torrent/(\d+)/[^"]*">(.*?)</a>"#).unwrap();
    let size = Regex::new(r#"(?s)<td align="right">([\d.]+(?:&nbsp;|\s)*(?:TB|GB|MB|KB|B))</td>"#)
        .unwrap();
    let seeds = Regex::new(r#"(?s)class="green"[^>]*>.*?(\d+)\s*</span>"#).unwrap();
    let leech = Regex::new(r#"(?s)class="red"[^>]*>.*?(\d+)\s*</span>"#).unwrap();
    rows(html)
        .into_iter()
        .filter(|r| r.contains("class=\"gai\"") || r.contains("class=\"tum\""))
        .filter_map(|r| {
            let m = cap(&magnet, r)?.get(1)?.as_str().replace("&amp;", "&");
            let c = cap(&title, r)?;
            let name = strip(c.get(2)?.as_str());
            (!name.is_empty()).then(|| SearchResult {
                site: RUTOR.id.into(),
                title: name,
                download: m,
                page: Some(format!("{}/torrent/{}", RUTOR.origin, &c[1])),
                size: cap(&size, r).and_then(|s| human_size(&s[1].replace("&nbsp;", " "))),
                seeders: int(&seeds, r),
                leechers: int(&leech, r),
                published: rutor_date(r),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUTRACKER_PAGE: &str = r#"<table id="tor-tbl"><tbody>
<tr id="trs-tr-6512345" class="tCenter hl-tr" data-topic_id="6512345">
<td class="row4 med tLeft t-title-col tt"><div class="wbr t-title"><a data-topic_id="6512345" class="med tLink tt-text ts-text hl-tags bold" href="viewtopic.php?t=6512345">Ubuntu 26.04 LTS <b>Desktop</b> [amd64]</a></div></td>
<td class="row4 small nowrap tor-size" data-ts_text="6442450944"><a class="small tr-dl dl-stub" href="dl.php?t=6512345">6&nbsp;GB ↓</a></td>
<td class="row4 nowrap" data-ts_text="15"><b class="seedmed">15</b></td>
<td class="row4 leechmed bold" title="Личи">3</td>
<td class="row4 small nowrap" style="padding: 1px 3px 2px;" data-ts_text="1779000000"><p>21-Май-26</p></td>
</tr>
<tr id="trs-tr-1" class="tCenter hl-tr"><td>no link here</td></tr>
</tbody></table>"#;

    #[test]
    fn redirects_stay_on_the_site_over_https() {
        let p = &get("rutor").unwrap();
        let ok = |s: &str| allowed_redirect(p, &url::Url::parse(s).unwrap());
        assert!(ok("https://rutor.info/search/0/0/000/0/x"));
        assert!(ok("https://www.rutor.info/"));
        assert!(ok("https://RUTOR.info/"));
        assert!(!ok("http://rutor.info/"));
        assert!(!ok("https://rutor.info:8443/"));
        assert!(!ok("https://evilrutor.info/"));
        assert!(!ok("https://rutor.info.example.com/"));
        assert!(!ok("https://example.com/rutor.info"));
    }

    #[test]
    fn reads_rutracker_rows() {
        let r = parse_rutracker(RUTRACKER_PAGE);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].title, "Ubuntu 26.04 LTS Desktop [amd64]");
        assert_eq!(
            r[0].download,
            "https://rutracker.org/forum/dl.php?t=6512345"
        );
        assert_eq!(r[0].size, Some(6442450944));
        assert_eq!(r[0].seeders, Some(15));
        assert_eq!(r[0].leechers, Some(3));
        assert_eq!(r[0].published.as_deref(), Some("2026-05-17"));
        assert!(has_results_table(&RUTRACKER, RUTRACKER_PAGE));
    }

    #[test]
    fn reads_nnmclub_rows() {
        let page = r#"<table class="forumline tablesorter"><tr class="prow1"><td><a class="gen" href="tracker.php?c=14">Linux</a></td>
<td><a class="genmed topictitle" href="viewtopic.php?t=1234567"><b>Fedora 45 Workstation</b></a></td>
<td><a href="download.php?id=7654321" rel="nofollow"><img src="dl.gif"></a></td>
<td class="gensmall"><u>2147483648</u> 2 GB</td>
<td class="seedmed"><b>42</b></td><td class="leechmed"><b>7</b></td>
<td class="gensmall"><u>1779000000</u> 17-05-2026</td></tr></table>"#;
        let r = parse_nnmclub(page);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].title, "Fedora 45 Workstation");
        assert_eq!(
            r[0].download,
            "https://nnmclub.to/forum/download.php?id=7654321"
        );
        assert_eq!(r[0].size, Some(2147483648));
        assert_eq!(r[0].seeders, Some(42));
        assert_eq!(r[0].leechers, Some(7));
        assert_eq!(r[0].published.as_deref(), Some("2026-05-17"));
    }

    #[test]
    fn reads_rutor_rows() {
        let page = r#"<div id="index"><table><tr class="gai"><td>17&nbsp;Май&nbsp;26</td><td><a class="downgif" href="/download/111"><img src="dl.gif"></a><a href="magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&amp;dn=rutor.info"><img src="m.png"></a>
<a href="/torrent/111/debian-13">Debian 13 DVD</a></td><td align="right">4.10&nbsp;GB</td><td align="center"><span class="green"><img src="up.gif">&nbsp;25</span>&nbsp;<span class="red">&nbsp;2</span></td></tr></table></div>"#;
        let r = parse_rutor(page);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].title, "Debian 13 DVD");
        assert!(r[0]
            .download
            .starts_with("magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn="));
        assert_eq!(r[0].size, Some((4.10 * (1u64 << 30) as f64) as u64));
        assert_eq!(r[0].seeders, Some(25));
        assert_eq!(r[0].leechers, Some(2));
        assert_eq!(r[0].published.as_deref(), Some("2026-05-17"));
    }

    #[test]
    fn urls_and_allowed_requests() {
        assert_eq!(
            search_url(&RUTRACKER, "Привет"),
            "https://rutracker.org/forum/tracker.php?nm=%CF%F0%E8%E2%E5%F2"
        );
        assert_eq!(
            search_url(&RUTOR, "debian 13"),
            "https://rutor.info/search/0/0/100/2/debian%2013"
        );
        assert!(allowed(
            &RUTRACKER,
            "search",
            "https://rutracker.org/forum/tracker.php?nm=x"
        ));
        assert!(allowed(
            &RUTRACKER,
            "torrent",
            "https://rutracker.org/forum/dl.php?t=1"
        ));
        assert!(!allowed(
            &RUTRACKER,
            "torrent",
            "https://rutracker.org/forum/posting.php?t=1"
        ));
        assert!(!allowed(
            &RUTRACKER,
            "search",
            "https://evil.example/forum/tracker.php"
        ));
        assert!(!allowed(
            &RUTRACKER,
            "search",
            "http://rutracker.org/forum/tracker.php"
        ));
        assert!(allowed(
            &NNMCLUB,
            "torrent",
            "https://nnmclub.to/forum/download.php?id=5"
        ));
        assert!(!allowed(
            &NNMCLUB,
            "torrent",
            "https://nnmclub.to/forum/dl.php?t=5"
        ));
    }

    #[test]
    fn decodes_windows_1251_pages() {
        let (bytes, _, _) = encoding_rs::WINDOWS_1251.encode("Раздачи");
        assert_eq!(
            decode(&RUTRACKER, &bytes, Some("text/html; charset=windows-1251")),
            "Раздачи"
        );
        assert_eq!(decode(&RUTRACKER, &bytes, None), "Раздачи");
        assert_eq!(
            decode(
                &RUTRACKER,
                "Раздачи".as_bytes(),
                Some("text/html; charset=UTF-8")
            ),
            "Раздачи"
        );
    }

    #[test]
    fn tells_access_states_apart() {
        assert_eq!(
            classify(
                &RUTRACKER,
                403,
                "https://rutracker.org/forum/index.php",
                Some("challenge"),
                ""
            )
            .0,
            "challenge"
        );
        assert_eq!(
            classify(&RUTRACKER, 503, "", None, "<title>Just a moment...</title>").0,
            "challenge"
        );
        assert_eq!(classify(&RUTRACKER, 429, "", None, "").0, "limited");
        assert_eq!(
            classify(
                &RUTRACKER,
                200,
                "https://rutracker.org/forum/login.php?redirect=tracker.php",
                None,
                ""
            )
            .0,
            "signin"
        );
        assert_eq!(
            classify(
                &RUTRACKER,
                200,
                "https://rutracker.org/forum/index.php",
                None,
                "<a id=\"logged-in-username\">me</a>"
            )
            .0,
            "ready"
        );
        assert_eq!(
            classify(
                &RUTRACKER,
                200,
                "https://rutracker.org/forum/index.php",
                None,
                "<form>guest</form>"
            )
            .0,
            "signin"
        );
        assert_eq!(
            classify(&RUTOR, 200, "https://rutor.info/", None, "").0,
            "ready"
        );
    }
}
