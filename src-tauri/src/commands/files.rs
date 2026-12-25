use super::*;

pub const CONFIRM_START: &str = "confirm_start";

#[tauri::command]
pub fn open_file(
    app: AppHandle,
    mgr: Mgr<'_>,
    id: String,
    confirmed: Option<bool>,
    skip_scan: Option<bool>,
) -> R<()> {
    mgr.open_check(
        &id,
        confirmed == Some(true),
        skip_scan == Some(true) || confirmed == Some(true),
    )
    .map_err(|e| e.to_string())?;
    let path = mgr.file_path(&id).map_err(anyhow_err)?;
    let s = mgr.settings();
    if (s.ask_before_opening_files
        || (crate::security::is_program(&path) && s.ask_before_starting_programs))
        && confirmed != Some(true)
    {
        return Err(CONFIRM_START.into());
    }
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(err)
}

#[tauri::command]
pub fn show_in_folder(app: AppHandle, mgr: Mgr<'_>, id: String) -> R<()> {
    let path = mgr.file_path(&id).map_err(anyhow_err)?;
    if path.is_dir() {
        app.opener()
            .open_path(path.to_string_lossy(), None::<&str>)
            .map_err(err)
    } else {
        app.opener().reveal_item_in_dir(path).map_err(err)
    }
}

#[tauri::command]
pub fn drag_out(mgr: Mgr<'_>, window: tauri::WebviewWindow, ids: Vec<String>) -> R<usize> {
    let files: Vec<std::path::PathBuf> = ids
        .iter()
        .filter(|id| {
            mgr.record(id)
                .is_ok_and(|r| r.status == crate::model::Status::Completed)
        })
        .filter(|id| mgr.open_check(id, false, true).is_ok())
        .filter_map(|id| mgr.file_path(id).ok())
        .filter(|p| p.exists())
        .collect();
    let count = files.len();
    if count > 0 {
        crate::dragout::start(&window, files).map_err(anyhow_err)?;
    }
    Ok(count)
}

#[tauri::command]
pub fn drag_out_supported() -> bool {
    crate::dragout::supported()
}

#[tauri::command]
pub fn open_path(app: AppHandle, path: String) -> R<()> {
    if !std::path::Path::new(&path).exists() {
        return Err(format!("{path} does not exist"));
    }
    app.opener().open_path(path, None::<&str>).map_err(err)
}

fn is_web_link(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && reqwest::Url::parse(url).is_ok_and(|u| u.has_host())
}

#[tauri::command]
pub fn open_url(app: AppHandle, url: String) -> R<()> {
    if !is_web_link(&url) {
        return Err("only web links can be opened".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(err)
}

#[tauri::command]
pub fn reveal_downloaded_file(app: AppHandle, mgr: Mgr<'_>, id: String, path: String) -> R<()> {
    let target = mgr.reveal_path_of(&id, &path).map_err(anyhow_err)?;
    app.opener().reveal_item_in_dir(target).map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskSpace {
    pub(super) free: u64,
    pub(super) total: u64,
}

#[tauri::command(async)]
pub fn disk_space(mgr: Mgr<'_>, path: Option<String>) -> R<DiskSpace> {
    let mut p =
        std::path::PathBuf::from(path.unwrap_or_else(|| mgr.settings().download_dir.clone()));
    while !p.exists() {
        if !p.pop() {
            break;
        }
    }
    Ok(DiskSpace {
        free: fs4::available_space(&p).map_err(err)?,
        total: fs4::total_space(&p).map_err(err)?,
    })
}

#[tauri::command]
pub fn extension_dir(app: AppHandle, firefox: Option<bool>) -> R<String> {
    crate::browsers::extension_folder(&app, firefox.unwrap_or(false))
        .map(|d| d.to_string_lossy().into_owned())
        .map_err(err)
}
