use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};

use super::beside;

#[cfg(unix)]
fn c_path(path: &Path) -> Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| Error::from(ErrorKind::InvalidInput))
}

#[cfg(target_os = "linux")]
fn rename_unless_there(from: &Path, to: &Path) -> Result<()> {
    let (from, to) = (c_path(from)?, c_path(to)?);
    let done = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    match done {
        0 => Ok(()),
        _ => Err(Error::last_os_error()),
    }
}

#[cfg(target_os = "macos")]
fn rename_unless_there(from: &Path, to: &Path) -> Result<()> {
    let (from, to) = (c_path(from)?, c_path(to)?);
    match unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } {
        0 => Ok(()),
        _ => Err(Error::last_os_error()),
    }
}

#[cfg(windows)]
fn rename_unless_there(from: &Path, to: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    const LONGEST: usize = 240;
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain([0]).collect() };
    let (from, to) = (wide(from), wide(to));
    if from.len() > LONGEST || to.len() > LONGEST {
        return Err(Error::from(ErrorKind::Unsupported));
    }
    let done = unsafe {
        windows_sys::Win32::Storage::FileSystem::MoveFileExW(from.as_ptr(), to.as_ptr(), 0)
    };
    match done {
        0 => Err(Error::last_os_error()),
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn cannot_check(e: &Error) -> bool {
    e.raw_os_error().is_some_and(|code| {
        [libc::EINVAL, libc::ENOSYS, libc::ENOTSUP, libc::EPERM].contains(&code)
    })
}

#[cfg(windows)]
fn cannot_check(e: &Error) -> bool {
    e.kind() == ErrorKind::Unsupported
}

#[cfg(windows)]
pub fn held_by_another(e: &Error) -> bool {
    use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
    e.raw_os_error().is_some_and(|code| {
        [ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION].contains(&(code as u32))
    })
}

#[cfg(not(windows))]
pub fn held_by_another(_: &Error) -> bool {
    false
}

pub fn is_taken(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

fn only_the_case_differs(from: &Path, to: &Path) -> bool {
    from != to
        && from.to_string_lossy().to_lowercase() == to.to_string_lossy().to_lowercase()
        && std::fs::canonicalize(from).ok() == std::fs::canonicalize(to).ok()
}

pub fn rename_new(from: &Path, to: &Path) -> Result<()> {
    if only_the_case_differs(from, to) {
        return std::fs::rename(from, to);
    }
    match rename_unless_there(from, to) {
        Err(e) if cannot_check(&e) => match is_taken(to) {
            true => Err(Error::from(ErrorKind::AlreadyExists)),
            false => std::fs::rename(from, to),
        },
        other => other,
    }
}

pub fn move_file(from: &Path, to: &Path) -> Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    match rename_new(from, to) {
        Err(e) if [ErrorKind::NotFound, ErrorKind::AlreadyExists].contains(&e.kind()) => Err(e),
        Err(_) => copy_then_remove(from, to),
        Ok(()) => Ok(()),
    }
}

pub fn move_to_free(from: &Path, to: &Path) -> Result<PathBuf> {
    let (Some(dir), Some(name)) = (to.parent(), to.file_name()) else {
        return Err(Error::from(ErrorKind::InvalidInput));
    };
    let mut last = Error::from(ErrorKind::AlreadyExists);
    for _ in 0..50 {
        let place = super::free_path(dir, &name.to_string_lossy(), |_| false);
        match move_file(from, &place) {
            Ok(()) => return Ok(place),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => last = e,
            Err(e) => return Err(e),
        }
    }
    Err(last)
}

fn copy_then_remove(from: &Path, to: &Path) -> Result<()> {
    let on_the_way = beside(to, ON_THE_WAY);
    let copied = std::fs::copy(from, &on_the_way).and_then(|copied| {
        let original = std::fs::metadata(from)?;
        if copied != original.len() {
            return Err(Error::other("the copy is incomplete"));
        }
        let file = std::fs::OpenOptions::new().write(true).open(&on_the_way)?;
        if let Ok(time) = original.modified() {
            let _ = file.set_modified(time);
        }
        file.sync_all()?;
        drop(file);
        rename_new(&on_the_way, to)
    });
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&on_the_way);
        return Err(e);
    }
    match std::fs::remove_file(from) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) if from.exists() => {
            let _ = std::fs::remove_file(to);
            Err(e)
        }
        removed => removed,
    }
}

const ON_THE_WAY: &str = ".moving";

pub fn drop_half_moved(to: &Path) {
    let _ = std::fs::remove_file(beside(to, ON_THE_WAY));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mdm-{name}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_another_program_holds_is_recognised() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = folder("held");
        let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
        std::fs::write(&a, "a").unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&a)
            .unwrap();
        assert!(held_by_another(&rename_new(&a, &b).unwrap_err()));
        drop(held);
        rename_new(&a, &b).unwrap();
        assert!(!held_by_another(&rename_new(&a, &b).unwrap_err()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_is_never_moved_over_another_one() {
        let dir = folder("moves");
        let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        for result in [
            rename_new(&a, &b),
            move_file(&a, &b),
            copy_then_remove(&a, &b),
        ] {
            assert_eq!(result.unwrap_err().kind(), ErrorKind::AlreadyExists);
        }
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "a");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "b");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        let missing = move_file(&dir.join("none"), &dir.join("c")).unwrap_err();
        assert_eq!(missing.kind(), ErrorKind::NotFound);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn moving_keeps_the_time_and_allows_a_new_case() {
        let dir = folder("moves-time");
        let (a, b) = (dir.join("a.txt"), dir.join("sub/b.txt"));
        std::fs::write(&a, "a").unwrap();
        let long_ago = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        let file = std::fs::OpenOptions::new().write(true).open(&a).unwrap();
        file.set_modified(long_ago).unwrap();
        drop(file);
        std::fs::create_dir(dir.join("sub")).unwrap();
        copy_then_remove(&a, &b).unwrap();
        assert!(!a.exists());
        assert_eq!(std::fs::metadata(&b).unwrap().modified().unwrap(), long_ago);
        let upper = dir.join("sub/B.txt");
        move_file(&b, &upper).unwrap();
        let name = std::fs::read_dir(dir.join("sub")).unwrap().next();
        assert_eq!(name.unwrap().unwrap().file_name(), "B.txt");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn many_at_once_all_find_a_place() {
        let dir = folder("moves-many");
        let start = std::sync::Barrier::new(16);
        std::thread::scope(|s| {
            for i in 0..16 {
                let (dir, start) = (&dir, &start);
                s.spawn(move || {
                    let from = dir.join(format!("from{i}"));
                    std::fs::write(&from, i.to_string()).unwrap();
                    start.wait();
                    move_to_free(&from, &dir.join("same.txt")).unwrap();
                });
            }
        });
        let mut found: Vec<u32> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
            .map(|text| text.parse().unwrap())
            .collect();
        found.sort_unstable();
        assert_eq!(found, (0..16).collect::<Vec<u32>>());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
