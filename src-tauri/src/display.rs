use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::AppHandle;

const IDENTIFIER: &str = "com.multron.downloadmanager";
const MARKER: &str = "display-check.json";
const WATCHDOG: Duration = Duration::from_secs(45);
const WEBVIEW2_DEFAULT_ARGS: &str =
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Choices {
    pub linux_dmabuf: String,
    pub linux_compositing: String,
    pub linux_backend: String,
    pub linux_nvidia_sync: String,
    pub windows_gpu: String,
    pub windows_gpu_raster: String,
    pub windows_smooth_scrolling: String,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            linux_dmabuf: "auto".into(),
            linux_compositing: "auto".into(),
            linux_backend: "auto".into(),
            linux_nvidia_sync: "auto".into(),
            windows_gpu: "auto".into(),
            windows_gpu_raster: "auto".into(),
            windows_smooth_scrolling: "auto".into(),
        }
    }
}

impl Choices {
    pub fn normalized(mut self) -> Self {
        let keep = |v: &mut String, allowed: &[&str]| {
            if !allowed.contains(&v.as_str()) {
                *v = "auto".into();
            }
        };
        keep(&mut self.linux_dmabuf, &["auto", "on", "off"]);
        keep(&mut self.linux_compositing, &["auto", "on", "off"]);
        keep(&mut self.linux_backend, &["auto", "x11", "wayland"]);
        keep(&mut self.linux_nvidia_sync, &["auto", "on", "off"]);
        keep(&mut self.windows_gpu, &["auto", "on", "off"]);
        keep(&mut self.windows_gpu_raster, &["auto", "on", "off"]);
        keep(&mut self.windows_smooth_scrolling, &["auto", "on", "off"]);
        self
    }

    fn is_auto(&self) -> bool {
        *self == Choices::default()
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Environment {
    pub os: String,
    pub desktop: String,
    pub session: String,
    pub gpu_vendor: String,
    pub gpu_driver: String,
    pub render_node: bool,
    pub virtual_machine: String,
    pub sandbox: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub dmabuf: bool,
    pub compositing: bool,
    pub backend: String,
    pub nvidia_sync: bool,
    pub gpu: bool,
    pub gpu_raster: String,
    pub smooth_scrolling: bool,
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub environment: Environment,
    pub plan: Plan,
    pub chosen: Choices,
    pub external: Vec<String>,
    pub fell_back: bool,
    pub can_restart: bool,
    pub engine: String,
    pub engine_version: String,
}

static INFO: OnceLock<Mutex<Info>> = OnceLock::new();
static READY: AtomicBool = AtomicBool::new(false);
static WATCHING: AtomicBool = AtomicBool::new(false);
static RESTART: AtomicBool = AtomicBool::new(false);
static SET_HERE: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

fn info_cell() -> &'static Mutex<Info> {
    INFO.get_or_init(|| Mutex::new(Info::default()))
}

pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = crate::portable::data_dir() {
        return Some(dir);
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    }?;
    Some(base.join(IDENTIFIER))
}

pub fn read_choices(settings: &Path) -> Choices {
    std::fs::read(settings)
        .ok()
        .and_then(|raw| serde_json::from_slice::<Choices>(&raw).ok())
        .unwrap_or_default()
        .normalized()
}

fn reset_choices(settings: &Path) {
    let Ok(raw) = std::fs::read(settings) else {
        return;
    };
    let Ok(mut value) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return;
    };
    let Some(map) = value.as_object_mut() else {
        return;
    };
    let defaults = serde_json::to_value(Choices::default()).unwrap_or_default();
    if let Some(d) = defaults.as_object() {
        for (k, v) in d {
            map.insert(k.clone(), v.clone());
        }
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&value) {
        let tmp = settings.with_extension("json.display-tmp");
        if std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, settings).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

