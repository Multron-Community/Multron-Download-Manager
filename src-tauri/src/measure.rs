use std::time::Duration;

use futures_util::StreamExt;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_RANGE, CONTENT_TYPE, RANGE};
use serde_json::Value;
use tokio::time::Instant;
use url::Url;

use crate::util;

const LOOKUPS: usize = 12;
const AT_ONCE: usize = 6;
const PATIENCE: Duration = Duration::from_secs(6);
const SAMPLES: usize = 5;
const PLAYLIST_MAX: usize = 4 << 20;
const PARTS_MAX: usize = 100_000;
const BIGGEST: u64 = 1 << 50;

#[derive(Debug, PartialEq)]
struct Part {
    url: Url,
    seconds: f64,
    bytes: Option<u64>,
}

struct Missing {
    index: usize,
    url: Url,
    headers: HeaderMap,
    playlist: bool,
}

fn missing(info: &Value) -> Vec<Missing> {
    let Some(formats) = info.get("formats").and_then(Value::as_array) else {
        return Vec::new();
    };
    let has_size = |f: &Value| {
        ["filesize", "filesize_approx"]
            .iter()
            .any(|k| f.get(k).and_then(Value::as_u64).is_some_and(|n| n > 0))
    };
    let codec_none = |f: &Value, k: &str| f.get(k).and_then(Value::as_str) == Some("none");
    formats
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, f)| !has_size(f) && !(codec_none(f, "vcodec") && codec_none(f, "acodec")))
        .filter_map(|(index, f)| {
            let playlist = match f.get("protocol").and_then(Value::as_str)? {
                "http" | "https" => false,
                "m3u8" | "m3u8_native" => true,
                _ => return None,
            };
            Some(Missing {
                index,
                url: Url::parse(f.get("url").and_then(Value::as_str)?).ok()?,
                headers: headers_of(f),
                playlist,
            })
        })
        .take(LOOKUPS)
        .collect()
}

fn headers_of(format: &Value) -> HeaderMap {
    format
        .get("http_headers")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(name, _)| !name.eq_ignore_ascii_case("accept-encoding"))
        .filter_map(|(name, value)| {
            Some((
                HeaderName::from_bytes(name.as_bytes()).ok()?,
                HeaderValue::from_str(value.as_str()?).ok()?,
            ))
        })
        .collect()
}

pub async fn fill_sizes(client: &reqwest::Client, page: &str, info: &mut Value) {
    if info.get("is_live").and_then(Value::as_bool) == Some(true) {
        return;
    }
    let missing = missing(info);
    if missing.is_empty() {
        return;
    }
    let local = util::leads_to_private_network(page).await;
    let until = Instant::now() + PATIENCE;
    let found: Vec<(usize, Option<(u64, bool)>)> = futures_util::stream::iter(missing)
        .map(|m| async move {
            let look = async {
                if m.playlist {
                    let bytes = playlist_length(client, &m.url, &m.headers, local).await?;
                    Some((bytes, false))
                } else {
                    let bytes = file_length(client, &m.url, &m.headers, local).await?;
                    Some((bytes, true))
                }
            };
            let length = tokio::time::timeout_at(until, look).await.ok().flatten();
            (m.index, length)
        })
        .buffer_unordered(AT_ONCE)
        .collect()
        .await;
    for (index, length) in found {
        let Some((bytes, exact)) = length.filter(|(bytes, _)| (1..BIGGEST).contains(bytes)) else {
            continue;
        };
        let key = if exact { "filesize" } else { "filesize_approx" };
        if let Some(format) = info["formats"][index].as_object_mut() {
            format.insert(key.into(), bytes.into());
        }
    }
}

async fn ask(
    client: &reqwest::Client,
    url: &Url,
    headers: &HeaderMap,
    local: bool,
    range: bool,
) -> Option<reqwest::Response> {
    if !matches!(url.scheme(), "http" | "https")
        || (!local && util::leads_to_private_network(url.as_str()).await)
    {
        return None;
    }
    let mut request = client.get(url.clone()).headers(headers.clone());
    if range {
        request = request.header(RANGE, "bytes=0-0");
    }
    let answer = request.send().await.ok()?;
    answer.status().is_success().then_some(answer)
}

