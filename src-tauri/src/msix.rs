use std::path::PathBuf;

pub const ALIAS: &str = "multron-download-manager.exe";
#[cfg(windows)]
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const RUN_VALUE: &str = "Multron Download Manager";

#[cfg(windows)]
pub fn packaged() -> bool {
    use std::sync::OnceLock;
    static PACKAGED: OnceLock<bool> = OnceLock::new();
    *PACKAGED.get_or_init(|| {
        use windows_sys::Win32::Foundation::{APPMODEL_ERROR_NO_PACKAGE, ERROR_SUCCESS};
        use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
        let mut len = 0u32;
        let code = unsafe { GetCurrentPackageFullName(&mut len, std::ptr::null_mut()) };
        code != APPMODEL_ERROR_NO_PACKAGE && (code != ERROR_SUCCESS || len > 0)
    })
}

#[cfg(not(windows))]
pub fn packaged() -> bool {
    false
}

pub fn alias_path() -> Option<PathBuf> {
    alias_in(std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
}

fn alias_in(local: Option<PathBuf>) -> Option<PathBuf> {
    local
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.join("Microsoft").join("WindowsApps").join(ALIAS))
}

#[cfg(any(windows, test))]
pub fn run_command(alias: &std::path::Path) -> String {
    format!("\"{}\" --minimized", alias.display())
}

#[cfg(windows)]
pub fn autostart_enabled() -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("reg")
        .args(["query", RUN_KEY, "/v", RUN_VALUE])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x0800_0000)
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(windows)]
pub fn set_autostart(on: bool) -> bool {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new("reg");
    if on {
        let Some(alias) = alias_path() else {
            return false;
        };
        cmd.args(["add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d"])
            .arg(run_command(&alias))
            .arg("/f");
    } else {
        if !autostart_enabled() {
            return true;
        }
        cmd.args(["delete", RUN_KEY, "/v", RUN_VALUE, "/f"]);
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(0x0800_0000)
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(not(windows))]
pub fn autostart_enabled() -> bool {
    false
}

#[cfg(not(windows))]
pub fn set_autostart(_on: bool) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_alias_lives_in_the_windows_apps_folder() {
        let alias = alias_in(Some(PathBuf::from(r"C:\Users\a\AppData\Local"))).unwrap();
        assert!(alias.ends_with(PathBuf::from("Microsoft").join("WindowsApps").join(ALIAS)));
        assert_eq!(alias_in(Some(PathBuf::new())), None);
        assert_eq!(alias_in(None), None);
    }

    #[test]
    fn the_startup_entry_starts_the_alias_minimized() {
        let cmd = run_command(std::path::Path::new(r"C:\x\multron-download-manager.exe"));
        assert_eq!(cmd, r#""C:\x\multron-download-manager.exe" --minimized"#);
    }

    #[test]
    fn a_normal_test_run_is_not_packaged() {
        assert!(!packaged());
    }
}
