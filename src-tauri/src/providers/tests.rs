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
