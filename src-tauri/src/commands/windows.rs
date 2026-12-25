use super::*;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub(super) settings: Settings,
    pub(super) downloads: Vec<DownloadView>,
    pub(super) version: String,
    pub(super) platform: String,
    pub(super) arch: String,
    pub(super) data_dir: String,
    pub(super) tools_dir: String,
}

#[tauri::command]
pub fn get_bootstrap(mgr: Mgr<'_>) -> Bootstrap {
    Bootstrap {
        settings: mgr.settings_copy(),
        downloads: mgr.views(),
        version: env!("CARGO_PKG_VERSION").into(),
        platform: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
        data_dir: crate::msix::visible_path(&mgr.paths.data)
            .to_string_lossy()
            .into_owned(),
        tools_dir: mgr.paths.tools.to_string_lossy().into_owned(),
    }
}

#[tauri::command]
pub fn ask_request(mgr: Mgr<'_>, window: tauri::WebviewWindow) -> Option<(AddRequest, Settings)> {
    let key = crate::askwin::key_of(window.label())?;
    crate::askwin::request(key).map(|r| (r, mgr.settings_copy()))
}

#[tauri::command]
pub fn ask_progress(mgr: Mgr<'_>, window: tauri::WebviewWindow) -> Option<(String, Settings)> {
    let key = crate::askwin::key_of(window.label())?;
    crate::askwin::progress(key).map(|id| (id, mgr.settings_copy()))
}

#[tauri::command]
pub fn ask_confirm(window: tauri::WebviewWindow) -> Option<String> {
    crate::askwin::confirm(crate::askwin::key_of(window.label())?)
}

#[tauri::command]
pub fn open_confirm_window(app: AppHandle, mgr: Mgr<'_>, id: String) -> R<()> {
    mgr.record(&id).map_err(anyhow_err)?;
    crate::askwin::open_confirm(&app, &id);
    Ok(())
}

#[tauri::command]
pub fn ask_started(window: tauri::WebviewWindow) {
    if let Some(key) = crate::askwin::key_of(window.label()) {
        crate::askwin::forget(key);
    }
    let _ = window.set_always_on_top(false);
}

#[tauri::command]
pub fn notice_list() -> Vec<crate::notice::Notice> {
    crate::notice::list()
}

#[tauri::command]
pub fn notice_dismiss(app: AppHandle, id: u64) {
    crate::notice::dismiss(&app, id);
}

#[tauri::command]
pub fn notice_layout(app: AppHandle, height: f64) -> R<()> {
    crate::notice::layout(&app, height).map_err(err)
}

#[tauri::command]
pub fn notice_show_download(app: AppHandle, id: Option<String>, start: bool, report: Option<bool>) {
    crate::show_main_window(&app);
    let _ = app.emit_to(
        "main",
        "app://select",
        serde_json::json!({ "id": id, "start": start, "report": report.unwrap_or(false) }),
    );
}

#[tauri::command]
pub fn starting_steps() -> Vec<&'static str> {
    crate::starting::running()
}

#[tauri::command]
pub fn start_reached(what: String) {
    crate::starting::window_reached(&what);
}

#[tauri::command]
pub fn quit_app(app: AppHandle) {
    crate::closing::ask(&app, 0);
}

#[tauri::command]
pub fn display_info() -> crate::display::Info {
    crate::display::info()
}

#[tauri::command]
pub fn display_ready() {
    crate::display::ready();
}

#[tauri::command]
pub fn restart_app(app: AppHandle) -> R<()> {
    if !crate::display::info().can_restart {
        return Err("this package cannot restart itself; close and open it again".into());
    }
    crate::display::restart(&app);
    Ok(())
}
