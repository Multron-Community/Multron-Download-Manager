use std::fs::File;
#[cfg(any(target_os = "linux", test))]
use std::path::Path;
#[cfg(any(target_os = "linux", test))]
use std::time::{Duration, Instant};

use parking_lot::Mutex;

#[cfg(any(target_os = "linux", test))]
const LOCK_FILE: &str = "app.lock";
#[cfg(any(target_os = "linux", test))]
const LONGEST_WAIT: Duration = Duration::from_secs(15);
#[cfg(any(target_os = "linux", test))]
const LOOK_AGAIN: Duration = Duration::from_millis(200);

static HELD: Mutex<Option<File>> = Mutex::new(None);

#[cfg(any(target_os = "linux", test))]
#[derive(Debug)]
enum Lock {
    Ours(File),
    Taken,
    Unsupported(std::io::Error),
}

#[cfg(any(target_os = "linux", test))]
fn try_lock(dir: &Path) -> Lock {
    let open = || {
        std::fs::create_dir_all(dir)?;
        std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(LOCK_FILE))
    };
    match open() {
        Err(e) => Lock::Unsupported(e),
        Ok(file) => match fs4::fs_std::FileExt::try_lock_exclusive(&file) {
            Ok(true) => Lock::Ours(file),
            Ok(false) => Lock::Taken,
            Err(e) => Lock::Unsupported(e),
        },
    }
}

#[cfg(any(target_os = "linux", test))]
fn wait_for_place(
    dir: &Path,
    longest: Duration,
    mut hand_over: impl FnMut() -> bool,
) -> Result<Option<File>, &'static str> {
    let began = Instant::now();
    loop {
        match try_lock(dir) {
            Lock::Ours(file) => return Ok(Some(file)),
            Lock::Unsupported(e) => {
                tracing::warn!("could not lock {}: {e}", dir.display());
                return Ok(None);
            }
            Lock::Taken => {}
        }
        if hand_over() {
            return Err("it is already running and was told");
        }
        if began.elapsed() >= longest {
            return Err("it is already running, but does not answer");
        }
        std::thread::sleep(LOOK_AGAIN);
    }
}

#[cfg(target_os = "linux")]
pub fn stay_alone(args: Vec<String>) {
    let Some(dir) = crate::cli::data_dir() else {
        return;
    };
    match wait_for_place(&dir, LONGEST_WAIT, || crate::cli::hand_over(&args)) {
        Ok(file) => *HELD.lock() = file,
        Err(why) => {
            eprintln!("Multron Download Manager: {why}");
            std::process::exit(0);
        }
    }
}

#[cfg(target_os = "linux")]
pub fn somebody_saves() -> bool {
    crate::cli::data_dir().is_some_and(|dir| matches!(try_lock(&dir), Lock::Taken))
}

pub fn give_back() {
    *HELD.lock() = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("mdm-lock-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn only_one_copy_gets_the_place() {
        let dir = folder();
        let mut told = 0;
        let first = wait_for_place(&dir, LONGEST_WAIT, || false).unwrap();
        assert!(first.is_some());
        let second = wait_for_place(&dir, LONGEST_WAIT, || {
            told += 1;
            told == 2
        });
        assert!(second.is_err());
        assert_eq!(told, 2);
        let silent = wait_for_place(&dir, Duration::from_millis(300), || false);
        assert!(silent.is_err());
        drop(first);
        assert!(wait_for_place(&dir, LONGEST_WAIT, || false)
            .unwrap()
            .is_some());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_new_start_waits_until_the_old_copy_has_closed() {
        let dir = folder();
        let first = wait_for_place(&dir, LONGEST_WAIT, || false).unwrap();
        let closing = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(first);
        });
        let began = Instant::now();
        assert!(wait_for_place(&dir, LONGEST_WAIT, || false)
            .unwrap()
            .is_some());
        assert!(began.elapsed() >= Duration::from_millis(400));
        closing.join().unwrap();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_folder_that_cannot_be_locked_does_not_stop_the_app() {
        let dir = folder();
        std::fs::write(&dir, b"a file, not a folder").unwrap();
        assert!(wait_for_place(&dir, LONGEST_WAIT, || false)
            .unwrap()
            .is_none());
        std::fs::remove_file(&dir).ok();
    }
}
