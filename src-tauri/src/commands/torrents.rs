use super::*;

#[tauri::command]
pub async fn torrent_inspect(
    mgr: Mgr<'_>,
    source: String,
    file: Option<String>,
) -> R<TorrentPreview> {
    let engine = mgr.torrent_engine().await.map_err(anyhow_err)?;
    let src = match file.filter(|f| !f.is_empty()) {
        Some(f) => TorrentSource::File(f.into()),
        None => TorrentSource::Url(source.trim().to_string()),
    };
    engine.inspect(&src).await.map_err(anyhow_err)
}

#[tauri::command(async)]
pub fn set_torrent_upload_limit(mgr: Mgr<'_>, id: String, kib: u64) -> R<()> {
    mgr.set_torrent_upload_limit(&id, kib).map_err(anyhow_err)
}

#[tauri::command(async)]
pub fn torrent_piece_order(mgr: Mgr<'_>, id: String, sequential: bool, first_last: bool) -> R<()> {
    mgr.set_piece_order(&id, sequential, first_last)
        .map_err(anyhow_err)
}

#[tauri::command]
pub async fn torrent_rename_file(mgr: Mgr<'_>, id: String, index: usize, name: String) -> R<()> {
    mgr.rename_torrent_file(&id, index, &name)
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
pub async fn torrent_certificate(
    mgr: Mgr<'_>,
    id: String,
    certificate: Option<String>,
    key: Option<String>,
) -> R<()> {
    mgr.set_torrent_certificate(&id, certificate.zip(key))
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
pub async fn torrent_auto_manage(mgr: Mgr<'_>, id: String, on: Option<bool>) -> R<()> {
    mgr.set_torrent_auto_manage(&id, on)
        .await
        .map_err(anyhow_err)
}

#[tauri::command(async)]
pub fn torrent_sharing(
    mgr: Mgr<'_>,
    id: String,
    slots: Option<u32>,
    super_seed: bool,
    share: Option<crate::model::ShareLimit>,
) -> R<()> {
    mgr.set_torrent_sharing(&id, slots, super_seed, share)
        .map_err(anyhow_err)
}

#[tauri::command]
pub async fn torrent_sources(
    mgr: Mgr<'_>,
    id: String,
    no_dht: bool,
    no_pex: bool,
    no_lsd: bool,
    web_seeds: Option<Vec<String>>,
) -> R<()> {
    mgr.set_torrent_sources(&id, no_dht, no_pex, no_lsd, web_seeds)
        .await
        .map_err(anyhow_err)
}

#[tauri::command]
pub async fn torrent_merge_trackers(
    mgr: Mgr<'_>,
    id: String,
    source: String,
    file: Option<String>,
) -> R<usize> {
    mgr.merge_trackers(&id, &source, file.as_deref())
        .await
        .map_err(anyhow_err)
}

#[tauri::command(async)]
pub fn torrent_file_priority(mgr: Mgr<'_>, id: String, files: Vec<usize>, rank: u8) -> R<()> {
    mgr.set_torrent_file_priority(&id, &files, rank)
        .map_err(anyhow_err)
}

#[tauri::command]
pub async fn torrent_force_start(mgr: Mgr<'_>, id: String, on: bool) -> R<()> {
    mgr.force_start(&id, on).await.map_err(anyhow_err)
}

#[tauri::command]
pub async fn torrent_details(mgr: Mgr<'_>, id: String) -> R<TorrentDetails> {
    mgr.torrent_details(&id).await.map_err(anyhow_err)
}

#[tauri::command]
pub async fn torrent_recheck(mgr: Mgr<'_>, id: String) -> R<()> {
    mgr.torrent_recheck(&id).await.map_err(anyhow_err)
}

#[tauri::command(async)]
pub fn torrent_ask_again(mgr: Mgr<'_>, id: String) -> R<()> {
    mgr.torrent_ask_again(&id).map_err(anyhow_err)
}

#[tauri::command(async)]
pub fn torrent_add_peers(mgr: Mgr<'_>, id: String, peers: Vec<String>) -> R<usize> {
    mgr.torrent_add_peers(&id, &peers).map_err(anyhow_err)
}

#[tauri::command(async)]
pub fn torrent_edit_tracker(mgr: Mgr<'_>, id: String, old: String, new: Option<String>) -> R<()> {
    mgr.torrent_edit_tracker(&id, &old, new.as_deref())
        .map_err(anyhow_err)
}

#[tauri::command(async)]
pub fn torrent_add_trackers(mgr: Mgr<'_>, id: String, trackers: Vec<String>) -> R<usize> {
    mgr.torrent_add_trackers(&id, &trackers).map_err(anyhow_err)
}

fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[tauri::command(async)]
pub fn torrent_export(mgr: Mgr<'_>, id: String, dest: String) -> R<()> {
    let file = mgr.torrent_file_path(&id).map_err(anyhow_err)?;
    if same_file(&file, std::path::Path::new(&dest)) {
        return Ok(());
    }
    std::fs::copy(file, dest).map(|_| ()).map_err(err)
}

#[tauri::command]
pub async fn create_torrent(
    mgr: Mgr<'_>,
    source: String,
    trackers: Vec<String>,
    piece_kib: Option<u32>,
    save_to: String,
    seed: bool,
) -> R<String> {
    let trackers = trackers
        .into_iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    mgr.create_torrent(
        std::path::PathBuf::from(source),
        trackers,
        piece_kib,
        std::path::PathBuf::from(save_to),
        seed,
    )
    .await
    .map_err(err)
}

#[tauri::command]
pub fn torrent_stream_url(mgr: Mgr<'_>, id: String, file: usize) -> R<String> {
    let bridge = mgr.bridge.lock().clone();
    if !bridge.running {
        return Err("turn on the browser bridge (Settings → Browser Integration) to play files while they download".into());
    }
    let hash = mgr.torrent_hash(&id).map_err(anyhow_err)?;
    Ok(format!(
        "http://127.0.0.1:{}/stream/{}/{hash}/{file}",
        bridge.port,
        mgr.stream_token()
    ))
}

#[tauri::command]
pub fn search_sites(mgr: Mgr<'_>) -> Vec<crate::search::SiteView> {
    crate::search::sites(&mgr.settings())
}

#[tauri::command]
pub async fn torrent_search(
    mgr: Mgr<'_>,
    query: String,
    sites: Option<Vec<String>>,
) -> R<crate::search::SearchOutcome> {
    Ok(mgr
        .inner()
        .clone()
        .search_all(&query, &sites.unwrap_or_default())
        .await)
}

#[tauri::command]
pub fn tracker_access(mgr: Mgr<'_>) -> Vec<crate::providers::AccessView> {
    mgr.tracker_access_views()
}

#[tauri::command]
pub async fn tracker_check(mgr: Mgr<'_>, site: String) -> R<crate::providers::AccessView> {
    mgr.tracker_check(&site).await.map_err(anyhow_err)
}

#[tauri::command]
pub async fn tracker_torrent(mgr: Mgr<'_>, site: String, url: String) -> R<String> {
    mgr.tracker_torrent(&site, &url)
        .await
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(anyhow_err)
}

#[tauri::command]
pub fn tracker_open(app: AppHandle, site: String) -> R<()> {
    let p = crate::providers::get(&site).ok_or_else(|| "unknown site".to_string())?;
    app.opener()
        .open_url(crate::providers::check_url(&p), None::<&str>)
        .map_err(err)
}

#[tauri::command]
pub async fn torrent_set_files(mgr: Mgr<'_>, id: String, files: Vec<usize>) -> R<()> {
    mgr.torrent_set_files(&id, files).await.map_err(anyhow_err)
}

#[tauri::command]
pub async fn torrent_session_status(mgr: Mgr<'_>) -> R<Value> {
    let running = mgr.global_stats().torrent;
    Ok(json!({
        "status": running.unwrap_or_default(),
        "error": mgr.torrent_error(),
    }))
}

#[tauri::command]
pub async fn start_torrent_engine(mgr: Mgr<'_>) -> R<()> {
    mgr.torrent_engine().await.map(|_| ()).map_err(anyhow_err)
}

#[tauri::command]
pub async fn fastest_trackers(mgr: Mgr<'_>, parallel: u32) -> R<crate::trackers::FastestTrackers> {
    let s = mgr.settings_copy();
    if !s.torrent_proxy.trim().is_empty() || !s.torrent_bind_interface.trim().is_empty() {
        let list = crate::trackers::fetch_public_trackers(&mgr.api_client())
            .await
            .map_err(err)?;
        return Ok(crate::trackers::FastestTrackers::unmeasured(list));
    }
    crate::trackers::find_fastest(&mgr.api_client(), parallel)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn reload_ip_filter(mgr: Mgr<'_>) -> R<FilterStatus> {
    Ok(mgr.reload_ip_filter(true).await)
}

#[tauri::command]
pub fn ip_filter_status(mgr: Mgr<'_>) -> FilterStatus {
    mgr.filter_status.lock().clone()
}

#[tauri::command]
pub fn i2p_status() -> crate::torrent_i2p::Status {
    crate::torrent_i2p::status()
}

#[tauri::command]
pub fn tracker_status() -> crate::tracker_server::TrackerStatus {
    crate::tracker_server::status()
}
