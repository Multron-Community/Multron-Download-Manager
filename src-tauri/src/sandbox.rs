use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sandbox {
    Flatpak(String),
    Snap(String),
}

pub fn current() -> Option<Sandbox> {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    detect(
        var("FLATPAK_ID").as_deref(),
        Path::new("/.flatpak-info").is_file(),
        var("SNAP_INSTANCE_NAME")
            .or_else(|| var("SNAP_NAME"))
            .as_deref(),
        var("SNAP").is_some(),
    )
}

fn detect(
    flatpak_id: Option<&str>,
    flatpak_info: bool,
    snap_name: Option<&str>,
    in_snap: bool,
) -> Option<Sandbox> {
    if let Some(id) = flatpak_id {
        return Some(Sandbox::Flatpak(id.to_string()));
    }
    if flatpak_info {
        return Some(Sandbox::Flatpak(String::new()));
    }
    match (snap_name, in_snap) {
        (Some(name), true) => Some(Sandbox::Snap(name.to_string())),
        _ => None,
    }
}

#[cfg(unix)]
pub fn user_home() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    pick_home(
        matches!(current(), Some(Sandbox::Snap(_))),
        var("SNAP_REAL_HOME"),
        var("HOME"),
    )
}

#[cfg(any(unix, test))]
fn pick_home(
    in_snap: bool,
    snap_real_home: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    in_snap
        .then_some(snap_real_home)
        .flatten()
        .or(home)
        .map(PathBuf::from)
}

pub fn store_managed() -> bool {
    current().is_some()
        || pacman_managed()
        || portage_managed()
        || crate::msix::packaged()
        || distro_build()
}

pub fn distro_build() -> bool {
    crate::media::SYSTEM_TOOLS
}

pub fn pacman_managed() -> bool {
    installed_by_package_manager("/var/lib/pacman/local")
}

pub fn portage_managed() -> bool {
    installed_by_package_manager("/var/db/pkg/net-misc")
}

fn installed_by_package_manager(database: &str) -> bool {
    if cfg!(not(target_os = "linux")) || std::env::var_os("APPIMAGE").is_some() {
        return false;
    }
    let exe = std::env::current_exe().unwrap_or_default();
    let names = std::fs::read_dir(database)
        .map(|dir| {
            dir.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    owned_by_package(&exe, &names)
}

fn owned_by_package(exe: &Path, installed: &[String]) -> bool {
    exe.starts_with("/usr")
        && installed.iter().any(|n| {
            ["multron-download-manager-bin-", "multron-download-manager-"]
                .iter()
                .any(|p| {
                    n.strip_prefix(p)
                        .is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()))
                })
        })
}

pub fn snap_host_path(name: &str, path: &Path) -> PathBuf {
    let root = std::env::var_os("SNAP").map(PathBuf::from);
    snap_host_path_from(root.as_deref(), name, path)
}

fn snap_host_path_from(root: Option<&Path>, name: &str, path: &Path) -> PathBuf {
    match root.and_then(|r| path.strip_prefix(r).ok()) {
        Some(rest) => Path::new("/snap").join(name).join("current").join(rest),
        None => path.to_path_buf(),
    }
}

pub fn flatpak_launcher(id: &str, binary: &str) -> String {
    format!("#!/bin/sh\nexec flatpak run --command={binary} {id} \"$@\"\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_flatpak_and_snap() {
        assert_eq!(
            detect(Some("io.github.App"), false, None, false),
            Some(Sandbox::Flatpak("io.github.App".into()))
        );
        assert_eq!(
            detect(None, true, None, false),
            Some(Sandbox::Flatpak(String::new()))
        );
        assert_eq!(
            detect(None, false, Some("multron-download-manager"), true),
            Some(Sandbox::Snap("multron-download-manager".into()))
        );
        assert_eq!(detect(None, false, Some("leftover"), false), None);
        assert_eq!(detect(None, false, None, false), None);
    }

    #[test]
    fn a_snap_uses_the_real_home_folder() {
        let real = || Some("/home/me".into());
        let private = || Some("/home/me/snap/multron-download-manager/46".into());
        assert_eq!(
            pick_home(true, real(), private()),
            Some(PathBuf::from("/home/me"))
        );
        assert_eq!(
            pick_home(true, None, private()),
            Some(PathBuf::from("/home/me/snap/multron-download-manager/46"))
        );
        assert_eq!(
            pick_home(false, Some("/elsewhere".into()), real()),
            Some(PathBuf::from("/home/me"))
        );
        assert_eq!(pick_home(false, None, None), None);
    }

    #[test]
    fn recognizes_the_aur_package() {
        let exe = Path::new("/usr/bin/multron-download-manager");
        let aur = vec![
            "glibc-2.42-1".to_string(),
            "multron-download-manager-bin-1.1.0-1".to_string(),
        ];
        assert!(owned_by_package(exe, &aur));
        assert!(owned_by_package(
            exe,
            &["multron-download-manager-1.1.0-1".to_string()]
        ));
        assert!(!owned_by_package(
            Path::new("/home/me/Apps/multron-download-manager"),
            &aur
        ));
        assert!(!owned_by_package(
            exe,
            &[
                "multron-download-manager-git-r1-1".to_string(),
                "glibc-2.42-1".to_string()
            ]
        ));
        assert!(!owned_by_package(exe, &[]));
    }

    #[test]
    fn recognizes_the_gentoo_package() {
        let exe = Path::new("/usr/bin/multron-download-manager");
        let portage = vec![
            "aria2-1.37.0-r1".to_string(),
            "multron-download-manager-bin-1.1.11".to_string(),
        ];
        assert!(owned_by_package(exe, &portage));
        assert!(owned_by_package(
            exe,
            &["multron-download-manager-bin-1.1.11-r2".to_string()]
        ));
        assert!(!owned_by_package(
            exe,
            &["multron-download-manager-bin-extras-1.0".to_string()]
        ));
        assert!(!owned_by_package(
            Path::new("/opt/multron/multron-download-manager"),
            &portage
        ));
    }

    #[test]
    fn points_browsers_at_the_stable_snap_folder() {
        let root = Path::new("/snap/multron-download-manager/42");
        let ext = root.join("usr/lib/Multron Download Manager/browser-extension");
        assert_eq!(
            snap_host_path_from(Some(root), "multron-download-manager", &ext),
            Path::new("/snap/multron-download-manager/current/usr/lib/Multron Download Manager/browser-extension")
        );
        let elsewhere = Path::new("/opt/other");
        assert_eq!(
            snap_host_path_from(Some(root), "multron-download-manager", elsewhere),
            elsewhere
        );
    }

    #[test]
    fn flatpak_launcher_runs_the_app_through_flatpak() {
        let script = flatpak_launcher("io.github.App", "multron-download-manager");
        assert!(script.starts_with("#!/bin/sh\n"));
        assert!(script
            .contains("exec flatpak run --command=multron-download-manager io.github.App \"$@\""));
    }
}
