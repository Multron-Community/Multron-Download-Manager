use std::sync::Arc;

use aes::cipher::{BlockDecrypt, KeyInit, KeyIvInit, StreamCipher, StreamCipherSeek};
use aes::Aes128;
use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use reqwest::header::CONTENT_TYPE;
use reqwest::Client;
use serde_json::Value;
use url::Url;

use crate::engine::ChunkTransform;

pub struct Resolved {
    pub url: String,
    pub filename: Option<String>,
    pub size: Option<u64>,
    pub transform: Option<Arc<dyn ChunkTransform>>,
    pub service: Option<&'static str>,
}

impl Resolved {
    pub(crate) fn direct(url: impl Into<String>, service: Option<&'static str>) -> Self {
        Self {
            url: url.into(),
            filename: None,
            size: None,
            transform: None,
            service,
        }
    }
}

pub fn service_name(url: &str) -> Option<&'static str> {
    let parsed = Url::parse(url).ok()?;
    let host = parsed.host_str()?.trim_start_matches("www.");
    match host {
        "drive.google.com" | "docs.google.com" | "drive.usercontent.google.com" => {
            Some("Google Drive")
        }
        "mega.nz" | "mega.co.nz" | "mega.io" => Some("MEGA"),
        "dropbox.com" | "dl.dropboxusercontent.com" => Some("Dropbox"),
        "mediafire.com" => Some("MediaFire"),
        "pixeldrain.com" => Some("Pixeldrain"),
        "github.com" => Some("GitHub"),
        _ => None,
    }
}

pub async fn resolve(client: &Client, url: &str) -> Result<Resolved> {
    let Ok(parsed) = Url::parse(url) else {
        return Ok(Resolved::direct(url, None));
    };
    let host = parsed
        .host_str()
        .unwrap_or_default()
        .trim_start_matches("www.")
        .to_string();
    match host.as_str() {
        "mega.nz" | "mega.co.nz" | "mega.io" => resolve_mega(client, &parsed).await,
        "drive.google.com" | "docs.google.com" => resolve_google(client, &parsed).await,
        "dropbox.com" => {
            let mut u = parsed.clone();
            let pairs: Vec<(String, String)> = parsed
                .query_pairs()
                .filter(|(k, _)| k != "dl")
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            u.query_pairs_mut()
                .clear()
                .extend_pairs(pairs)
                .append_pair("dl", "1");
            Ok(Resolved::direct(u.to_string(), Some("Dropbox")))
        }
        "pixeldrain.com" => {
            let segs: Vec<&str> = parsed
                .path_segments()
                .map(|s| s.collect())
                .unwrap_or_default();
            match segs.as_slice() {
                ["u", id, ..] | ["api", "file", id, ..] => Ok(Resolved::direct(
                    format!("https://pixeldrain.com/api/file/{id}?download"),
                    Some("Pixeldrain"),
                )),
                _ => Ok(Resolved::direct(url, Some("Pixeldrain"))),
            }
        }
        "github.com" => {
            let segs: Vec<&str> = parsed
                .path_segments()
                .map(|s| s.collect())
                .unwrap_or_default();
            if segs.len() > 4 && segs[2] == "blob" {
                let raw = format!(
                    "https://raw.githubusercontent.com/{}/{}/{}",
                    segs[0],
                    segs[1],
                    segs[3..].join("/")
                );
                return Ok(Resolved::direct(raw, Some("GitHub")));
            }
            Ok(Resolved::direct(url, None))
        }
        "mediafire.com" => resolve_mediafire(client, url).await,
        _ => Ok(Resolved::direct(url, None)),
    }
}

fn google_file_id(url: &Url) -> Option<String> {
    let segs: Vec<&str> = url.path_segments().map(|s| s.collect()).unwrap_or_default();
    if let Some(pos) = segs.iter().position(|s| *s == "d") {
        if let Some(id) = segs.get(pos + 1) {
            return Some(id.to_string());
        }
    }
    url.query_pairs()
        .find(|(k, _)| k == "id")
        .map(|(_, v)| v.into_owned())
}

