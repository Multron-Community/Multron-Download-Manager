use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 1;
pub const MAX_REQUEST_BYTES: usize = 256 * 1024;
const FORWARDED_HEADERS: [&str; 4] = ["accept", "cookie", "referer", "user-agent"];

pub fn header_allowed(name: &str) -> bool {
    FORWARDED_HEADERS
        .iter()
        .any(|h| h.eq_ignore_ascii_case(name.trim()))
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HelperRequest {
    pub version: u32,
    pub url: String,
    pub timeout_ms: u64,
    pub max_bytes: usize,
    #[serde(default)]
    pub headers: Vec<(String, String)>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HelperError {
    pub kind: String,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HelperResponse {
    pub version: u32,
    #[serde(default)]
    pub status: u16,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub cf_mitigated: Option<String>,
    #[serde(default)]
    pub retry_after: Option<String>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub error: Option<HelperError>,
}
