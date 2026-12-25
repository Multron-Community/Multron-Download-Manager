use super::*;

#[tauri::command]
pub fn playback_start(
    mgr: Mgr<'_>,
    request: crate::manager::playback::PlaybackRequest,
) -> R<crate::manager::playback::PlaybackView> {
    mgr.inner()
        .clone()
        .playback_start(request)
        .map_err(anyhow_err)
}

#[tauri::command]
pub fn playback_status(mgr: Mgr<'_>, id: String) -> Option<crate::manager::playback::PlaybackView> {
    mgr.playback_status(&id)
}

#[tauri::command]
pub fn playback_cancel(mgr: Mgr<'_>, id: String) {
    mgr.playback_cancel(&id);
}

#[tauri::command]
pub fn playback_open(mgr: Mgr<'_>, id: String) -> R<()> {
    mgr.open_playlist(&id).map_err(anyhow_err)
}

#[tauri::command]
pub fn playback_reveal(app: AppHandle, mgr: Mgr<'_>, id: String) -> R<()> {
    let path = mgr
        .playback_playlist(&id)
        .ok_or_else(|| "the playlist has not been created yet".to_string())?;
    app.opener().reveal_item_in_dir(path).map_err(err)
}

#[tauri::command]
pub fn rss_feeds(mgr: Mgr<'_>) -> Vec<crate::manager::FeedView> {
    mgr.rss_views()
}

#[tauri::command]
pub async fn rss_refresh(mgr: Mgr<'_>) -> R<usize> {
    mgr.inner().clone().refresh_rss().await.map_err(anyhow_err)
}

#[tauri::command]
pub async fn site_rule_test(
    mgr: Mgr<'_>,
    rule: crate::settings::SiteRule,
    url: String,
) -> R<crate::crawl::PageScan> {
    mgr.test_site_rule(rule, &url).await.map_err(anyhow_err)
}

#[tauri::command]
pub async fn rss_resolve(mgr: Mgr<'_>, url: String) -> R<crate::feeds::ResolvedFeed> {
    crate::feeds::resolve(&mgr.api_client(), &url)
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
pub async fn discover_feeds(mgr: Mgr<'_>, url: String) -> R<Vec<crate::feeds::FoundFeed>> {
    crate::feeds::discover(&mgr.api_client(), &url)
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
pub async fn podcast_search(mgr: Mgr<'_>, term: String) -> R<Vec<crate::feeds::Podcast>> {
    crate::feeds::search_podcasts(&mgr.api_client(), &term)
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
pub async fn rss_download(mgr: Mgr<'_>, feed: String, item: String) -> R<String> {
    mgr.rss_download(&feed, &item).await.map_err(anyhow_err)
}

#[tauri::command(async)]
pub fn rss_mark(mgr: Mgr<'_>, feed: String, item: String) -> R<()> {
    mgr.rss_mark(&feed, &item).map_err(anyhow_err)
}
