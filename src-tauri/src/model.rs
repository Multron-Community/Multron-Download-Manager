use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Queued,
    Active,
    Paused,
    Completed,
    Failed,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Http,
    Media,
    Torrent,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Video,
    Music,
    Documents,
    Archives,
    Programs,
    Images,
    Other,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum HashState {
    #[default]
    None,
    Pending,
    Verifying,
    Ok,
    Mismatch,
    Computed,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default)]
pub struct SegmentState {
    pub start: u64,
    pub end: u64,
    pub pos: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct MediaOptions {
    pub quality: String,
    #[serde(default)]
    pub playlist: bool,
    #[serde(default)]
    pub cookies_file: Option<String>,
    #[serde(default)]
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub partials: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stream: bool,
    #[serde(default, skip_serializing_if = "first_copy")]
    pub copy: u32,
}

fn first_copy(copy: &u32) -> bool {
    *copy == 0
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TorrentFile {
    pub name: String,
    pub length: u64,
    pub included: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct TorrentOptions {
    #[serde(default)]
    pub info_hash: Option<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub torrent_file: Option<String>,
    #[serde(default)]
    pub only_files: Option<Vec<usize>>,
    #[serde(default)]
    pub files: Vec<TorrentFile>,
    #[serde(default)]
    pub uploaded: u64,
    #[serde(default)]
    pub trackers: Vec<String>,
    #[serde(default)]
    pub user_paused: bool,
    #[serde(default)]
    pub queued: bool,
    #[serde(default)]
    pub seed_done: bool,
    #[serde(default)]
    pub seed_override: bool,
    #[serde(default)]
    pub forced: bool,
    #[serde(default)]
    pub upload_limit: u64,
    #[serde(default)]
    pub sequential: bool,
    #[serde(default)]
    pub first_last: bool,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub renames: std::collections::BTreeMap<usize, String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub priorities: std::collections::BTreeMap<usize, u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_folder: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_when_done: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upload_slots: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub super_seed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<ShareLimit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_when: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_active: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_trackers: Vec<String>,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub active_ms: u64,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub seed_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_complete: Option<i64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_on: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_manage: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info_hash_v2: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_dht: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_pex: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_lsd: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_seeds: Option<Vec<String>>,
}

fn is_zero_u64(n: &u64) -> bool {
    *n == 0
}

fn is_zero_i8(n: &i8) -> bool {
    *n == 0
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ShareLimit {
    #[serde(default)]
    pub ratio: f64,
    #[serde(default)]
    pub minutes: u32,
    #[serde(default)]
    pub inactive_minutes: u32,
}

impl TorrentOptions {
    pub fn file_ranks(&self) -> Vec<u8> {
        if self.priorities.is_empty() {
            return Vec::new();
        }
        let mut ranks = vec![
            1u8;
            self.files
                .len()
                .max(self.priorities.keys().max().map_or(0, |k| k + 1))
        ];
        for (i, r) in &self.priorities {
            ranks[*i] = (*r).clamp(1, 3);
        }
        ranks
    }
}

impl TorrentOptions {
    pub fn piece_order(&self) -> u8 {
        let mut order = 0;
        if self.sequential {
            order |= librqbit::PIECE_ORDER_SEQUENTIAL;
        }
        if self.first_last {
            order |= librqbit::PIECE_ORDER_FIRST_LAST;
        }
        order
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRecord {
    pub id: String,
    pub kind: Kind,
    pub url: String,
    pub name: String,
    pub dir: String,
    pub category: Category,
    pub status: Status,
    #[serde(default)]
    pub total: Option<u64>,
    #[serde(default)]
    pub downloaded: u64,
    pub threads: u32,
    #[serde(default)]
    pub resumable: bool,
    #[serde(default)]
    pub segments: Vec<SegmentState>,
    pub created_at: i64,
    #[serde(default)]
    pub completed_at: Option<i64>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub referrer: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
    #[serde(default)]
    pub cookie_header: Option<String>,
    #[serde(default)]
    pub speed_limit: u64,
    #[serde(default)]
    pub scan_state: String,
    #[serde(default)]
    pub scan_detail: Option<String>,
    #[serde(default)]
    pub link_check: String,
    #[serde(default)]
    pub cloud_scanned_at: Option<i64>,
    #[serde(default)]
    pub quarantined: bool,
    #[serde(default)]
    pub type_mismatch: bool,
    #[serde(default)]
    pub later: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mirrors: Vec<String>,
    #[serde(default)]
    pub mirror_tries: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub signature: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_extract: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extract_with: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub login_user: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub login_secret: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub secrets_for: String,
    #[serde(default)]
    pub extract_state: String,
    #[serde(default)]
    pub extract_detail: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero_i8")]
    pub extract_breaks: i8,
    #[serde(default)]
    pub cloud_state: String,
    #[serde(default)]
    pub cloud_detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloud_before: Option<(String, Option<String>)>,
    #[serde(default)]
    pub queue_order: i64,
    #[serde(default, skip_serializing_if = "is_zero_i8")]
    pub priority: i8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_at: Option<i64>,
    #[serde(default)]
    pub media: Option<MediaOptions>,
    #[serde(default)]
    pub torrent: Option<TorrentOptions>,
    #[serde(default)]
    pub sha256_expected: Option<String>,
    #[serde(default)]
    pub sha256_actual: Option<String>,
    #[serde(default)]
    pub hash_state: HashState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive: Option<crate::remote_archive::Pick>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_override: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub link_gone: bool,
}

impl DownloadRecord {
    pub fn move_to(&mut self, url: String) -> String {
        let old = std::mem::replace(&mut self.url, url);
        if self.secrets_for.is_empty() {
            self.secrets_for = old.clone();
        }
        old
    }

    pub fn may_send_secrets(&self) -> bool {
        self.secrets_for.is_empty() || crate::engine::same_site(&self.secrets_for, &self.url)
    }

    pub fn queue_key(&self) -> (std::cmp::Reverse<i8>, i64) {
        (std::cmp::Reverse(self.priority), self.queue_order)
    }

    pub fn path(&self) -> std::path::PathBuf {
        let dir = std::path::Path::new(&self.dir);
        if self.kind == Kind::Torrent {
            dir.join(crate::torrent_paths::disk_relative(&self.name))
        } else {
            dir.join(&self.name)
        }
    }
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Live {
    #[serde(skip)]
    pub placed: bool,
    #[serde(skip)]
    pub adding: bool,
    #[serde(skip)]
    pub hash: Option<String>,
    #[serde(skip)]
    pub finished: bool,
    #[serde(skip)]
    pub rules_done: bool,
    pub speed: u64,
    pub server_ip: Option<String>,
    pub server_country: Option<String>,
    pub server_ms: Option<u32>,
    pub eta: Option<u64>,
    pub connections: u32,
    pub upload_speed: u64,
    pub peers: u32,
    pub seeds: u32,
    pub known_peers: u32,
    pub availability: Option<f64>,
    pub reannounce_at: Option<i64>,
    pub session_down: u64,
    pub session_up: u64,
    pub advice: Option<crate::torrent::SlowReason>,
    pub seeding: bool,
    pub phase: Option<String>,
    pub item_index: Option<u32>,
    pub item_count: Option<u32>,
    pub tool_name: Option<String>,
    pub tool_downloaded: u64,
    pub tool_total: Option<u64>,
    pub extract_done: u64,
    pub extract_total: u64,
    pub extract_files: u64,
    pub extract_files_total: u64,
    pub extract_file: Option<String>,
    pub extract_speed: u64,
    pub extract_eta: Option<u64>,
    pub extract_index: u32,
    pub extract_count: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewRef<'a> {
    #[serde(flatten)]
    pub record: &'a DownloadRecord,
    #[serde(flatten)]
    pub live: &'a Live,
    pub queue_pos: Option<u32>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DownloadView {
    #[serde(flatten)]
    pub record: DownloadRecord,
    #[serde(flatten)]
    pub live: Live,
    pub queue_pos: Option<u32>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BrowserCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    #[serde(default = "root_path")]
    pub path: String,
    #[serde(default)]
    pub secure: bool,
    #[serde(default)]
    pub http_only: bool,
    #[serde(default)]
    pub expiration_date: Option<f64>,
}

fn root_path() -> String {
    "/".into()
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct AddRequest {
    pub url: String,
    pub kind: Option<String>,
    pub dir: Option<String>,
    #[serde(skip)]
    pub exact_dir: bool,
    pub filename: Option<String>,
    pub threads: Option<u32>,
    pub quality: Option<String>,
    pub playlist: bool,
    pub referrer: Option<String>,
    pub user_agent: Option<String>,
    pub cookies: Vec<BrowserCookie>,
    pub start_paused: bool,
    pub speed_limit: Option<u64>,
    pub sha256: Option<String>,
    pub torrent_file: Option<String>,
    pub only_files: Option<Vec<usize>>,
    pub page_title: Option<String>,
    pub thumbnail: Option<String>,
    pub total: Option<u64>,
    pub info_hash: Option<String>,
    pub trackers: Vec<String>,
    pub allow_duplicate: bool,
    pub later: bool,
    pub mirrors: Vec<String>,
    pub tags: Vec<String>,
    pub login_user: Option<String>,
    pub login_password: Option<String>,
    pub remember_login: bool,
    pub audio_url: Option<String>,
    pub container: Option<String>,
    pub note: String,
    pub auto_extract: Option<bool>,
    pub extract_password: Option<String>,
    pub stream: bool,
    pub archive: Option<crate::remote_archive::Pick>,
    pub archive_folders: bool,
    pub browser_fallback: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Duplicate {
    pub id: String,
    pub name: String,
    pub status: Status,
    #[serde(default)]
    pub previous: bool,
    #[serde(default)]
    pub at: Option<i64>,
}

pub fn same_link(a: &str, b: &str) -> bool {
    let clean = |u: &str| {
        u.trim()
            .split('#')
            .next()
            .unwrap_or("")
            .trim_end_matches('/')
            .to_string()
    };
    let (a, b) = (clean(a), clean(b));
    !a.is_empty() && a.eq_ignore_ascii_case(&b)
}

pub fn link_path_is_torrent(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    let path = lower.split(['?', '#']).next().unwrap_or("");
    path.trim_end_matches('/').ends_with(".torrent")
}

pub fn is_torrent_file(content_type: Option<&str>, filename: Option<&str>) -> bool {
    content_type.is_some_and(|t| {
        t.split(';')
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case("application/x-bittorrent")
    }) || filename.is_some_and(|f| f.to_ascii_lowercase().ends_with(".torrent"))
}

pub fn detect_kind(url: &str) -> Kind {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with("magnet:") || link_path_is_torrent(&lower) {
        return Kind::Torrent;
    }
    if is_media_site(&lower) {
        return Kind::Media;
    }
    Kind::Http
}

const MEDIA_HOSTS: &[&str] = &[
    "youtube.com",
    "youtu.be",
    "music.youtube.com",
    "reddit.com",
    "redd.it",
    "v.redd.it",
    "instagram.com",
    "tiktok.com",
    "twitter.com",
    "x.com",
    "facebook.com",
    "fb.watch",
    "vimeo.com",
    "dailymotion.com",
    "twitch.tv",
    "soundcloud.com",
    "bilibili.com",
    "streamable.com",
    "bandcamp.com",
    "pinterest.com",
    "threads.net",
    "kick.com",
];

pub fn is_media_site(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host = host.trim_start_matches("www.").trim_start_matches("m.");
    MEDIA_HOSTS
        .iter()
        .any(|h| host == *h || host.ends_with(&format!(".{h}")))
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PageBatch {
    pub page_url: String,
    pub page_title: Option<String>,
    pub items: Vec<BatchItem>,
    pub user_agent: Option<String>,
    pub cookies: Vec<BrowserCookie>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct BatchItem {
    pub url: String,
    pub kind: String,
    pub media_type: String,
    pub name: Option<String>,
    pub filename: Option<String>,
    pub thumbnail: Option<String>,
    pub referrer: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ignored(
        sent: &serde_json::Value,
        read: &serde_json::Value,
        path: &str,
        out: &mut Vec<String>,
    ) {
        match (sent, read) {
            (serde_json::Value::Object(a), serde_json::Value::Object(b)) => {
                for (k, v) in a {
                    match b.get(k) {
                        Some(w) => ignored(v, w, &format!("{path}.{k}"), out),
                        None => out.push(format!("{path}.{k}")),
                    }
                }
            }
            (serde_json::Value::Array(a), serde_json::Value::Array(b)) => {
                for (i, v) in a.iter().enumerate() {
                    if let Some(w) = b.get(i) {
                        ignored(v, w, &format!("{path}[{i}]"), out);
                    }
                }
            }
            _ => {}
        }
    }

    #[test]
    fn the_extension_requests_are_read_by_the_app() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../scripts/extension-requests.json");
        let text = std::fs::read_to_string(&path).expect("scripts/extension-requests.json");
        let all: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&text).unwrap();
        assert!(all.len() >= 5, "{} scenarios", all.len());
        for (name, asked) in &all {
            let asked: crate::asked_once::Asked<serde_json::Value> =
                serde_json::from_value(asked.clone()).unwrap();
            assert!(asked.request_id.is_some(), "{name} has no id");
            let sent = &asked.request;
            let read = if sent.get("items").is_some() {
                let batch: PageBatch = serde_json::from_value(sent.clone())
                    .unwrap_or_else(|e| panic!("{name}: the app cannot read this batch: {e}"));
                assert!(
                    !batch.items.is_empty() && batch.items.iter().all(|i| !i.url.is_empty()),
                    "{name}"
                );
                serde_json::to_value(batch).unwrap()
            } else {
                let req: AddRequest = serde_json::from_value(sent.clone())
                    .unwrap_or_else(|e| panic!("{name}: the app cannot read this download: {e}"));
                assert!(!req.url.is_empty() && req.user_agent.is_some(), "{name}");
                serde_json::to_value(req).unwrap()
            };
            let mut lost = Vec::new();
            ignored(sent, &read, "", &mut lost);
            assert!(
                lost.is_empty(),
                "{name}: the extension sends fields the app ignores: {lost:?}"
            );
        }
    }

    #[test]
    fn recognizes_the_same_link() {
        assert!(same_link(
            "https://example.org/setup.exe",
            " https://EXAMPLE.org/setup.exe#top "
        ));
        assert!(same_link(
            "https://example.org/files/",
            "https://example.org/files"
        ));
        assert!(!same_link(
            "https://example.org/setup.exe",
            "https://example.org/setup.exe?v=2"
        ));
        assert!(!same_link("", ""));
    }

    #[test]
    fn kinds() {
        assert_eq!(detect_kind("magnet:?xt=urn:btih:abc"), Kind::Torrent);
        assert_eq!(
            detect_kind("https://www.youtube.com/watch?v=x"),
            Kind::Media
        );
        assert_eq!(
            detect_kind("https://old.reddit.com/r/a/comments/x"),
            Kind::Media
        );
        assert_eq!(detect_kind("https://example.com/a.zip"), Kind::Http);
        assert_eq!(detect_kind("https://example.com/a.torrent"), Kind::Torrent);
        assert_eq!(
            detect_kind(
                "https://cdn.discordapp.com/attachments/1/2/Film.torrent?ex=6a&is=69&hm=ab12&"
            ),
            Kind::Torrent
        );
        assert_eq!(
            detect_kind("https://example.com/a.torrent#top"),
            Kind::Torrent
        );
        assert_eq!(
            detect_kind("https://example.com/get?file=a.torrent"),
            Kind::Http,
            "only the path counts"
        );
        assert_eq!(
            detect_kind("https://cdn.discordapp.com/attachments/1/2/song.mp3?ex=6a&is=69&hm=ab12&"),
            Kind::Http
        );
    }

    #[test]
    fn torrent_files_are_known_by_type_or_name() {
        assert!(is_torrent_file(Some("application/x-bittorrent"), None));
        assert!(is_torrent_file(
            Some("Application/X-BitTorrent; charset=binary"),
            None
        ));
        assert!(is_torrent_file(
            Some("application/octet-stream"),
            Some("Film.TORRENT")
        ));
        assert!(!is_torrent_file(
            Some("application/octet-stream"),
            Some("song.mp3")
        ));
        assert!(!is_torrent_file(None, None));
    }
}
