use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Local, Timelike};
use futures_util::StreamExt;
use serde::Deserialize;

use super::*;
use crate::rss::{self, RssItem};
use crate::settings::parse_hhmm;

mod captcha;
mod cloud;
mod extracting;
mod feeds;
mod limits;
mod own_commands;
mod power;

pub use cloud::*;
pub(super) use extracting::*;
pub use feeds::*;
#[cfg(test)]
use limits::*;
#[cfg(test)]
use power::*;

pub struct AutoState {
    applied: Option<(u64, u64, u64)>,
    when_done_armed: bool,
    rss_last: Option<Instant>,
    rss_busy: bool,
    rss: Option<RssStore>,
    pub(super) fired: Option<schedule::Fired>,
    pub(super) plan_hour: schedule::Hour,
    pub(super) plan_exempt: HashSet<String>,
    pub stream_token: String,
}

impl Default for AutoState {
    fn default() -> Self {
        Self {
            applied: None,
            when_done_armed: false,
            rss_last: None,
            rss_busy: false,
            rss: None,
            fired: None,
            plan_hour: schedule::Hour::Full,
            plan_exempt: HashSet::new(),
            stream_token: uuid::Uuid::new_v4().simple().to_string(),
        }
    }
}

static RETRIES: parking_lot::Mutex<Option<HashMap<String, (u32, Instant)>>> =
    parking_lot::Mutex::new(None);
static LOW_DISK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static OPENED_DIRS: parking_lot::Mutex<Option<HashMap<PathBuf, Instant>>> =
    parking_lot::Mutex::new(None);

fn retryable(error: Option<&str>) -> bool {
    let e = error.unwrap_or_default().to_ascii_lowercase();
    ![
        "401",
        "403",
        "404",
        "410",
        "451",
        "captcha",
        "sha-256",
        "threat",
        "not encrypted",
        "blocked",
        "disabled",
    ]
    .iter()
    .any(|w| e.contains(w))
}

impl Manager {
    fn disk_guard_tick(self: &Arc<Self>) {
        let s = self.settings();
        if s.min_free_gb == 0 {
            LOW_DISK.store(false, Ordering::Relaxed);
            return;
        }
        let dir = if s.download_dir.trim().is_empty() {
            self.paths.data.clone()
        } else {
            PathBuf::from(s.download_dir.trim())
        };
        let Ok(free) = fs4::available_space(&dir) else {
            return;
        };
        let limit = u64::from(s.min_free_gb) * 1024 * 1024 * 1024;
        if free >= limit {
            LOW_DISK.store(false, Ordering::Relaxed);
            return;
        }
        if !self.busy() || LOW_DISK.swap(true, Ordering::Relaxed) {
            return;
        }
        self.toast(
            "warning",
            format!(
                "Downloads were paused: less than {} GB is free on the download drive",
                s.min_free_gb
            ),
        );
        let this = self.clone();
        tauri::async_runtime::spawn(async move { this.pause_all().await });
    }

