use serde::{Deserialize, Serialize};

pub const REPO: &str = "Multron-Community/Multron-Download-Manager";

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdate {
    pub current: String,
    pub latest: Option<String>,
    pub has_update: bool,
    pub url: String,
    pub notes: Option<String>,
    pub published_at: Option<String>,
    pub error: Option<String>,
    pub asset: Option<ReleaseAsset>,
    pub kind: Option<Kind>,
    pub held: Option<Held>,
    #[serde(skip)]
    pub manifest_url: Option<String>,
    #[serde(skip)]
    pub signature_url: Option<String>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Big,
    Small,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    Kind,
    Skipped,
    New,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Held {
    pub version: String,
    pub kind: Kind,
    pub why: Why,
    pub until: Option<i64>,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub only: Option<Kind>,
    pub wait_days: u32,
    pub skipped: String,
}

const LISTED: usize = 20;
const LARGEST_LIST: usize = 16 * 1024 * 1024;
const DAY_MS: i64 = 24 * 3600 * 1000;

impl Choice {
    pub fn from_settings(s: &crate::settings::Settings) -> Self {
        Self {
            only: match s.update_kinds.as_str() {
                "big" => Some(Kind::Big),
                "small" => Some(Kind::Small),
                _ => None,
            },
            wait_days: s.update_wait_days,
            skipped: s.skipped_update.trim_start_matches(['v', 'V']).to_string(),
        }
    }

    fn is_plain(&self) -> bool {
        *self == Self::default()
    }

    fn refuses(
        &self,
        version: &semver::Version,
        current: &semver::Version,
        published: Option<i64>,
        now: i64,
    ) -> Option<(Why, Option<i64>)> {
        if self.only.is_some_and(|k| k != kind_of(version, current)) {
            return Some((Why::Kind, None));
        }
        if !self.skipped.is_empty() && version.to_string() == self.skipped {
            return Some((Why::Skipped, None));
        }
        let ready = published? + i64::from(self.wait_days) * DAY_MS;
        (self.wait_days > 0 && ready > now).then_some((Why::New, Some(ready)))
    }

    pub fn allows(&self, version: &str, current: &str) -> bool {
        match (parse_version(version), parse_version(current)) {
            (Some(v), Some(c)) => self.refuses(&v, &c, None, 0).is_none(),
            _ => true,
        }
    }
}

fn kind_of(version: &semver::Version, current: &semver::Version) -> Kind {
    if (version.major, version.minor) == (current.major, current.minor) {
        Kind::Small
    } else {
        Kind::Big
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseAsset {
    pub name: String,
    #[serde(alias = "browser_download_url")]
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Deserialize, Default)]
struct Release {
    tag_name: String,
    html_url: String,
    body: Option<String>,
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

impl Release {
    fn published_ms(&self) -> Option<i64> {
        let at = self.published_at.as_deref()?;
        chrono::DateTime::parse_from_rfc3339(at)
            .ok()
            .map(|t| t.timestamp_millis())
    }
}

struct Pick {
    release: Option<Release>,
    held: Option<Held>,
}

fn choose(releases: Vec<Release>, current: &str, choice: &Choice, now: i64) -> Pick {
    let mut pick = Pick {
        release: None,
        held: None,
    };
    let Some(cur) = parse_version(current) else {
        return pick;
    };
    let mut newer: Vec<(semver::Version, Release)> = releases
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease)
        .filter_map(|r| Some((parse_version(&r.tag_name)?, r)))
        .filter(|(v, _)| *v > cur && v.pre.is_empty())
        .collect();
    newer.sort_by(|(a, _), (b, _)| b.cmp(a));
    for (version, release) in newer {
        match choice.refuses(&version, &cur, release.published_ms(), now) {
            None => {
                pick.release = Some(release);
                break;
            }
            Some((why, until)) => {
                if pick.held.is_none() {
                    pick.held = Some(Held {
                        kind: kind_of(&version, &cur),
                        version: version.to_string(),
                        why,
                        until,
                        url: release.html_url,
                    });
                }
            }
        }
    }
    pick
}

fn parse_version(v: &str) -> Option<semver::Version> {
    semver::Version::parse(v.trim().trim_start_matches(['v', 'V'])).ok()
}

fn releases_api() -> String {
    #[cfg(debug_assertions)]
    if let Some(url) = std::env::var("MULTRON_UPDATE_API")
        .ok()
        .filter(|u| !u.trim().is_empty())
    {
        return url;
    }
    format!("https://api.github.com/repos/{REPO}/releases/latest")
}

pub fn test_mode() -> bool {
    cfg!(debug_assertions) && std::env::var_os("MULTRON_UPDATE_API").is_some()
}

fn list_of(api: &str) -> Option<String> {
    api.strip_suffix("/latest")
        .map(|all| format!("{all}?per_page={LISTED}"))
}

pub async fn check_app(client: &reqwest::Client, choice: &Choice) -> AppUpdate {
    if crate::sandbox::distro_build() {
        return AppUpdate {
            current: env!("CARGO_PKG_VERSION").to_string(),
            url: format!("https://github.com/{REPO}/releases"),
            ..Default::default()
        };
    }
    let web = (!test_mode()).then(|| format!("https://github.com/{REPO}"));
    check_app_from(
        client,
        &releases_api(),
        web.as_deref(),
        env!("CARGO_PKG_VERSION"),
        choice,
    )
    .await
}

pub async fn check_app_from(
    client: &reqwest::Client,
    api: &str,
    web: Option<&str>,
    current: &str,
    choice: &Choice,
) -> AppUpdate {
    let out = check_app_api(client, api, current, choice).await;
    let Some(web) = web.filter(|_| out.error.is_some()) else {
        return out;
    };
    match check_app_web(client, web, current, choice).await {
        Ok(found) => found,
        Err(e) => {
            tracing::warn!(
                "the update check failed through the GitHub API and the release page: {e:#}"
            );
            out
        }
    }
}

pub async fn latest_tag_from_page(client: &reqwest::Client, web: &str) -> anyhow::Result<String> {
    let resp = client
        .get(format!("{}/releases/latest", web.trim_end_matches('/')))
        .send()
        .await?
        .error_for_status()?;
    let url = resp.url().clone();
    let mut parts = url
        .path_segments()
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    let tag = parts.pop().unwrap_or_default();
    if parts.last() != Some(&"tag") || tag.is_empty() {
        anyhow::bail!("the latest release page led to {url} instead of a release");
    }
    Ok(percent_encoding::percent_decode_str(tag)
        .decode_utf8_lossy()
        .into_owned())
}

fn releases_in_feed(feed: &str) -> Vec<Release> {
    let inside = |text: &str, from: &str, to: &str| -> Option<String> {
        let rest = &text[text.find(from)? + from.len()..];
        Some(rest[..rest.find(to)?].to_string())
    };
    feed.split("<entry>")
        .skip(1)
        .filter_map(|entry| {
            Some(Release {
                tag_name: inside(entry, "/releases/tag/", "\"")?,
                published_at: inside(entry, "<updated>", "</updated>"),
                ..Default::default()
            })
        })
        .collect()
}

fn nothing_new(current: &str, held: Option<Held>) -> AppUpdate {
    AppUpdate {
        current: current.to_string(),
        latest: Some(current.to_string()),
        url: format!("https://github.com/{REPO}/releases"),
        held,
        ..Default::default()
    }
}

async fn check_app_web(
    client: &reqwest::Client,
    web: &str,
    current: &str,
    choice: &Choice,
) -> anyhow::Result<AppUpdate> {
    #[derive(Deserialize)]
    struct Manifest {
        files: std::collections::BTreeMap<String, String>,
    }
    let web = web.trim_end_matches('/');
    let mut held = None;
    let mut published_at = None;
    let tag = if choice.is_plain() {
        latest_tag_from_page(client, web).await?
    } else {
        let feed = client
            .get(format!("{web}/releases.atom"))
            .send()
            .await?
            .error_for_status()?;
        let feed = crate::util::bytes_up_to(feed, LARGEST_LIST).await?;
        let pick = choose(
            releases_in_feed(&String::from_utf8_lossy(&feed)),
            current,
            choice,
            crate::util::now_ms(),
        );
        held = pick.held.map(|h| Held {
            url: format!("{web}/releases/tag/v{}", h.version),
            ..h
        });
        let Some(release) = pick.release else {
            return Ok(nothing_new(current, held));
        };
        published_at = release.published_at;
        release.tag_name
    };
    let download = format!("{web}/releases/download/{tag}");
    let manifest: Manifest = client
        .get(format!("{download}/{}", crate::selfupdate::MANIFEST_NAME))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let mut assets: Vec<ReleaseAsset> = manifest
        .files
        .into_keys()
        .map(|name| ReleaseAsset {
            browser_download_url: format!("{download}/{name}"),
            name,
            size: 0,
        })
        .collect();
    for name in [
        crate::selfupdate::MANIFEST_NAME,
        crate::selfupdate::SIGNATURE_NAME,
    ] {
        assets.push(ReleaseAsset {
            name: name.to_string(),
            browser_download_url: format!("{download}/{name}"),
            size: 0,
        });
    }
    let notes = match client
        .get(format!("{web}/raw/{tag}/release-notes/{tag}.md"))
        .send()
        .await
        .and_then(|r| r.error_for_status())
    {
        Ok(r) => r.text().await.ok(),
        Err(_) => None,
    };
    let release = Release {
        html_url: format!("{web}/releases/tag/{tag}"),
        tag_name: tag,
        body: notes,
        published_at,
        assets,
        ..Default::default()
    };
    Ok(AppUpdate {
        held,
        ..from_release(release, current)
    })
}

fn from_release(rel: Release, current: &str) -> AppUpdate {
    let mut out = AppUpdate {
        current: current.to_string(),
        ..Default::default()
    };
    out.has_update = match (parse_version(&rel.tag_name), parse_version(current)) {
        (Some(latest), Some(cur)) => {
            out.kind = (latest > cur).then(|| kind_of(&latest, &cur));
            latest > cur
        }
        _ => false,
    };
    out.latest = Some(rel.tag_name.trim_start_matches(['v', 'V']).to_string());
    out.url = rel.html_url;
    out.notes = rel.body;
    out.published_at = rel.published_at;
    out.asset = crate::selfupdate::pick_asset(&rel.assets).cloned();
    out.manifest_url = crate::selfupdate::asset_url(&rel.assets, crate::selfupdate::MANIFEST_NAME);
    out.signature_url =
        crate::selfupdate::asset_url(&rel.assets, crate::selfupdate::SIGNATURE_NAME);
    out
}

async fn check_app_api(
    client: &reqwest::Client,
    api: &str,
    current: &str,
    choice: &Choice,
) -> AppUpdate {
    let current = current.to_string();
    let mut out = AppUpdate {
        current: current.clone(),
        url: format!("https://github.com/{REPO}/releases"),
        ..Default::default()
    };
    let list = list_of(api).filter(|_| !choice.is_plain());
    let resp = client
        .get(list.as_deref().unwrap_or(api))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await;
    let resp = match resp {
        Ok(r) if r.status() == reqwest::StatusCode::NOT_FOUND => return out,
        Ok(r) => r,
        Err(e) => {
            out.error = Some(e.to_string());
            return out;
        }
    };
    match resp.error_for_status() {
        Ok(r) => match crate::util::bytes_up_to(r, LARGEST_LIST).await {
            Ok(body) if list.is_some() => match serde_json::from_slice::<Vec<Release>>(&body) {
                Ok(all) => {
                    let pick = choose(all, &current, choice, crate::util::now_ms());
                    out = match pick.release {
                        Some(rel) => AppUpdate {
                            held: pick.held,
                            ..from_release(rel, &current)
                        },
                        None => nothing_new(&current, pick.held),
                    };
                }
                Err(e) => out.error = Some(e.to_string()),
            },
            Ok(body) => match serde_json::from_slice::<Release>(&body) {
                Ok(rel) => out = from_release(rel, &current),
                Err(e) => out.error = Some(e.to_string()),
            },
            Err(e) => out.error = Some(e.to_string()),
        },
        Err(e) => out.error = Some(e.to_string()),
    }
    out
}

#[cfg(test)]
mod tests;
