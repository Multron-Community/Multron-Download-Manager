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
    #[serde(skip)]
    pub manifest_url: Option<String>,
    #[serde(skip)]
    pub signature_url: Option<String>,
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

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    body: Option<String>,
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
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

pub async fn check_app(client: &reqwest::Client) -> AppUpdate {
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
    )
    .await
}

pub async fn check_app_from(
    client: &reqwest::Client,
    api: &str,
    web: Option<&str>,
    current: &str,
) -> AppUpdate {
    let out = check_app_api(client, api, current).await;
    let Some(web) = web.filter(|_| out.error.is_some()) else {
        return out;
    };
    match check_app_web(client, web, current).await {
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

async fn check_app_web(
    client: &reqwest::Client,
    web: &str,
    current: &str,
) -> anyhow::Result<AppUpdate> {
    #[derive(Deserialize)]
    struct Manifest {
        files: std::collections::BTreeMap<String, String>,
    }
    let web = web.trim_end_matches('/');
    let tag = latest_tag_from_page(client, web).await?;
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
        published_at: None,
        assets,
    };
    Ok(from_release(release, current))
}

fn from_release(rel: Release, current: &str) -> AppUpdate {
    let mut out = AppUpdate {
        current: current.to_string(),
        ..Default::default()
    };
    out.has_update = match (parse_version(&rel.tag_name), parse_version(current)) {
        (Some(latest), Some(cur)) => latest > cur,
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

async fn check_app_api(client: &reqwest::Client, api: &str, current: &str) -> AppUpdate {
    let current = current.to_string();
    let mut out = AppUpdate {
        current: current.clone(),
        url: format!("https://github.com/{REPO}/releases"),
        ..Default::default()
    };
    let resp = client
        .get(api)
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
        Ok(r) => match r.json::<Release>().await {
            Ok(rel) => out = from_release(rel, &current),
            Err(e) => out.error = Some(e.to_string()),
        },
        Err(e) => out.error = Some(e.to_string()),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn falls_back_to_the_release_page_when_the_api_refuses() {
        use axum::{http::StatusCode, response::Redirect, routing::get};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let app = axum::Router::new()
            .route(
                "/api/latest",
                get(|| async { (StatusCode::FORBIDDEN, "API rate limit exceeded") }),
            )
            .route(
                "/repo/releases/latest",
                get(|| async { Redirect::temporary("/repo/releases/tag/v9.9.9") }),
            )
            .route("/repo/releases/tag/v9.9.9", get(|| async { "release page" }))
            .route(
                "/repo/releases/download/v9.9.9/update.json",
                get(|| async {
                    r#"{"name":"multron-download-manager","version":"9.9.9","files":{"Multron-Download-Manager-9.9.9-x64-Setup.exe":"aa","Multron.Download.Manager_9.9.9_amd64.deb":"bb"}}"#
                }),
            )
            .route(
                "/repo/raw/v9.9.9/release-notes/v9.9.9.md",
                get(|| async { "## Multron Download Manager v9.9.9" }),
            );
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = reqwest::Client::new();
        let api = format!("{base}/api/latest");
        let web = format!("{base}/repo");

        let only_api = check_app_from(&client, &api, None, "1.0.0").await;
        assert!(only_api.error.as_deref().is_some_and(|e| e.contains("403")));

        let info = check_app_from(&client, &api, Some(&web), "1.0.0").await;
        assert_eq!(info.error, None);
        assert!(info.has_update);
        assert_eq!(info.latest.as_deref(), Some("9.9.9"));
        assert_eq!(info.url, format!("{web}/releases/tag/v9.9.9"));
        assert_eq!(
            info.notes.as_deref(),
            Some("## Multron Download Manager v9.9.9")
        );
        assert_eq!(
            info.manifest_url,
            Some(format!("{web}/releases/download/v9.9.9/update.json"))
        );
        assert_eq!(
            info.signature_url,
            Some(format!("{web}/releases/download/v9.9.9/update.json.sig"))
        );
        if let Some(asset) = &info.asset {
            assert!(asset
                .browser_download_url
                .starts_with(&format!("{web}/releases/download/v9.9.9/")));
        }

        let same = check_app_from(&client, &api, Some(&web), "9.9.9").await;
        assert!(same.error.is_none() && !same.has_update);

        let lost = check_app_from(&client, &api, Some(&format!("{base}/missing")), "1.0.0").await;
        assert!(lost.error.as_deref().is_some_and(|e| e.contains("403")));
    }

    #[tokio::test]
    #[ignore]
    async fn live_reads_the_latest_release_from_the_release_page() {
        let client = reqwest::Client::builder()
            .user_agent(crate::settings::DEFAULT_USER_AGENT)
            .build()
            .unwrap();
        let web = format!("https://github.com/{REPO}");
        let info = check_app_web(&client, &web, "0.0.1").await.unwrap();
        println!("{:?} {:?} {:?}", info.latest, info.manifest_url, info.asset);
        assert!(info.has_update);
        let latest = info.latest.clone().unwrap();
        assert!(parse_version(&latest).is_some(), "{latest}");
        assert!(info
            .notes
            .as_deref()
            .is_some_and(|n| n.contains(&format!("v{latest}"))));
        let manifest = info.manifest_url.clone().unwrap();
        let signature = info.signature_url.clone().unwrap();
        for url in [&manifest, &signature] {
            client
                .get(url)
                .send()
                .await
                .and_then(|r| r.error_for_status())
                .unwrap_or_else(|e| panic!("{url}: {e}"));
        }
        if let Some(asset) = &info.asset {
            let resp = client
                .head(&asset.browser_download_url)
                .send()
                .await
                .and_then(|r| r.error_for_status());
            assert!(resp.is_ok(), "{}: {resp:?}", asset.browser_download_url);
        }
    }

    #[test]
    fn versions() {
        assert!(parse_version("v1.2.10").unwrap() > parse_version("1.2.9").unwrap());
        assert!(parse_version("nightly").is_none());
    }
}
