use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use reqwest::header::{COOKIE, REFERER, USER_AGENT};
use serde::{Deserialize, Serialize};
use tauri_plugin_opener::OpenerExt;
use tokio_util::sync::CancellationToken;

use super::Manager;
use crate::model::{AddRequest, BrowserCookie};
use crate::torrent::TorrentSource;

const MEDIA: &[&str] = &[
    "mp4", "m4v", "mkv", "webm", "avi", "mov", "wmv", "flv", "ts", "m2ts", "mts", "mpg", "mpeg",
    "ogv", "3gp", "mp3", "flac", "m4a", "aac", "ogg", "opus", "wav",
];
const MAX_TORRENT_BYTES: usize = 16 << 20;
const JOB_LIFETIME: Duration = Duration::from_secs(6 * 3600);

#[derive(Default)]
pub struct PlaybackState {
    jobs: HashMap<String, Job>,
    grants: HashMap<String, Grant>,
}

#[derive(Clone, Debug)]
pub struct Grant {
    pub hash: String,
    pub file: usize,
}

struct Job {
    key: String,
    view: PlaybackView,
    cancel: CancellationToken,
    created: Instant,
    playlist: Option<PathBuf>,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackView {
    pub id: String,
    pub state: String,
    pub mode: String,
    pub title: String,
    pub files: Vec<MediaFile>,
    pub file: Option<usize>,
    pub url: Option<String>,
    pub download_id: Option<String>,
    pub reused: bool,
    pub opened: bool,
    pub error: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MediaFile {
    pub index: usize,
    pub name: String,
    pub size: u64,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackRequest {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub download_id: Option<String>,
    #[serde(default)]
    pub torrent_file: Option<String>,
    #[serde(default)]
    pub file: Option<usize>,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub cookies: Vec<BrowserCookie>,
    #[serde(default)]
    pub referrer: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
}

pub fn is_media(name: &str) -> bool {
    name.rsplit_once('.')
        .map(|(_, ext)| MEDIA.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn playlist_text(title: &str, url: &str) -> String {
    let title: String = title
        .chars()
        .map(|c| {
            if c == '\r' || c == '\n' || c == '\0' {
                ' '
            } else {
                c
            }
        })
        .collect();
    format!(
        "#EXTM3U\r\n#EXTENC: UTF-8\r\n#EXTINF:-1,{}\r\n{url}\r\n",
        title.trim()
    )
}

fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

impl Manager {
    pub fn playback_grant(&self, token: &str) -> Option<Grant> {
        self.playback.lock().grants.get(token).cloned()
    }

    pub fn playback_status(&self, id: &str) -> Option<PlaybackView> {
        self.playback.lock().jobs.get(id).map(|j| j.view.clone())
    }

    pub fn playback_cancel(&self, id: &str) {
        let mut st = self.playback.lock();
        if let Some(job) = st.jobs.get_mut(id) {
            job.cancel.cancel();
            if !matches!(job.view.state.as_str(), "ready" | "failed") {
                job.view.state = "cancelled".into();
            }
        }
    }

    pub fn playback_playlist(&self, id: &str) -> Option<PathBuf> {
        self.playback
            .lock()
            .jobs
            .get(id)
            .and_then(|j| j.playlist.clone())
    }

    pub fn playback_start(self: &Arc<Self>, req: PlaybackRequest) -> Result<PlaybackView> {
        let source = req.source.trim().to_string();
        if req.download_id.is_none()
            && req.torrent_file.is_none()
            && !looks_like_torrent_source(&source)
        {
            bail!("this link is not a magnet or torrent link");
        }
        let mode = match req.mode.as_str() {
            "browser" => "browser",
            "system" => "system",
            _ => "none",
        }
        .to_string();
        let key = format!(
            "{}|{}|{}|{:?}|{mode}",
            req.download_id.as_deref().unwrap_or(""),
            req.torrent_file.as_deref().unwrap_or(""),
            source,
            req.file
        );
        let reopen = {
            let mut st = self.playback.lock();
            st.jobs.retain(|_, j| j.created.elapsed() < JOB_LIFETIME);
            let existing = st
                .jobs
                .values()
                .find(|j| j.key == key && !matches!(j.view.state.as_str(), "failed" | "cancelled"))
                .map(|j| j.view.clone());
            if let Some(view) = existing {
                if view.state != "ready" || mode != "system" {
                    return Ok(view);
                }
                Some(view)
            } else {
                None
            }
        };
        if let Some(view) = reopen {
            let opened = self.open_playlist(&view.id).is_ok();
            let mut st = self.playback.lock();
            if let Some(job) = st.jobs.get_mut(&view.id) {
                job.view.opened = opened;
                return Ok(job.view.clone());
            }
            return Ok(view);
        }
        let id = new_id();
        let cancel = CancellationToken::new();
        let view = PlaybackView {
            id: id.clone(),
            state: "resolving".into(),
            mode,
            title: req.title.clone().unwrap_or_default(),
            ..Default::default()
        };
        self.playback.lock().jobs.insert(
            id.clone(),
            Job {
                key,
                view: view.clone(),
                cancel: cancel.clone(),
                created: Instant::now(),
                playlist: None,
            },
        );
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            let result = tokio::select! {
                r = this.run_playback(&id, req, &cancel) => r,
                _ = cancel.cancelled() => Ok(()),
            };
            if let Err(e) = result {
                this.update_job(&id, |v| {
                    if v.state != "cancelled" {
                        v.state = "failed".into();
                        v.error = Some(format!("{e:#}"));
                    }
                });
            }
        });
        Ok(view)
    }

    fn update_job(&self, id: &str, f: impl FnOnce(&mut PlaybackView)) {
        if let Some(job) = self.playback.lock().jobs.get_mut(id) {
            f(&mut job.view);
        }
    }

    async fn run_playback(
        self: &Arc<Self>,
        id: &str,
        req: PlaybackRequest,
        cancel: &CancellationToken,
    ) -> Result<()> {
        let engine = self.torrent_engine().await?;
        let source = req.source.trim().to_string();
        let (hash, all_files, existing, torrent_file) =
            if let Some(download) = req.download_id.clone() {
                let hash = self.torrent_hash(&download)?;
                (hash.clone(), engine.files(&hash), Some(download), None)
            } else {
                let torrent_file = match (&req.torrent_file, source.starts_with("magnet:")) {
                    (Some(f), _) => Some(PathBuf::from(f)),
                    (None, true) => None,
                    (None, false) => Some(self.fetch_torrent(&req).await?),
                };
                let src = match &torrent_file {
                    Some(f) => TorrentSource::File(f.clone()),
                    None => TorrentSource::Url(source.clone()),
                };
                let preview = engine.inspect(&src).await?;
                let existing = self
                    .entries
                    .lock()
                    .iter()
                    .find(|e| {
                        e.rec.torrent.as_ref().and_then(|t| t.info_hash.as_deref())
                            == Some(preview.info_hash.as_str())
                    })
                    .map(|e| e.rec.id.clone());
                if req.title.as_deref().unwrap_or("").is_empty() {
                    let name = preview.name.clone();
                    self.update_job(id, |v| v.title = name);
                }
                (
                    preview.info_hash.clone(),
                    preview.files,
                    existing,
                    torrent_file,
                )
            };
        if cancel.is_cancelled() {
            return Ok(());
        }
        let mut media: Vec<MediaFile> = all_files
            .iter()
            .enumerate()
            .filter(|(_, f)| is_media(&f.name))
            .map(|(index, f)| MediaFile {
                index,
                name: f.name.clone(),
                size: f.length,
            })
            .collect();
        if media.is_empty() {
            bail!("this torrent has no video or audio file");
        }
        media.sort_by_key(|m| std::cmp::Reverse(m.size));
        let pick = match req.file {
            Some(f) if media.iter().any(|m| m.index == f) => f,
            Some(_) => bail!("the selected file is not a video or audio file"),
            None if media.len() == 1 => media[0].index,
            None => {
                self.update_job(id, |v| {
                    v.state = "choose".into();
                    v.files = media;
                });
                return Ok(());
            }
        };
        let name = all_files
            .get(pick)
            .map(|f| f.name.clone())
            .unwrap_or_default();
        self.update_job(id, |v| {
            v.state = "adding".into();
            v.files = media.clone();
            v.file = Some(pick);
            if v.title.is_empty() {
                v.title = name.clone();
            }
        });
        let download_id = match existing {
            Some(download) => {
                let rec = self.record(&download)?;
                if let Some(only) = rec.torrent.as_ref().and_then(|t| t.only_files.clone()) {
                    if !only.contains(&pick) {
                        let mut files = only;
                        files.push(pick);
                        self.torrent_set_files(&download, files).await?;
                    }
                }
                if matches!(
                    rec.status,
                    crate::model::Status::Paused | crate::model::Status::Queued
                ) {
                    self.resume(&download).await?;
                }
                self.update_job(id, |v| v.reused = true);
                download
            }
            None => {
                self.add(AddRequest {
                    url: if source.is_empty() {
                        name.clone()
                    } else {
                        source.clone()
                    },
                    kind: Some("torrent".into()),
                    torrent_file: torrent_file.map(|p| p.to_string_lossy().into_owned()),
                    info_hash: Some(hash.clone()),
                    only_files: Some(vec![pick]),
                    page_title: req.title.clone(),
                    allow_duplicate: true,
                    ..Default::default()
                })
                .await?
            }
        };
        self.update_job(id, |v| v.download_id = Some(download_id.clone()));
        let deadline = Instant::now() + Duration::from_secs(120);
        while engine.handle(&hash).is_none() {
            if cancel.is_cancelled() {
                return Ok(());
            }
            if Instant::now() > deadline {
                bail!("the torrent did not start in time");
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let bridge = self.bridge.lock().clone();
        if !bridge.running {
            bail!("turn on the browser bridge (Settings → Browser Integration) to play files while they download");
        }
        let token = new_id();
        self.playback
            .lock()
            .grants
            .insert(token.clone(), Grant { hash, file: pick });
        let url = format!("http://127.0.0.1:{}/play/{token}", bridge.port);
        if cancel.is_cancelled() {
            return Ok(());
        }
        let mut mode = String::new();
        self.update_job(id, |v| {
            v.state = "ready".into();
            v.url = Some(url);
            mode = v.mode.clone();
        });
        if mode == "system" {
            let opened = self.open_playlist(id).is_ok();
            self.update_job(id, |v| v.opened = opened);
        }
        Ok(())
    }

    async fn fetch_torrent(&self, req: &PlaybackRequest) -> Result<PathBuf> {
        let bytes = fetch_torrent_bytes(
            &self.api_client,
            req.source.trim(),
            &req.cookies,
            req.referrer.as_deref(),
            req.user_agent.as_deref(),
        )
        .await?;
        let dir = self.paths.data.join("playback");
        std::fs::create_dir_all(&dir)?;
        let file = dir.join(format!("{}.torrent", new_id()));
        std::fs::write(&file, &bytes)?;
        Ok(file)
    }

    pub fn open_playlist(&self, id: &str) -> Result<()> {
        let view = self
            .playback_status(id)
            .ok_or_else(|| anyhow!("playback not found"))?;
        let url = view
            .url
            .clone()
            .ok_or_else(|| anyhow!("playback is not ready"))?;
        let dir = self.paths.data.join("playlists");
        std::fs::create_dir_all(&dir)?;
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let old = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age > Duration::from_secs(24 * 3600));
                if old {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        let path = dir.join(format!("{}.m3u", new_id()));
        std::fs::write(&path, playlist_text(&view.title, &url))
            .context("could not write the playlist")?;
        if let Some(job) = self.playback.lock().jobs.get_mut(id) {
            job.playlist = Some(path.clone());
        }
        self.app
            .opener()
            .open_path(path.to_string_lossy(), None::<&str>)
            .map_err(|e| anyhow!("no app is set to open .m3u playlists: {e}"))
    }
}

pub fn access_problem(
    status: u16,
    cf_mitigated: Option<&str>,
    retry_after: Option<&str>,
) -> Option<String> {
    if cf_mitigated.is_some_and(|v| v.eq_ignore_ascii_case("challenge")) {
        return Some("the site asks for a browser check. Open the site in your browser, complete the check, then try again".into());
    }
    match status {
        429 => Some(
            match retry_after.and_then(|r| r.trim().parse::<u64>().ok()) {
                Some(secs) => {
                    format!("the site limits requests right now. Try again in {secs} seconds")
                }
                None => "the site limits requests right now. Try again later".into(),
            },
        ),
        401 | 403 => Some(
            "the site refused the request. Sign in on the site in your browser, then try again"
                .into(),
        ),
        404 | 410 => Some("the torrent file was not found on the site".into()),
        s if s >= 400 => Some(format!("the site answered with HTTP {s}")),
        _ => None,
    }
}

pub async fn fetch_torrent_bytes(
    client: &reqwest::Client,
    url: &str,
    cookies: &[BrowserCookie],
    referrer: Option<&str>,
    user_agent: Option<&str>,
) -> Result<Vec<u8>> {
    let mut r = client.get(url);
    if let Some(cookie) = super::cookie_header(cookies, url) {
        r = r.header(COOKIE, cookie);
    }
    if let Some(referrer) = referrer.filter(|r| r.starts_with("http")) {
        r = r.header(REFERER, referrer);
    }
    if let Some(ua) = user_agent.filter(|u| !u.is_empty()) {
        r = r.header(USER_AGENT, ua);
    }
    let resp = r
        .send()
        .await
        .map_err(|e| anyhow!("could not reach the site: {e}"))?;
    let header = |name: &str| {
        resp.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    if let Some(problem) = access_problem(
        resp.status().as_u16(),
        header("cf-mitigated").as_deref(),
        header("retry-after").as_deref(),
    ) {
        bail!(problem);
    }
    let html = header("content-type").is_some_and(|t| t.to_ascii_lowercase().contains("text/html"));
    if resp
        .content_length()
        .is_some_and(|l| l as usize > MAX_TORRENT_BYTES)
    {
        bail!("the torrent file is too large");
    }
    let bytes = resp.bytes().await?;
    if bytes.len() > MAX_TORRENT_BYTES {
        bail!("the torrent file is too large");
    }
    if crate::trackers::Bencode::parse(&bytes).is_some_and(|b| b.get("info").is_some()) {
        return Ok(bytes.to_vec());
    }
    if html || bytes.trim_ascii_start().starts_with(b"<") {
        bail!("the site returned a page instead of a torrent file. Sign in on the site in your browser, then try again");
    }
    bail!("the link did not return a torrent file")
}

pub fn looks_like_torrent_source(s: &str) -> bool {
    let l = s.trim().to_ascii_lowercase();
    if l.starts_with("magnet:?") {
        return l.contains("xt=urn:btih:") || l.contains("xt=urn:btmh:");
    }
    let Ok(url) = url::Url::parse(s.trim()) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let path = url.path().to_ascii_lowercase();
    let query = url.query().unwrap_or("").to_ascii_lowercase();
    path.ends_with(".torrent")
        || (path.ends_with("/dl.php") && query.contains("t="))
        || (path.ends_with("/download.php") && (query.contains("id=") || query.contains("t=")))
        || path.contains("/torrent/download/")
        || path.contains("/download/torrent/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist_is_utf8_without_line_breaks_in_titles() {
        let text = playlist_text("Film\r\nİstanbul 日本\0", "http://127.0.0.1:6801/play/abc");
        assert_eq!(text, "#EXTM3U\r\n#EXTENC: UTF-8\r\n#EXTINF:-1,Film  İstanbul 日本\r\nhttp://127.0.0.1:6801/play/abc\r\n");
    }

    #[test]
    fn recognizes_torrent_links_only() {
        for ok in [
            "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=x",
            "https://example.com/files/ubuntu.iso.torrent",
            "https://rutracker.org/forum/dl.php?t=123456",
            "https://nnmclub.to/forum/download.php?id=98765",
            "https://archive.org/download/x/x_archive.torrent",
        ] {
            assert!(looks_like_torrent_source(ok), "{ok}");
        }
        for bad in [
            "magnet:?dn=no-hash",
            "https://example.com/video.mp4",
            "https://example.com/dl.php",
            "file:///C:/a.torrent",
            "ftp://example.com/a.torrent",
        ] {
            assert!(!looks_like_torrent_source(bad), "{bad}");
        }
    }

    #[test]
    fn access_problems_are_told_apart() {
        assert!(access_problem(403, Some("challenge"), None)
            .unwrap()
            .contains("browser check"));
        assert!(access_problem(429, None, Some("30"))
            .unwrap()
            .contains("30 seconds"));
        assert!(access_problem(429, None, None).unwrap().contains("later"));
        assert!(access_problem(403, None, None).unwrap().contains("Sign in"));
        assert!(access_problem(404, None, None)
            .unwrap()
            .contains("not found"));
        assert!(access_problem(200, None, None).is_none());
    }

    #[test]
    fn media_files_by_extension() {
        assert!(is_media("Movie.2026.MKV"));
        assert!(is_media("song.flac"));
        assert!(!is_media("readme.txt"));
        assert!(!is_media("noext"));
    }
}
