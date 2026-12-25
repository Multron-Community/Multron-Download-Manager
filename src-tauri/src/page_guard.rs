use std::collections::{HashMap, VecDeque};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{Runtime, Webview};

const AT_MOST: usize = 3;
const WITHIN: Duration = Duration::from_secs(60);
const SAME_END: Duration = Duration::from_secs(1);

#[derive(Debug, PartialEq)]
enum Answer {
    Load,
    Loading,
    Leave,
}

#[derive(Default)]
struct Reloads(VecDeque<Instant>);

impl Reloads {
    fn answer(&mut self, now: Instant) -> Answer {
        self.0.retain(|at| now.duration_since(*at) < WITHIN);
        let last = self.0.back().map(|at| now.duration_since(*at));
        if last.is_some_and(|since| since < SAME_END) {
            return Answer::Loading;
        }
        if self.0.len() >= AT_MOST {
            return Answer::Leave;
        }
        self.0.push_back(now);
        Answer::Load
    }
}

static RELOADS: LazyLock<Mutex<HashMap<String, Reloads>>> = LazyLock::new(Mutex::default);

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn reload_after_crash<R: Runtime>(webview: &Webview<R>, why: &str) {
    if crate::closing::active() {
        return;
    }
    let label = webview.label();
    let answer = RELOADS
        .lock()
        .entry(label.to_string())
        .or_default()
        .answer(Instant::now());
    match answer {
        Answer::Load => {}
        Answer::Loading => return,
        Answer::Leave => {
            tracing::error!("the page of {label} stopped again ({why}), leaving it");
            return;
        }
    }
    tracing::warn!("the page of {label} stopped ({why}), loading it again");
    if let Err(e) = webview.reload() {
        tracing::error!("could not load the page of {label} again: {e}");
    }
}

#[cfg(target_os = "macos")]
pub fn page_stopped<R: Runtime>(webview: &Webview<R>) {
    reload_after_crash(webview, "its process ended");
}

#[cfg(windows)]
fn watch<R: Runtime>(webview: Webview<R>) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    };
    use webview2_com::ProcessFailedEventHandler;
    let page = webview.clone();
    let _ = webview.with_webview(move |w| unsafe {
        let Ok(core) = w.controller().CoreWebView2() else {
            return;
        };
        let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            if let Some(args) = args {
                args.ProcessFailedKind(&mut kind)?;
            }
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                reload_after_crash(&page, "its process ended");
            } else {
                tracing::warn!("a helper process of the web view ended ({})", kind.0);
            }
            Ok(())
        }));
        let mut token = Default::default();
        let _ = core.add_ProcessFailed(&handler, &mut token);
    });
}

#[cfg(target_os = "linux")]
fn watch<R: Runtime>(webview: Webview<R>) {
    use webkit2gtk::{WebProcessTerminationReason, WebViewExt};
    let page = webview.clone();
    let _ = webview.with_webview(move |w| {
        w.inner().connect_web_process_terminated(move |_, reason| {
            if reason != WebProcessTerminationReason::TerminatedByApi {
                reload_after_crash(&page, &format!("{reason:?}"));
            }
        });
    });
}

#[cfg(not(any(windows, target_os = "linux")))]
fn watch<R: Runtime>(_: Webview<R>) {}

pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("page-guard").on_webview_ready(watch).build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_keeps_crashing_is_not_loaded_forever() {
        let mut reloads = Reloads::default();
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let answers = [0, 5, 10, 15, 59, 61, 63, 200].map(|s| reloads.answer(at(s)));
        use Answer::{Leave, Load};
        assert_eq!(answers, [Load, Load, Load, Leave, Leave, Load, Leave, Load]);
    }

    #[test]
    fn two_reports_of_the_same_crash_count_once() {
        let mut reloads = Reloads::default();
        let start = Instant::now();
        assert_eq!(reloads.answer(start), Answer::Load);
        for ms in [0, 1, 400] {
            let now = start + Duration::from_millis(ms);
            assert_eq!(reloads.answer(now), Answer::Loading);
        }
        let later = start + Duration::from_secs(2);
        assert_eq!(reloads.answer(later), Answer::Load);
    }
}
