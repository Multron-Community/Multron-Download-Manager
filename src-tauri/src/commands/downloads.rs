use super::*;

#[tauri::command]
pub fn get_downloads(mgr: Mgr<'_>) -> Vec<DownloadView> {
    mgr.views()
}

#[tauri::command]
pub fn get_global_stats(mgr: Mgr<'_>) -> GlobalStats {
    mgr.global_stats()
}

#[tauri::command]
pub async fn probe_url(
    mgr: Mgr<'_>,
    url: String,
    referrer: Option<String>,
    cookies: Option<Vec<BrowserCookie>>,
) -> R<ProbeInfo> {
    Ok(mgr
        .probe_url(&url, referrer, cookies.as_deref().unwrap_or_default())
        .await)
}

#[tauri::command]
pub async fn check_link(
    mgr: Mgr<'_>,
    url: String,
    referrer: Option<String>,
    cookies: Option<Vec<BrowserCookie>>,
) -> R<ProbeInfo> {
    Ok(mgr
        .check_link(&url, referrer, cookies.as_deref().unwrap_or_default())
        .await)
}

#[tauri::command]
pub async fn scan_page(
    mgr: Mgr<'_>,
    url: String,
    referrer: Option<String>,
    cookies: Option<Vec<BrowserCookie>>,
    timeout: Option<u64>,
) -> R<crate::crawl::PageScan> {
    mgr.scan_page(
        &url,
        referrer,
        cookies.as_deref().unwrap_or_default(),
        timeout.unwrap_or(25),
    )
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn media_probe(
    mgr: Mgr<'_>,
    url: String,
    cookies: Option<Vec<BrowserCookie>>,
    referrer: Option<String>,
    user_agent: Option<String>,
) -> R<MediaInfo> {
    let settings = mgr.settings();
    mgr.tools
        .probe_with_cookies(
            &url,
            cookies.as_deref().unwrap_or_default(),
            &mgr.paths.cookies,
            &settings.cookies_from_browser,
            referrer.as_deref(),
            user_agent.as_deref(),
        )
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
pub async fn archive_list(
    mgr: Mgr<'_>,
    url: String,
    referrer: Option<String>,
    cookies: Option<Vec<BrowserCookie>>,
) -> R<crate::remote_archive::Listing> {
    mgr.list_archive(&url, referrer, cookies.as_deref().unwrap_or_default())
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
pub async fn add_download(mgr: Mgr<'_>, request: AddRequest) -> R<String> {
    mgr.add(request).await.map_err(anyhow_err)
}

#[tauri::command]
pub async fn pause_download(mgr: Mgr<'_>, id: String) -> R<()> {
    mgr.pause(&id).await.map_err(anyhow_err)
}

#[tauri::command]
pub async fn resume_download(mgr: Mgr<'_>, id: String) -> R<()> {
    mgr.allow_link(&id);
    mgr.resume(&id).await.map_err(anyhow_err)
}

#[tauri::command]
pub async fn remove_download(
    mgr: Mgr<'_>,
    id: String,
    delete_files: bool,
    shred: Option<bool>,
    recycle: Option<bool>,
) -> R<()> {
    mgr.remove_with(&id, delete_files, shred, recycle.unwrap_or(false))
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
pub async fn remove_downloads(
    mgr: Mgr<'_>,
    ids: Vec<String>,
    delete_files: bool,
    shred: Option<bool>,
    recycle: Option<bool>,
) -> R<usize> {
    let (removed, _) = mgr
        .remove_many(&ids, delete_files, shred, recycle.unwrap_or(false))
        .await;
    Ok(removed)
}

#[tauri::command]
pub async fn shred_drive(dir: String) -> Option<bool> {
    tauri::async_runtime::spawn_blocking(move || crate::shred::is_ssd(std::path::Path::new(&dir)))
        .await
        .ok()
        .flatten()
}

#[tauri::command]
pub async fn pause_all(mgr: Mgr<'_>) -> R<()> {
    mgr.pause_all().await;
    Ok(())
}

#[tauri::command]
pub async fn resume_all(mgr: Mgr<'_>) -> R<()> {
    mgr.resume_all().await;
    Ok(())
}

#[tauri::command(async)]
pub fn clear_finished(mgr: Mgr<'_>) {
    mgr.clear_finished();
}

#[tauri::command]
pub fn set_threads(mgr: Mgr<'_>, id: String, threads: u32) -> R<()> {
    mgr.set_threads(&id, threads).map_err(anyhow_err)
}

#[tauri::command]
pub async fn move_download(mgr: Mgr<'_>, id: String, dir: String) -> R<()> {
    mgr.move_download(&id, &dir).await.map_err(anyhow_err)
}

#[tauri::command]
pub fn set_download_priority(mgr: Mgr<'_>, ids: Vec<String>, priority: i8) -> R<()> {
    mgr.set_priority(&ids, priority);
    Ok(())
}

#[tauri::command]
pub async fn start_download_now(mgr: Mgr<'_>, id: String) -> R<()> {
    mgr.start_now(&id).await.map_err(anyhow_err)
}

#[tauri::command]
pub async fn rename_download(mgr: Mgr<'_>, id: String, name: String) -> R<()> {
    mgr.rename_download(&id, &name).await.map_err(anyhow_err)
}

#[tauri::command]
pub fn set_speed_limit(mgr: Mgr<'_>, id: String, kib: u64) -> R<()> {
    mgr.set_speed_limit(&id, kib).map_err(anyhow_err)
}

#[tauri::command]
pub async fn set_expected_hash(mgr: Mgr<'_>, id: String, hash: Option<String>) -> R<()> {
    mgr.set_expected_hash(&id, hash).await.map_err(anyhow_err)
}

#[tauri::command]
pub async fn stop_all(mgr: Mgr<'_>) -> R<()> {
    mgr.inner().clone().stop_all().await;
    Ok(())
}

#[tauri::command]
pub async fn set_download_login(
    mgr: Mgr<'_>,
    id: String,
    user: String,
    password: String,
    remember: bool,
) -> R<()> {
    mgr.inner()
        .clone()
        .set_download_login(&id, &user, &password, remember)
        .await
        .map_err(err)
}

#[tauri::command]
pub fn set_download_meta(mgr: Mgr<'_>, id: String, tags: Vec<String>, note: String) -> R<()> {
    mgr.set_download_meta(&id, tags, note).map_err(anyhow_err)
}

#[tauri::command]
pub fn set_download_category(mgr: Mgr<'_>, ids: Vec<String>, category: Option<String>) -> R<()> {
    let m = mgr.inner().clone();
    let follow = ids.clone();
    let result = mgr.set_download_category(&ids, category);
    if result.is_ok() {
        tauri::async_runtime::spawn(async move {
            for id in follow {
                if let Err(e) = m.follow_category(&id).await {
                    let words = m.word("Could not move the torrent to its category folder");
                    m.toast("error", format!("{words}: {e:#}"));
                }
            }
        });
    }
    result.map_err(anyhow_err)
}

#[tauri::command]
pub fn set_download_mirrors(mgr: Mgr<'_>, id: String, mirrors: Vec<String>) -> R<()> {
    mgr.set_download_mirrors(&id, mirrors).map_err(anyhow_err)
}

#[tauri::command]
pub async fn change_download_link(
    mgr: Mgr<'_>,
    id: String,
    link: String,
    start_over: bool,
) -> R<crate::manager::NewLink> {
    mgr.change_link(&id, &link, start_over)
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
pub fn open_link_window(mgr: Mgr<'_>, id: String) -> R<()> {
    mgr.open_link_window(&id).map_err(anyhow_err)
}

#[tauri::command]
pub fn wait_for_link(mgr: Mgr<'_>, id: Option<String>) {
    mgr.wait_for_link(id);
}

#[tauri::command]
pub fn download_history(mgr: Mgr<'_>) -> Vec<crate::extras::HistoryItem> {
    mgr.history.list()
}

#[tauri::command(async)]
pub fn download_history_remove(mgr: Mgr<'_>, id: String) {
    mgr.history.remove(&id);
}

#[tauri::command(async)]
pub fn download_history_clear(mgr: Mgr<'_>) {
    mgr.history.clear();
}

#[tauri::command]
pub fn extract_download(mgr: Mgr<'_>, id: String) -> R<()> {
    mgr.inner().clone().extract_download(&id).map_err(err)
}

#[tauri::command]
pub fn find_duplicate(mgr: Mgr<'_>, request: AddRequest) -> Option<crate::model::Duplicate> {
    let found = mgr.find_duplicate(&request);
    if found.is_some() {
        mgr.merge_duplicate_trackers(&request);
    }
    found
}

#[tauri::command]
pub fn extract_with_password(mgr: Mgr<'_>, id: String, password: Option<String>) -> R<()> {
    mgr.inner()
        .clone()
        .extract_with_password(&id, password)
        .map_err(anyhow_err)
}

#[tauri::command]
pub fn take_pending(mgr: Mgr<'_>) -> Vec<Pending> {
    mgr.take_pending()
}

#[tauri::command]
pub async fn set_start_time(mgr: Mgr<'_>, ids: Vec<String>, at: Option<i64>) -> R<()> {
    mgr.set_start_time(&ids, at).await.map_err(anyhow_err)
}

#[tauri::command]
pub async fn find_sha256(mgr: Mgr<'_>, url: String, filename: Option<String>) -> R<Option<Value>> {
    Ok(
        crate::manager::find_sha256(&mgr.api_client(), &url, filename.as_deref())
            .await
            .map(|(hash, source)| json!({ "hash": hash, "source": source })),
    )
}

#[tauri::command]
pub fn move_in_queue(mgr: Mgr<'_>, id: String, to: String) -> R<()> {
    mgr.move_in_queue(&id, &to).map_err(anyhow_err)
}
