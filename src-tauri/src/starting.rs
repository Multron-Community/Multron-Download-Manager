use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter};
use tokio::sync::Notify;

pub const EVT_STARTING: &str = "app://starting";
static BEGAN: OnceLock<Instant> = OnceLock::new();
static RUNNING: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
const FROM_THE_WINDOW: [&str; 3] = ["interface", "list", "ready"];
static WINDOW_READY: AtomicBool = AtomicBool::new(false);
static WINDOW_CAME: Notify = Notify::const_new();

pub fn begin() {
    let _ = BEGAN.set(Instant::now());
}

pub fn mark(what: &str) {
    if let Some(began) = BEGAN.get() {
        tracing::info!("start: {what} after {} ms", began.elapsed().as_millis());
    }
}

pub fn window_reached(what: &str) {
    if FROM_THE_WINDOW.contains(&what) {
        mark(what);
    }
    if what == "ready" {
        WINDOW_READY.store(true, Ordering::SeqCst);
        WINDOW_CAME.notify_waiters();
    }
}

pub async fn window_ready() {
    let came = WINDOW_CAME.notified();
    if !WINDOW_READY.load(Ordering::SeqCst) {
        came.await;
    }
}

pub fn running() -> Vec<&'static str> {
    RUNNING.lock().map(|r| r.clone()).unwrap_or_default()
}

pub struct Step {
    app: AppHandle,
    name: &'static str,
}

impl Step {
    pub fn new(app: &AppHandle, name: &'static str) -> Self {
        if let Ok(mut running) = RUNNING.lock() {
            running.push(name);
        }
        let _ = app.emit(EVT_STARTING, running());
        Self {
            app: app.clone(),
            name,
        }
    }
}

impl Drop for Step {
    fn drop(&mut self) {
        if let Ok(mut running) = RUNNING.lock() {
            if let Some(at) = running.iter().position(|n| *n == self.name) {
                running.remove(at);
            }
        }
        let _ = self.app.emit(EVT_STARTING, running());
        mark(self.name);
    }
}

const TRIES_KEY: &str = "MULTRON_START_TRIES";
const MOST_TRIES: u32 = 6;

fn next_try(plugin: &str, tried: Option<&str>) -> Option<u32> {
    let next = tried.and_then(|t| t.parse().ok()).unwrap_or(0u32) + 1;
    (plugin == "single-instance" && next <= MOST_TRIES).then_some(next)
}

pub fn failed(error: tauri::Error) -> ! {
    let tried = std::env::var(TRIES_KEY).ok();
    if let tauri::Error::PluginInitialization(plugin, reason) = &error {
        if let Some(next) = next_try(plugin, tried.as_deref()) {
            tracing::warn!(
                "the running copy closed while this one started, trying again: {reason}"
            );
            std::thread::sleep(Duration::from_millis(250) * next);
            again(next);
        }
    }
    tracing::error!("could not start Multron Download Manager: {error}");
    eprintln!("Could not start Multron Download Manager: {error}");
    crate::closing::end_with(1);
}

fn again(next: u32) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.args(std::env::args_os().skip(1))
        .env(TRIES_KEY, next.to_string());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let error = cmd.exec();
        tracing::warn!("could not start again: {error}");
    }
    #[cfg(not(unix))]
    if cmd.spawn().is_ok() {
        std::process::exit(0);
    }
}

pub fn succeeded() {
    std::env::remove_var(TRIES_KEY);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_during_closing_is_tried_again_a_few_times() {
        assert_eq!(next_try("single-instance", None), Some(1));
        assert_eq!(next_try("single-instance", Some("1")), Some(2));
        assert_eq!(next_try("single-instance", Some("text")), Some(1));
        assert_eq!(
            next_try("single-instance", Some(&MOST_TRIES.to_string())),
            None
        );
        assert_eq!(next_try("window-state", None), None);
    }
}