fn read_trim(path: impl AsRef<Path>) -> String {
    std::fs::read_to_string(path)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

pub fn detect() -> Environment {
    let os = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    let mut env = Environment {
        os: os.into(),
        ..Default::default()
    };
    if os != "linux" {
        return env;
    }
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let desktop = var("XDG_CURRENT_DESKTOP");
    let desktop = if desktop.is_empty() {
        var("DESKTOP_SESSION")
    } else {
        desktop
    };
    env.desktop = desktop
        .split(':')
        .map(|d| d.trim_start_matches("X-"))
        .filter(|d| !d.is_empty())
        .collect::<Vec<_>>()
        .join(" / ");
    let session = var("XDG_SESSION_TYPE").to_lowercase();
    env.session = if session == "wayland" || session == "x11" {
        session
    } else if !var("WAYLAND_DISPLAY").is_empty() {
        "wayland".into()
    } else if !var("DISPLAY").is_empty() {
        "x11".into()
    } else {
        String::new()
    };
    if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
        let mut cards: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("card") && !n.contains('-'))
            })
            .collect();
        cards.sort();
        let mut found: Vec<(String, String)> = Vec::new();
        for card in cards {
            let vendor = read_trim(card.join("device/vendor"));
            let driver = std::fs::read_link(card.join("device/driver"))
                .ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_default();
            let name = match vendor.as_str() {
                "0x10de" => "nvidia",
                "0x1002" => "amd",
                "0x8086" => "intel",
                "0x15ad" | "0x80ee" | "0x1af4" | "0x1234" | "0x1414" => "virtual",
                "" => continue,
                _ => "other",
            };
            found.push((name.into(), driver));
        }
        let pick = found
            .iter()
            .find(|(v, _)| v == "nvidia")
            .or_else(|| found.iter().find(|(v, _)| v != "virtual"))
            .or_else(|| found.first());
        if let Some((vendor, driver)) = pick {
            env.gpu_vendor = vendor.clone();
            env.gpu_driver = driver.clone();
        }
    }
    let nvidia = read_trim("/proc/driver/nvidia/version");
    if !nvidia.is_empty() {
        env.gpu_vendor = "nvidia".into();
        let version = nvidia
            .split_whitespace()
            .find(|w| {
                w.chars().filter(|c| *c == '.').count() >= 1
                    && w.chars().all(|c| c.is_ascii_digit() || c == '.')
            })
            .unwrap_or_default();
        env.gpu_driver = format!("nvidia {version}").trim().to_string();
    } else if env.gpu_vendor == "nvidia" && env.gpu_driver.is_empty() {
        env.gpu_driver = "nouveau".into();
    }
    env.render_node = std::fs::read_dir("/dev/dri")
        .map(|d| {
            d.flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with("renderD"))
        })
        .unwrap_or(false);
    let vendor = read_trim("/sys/class/dmi/id/sys_vendor");
    let product = read_trim("/sys/class/dmi/id/product_name");
    let both = format!("{vendor} {product}").to_lowercase();
    env.virtual_machine = if both.contains("virtualbox") || both.contains("innotek") {
        "VirtualBox".into()
    } else if both.contains("vmware") {
        "VMware".into()
    } else if both.contains("qemu") || both.contains("kvm") {
        "QEMU/KVM".into()
    } else if both.contains("microsoft") && both.contains("virtual") {
        "Hyper-V".into()
    } else if both.contains("parallels") {
        "Parallels".into()
    } else if env.gpu_vendor == "virtual" {
        "virtual".into()
    } else {
        String::new()
    };
    env.sandbox = if !var("FLATPAK_ID").is_empty() || Path::new("/.flatpak-info").exists() {
        "flatpak".into()
    } else if !var("SNAP").is_empty() {
        "snap".into()
    } else if !var("APPIMAGE").is_empty() {
        "appimage".into()
    } else {
        String::new()
    };
    env
}

fn on_off(choice: &str, auto: bool) -> bool {
    match choice {
        "on" => true,
        "off" => false,
        _ => auto,
    }
}

pub fn plan(env: &Environment, c: &Choices) -> Plan {
    let mut reasons = Vec::new();
    let nvidia_blob = env.gpu_vendor == "nvidia" && env.gpu_driver.starts_with("nvidia");
    let software = !env.render_node || !env.virtual_machine.is_empty();
    if c.linux_dmabuf == "auto" {
        reasons.push(if nvidia_blob {
            "dmabuf-nvidia".to_string()
        } else {
            "dmabuf-safe".to_string()
        });
    }
    let dmabuf = on_off(&c.linux_dmabuf, false);
    if c.linux_compositing == "auto" {
        reasons.push(if software {
            "compositing-software".to_string()
        } else {
            "compositing-gpu".to_string()
        });
    }
    let compositing = on_off(&c.linux_compositing, true);
    let backend = match c.linux_backend.as_str() {
        "x11" | "wayland" => c.linux_backend.clone(),
        _ if env.session == "wayland" && nvidia_blob => {
            reasons.push("backend-nvidia-wayland".into());
            "x11".into()
        }
        _ => String::new(),
    };
    let nvidia_sync = match c.linux_nvidia_sync.as_str() {
        "on" => true,
        "off" => false,
        _ => {
            let wayland = backend == "wayland" || (backend.is_empty() && env.session == "wayland");
            if nvidia_blob && wayland {
                reasons.push("nvidia-sync-wayland".into());
                true
            } else {
                false
            }
        }
    };
    let gpu = on_off(&c.windows_gpu, true);
    let gpu_raster = match c.windows_gpu_raster.as_str() {
        "on" | "off" => c.windows_gpu_raster.clone(),
        _ => String::new(),
    };
    let smooth_scrolling = on_off(&c.windows_smooth_scrolling, true);
    Plan {
        dmabuf,
        compositing,
        backend,
        nvidia_sync,
        gpu,
        gpu_raster,
        smooth_scrolling,
        reasons,
    }
}

