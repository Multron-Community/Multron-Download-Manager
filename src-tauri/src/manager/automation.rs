use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Local, Timelike};
use serde::Deserialize;

use super::*;
use crate::rss::{self, RssItem};
use crate::settings::parse_hhmm;

const RSS_KEEP_ITEMS: usize = 200;
const RSS_KEEP_DOWNLOADED: usize = 5000;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct FeedState {
    pub title: Option<String>,
    pub items: Vec<RssItem>,
    pub error: Option<String>,
    pub updated: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct RssStore {
    feeds: HashMap<String, FeedState>,
    downloaded: Vec<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FeedView {
    pub url: String,
    pub name: String,
    pub enabled: bool,
    pub state: FeedState,
    pub downloaded: Vec<String>,
}

pub struct AutoState {
    applied: Option<(u64, u64, u64)>,
    when_done_armed: bool,
    rss_last: Option<Instant>,
    rss_busy: bool,
    rss: Option<RssStore>,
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
            stream_token: uuid::Uuid::new_v4().simple().to_string(),
        }
    }
}

static SCHEDULER_FIRED: parking_lot::Mutex<Option<String>> = parking_lot::Mutex::new(None);
static RETRIES: parking_lot::Mutex<Option<HashMap<String, (u32, Instant)>>> =
    parking_lot::Mutex::new(None);
static LOW_DISK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static OPENED_DIRS: parking_lot::Mutex<Option<HashMap<PathBuf, Instant>>> =
    parking_lot::Mutex::new(None);

static IDLE: parking_lot::Mutex<Option<(Instant, Option<u64>)>> = parking_lot::Mutex::new(None);

#[cfg(windows)]
fn read_idle_secs() -> Option<u64> {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        return None;
    }
    let now = unsafe { GetTickCount() };
    Some(u64::from(now.wrapping_sub(info.dwTime)) / 1000)
}

#[cfg(target_os = "macos")]
fn read_idle_secs() -> Option<u64> {
    let out = std::process::Command::new("ioreg")
        .args(["-c", "IOHIDSystem", "-d", "4"])
        .output()
        .ok()?;
    parse_ioreg_idle(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(any(target_os = "macos", test))]
fn parse_ioreg_idle(text: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.contains("\"HIDIdleTime\""))?;
    let nanos: u64 = line.rsplit('=').next()?.trim().parse().ok()?;
    Some(nanos / 1_000_000_000)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn read_idle_secs() -> Option<u64> {
    let gnome = std::process::Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.gnome.Mutter.IdleMonitor",
            "--object-path",
            "/org/gnome/Mutter/IdleMonitor/Core",
            "--method",
            "org.gnome.Mutter.IdleMonitor.GetIdletime",
        ])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| parse_gdbus_idle(&String::from_utf8_lossy(&o.stdout)));
    if gnome.is_some() {
        return gnome;
    }
    let out = std::process::Command::new("xprintidle")
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let millis: u64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
    Some(millis / 1000)
}

#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn parse_gdbus_idle(text: &str) -> Option<u64> {
    let rest = text.trim().trim_start_matches('(').trim_start();
    let rest = rest.strip_prefix("uint64").unwrap_or(rest);
    let digits: String = rest
        .chars()
        .skip_while(|c| c.is_whitespace())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    Some(digits.parse::<u64>().ok()? / 1000)
}

static BATTERY_PAUSED: parking_lot::Mutex<Option<Vec<String>>> = parking_lot::Mutex::new(None);

#[cfg(windows)]
fn on_battery() -> Option<bool> {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return None;
    }
    match status.ACLineStatus {
        0 => Some(true),
        1 => Some(false),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
fn on_battery() -> Option<bool> {
    let out = std::process::Command::new("pmset")
        .args(["-g", "batt"])
        .output()
        .ok()?;
    parse_pmset(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(any(target_os = "macos", test))]
fn parse_pmset(text: &str) -> Option<bool> {
    let first = text.lines().next()?;
    if first.contains("'Battery Power'") {
        Some(true)
    } else if first.contains("'AC Power'") {
        Some(false)
    } else {
        None
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn on_battery() -> Option<bool> {
    let read = |p: std::path::PathBuf| {
        std::fs::read_to_string(p)
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    let supplies: Vec<(String, String)> = std::fs::read_dir("/sys/class/power_supply")
        .ok()?
        .flatten()
        .map(|d| {
            let dir = d.path();
            let kind = read(dir.join("type"));
            let state = if kind == "Mains" {
                read(dir.join("online"))
            } else {
                read(dir.join("status"))
            };
            (kind, state)
        })
        .collect();
    power_from_supplies(&supplies)
}

#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn power_from_supplies(supplies: &[(String, String)]) -> Option<bool> {
    let batteries: Vec<&String> = supplies
        .iter()
        .filter(|(k, _)| k == "Battery")
        .map(|(_, s)| s)
        .collect();
    if batteries.is_empty() {
        return None;
    }
    let mains: Vec<&String> = supplies
        .iter()
        .filter(|(k, _)| k == "Mains")
        .map(|(_, s)| s)
        .collect();
    if !mains.is_empty() {
        return Some(!mains.iter().any(|s| s.as_str() == "1"));
    }
    Some(batteries.iter().any(|s| s.as_str() == "Discharging"))
}

fn idle_cache_for(value: Option<u64>) -> Duration {
    if cfg!(windows) {
        Duration::ZERO
    } else if value.is_some_and(|v| v >= 30) {
        Duration::from_secs(1)
    } else {
        Duration::from_secs(10)
    }
}

fn idle_secs() -> Option<u64> {
    let mut cached = IDLE.lock();
    if let Some((at, value)) = *cached {
        if at.elapsed() < idle_cache_for(value) {
            return value.map(|v| v + at.elapsed().as_secs());
        }
    }
    let value = read_idle_secs();
    *cached = Some((Instant::now(), value));
    value
}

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

#[cfg(windows)]
fn keep_awake(on: bool) {
    use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_SYSTEM_REQUIRED};
    if on {
        unsafe {
            SetThreadExecutionState(ES_SYSTEM_REQUIRED);
        }
    }
}

#[cfg(not(windows))]
fn inhibitor_command() -> std::process::Command {
    let pid = std::process::id();
    if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("caffeinate");
        c.args(["-i", "-w", &pid.to_string()]);
        c
    } else {
        let mut c = std::process::Command::new("systemd-inhibit");
        c.args([
            "--what=sleep",
            "--who=Multron Download Manager",
            "--why=Downloading",
            "--mode=block",
            "/bin/sh",
            "-c",
            &format!(
                "while kill -0 {pid} 2>/dev/null && kill -0 $PPID 2>/dev/null; do sleep 5; done"
            ),
        ]);
        c
    }
}

#[cfg(not(windows))]
fn keep_awake(on: bool) {
    use std::process::{Child, Stdio};
    static INHIBITOR: parking_lot::Mutex<Option<Child>> = parking_lot::Mutex::new(None);
    static UNAVAILABLE: AtomicBool = AtomicBool::new(false);
    let mut slot = INHIBITOR.lock();
    if let Some(child) = slot.as_mut() {
        let running = matches!(child.try_wait(), Ok(None));
        if !running {
            UNAVAILABLE.store(true, Ordering::Relaxed);
            *slot = None;
        } else if !on {
            let _ = child.kill();
            let _ = child.wait();
            *slot = None;
        }
    }
    if on && slot.is_none() && !UNAVAILABLE.load(Ordering::Relaxed) {
        let mut cmd = inhibitor_command();
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match cmd.spawn() {
            Ok(child) => *slot = Some(child),
            Err(e) => {
                tracing::debug!("cannot keep the computer awake: {e}");
                UNAVAILABLE.store(true, Ordering::Relaxed);
            }
        }
    }
}

pub fn in_schedule(s: &Settings, weekday: u8, minute: u32) -> bool {
    let (Some(from), Some(to)) = (
        parse_hhmm(&s.alt_schedule_from),
        parse_hhmm(&s.alt_schedule_to),
    ) else {
        return false;
    };
    let day_ok = |d: u8| s.alt_schedule_days.contains(&d);
    if from == to {
        return day_ok(weekday);
    }
    if from < to {
        day_ok(weekday) && minute >= from && minute < to
    } else if minute >= from {
        day_ok(weekday)
    } else {
        minute < to && day_ok((weekday + 6) % 7)
    }
}

fn shell(command: &str) -> std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("cmd");
        c.arg("/C").raw_arg(command);
        c.creation_flags(0x0800_0000);
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = std::process::Command::new("/bin/sh");
        c.arg("-c").arg(command);
        c
    }
}

fn system_action(action: &str) -> Result<()> {
    let mut cmd = match action {
        "sleep" if cfg!(windows) => shell("rundll32.exe powrprof.dll,SetSuspendState 0,1,0"),
        "sleep" if cfg!(target_os = "macos") => shell("pmset sleepnow"),
        "sleep" => shell("systemctl suspend"),
        "shutdown" if cfg!(windows) => {
            shell("shutdown /s /t 60 /c \"Multron Download Manager: downloads finished\"")
        }
        "shutdown" if cfg!(target_os = "macos") => {
            shell("osascript -e 'tell app \"System Events\" to shut down'")
        }
        "shutdown" => shell("systemctl poweroff"),
        other => bail!("unknown action {other}"),
    };
    cmd.spawn()?;
    Ok(())
}

