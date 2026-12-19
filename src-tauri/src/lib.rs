mod appearance;
mod archive;
mod askwin;
mod bridge;
mod browserjobs;
mod browsers;
mod captcha;
pub mod cli;
mod cli_server;
mod clicknload;
mod clipboard;
mod cloudscan;
mod commands;
mod crawl;
pub mod display;
mod dragout;
mod engine;
mod extras;
mod feeds;
mod flatpak;
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
mod http_helper;
mod http_protocol;
mod i18n;
mod ipfilter;
mod manager;
mod media;
mod memory_cache;
mod model;
mod msix;
pub mod nativehost;
mod net;
mod notice;
mod portable;
mod protection;
mod providers;
mod remote;
mod remote_archive;
mod resolver;
mod rss;
mod sandbox;
#[cfg(test)]
mod saved_data_tests;
mod search;
mod secret;
mod security;
mod selfupdate;
mod settings;
mod shred;
mod spinner;
mod toolsig;
mod tor;
mod torrent;
mod torrent_paths;
mod trackers;
mod tray;
mod unpack;
mod updates;
mod util;
mod virustotal;
mod wallpaper;
mod window_geometry;

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager as _, RunEvent, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

use manager::{Manager, Pending};
use model::AddRequest;

pub fn show_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        set_webview_active(app, true);
        let _ = w.unminimize();
        let _ = w.show();
        if window_geometry::take_maximize_on_show() {
            let _ = w.maximize();
        }
        let _ = w.set_focus();
        report_visibility(app, true);
        display::shown(app);
    }
}

pub fn report_visibility(app: &AppHandle, shown: bool) {
    let _ = app.emit("main-visibility", shown);
    set_webview_active(app, shown);
}

static WEBVIEW_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

fn set_webview_active(app: &AppHandle, active: bool) {
    if WEBVIEW_ACTIVE.swap(active, std::sync::atomic::Ordering::SeqCst) == active {
        return;
    }
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    #[cfg(windows)]
    let _ = window.with_webview(move |w| {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        };
        use windows_core::Interface;
        let controller = w.controller();
        unsafe {
            let _ = controller.SetIsVisible(active);
            if let Ok(core) = controller
                .CoreWebView2()
                .and_then(|c| c.cast::<ICoreWebView2_19>())
            {
                let _ = core.SetMemoryUsageTargetLevel(if active {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                });
            }
        }
    });
    #[cfg(not(windows))]
    let _ = window;
}

fn is_web_link(lower: &str) -> bool {
    ["http://", "https://"]
        .iter()
        .any(|p| lower.starts_with(p) && lower.len() > p.len())
}

