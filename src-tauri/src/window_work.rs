use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use tauri::{AppHandle, Manager as _};

const MOST_WAITING: usize = 16;

static WAITING: AtomicUsize = AtomicUsize::new(0);
static FOCUSED: AtomicBool = AtomicBool::new(false);

struct Place(&'static AtomicUsize);

impl Place {
    fn take(waiting: &'static AtomicUsize, most: usize) -> Option<Self> {
        let place = Self(waiting);
        (waiting.fetch_add(1, Ordering::SeqCst) < most).then_some(place)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub fn later(app: &AppHandle, work: impl FnOnce(&AppHandle) + Send + 'static) -> bool {
    let Some(place) = Place::take(&WAITING, MOST_WAITING) else {
        return false;
    };
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let _place = place;
        work(&handle);
    })
    .is_ok()
}

pub fn focus_changed(focused: bool) {
    FOCUSED.store(focused, Ordering::SeqCst);
}

pub fn main_focused() -> bool {
    crate::main_window_shown() && FOCUSED.load(Ordering::SeqCst)
}

pub fn call_attention(app: &AppHandle, kind: tauri::UserAttentionType) {
    later(app, move |app| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.request_user_attention(Some(kind));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_hangs_gets_no_endless_queue() {
        static LINE: AtomicUsize = AtomicUsize::new(0);
        let mut waiting: Vec<Place> = (0..100).filter_map(|_| Place::take(&LINE, 4)).collect();
        assert_eq!(waiting.len(), 4);
        waiting.pop();
        waiting.extend(Place::take(&LINE, 4));
        assert_eq!(waiting.len(), 4);
        assert!(Place::take(&LINE, 4).is_none());
        drop(waiting);
        assert_eq!(LINE.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn only_the_main_thread_holds_the_tray_icon() {
        let source = include_str!("tray.rs");
        assert_eq!(source.matches(".tray_by_id(").count(), 1);
        assert!(!source.contains("thread::spawn"));
        let holder = source.split("fn on_main").nth(1).unwrap_or_default();
        let work = holder.find("window_work::later").unwrap_or(usize::MAX);
        assert!(work < holder.find(".tray_by_id(").unwrap_or(0));
    }
}