pub fn webview2_args(p: &Plan) -> String {
    let mut args = String::from(WEBVIEW2_DEFAULT_ARGS);
    if !p.gpu {
        args.push_str(" --disable-gpu");
    }
    match p.gpu_raster.as_str() {
        "on" => args.push_str(" --enable-gpu-rasterization"),
        "off" => args.push_str(" --disable-gpu-rasterization"),
        _ => {}
    }
    if !p.smooth_scrolling {
        args.push_str(" --disable-smooth-scrolling");
    }
    args
}

fn env_plan(env: &Environment, p: &Plan) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    match env.os.as_str() {
        "linux" => {
            if !p.dmabuf {
                out.push(("WEBKIT_DISABLE_DMABUF_RENDERER", "1".to_string()));
            }
            if !p.compositing {
                out.push(("WEBKIT_DISABLE_COMPOSITING_MODE", "1".to_string()));
            }
            if !p.backend.is_empty() {
                out.push(("GDK_BACKEND", format!("{},*", p.backend)));
            }
            if p.nvidia_sync {
                out.push(("__NV_DISABLE_EXPLICIT_SYNC", "1".to_string()));
            }
        }
        "windows" => {
            let args = webview2_args(p);
            if args != WEBVIEW2_DEFAULT_ARGS {
                out.push(("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", args));
            }
        }
        _ => {}
    }
    out
}

pub fn prepare() {
    let environment = detect();
    let dir = config_dir();
    let settings = dir.as_ref().map(|d| d.join("settings.json"));
    let mut chosen = settings.as_deref().map(read_choices).unwrap_or_default();
    let mut fell_back = false;
    if let Some(marker) = dir.as_ref().map(|d| d.join(MARKER)) {
        if marker.exists() {
            let _ = std::fs::remove_file(&marker);
            if !chosen.is_auto() {
                fell_back = true;
                chosen = Choices::default();
                if let Some(s) = settings.as_deref() {
                    reset_choices(s);
                }
            }
        }
    }
    let plan = plan(&environment, &chosen);
    let mut external = Vec::new();
    for (key, value) in env_plan(&environment, &plan) {
        if std::env::var_os(key).is_some() {
            external.push(key.to_string());
        } else {
            std::env::set_var(key, value);
            SET_HERE.lock().unwrap_or_else(|e| e.into_inner()).push(key);
        }
    }
    for key in [
        "WEBKIT_DISABLE_DMABUF_RENDERER",
        "WEBKIT_DISABLE_COMPOSITING_MODE",
        "GDK_BACKEND",
        "__NV_DISABLE_EXPLICIT_SYNC",
        "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
    ] {
        if !external.iter().any(|k| k == key)
            && std::env::var_os(key).is_some()
            && !env_plan(&environment, &plan).iter().any(|(k, _)| *k == key)
        {
            external.push(key.to_string());
        }
    }
    let can_restart = environment.sandbox != "flatpak" && environment.sandbox != "snap";
    let engine = match environment.os.as_str() {
        "windows" => "WebView2",
        "macos" => "WKWebView",
        _ => "WebKitGTK",
    };
    *info_cell().lock().unwrap_or_else(|e| e.into_inner()) = Info {
        environment,
        plan,
        chosen,
        external,
        fell_back,
        can_restart,
        engine: engine.into(),
        engine_version: String::new(),
    };
}

pub fn info() -> Info {
    let mut info = info_cell()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if info.engine_version.is_empty() {
        info.engine_version = tauri::webview_version().unwrap_or_default();
    }
    info
}