impl Manager {
    pub fn alt_active(&self) -> bool {
        let s = self.settings.read();
        if s.alt_speed_enabled {
            return true;
        }
        if !s.alt_schedule_enabled {
            return false;
        }
        let now = Local::now();
        in_schedule(
            &s,
            now.weekday().num_days_from_monday() as u8,
            now.hour() * 60 + now.minute(),
        )
    }

    fn busy(&self) -> bool {
        self.entries
            .lock()
            .iter()
            .any(|e| e.rec.status == Status::Active)
    }

    fn keep_awake_tick(&self) {
        keep_awake(self.settings.read().prevent_sleep && self.busy());
    }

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

    fn scheduler_tick(self: &Arc<Self>) {
        let s = self.settings();
        if !s.scheduler_enabled {
            return;
        }
        let now = Local::now();
        let minute = now.hour() * 60 + now.minute();
        let day = now.weekday().num_days_from_monday() as u8;
        if !s.scheduler_days.contains(&day) {
            return;
        }
        let today = now.format("%Y-%m-%d").to_string();
        let fire = |what: &str, at: &str| -> bool {
            if parse_hhmm(at) != Some(minute) {
                return false;
            }
            let key = format!("{today} {what} {at}");
            let mut last = SCHEDULER_FIRED.lock();
            if last.as_deref() == Some(key.as_str()) {
                return false;
            }
            *last = Some(key);
            true
        };
        let only_later = s.scheduler_scope != "all";
        if fire("start", &s.scheduler_start) {
            let ids: Vec<String> = self
                .entries
                .lock()
                .iter()
                .filter(|e| e.rec.status == Status::Paused && (!only_later || e.rec.later))
                .map(|e| e.rec.id.clone())
                .collect();
            tracing::info!("scheduler: starting {} downloads", ids.len());
            let this = self.clone();
            tauri::async_runtime::spawn(async move {
                for id in ids {
                    let _ = this.resume(&id).await;
                }
            });
        }
        if s.scheduler_stop_enabled && fire("stop", &s.scheduler_stop) {
            let ids: Vec<String> = self
                .entries
                .lock()
                .iter()
                .filter(|e| {
                    matches!(e.rec.status, Status::Active | Status::Queued)
                        && (!only_later || e.rec.later)
                })
                .map(|e| e.rec.id.clone())
                .collect();
            tracing::info!("scheduler: stopping {} downloads", ids.len());
            let this = self.clone();
            tauri::async_runtime::spawn(async move {
                for id in ids {
                    let _ = this.pause(&id).await;
                }
            });
        }
    }

    pub fn stream_token(&self) -> String {
        self.auto.lock().stream_token.clone()
    }

    pub(super) fn reset_applied_limits(&self) {
        self.auto.lock().applied = None;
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

    pub fn lifting_limits(&self) -> bool {
        let limited = {
            let s = self.settings.read();
            s.speed_limit > 0 || s.torrent_download_limit > 0
        };
        (limited || self.alt_active()) && self.user_away()
    }

    fn battery_tick(self: &Arc<Self>) {
        let wanted = self.settings.read().pause_on_battery;
        let battery = if wanted { on_battery() } else { None };
        let mut paused = BATTERY_PAUSED.lock();
        if battery == Some(true) && paused.is_none() {
            let ids: Vec<String> = self
                .entries
                .lock()
                .iter()
                .filter(|e| matches!(e.rec.status, Status::Active | Status::Queued))
                .map(|e| e.rec.id.clone())
                .collect();
            *paused = Some(ids.clone());
            if ids.is_empty() {
                return;
            }
            tracing::info!("on battery: pausing {} downloads", ids.len());
            self.toast("info", self.word("battery_paused"));
            let this = self.clone();
            tauri::async_runtime::spawn(async move {
                for id in ids {
                    let _ = this.pause(&id).await;
                }
            });
            return;
        }
        if battery == Some(true) || (wanted && battery.is_none() && paused.is_some()) {
            return;
        }
        let Some(ids) = paused.take() else {
            return;
        };
        let ids: Vec<String> = {
            let entries = self.entries.lock();
            ids.into_iter()
                .filter(|id| {
                    entries
                        .iter()
                        .any(|e| &e.rec.id == id && e.rec.status == Status::Paused)
                })
                .collect()
        };
        if ids.is_empty() {
            return;
        }
        tracing::info!("plugged in: resuming {} downloads", ids.len());
        self.toast("info", self.word("battery_resumed"));
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            for id in ids {
                let _ = this.resume(&id).await;
            }
        });
    }

    pub fn user_away(&self) -> bool {
        let (on, minutes) = {
            let s = self.settings.read();
            (s.full_speed_when_away, s.away_minutes)
        };
        on && idle_secs().is_some_and(|idle| idle >= u64::from(minutes) * 60)
    }

    fn apply_effective_limits(&self) {
        let s = self.settings();
        let alt = self.alt_active();
        let mut limits = if alt {
            (
                s.alt_download_limit,
                s.alt_upload_limit,
                s.alt_download_limit,
            )
        } else {
            (
                s.torrent_download_limit,
                s.torrent_upload_limit,
                s.speed_limit,
            )
        };
        if self.user_away() {
            limits.0 = 0;
            limits.2 = 0;
        }
        let changed = {
            let mut st = self.auto.lock();
            let changed = st.applied != Some(limits);
            st.applied = Some(limits);
            changed
        };
        if !changed {
            return;
        }
        self.global_limit.set_rate(limits.2 * 1024);
        if let Some(engine) = self.torrent_if_running() {
            engine.apply_limits(limits.0, limits.1);
        }
        let _ = self.app.emit(EVT_STATS, &self.compute_global());
    }

    fn torrent_queue(self: &Arc<Self>, engine: &Arc<TorrentEngine>) {
        let s = self.settings();
        let mut to_pause = Vec::new();
        let mut to_resume = Vec::new();
        {
            let mut entries = self.entries.lock();
            let mut downloading: Vec<usize> = Vec::new();
            let mut seeding: Vec<usize> = Vec::new();
            for (i, e) in entries.iter().enumerate() {
                let Some(t) = e.rec.torrent.as_ref() else {
                    continue;
                };
                if e.rec.kind != Kind::Torrent
                    || t.info_hash.is_none()
                    || t.user_paused
                    || t.seed_done
                {
                    continue;
                }
                if e.rec.status == Status::Failed {
                    continue;
                }
                if e.rec.completed_at.is_none() {
                    downloading.push(i);
                } else if s.seed_after_complete {
                    seeding.push(i);
                }
            }
            for (set, max) in [
                (&mut downloading, s.torrent_max_active_downloads),
                (&mut seeding, s.torrent_max_active_seeds),
            ] {
                set.sort_by_key(|i| entries[*i].rec.queue_order);
                for (pos, idx) in set.iter().enumerate() {
                    let allowed = max == 0 || pos < max as usize;
                    let e = &mut entries[*idx];
                    let finished = e.rec.completed_at.is_some();
                    let Some(t) = e.rec.torrent.as_mut() else {
                        continue;
                    };
                    let hash = t.info_hash.clone().unwrap_or_default();
                    if allowed && t.queued {
                        t.queued = false;
                        if !finished {
                            e.rec.status = Status::Active;
                        }
                        to_resume.push(hash);
                    } else if !allowed && !t.queued {
                        t.queued = true;
                        if !finished {
                            e.rec.status = Status::Queued;
                        }
                        to_pause.push(hash);
                    }
                }
            }
        }
        if to_pause.is_empty() && to_resume.is_empty() {
            return;
        }
        self.mark_dirty();
        let engine = engine.clone();
        tauri::async_runtime::spawn(async move {
            for h in to_pause {
                let _ = engine.pause(&h).await;
            }
            for h in to_resume {
                let _ = engine.resume(&h).await;
            }
        });
    }

    fn seeding_limits(self: &Arc<Self>, engine: &Arc<TorrentEngine>) {
        let s = self.settings();
        if s.seed_ratio <= 0.0 && s.seed_time_limit == 0 {
            return;
        }
        let now = now_ms();
        let mut hits: Vec<(String, String, String)> = Vec::new();
        {
            let mut entries = self.entries.lock();
            for e in entries.iter_mut() {
                let (Some(done_at), Some(total)) = (e.rec.completed_at, e.rec.total) else {
                    continue;
                };
                let name = e.rec.name.clone();
                let id = e.rec.id.clone();
                let Some(t) = e.rec.torrent.as_mut() else {
                    continue;
                };
                if t.seed_done || t.user_paused || t.seed_override || t.info_hash.is_none() {
                    continue;
                }
                let ratio_hit = s.seed_ratio > 0.0
                    && total > 0
                    && t.uploaded as f64 >= total as f64 * s.seed_ratio;
                let time_hit =
                    s.seed_time_limit > 0 && now - done_at >= s.seed_time_limit as i64 * 60_000;
                if ratio_hit || time_hit {
                    t.seed_done = true;
                    hits.push((id, t.info_hash.clone().unwrap_or_default(), name));
                }
            }
        }
        if hits.is_empty() {
            return;
        }
        self.mark_dirty();
        let this = self.clone();
        let engine = engine.clone();
        let action = s.seed_limit_action.clone();
        tauri::async_runtime::spawn(async move {
            for (id, hash, name) in hits {
                match action.as_str() {
                    "remove" => {
                        let _ = this.remove(&id, false).await;
                    }
                    "delete" => {
                        let _ = this.remove(&id, true).await;
                    }
                    _ => {
                        let _ = engine.pause(&hash).await;
                    }
                }
                tracing::info!("seeding limit reached for {name}");
            }
        });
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
                std::fs::rename(&path, &done)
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
            let silent = s.hide_add_download_window;
            tauri::async_runtime::spawn(async move {
                let req = AddRequest {
                    kind: Some("torrent".into()),
                    torrent_file: Some(copy.to_string_lossy().into_owned()),
                    page_title: Some(name),
                    silent,
                    ..Default::default()
                };
                if let Err(e) = this.add(req).await {
                    this.toast("error", format!("Watch folder: {e:#}"));
                }
            });
        }
    }

    fn when_done_check(self: &Arc<Self>) {
        let s = self.settings();
        if s.when_done == "nothing" {
            self.auto.lock().when_done_armed = false;
            return;
        }
        let busy = self.entries.lock().iter().any(|e| {
            matches!(e.rec.status, Status::Active | Status::Queued)
                && !(e.rec.kind == Kind::Torrent && e.rec.completed_at.is_some())
        });
        {
            let mut st = self.auto.lock();
            if busy {
                st.when_done_armed = true;
                return;
            }
            if !st.when_done_armed {
                return;
            }
            st.when_done_armed = false;
        }
        let action = s.when_done.clone();
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            let mut next = this.settings_copy();
            next.when_done = "nothing".into();
            let _ = this.save_settings(next).await;
            this.persist();
            match action.as_str() {
                "quit" => this.app.exit(0),
                other => {
                    if let Err(e) = system_action(other) {
                        this.toast("error", format!("{e:#}"));
                    }
                }
            }
        });
    }
}

