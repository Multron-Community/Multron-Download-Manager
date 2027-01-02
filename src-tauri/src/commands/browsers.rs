use super::*;

#[tauri::command]
pub fn captcha_list(mgr: Mgr<'_>) -> Vec<crate::captcha::Request> {
    mgr.captcha_list()
}

#[tauri::command]
pub fn captcha_open(mgr: Mgr<'_>, id: u64) -> R<()> {
    mgr.captcha_open(id).map_err(err)
}

#[tauri::command]
pub fn captcha_dismiss(mgr: Mgr<'_>, id: u64) {
    mgr.captcha_dismiss(id);
}

#[tauri::command]
pub fn bridge_status(mgr: Mgr<'_>) -> BridgeStatus {
    mgr.bridge.lock().clone()
}

#[tauri::command]
pub async fn approve_extension(mgr: Mgr<'_>, origin: String, allow: bool) -> R<Settings> {
    mgr.change_settings(move |s| {
        s.trusted_extensions.retain(|o| o != &origin);
        if allow {
            s.trusted_extensions.push(origin);
        }
    })
    .await
    .map_err(anyhow_err)
}

#[tauri::command]
pub async fn remove_extension(mgr: Mgr<'_>, origin: String) -> R<Settings> {
    mgr.uninstall_requests.lock().insert(origin.clone());
    mgr.extensions.forget(Some(&origin));
    mgr.change_settings(move |s| s.trusted_extensions.retain(|o| o != &origin))
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
pub async fn remove_extension_everywhere(mgr: Mgr<'_>) -> R<Settings> {
    mgr.extensions.forget(None);
    {
        let s = mgr.settings();
        let mut pending = mgr.uninstall_requests.lock();
        for o in &s.trusted_extensions {
            pending.insert(o.clone());
        }
        for id in crate::nativehost::CHROMIUM_IDS {
            pending.insert(format!("chrome-extension://{id}"));
        }
    }
    let saved = mgr
        .change_settings(|s| {
            s.trusted_extensions.clear();
            s.extension_setup_done = false;
        })
        .await
        .map_err(anyhow_err)?;
    let data = mgr.paths.data.clone();
    let _ = tokio::task::spawn_blocking(move || crate::nativehost::unregister(&data)).await;
    Ok(saved)
}

#[tauri::command]
pub async fn browser_list(mgr: Mgr<'_>) -> R<Vec<crate::browsers::Browser>> {
    let mut list = tauri::async_runtime::spawn_blocking(crate::browsers::detect)
        .await
        .unwrap_or_default();
    let s = mgr.settings();
    let trust = crate::extension_seen::Trust {
        bridge_running: mgr.bridge.lock().running,
        needs_approval: s.bridge_require_pairing,
        trusted: &s.trusted_extensions,
    };
    mgr.extensions
        .mark(&mut list, &trust, crate::util::now_ms());
    Ok(list)
}

#[tauri::command]
pub async fn setup_extension(
    app: AppHandle,
    mgr: Mgr<'_>,
    browser: String,
    store: Option<bool>,
) -> R<String> {
    mgr.pair_asked.lock().clear();
    tauri::async_runtime::spawn_blocking(move || {
        let b = crate::browsers::detect()
            .into_iter()
            .find(|b| b.id == browser)
            .ok_or_else(|| anyhow::anyhow!("{browser} is not installed"))?;
        let folder = crate::browsers::extension_folder_for(&app, &b)?;
        if store.unwrap_or(false) {
            crate::browsers::open_store(&b)?;
        } else {
            crate::browsers::open_page(&b)?;
        }
        Ok::<_, anyhow::Error>(folder.to_string_lossy().into_owned())
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command]
pub async fn install_firefox_xpi(app: AppHandle, mgr: Mgr<'_>, browser: String) -> R<String> {
    mgr.pair_asked.lock().clear();
    let b = tauri::async_runtime::spawn_blocking(move || {
        crate::browsers::detect()
            .into_iter()
            .find(|b| b.id == browser)
            .ok_or_else(|| anyhow::anyhow!("{browser} is not installed"))
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    let dir = crate::browsers::xpi_dir(&app, &b).map_err(err)?;
    let file = crate::browsers::download_signed_xpi(&mgr.api_client(), &dir)
        .await
        .map_err(err)?;
    let file = crate::msix::visible_path(&file);
    crate::browsers::open_xpi(&b, &file).map_err(err)?;
    Ok(file.to_string_lossy().into_owned())
}