pub fn ready() {
    READY.store(true, Ordering::SeqCst);
    if let Some(marker) = config_dir().map(|d| d.join(MARKER)) {
        let _ = std::fs::remove_file(marker);
    }
}

pub fn shown(app: &AppHandle) {
    if READY.load(Ordering::SeqCst) || WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    let chosen = info().chosen;
    if chosen.is_auto() {
        return;
    }
    let Some(dir) = config_dir() else {
        return;
    };
    let _ = std::fs::write(dir.join(MARKER), b"{\"waiting\":true}");
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(WATCHDOG);
        if READY.load(Ordering::SeqCst) {
            return;
        }
        tracing::warn!(
            "the window did not draw with the chosen display options; using the automatic ones"
        );
        reset_choices(&dir.join("settings.json"));
        if info().can_restart {
            restart(&app);
        }
    });
}

pub fn restart(app: &AppHandle) {
    RESTART.store(true, Ordering::SeqCst);
    crate::closing::ask(app, 0);
}

pub fn will_relaunch() -> bool {
    RESTART.load(Ordering::SeqCst) || crate::closing::reopens()
}

pub fn relaunch_if_asked() {
    let reopen = crate::closing::take_reopen();
    if !RESTART.load(Ordering::SeqCst) && reopen.is_none() {
        return;
    }
    relaunch_with(&reopen.unwrap_or_default());
}

pub fn relaunch_with(args: &[String]) {
    if let Err(e) = relaunch(args) {
        tracing::warn!("could not start Multron Download Manager again: {e:#}");
    }
}

fn without_own_env(cmd: &mut std::process::Command) {
    for key in SET_HERE.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        cmd.env_remove(key);
    }
}

#[cfg(not(windows))]
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

#[cfg(windows)]
fn relaunch(args: &[String]) -> anyhow::Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let exe = crate::util::own_exe()?;
    let path = exe.to_string_lossy();
    let path = path
        .strip_prefix(r"\\?\")
        .unwrap_or(&path)
        .replace('\'', "''");
    let script = format!(
        "Wait-Process -Id {} -Timeout 120 -ErrorAction SilentlyContinue; $a = @($env:MULTRON_REOPEN -split [char]10 | Where-Object {{ $_ }} | ForEach-Object {{ [char]34 + $_ + [char]34 }}); Remove-Item Env:MULTRON_REOPEN -ErrorAction SilentlyContinue; if ($a.Count) {{ Start-Process -FilePath '{path}' -ArgumentList $a }} else {{ Start-Process -FilePath '{path}' }}",
        std::process::id()
    );
    let mut cmd = std::process::Command::new(crate::util::system_tool("powershell.exe"));
    without_own_env(&mut cmd);
    let args: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| !a.contains(['"', '\n', '\r', '\0']) && !a.ends_with('\\'))
        .collect();
    cmd.env("MULTRON_REOPEN", args.join("\n"));
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        &script,
    ])
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::null())
    .creation_flags(CREATE_NO_WINDOW)
    .spawn()?;
    Ok(())
}

#[cfg(not(windows))]
fn relaunch(args: &[String]) -> anyhow::Result<()> {
    let start = if cfg!(target_os = "macos") {
        let exe = crate::util::own_exe()?;
        match exe
            .ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))
        {
            Some(bundle) => format!("open -n {}", sh_quote(&bundle.to_string_lossy())),
            None => format!("exec {}", sh_quote(&exe.to_string_lossy())),
        }
    } else {
        let exe = std::env::var("APPIMAGE")
            .ok()
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .map_or_else(std::env::current_exe, Ok)?;
        format!("exec {}", sh_quote(&exe.to_string_lossy()))
    };
    let args: String = args
        .iter()
        .filter(|a| !a.contains('\0'))
        .map(|a| format!(" {}", sh_quote(a)))
        .collect();
    let args = match args.is_empty() || !cfg!(target_os = "macos") {
        true => args,
        false => format!(" --args{args}"),
    };
    let mut cmd = std::process::Command::new("/bin/sh");
    without_own_env(&mut cmd);
    cmd.arg("-c")
        .arg(after_this_process(&format!("{start}{args}")))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn()?;
    std::mem::forget(child.stdin.take());
    Ok(())
}