pub(super) fn downloaded_files(rec: &DownloadRecord) -> Vec<PathBuf> {
    const LIMIT: usize = 2000;
    let mut out: Vec<PathBuf> = Vec::new();
    let add = |p: PathBuf, out: &mut Vec<PathBuf>| collect_files(&p, out, LIMIT);
    let base = PathBuf::from(&rec.dir);
    let top = rec.path();
    match rec.kind {
        Kind::Media => {
            let listed: Vec<PathBuf> = rec
                .media
                .as_ref()
                .map(|m| m.files.iter().map(PathBuf::from).collect())
                .unwrap_or_default();
            for f in &listed {
                if f.exists() {
                    add(f.clone(), &mut out);
                } else if let Some(found) = find_by_media_id(f) {
                    add(found, &mut out);
                }
            }
            if out.is_empty() {
                if let Some(found) = find_by_media_id(&top) {
                    add(found, &mut out);
                } else {
                    add(top, &mut out);
                }
            }
        }
        Kind::Torrent => {
            if top.is_dir() {
                add(top.clone(), &mut out);
            } else {
                for f in rec
                    .torrent
                    .as_ref()
                    .map(|t| t.files.clone())
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|f| f.included)
                {
                    let rel = crate::torrent_paths::disk_relative(&f.name);
                    let direct = base.join(&rel);
                    let nested = top.join(&rel);
                    add(if direct.is_file() { direct } else { nested }, &mut out);
                }
                if out.is_empty() {
                    add(top, &mut out);
                }
            }
        }
        Kind::Http => add(top, &mut out),
    }
    out.sort();
    out.dedup();
    out
}