    fn auto_retry_tick(self: &Arc<Self>) {
        let s = self.settings();
        let mut guard = RETRIES.lock();
        let map = guard.get_or_insert_with(HashMap::new);
        if s.auto_retry_minutes == 0 {
            map.clear();
            return;
        }
        let failed: Vec<(String, bool)> = self
            .entries
            .lock()
            .iter()
            .filter(|e| e.rec.status == Status::Failed)
            .map(|e| (e.rec.id.clone(), retryable(e.rec.error.as_deref())))
            .collect();
        map.retain(|id, _| failed.iter().any(|(f, _)| f == id));
        let wait = Duration::from_secs(u64::from(s.auto_retry_minutes) * 60);
        let mut due = Vec::new();
        for (id, ok) in failed {
            if !ok {
                continue;
            }
            let entry = map.entry(id.clone()).or_insert((0, Instant::now()));
            if entry.0 < s.auto_retry_max && entry.1.elapsed() >= wait {
                entry.0 += 1;
                entry.1 = Instant::now();
                due.push(id);
            }
        }
        drop(guard);
        if due.is_empty() {
            return;
        }
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            for id in due {
                let _ = this.resume(&id).await;
            }
        });
    }

    fn auto_backup_tick(&self) {
        let s = self.settings();
        if !s.auto_backup {
            return;
        }
        let dir = self.auto_backup_dir();
        let days = crate::extras::backup_interval_days(s.auto_backup_count, &s.auto_backup_unit);
        if !crate::extras::backup_due(&dir, days, now_ms()) {
            return;
        }
        if let Err(e) = self.auto_backup_now() {
            tracing::warn!("automatic backup failed: {e:#}");
        }
    }

    fn auto_clear_tick(&self) {
        let days = self.settings.read().auto_clear_days;
        if days == 0 {
            return;
        }
        let limit = now_ms() - i64::from(days) * 24 * 3600 * 1000;
        let before = self.entries.lock().len();
        self.entries.lock().retain(|e| {
            !(e.rec.status == Status::Completed
                && e.rec.completed_at.is_some_and(|t| t < limit)
                && !(e.rec.kind == Kind::Torrent && e.live.seeding))
        });
        if self.entries.lock().len() != before {
            self.mark_dirty();
            self.persist();
        }
    }

    fn open_folder_of(&self, rec: &DownloadRecord) {
        use tauri_plugin_opener::OpenerExt;
        let path = rec.path();
        let folder = PathBuf::from(&rec.dir);
        {
            let mut guard = OPENED_DIRS.lock();
            let map = guard.get_or_insert_with(HashMap::new);
            map.retain(|_, t| t.elapsed() < Duration::from_secs(60));
            if map.contains_key(&folder) {
                return;
            }
            map.insert(folder.clone(), Instant::now());
        }
        let res = if path.is_file() {
            self.app.opener().reveal_item_in_dir(&path)
        } else {
            self.app
                .opener()
                .open_path(folder.to_string_lossy(), None::<&str>)
        };
        if let Err(e) = res {
            tracing::warn!("could not open the download folder: {e}");
        }
    }

    pub fn stream_token(&self) -> String {
        self.auto.lock().stream_token.clone()
    }

    pub(super) fn automation_tick(self: &Arc<Self>, ticks: u64) {
        if ticks % 2 == 0 {
            self.apply_effective_limits();
            if let Some(engine) = self.torrent_if_running() {
                self.torrent_queue(&engine);
                self.seeding_limits(&engine);
            }
            self.when_done_check();
        }
        if ticks % 20 == 0 {
            self.watch_folder_scan();
        }
        if ticks % 10 == 5 {
            self.scheduler_tick();
        }
        if ticks % 60 == 7 {
            self.keep_awake_tick();
        }
        if ticks >= 600 && ticks % 120 == 17 {
            self.cloud_schedule_tick();
        }
        if ticks % 20 == 3 {
            self.disk_guard_tick();
        }
        if ticks % 10 == 9 {
            self.battery_tick();
        }
        if ticks % 30 == 11 {
            self.auto_retry_tick();
        }
        if ticks % 7200 == 240 {
            self.auto_backup_tick();
        }
        if ticks % 7200 == 40 {
            self.auto_clear_tick();
        }
        if ticks % 20 == 10 {
            let s = self.settings();
            let due = {
                let st = self.auto.lock();
                !st.rss_busy
                    && st
                        .rss_last
                        .map(|t| t.elapsed() >= Duration::from_secs(s.rss_interval as u64 * 60))
                        .unwrap_or(true)
            };
            if s.rss_enabled && due && s.rss_feeds.iter().any(|f| f.enabled) {
                let this = self.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = this.refresh_rss().await;
                });
            }
        }
    }

    fn watch_folder_scan(self: &Arc<Self>) {
        let s = self.settings();
        if !s.watch_folder_enabled || s.watch_folder.trim().is_empty() {
            return;
        }
        let Ok(dir) = std::fs::read_dir(s.watch_folder.trim()) else {
            return;
        };
        for entry in dir.flatten() {
            let path = entry.path();
            let is_torrent = path
                .extension()
                .map(|x| x.eq_ignore_ascii_case("torrent"))
                .unwrap_or(false);
            if !is_torrent || !path.is_file() {
                continue;
            }
            let settled = entry
                .metadata()
                .and_then(|m| m.modified())
                .map(|t| t.elapsed().unwrap_or_default() > Duration::from_secs(2))
                .unwrap_or(false);
            if !settled {
                continue;
            }
            std::fs::create_dir_all(&self.paths.torrents).ok();
            let copy = self
                .paths
                .torrents
                .join(format!("watch-{}.torrent", uuid::Uuid::new_v4().simple()));
            if std::fs::copy(&path, &copy).is_err() {
                continue;
            }
            let mut done = path.clone().into_os_string();
            done.push(".added");
            let handled = if s.torrent_delete_watched {
                std::fs::remove_file(&path)
            } else {
                util::move_to_free(&path, Path::new(&done)).map(|_| ())
            };
            if handled.is_err() {
                let _ = std::fs::remove_file(&copy);
                continue;
            }
            let this = self.clone();
            let name = path
                .file_stem()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            tauri::async_runtime::spawn(async move {
                let req = AddRequest {
                    kind: Some("torrent".into()),
                    torrent_file: Some(copy.to_string_lossy().into_owned()),
                    page_title: Some(name),
                    ..Default::default()
                };
                if this.find_duplicate(&req).is_some_and(|d| !d.previous) {
                    this.merge_duplicate_trackers(&req);
                    let _ = std::fs::remove_file(&copy);
                    return;
                }
                if let Err(e) = this.add(req).await {
                    this.toast("error", format!("Watch folder: {e:#}"));
                }
            });
        }
    }
}