async fn resolve_google(client: &Client, url: &Url) -> Result<Resolved> {
    let Some(id) = google_file_id(url) else {
        return Ok(Resolved::direct(url.as_str(), Some("Google Drive")));
    };
    let path = url.path();
    let export = if path.starts_with("/document/") {
        Some(("document", "docx"))
    } else if path.starts_with("/spreadsheets/") {
        Some(("spreadsheets", "xlsx"))
    } else if path.starts_with("/presentation/") {
        Some(("presentation", "pptx"))
    } else {
        None
    };
    if let Some((kind, fmt)) = export {
        return Ok(Resolved::direct(
            format!("https://docs.google.com/{kind}/d/{id}/export?format={fmt}"),
            Some("Google Drive"),
        ));
    }

    let direct =
        format!("https://drive.usercontent.google.com/download?id={id}&export=download&confirm=t");
    let resp = client.get(&direct).send().await?;
    let is_html = resp
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.starts_with("text/html"))
        .unwrap_or(false);
    if !is_html {
        drop(resp);
        return Ok(Resolved::direct(direct, Some("Google Drive")));
    }
    let html = crate::util::limited_text(resp, crate::util::MAX_PAGE)
        .await
        .unwrap_or_default();
    if let Some(form_url) = google_form_url(&html) {
        return Ok(Resolved::direct(form_url, Some("Google Drive")));
    }
    if html.contains("Quota exceeded") || html.contains("Too many users") {
        bail!("Google Drive: download quota exceeded for this file, try again later");
    }
    if html.contains("ServiceLogin") || html.contains("accounts.google.com") {
        bail!("Google Drive: this file is private. Use the browser extension so your session cookies are sent along");
    }
    Ok(Resolved::direct(direct, Some("Google Drive")))
}

fn google_form_url(html: &str) -> Option<String> {
    let form_start = html.find("id=\"download-form\"")?;
    let form_tag_start = html[..form_start].rfind("<form")?;
    let form_end = html[form_start..].find("</form>")? + form_start;
    let form = &html[form_tag_start..form_end];
    let action = attr(form, "action")?;
    let mut url = Url::parse(&html_unescape(&action)).ok()?;
    let mut rest = form;
    while let Some(i) = rest.find("<input") {
        let tag_end = rest[i..].find('>').map(|e| i + e).unwrap_or(rest.len());
        let tag = &rest[i..tag_end];
        if let (Some(name), Some(value)) = (attr(tag, "name"), attr(tag, "value")) {
            url.query_pairs_mut()
                .append_pair(&html_unescape(&name), &html_unescape(&value));
        }
        rest = &rest[tag_end..];
    }
    Some(url.to_string())
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let start = tag.find(&needle)? + needle.len();
    let end = tag[start..].find('"')? + start;
    Some(tag[start..end].to_string())
}

const PAGE_EXTENSIONS: &[&str] = &[
    "php", "html", "htm", "shtml", "asp", "aspx", "jsp", "cgi", "lua", "pl", "py",
];

fn file_like(name: &str) -> bool {
    match name.rsplit_once('.') {
        Some((stem, ext)) => {
            !stem.is_empty()
                && !ext.is_empty()
                && ext.len() <= 10
                && ext.chars().all(|c| c.is_ascii_alphanumeric())
                && !PAGE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
        }
        None => false,
    }
}

fn last_segment(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

fn percent_decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B")).as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_else(|| s.to_string())
}

fn path_name(url: &Url) -> String {
    percent_decode(last_segment(url.path()))
}

pub fn wanted_file_name(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    let from_path = path_name(&parsed);
    if file_like(&from_path) {
        return Some(from_path);
    }
    parsed.query_pairs().find_map(|(_, v)| {
        let name = last_segment(&v).to_string();
        file_like(&name).then_some(name)
    })
}

