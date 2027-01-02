use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{anyhow, bail, Context, Result};
use futures_util::StreamExt;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

use crate::manager::Manager;
use crate::updates::{ReleaseAsset, REPO};

mod attempts;
mod fetch;
mod install;
mod manifest;
mod package;

pub use attempts::*;
pub use fetch::*;
pub use install::*;
pub use manifest::*;
pub use package::*;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyUpdate {
    pub version: String,
    pub path: PathBuf,
    #[serde(skip)]
    kind: PackageKind,
    #[serde(skip)]
    sha256: String,
}

const KEEP_PACKAGES: Duration = Duration::from_secs(7 * 24 * 3600);
fn private_dir(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn verify_ready(update: &ReadyUpdate) -> Result<()> {
    let actual = file_sha256(&update.path).context("the downloaded update is missing")?;
    if update.sha256.len() != 64 || !actual.eq_ignore_ascii_case(&update.sha256) {
        let _ = std::fs::remove_file(&update.path);
        bail!("the downloaded update was changed after it was verified, so it was not installed");
    }
    Ok(())
}

static READY: std::sync::Mutex<Option<ReadyUpdate>> = std::sync::Mutex::new(None);
static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static INSTALLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static RELAUNCHES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LATER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

struct Busy;

impl Busy {
    fn begin() -> Option<Self> {
        (!BUSY.swap(true, std::sync::atomic::Ordering::SeqCst)).then_some(Self)
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

pub fn relaunches() -> bool {
    RELAUNCHES.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn mandatory_later(app: &tauri::AppHandle) {
    LATER.store(true, std::sync::atomic::Ordering::SeqCst);
    set_mandatory(app, None);
}

fn later() -> bool {
    LATER.load(std::sync::atomic::Ordering::SeqCst)
}

pub const EVT_READY: &str = "app://update-ready";

pub const EVT_MANDATORY: &str = "app://mandatory-update";

#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MandatoryStatus {
    pub version: String,
    pub phase: String,
    pub error: Option<String>,
    pub asks_password: bool,
    pub page: String,
}

static MANDATORY: std::sync::Mutex<Option<MandatoryStatus>> = std::sync::Mutex::new(None);
static STARTUP_CHECKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn startup_check_done() {
    STARTUP_CHECKED.store(true, std::sync::atomic::Ordering::SeqCst);
}

pub async fn wait_for_startup_check() {
    for _ in 0..900 {
        if STARTUP_CHECKED.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

pub fn mandatory_status() -> Option<MandatoryStatus> {
    MANDATORY.lock().ok()?.clone()
}

fn set_mandatory(app: &tauri::AppHandle, status: Option<MandatoryStatus>) {
    use tauri::Emitter;
    if let Ok(mut m) = MANDATORY.lock() {
        *m = status.clone();
    }
    let _ = app.emit(EVT_MANDATORY, status);
}

pub async fn mandatory_update(app: &tauri::AppHandle, mgr: &std::sync::Arc<Manager>) {
    use std::sync::atomic::Ordering;
    let client = &mgr.api_client();
    LATER.store(false, Ordering::SeqCst);
    let choice = crate::updates::Choice::from_settings(&mgr.settings());
    let info = crate::updates::check_app(client, &choice).await;
    if info.error.is_some() || !info.has_update || info.asset.is_none() {
        return;
    }
    let version = info.latest.clone().unwrap_or_default();
    if install_paused(&version) {
        tracing::warn!("the update to {version} did not install twice; not trying again for now");
        set_mandatory(app, None);
        let mgr = mgr.clone();
        tauri::async_runtime::spawn(async move {
            crate::starting::window_ready().await;
            let text = mgr
                .word("The update to {version} could not be installed: {error}")
                .replace("{version}", &version)
                .replace("{error}", &releases_page());
            mgr.toast_with_page("warning", text, &releases_page());
        });
        return;
    }
    let show = |phase: &str, error: Option<String>| {
        if !later() {
            set_mandatory(
                app,
                Some(MandatoryStatus {
                    version: version.clone(),
                    phase: phase.into(),
                    error,
                    asks_password: asks_password(),
                    page: releases_page(),
                }),
            );
        }
    };
    let mut last_error = None;
    for attempt in 1..=3u64 {
        show("downloading", last_error.clone());
        match fetch_latest(app, client, &choice).await {
            Ok(Some(_)) => {
                if later() {
                    return;
                }
                show("installing", None);
                tokio::time::sleep(Duration::from_millis(900)).await;
                match install_and_exit(app, mgr, false).await {
                    Ok(true) => return,
                    Ok(false) => last_error = Some("the update could not be started".into()),
                    Err(e) => last_error = Some(format!("{e:#}")),
                }
            }
            Ok(None) => {
                set_mandatory(app, None);
                return;
            }
            Err(e) => last_error = Some(format!("{e:#}")),
        }
        tracing::warn!("mandatory update attempt {attempt} failed: {last_error:?}");
        tokio::time::sleep(Duration::from_secs(4 * attempt)).await;
    }
    show("failed", last_error);
}

pub async fn install_and_exit(
    app: &tauri::AppHandle,
    mgr: &std::sync::Arc<Manager>,
    force: bool,
) -> Result<bool> {
    if !installable(force)? || !crate::closing::begin() {
        return Ok(false);
    }
    crate::closing::save(mgr).await;
    match install_ready(true, force) {
        Ok(true) => {}
        other => {
            tracing::warn!("the update did not start, opening the app again: {other:?}");
            crate::closing::reopen_with(Vec::new());
        }
    }
    crate::closing::leave(app, 0);
    Ok(true)
}

fn installable(force: bool) -> Result<bool> {
    let Some(update) = ready() else {
        return Ok(false);
    };
    if !force && install_paused(&update.version) {
        return Ok(false);
    }
    if let Err(e) = verify_ready(&update) {
        if let Ok(mut r) = READY.lock() {
            *r = None;
        }
        return Err(e);
    }
    if update.kind == PackageKind::Dmg {
        install::mac_bundle(&crate::util::own_exe()?)?;
    }
    Ok(true)
}

fn update_dir(app: &tauri::AppHandle) -> Result<PathBuf> {
    use tauri::Manager as _;
    Ok(match crate::portable::data_dir() {
        Some(data) => data,
        None => app
            .path()
            .app_cache_dir()
            .context("no cache folder for the update")?,
    }
    .join("update"))
}

pub fn clean_up(app: &tauri::AppHandle) {
    if let Ok(dir) = update_dir(app) {
        remove_old_packages(&dir, SystemTime::now());
    }
}

fn remove_old_packages(dir: &Path, now: SystemTime) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > KEEP_PACKAGES));
        if !old || BUSY.load(std::sync::atomic::Ordering::SeqCst) {
            continue;
        }
        let path = entry.path();
        let _ = match entry.file_type().is_ok_and(|t| t.is_dir()) {
            true => std::fs::remove_dir_all(&path),
            false => std::fs::remove_file(&path),
        };
    }
}

pub fn ready() -> Option<ReadyUpdate> {
    READY.lock().ok()?.clone()
}

pub fn drop_refused(choice: &crate::updates::Choice) -> bool {
    let Ok(mut ready) = READY.lock() else {
        return false;
    };
    let refused = ready
        .as_ref()
        .is_some_and(|r| !choice.allows(&r.version, env!("CARGO_PKG_VERSION")));
    if refused {
        *ready = None;
    }
    refused
}

pub struct Policy<'a> {
    pub key: [u8; 32],
    pub current: &'a str,
    pub official_only: bool,
}