pub(super) fn downloaded_files(rec: &DownloadRecord) -> Vec<PathBuf> {
    files_of(rec, 2000)
}

fn torrent_file_on_disk(rec: &DownloadRecord, name: &str) -> PathBuf {
    let rel = crate::torrent_paths::disk_relative(name);
    let direct = PathBuf::from(&rec.dir).join(&rel);
    if direct.is_file() {
        direct
    } else {
        rec.path().join(&rel)
    }
}

impl Manager {
    pub(super) fn after_download(self: &Arc<Self>, rec: DownloadRecord) {
        let s = self.settings();
        if s.history_enabled {
            self.history.record(&rec, now_ms());
            let this = self.clone();
            tauri::async_runtime::spawn_blocking(move || this.history.flush());
        }
        if s.check_signatures && cfg!(windows) {
            let programs: Vec<PathBuf> = downloaded_files(&rec)
                .into_iter()
                .filter(|f| crate::security::is_program(f))
                .take(3)
                .collect();
            if let Some(first) = programs.into_iter().next() {
                let this = self.clone();
                let id = rec.id.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let sig = crate::extras::signature(&first);
                    if sig.is_empty() {
                        return;
                    }
                    this.with_entry(&id, |e| e.rec.signature = sig);
                    this.mark_dirty();
                    this.save_needed.store(true, Ordering::Relaxed);
                });
            }
        }
        if s.open_folder_when_done && rec.kind != Kind::Torrent {
            self.open_folder_of(&rec);
        }
        if s.check_real_type {
            let files = downloaded_files(&rec);
            let id = rec.id.clone();
            let this = self.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let hidden = files
                    .iter()
                    .take(500)
                    .any(|f| crate::protection::hidden_program(f));
                if hidden {
                    this.with_entry(&id, |e| e.rec.type_mismatch = true);
                    this.mark_dirty();
                    this.save_needed.store(true, Ordering::Relaxed);
                    let name = this.record(&id).map(|r| r.name).unwrap_or_default();
                    this.notify(
                        Some(&id),
                        "threat",
                        &format!("{name}: {}", this.word("hidden_program")),
                    );
                }
            });
        }
        if crate::captcha::remove_download(&rec.id) {
            use tauri::Emitter;
            let _ = self.app.emit(crate::captcha::EVT_CHANGED, ());
        }
        if rec.auto_extract.unwrap_or(s.auto_extract) {
            self.start_extract(&rec, false);
            let name = rec.name.clone();
            if crate::unpack::volume(&name).is_some() {
                let waiting: Vec<DownloadRecord> = self
                    .entries
                    .lock()
                    .iter()
                    .filter(|e| {
                        e.rec.id != rec.id
                            && e.rec.extract_state == "waiting"
                            && e.rec.dir == rec.dir
                    })
                    .map(|e| e.rec.clone())
                    .collect();
                for w in waiting {
                    self.start_extract(&w, false);
                }
            }
        }
        if s.cloud_scan && s.cloud_scan_accepted {
            let mut all = files_of(&rec, MAX_SCAN_FILES);
            all.retain(|f| !crate::cloudscan::excluded(f, &s.cloud_exclude));
            let wanted = if rec.kind == Kind::Torrent && s.cloud_scan_torrents {
                vec![crate::settings::ALL_FILES.to_string()]
            } else {
                s.cloud_scan_extensions.clone()
            };
            let mut archives = archives_in(&all, s.cloud_scan_archives);
            archives.retain(|a| quick_to_open(a, MAX_AUTO_ARCHIVE));
            let files = all
                .into_iter()
                .filter(|f| matches_extension(f, &wanted))
                .collect();
            self.cloud_scan(
                &rec,
                CloudJob {
                    files,
                    archives,
                    wanted,
                    limit_mb: s.cloud_scan_limit_mb,
                    password: None,
                    automatic: true,
                },
            );
        }
        if cfg!(all(unix, not(target_os = "macos"))) || !s.mark_downloads {
            return;
        }
        let files = downloaded_files(&rec);
        if files.is_empty() {
            return;
        }
        let this = self.clone();
        let with_address = !s.privacy_no_address_in_file;
        tauri::async_runtime::spawn_blocking(move || {
            if crate::security::smartscreen_status() != "on" {
                return;
            }
            let mut marked = 0;
            for f in &files {
                if crate::security::mark_from_internet(
                    f,
                    &rec.url,
                    rec.referrer.as_deref(),
                    with_address,
                ) {
                    marked += 1;
                }
            }
            if marked == 0 {
                return;
            }
            this.with_entry(&rec.id, |e| {
                if e.rec.scan_state != "threat" {
                    e.rec.scan_state = "marked".into();
                    e.rec.scan_detail = None;
                }
            });
            this.mark_dirty();
            this.save_needed.store(true, Ordering::Relaxed);
        });
    }

    pub fn reveal_path_of(&self, id: &str, path: &str) -> Result<PathBuf> {
        let scanned = id == ALL_REPORT
            && self
                .cloud_reports
                .lock()
                .get(ALL_REPORT)
                .is_some_and(|r| r.recent.iter().chain(&r.findings).any(|f| f.path == path));
        if scanned {
            return std::fs::canonicalize(path).context("the file was not found");
        }
        let rec = self.record(id)?;
        let base = std::fs::canonicalize(&rec.dir).context("the download folder was not found")?;
        let target = std::fs::canonicalize(path).context("the file was not found")?;
        if !target.starts_with(&base) {
            bail!("the file is not inside the download folder");
        }
        Ok(target)
    }

    pub async fn torrent_recheck(self: &Arc<Self>, id: &str) -> Result<()> {
        let _turn = self.turns.take(id).await;
        let rec = self.record(id)?;
        let t = rec
            .torrent
            .clone()
            .ok_or_else(|| anyhow!("not a torrent"))?;
        let hash = t
            .info_hash
            .clone()
            .ok_or_else(|| anyhow!("metadata is still being fetched"))?;
        let engine = self.torrent_engine().await?;
        let file = self.paths.torrents.join(format!("{hash}.torrent"));
        let hold = self.turns.hold(id, true);
        engine.remove(&hash, false).await?;
        self.with_entry(id, |e| {
            e.live.phase = Some("checking".into());
            e.live.seeding = false;
            e.rec.status = Status::Active;
            e.rec.completed_at = None;
            e.rec.error = None;
            if let Some(t) = e.rec.torrent.as_mut() {
                t.user_paused = false;
                t.queued = false;
                t.seed_done = false;
            }
        });
        engine
            .restore(
                Some(&file),
                &t.source,
                Path::new(&rec.dir),
                t.only_files.clone(),
                false,
            )
            .await?;
        if !hold.over() {
            self.pause(id).await?;
        }
        self.save_soon();
        self.emit_now();
        Ok(())
    }

    pub fn torrent_hash(&self, id: &str) -> Result<String> {
        self.record(id)?
            .torrent
            .and_then(|t| t.info_hash)
            .ok_or_else(|| anyhow!("metadata is still being fetched"))
    }

    pub fn torrent_file_path(&self, id: &str) -> Result<PathBuf> {
        let rec = self.record(id)?;
        let hash = rec
            .torrent
            .and_then(|t| t.info_hash)
            .ok_or_else(|| anyhow!("metadata is still being fetched"))?;
        let file = self.paths.torrents.join(format!("{hash}.torrent"));
        if !file.is_file() {
            bail!("the .torrent file is not available");
        }
        Ok(file)
    }

    pub async fn create_torrent(
        self: &Arc<Self>,
        source: PathBuf,
        trackers: Vec<String>,
        piece_kib: Option<u32>,
        save_to: PathBuf,
        seed: bool,
    ) -> Result<String> {
        if !source.exists() {
            bail!("{} does not exist", source.display());
        }
        let created = crate::torrent::create_torrent_file(&source, trackers, piece_kib).await?;
        if let Some(parent) = save_to.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        std::fs::write(&save_to, &created.bytes)
            .with_context(|| format!("could not write {}", save_to.display()))?;
        if seed {
            let dir = source
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.add(AddRequest {
                kind: Some("torrent".into()),
                torrent_file: Some(save_to.to_string_lossy().into_owned()),
                dir: Some(dir),
                exact_dir: true,
                page_title: Some(created.name.clone()),
                ..Default::default()
            })
            .await?;
        }
        Ok(created.info_hash)
    }

    pub async fn open_stream(
        self: &Arc<Self>,
        hash: &str,
        file: usize,
    ) -> Result<(Box<dyn crate::torrent::ReadSeek>, u64, String)> {
        let engine = self.torrent_engine().await?;
        let name = engine
            .files(hash)
            .get(file)
            .map(|f| f.name.clone())
            .ok_or_else(|| anyhow!("file not found"))?;
        let (stream, len) = engine.stream(hash, file).await?;
        let stream = self.wrap_playback_stream(hash, file, len, stream);
        Ok((stream, len, name))
    }
}

#[cfg(test)]
mod tests;