fn names_file(url: &Url, wanted: Option<&str>) -> bool {
    match wanted {
        Some(w) => {
            path_name(url).eq_ignore_ascii_case(w)
                || url
                    .query_pairs()
                    .any(|(_, v)| last_segment(&v).eq_ignore_ascii_case(w))
        }
        None => file_like(&path_name(url)),
    }
}

fn absolute_link(page: &Url, raw: &str) -> Option<Url> {
    let raw = html_unescape(raw.trim().trim_matches(|c| c == '\'' || c == '"'));
    let mut u = page.join(&raw).ok()?;
    u.set_fragment(None);
    let mut here = page.clone();
    here.set_fragment(None);
    (matches!(u.scheme(), "http" | "https") && u != here).then_some(u)
}

fn meta_refresh_target(html: &str) -> Option<String> {
    let tag = regex::Regex::new(r#"(?is)<meta[^>]*http-equiv\s*=\s*["']?refresh[^>]*>"#).ok()?;
    let content = regex::Regex::new(r#"(?is)content\s*=\s*("([^"]*)"|'([^']*)')"#).ok()?;
    let target = regex::Regex::new(r"(?is)url\s*=\s*(.+)$").ok()?;
    let found = tag.find_iter(html).find_map(|t| {
        let c = content.captures(t.as_str())?;
        let value = c.get(2).or_else(|| c.get(3))?.as_str();
        Some(target.captures(value)?.get(1)?.as_str().trim().to_string())
    });
    found
}

#[cfg(test)]
fn download_page_target(html: &str, page: &str, wanted: Option<&str>) -> Option<String> {
    download_page_targets(html, page, wanted).into_iter().next()
}

pub fn download_page_targets(html: &str, page: &str, wanted: Option<&str>) -> Vec<String> {
    let Ok(page) = Url::parse(page) else {
        return Vec::new();
    };
    let mut out: Vec<Url> = Vec::new();
    let mut push = |u: Url| {
        if !out.contains(&u) {
            out.push(u);
        }
    };
    if let Some(u) = meta_refresh_target(html).and_then(|t| absolute_link(&page, &t)) {
        if wanted.is_none() || names_file(&u, wanted) || file_like(&path_name(&u)) {
            push(u);
        }
    }
    let attr = |pattern: &str| regex::Regex::new(pattern).ok();
    if let Some(script) =
        attr(r#"(?i)location(?:\.href)?\s*(?:=|\.replace\(|\.assign\()\s*["']([^"']+)["']"#)
    {
        script
            .captures_iter(html)
            .filter_map(|c| absolute_link(&page, c.get(1)?.as_str()))
            .filter(|u| names_file(u, wanted))
            .for_each(&mut push);
    }
    if let Some(frame) = attr(r#"(?is)<iframe[^>]*\bsrc\s*=\s*("([^"]*)"|'([^']*)')"#) {
        frame
            .captures_iter(html)
            .filter_map(|c| absolute_link(&page, c.get(2).or_else(|| c.get(3))?.as_str()))
            .filter(|u| u.host_str() == page.host_str())
            .for_each(&mut push);
    }
    if wanted.is_some() {
        if let Some(href) = attr(r#"(?i)\bhref\s*=\s*("([^"]*)"|'([^']*)')"#) {
            let mut links: Vec<Url> = href
                .captures_iter(html)
                .filter_map(|c| absolute_link(&page, c.get(2).or_else(|| c.get(3))?.as_str()))
                .filter(|u| names_file(u, wanted))
                .collect();
            links.sort_by_key(|u| !file_like(&path_name(u)));
            links.into_iter().for_each(&mut push);
        }
    }
    out.into_iter().take(6).map(|u| u.to_string()).collect()
}

fn html_unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

async fn resolve_mediafire(client: &Client, url: &str) -> Result<Resolved> {
    let page = client.get(url).send().await?;
    let html = crate::util::limited_text(page, crate::util::MAX_PAGE).await?;
    if let Some(i) = html.find("data-scrambled-url=\"") {
        let start = i + "data-scrambled-url=\"".len();
        if let Some(end) = html[start..].find('"') {
            let decoded = base64::engine::general_purpose::STANDARD
                .decode(&html[start..start + end])
                .ok()
                .and_then(|b| String::from_utf8(b).ok());
            if let Some(link) = decoded {
                return Ok(Resolved::direct(link, Some("MediaFire")));
            }
        }
    }
    let button = html.find("id=\"downloadButton\"").unwrap_or(0);
    let link = html[button..]
        .find("href=\"https://download")
        .map(|i| button + i + "href=\"".len())
        .and_then(|start| html[start..].find('"').map(|end| &html[start..start + end]))
        .ok_or_else(|| anyhow!("MediaFire: could not find the download link on the page"))?;
    Ok(Resolved::direct(html_unescape(link), Some("MediaFire")))
}

fn mega_link(url: &Url) -> Option<(String, String)> {
    let fragment = url.fragment().unwrap_or_default();
    if let Some(rest) = fragment.strip_prefix('!') {
        let mut parts = rest.splitn(2, '!');
        let id = parts.next()?.to_string();
        let key = parts.next()?.to_string();
        return Some((id, key));
    }
    let segs: Vec<&str> = url.path_segments().map(|s| s.collect()).unwrap_or_default();
    if segs.first() == Some(&"file") {
        let id = segs.get(1)?.to_string();
        return Some((id, fragment.to_string()));
    }
    None
}

fn b64url(s: &str) -> Result<Vec<u8>> {
    let cleaned: String = s
        .trim()
        .trim_end_matches('=')
        .chars()
        .map(|c| match c {
            '+' => '-',
            '/' => '_',
            c => c,
        })
        .collect();
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(cleaned)
        .context("invalid base64 in MEGA link")
}

pub struct MegaCipher {
    key: [u8; 16],
    nonce: [u8; 8],
}

type Aes128Ctr = ctr::Ctr128BE<Aes128>;

impl ChunkTransform for MegaCipher {
    fn apply(&self, data: &mut [u8], offset: u64) {
        let mut iv = [0u8; 16];
        iv[..8].copy_from_slice(&self.nonce);
        let mut cipher = Aes128Ctr::new(&self.key.into(), &iv.into());
        cipher.seek(offset);
        cipher.apply_keystream(data);
    }
}

async fn resolve_mega(client: &Client, url: &Url) -> Result<Resolved> {
    let (id, key) = mega_link(url).ok_or_else(|| {
        anyhow!("unsupported MEGA link (only file links with a key are supported, folders are not)")
    })?;
    let raw = b64url(&key)?;
    if raw.len() != 32 {
        bail!("MEGA link key is incomplete");
    }
    let mut k = [0u8; 16];
    for i in 0..16 {
        k[i] = raw[i] ^ raw[i + 16];
    }
    let mut nonce = [0u8; 8];
    nonce.copy_from_slice(&raw[16..24]);

    let body = serde_json::json!([{ "a": "g", "g": 1, "ssl": 2, "p": id }]);
    let seq = crate::util::now_ms() % 1_000_000_000;
    let resp: Value = client
        .post(format!("https://g.api.mega.co.nz/cs?id={seq}"))
        .json(&body)
        .send()
        .await?
        .json()
        .await
        .context("unexpected answer from MEGA")?;
    let entry = match &resp {
        Value::Array(items) => items.first().cloned().unwrap_or(Value::Null),
        Value::Number(n) => bail!("MEGA error {n}"),
        other => other.clone(),
    };
    if let Some(code) = entry.as_i64() {
        bail!(match code {
            -9 => "MEGA: file not found or removed".to_string(),
            -11 => "MEGA: access denied".to_string(),
            -16 => "MEGA: file is blocked".to_string(),
            -17 | -18 => "MEGA: temporarily unavailable or transfer quota exceeded".to_string(),
            c => format!("MEGA error {c}"),
        });
    }
    let link = entry
        .get("g")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("MEGA did not return a download URL (transfer quota?)"))?
        .to_string();
    let size = entry.get("s").and_then(Value::as_u64);
    let filename = entry
        .get("at")
        .and_then(Value::as_str)
        .and_then(|at| mega_decrypt_attributes(at, &k).ok());
    Ok(Resolved {
        url: link,
        filename,
        size,
        transform: Some(Arc::new(MegaCipher { key: k, nonce })),
        service: Some("MEGA"),
    })
}

fn mega_decrypt_attributes(at: &str, key: &[u8; 16]) -> Result<String> {
    let mut data = b64url(at)?;
    if data.len() % 16 != 0 {
        bail!("bad attribute length");
    }
    let cipher = Aes128::new(key.into());
    let mut prev = [0u8; 16];
    for block in data.chunks_mut(16) {
        let mut current = [0u8; 16];
        current.copy_from_slice(block);
        let ga = aes::Block::from_mut_slice(block);
        cipher.decrypt_block(ga);
        for (b, p) in block.iter_mut().zip(prev.iter()) {
            *b ^= p;
        }
        prev = current;
    }
    let text = String::from_utf8_lossy(&data);
    let json = text
        .strip_prefix("MEGA")
        .ok_or_else(|| anyhow!("wrong MEGA key"))?
        .trim_end_matches('\0');
    let v: Value = serde_json::from_str(json)?;
    v.get("n")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| anyhow!("no file name"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mega_links() {
        let u = Url::parse("https://mega.nz/file/AbCd1234#keykeykey").unwrap();
        assert_eq!(mega_link(&u), Some(("AbCd1234".into(), "keykeykey".into())));
        let u = Url::parse("https://mega.nz/#!AbCd1234!keykeykey").unwrap();
        assert_eq!(mega_link(&u), Some(("AbCd1234".into(), "keykeykey".into())));
    }

    #[test]
    fn mega_ctr_is_seekable() {
        let c = MegaCipher {
            key: [7; 16],
            nonce: [3; 8],
        };
        let mut whole = vec![0u8; 100];
        c.apply(&mut whole, 0);
        let mut tail = vec![0u8; 63];
        c.apply(&mut tail, 37);
        assert_eq!(&whole[37..], &tail[..]);
    }

    #[test]
    fn google_ids() {
        let u = Url::parse("https://drive.google.com/file/d/1AbC/view?usp=sharing").unwrap();
        assert_eq!(google_file_id(&u).as_deref(), Some("1AbC"));
        let u = Url::parse("https://drive.google.com/open?id=XYZ").unwrap();
        assert_eq!(google_file_id(&u).as_deref(), Some("XYZ"));
    }

    #[test]
    fn google_form() {
        let html = r#"<form id="download-form" action="https://drive.usercontent.google.com/download" method="get"><input type="hidden" name="id" value="abc"><input type="hidden" name="confirm" value="t"><input type="hidden" name="uuid" value="u-1"></form>"#;
        let url = google_form_url(html).unwrap();
        assert_eq!(
            url,
            "https://drive.usercontent.google.com/download?id=abc&confirm=t&uuid=u-1"
        );
    }

    #[test]
    fn follows_download_iframes_on_the_same_site() {
        let page = "https://www.gezginler.net/indir/i/1740/x64/";
        let html = r#"<a href="https://www.gezginler.net/indir/git.php?lid=1740&amp;x64=1&amp;token=abc">buraya tıklayın</a>
            <iframe src="https://ads.example.com/frame"></iframe>
            <iframe src="https://www.gezginler.net/indir/git.php?lid=1740&amp;x64=1&amp;token=abc" style="display:none"></iframe>"#;
        assert_eq!(wanted_file_name(page), None);
        assert_eq!(
            download_page_targets(html, page, None),
            vec!["https://www.gezginler.net/indir/git.php?lid=1740&x64=1&token=abc".to_string()]
        );
        let softpedia = r#"<meta http-equiv="refresh" content="5; url=https://files2.codecguide.com/K-Lite_Codec_Pack_2020_Standard.exe">
            <script>function broken(){ location='https://www.softpedia.com/dyn-brokenlink.php?p=1'; }</script>"#;
        assert_eq!(
            download_page_target(
                softpedia,
                "https://www.softpedia.com/dyn-postdownload.php/2405/6b0d/354fe/0/1",
                None
            )
            .as_deref(),
            Some("https://files2.codecguide.com/K-Lite_Codec_Pack_2020_Standard.exe")
        );
    }

    #[test]
    fn finds_the_file_behind_download_pages() {
        let vlc = "https://get.videolan.org/vlc/3.0.24/win64/vlc-3.0.24-win64.exe";
        assert_eq!(
            wanted_file_name(vlc).as_deref(),
            Some("vlc-3.0.24-win64.exe")
        );
        let html = r#"<meta http-equiv="refresh" content="5;URL='https://mirror.example.org/videolan/vlc/3.0.24/win64/vlc-3.0.24-win64.exe'" />
            <a href="https://other.example.org/videolan/vlc/3.0.24/win64/vlc-3.0.24-win64.exe">mirror</a>"#;
        assert_eq!(
            download_page_target(html, vlc, wanted_file_name(vlc).as_deref()).as_deref(),
            Some("https://mirror.example.org/videolan/vlc/3.0.24/win64/vlc-3.0.24-win64.exe")
        );

        let eclipse = "https://www.eclipse.org/downloads/download.php?file=/oomph/epp/R/eclipse-inst-jre-win64.exe";
        assert_eq!(
            wanted_file_name(eclipse).as_deref(),
            Some("eclipse-inst-jre-win64.exe")
        );
        let first = r#"<a href="/">Home</a><a href="download.php?file=/oomph/epp/R/eclipse-inst-jre-win64.exe&amp;mirror_id=1324">Download</a>"#;
        assert_eq!(
            download_page_target(first, eclipse, Some("eclipse-inst-jre-win64.exe")).as_deref(),
            Some("https://www.eclipse.org/downloads/download.php?file=/oomph/epp/R/eclipse-inst-jre-win64.exe&mirror_id=1324")
        );
        let second = r#"<META HTTP-EQUIV="Refresh" CONTENT="0;URL=https://mirror.example.de/eclipse//oomph/epp/R/eclipse-inst-jre-win64.exe">"#;
        assert_eq!(
            download_page_target(
                second,
                "https://www.eclipse.org/downloads/download.php?file=/x&mirror_id=1",
                Some("eclipse-inst-jre-win64.exe")
            )
            .as_deref(),
            Some("https://mirror.example.de/eclipse//oomph/epp/R/eclipse-inst-jre-win64.exe")
        );

        let apache = "https://www.apache.org/dyn/closer.lua/maven/apache-maven-3.9.11-bin.zip";
        let page = r#"<a href="https://www.apache.org/">ASF</a><a href="https://dlcdn.apache.org/maven/apache-maven-3.9.11-bin.zip">link</a>"#;
        assert_eq!(
            download_page_target(page, apache, wanted_file_name(apache).as_deref()).as_deref(),
            Some("https://dlcdn.apache.org/maven/apache-maven-3.9.11-bin.zip")
        );

        let js = r#"<script>setTimeout(function(){ window.location.href = "/files/tool-2.1.msi"; }, 3000)</script>"#;
        assert_eq!(
            download_page_target(
                js,
                "https://example.org/get/tool-2.1.msi",
                Some("tool-2.1.msi")
            )
            .as_deref(),
            Some("https://example.org/files/tool-2.1.msi")
        );

        assert_eq!(wanted_file_name("https://example.org/watch?v=abc"), None);
        assert_eq!(wanted_file_name("https://example.org/index.php"), None);
        let sf = r#"<meta http-equiv="refresh" content="360"><a href="/">x</a>"#;
        assert_eq!(
            download_page_target(sf, "https://example.org/a/b/download", None),
            None
        );
        let unrelated = r#"<a href="https://example.org/other-file.exe">other</a>"#;
        assert_eq!(
            download_page_target(unrelated, vlc, Some("vlc-3.0.24-win64.exe")),
            None
        );
    }
}
