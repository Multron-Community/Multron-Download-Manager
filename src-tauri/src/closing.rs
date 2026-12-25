use std::future::Future;
#[cfg(unix)]
use std::sync::atomic::AtomicI32;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tauri::{AppHandle, Manager as _};

use crate::manager::Manager;

const OPEN: u8 = 0;
const SAVING: u8 = 1;
const SAVED: u8 = 2;

const LONGEST_SAVE: Duration = Duration::from_secs(20);
const LONGEST_GOODBYE: Duration = Duration::from_secs(5);
const LONGEST_SILENCE: Duration = Duration::from_secs(6);
#[cfg(not(windows))]
const LAST_CALLS: Duration = Duration::from_millis(40);

static STAGE: AtomicU8 = AtomicU8::new(OPEN);
static ANNOUNCED: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
static REOPEN: Mutex<Reopen> = Mutex::new(Reopen::Unasked);
#[cfg(unix)]
static CODE: AtomicI32 = AtomicI32::new(0);

#[derive(Debug, PartialEq, Eq)]
enum Reopen {
    Unasked,
    With(Vec<String>),
    Answered,
}

impl Reopen {
    fn ask(&mut self, args: Vec<String>) -> Option<Vec<String>> {
        match self {
            Reopen::Answered => return Some(args),
            Reopen::With(earlier) if !earlier.is_empty() => {}
            _ => *self = Reopen::With(args),
        }
        None
    }

    fn answer(&mut self) -> Option<Vec<String>> {
        match std::mem::replace(self, Reopen::Answered) {
            Reopen::With(args) => Some(args),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Next {
    Save,
    Wait,
    Leave,
}

fn next(stage: &AtomicU8) -> Next {
    match stage.compare_exchange(OPEN, SAVING, Ordering::SeqCst, Ordering::SeqCst) {
        Ok(_) => Next::Save,
        Err(SAVING) => Next::Wait,
        Err(_) => Next::Leave,
    }
}

#[cfg(unix)]
pub fn skip_farewells() {
    extern "C" fn end() {
        unsafe { libc::_exit(CODE.load(Ordering::SeqCst)) }
    }
    unsafe {
        libc::atexit(end);
    }
}

#[cfg(windows)]
pub fn skip_farewells() {}

pub fn end_with(code: i32) -> ! {
    #[cfg(unix)]
    CODE.store(code, Ordering::SeqCst);
    std::process::exit(code)
}

pub fn announce() {
    ANNOUNCED.store(true, Ordering::SeqCst);
}

pub fn active() -> bool {
    ANNOUNCED.load(Ordering::SeqCst) || STAGE.load(Ordering::SeqCst) != OPEN
}

pub fn saved() -> bool {
    STAGE.load(Ordering::SeqCst) == SAVED
}

pub fn reopen_with(args: Vec<String>) {
    if let Some(late) = REOPEN.lock().ask(args) {
        crate::display::relaunch_with(&late);
    }
}

pub fn reopens() -> bool {
    matches!(*REOPEN.lock(), Reopen::With(_))
}

pub fn take_reopen() -> Option<Vec<String>> {
    REOPEN.lock().answer()
}

pub fn make_room(app: &AppHandle) {
    hear_waiting_starts();
    tauri_plugin_single_instance::destroy(app);
    crate::one_app::give_back();
    #[cfg(not(windows))]
    std::thread::sleep(LAST_CALLS);
}

#[cfg(windows)]
fn hear_waiting_starts() {
    use windows::Win32::UI::WindowsAndMessaging::{PeekMessageW, MSG, PM_NOREMOVE};
    let mut message = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
    }
}

#[cfg(not(windows))]
fn hear_waiting_starts() {}

pub async fn within_limit(work: impl Future<Output = ()> + Send + 'static) -> bool {
    finishes_within(LONGEST_SAVE, work).await
}

async fn finishes_within(limit: Duration, work: impl Future<Output = ()> + Send + 'static) -> bool {
    let task = tokio::spawn(work);
    match tokio::time::timeout(limit, task).await {
        Ok(Ok(())) => true,
        Ok(Err(e)) => {
            tracing::warn!("closing did not finish cleanly: {e}");
            false
        }
        Err(_) => {
            tracing::warn!("closing took longer than {} s", limit.as_secs());
            false
        }
    }
}

pub fn begin() -> bool {
    next(&STAGE) == Next::Save
}

pub async fn save(mgr: &Arc<Manager>) {
    let mgr = mgr.clone();
    within_limit(async move { mgr.shutdown().await }).await;
}

#[cfg(unix)]
pub fn close_when_told(app: &AppHandle) {
    use tokio::signal::unix::{signal, SignalKind};
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let (Ok(mut end), Ok(mut stop), Ok(mut hangup)) = (
            signal(SignalKind::terminate()),
            signal(SignalKind::interrupt()),
            signal(SignalKind::hangup()),
        ) else {
            return;
        };
        let name = tokio::select! {
            _ = end.recv() => "SIGTERM",
            _ = stop.recv() => "SIGINT",
            _ = hangup.recv() => "SIGHUP",
        };
        tracing::info!("{name}: closing");
        ask(&app, 0);
    });
}