pub(super) fn media_id(name: &str) -> Option<&str> {
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
    let open = stem.rfind('[')?;
    let id = stem[open + 1..].strip_suffix(']')?;
    (id.len() >= 6
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
    .then_some(id)
}

pub(super) fn find_by_media_id(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let id = media_id(&name)?;
    let tag = format!("[{id}]");
    let dir = path.parent()?;
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| {
            let n = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            n.contains(&tag)
                && !n.ends_with(".part")
                && !n.ends_with(".ytdl")
                && !n.contains(".part-Frag")
        })
        .max_by_key(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
}

fn collect_files(path: &Path, out: &mut Vec<PathBuf>, limit: usize) {
    if out.len() >= limit {
        return;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return;
    };
    if meta.is_file() {
        out.push(path.to_path_buf());
    } else if meta.is_dir() {
        let Ok(rd) = std::fs::read_dir(path) else {
            return;
        };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for e in entries {
            collect_files(&e, out, limit);
        }
    }
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudFinding {
    pub download: String,
    pub path: String,
    pub name: String,
    pub verdict: String,
    pub detail: String,
    pub route: String,
    pub size: u64,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudReport {
    pub id: String,
    pub name: String,
    pub running: bool,
    pub stopped: bool,
    pub total: usize,
    pub done: usize,
    pub current: Option<String>,
    pub clean: usize,
    pub threats: usize,
    pub suspicious: usize,
    pub unknown: usize,
    pub not_checked: usize,
    pub findings: Vec<CloudFinding>,
    pub summary: Option<String>,
    pub state: String,
    pub ids: Vec<String>,
    pub stage: String,
    pub stage_sent: u64,
    pub stage_total: u64,
    pub started_ms: i64,
    pub finished_ms: i64,
    pub known: usize,
    pub uploaded: usize,
    pub uploaded_bytes: u64,
    pub recent: Vec<CloudFinding>,
}

const RECENT_FILES: usize = 300;

pub const ALL_REPORT: &str = "all";
const MAX_ALL_FILES: usize = 5000;

impl CloudReport {
    pub fn add(
        &mut self,
        download: &str,
        shown: String,
        path: &Path,
        v: &crate::cloudscan::FileVerdict,
    ) {
        self.done += 1;
        self.stage.clear();
        self.stage_sent = 0;
        self.stage_total = 0;
        match v.route {
            "hash" => self.known += 1,
            "upload" => {
                self.uploaded += 1;
                self.uploaded_bytes += v.uploaded;
            }
            _ => {}
        }
        let row = CloudFinding {
            download: download.to_string(),
            path: path.to_string_lossy().into_owned(),
            name: shown.clone(),
            verdict: v.verdict.clone(),
            detail: v.detail.clone(),
            route: v.route.to_string(),
            size: v.size,
        };
        self.recent.push(row.clone());
        if self.recent.len() > RECENT_FILES {
            self.recent.remove(0);
        }
        match v.verdict.as_str() {
            "clean" | "possible_clean" => self.clean += 1,
            "unknown" => self.unknown += 1,
            "malicious" => self.threats += 1,
            "suspicious" => self.suspicious += 1,
            _ => self.not_checked += 1,
        }
        if !matches!(v.verdict.as_str(), "clean" | "possible_clean" | "unknown") {
            self.findings.push(row);
        }
    }

    pub fn stage(&mut self, stage: crate::cloudscan::Stage) {
        use crate::cloudscan::Stage;
        let (name, sent, total) = match stage {
            Stage::Hashing { done, total } => ("hashing", done as u64, total as u64),
            Stage::Checking { count } => ("checking", 0, count as u64),
            Stage::Waiting { count } => ("waiting", 0, count as u64),
            Stage::Uploading { sent, total } => ("uploading", sent, total),
            Stage::Analyzing => ("analyzing", 0, 0),
            Stage::Reconnecting => ("reconnecting", 0, 0),
        };
        self.stage = name.into();
        self.stage_sent = sent;
        self.stage_total = total;
    }
}

fn all_name(download: &str, base: &Path, path: &Path) -> String {
    let inner = shown_name(base, path, false);
    if inner == download || inner.is_empty() {
        download.to_string()
    } else {
        let rest = Path::new(&inner)
            .strip_prefix(download)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or(inner);
        format!("{download} › {rest}")
    }
}

fn shown_name(base: &Path, path: &Path, unpacked: bool) -> String {
    if unpacked {
        return path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
    }
    path.strip_prefix(base)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

pub(super) fn matches_extension(path: &Path, wanted: &[String]) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    wanted
        .iter()
        .any(|ext| ext == crate::settings::ALL_FILES || name.ends_with(&format!(".{ext}")))
}

impl Manager {
    pub fn captcha_needed(self: &Arc<Self>, url: &str, kind: &str, download: Option<&str>) {
        use tauri::Emitter;
        let s = self.settings();
        let Some(req) = crate::captcha::add(url, kind, download, s.captcha_timeout_secs) else {
            return;
        };
        let _ = self.app.emit(crate::captcha::EVT_CHANGED, ());
        if s.captcha_open_browser && crate::util::web_link(url) {
            use tauri_plugin_opener::OpenerExt;
            let _ = self.app.opener().open_url(url, None::<&str>);
        }
        if s.captcha_notice {
            self.notify(download, "captcha", &format!("{} · {}", req.site, req.kind));
        }
        let Some(id) = download.map(str::to_string) else {
            return;
        };
        if !s.captcha_auto_retry {
            return;
        }
        let this = self.clone();
        let step = std::time::Duration::from_secs(s.captcha_retry_secs);
        let timeout = s.captcha_timeout_secs;
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(step).await;
                if !crate::captcha::list(timeout).iter().any(|r| r.id == req.id) {
                    let _ = this.app.emit(crate::captcha::EVT_CHANGED, ());
                    break;
                }
                match this.record(&id).map(|r| r.status) {
                    Ok(Status::Failed) => {
                        let _ = this.resume(&id).await;
                    }
                    Ok(Status::Queued) => {}
                    _ => {
                        crate::captcha::remove(req.id);
                        let _ = this.app.emit(crate::captcha::EVT_CHANGED, ());
                        break;
                    }
                }
            }
        });
    }

    pub fn open_check(&self, id: &str, confirmed: bool, skip_scan: bool) -> Result<()> {
        let rec = self.record(id)?;
        let s = self.settings();
        if rec.quarantined && self.protection.in_quarantine(id) {
            bail!("in_quarantine");
        }
        if !confirmed
            && (rec.type_mismatch
                || (s.cloud_block_threats
                    && matches!(rec.cloud_state.as_str(), "threat" | "suspicious")))
        {
            bail!("blocked_threat");
        }
        if s.cloud_rescan_on_open
            && s.cloud_scan_accepted
            && !skip_scan
            && rec.cloud_state != "scanning"
        {
            let max_age = i64::from(s.cloud_rescan_days) * 24 * 3600 * 1000;
            let stale = rec
                .cloud_scanned_at
                .is_none_or(|at| now_ms() - at > max_age);
            let wanted = downloaded_files(&rec)
                .iter()
                .any(|f| matches_extension(f, &s.cloud_scan_extensions));
            if stale && wanted {
                bail!("rescan_needed");
            }
        }
        Ok(())
    }

    pub fn quarantine_restore(&self, item: u64) -> Result<()> {
        let restored = self.protection.restore(item)?;
        if !self.protection.in_quarantine(&restored.download) {
            self.with_entry(&restored.download, |e| e.rec.quarantined = false);
            self.mark_dirty();
            self.save_needed.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    pub fn quarantine_delete(&self, item: u64) -> Result<()> {
        let deleted = self.protection.delete(item)?;
        if !self.protection.in_quarantine(&deleted.download) {
            self.with_entry(&deleted.download, |e| e.rec.quarantined = false);
            self.mark_dirty();
            self.save_needed.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    pub fn captcha_list(&self) -> Vec<crate::captcha::Request> {
        crate::captcha::list(self.settings().captcha_timeout_secs)
    }

    pub fn captcha_open(&self, id: u64) -> Result<()> {
        use tauri_plugin_opener::OpenerExt;
        let req =
            crate::captcha::get(id).ok_or_else(|| anyhow!("this CAPTCHA is no longer waiting"))?;
        if !crate::util::web_link(&req.url) {
            bail!("only web links can be opened");
        }
        self.app
            .opener()
            .open_url(&req.url, None::<&str>)
            .map_err(|e| anyhow!("{e}"))
    }

    pub fn captcha_dismiss(&self, id: u64) {
        use tauri::Emitter;
        if crate::captcha::remove(id) {
            let _ = self.app.emit(crate::captcha::EVT_CHANGED, ());
        }
    }

    pub fn extract_with_password(
        self: &Arc<Self>,
        id: &str,
        password: Option<String>,
    ) -> Result<()> {
        let all = self.settings().extract_passwords.clone();
        let chosen = match password.map(|p| p.trim().to_string()) {
            Some(p) if !p.is_empty() => {
                if !all.contains(&p) {
                    self.remember_extract_passwords(std::slice::from_ref(&p));
                }
                vec![p]
            }
            _ => all,
        };
        self.with_entry(id, |e| e.rec.extract_with = Some(chosen.clone()))
            .ok_or_else(|| anyhow!("download not found"))?;
        self.extract_download(id)
    }

    pub fn extract_download(self: &Arc<Self>, id: &str) -> Result<()> {
        let rec = self.record(id)?;
        if !self.start_extract(&rec, true) {
            bail!("this download has no archive to extract");
        }
        Ok(())
    }

    fn start_extract(self: &Arc<Self>, rec: &DownloadRecord, forced: bool) -> bool {
        let s = self.settings();
        let mut archives: Vec<PathBuf> = Vec::new();
        for f in downloaded_files(rec) {
            let Some(name) = f.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(v) = crate::unpack::volume(name) else {
                continue;
            };
            let first = if v.first {
                f.clone()
            } else {
                match crate::unpack::parts_of(&f).into_iter().find(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .and_then(crate::unpack::volume)
                        .is_some_and(|o| o.first)
                }) {
                    Some(p) => p,
                    None => continue,
                }
            };
            if !archives.contains(&first) {
                archives.push(first);
            }
        }
        if !forced {
            archives.retain(|a| crate::unpack::can_open(a));
        }
        if archives.is_empty() {
            return false;
        }
        let busy: Vec<PathBuf> = self
            .entries
            .lock()
            .iter()
            .filter(|e| e.rec.id != rec.id && e.rec.status != Status::Completed)
            .map(|e| e.rec.path())
            .collect();
        let owner = archives.iter().find_map(|a| {
            let parts = crate::unpack::parts_of(a);
            let others = self
                .entries
                .lock()
                .iter()
                .find(|e| {
                    e.rec.extract_state == "done"
                        && e.rec.id != rec.id
                        && parts.contains(&e.rec.path())
                })
                .map(|e| e.rec.id.clone());
            others
        });
        if owner.is_some() && !forced {
            return true;
        }
        let ready: Vec<PathBuf> = archives
            .into_iter()
            .filter(|a| {
                let parts = crate::unpack::parts_of(a);
                let name = a
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default()
                    .to_string();
                let set = crate::unpack::volume(&name).map(|v| v.set);
                !busy.iter().any(|b| {
                    parts.contains(b)
                        || b.file_name()
                            .and_then(|n| n.to_str())
                            .and_then(crate::unpack::volume)
                            .map(|v| Some(v.set) == set && b.parent() == a.parent())
                            .unwrap_or(false)
                })
            })
            .collect();
        if ready.is_empty() {
            self.with_entry(&rec.id, |e| {
                e.rec.extract_state = "waiting".into();
                e.rec.extract_detail = None;
            });
            self.mark_dirty();
            return true;
        }
        let chosen = self
            .with_entry(&rec.id, |e| {
                e.rec.extract_state = "extracting".into();
                e.rec.extract_detail = None;
                e.rec.extract_with.take()
            })
            .flatten();
        let saved: Vec<String> = s
            .extract_passwords
            .iter()
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        let ask = chosen.is_none() && s.extract_ask_password && saved.len() > 1;
        let passwords: Vec<String> = match chosen {
            Some(list) => list,
            None if ask => Vec::new(),
            None => saved.clone(),
        };
        self.mark_dirty();
        let this = self.clone();
        let id = rec.id.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let mut files = 0usize;
            let mut error: Option<(String, String)> = None;
            let mut dests: Vec<String> = Vec::new();
            let count = ready.len() as u32;
            for (index, archive) in ready.iter().enumerate() {
                let dest = crate::unpack::target_dir(archive, s.extract_subfolder);
                let fresh = s.extract_subfolder && !dest.exists();
                let progress = Arc::new(crate::unpack::Progress::default());
                let finished = Arc::new(AtomicBool::new(false));
                let ticker = {
                    let (progress, finished, this, id) =
                        (progress.clone(), finished.clone(), this.clone(), id.clone());
                    std::thread::spawn(move || {
                        let mut last = (0u64, std::time::Instant::now());
                        let mut speed = 0f64;
                        while !finished.load(Ordering::Relaxed) {
                            std::thread::sleep(std::time::Duration::from_millis(500));
                            let done = progress.done.load(Ordering::Relaxed);
                            let total = progress.total.load(Ordering::Relaxed);
                            let secs = last.1.elapsed().as_secs_f64().max(0.001);
                            let now = done.saturating_sub(last.0) as f64 / secs;
                            speed = if speed == 0.0 {
                                now
                            } else {
                                speed * 0.7 + now * 0.3
                            };
                            last = (done, std::time::Instant::now());
                            let eta = (total > done && speed > 1.0)
                                .then(|| ((total - done) as f64 / speed) as u64);
                            let file = progress.current();
                            this.with_entry(&id, |e| {
                                e.live.extract_done = done;
                                e.live.extract_total = total;
                                e.live.extract_files = progress.files.load(Ordering::Relaxed);
                                e.live.extract_files_total =
                                    progress.files_total.load(Ordering::Relaxed);
                                e.live.extract_file = (!file.is_empty()).then_some(file);
                                e.live.extract_speed = speed as u64;
                                e.live.extract_eta = eta;
                                e.live.extract_index = index as u32 + 1;
                                e.live.extract_count = count;
                            });
                            this.mark_dirty();
                        }
                    })
                };
                let result = crate::unpack::extract(archive, &dest, &passwords, &progress);
                finished.store(true, Ordering::Relaxed);
                let _ = ticker.join();
                match result {
                    Ok(out) => {
                        files += out.files;
                        let dest = if fresh && s.extract_skip_single_folder {
                            crate::unpack::lift_single_folder(&dest)
                        } else {
                            dest
                        };
                        dests.push(dest.to_string_lossy().into_owned());
                        for p in crate::unpack::parts_of(archive) {
                            let done = match s.archive_after_extract.as_str() {
                                "delete" => std::fs::remove_file(&p),
                                "recycle" => crate::shred::to_recycle_bin(&p),
                                "shred" => crate::shred::shred_path(&p, s.shred_passes).map(|_| ()),
                                _ => Ok(()),
                            };
                            if let Err(e) = done {
                                tracing::warn!(
                                    "could not remove {} after extracting: {e}",
                                    p.display()
                                );
                            }
                        }
                    }
                    Err(e) if crate::unpack::is_wrong_password(&e) && ask => {
                        error = Some((
                            "choose".into(),
                            "the archive is locked. Choose which saved password to use".into(),
                        ));
                    }
                    Err(e) if crate::unpack::is_wrong_password(&e) => {
                        error = Some(("password".into(), "the archive needs a password that is not in Settings → Files → Passwords for archives".into()));
                    }
                    Err(e) => error = Some(("failed".into(), format!("{e:#}"))),
                }
            }
            this.with_entry(&id, |e| {
                e.live.extract_done = 0;
                e.live.extract_total = 0;
                e.live.extract_files = 0;
                e.live.extract_files_total = 0;
                e.live.extract_file = None;
                e.live.extract_speed = 0;
                e.live.extract_eta = None;
                e.live.extract_index = 0;
                e.live.extract_count = 0;
            });
            this.with_entry(&id, |e| match &error {
                Some((state, why)) => {
                    e.rec.extract_state = state.clone();
                    e.rec.extract_detail = Some(why.clone());
                }
                None => {
                    e.rec.extract_state = "done".into();
                    e.rec.extract_detail = Some(format!("{files}\n{}", dests.join("\n")));
                }
            });
            this.mark_dirty();
            this.save_needed.store(true, Ordering::Relaxed);
        });
        true
    }

    pub(super) fn after_download(self: &Arc<Self>, rec: DownloadRecord) {
        let s = self.settings();
        if s.history_enabled {
            self.history.record(&rec, now_ms());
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
            let files: Vec<PathBuf> = downloaded_files(&rec)
                .into_iter()
                .filter(|f| matches_extension(f, &s.cloud_scan_extensions))
                .collect();
            self.cloud_scan(&rec, files, s.cloud_scan_limit_mb, None);
        }
        if cfg!(all(unix, not(target_os = "macos"))) || !s.mark_downloads {
            return;
        }
        let files = downloaded_files(&rec);
        if files.is_empty() {
            return;
        }
        let this = self.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if crate::security::smartscreen_status() != "on" {
                return;
            }
            let mut marked = 0;
            for f in &files {
                if crate::security::mark_from_internet(f, &rec.url, rec.referrer.as_deref()) {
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

    fn emit_cloud(&self, id: &str) {
        use tauri::Emitter;
        if let Some(r) = self.cloud_reports.lock().get(id).cloned() {
            let _ = self.app.emit(super::EVT_CLOUD, r);
        }
    }

    pub fn cloud_report(&self, id: &str) -> Option<CloudReport> {
        self.cloud_reports.lock().get(id).cloned()
    }

    pub fn stop_cloud_scan(&self, id: &str) {
        if let Some(stop) = self.cloud_stops.lock().get(id) {
            stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn reveal_path_of(&self, id: &str, path: &str) -> Result<PathBuf> {
        let rec = self.record(id)?;
        let base = std::fs::canonicalize(&rec.dir).context("the download folder was not found")?;
        let target = std::fs::canonicalize(path).context("the file was not found")?;
        if !target.starts_with(&base) {
            bail!("the file is not inside the download folder");
        }
        Ok(target)
    }

    fn cloud_scanning(&self) -> HashSet<String> {
        let stops = self.cloud_stops.lock();
        let mut ids: HashSet<String> = stops.keys().cloned().collect();
        if stops.contains_key(ALL_REPORT) {
            if let Some(r) = self.cloud_reports.lock().get(ALL_REPORT) {
                ids.extend(r.ids.iter().cloned());
            }
        }
        ids
    }

    fn cloud_options(&self) -> crate::cloudscan::Options {
        let s = self.settings();
        crate::cloudscan::Options {
            compress: s.cloud_compress_uploads,
            connections: s.cloud_connections as usize,
            cache: s
                .cloud_fingerprint_cache
                .then(|| self.paths.data.join("cloud-fingerprints.json")),
        }
    }

    pub fn scan_all_in_cloud(self: &Arc<Self>) -> Result<usize> {
        let s = self.settings();
        if !s.cloud_scan_accepted {
            bail!("accept the Cloud Malware Scan License Agreement first");
        }
        if self.cloud_stops.lock().contains_key(ALL_REPORT) {
            bail!("Multron Cloud is already scanning all downloads");
        }
        let busy = self.cloud_scanning();
        let records: Vec<DownloadRecord> = self
            .entries
            .lock()
            .iter()
            .filter(|e| e.rec.status == Status::Completed && !busy.contains(&e.rec.id))
            .map(|e| e.rec.clone())
            .collect();
        let mut seen = HashSet::new();
        let mut jobs: Vec<(PathBuf, String, String, PathBuf)> = Vec::new();
        let mut ids: Vec<String> = Vec::new();
        for rec in &records {
            if jobs.len() >= MAX_ALL_FILES {
                break;
            }
            let mut added = false;
            for f in downloaded_files(rec) {
                if jobs.len() >= MAX_ALL_FILES {
                    break;
                }
                if seen.insert(f.clone()) {
                    jobs.push((f, rec.id.clone(), rec.name.clone(), PathBuf::from(&rec.dir)));
                    added = true;
                }
            }
            if added {
                ids.push(rec.id.clone());
            }
        }
        if jobs.is_empty() {
            bail!("there are no finished downloads to scan");
        }
        let limit_mb = s.cloud_scan_manual_limit_mb;
        let stop = Arc::new(AtomicBool::new(false));
        self.cloud_stops
            .lock()
            .insert(ALL_REPORT.into(), stop.clone());
        self.cloud_reports.lock().insert(
            ALL_REPORT.into(),
            CloudReport {
                id: ALL_REPORT.into(),
                name: "All downloads".into(),
                running: true,
                total: jobs.len(),
                current: jobs.first().map(|(p, _, n, b)| all_name(n, b, p)),
                state: "scanning".into(),
                ids: ids.clone(),
                started_ms: now_ms(),
                ..Default::default()
            },
        );
        for id in &ids {
            self.with_entry(id, |e| {
                begin_cloud(&mut e.rec);
            });
        }
        self.emit_cloud(ALL_REPORT);
        self.mark_dirty();
        let count = jobs.len();
        let this = self.clone();
        let options = self.cloud_options();
        let sources: HashMap<String, (String, Option<String>)> = if s.cloud_send_threat_urls {
            ids.iter()
                .filter_map(|id| {
                    self.with_entry(id, |e| {
                        (id.clone(), (e.rec.url.clone(), e.rec.referrer.clone()))
                    })
                })
                .collect()
        } else {
            HashMap::new()
        };
        tauri::async_runtime::spawn(async move {
            let files: Vec<PathBuf> = jobs.iter().map(|j| j.0.clone()).collect();
            let mut threats = Vec::new();
            let mut per: HashMap<String, Vec<(PathBuf, crate::cloudscan::FileVerdict)>> =
                HashMap::new();
            let summary = crate::cloudscan::scan(
                &files,
                limit_mb,
                &options,
                &stop,
                |index, stage| {
                    if let Some(r) = this.cloud_reports.lock().get_mut(ALL_REPORT) {
                        r.stage(stage);
                        r.current = jobs.get(index).map(|(p, _, n, b)| all_name(n, b, p));
                    }
                    this.emit_cloud(ALL_REPORT);
                },
                |index, verdict| {
                    if let Some((path, id, _, _)) = jobs.get(index) {
                        if let Some(source) = sources.get(id).filter(|_| verdict.is_threat()) {
                            threats.push(threat_source(path, verdict, source));
                        }
                    }
                    if let Some((path, id, name, base)) = jobs.get(index) {
                        per.entry(id.clone())
                            .or_default()
                            .push((path.clone(), verdict.clone()));
                        if let Some(r) = this.cloud_reports.lock().get_mut(ALL_REPORT) {
                            r.add(id, all_name(name, base, path), path, verdict);
                        }
                    }
                    this.emit_cloud(ALL_REPORT);
                },
            )
            .await;
            send_threat_sources(threats);
            let stopped = stop.load(Ordering::Relaxed);
            this.cloud_stops.lock().remove(ALL_REPORT);
            for id in &ids {
                let result = per
                    .get(id)
                    .map(|list| crate::cloudscan::summarize(list, limit_mb));
                this.with_entry(id, |e| match &result {
                    Some(r) => end_cloud(&mut e.rec, Some((r.state, r.detail.clone()))),
                    None if summary.state == "error" => {
                        end_cloud(&mut e.rec, Some(("error", summary.detail.clone())))
                    }
                    None => end_cloud(&mut e.rec, None),
                });
            }
            let done = this
                .cloud_reports
                .lock()
                .get(ALL_REPORT)
                .map(|r| r.done)
                .unwrap_or(0);
            let mut detail = summary.detail.clone();
            if stopped {
                detail = format!("{detail} (stopped after {done} of {} files)", files.len());
            }
            if let Some(r) = this.cloud_reports.lock().get_mut(ALL_REPORT) {
                r.running = false;
                r.finished_ms = now_ms();
                r.stopped = stopped;
                r.current = None;
                r.summary = Some(detail.clone());
                r.state = summary.state.to_string();
            }
            this.emit_cloud(ALL_REPORT);
            match summary.state {
                "threat" | "suspicious" => this.notify(None, "threat", &detail),
                "clean" | "unknown" => this.notify(None, "scan_cloud", &this.word("no_threat")),
                state => this.notify(None, "scan_cloud", &this.word(unfinished_word(state))),
            }
            this.mark_dirty();
            this.save_needed.store(true, Ordering::Relaxed);
        });
        Ok(count)
    }

    pub fn scan_in_cloud(self: &Arc<Self>, id: &str) -> Result<()> {
        let s = self.settings();
        if !s.cloud_scan_accepted {
            bail!("accept the Cloud Malware Scan License Agreement first");
        }
        let rec = self.record(id)?;
        if rec.status != Status::Completed {
            bail!("the download is not finished yet");
        }
        if self.cloud_scanning().contains(&rec.id) {
            bail!("Multron Cloud is already scanning this download");
        }
        let files = downloaded_files(&rec);
        if files.is_empty() {
            bail!("the downloaded files were not found");
        }
        self.cloud_scan(&rec, files, s.cloud_scan_manual_limit_mb, None);
        Ok(())
    }

    pub async fn scan_locked_in_cloud(self: &Arc<Self>, id: &str, password: String) -> Result<()> {
        let s = self.settings();
        if !s.cloud_scan_accepted {
            bail!("accept the Cloud Malware Scan License Agreement first");
        }
        let rec = self.record(id)?;
        if self.cloud_scanning().contains(&rec.id) {
            bail!("Multron Cloud is already scanning this download");
        }
        let archives: Vec<PathBuf> = downloaded_files(&rec)
            .into_iter()
            .filter(|f| {
                matches!(
                    crate::archive::locked(f),
                    Some(crate::archive::Kind::Zip | crate::archive::Kind::SevenZip)
                )
            })
            .collect();
        if archives.is_empty() {
            bail!("no password-protected ZIP or 7z archive was found in this download");
        }
        let work = self
            .paths
            .data
            .join("cloud-scan")
            .join(uuid::Uuid::new_v4().to_string());
        let dir = work.clone();
        let extracted = tauri::async_runtime::spawn_blocking(move || {
            let mut out = crate::archive::Extracted::default();
            for (i, archive) in archives.iter().enumerate() {
                let part = crate::archive::extract(archive, &password, &dir.join(i.to_string()))?;
                out.files.extend(part.files);
                out.skipped += part.skipped;
            }
            Ok::<_, anyhow::Error>(out)
        })
        .await
        .map_err(|e| anyhow!("{e}"))?;
        let extracted = match extracted {
            Ok(x) => x,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&work);
                if crate::archive::is_wrong_password(&e) {
                    bail!("the password is wrong");
                }
                return Err(e);
            }
        };
        if extracted.files.is_empty() {
            let _ = std::fs::remove_dir_all(&work);
            bail!("the archive has no files that can be scanned");
        }
        self.cloud_scan(
            &rec,
            extracted.files,
            s.cloud_scan_manual_limit_mb,
            Some((work, extracted.skipped)),
        );
        Ok(())
    }

    fn cloud_scan(
        self: &Arc<Self>,
        rec: &DownloadRecord,
        files: Vec<PathBuf>,
        limit_mb: u32,
        unpacked: Option<(PathBuf, usize)>,
    ) {
        if files.is_empty() {
            return;
        }
        let id = rec.id.clone();
        let name = rec.name.clone();
        let base = PathBuf::from(&rec.dir);
        let stop = Arc::new(AtomicBool::new(false));
        self.cloud_stops.lock().insert(id.clone(), stop.clone());
        self.cloud_reports.lock().insert(
            id.clone(),
            CloudReport {
                id: id.clone(),
                name: name.clone(),
                running: true,
                total: files.len(),
                state: "scanning".into(),
                started_ms: now_ms(),
                ..Default::default()
            },
        );
        self.emit_cloud(&id);
        self.with_entry(&id, |e| {
            begin_cloud(&mut e.rec);
        });
        self.mark_dirty();
        let this = self.clone();
        let options = self.cloud_options();
        let source = self
            .settings()
            .cloud_send_threat_urls
            .then(|| (rec.url.clone(), rec.referrer.clone()));
        tauri::async_runtime::spawn(async move {
            let is_unpacked = unpacked.is_some();
            let mut threats = Vec::new();
            let mut summary = crate::cloudscan::scan(
                &files,
                limit_mb,
                &options,
                &stop,
                |index, stage| {
                    if let Some(r) = this.cloud_reports.lock().get_mut(&id) {
                        r.stage(stage);
                        r.current = files.get(index).map(|p| shown_name(&base, p, is_unpacked));
                    }
                    this.emit_cloud(&id);
                },
                |index, verdict| {
                    if let (Some(path), Some(source)) = (files.get(index), &source) {
                        if verdict.is_threat() {
                            threats.push(threat_source(path, verdict, source));
                        }
                    }
                    if let (Some(path), Some(r)) =
                        (files.get(index), this.cloud_reports.lock().get_mut(&id))
                    {
                        r.add(&id, shown_name(&base, path, is_unpacked), path, verdict);
                    }
                    this.emit_cloud(&id);
                },
            )
            .await;
            send_threat_sources(threats);
            let stopped = stop.load(Ordering::Relaxed);
            this.cloud_stops.lock().remove(&id);
            let done = this
                .cloud_reports
                .lock()
                .get(&id)
                .map(|r| r.done)
                .unwrap_or(0);
            if stopped {
                summary.detail = format!(
                    "{} (stopped after {done} of {} files)",
                    summary.detail,
                    files.len()
                );
                if done == 0 {
                    summary.state = "skipped";
                }
            }
            if let Some(r) = this.cloud_reports.lock().get_mut(&id) {
                r.running = false;
                r.finished_ms = now_ms();
                r.stopped = stopped;
                r.current = None;
                r.summary = Some(summary.detail.clone());
                r.state = summary.state.to_string();
            }
            this.emit_cloud(&id);
            if let Some((work, skipped)) = unpacked {
                let _ = std::fs::remove_dir_all(&work);
                summary.detail = if skipped > 0 {
                    format!(
                        "{} (inside the archive; {skipped} files over 100 MB were not checked)",
                        summary.detail
                    )
                } else {
                    format!("{} (inside the archive)", summary.detail)
                };
            }
            let nothing_checked = stopped && done == 0;
            this.with_entry(&id, |e| {
                let result = (!nothing_checked).then(|| (summary.state, summary.detail.clone()));
                end_cloud(&mut e.rec, result);
            });
            let s = this.settings();
            let mut moved = 0;
            if summary.state == "threat" && s.cloud_quarantine {
                let findings = this
                    .cloud_reports
                    .lock()
                    .get(&id)
                    .map(|r| r.findings.clone())
                    .unwrap_or_default();
                let mut targets: Vec<(PathBuf, String)> = findings
                    .iter()
                    .filter(|f| f.verdict == "malicious")
                    .map(|f| (PathBuf::from(&f.path), f.detail.clone()))
                    .filter(|(p, _)| p.is_file())
                    .collect();
                if targets.is_empty() {
                    if let Ok(rec) = this.record(&id) {
                        targets = downloaded_files(&rec)
                            .into_iter()
                            .map(|p| (p, summary.detail.clone()))
                            .collect();
                    }
                }
                moved = this.protection.quarantine_files(&id, &targets);
                if moved > 0 {
                    this.with_entry(&id, |e| e.rec.quarantined = true);
                    this.toast("warning", format!("{name}: moved to quarantine"));
                }
            }
            this.protection.prune(s.cloud_history_days);
            if s.cloud_history && summary.state != "locked" && !nothing_checked {
                let (files, threats) = this
                    .cloud_reports
                    .lock()
                    .get(&id)
                    .map(|r| (r.done, r.threats + r.suspicious))
                    .unwrap_or((0, 0));
                this.protection.record(crate::protection::HistoryEntry {
                    download: id.clone(),
                    name: name.clone(),
                    state: summary.state.to_string(),
                    detail: summary.detail.clone(),
                    files,
                    threats,
                    quarantined: moved > 0,
                    ..Default::default()
                });
            }
            match summary.state {
                "threat" | "suspicious" => {
                    this.notify(Some(&id), "threat", &format!("{name}: {}", summary.detail));
                    this.toast("error", format!("{name}: {}", summary.detail));
                }
                "clean" | "unknown" => {
                    this.notify(
                        Some(&id),
                        "scan_cloud",
                        &format!("{name}: {}", this.word("no_threat")),
                    );
                }
                "locked" => {}
                state => {
                    this.notify(
                        Some(&id),
                        "scan_cloud",
                        &format!("{name}: {}", this.word(unfinished_word(state))),
                    );
                }
            }
            this.mark_dirty();
            this.save_needed.store(true, Ordering::Relaxed);
        });
    }

    pub(super) fn run_on_complete(&self, rec: &DownloadRecord) {
        let command = self.settings.read().on_complete_command.trim().to_string();
        if command.is_empty() {
            return;
        }
        let file = match rec.media.as_ref().and_then(|m| m.files.first()) {
            Some(f) => PathBuf::from(f),
            None => rec.path(),
        };
        let quote = |p: &str| format!("\"{}\"", p.replace('"', ""));
        let line = command
            .replace("{file}", &quote(&file.to_string_lossy()))
            .replace("{dir}", &quote(&rec.dir))
            .replace("{name}", &quote(&rec.name))
            .replace("{url}", &quote(&rec.url));
        if let Err(e) = shell(&line).spawn() {
            tracing::warn!("on-complete command failed: {e}");
        }
    }

    pub async fn torrent_recheck(self: &Arc<Self>, id: &str) -> Result<()> {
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
        self.mark_dirty();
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

    fn rss_path(&self) -> PathBuf {
        self.paths.data.join("rss.json")
    }

    fn with_rss<T>(&self, f: impl FnOnce(&mut RssStore) -> T) -> T {
        let mut st = self.auto.lock();
        if st.rss.is_none() {
            let loaded = std::fs::read(self.rss_path())
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            st.rss = Some(loaded);
        }
        f(st.rss.as_mut().expect("loaded above"))
    }

    fn save_rss(&self) {
        let data = self.with_rss(|r| serde_json::to_vec(r).ok());
        if let Some(bytes) = data {
            let _ = std::fs::write(self.rss_path(), bytes);
        }
    }

    pub fn rss_views(&self) -> Vec<FeedView> {
        let feeds = self.settings().rss_feeds.clone();
        self.with_rss(|r| {
            let downloaded: HashSet<&String> = r.downloaded.iter().collect();
            feeds
                .iter()
                .map(|f| {
                    let state = r.feeds.get(&f.url).cloned().unwrap_or_default();
                    let done = state
                        .items
                        .iter()
                        .filter(|i| downloaded.contains(&i.id))
                        .map(|i| i.id.clone())
                        .collect();
                    FeedView {
                        url: f.url.clone(),
                        name: if f.name.trim().is_empty() {
                            state.title.clone().unwrap_or_else(|| f.url.clone())
                        } else {
                            f.name.clone()
                        },
                        enabled: f.enabled,
                        state,
                        downloaded: done,
                    }
                })
                .collect()
        })
    }

    pub async fn refresh_rss(self: &Arc<Self>) -> Result<usize> {
        {
            let mut st = self.auto.lock();
            if st.rss_busy {
                return Ok(0);
            }
            st.rss_busy = true;
            st.rss_last = Some(Instant::now());
        }
        let s = self.settings();
        let mut added = 0;
        for feed in s.rss_feeds.iter().filter(|f| f.enabled) {
            let result = async {
                let resp = self
                    .api_client
                    .get(&feed.url)
                    .timeout(Duration::from_secs(30))
                    .send()
                    .await?
                    .error_for_status()?;
                Ok::<_, anyhow::Error>(resp.text().await?)
            }
            .await;
            let (title, items, error) = match result {
                Ok(xml) => {
                    let (title, items) = rss::parse(&xml);
                    let items = crate::feeds::only_matching(&feed.url, items);
                    if items.is_empty() && title.is_none() {
                        (
                            None,
                            Vec::new(),
                            Some("not an RSS or Atom feed".to_string()),
                        )
                    } else {
                        (title, items, None)
                    }
                }
                Err(e) => (None, Vec::new(), Some(format!("{e:#}"))),
            };
            let matched: Vec<(RssItem, crate::settings::RssRule)> = self.with_rss(|r| {
                let state = r.feeds.entry(feed.url.clone()).or_default();
                state.error = error.clone();
                state.updated = Some(now_ms());
                if error.is_none() {
                    state.title = title.clone().or(state.title.take());
                    let mut merged = items.clone();
                    for old in &state.items {
                        if !merged.iter().any(|i| i.id == old.id) {
                            merged.push(old.clone());
                        }
                    }
                    merged.truncate(RSS_KEEP_ITEMS);
                    state.items = merged;
                }
                let downloaded: HashSet<String> = r.downloaded.iter().cloned().collect();
                items
                    .iter()
                    .filter(|i| !downloaded.contains(&i.id))
                    .filter_map(|i| {
                        s.rss_rules
                            .iter()
                            .find(|rule| rss::matches(rule, &feed.url, &i.title))
                            .map(|rule| (i.clone(), rule.clone()))
                    })
                    .collect()
            });
            for (item, rule) in matched {
                if self
                    .rss_add(&item, &rule.save_dir, rule.start_paused)
                    .await
                    .is_ok()
                {
                    added += 1;
                }
            }
        }
        self.save_rss();
        self.auto.lock().rss_busy = false;
        if added > 0 && !s.hide_add_download_window {
            self.toast("info", format!("RSS: {added} new downloads"));
        }
        let _ = self.app.emit("rss://changed", ());
        Ok(added)
    }

    async fn rss_add(self: &Arc<Self>, item: &RssItem, dir: &str, paused: bool) -> Result<String> {
        let id = self
            .add(AddRequest {
                url: item.download.clone(),
                kind: Some("auto".into()),
                dir: (!dir.trim().is_empty()).then(|| dir.trim().to_string()),
                page_title: Some(item.title.clone()),
                start_paused: paused,
                silent: self.settings().hide_add_download_window,
                ..Default::default()
            })
            .await?;
        self.remember_rss_item(&item.id);
        Ok(id)
    }

    fn remember_rss_item(&self, item_id: &str) {
        self.with_rss(|r| {
            if r.downloaded.iter().any(|d| d == item_id) {
                return;
            }
            r.downloaded.push(item_id.to_string());
            let len = r.downloaded.len();
            if len > RSS_KEEP_DOWNLOADED {
                r.downloaded.drain(0..len - RSS_KEEP_DOWNLOADED);
            }
        });
    }

    pub fn rss_mark(&self, feed: &str, item_id: &str) -> Result<()> {
        let known = self.with_rss(|r| {
            r.feeds
                .get(feed)
                .is_some_and(|f| f.items.iter().any(|i| i.id == item_id))
        });
        anyhow::ensure!(known, "item not found");
        self.remember_rss_item(item_id);
        self.save_rss();
        let _ = self.app.emit("rss://changed", ());
        Ok(())
    }

    pub async fn rss_download(self: &Arc<Self>, feed: &str, item_id: &str) -> Result<String> {
        let item = self
            .with_rss(|r| {
                r.feeds
                    .get(feed)
                    .and_then(|f| f.items.iter().find(|i| i.id == item_id).cloned())
            })
            .ok_or_else(|| anyhow!("item not found"))?;
        let id = self.rss_add(&item, "", false).await?;
        self.save_rss();
        let _ = self.app.emit("rss://changed", ());
        Ok(id)
    }
}

const KEPT_RESULTS: &[&str] = &[
    "clean",
    "unknown",
    "partial",
    "threat",
    "suspicious",
    "locked",
];

fn unfinished_word(state: &str) -> &'static str {
    match state {
        "partial" => "partly_scanned",
        "error" => "scan_not_finished",
        _ => "not_scanned",
    }
}

pub(crate) fn begin_cloud(rec: &mut DownloadRecord) {
    if rec.cloud_state != "scanning" {
        rec.cloud_before = Some((rec.cloud_state.clone(), rec.cloud_detail.clone()));
    }
    rec.cloud_state = "scanning".into();
    rec.cloud_detail = None;
}

pub(crate) fn end_cloud(rec: &mut DownloadRecord, result: Option<(&str, String)>) {
    let before = rec.cloud_before.take();
    let failed = result.as_ref().is_none_or(|(state, _)| *state == "error");
    if failed {
        if let Some((state, detail)) = before.filter(|(s, _)| KEPT_RESULTS.contains(&s.as_str())) {
            rec.cloud_state = state;
            rec.cloud_detail = detail;
            return;
        }
    }
    match result {
        Some((state, detail)) => {
            rec.cloud_state = state.into();
            rec.cloud_detail = Some(detail);
            rec.cloud_scanned_at = Some(now_ms());
        }
        None => {
            rec.cloud_state.clear();
            rec.cloud_detail = None;
        }
    }
}

fn threat_source(
    path: &std::path::Path,
    verdict: &crate::cloudscan::FileVerdict,
    (url, page): &(String, Option<String>),
) -> crate::cloudscan::SourceReport {
    crate::cloudscan::SourceReport {
        sha256: verdict.sha256.clone(),
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        verdict: verdict.verdict.clone(),
        url: url.clone(),
        page: page.clone(),
    }
}

fn send_threat_sources(threats: Vec<crate::cloudscan::SourceReport>) {
    if threats.is_empty() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let sent = crate::cloudscan::report_sources(threats).await;
        if sent > 0 {
            tracing::info!("sent the download address of {sent} threat(s) to Multron Cloud");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_come_back_soon_after_you_return() {
        assert!(idle_cache_for(Some(600)) <= Duration::from_secs(1));
        assert!(idle_cache_for(Some(5)) + Duration::from_secs(5) < Duration::from_secs(60));
    }

    #[test]
    fn reads_idle_time_from_system_tools() {
        let ioreg = "    |   \"HIDIdleTime\" = 754000000000
    |   \"Other\" = 1";
        assert_eq!(parse_ioreg_idle(ioreg), Some(754));
        assert_eq!(parse_ioreg_idle("nothing"), None);
        assert_eq!(
            parse_gdbus_idle(
                "(uint64 125000,)
"
            ),
            Some(125)
        );
        assert_eq!(parse_gdbus_idle(""), None);
    }

    #[test]
    fn tells_battery_from_mains() {
        assert_eq!(
            parse_pmset(
                "Now drawing from 'Battery Power'
 -InternalBattery-0 80%"
            ),
            Some(true)
        );
        assert_eq!(
            parse_pmset(
                "Now drawing from 'AC Power'
"
            ),
            Some(false)
        );
        assert_eq!(parse_pmset(""), None);
        let s = |k: &str, v: &str| (k.to_string(), v.to_string());
        assert_eq!(power_from_supplies(&[s("Mains", "1")]), None, "a desktop");
        assert_eq!(
            power_from_supplies(&[s("Mains", "0"), s("Battery", "Discharging")]),
            Some(true)
        );
        assert_eq!(
            power_from_supplies(&[s("Mains", "1"), s("Battery", "Charging")]),
            Some(false)
        );
        assert_eq!(
            power_from_supplies(&[s("Battery", "Discharging")]),
            Some(true)
        );
        assert_eq!(power_from_supplies(&[s("Battery", "Full")]), Some(false));
    }

    #[test]
    fn a_failed_or_stopped_scan_keeps_the_last_result() {
        let mut rec = blank_record("https://example.com/setup.exe");
        rec.cloud_state = "clean".into();
        rec.cloud_detail = Some("Multron Cloud".into());
        begin_cloud(&mut rec);
        assert_eq!(rec.cloud_state, "scanning");
        end_cloud(
            &mut rec,
            Some(("error", "Multron Cloud: HTTP error: 502 Bad Gateway".into())),
        );
        assert_eq!(rec.cloud_state, "clean");
        assert_eq!(rec.cloud_detail.as_deref(), Some("Multron Cloud"));
        assert!(rec.cloud_before.is_none());

        begin_cloud(&mut rec);
        end_cloud(&mut rec, None);
        assert_eq!(rec.cloud_state, "clean");

        begin_cloud(&mut rec);
        end_cloud(
            &mut rec,
            Some(("threat", "Multron Cloud: setup.exe: Trojan".into())),
        );
        assert_eq!(rec.cloud_state, "threat");

        let mut fresh = blank_record("https://example.com/new.exe");
        begin_cloud(&mut fresh);
        end_cloud(&mut fresh, Some(("error", "server error".into())));
        assert_eq!(fresh.cloud_state, "error");
        let mut stopped = blank_record("https://example.com/other.exe");
        begin_cloud(&mut stopped);
        end_cloud(&mut stopped, None);
        assert_eq!(stopped.cloud_state, "");
    }

    #[test]
    fn a_restart_during_a_scan_brings_the_last_result_back() {
        let mut rec = blank_record("https://example.com/setup.exe");
        rec.cloud_state = "unknown".into();
        begin_cloud(&mut rec);
        let saved: DownloadRecord =
            serde_json::from_str(&serde_json::to_string(&rec).unwrap()).unwrap();
        let mut loaded = saved;
        end_cloud(&mut loaded, None);
        assert_eq!(loaded.cloud_state, "unknown");
    }

    #[test]
    fn cloud_reports_count_results_and_keep_problems() {
        use crate::cloudscan::FileVerdict;
        let base = Path::new("/d/Movie Pack");
        let mut r = CloudReport {
            total: 4,
            ..Default::default()
        };
        let v = |verdict: &str, detail: &str| FileVerdict::new(verdict, detail);
        let files = [
            base.join("movie.mkv"),
            base.join("extras").join("setup.exe"),
            base.join("codec.dll"),
            base.join("big.iso"),
        ];
        let verdicts = [
            v("clean", ""),
            v("malicious", "Trojan.Fake"),
            v("suspicious", "packed"),
            v("skipped", "larger than the 100 MB upload limit"),
        ];
        for (f, verdict) in files.iter().zip(&verdicts) {
            r.add("x", shown_name(base, f, false), f, verdict);
        }
        assert_eq!(
            (r.done, r.clean, r.threats, r.suspicious, r.not_checked),
            (4, 1, 1, 1, 1)
        );
        assert_eq!(r.findings.len(), 3);
        assert_eq!(
            r.findings[0].name,
            Path::new("extras").join("setup.exe").to_string_lossy()
        );
        assert_eq!(r.findings[0].detail, "Trojan.Fake");
        assert_eq!(
            shown_name(base, &PathBuf::from("/tmp/x/0001/inner.exe"), true),
            "inner.exe"
        );
    }

    #[test]
    fn names_files_in_the_all_downloads_report() {
        let base = Path::new("/d");
        assert_eq!(
            all_name("setup.exe", base, &base.join("setup.exe")),
            "setup.exe"
        );
        let inner = base.join("Movie Pack").join("extras").join("x.exe");
        let shown = all_name("Movie Pack", base, &inner);
        assert!(shown.starts_with("Movie Pack › "));
        assert!(shown.ends_with("x.exe"));
        assert!(!shown.contains("Movie Pack › Movie Pack"));
    }

    #[test]
    fn picks_files_for_the_automatic_cloud_scan() {
        let wanted: Vec<String> = ["exe", "ps1", "dmg", "appimage"]
            .iter()
            .map(|e| e.to_string())
            .collect();
        assert!(matches_extension(Path::new("C:/d/Setup.EXE"), &wanted));
        assert!(matches_extension(Path::new("/d/run.ps1"), &wanted));
        assert!(matches_extension(Path::new("/d/Installer.dmg"), &wanted));
        assert!(matches_extension(Path::new("/d/tool.AppImage"), &wanted));
        assert!(!matches_extension(Path::new("/d/movie.mkv"), &wanted));
        assert!(!matches_extension(Path::new("/d/notes.exe.txt"), &wanted));
        assert!(!matches_extension(Path::new("/d/exe"), &wanted));
        assert!(matches_extension(
            Path::new("/d/photos.zip"),
            &["zip".to_string()]
        ));
        assert!(!crate::settings::DEFAULT_CLOUD_EXTENSIONS.is_empty());
        let all = vec![crate::settings::ALL_FILES.to_string()];
        assert!(matches_extension(Path::new("/d/movie.mkv"), &all));
        assert!(matches_extension(Path::new("/d/README"), &all));
    }

    #[test]
    fn finds_media_files_whose_reported_name_was_mangled() {
        let dir = std::env::temp_dir().join(format!("mdm-id-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let real = dir.join("JİGOLOYA AŞIK [ATiiBYVBUlc].mp4");
        std::fs::write(&real, b"video").unwrap();
        std::fs::write(dir.join("JİGOLOYA AŞIK [ATiiBYVBUlc].f251.webm.part"), b"x").unwrap();
        let reported = dir.join("JGOLOYA AIK [ATiiBYVBUlc].mp4");
        assert_eq!(
            media_id("JGOLOYA AIK [ATiiBYVBUlc].mp4"),
            Some("ATiiBYVBUlc")
        );
        assert_eq!(media_id("holiday.mp4"), None);
        assert_eq!(find_by_media_id(&reported), Some(real));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn finds_every_file_of_a_multi_file_torrent() {
        let dir = std::env::temp_dir().join(format!("mdm-files-{}", uuid::Uuid::new_v4()));
        let top = dir.join("Album");
        std::fs::create_dir_all(top.join("CD2")).unwrap();
        std::fs::write(top.join("setup.exe"), b"x").unwrap();
        std::fs::write(top.join("CD2").join("track.mp3"), b"x").unwrap();
        let mut rec = super::super::blank_record("magnet:?xt=urn:btih:1");
        rec.kind = Kind::Torrent;
        rec.dir = dir.to_string_lossy().into_owned();
        rec.name = "Album".into();
        let files = downloaded_files(&rec);
        assert_eq!(
            files,
            vec![top.join("CD2").join("track.mp3"), top.join("setup.exe")]
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    fn sched(from: &str, to: &str, days: Vec<u8>) -> Settings {
        Settings {
            alt_schedule_from: from.into(),
            alt_schedule_to: to.into(),
            alt_schedule_days: days,
            ..Default::default()
        }
    }

    #[test]
    fn schedule_windows() {
        let day = sched("08:00", "20:00", vec![0, 1, 2, 3, 4]);
        assert!(in_schedule(&day, 0, 9 * 60));
        assert!(!in_schedule(&day, 0, 21 * 60));
        assert!(!in_schedule(&day, 5, 9 * 60));
        let night = sched("22:00", "07:00", vec![4]);
        assert!(in_schedule(&night, 4, 23 * 60));
        assert!(in_schedule(&night, 5, 6 * 60));
        assert!(!in_schedule(&night, 5, 8 * 60));
        assert!(!in_schedule(&night, 3, 23 * 60));
    }
}
