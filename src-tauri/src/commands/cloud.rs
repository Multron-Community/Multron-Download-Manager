use super::*;

#[tauri::command]
pub async fn smartscreen_status() -> String {
    tauri::async_runtime::spawn_blocking(crate::security::smartscreen_status)
        .await
        .unwrap_or("unsupported")
        .to_string()
}

#[tauri::command]
pub async fn cloud_scan_with_password(mgr: Mgr<'_>, id: String, password: String) -> R<()> {
    mgr.inner()
        .clone()
        .scan_locked_in_cloud(&id, password)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn virustotal_open(
    app: tauri::AppHandle,
    mgr: Mgr<'_>,
    id: String,
    file: Option<String>,
) -> R<String> {
    use tauri_plugin_opener::OpenerExt;
    let path = mgr
        .file_to_check(&id, file.as_deref())
        .map_err(anyhow_err)?;
    if !path.is_file() {
        return Err("this download is a folder; VirusTotal checks one file at a time".into());
    }
    let sha = tauri::async_runtime::spawn_blocking(move || crate::virustotal::sha256_file(&path))
        .await
        .map_err(err)?
        .map_err(anyhow_err)?;
    app.opener()
        .open_url(
            format!("https://www.virustotal.com/gui/file/{sha}"),
            None::<&str>,
        )
        .map_err(err)?;
    Ok(sha)
}

#[tauri::command]
pub async fn virustotal_check(
    mgr: Mgr<'_>,
    id: String,
    file: Option<String>,
    upload: bool,
) -> R<crate::virustotal::VtResult> {
    let key = mgr.settings().virustotal_key.clone();
    if key.is_empty() {
        return Err("add your VirusTotal API key in Settings → VirusTotal first".into());
    }
    let path = mgr
        .file_to_check(&id, file.as_deref())
        .map_err(anyhow_err)?;
    if !path.is_file() {
        return Err("this download is a folder; VirusTotal checks one file at a time".into());
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let hashed = path.clone();
    let sha = tauri::async_runtime::spawn_blocking(move || crate::virustotal::sha256_file(&hashed))
        .await
        .map_err(err)?
        .map_err(anyhow_err)?;
    let client = mgr.api_client();
    let result = if upload {
        crate::virustotal::upload(&client, &key, &path, &sha, &name).await
    } else {
        crate::virustotal::lookup(&client, &key, &sha, &name).await
    };
    result.map_err(anyhow_err)
}

#[tauri::command(async)]
pub fn cloud_history(mgr: Mgr<'_>) -> Vec<crate::protection::HistoryEntry> {
    mgr.protection.prune(mgr.settings().cloud_history_days);
    mgr.protection.history()
}

#[tauri::command(async)]
pub fn cloud_history_clear(mgr: Mgr<'_>) {
    mgr.protection.clear_history();
}

#[tauri::command]
pub fn quarantine_list(mgr: Mgr<'_>) -> Vec<crate::protection::QuarantineItem> {
    mgr.protection.quarantine()
}

#[tauri::command(async)]
pub fn quarantine_restore(mgr: Mgr<'_>, id: u64) -> R<()> {
    mgr.quarantine_restore(id).map_err(err)
}

#[tauri::command(async)]
pub fn quarantine_delete(mgr: Mgr<'_>, id: u64) -> R<()> {
    mgr.quarantine_delete(id).map_err(err)
}

#[tauri::command(async)]
pub fn cloud_scan_all(mgr: Mgr<'_>) -> R<usize> {
    mgr.scan_all_in_cloud().map_err(anyhow_err)
}

#[tauri::command]
pub fn cloud_scan_report(
    mgr: Mgr<'_>,
    id: String,
) -> Option<crate::manager::automation::CloudReport> {
    mgr.cloud_report(&id)
}

#[tauri::command(async)]
pub fn cloud_scan_paths(mgr: Mgr<'_>, paths: Vec<std::path::PathBuf>) -> R<usize> {
    mgr.scan_paths_in_cloud(&paths).map_err(anyhow_err)
}

#[tauri::command]
pub async fn cloud_status(mgr: Mgr<'_>) -> R<crate::cloudscan::ServerStatus> {
    let accepted = mgr.settings().cloud_scan_accepted;
    Ok(crate::cloudscan::server_status(accepted).await)
}

#[tauri::command]
pub async fn cloud_report_wrong(
    sha256: String,
    name: String,
    missed: bool,
    note: String,
) -> R<crate::cloudscan::WrongResult> {
    crate::cloudscan::report_wrong(&sha256, &name, missed, &note)
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
pub fn cloud_scan_stop(mgr: Mgr<'_>, id: String) {
    mgr.stop_cloud_scan(&id);
}

#[tauri::command]
pub fn cloud_scan_download(mgr: Mgr<'_>, id: String) -> R<()> {
    mgr.scan_in_cloud(&id).map_err(anyhow_err)
}
