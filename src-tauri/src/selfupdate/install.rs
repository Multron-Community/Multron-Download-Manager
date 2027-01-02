use super::*;

pub fn install(update: &ReadyUpdate, relaunch: bool) -> Result<()> {
    let pkg = update.path.to_string_lossy().into_owned();
    match update.kind {
        PackageKind::WindowsSetup => {
            let mut cmd = Command::new(&update.path);
            cmd.args([
                "/VERYSILENT",
                "/SUPPRESSMSGBOXES",
                "/NORESTART",
                "/CLOSEAPPLICATIONS",
            ]);
            if relaunch {
                cmd.arg("/relaunch=1");
            }
            detach(&mut cmd);
            cmd.spawn().context("could not start the installer")?;
        }
        PackageKind::WindowsPortable => {
            let target = crate::portable::dir().ok_or_else(|| {
                anyhow!("Multron Download Manager is not running as a portable copy")
            })?;
            let exe = crate::util::own_exe()?;
            let exe_name = exe
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let staging = update.path.with_extension("staging");
            let _ = std::fs::remove_dir_all(&staging);
            let installed = (|| -> Result<()> {
                crate::portable::extract(&update.path, &staging)?;
                let root = crate::portable::package_root(&staging, &exe_name).ok_or_else(|| {
                    anyhow!("the portable package does not contain Multron Download Manager")
                })?;
                crate::portable::replace_files(&root, &target)
            })();
            let _ = std::fs::remove_dir_all(&staging);
            installed?;
            if relaunch {
                relaunch_later(&exe)?;
            }
        }
        PackageKind::Dmg => {
            let bundle = mac_bundle(&crate::util::own_exe()?)?;
            #[cfg(target_os = "macos")]
            remove_quarantine(&update.path);
            spawn_sh(&mac_script(
                &wait_for_exit(std::process::id()),
                &update.path,
                &bundle,
                relaunch,
            ))?;
        }
        PackageKind::AppImage => {
            if !running_as_appimage() {
                bail!("Multron Download Manager is not running from an AppImage");
            }
            let target = std::env::var("APPIMAGE").context("APPIMAGE is not set")?;
            let script = format!(
                "{wait}\ncp -f {pkg} {target}.new && chmod +x {target}.new && mv -f {target}.new {target} || rm -f {target}.new\n{relaunch}",
                wait = wait_for_exit(std::process::id()),
                pkg = sh_quote(&pkg),
                target = sh_quote(&target),
                relaunch = if relaunch { format!("{} &", sh_quote(&target)) } else { String::new() },
            );
            spawn_sh(&script)?;
        }
        PackageKind::Deb | PackageKind::Rpm => {
            let installer = if update.kind == PackageKind::Deb {
                format!("pkexec apt-get install -y {}", sh_quote(&pkg))
            } else {
                rpm_installer(&pkg)
            };
            let exe = crate::util::own_exe()?;
            let script = format!(
                "{wait}\n{installer}\n{relaunch}",
                wait = wait_for_exit(std::process::id()),
                relaunch = if relaunch {
                    format!("{} &", sh_quote(&exe.to_string_lossy()))
                } else {
                    String::new()
                },
            );
            spawn_sh(&script)?;
        }
    }
    Ok(())
}

pub(super) fn mac_bundle(exe: &Path) -> Result<PathBuf> {
    let bundle = exe
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .ok_or_else(|| anyhow!("not running from an .app bundle"))?;
    if bundle
        .components()
        .any(|c| c.as_os_str() == "AppTranslocation")
    {
        bail!("macOS runs this copy from a read-only place. Move Multron Download Manager to the Applications folder with Finder, open it from there and update again.");
    }
    Ok(bundle.to_path_buf())
}

pub(super) fn mac_script(wait: &str, dmg: &Path, bundle: &Path, relaunch: bool) -> String {
    let bundle = sh_quote(&bundle.to_string_lossy());
    format!(
        r#"{wait}
mnt=$(mktemp -d)
yes 2>/dev/null | PAGER=cat hdiutil attach -nobrowse -readonly -mountpoint "$mnt" {dmg} >/dev/null 2>&1
app=$(ls -d "$mnt"/*.app 2>/dev/null | head -n 1)
if [ -n "$app" ]; then
  rm -rf {bundle}.old
  if mv {bundle} {bundle}.old; then
    if ditto "$app" {bundle}; then
      rm -rf {bundle}.old
    else
      rm -rf {bundle}
      mv {bundle}.old {bundle}
    fi
  fi
fi
hdiutil detach -quiet "$mnt" || hdiutil detach -quiet -force "$mnt"
xattr -rd com.apple.quarantine {bundle} 2>/dev/null || true
xattr -cr {bundle} 2>/dev/null || true
codesign --verify --deep --strict {bundle} 2>/dev/null || codesign --force --deep --sign - {bundle} 2>/dev/null || true
{relaunch}"#,
        dmg = sh_quote(&dmg.to_string_lossy()),
        relaunch = if relaunch {
            format!("open {bundle} || {{ sleep 3; open -n {bundle}; }}")
        } else {
            String::new()
        },
    )
}

#[cfg(windows)]
pub(super) fn relaunch_later(exe: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = Command::new(crate::util::system_tool("powershell.exe"));
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        &relaunch_script(std::process::id(), exe),
    ]);
    detach(&mut cmd);
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.spawn()
        .context("could not restart Multron Download Manager")?;
    Ok(())
}

#[cfg(not(windows))]
pub(super) fn relaunch_later(_exe: &Path) -> Result<()> {
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn remove_quarantine(path: &Path) {
    match Command::new("xattr")
        .args(["-rd", "com.apple.quarantine"])
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
    {
        Ok(s) if s.success() => {
            tracing::debug!("removed quarantine flag from {}", path.display());
        }
        Ok(s) => {
            tracing::warn!(
                "xattr returned {} while removing quarantine from {}",
                s,
                path.display()
            );
        }
        Err(e) => {
            tracing::warn!(
                "could not run xattr to remove quarantine from {}: {e}",
                path.display()
            );
        }
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn relaunch_script(pid: u32, exe: &Path) -> String {
    let path = exe.to_string_lossy();
    let path = path
        .strip_prefix(r"\\?\")
        .unwrap_or(&path)
        .replace('\'', "''");
    format!(
        "Wait-Process -Id {pid} -Timeout 120 -ErrorAction SilentlyContinue; Start-Process -FilePath '{path}'"
    )
}

pub(super) fn wait_for_exit(pid: u32) -> String {
    format!(
        "n=0; while [ $n -lt 60 ] && kill -0 {pid} 2>/dev/null; do sleep 0.5; n=$((n+1)); done; sleep 1"
    )
}

pub(super) fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

pub(super) fn spawn_sh(script: &str) -> Result<()> {
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c").arg(script);
    detach(&mut cmd);
    cmd.spawn().context("could not start the update script")?;
    Ok(())
}

pub(super) fn detach(cmd: &mut Command) {
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
}
