use super::*;

#[tauri::command]
pub async fn tools_status(mgr: Mgr<'_>) -> R<ToolStatus> {
    Ok(mgr.tools.status().await)
}

#[tauri::command]
pub async fn update_ytdlp(app: AppHandle, mgr: Mgr<'_>) -> R<String> {
    mgr.tools
        .install_ytdlp(move |p| {
            let _ = app.emit(EVT_TOOLS, p);
        })
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn install_ffmpeg(app: AppHandle, mgr: Mgr<'_>) -> R<()> {
    mgr.tools
        .renew_ffmpeg(
            move |p| {
                let _ = app.emit(EVT_TOOLS, p);
            },
            &tokio_util::sync::CancellationToken::new(),
        )
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn install_deno(app: AppHandle, mgr: Mgr<'_>) -> R<String> {
    mgr.tools
        .install_deno(
            move |p| {
                let _ = app.emit(EVT_TOOLS, p);
            },
            &tokio_util::sync::CancellationToken::new(),
        )
        .await
        .map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateReport {
    pub(super) app: AppUpdate,
    pub(super) app_managed_by: Option<String>,
    pub(super) components: Vec<crate::media::ComponentUpdate>,
    pub(super) checked_at: i64,
}

#[tauri::command]
pub async fn check_updates(mgr: Mgr<'_>) -> R<UpdateReport> {
    let choice = updates::Choice::from_settings(&mgr.settings());
    let client = mgr.api_client();
    let (app, ytdlp, ffmpeg, deno) = tokio::join!(
        updates::check_app(&client, &choice),
        mgr.tools.ytdlp_update(),
        mgr.tools.ffmpeg_update(),
        mgr.tools.deno_update()
    );
    let app_managed_by = crate::sandbox::current()
        .map(|s| match s {
            crate::sandbox::Sandbox::Flatpak(_) => "flatpak".to_string(),
            crate::sandbox::Sandbox::Snap(_) => "snap".to_string(),
        })
        .or_else(|| crate::sandbox::pacman_managed().then(|| "aur".to_string()))
        .or_else(|| crate::msix::packaged().then(|| "msstore".to_string()))
        .or_else(|| {
            (crate::sandbox::distro_build() || crate::sandbox::portage_managed())
                .then(|| "distro".to_string())
        });
    Ok(UpdateReport {
        app,
        app_managed_by,
        components: vec![ytdlp, ffmpeg, deno],
        checked_at: crate::util::now_ms(),
    })
}

#[tauri::command]
pub async fn check_app_update(mgr: Mgr<'_>) -> R<AppUpdate> {
    let choice = updates::Choice::from_settings(&mgr.settings());
    Ok(updates::check_app(&mgr.api_client(), &choice).await)
}

#[tauri::command]
pub async fn check_component(mgr: Mgr<'_>, id: String) -> R<crate::media::ComponentUpdate> {
    match id.as_str() {
        "ytdlp" => Ok(mgr.tools.ytdlp_update().await),
        "ffmpeg" => Ok(mgr.tools.ffmpeg_update().await),
        "deno" => Ok(mgr.tools.deno_update().await),
        other => Err(format!("unknown component {other}")),
    }
}

#[tauri::command]
pub async fn download_app_update(
    app: AppHandle,
    mgr: Mgr<'_>,
    any_kind: Option<bool>,
) -> R<Option<crate::selfupdate::ReadyUpdate>> {
    let choice = if any_kind.unwrap_or(false) {
        updates::Choice::default()
    } else {
        updates::Choice::from_settings(&mgr.settings())
    };
    crate::selfupdate::fetch_latest(&app, &mgr.api_client(), &choice)
        .await
        .map_err(err)
}

#[tauri::command]
pub fn mandatory_update_status() -> Option<crate::selfupdate::MandatoryStatus> {
    crate::selfupdate::mandatory_status()
}

#[tauri::command]
pub async fn retry_mandatory_update(app: AppHandle, mgr: Mgr<'_>) -> R<()> {
    crate::selfupdate::mandatory_update(&app, &mgr).await;
    Ok(())
}

#[tauri::command]
pub fn mandatory_update_later(app: AppHandle) {
    crate::selfupdate::mandatory_later(&app);
}

#[tauri::command]
pub fn app_update_ready() -> Option<crate::selfupdate::ReadyUpdate> {
    crate::selfupdate::ready()
}

#[tauri::command]
pub async fn install_app_update(app: AppHandle, mgr: Mgr<'_>) -> R<()> {
    if !crate::selfupdate::install_and_exit(&app, &mgr, true)
        .await
        .map_err(anyhow_err)?
    {
        return Err("no update has been downloaded".into());
    }
    Ok(())
}
