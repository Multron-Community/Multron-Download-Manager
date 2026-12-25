use std::time::Duration;

const TRIES: u32 = 20;
const PAUSE: Duration = Duration::from_millis(500);

fn has_screen(name: Option<std::ffi::OsString>) -> bool {
    name.is_some_and(|n| !n.is_empty())
}

pub fn wait() {
    let named = ["DISPLAY", "WAYLAND_DISPLAY"]
        .iter()
        .any(|name| has_screen(std::env::var_os(name)));
    for i in 0..if named { TRIES } else { 1 } {
        if i > 0 {
            std::thread::sleep(PAUSE);
        }
        if gtk::init().is_ok() {
            return;
        }
    }
    let why = match named {
        true => "the screen does not answer",
        false => "neither DISPLAY nor WAYLAND_DISPLAY is set",
    };
    eprintln!("Multron Download Manager could not open its window: {why}. Start it inside a desktop session.");
    crate::closing::end_with(1);
}

#[cfg(test)]
mod tests {
    use super::has_screen;

    #[test]
    fn an_empty_name_is_no_screen() {
        assert!(!has_screen(None));
        assert!(!has_screen(Some("".into())));
        assert!(has_screen(Some(":0".into())));
    }
}