pub fn ask(app: &AppHandle, code: i32) {
    announce();
    let late = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(LONGEST_SILENCE);
        if !begin() {
            return;
        }
        tracing::warn!("closing: the window does not react; saving without it");
        if let Some(mgr) = late.try_state::<Arc<Manager>>() {
            tauri::async_runtime::block_on(save(mgr.inner()));
        }
        leave(&late, code);
    });
    app.exit(code);
}

pub fn leave(app: &AppHandle, code: i32) {
    STAGE.store(SAVED, Ordering::SeqCst);
    #[cfg(unix)]
    CODE.store(code, Ordering::SeqCst);
    std::thread::spawn(move || {
        wait_for_the_end(LONGEST_GOODBYE, &BUSY);
        tracing::warn!("closing: everything is saved but the app is still there; ending it now");
        crate::cli_server::stop();
        if !crate::selfupdate::relaunches() {
            crate::display::relaunch_if_asked();
        }
        end_now(code);
    });
    app.exit(code);
}

pub fn undisturbed<T>(work: impl FnOnce() -> T) -> T {
    BUSY.store(true, Ordering::SeqCst);
    let done = work();
    BUSY.store(false, Ordering::SeqCst);
    done
}

fn wait_for_the_end(patience: Duration, busy: &AtomicBool) {
    let mut since = std::time::Instant::now();
    while since.elapsed() < patience {
        std::thread::sleep(patience / 40);
        if busy.load(Ordering::SeqCst) {
            since = std::time::Instant::now();
        }
    }
}

#[cfg(unix)]
fn end_now(code: i32) -> ! {
    unsafe { libc::_exit(code) }
}

#[cfg(windows)]
fn end_now(code: i32) -> ! {
    use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), code as u32);
    }
    std::process::exit(code)
}

pub fn hold_exit(app: &AppHandle, code: i32) -> bool {
    let Some(mgr) = app.try_state::<Arc<Manager>>() else {
        return false;
    };
    match next(&STAGE) {
        Next::Leave => false,
        Next::Wait => true,
        Next::Save => {
            tracing::info!("closing: saving");
            let mgr = mgr.inner().clone();
            let late = app.clone();
            tauri::async_runtime::spawn(async move {
                let started = std::time::Instant::now();
                save(&mgr).await;
                tracing::info!("closing: saved after {} ms", started.elapsed().as_millis());
                leave(&late, code);
            });
            for window in app.webview_windows().into_values() {
                let _ = window.hide();
            }
            crate::tray::remove(app);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_once_and_leaves_only_after_that() {
        let stage = AtomicU8::new(OPEN);
        assert_eq!(next(&stage), Next::Save);
        assert_eq!(next(&stage), Next::Wait);
        assert_eq!(next(&stage), Next::Wait);
        stage.store(SAVED, Ordering::SeqCst);
        assert_eq!(next(&stage), Next::Leave);
        assert_eq!(next(&stage), Next::Leave);
    }

    #[cfg(unix)]
    #[test]
    fn the_end_skips_what_libraries_left_behind() {
        const INSIDE: &str = "MULTRON_TEST_FAREWELL";
        extern "C" fn library() {
            println!("the library says goodbye");
        }
        if std::env::var_os(INSIDE).is_some() {
            unsafe {
                libc::atexit(library);
            }
            skip_farewells();
            end_with(7);
        }
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--nocapture"])
            .arg("closing::tests::the_end_skips_what_libraries_left_behind")
            .env(INSIDE, "1")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(7));
        assert!(!String::from_utf8_lossy(&out.stdout).contains("goodbye"));
    }

    #[test]
    fn a_start_while_closing_is_never_forgotten() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut reopen = Reopen::Unasked;
        assert_eq!(reopen.ask(args(&[])), None);
        assert_eq!(reopen.ask(args(&["a.torrent"])), None);
        assert_eq!(reopen.ask(args(&[])), None);
        assert_eq!(reopen.answer(), Some(args(&["a.torrent"])));
        assert_eq!(reopen.ask(args(&["b"])), Some(args(&["b"])));
        assert_eq!(reopen.answer(), None);

        let mut unasked = Reopen::Unasked;
        assert_eq!(unasked.answer(), None);
        assert_eq!(unasked.ask(args(&[])), Some(args(&[])));
    }

    #[test]
    fn the_last_wait_is_short_but_lets_an_update_finish() {
        let patience = Duration::from_millis(200);
        let busy = AtomicBool::new(false);
        let started = std::time::Instant::now();
        wait_for_the_end(patience, &busy);
        assert!(started.elapsed() >= patience);
        assert!(started.elapsed() < patience * 5);

        busy.store(true, Ordering::SeqCst);
        let started = std::time::Instant::now();
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(patience * 3);
                busy.store(false, Ordering::SeqCst);
            });
            wait_for_the_end(patience, &busy);
        });
        assert!(started.elapsed() >= patience * 3);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_stuck_save_cannot_keep_the_app_open() {
        let started = std::time::Instant::now();
        let limit = Duration::from_millis(200);
        assert!(finishes_within(limit, async {}).await);
        assert!(!finishes_within(limit, std::future::pending()).await);
        assert!(
            !finishes_within(limit, async {
                std::thread::sleep(Duration::from_secs(2));
            })
            .await
        );
        assert!(!finishes_within(limit, async { panic!("broken") }).await);
        assert!(started.elapsed() < Duration::from_millis(1500));
    }
}
