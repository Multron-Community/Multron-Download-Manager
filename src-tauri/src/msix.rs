use std::path::{Path, PathBuf};

#[cfg(windows)]
const STARTUP_TASK: &str = "MultronDownloadManager";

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

#[cfg(windows)]
fn family_name() -> Option<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;
    let mut buf = [0u16; 256];
    let mut len = buf.len() as u32;
    let code = unsafe { GetCurrentPackageFamilyName(&mut len, buf.as_mut_ptr()) };
    (code == ERROR_SUCCESS && len > 1).then(|| String::from_utf16_lossy(&buf[..len as usize - 1]))
}

#[cfg(windows)]
pub fn visible_path(path: &Path) -> PathBuf {
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
    if !packaged() {
        return path.to_path_buf();
    }
    family_name()
        .zip(var("APPDATA"))
        .zip(var("LOCALAPPDATA"))
        .and_then(|((family, roaming), local)| redirected(path, &family, &roaming, &local))
        .filter(|p| p.exists())
        .unwrap_or_else(|| path.to_path_buf())
}

#[cfg(not(windows))]
pub fn visible_path(path: &Path) -> PathBuf {
    path.to_path_buf()
}

#[cfg(any(windows, test))]
fn redirected(path: &Path, family: &str, roaming: &Path, local: &Path) -> Option<PathBuf> {
    let packages = local.join("Packages");
    if path.starts_with(&packages) {
        return None;
    }
    let cache = packages.join(family).join("LocalCache");
    path.strip_prefix(roaming)
        .map(|rest| cache.join("Roaming").join(rest))
        .or_else(|_| {
            path.strip_prefix(local)
                .map(|rest| cache.join("Local").join(rest))
        })
        .ok()
}

#[cfg(windows)]
fn with_startup_task<T: Send + 'static>(
    run: impl FnOnce(windows::ApplicationModel::StartupTask) -> windows::core::Result<T>
        + Send
        + 'static,
) -> Option<T> {
    std::thread::spawn(move || {
        let task = windows::ApplicationModel::StartupTask::GetAsync(&windows::core::HSTRING::from(
            STARTUP_TASK,
        ))
        .and_then(|op| op.join());
        match task.and_then(run) {
            Ok(v) => Some(v),
            Err(e) => {
                tracing::warn!("the startup task did not answer: {e}");
                None
            }
        }
    })
    .join()
    .ok()
    .flatten()
}

#[cfg(windows)]
fn startup_on(state: windows::ApplicationModel::StartupTaskState) -> bool {
    use windows::ApplicationModel::StartupTaskState;
    matches!(
        state,
        StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy
    )
}

#[cfg(windows)]
pub fn autostart_enabled() -> Option<bool> {
    with_startup_task(|task| task.State().map(startup_on))
}

#[cfg(windows)]
pub fn set_autostart(on: bool) -> bool {
    with_startup_task(move |task| {
        if on {
            Ok(startup_on(task.RequestEnableAsync()?.join()?))
        } else {
            task.Disable()?;
            Ok(true)
        }
    })
    .unwrap_or(false)
}

#[cfg(windows)]
pub fn started_by_windows() -> bool {
    use windows::ApplicationModel::{Activation::ActivationKind, AppInstance};
    packaged()
        && AppInstance::GetActivatedEventArgs()
            .and_then(|a| a.Kind())
            .is_ok_and(|k| k == ActivationKind::StartupTask)
}

#[cfg(not(windows))]
pub fn autostart_enabled() -> Option<bool> {
    None
}

#[cfg(not(windows))]
pub fn set_autostart(_on: bool) -> bool {
    false
}

#[cfg(not(windows))]
pub fn started_by_windows() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_in_the_package_get_the_path_other_programs_see() {
        let user = Path::new("user");
        let (roaming, local) = (user.join("Roaming"), user.join("Local"));
        let map = |p: &Path| redirected(p, "Multron_abc", &roaming, &local);
        let cache = local
            .join("Packages")
            .join("Multron_abc")
            .join("LocalCache");
        assert_eq!(
            map(&roaming.join("app").join("a.m3u")),
            Some(cache.join("Roaming").join("app").join("a.m3u"))
        );
        assert_eq!(
            map(&local.join("app")),
            Some(cache.join("Local").join("app"))
        );
        assert_eq!(map(&cache.join("Roaming")), None);
        assert_eq!(map(&user.join("Downloads")), None);
    }

    #[test]
    fn a_normal_test_run_is_not_packaged() {
        assert!(!packaged());
        assert!(!started_by_windows());
        assert_eq!(visible_path(Path::new("x")), PathBuf::from("x"));
    }
}