async fn file_length(
    client: &reqwest::Client,
    url: &Url,
    headers: &HeaderMap,
    local: bool,
) -> Option<u64> {
    let answer = ask(client, url, headers, local, true).await?;
    let text = |name| answer.headers().get(name).and_then(|v| v.to_str().ok());
    if text(CONTENT_TYPE).is_some_and(|t| ["html", "json", "xml"].iter().any(|k| t.contains(k))) {
        return None;
    }
    if answer.status() == reqwest::StatusCode::PARTIAL_CONTENT {
        return total_of(text(CONTENT_RANGE)?);
    }
    answer.content_length()
}

fn total_of(content_range: &str) -> Option<u64> {
    content_range.rsplit_once('/')?.1.trim().parse().ok()
}

async fn playlist_length(
    client: &reqwest::Client,
    url: &Url,
    headers: &HeaderMap,
    local: bool,
) -> Option<u64> {
    let answer = ask(client, url, headers, local, false).await?;
    let base = answer.url().clone();
    let text = util::limited_text(answer, PLAYLIST_MAX).await.ok()?;
    let parts = parts_of(&base, &text)?;
    if parts.iter().all(|p| p.bytes.is_some()) {
        return total(&parts);
    }
    let samples: Vec<(f64, u64)> = futures_util::stream::iter(spread(parts.len(), SAMPLES))
        .map(|i| {
            let part = &parts[i];
            async move {
                let bytes = match part.bytes {
                    Some(bytes) => bytes,
                    None => file_length(client, &part.url, headers, local).await?,
                };
                Some((part.seconds, bytes))
            }
        })
        .buffer_unordered(SAMPLES)
        .filter_map(|sample| async move { sample })
        .collect()
        .await;
    estimate(parts.iter().map(|p| p.seconds).sum(), &samples)
}

fn total(parts: &[Part]) -> Option<u64> {
    parts
        .iter()
        .try_fold(0u64, |sum, p| sum.checked_add(p.bytes?))
        .filter(|n| *n < BIGGEST)
}

fn estimate(seconds: f64, samples: &[(f64, u64)]) -> Option<u64> {
    let time: f64 = samples.iter().map(|s| s.0).sum();
    let bytes: f64 = samples.iter().map(|s| s.1 as f64).sum();
    let total = bytes / time * seconds;
    (time > 0.0 && total >= 1.0 && total < BIGGEST as f64).then_some(total as u64)
}

fn spread(count: usize, samples: usize) -> Vec<usize> {
    if count <= samples {
        return (0..count).collect();
    }
    (0..samples)
        .map(|i| (2 * i + 1) * count / (2 * samples))
        .collect()
}

fn parts_of(base: &Url, text: &str) -> Option<Vec<Part>> {
    if !text.trim_start_matches('\u{feff}').starts_with("#EXTM3U")
        || text.contains("#EXT-X-STREAM-INF")
        || !text.contains("#EXT-X-ENDLIST")
    {
        return None;
    }
    let mut parts = Vec::new();
    let mut seconds = 0.0;
    let mut bytes = None;
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            seconds = rest
                .split(',')
                .next()
                .and_then(|n| n.trim().parse::<f64>().ok())
                .filter(|n| n.is_finite() && *n >= 0.0)
                .unwrap_or(0.0);
        } else if let Some(rest) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            bytes = rest.split('@').next().and_then(|n| n.trim().parse().ok());
        } else if !line.is_empty() && !line.starts_with('#') {
            if parts.len() == PARTS_MAX {
                return None;
            }
            parts.push(Part {
                url: base.join(line).ok()?,
                seconds,
                bytes: bytes.take(),
            });
            seconds = 0.0;
        }
    }
    (!parts.is_empty()).then_some(parts)
}

#[cfg(any(test, feature = "fuzzing"))]
pub fn read_untrusted(text: &str) {
    let base = Url::parse("https://cdn.example/v/list.m3u8").unwrap();
    if let Some(parts) = parts_of(&base, text) {
        assert!(parts.len() <= PARTS_MAX);
        assert!(total(&parts).is_none_or(|n| n < BIGGEST));
        let samples: Vec<_> = parts
            .iter()
            .take(SAMPLES)
            .map(|p| (p.seconds, p.bytes.unwrap_or(u64::MAX)))
            .collect();
        let seconds = parts.iter().map(|p| p.seconds).sum();
        assert!(estimate(seconds, &samples).is_none_or(|n| n < BIGGEST));
    }
    let _ = total_of(text);
}

#[cfg(test)]
mod tests;