#[cfg(not(windows))]
fn after_this_process(command: &str) -> String {
    format!("read -r _; {command} < /dev/null")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn the_next_start_waits_for_the_end_of_this_process() {
        use std::process::{Command, Stdio};
        let mut child = Command::new("/bin/sh")
            .args(["-c", &after_this_process("exec echo started")])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let held = child.stdin.take();
        std::thread::sleep(Duration::from_millis(300));
        assert!(child.try_wait().unwrap().is_none());
        drop(held);
        let out = child.wait_with_output().unwrap();
        assert_eq!(out.stdout, b"started\n");
    }

    fn linux(vendor: &str, driver: &str, session: &str) -> Environment {
        Environment {
            os: "linux".into(),
            desktop: "Cinnamon".into(),
            session: session.into(),
            gpu_vendor: vendor.into(),
            gpu_driver: driver.into(),
            render_node: true,
            ..Default::default()
        }
    }

    #[test]
    fn automatic_choices_keep_the_safe_renderer() {
        let p = plan(
            &linux("nvidia", "nvidia 620.85.02", "x11"),
            &Choices::default(),
        );
        assert!(!p.dmabuf);
        assert!(p.compositing);
        assert_eq!(p.backend, "");
        assert!(!p.nvidia_sync);
        let p = plan(&linux("amd", "amdgpu", "wayland"), &Choices::default());
        assert!(!p.dmabuf);
        assert_eq!(p.backend, "");
        assert!(!p.nvidia_sync);
    }

    #[test]
    fn nvidia_on_wayland_uses_x11_unless_told_otherwise() {
        let env = linux("nvidia", "nvidia 620.85.02", "wayland");
        let p = plan(&env, &Choices::default());
        assert_eq!(p.backend, "x11");
        assert!(!p.nvidia_sync);
        let c = Choices {
            linux_backend: "wayland".into(),
            ..Choices::default()
        };
        let p = plan(&env, &c);
        assert_eq!(p.backend, "wayland");
        assert!(p.nvidia_sync);
        let p = plan(&linux("nvidia", "nouveau", "wayland"), &Choices::default());
        assert_eq!(p.backend, "");
    }

    #[test]
    fn manual_choices_win() {
        let c = Choices {
            linux_dmabuf: "on".into(),
            linux_compositing: "off".into(),
            linux_backend: "x11".into(),
            linux_nvidia_sync: "off".into(),
            ..Default::default()
        };
        let env = linux("intel", "i915", "wayland");
        let p = plan(&env, &c);
        assert!(p.dmabuf && !p.compositing && p.backend == "x11" && !p.nvidia_sync);
        let vars = env_plan(&env, &p);
        assert!(vars.contains(&("WEBKIT_DISABLE_COMPOSITING_MODE", "1".into())));
        assert!(vars.contains(&("GDK_BACKEND", "x11,*".into())));
        assert!(!vars
            .iter()
            .any(|(k, _)| *k == "WEBKIT_DISABLE_DMABUF_RENDERER"));
    }

    #[test]
    fn webview2_keeps_the_default_arguments() {
        let env = Environment {
            os: "windows".into(),
            ..Default::default()
        };
        let p = plan(&env, &Choices::default());
        assert!(env_plan(&env, &p).is_empty());
        let c = Choices {
            windows_gpu: "off".into(),
            windows_gpu_raster: "on".into(),
            windows_smooth_scrolling: "off".into(),
            ..Default::default()
        };
        let p = plan(&env, &c);
        let args = webview2_args(&p);
        assert!(args.starts_with(WEBVIEW2_DEFAULT_ARGS));
        assert!(
            args.contains("--disable-gpu")
                && args.contains("--enable-gpu-rasterization")
                && args.contains("--disable-smooth-scrolling")
        );
    }

    #[test]
    fn unknown_values_become_automatic() {
        let c = Choices {
            linux_dmabuf: "maybe".into(),
            linux_backend: "mir".into(),
            ..Default::default()
        }
        .normalized();
        assert_eq!(c, Choices::default());
    }

    #[test]
    fn reset_keeps_other_settings() {
        let dir = std::env::temp_dir().join(format!("mdm-display-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        std::fs::write(
            &file,
            br#"{"theme":"dark","linuxDmabuf":"on","windowsGpu":"off"}"#,
        )
        .unwrap();
        assert_eq!(read_choices(&file).linux_dmabuf, "on");
        reset_choices(&file);
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(v["theme"], "dark");
        assert_eq!(v["linuxDmabuf"], "auto");
        assert_eq!(v["windowsGpu"], "auto");
        assert!(read_choices(&file).is_auto());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
