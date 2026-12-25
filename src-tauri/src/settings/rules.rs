use super::*;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchSite {
    pub name: String,
    pub url: String,
    pub enabled: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct RssFeed {
    pub url: String,
    pub name: String,
    pub enabled: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct RssRule {
    pub name: String,
    pub enabled: bool,
    pub must_contain: String,
    pub must_not_contain: String,
    pub use_regex: bool,
    pub feeds: Vec<String>,
    pub save_dir: String,
    pub start_paused: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SidebarGroup {
    pub id: String,
    pub title: String,
    pub items: Vec<String>,
    pub collapsed: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SiteLimit {
    pub host: String,
    pub speed_kb: u64,
    pub max_connections: u32,
    pub enabled: bool,
}

impl Default for SiteLimit {
    fn default() -> Self {
        SiteLimit {
            host: String::new(),
            speed_kb: 0,
            max_connections: 0,
            enabled: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct DnsEntry {
    pub name: String,
    pub servers: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerException {
    pub host: String,
    pub connections: u32,
    pub enabled: bool,
}

impl Default for ServerException {
    fn default() -> Self {
        ServerException {
            host: String::new(),
            connections: DEFAULT_THREADS,
            enabled: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct FileRule {
    pub enabled: bool,
    pub field: String,
    pub pattern: String,
    pub action: String,
    pub target: String,
    #[serde(default = "downloads_only")]
    pub applies_to: String,
}

pub(super) fn downloads_only() -> String {
    "downloads".into()
}

impl FileRule {
    pub fn for_torrents(&self) -> bool {
        matches!(self.applies_to.as_str(), "torrents" | "all")
    }

    pub fn for_downloads(&self) -> bool {
        self.applies_to != "torrents"
    }
}

impl Default for FileRule {
    fn default() -> Self {
        FileRule {
            enabled: true,
            field: "ext".into(),
            pattern: String::new(),
            action: "move".into(),
            target: String::new(),
            applies_to: downloads_only(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SiteLogin {
    pub host: String,
    pub user: String,
    pub password: String,
    pub kind: String,
    pub subdomains: bool,
    pub enabled: bool,
}

impl Default for SiteLogin {
    fn default() -> Self {
        SiteLogin {
            host: String::new(),
            user: String::new(),
            password: String::new(),
            kind: "basic".into(),
            subdomains: true,
            enabled: true,
        }
    }
}

pub fn clean_host(input: &str) -> String {
    let t = input.trim().to_ascii_lowercase();
    let t = t.split_once("://").map(|(_, r)| r).unwrap_or(&t);
    let t = t.split(['/', '?', '#']).next().unwrap_or_default();
    let t = t.rsplit_once('@').map(|(_, h)| h).unwrap_or(t);
    t.trim_start_matches("www.")
        .trim_end_matches('.')
        .to_string()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SiteRule {
    pub enabled: bool,
    pub name: String,
    pub host: String,
    pub pattern: String,
    pub only_rule: bool,
    pub follow: bool,
    pub on_add: bool,
}

impl Default for SiteRule {
    fn default() -> Self {
        SiteRule {
            enabled: true,
            name: String::new(),
            host: String::new(),
            pattern: String::new(),
            only_rule: true,
            follow: false,
            on_add: false,
        }
    }
}

impl SiteRule {
    pub fn matches(&self, url: &str) -> bool {
        let host = clean_host(url);
        let want = self.host.trim_start_matches("*.");
        self.enabled
            && !want.is_empty()
            && !self.pattern.trim().is_empty()
            && (host == want || host.ends_with(&format!(".{want}")))
    }
}

impl SiteLogin {
    pub fn matches(&self, host: &str) -> bool {
        let host = clean_host(host);
        self.enabled
            && !self.host.is_empty()
            && (host == self.host
                || (self.subdomains && host.ends_with(&format!(".{}", self.host))))
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CustomCategory {
    pub name: String,
    pub extensions: Vec<String>,
    pub folder: String,
    pub icon: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<crate::model::ShareLimit>,
}

impl Settings {
    pub fn site_limit(&self, url: &str) -> Option<&SiteLimit> {
        let host = url::Url::parse(url).ok()?.host_str()?.to_string();
        let host = clean_host(&host);
        self.site_limits
            .iter()
            .find(|l| l.enabled && (host == l.host || host.ends_with(&format!(".{}", l.host))))
    }

    pub fn server_connections(&self, url: &str) -> Option<u32> {
        let host = url::Url::parse(url).ok()?.host_str()?.to_string();
        let host = clean_host(&host);
        self.server_exceptions
            .iter()
            .filter(|e| e.enabled && (host == e.host || host.ends_with(&format!(".{}", e.host))))
            .max_by_key(|e| e.host.len())
            .map(|e| e.connections)
    }

    pub fn site_rule(&self, url: &str) -> Option<&SiteRule> {
        self.site_rules.iter().find(|r| r.matches(url))
    }
}
