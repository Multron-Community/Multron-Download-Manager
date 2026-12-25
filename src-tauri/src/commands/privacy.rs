use super::*;

#[tauri::command(async)]
pub fn clear_cookies(mgr: Mgr<'_>) -> R<usize> {
    Ok(mgr.forget_cookies_now())
}

#[tauri::command]
pub fn app_lock_set(mgr: Mgr<'_>) -> bool {
    crate::app_lock::is_set(&mgr.paths.data)
}

pub(super) async fn with_lock<T: Send + 'static>(
    mgr: &Mgr<'_>,
    work: impl FnOnce(&std::path::Path) -> anyhow::Result<T> + Send + 'static,
) -> R<T> {
    let data = mgr.paths.data.clone();
    tauri::async_runtime::spawn_blocking(move || work(&data))
        .await
        .map_err(err)?
        .map_err(anyhow_err)
}

#[tauri::command]
pub async fn app_lock_check(mgr: Mgr<'_>, password: String) -> R<bool> {
    with_lock(&mgr, move |data| crate::app_lock::check(data, &password)).await
}

#[tauri::command]
pub async fn app_lock_change(mgr: Mgr<'_>, current: String, password: String) -> R<()> {
    with_lock(&mgr, move |data| {
        if password.is_empty() {
            crate::app_lock::remove(data, &current)
        } else {
            crate::app_lock::set(data, &current, &password)
        }
    })
    .await
}

#[tauri::command(async)]
pub fn clear_traces(mgr: Mgr<'_>, what: Vec<String>) -> usize {
    mgr.clear_traces(&what)
}