pub async fn prepare(
    client: &reqwest::Client,
    info: crate::updates::AppUpdate,
    policy: &Policy<'_>,
    dir: &Path,
    progress: impl FnMut(u64, Option<u64>, u64),
) -> Result<Option<ReadyUpdate>> {
    if let Some(e) = info.error {
        bail!("update check failed: {e}");
    }
    let Some(latest) = info.latest.filter(|_| info.has_update) else {
        return Ok(None);
    };
    let asset = info.asset.ok_or_else(|| {
        anyhow!(
            "no update package for this system; download it from {}",
            releases_page()
        )
    })?;
    let (Some(manifest_url), Some(signature_url)) = (info.manifest_url, info.signature_url) else {
        bail!("the release is not signed, so the update cannot be verified");
    };
    if policy.official_only
        && ![&asset.browser_download_url, &manifest_url, &signature_url]
            .into_iter()
            .all(|u| trusted_url(u))
    {
        bail!("the update does not come from the official GitHub releases");
    }
    download(
        client,
        &latest,
        &asset,
        Some(Signed {
            manifest_url: &manifest_url,
            signature_url: &signature_url,
            key: policy.key,
            current: policy.current,
        }),
        dir,
        progress,
    )
    .await
    .map(Some)
}

pub async fn fetch_latest(
    app: &tauri::AppHandle,
    client: &reqwest::Client,
    choice: &crate::updates::Choice,
) -> Result<Option<ReadyUpdate>> {
    use tauri::{Emitter, Manager as _};
    let wanted = || {
        let mgr = app.state::<std::sync::Arc<Manager>>();
        crate::updates::Choice::from_settings(&mgr.settings())
    };
    let asked = wanted();
    let info = crate::updates::check_app(client, choice).await;
    if let Some(r) =
        ready().filter(|r| info.has_update && info.latest.as_deref() == Some(r.version.as_str()))
    {
        return Ok(Some(r));
    }
    if info.error.is_none() && !info.has_update {
        return Ok(None);
    }
    let policy = Policy {
        key: pinned_key()?,
        current: env!("CARGO_PKG_VERSION"),
        official_only: !crate::updates::test_mode(),
    };
    let dir = update_dir(app)?;
    let Some(busy) = Busy::begin() else {
        bail!("the update is already downloading");
    };
    let label = format!(
        "Multron Download Manager {}",
        info.latest.clone().unwrap_or_default()
    );
    let emit = |downloaded: u64, total: Option<u64>, speed: u64, done: bool| {
        let _ = app.emit(
            crate::manager::EVT_TOOLS,
            crate::media::ToolProgress {
                tool: label.clone(),
                downloaded,
                total,
                speed,
                done,
            },
        );
    };
    emit(0, info.asset.as_ref().map(|a| a.size), 0, false);
    let result = prepare(client, info, &policy, &dir, |d, t, s| emit(d, t, s, false)).await;
    emit(0, None, 0, true);
    drop(busy);
    let Some(update) = result? else {
        return Ok(None);
    };
    let now = wanted();
    if now != asked && !now.allows(&update.version, policy.current) {
        tracing::info!(
            "{} is no longer wanted, so it is not installed",
            update.version
        );
        return Ok(None);
    }
    if let Ok(mut r) = READY.lock() {
        *r = Some(update.clone());
    }
    let _ = app.emit(EVT_READY, &update);
    Ok(Some(update))
}

pub fn install_ready(relaunch: bool, force: bool) -> Result<bool> {
    use std::sync::atomic::Ordering;
    if !relaunch && asks_password() {
        return Ok(false);
    }
    let Some(update) = ready() else {
        return Ok(false);
    };
    if !force && install_paused(&update.version) {
        return Ok(false);
    }
    if INSTALLING.swap(true, Ordering::SeqCst) {
        return Ok(false);
    }
    if let Err(e) = verify_ready(&update) {
        if let Ok(mut r) = READY.lock() {
            *r = None;
        }
        INSTALLING.store(false, Ordering::SeqCst);
        return Err(e);
    }
    if let Err(e) = install(&update, relaunch) {
        INSTALLING.store(false, Ordering::SeqCst);
        return Err(e);
    }
    RELAUNCHES.store(relaunch, Ordering::SeqCst);
    note_attempt(&update.version);
    Ok(true)
}

pub fn asset_url(assets: &[ReleaseAsset], name: &str) -> Option<String> {
    assets
        .iter()
        .find(|a| a.name == name)
        .map(|a| a.browser_download_url.clone())
}

pub fn releases_page() -> String {
    format!("https://github.com/{REPO}/releases/latest")
}

#[cfg(test)]
mod tests;
