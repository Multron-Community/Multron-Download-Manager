use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const LONG_LIST: usize = 500;
const CALM: Duration = Duration::from_secs(5);
const REST: Duration = Duration::from_secs(30);

static PLANNED: AtomicBool = AtomicBool::new(false);

pub fn give_back_after(handled: usize) {
    if handled < LONG_LIST || PLANNED.swap(true, Ordering::SeqCst) {
        return;
    }
    tauri::async_runtime::spawn(async {
        tokio::time::sleep(CALM).await;
        let _ = tokio::task::spawn_blocking(give_back).await;
        tokio::time::sleep(REST).await;
        PLANNED.store(false, Ordering::SeqCst);
    });
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn give_back() {
    unsafe {
        libc::malloc_trim(0);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn give_back() {}
