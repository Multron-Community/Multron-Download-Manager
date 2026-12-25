use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PackageKind {
    WindowsSetup,
    WindowsPortable,
    Dmg,
    AppImage,
    Deb,
    Rpm,
}

pub(super) fn kind_of(name: &str) -> Option<PackageKind> {
    let n = name.to_ascii_lowercase();
    if n.ends_with("-setup.exe") {
        Some(PackageKind::WindowsSetup)
    } else if n.ends_with("-portable.zip") {
        Some(PackageKind::WindowsPortable)
    } else if n.ends_with(".dmg") {
        Some(PackageKind::Dmg)
    } else if n.ends_with(".appimage") {
        Some(PackageKind::AppImage)
    } else if n.ends_with(".deb") {
        Some(PackageKind::Deb)
    } else if n.ends_with(".rpm") {
        Some(PackageKind::Rpm)
    } else {
        None
    }
}

pub(super) fn wanted_kind() -> Option<PackageKind> {
    if crate::sandbox::store_managed() {
        None
    } else if cfg!(windows) && crate::portable::dir().is_some() {
        Some(PackageKind::WindowsPortable)
    } else if cfg!(windows) {
        Some(PackageKind::WindowsSetup)
    } else if cfg!(target_os = "macos") {
        Some(PackageKind::Dmg)
    } else if running_as_appimage() {
        Some(PackageKind::AppImage)
    } else if Path::new("/usr/bin/dpkg").exists() {
        Some(PackageKind::Deb)
    } else if Path::new("/usr/bin/rpm").exists() {
        Some(PackageKind::Rpm)
    } else {
        None
    }
}

pub(super) fn asks_password() -> bool {
    matches!(wanted_kind(), Some(PackageKind::Deb | PackageKind::Rpm))
}

pub(super) fn running_as_appimage() -> bool {
    let (Some(image), Some(mount)) = (std::env::var_os("APPIMAGE"), std::env::var_os("APPDIR"))
    else {
        return false;
    };
    Path::new(&image).is_file() && crate::util::own_exe().is_ok_and(|exe| exe.starts_with(&mount))
}

pub(super) fn arch_names() -> &'static [&'static str] {
    arch_names_for(std::env::consts::ARCH)
}

pub(super) fn arch_names_for(arch: &str) -> &'static [&'static str] {
    match arch {
        "x86_64" => &["x64", "x86_64", "amd64"],
        "aarch64" => &["aarch64", "arm64"],
        _ => &[],
    }
}

pub(super) const PACKAGE_FLAVOR: Option<&str> = option_env!("MULTRON_PACKAGE_FLAVOR");
pub(super) const FLAVORS: &[(&str, PackageKind)] = &[
    ("debian12", PackageKind::Deb),
    ("fedora", PackageKind::Rpm),
    ("opensuse", PackageKind::Rpm),
];

pub(super) fn flavor_of(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    FLAVORS
        .iter()
        .map(|(f, _)| *f)
        .find(|f| lower.contains(&format!("_{f}_")))
}

pub(super) fn rpm_flavor(os_release: &str) -> &'static str {
    let suse = os_release.lines().any(|line| {
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        matches!(key.trim(), "ID" | "ID_LIKE") && value.to_ascii_lowercase().contains("suse")
    });
    if suse {
        "opensuse"
    } else {
        "fedora"
    }
}

pub(super) fn wanted_flavor(kind: PackageKind) -> Option<&'static str> {
    if let Some(built) = PACKAGE_FLAVOR {
        if let Some((name, _)) = FLAVORS.iter().find(|(f, k)| *f == built && *k == kind) {
            return Some(name);
        }
    }
    (kind == PackageKind::Rpm)
        .then(|| rpm_flavor(&std::fs::read_to_string("/etc/os-release").unwrap_or_default()))
}

pub fn pick_asset(assets: &[ReleaseAsset]) -> Option<&ReleaseAsset> {
    let kind = wanted_kind()?;
    pick_asset_for(assets, kind, arch_names(), wanted_flavor(kind))
}

pub(super) fn pick_asset_for<'a>(
    assets: &'a [ReleaseAsset],
    kind: PackageKind,
    arch: &[&str],
    flavor: Option<&str>,
) -> Option<&'a ReleaseAsset> {
    assets.iter().find(|a| {
        let lower = a.name.to_ascii_lowercase();
        kind_of(&a.name) == Some(kind)
            && arch.iter().any(|x| lower.contains(x))
            && flavor_of(&a.name) == flavor
    })
}

pub(super) fn rpm_installer(pkg: &str) -> String {
    if Path::new("/usr/bin/zypper").exists() {
        format!(
            "pkexec zypper --non-interactive --no-refresh install --allow-unsigned-rpm {}",
            sh_quote(pkg)
        )
    } else if Path::new("/usr/bin/dnf").exists() {
        dnf_installer(&sh_quote(pkg))
    } else {
        format!("pkexec rpm -U {}", sh_quote(pkg))
    }
}

pub(super) fn dnf_installer(pkg: &str) -> String {
    format!(
        "pkexec dnf install -y --disablerepo='*' {pkg}; r=$?; case $r in 0|126|127) ;; *) pkexec dnf install -y {pkg};; esac"
    )
}
