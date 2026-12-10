use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{LogicalSize, Monitor, PhysicalPosition, PhysicalSize, WebviewWindow, Window};

const FILE: &str = "window.json";
const MIN_WIDTH: f64 = 900.0;
const MIN_HEIGHT: f64 = 560.0;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    fn right(&self) -> i64 {
        self.x as i64 + self.width as i64
    }

    fn bottom(&self) -> i64 {
        self.y as i64 + self.height as i64
    }

    fn overlap(&self, other: &Rect) -> i64 {
        let w = self.right().min(other.right()) - (self.x as i64).max(other.x as i64);
        let h = self.bottom().min(other.bottom()) - (self.y as i64).max(other.y as i64);
        w.max(0) * h.max(0)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Saved {
    pub rect: Rect,
    pub maximized: bool,
}

static STATE: Mutex<Option<(PathBuf, Option<Saved>)>> = Mutex::new(None);
static MAXIMIZE_ON_SHOW: AtomicBool = AtomicBool::new(false);

pub fn take_maximize_on_show() -> bool {
    MAXIMIZE_ON_SHOW.swap(false, Ordering::SeqCst)
}

pub fn fit(rect: Rect, area: Rect, slack: u32) -> Rect {
    let width = rect.width.min(area.width + 2 * slack);
    let height = rect.height.min(area.height + slack);
    let min_x = area.x as i64 - slack as i64;
    let max_x = (area.right() + slack as i64 - width as i64).max(min_x);
    let min_y = area.y as i64;
    let max_y = (area.bottom() + slack as i64 - height as i64).max(min_y);
    Rect {
        x: (rect.x as i64).clamp(min_x, max_x) as i32,
        y: (rect.y as i64).clamp(min_y, max_y) as i32,
        width,
        height,
    }
}

pub fn centered(width: u32, height: u32, area: Rect) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x + ((area.width - width) / 2) as i32,
        y: area.y + ((area.height - height) / 2) as i32,
        width,
        height,
    }
}

fn area_of(m: &Monitor) -> Rect {
    let wa = m.work_area();
    Rect {
        x: wa.position.x,
        y: wa.position.y,
        width: wa.size.width,
        height: wa.size.height,
    }
}

fn read(path: &Path) -> Option<Saved> {
    let saved: Saved = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    (saved.rect.width > 0 && saved.rect.height > 0).then_some(saved)
}

fn slack_of(window: &WebviewWindow) -> u32 {
    match (window.outer_size(), window.inner_size()) {
        (Ok(outer), Ok(inner)) => outer.width.saturating_sub(inner.width) / 2,
        _ => 0,
    }
}

pub fn restore(window: &WebviewWindow, data_dir: &Path) {
    let path = data_dir.join(FILE);
    let saved = read(&path);
    *STATE.lock() = Some((path, saved));
    let monitors = window.available_monitors().unwrap_or_default();
    let primary = window.primary_monitor().ok().flatten();
    let (rect, monitor) = match saved {
        Some(s) => {
            let best = monitors
                .iter()
                .max_by_key(|m| s.rect.overlap(&area_of(m)))
                .filter(|m| s.rect.overlap(&area_of(m)) > 0)
                .cloned()
                .or_else(|| primary.clone());
            (Some(s.rect), best)
        }
        None => (None, window.current_monitor().ok().flatten().or(primary)),
    };
    let Some(monitor) = monitor else {
        return;
    };
    let area = area_of(&monitor);
    let scale = monitor.scale_factor().max(0.5);
    let min_w = MIN_WIDTH.min(area.width as f64 / scale).floor();
    let min_h = MIN_HEIGHT.min(area.height as f64 / scale).floor();
    if min_w < MIN_WIDTH || min_h < MIN_HEIGHT {
        let _ = window.set_min_size(Some(LogicalSize::new(min_w, min_h)));
    }
    let slack = slack_of(window);
    let target = match rect {
        Some(r) => fit(r, area, slack),
        None => {
            let Ok(size) = window.outer_size() else {
                return;
            };
            if size.width <= area.width && size.height <= area.height {
                return;
            }
            centered(size.width, size.height, area)
        }
    };
    let chrome_w = window
        .outer_size()
        .ok()
        .zip(window.inner_size().ok())
        .map(|(o, i)| {
            (
                o.width.saturating_sub(i.width),
                o.height.saturating_sub(i.height),
            )
        })
        .unwrap_or((0, 0));
    let _ = window.set_size(PhysicalSize::new(
        target.width.saturating_sub(chrome_w.0).max(1),
        target.height.saturating_sub(chrome_w.1).max(1),
    ));
    let _ = window.set_position(PhysicalPosition::new(target.x, target.y));
    MAXIMIZE_ON_SHOW.store(
        saved.map(|s| s.maximized).unwrap_or(false),
        Ordering::SeqCst,
    );
}

pub fn remember(window: &Window) {
    if !window.is_visible().unwrap_or(false) || window.is_minimized().unwrap_or(false) {
        return;
    }
    let maximized = window.is_maximized().unwrap_or(false);
    let mut state = STATE.lock();
    let Some((_, saved)) = state.as_mut() else {
        return;
    };
    if maximized {
        if let Some(s) = saved.as_mut() {
            s.maximized = true;
        }
        return;
    }
    let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) else {
        return;
    };
    if size.width == 0 || size.height == 0 {
        return;
    }
    *saved = Some(Saved {
        rect: Rect {
            x: pos.x,
            y: pos.y,
            width: size.width,
            height: size.height,
        },
        maximized: false,
    });
}

pub fn save() {
    let state = STATE.lock();
    let Some((path, Some(saved))) = state.as_ref() else {
        return;
    };
    if read(path).as_ref() == Some(saved) {
        return;
    }
    let Ok(bytes) = serde_json::to_vec(saved) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn shrinks_and_moves_a_window_into_the_work_area() {
        let area = r(0, 0, 1366, 728);
        assert_eq!(fit(r(93, 4, 1180, 800), area, 0), r(93, 0, 1180, 728));
        assert_eq!(fit(r(500, 300, 1180, 760), area, 0), r(186, 0, 1180, 728));
        assert_eq!(fit(r(-3000, 50, 800, 600), area, 0), r(0, 50, 800, 600));
    }

    #[test]
    fn keeps_a_window_that_already_fits() {
        let area = r(0, 0, 1920, 1040);
        assert_eq!(fit(r(100, 80, 1180, 760), area, 0), r(100, 80, 1180, 760));
        assert_eq!(fit(r(-7, 0, 974, 1047), area, 7), r(-7, 0, 974, 1047));
    }

    #[test]
    fn works_on_a_second_monitor_left_of_the_primary() {
        let area = r(-1600, 0, 1600, 860);
        assert_eq!(
            fit(r(-1500, 100, 1180, 760), area, 0),
            r(-1500, 100, 1180, 760)
        );
        assert_eq!(
            fit(r(-200, 100, 1180, 760), area, 0),
            r(-1180, 100, 1180, 760)
        );
    }

    #[test]
    fn centers_an_oversized_default_window() {
        assert_eq!(centered(1180, 800, r(0, 0, 1366, 728)), r(93, 0, 1180, 728));
    }

    #[test]
    fn picks_the_monitor_with_the_largest_overlap() {
        let left = r(-1600, 0, 1600, 860);
        let right = r(0, 0, 1920, 1040);
        let window = r(-300, 100, 1180, 760);
        assert!(window.overlap(&right) > window.overlap(&left));
        assert_eq!(r(5000, 0, 10, 10).overlap(&right), 0);
    }
}
