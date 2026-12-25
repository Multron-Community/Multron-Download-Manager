use super::*;

const LONGEST_KNOWN: Duration = Duration::from_secs(15);

pub(super) static IDLE: parking_lot::Mutex<Option<(Instant, Option<u64>)>> =
    parking_lot::Mutex::new(None);

#[cfg(windows)]
pub(super) fn read_idle_secs() -> Option<u64> {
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
pub(super) fn read_idle_secs() -> Option<u64> {
    let out = std::process::Command::new("ioreg")
        .args(["-c", "IOHIDSystem", "-d", "4"])
        .output()
        .ok()?;
    parse_ioreg_idle(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(any(target_os = "macos", test))]
pub(super) fn parse_ioreg_idle(text: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.contains("\"HIDIdleTime\""))?;
    let nanos: u64 = line.rsplit('=').next()?.trim().parse().ok()?;
    Some(nanos / 1_000_000_000)
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(super) fn read_idle_secs() -> Option<u64> {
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
pub(super) fn parse_gdbus_idle(text: &str) -> Option<u64> {
    let rest = text.trim().trim_start_matches('(').trim_start();
    let rest = rest.strip_prefix("uint64").unwrap_or(rest);
    let digits: String = rest
        .chars()
        .skip_while(|c| c.is_whitespace())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    Some(digits.parse::<u64>().ok()? / 1000)
}

pub(super) static BATTERY_PAUSED: parking_lot::Mutex<Option<Vec<String>>> =
    parking_lot::Mutex::new(None);

#[cfg(windows)]
pub(super) fn on_battery() -> Option<bool> {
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
pub(super) fn on_battery() -> Option<bool> {
    let out = std::process::Command::new("pmset")
        .args(["-g", "batt"])
        .output()
        .ok()?;
    parse_pmset(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(any(target_os = "macos", test))]
pub(super) fn parse_pmset(text: &str) -> Option<bool> {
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
pub(super) fn on_battery() -> Option<bool> {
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
pub(super) fn power_from_supplies(supplies: &[(String, String)]) -> Option<bool> {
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

pub(super) fn idle_cache_for(value: Option<u64>) -> Duration {
    if value.is_some_and(|v| v >= 30) {
        Duration::from_secs(1)
    } else {
        Duration::from_secs(10)
    }
}

pub(super) fn idle_secs() -> Option<u64> {
    static ASKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if cfg!(windows) {
        return read_idle_secs();
    }
    let known = *IDLE.lock();
    if known.is_none_or(|(at, value)| at.elapsed() >= idle_cache_for(value))
        && !ASKING.swap(true, Ordering::SeqCst)
    {
        std::thread::spawn(|| {
            let value = read_idle_secs();
            *IDLE.lock() = Some((Instant::now(), value));
            ASKING.store(false, Ordering::SeqCst);
        });
    }
    let (at, value) = known.filter(|(at, _)| at.elapsed() < LONGEST_KNOWN)?;
    value.map(|v| v + at.elapsed().as_secs())
}

#[cfg(windows)]
pub(super) fn keep_awake(on: bool) {
    use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_SYSTEM_REQUIRED};
    if on {
        unsafe {
            SetThreadExecutionState(ES_SYSTEM_REQUIRED);
        }
    }
}

#[cfg(not(windows))]
pub(super) fn inhibitor_command() -> std::process::Command {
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
pub(super) fn keep_awake(on: bool) {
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

#[cfg(windows)]
pub(super) fn windows_tool(name: &str, args: &[&str]) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new(util::system_tool(name));
    c.args(args).creation_flags(0x0800_0000);
    c
}

pub(super) fn system_action(action: &str) -> Result<()> {
    let mut cmd = match action {
        #[cfg(windows)]
        "sleep" => windows_tool("rundll32.exe", &["powrprof.dll,SetSuspendState", "0,1,0"]),
        #[cfg(target_os = "macos")]
        "sleep" => super::own_commands::shell("pmset sleepnow"),
        #[cfg(all(not(windows), not(target_os = "macos")))]
        "sleep" => super::own_commands::shell("systemctl suspend"),
        #[cfg(windows)]
        "shutdown" => windows_tool(
            "shutdown.exe",
            &[
                "/s",
                "/t",
                "60",
                "/c",
                "Multron Download Manager: downloads finished",
            ],
        ),
        #[cfg(target_os = "macos")]
        "shutdown" => {
            super::own_commands::shell("osascript -e 'tell app \"System Events\" to shut down'")
        }
        #[cfg(all(not(windows), not(target_os = "macos")))]
        "shutdown" => super::own_commands::shell("systemctl poweroff"),
        other => bail!("unknown action {other}"),
    };
    cmd.spawn()?;
    Ok(())
}

impl Manager {
    pub(super) fn busy(&self) -> bool {
        self.entries
            .lock()
            .iter()
            .any(|e| e.rec.status == Status::Active)
    }

    pub(super) fn keep_awake_tick(&self) {
        keep_awake(self.settings.read().prevent_sleep && self.busy());
    }

    pub(super) fn battery_tick(self: &Arc<Self>) {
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

    pub(crate) fn one_is_done(&self) {
        if self.settings.read().when_done != "nothing" {
            self.auto.lock().when_done_armed = true;
        }
    }

    pub(super) fn when_done_check(self: &Arc<Self>) {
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
            let _ = this
                .change_settings(|s| s.when_done = "nothing".into())
                .await;
            this.persisted().await;
            match action.as_str() {
                "quit" => crate::closing::ask(&this.app, 0),
                other => {
                    if let Err(e) = system_action(other) {
                        this.toast("error", format!("{e:#}"));
                    }
                }
            }
        });
    }
}
