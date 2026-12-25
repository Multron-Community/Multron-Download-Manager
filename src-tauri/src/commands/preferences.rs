use super::*;

#[tauri::command]
pub fn language_list() -> Vec<crate::i18n::LanguageInfo> {
    crate::i18n::list()
}

#[tauri::command]
pub fn language_strings(code: String) -> std::collections::HashMap<String, String> {
    crate::i18n::strings(&code)
}

#[tauri::command]
pub fn language_reload() -> Vec<crate::i18n::LanguageInfo> {
    crate::i18n::reload();
    crate::i18n::list()
}

#[tauri::command]
pub fn language_folder(app: AppHandle) -> R<String> {
    let dir = crate::i18n::dir().ok_or("The language folder was not found")?;
    app.opener()
        .open_path(dir.to_string_lossy().to_string(), None::<&str>)
        .map_err(err)?;
    Ok(dir.to_string_lossy().to_string())
}

#[tauri::command(async)]
pub fn background_store(mgr: Mgr<'_>, path: String) -> R<String> {
    crate::wallpaper::store(&mgr.paths.data, std::path::Path::new(&path))
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(err)
}

#[tauri::command(async)]
pub fn background_data(mgr: Mgr<'_>, path: String) -> Option<String> {
    crate::wallpaper::data_url(&mgr.paths.data, std::path::Path::new(&path))
}

#[tauri::command(async)]
pub fn backup_export(mgr: Mgr<'_>, path: String, secrets: bool) -> R<()> {
    mgr.export_backup(std::path::Path::new(&path), secrets)
        .map_err(err)
}

#[tauri::command(async)]
pub fn auto_backups(mgr: Mgr<'_>) -> (String, Vec<crate::extras::BackupFile>) {
    let dir = mgr.auto_backup_dir();
    let list = crate::extras::auto_backups(&dir);
    (dir.to_string_lossy().into_owned(), list)
}

#[tauri::command(async)]
pub fn auto_backup_now(mgr: Mgr<'_>) -> R<crate::extras::BackupFile> {
    mgr.auto_backup_now().map_err(err)
}

#[tauri::command(async)]
pub fn backup_import(mgr: Mgr<'_>, path: String) -> R<(usize, Settings)> {
    mgr.inner()
        .clone()
        .import_backup(std::path::Path::new(&path))
        .map_err(err)
}

#[tauri::command]
pub fn get_settings(mgr: Mgr<'_>) -> Settings {
    mgr.settings_copy()
}

#[tauri::command]
pub async fn save_settings(mgr: Mgr<'_>, settings: Settings) -> R<Settings> {
    mgr.save_settings(settings).await.map_err(anyhow_err)
}

#[tauri::command]
pub async fn save_settings_changes(
    mgr: Mgr<'_>,
    base: serde_json::Value,
    next: serde_json::Value,
) -> R<Settings> {
    mgr.save_settings_changes(base, next)
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
pub async fn reset_settings(mgr: Mgr<'_>) -> R<Settings> {
    mgr.change_settings(|s| {
        *s = Settings {
            trusted_extensions: std::mem::take(&mut s.trusted_extensions),
            bridge_port: s.bridge_port,
            ..Settings::default()
        }
    })
    .await
    .map_err(anyhow_err)
}

#[tauri::command(async)]
pub fn apply_category_language(mgr: Mgr<'_>, rename: bool) -> R<usize> {
    mgr.apply_category_language(rename).map_err(anyhow_err)
}

#[tauri::command]
pub async fn web_picture(mgr: Mgr<'_>, url: String) -> R<tauri::ipc::Response> {
    let s = mgr.settings();
    if !s.web_pictures {
        return Err("pictures from websites are turned off in Settings → Privacy".into());
    }
    let client = mgr.web_client();
    crate::pictures::load(&client, &url, s.block_private_links)
        .await
        .map(tauri::ipc::Response::new)
        .map_err(anyhow_err)
}

#[tauri::command]
pub fn appearance_support() -> crate::appearance::Support {
    crate::appearance::support()
}

#[tauri::command]
pub fn apply_appearance(
    window: tauri::WebviewWindow,
    theme: String,
    transparency: bool,
    material: String,
    tint: Option<[u8; 4]>,
) -> bool {
    crate::appearance::apply(&window, &theme, transparency, &material, tint)
}