fn handle_args(app: &AppHandle, args: impl IntoIterator<Item = String>) {
    let Some(mgr) = app.try_state::<Arc<Manager>>() else {
        return;
    };
    for arg in args {
        let lower = arg.to_ascii_lowercase();
        if lower == "--setup-extensions" {
            mgr.push_pending(Pending::SetupExtensions);
        } else if lower.starts_with("magnet:") {
            mgr.push_pending(Pending::Add {
                request: Box::new(AddRequest {
                    url: arg,
                    kind: Some("torrent".into()),
                    ..Default::default()
                }),
            });
        } else if lower.ends_with(".torrent") && std::path::Path::new(&arg).is_file() {
            mgr.push_pending(Pending::OpenTorrent { path: arg });
        } else if is_web_link(&lower) {
            mgr.push_pending(Pending::Add {
                request: Box::new(AddRequest {
                    url: arg,
                    ..Default::default()
                }),
            });
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,librqbit=warn,librqbit_dht=warn".into()),
        )
        .try_init();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            show_main_window(app);
            handle_args(app, argv.into_iter().skip(1));
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .setup(|app| {
            let handle = app.handle().clone();
            if let Ok(dir) = handle.path().resource_dir() {
                i18n::set_dir(dir.join("lang"));
            }
            let mgr = Manager::new(handle.clone())?;
            app.manage(mgr.clone());
            selfupdate::init(&mgr.paths.data);
            let settings = mgr.settings_copy();
            if portable::dir().is_none() {
                use tauri_plugin_autostart::ManagerExt;
                let enabled = if msix::packaged() {
                    Ok(msix::autostart_enabled().unwrap_or(settings.launch_at_startup))
                } else {
                    handle.autolaunch().is_enabled()
                };
                if let Ok(on) = enabled {
                    if on != settings.launch_at_startup {
                        let mut synced = settings.clone();
                        synced.launch_at_startup = on;
                        let m = mgr.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = m.save_settings(synced).await;
                        });
                    }
                }
            }
            tray::create(&handle, &settings.language)?;
            tray::start_animation(&handle);
            let refresh = handle.clone();
            std::thread::spawn(move || browsers::refresh_copies(&refresh));
            if let Some(dir) = portable::dir() {
                std::thread::spawn(move || portable::cleanup(&dir));
            }
            if let Some(w) = handle.get_webview_window("main") {
                appearance::apply_settings(&w, &settings);
                window_geometry::restore(&w, &mgr.paths.data);
            }

            let minimized = std::env::args().any(|a| a == "--minimized")
                || settings.start_minimized
                || msix::started_by_windows();
            if minimized {
                set_webview_active(&handle, false);
            } else {
                show_main_window(&handle);
            }
            bridge::restart(mgr.clone());
            remote::restart(mgr.clone());
            clicknload::start(mgr.clone());
            cli_server::start(mgr.clone());
            tauri::async_runtime::spawn(mgr.clone().background());
            handle_args(&handle, std::env::args().skip(1));

            {
                let mgr2 = mgr.clone();
                tauri::async_runtime::spawn(async move {
                    if (!cfg!(debug_assertions) || updates::test_mode())
                        && mgr2.settings().auto_update
                    {
                        selfupdate::mandatory_update(&mgr2.app, &mgr2.api_client).await;
                    }
                    selfupdate::startup_check_done();
                    loop {
                        tokio::time::sleep(std::time::Duration::from_secs(6 * 3600)).await;
                        let info = updates::check_app(&mgr2.api_client).await;
                        if info.has_update {
                            let _ = mgr2.app.emit("app://update", info);
                            if !cfg!(debug_assertions) && mgr2.settings().auto_update {
                                if let Err(e) =
                                    selfupdate::fetch_latest(&mgr2.app, &mgr2.api_client).await
                                {
                                    tracing::warn!("automatic update failed: {e:#}");
                                }
                            }
                        }
                    }
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    let mgr = window.state::<Arc<Manager>>();
                    window_geometry::save();
                    if mgr.settings().close_to_tray {
                        api.prevent_close();
                        let _ = window.hide();
                        report_visibility(window.app_handle(), false);
                    }
                }
                WindowEvent::Moved(_) => window_geometry::remember(window),
                WindowEvent::Resized(_) | WindowEvent::Focused(_) => {
                    if matches!(event, WindowEvent::Resized(_)) {
                        window_geometry::remember(window);
                    }
                    let shown = window.is_visible().unwrap_or(true)
                        && !window.is_minimized().unwrap_or(false);
                    report_visibility(window.app_handle(), shown);
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap,
            commands::get_downloads,
            commands::get_global_stats,
            commands::probe_url,
            commands::archive_list,
            commands::check_link,
            commands::scan_page,
            commands::rss_resolve,
            commands::reset_settings,
            commands::virustotal_open,
            commands::site_rule_test,
            commands::auto_backups,
            commands::auto_backup_now,
            commands::extract_with_password,
            commands::podcast_search,
            commands::discover_feeds,
            commands::media_probe,
            commands::torrent_inspect,
            commands::add_download,
            commands::pause_download,
            commands::resume_download,
            commands::remove_download,
            commands::remove_downloads,
            commands::shred_drive,
            commands::pause_all,
            commands::resume_all,
            commands::clear_finished,
            commands::set_threads,
            commands::set_speed_limit,
            commands::set_expected_hash,
            commands::open_file,
            commands::show_in_folder,
            commands::drag_out,
            commands::drag_out_supported,
            commands::open_path,
            commands::language_list,
            commands::language_strings,
            commands::language_reload,
            commands::language_folder,
            commands::open_url,
            commands::torrent_details,
            commands::torrent_set_files,
            commands::torrent_session_status,
            commands::start_torrent_engine,
            commands::fastest_trackers,
            commands::get_settings,
            commands::save_settings,
            commands::apply_category_language,
            commands::tools_status,
            commands::update_ytdlp,
            commands::install_deno,
            commands::install_ffmpeg,
            commands::check_updates,
            commands::check_app_update,
            commands::check_component,
            commands::disk_space,
            commands::reload_ip_filter,
            commands::ip_filter_status,
            commands::bridge_status,
            commands::take_pending,
            commands::approve_extension,
            commands::remove_extension,
            commands::remove_extension_everywhere,
            commands::clear_cookies,
            commands::find_sha256,
            commands::extension_dir,
            commands::browser_list,
            commands::setup_extension,
            commands::install_firefox_xpi,
            commands::appearance_support,
            commands::apply_appearance,
            commands::move_in_queue,
            commands::smartscreen_status,
            commands::torrent_recheck,
            commands::cloud_scan_download,
            commands::cloud_scan_report,
            commands::cloud_scan_all,
            commands::find_duplicate,
            commands::notice_list,
            commands::ask_request,
            commands::extract_download,
            commands::captcha_list,
            commands::cloud_history,
            commands::set_download_meta,
            commands::set_download_mirrors,
            commands::set_download_category,
            commands::download_history,
            commands::download_history_remove,
            commands::download_history_clear,
            commands::backup_export,
            commands::backup_import,
            commands::background_store,
            commands::background_data,
            commands::stop_all,
            commands::set_download_login,
            commands::tor_detect,
            commands::tor_check,
            commands::dns_presets,
            commands::dns_test,
            commands::proxy_test,
            commands::network_adapters,
            commands::qr_svg,
            commands::remote_status,
            commands::remote_new_password,
            commands::login_test,
            commands::virustotal_check,
            commands::cloud_history_clear,
            commands::quarantine_list,
            commands::quarantine_restore,
            commands::quarantine_delete,
            commands::captcha_open,
            commands::captcha_dismiss,
            commands::ask_started,
            commands::ask_progress,
            commands::ask_confirm,
            commands::open_confirm_window,
            commands::notice_dismiss,
            commands::notice_layout,
            commands::notice_show_download,
            commands::cloud_scan_stop,
            commands::reveal_downloaded_file,
            commands::cloud_scan_with_password,
            commands::torrent_export,
            commands::torrent_ask_again,
            commands::torrent_add_peers,
            commands::torrent_add_trackers,
            commands::create_torrent,
            commands::torrent_stream_url,
            commands::rss_feeds,
            commands::rss_refresh,
            commands::rss_download,
            commands::rss_mark,
            commands::playback_start,
            commands::playback_status,
            commands::playback_cancel,
            commands::playback_open,
            commands::playback_reveal,
            commands::tracker_access,
            commands::tracker_check,
            commands::tracker_torrent,
            commands::tracker_open,
            commands::search_sites,
            commands::torrent_search,
            commands::download_app_update,
            commands::app_update_ready,
            commands::mandatory_update_status,
            commands::retry_mandatory_update,
            commands::install_app_update,
            commands::quit_app,
            commands::display_info,
            commands::display_ready,
            commands::restart_app,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Multron Download Manager");

    app.run(|app, event| match event {
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => {
            let args = urls.into_iter().map(|u| {
                u.to_file_path()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|_| u.to_string())
            });
            handle_args(app, args);
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => show_main_window(app),
        RunEvent::ExitRequested { api, code, .. } => {
            if code.is_none() {
                if let Some(mgr) = app.try_state::<Arc<Manager>>() {
                    if mgr.settings().close_to_tray {
                        api.prevent_exit();
                    }
                }
            }
        }
        RunEvent::Exit => {
            window_geometry::save();
            cli_server::stop();
            if let Some(mgr) = app.try_state::<Arc<Manager>>() {
                let mgr = mgr.inner().clone();
                tauri::async_runtime::block_on(async move { mgr.shutdown().await });
                if !cfg!(debug_assertions) {
                    if let Err(e) = selfupdate::install_ready(false, false) {
                        tracing::warn!("could not install the update: {e:#}");
                    }
                }
            }
            display::relaunch_if_asked();
        }
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_web_links_on_the_command_line() {
        assert!(is_web_link("https://example.com/file.zip"));
        assert!(is_web_link("http://a"));
        assert!(!is_web_link("https://"));
        assert!(!is_web_link("magnet:?xt=urn:btih:abc"));
        assert!(!is_web_link(r"c:\files\a.torrent"));
        assert!(!is_web_link("--minimized"));
    }
}
