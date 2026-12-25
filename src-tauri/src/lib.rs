mod app_lock;
mod appearance;
mod archive;
mod asked_once;
mod askwin;
mod bridge;
mod browserjobs;
mod browsers;
mod captcha;
pub mod cli;
mod cli_server;
mod clicknload;
mod clipboard;
mod closing;
mod cloudscan;
mod commands;
mod crawl;
pub mod display;
mod dragout;
mod endings;
mod engine;
mod extras;
mod feeds;
mod flatpak;
#[cfg(any(test, feature = "fuzzing"))]
#[doc(hidden)]
pub mod fuzzing;
mod geoip;
mod home_guard;
#[cfg(test)]
mod hostile_tests;
mod http_helper;
mod http_protocol;
mod i18n;
mod ipfilter;
mod manager;
mod measure;
mod media;
mod memory;
mod memory_cache;
mod model;
mod msix;
pub mod nativehost;
mod net;
mod notice;
mod one_app;
mod own_exe;
mod page_guard;
mod pictures;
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
mod scan_inside;
#[cfg(target_os = "linux")]
mod screen;
mod search;
mod secret;
mod security;
mod selfupdate;
mod settings;
mod shred;
mod spinner;
mod starting;
#[cfg(target_os = "linux")]
mod stuck;
mod toolsig;
mod tor;
mod torrent;
mod torrent_i2p;
mod torrent_paths;
mod torrent_ssl;
#[cfg(test)]
mod torrent_web_tests;
mod tracker_server;
mod trackers;
mod tray;
#[cfg(target_os = "linux")]
mod tray_files;
mod turns;
mod unpack;
mod updates;
mod util;
mod virustotal;
mod wallpaper;
mod window_geometry;
mod window_work;

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager as _, RunEvent, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

use manager::{Manager, Pending};
use model::AddRequest;

pub fn show_main_window(app: &AppHandle) {
    if closing::active() {
        closing::reopen_with(Vec::new());
        return;
    }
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

pub fn main_window_shown() -> bool {
    WEBVIEW_ACTIVE.load(std::sync::atomic::Ordering::SeqCst)
}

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

#[cfg(unix)]
const OPEN_FILES: u64 = 65_536;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const MEMORY_POOLS: i32 = 4;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, MEMORY_POOLS);
    }
    starting::begin();
    closing::skip_farewells();
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,librqbit=warn,librqbit_dht=warn".into()),
        )
        .try_init();

    #[cfg(unix)]
    if let Err(e) = librqbit::allow_open_files(OPEN_FILES) {
        tracing::warn!("could not raise the limit of open files: {e:#}");
    }

    #[cfg(target_os = "linux")]
    {
        stuck::make_room();
        screen::wait();
    }

    let runtime = tauri::async_runtime::handle();
    let _tasks_from_this_thread = runtime.inner().enter();

    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder.on_web_content_process_terminate(page_guard::page_stopped);
    let app = builder
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            started_again(app, argv.into_iter().skip(1).collect());
        }))
        .plugin(page_guard::plugin())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .setup(|app| {
            #[cfg(target_os = "linux")]
            one_app::stay_alone(std::env::args().skip(1).collect());
            let handle = app.handle().clone();
            if let Ok(dir) = handle.path().resource_dir() {
                i18n::set_dir(dir.join("lang"));
            }
            let mgr = Manager::new(handle.clone())?;
            app.manage(mgr.clone());
            starting::mark("saved data");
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
                        let m = mgr.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = m.change_settings(move |s| s.launch_at_startup = on).await;
                        });
                    }
                }
            }
            tray::create(&handle, &settings.language)?;
            tray::start_animation(&handle);
            let refresh = handle.clone();
            std::thread::spawn(move || {
                browsers::refresh_copies(&refresh);
                selfupdate::clean_up(&refresh);
            });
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
            starting::mark("window");
            #[cfg(unix)]
            closing::close_when_told(&handle);
            bridge::restart(mgr.clone());
            remote::restart(mgr.clone());
            tracker_server::restart(mgr.clone());
            clicknload::start(mgr.clone());
            cli_server::start(mgr.clone());
            tauri::async_runtime::spawn(mgr.clone().background());
            handle_args(&handle, std::env::args().skip(1));

            {
                let mgr2 = mgr.clone();
                tauri::async_runtime::spawn(async move {
                    if (!cfg!(debug_assertions) || updates::test_mode())
                        && mgr2.settings().auto_update
                        && mgr2.settings().check_updates_on_startup
                    {
                        let _step = starting::Step::new(&mgr2.app, "updates");
                        selfupdate::mandatory_update(&mgr2.app, &mgr2).await;
                    }
                    selfupdate::startup_check_done();
                    loop {
                        tokio::time::sleep(std::time::Duration::from_secs(6 * 3600)).await;
                        if !mgr2.settings().check_updates_on_startup {
                            continue;
                        }
                        let choice = updates::Choice::from_settings(&mgr2.settings());
                        let info = updates::check_app(&mgr2.api_client(), &choice).await;
                        if info.has_update {
                            let _ = mgr2.app.emit("app://update", info);
                            if (!cfg!(debug_assertions) || updates::test_mode())
                                && mgr2.settings().auto_update
                            {
                                if let Err(e) =
                                    selfupdate::fetch_latest(&mgr2.app, &mgr2.api_client(), &choice)
                                        .await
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
                    match event {
                        WindowEvent::Focused(focused) => window_work::focus_changed(*focused),
                        _ => window_geometry::remember(window),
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
            commands::set_download_priority,
            commands::start_download_now,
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
            commands::save_settings_changes,
            commands::set_torrent_upload_limit,
            commands::torrent_force_start,
            commands::torrent_piece_order,
            commands::move_download,
            commands::rename_download,
            commands::torrent_rename_file,
            commands::torrent_file_priority,
            commands::torrent_sharing,
            commands::torrent_sources,
            commands::torrent_merge_trackers,
            commands::torrent_auto_manage,
            commands::torrent_certificate,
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
            commands::clear_traces,
            commands::web_picture,
            commands::starting_steps,
            commands::start_reached,
            commands::set_start_time,
            commands::app_lock_set,
            commands::app_lock_check,
            commands::app_lock_change,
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
            commands::cloud_scan_paths,
            commands::cloud_status,
            commands::cloud_report_wrong,
            commands::find_duplicate,
            commands::notice_list,
            commands::ask_request,
            commands::extract_download,
            commands::captcha_list,
            commands::cloud_history,
            commands::set_download_meta,
            commands::set_download_mirrors,
            commands::change_download_link,
            commands::wait_for_link,
            commands::open_link_window,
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
            commands::tracker_status,
            commands::i2p_status,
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
            commands::torrent_edit_tracker,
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
            commands::mandatory_update_later,
            commands::install_app_update,
            commands::quit_app,
            commands::display_info,
            commands::display_ready,
            commands::restart_app,
        ])
        .build(tauri::generate_context!())
        .unwrap_or_else(|error| starting::failed(error));
    starting::succeeded();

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
                    if mgr.settings().close_to_tray && !closing::active() {
                        api.prevent_exit();
                        return;
                    }
                }
            }
            if code != Some(tauri::RESTART_EXIT_CODE) && closing::hold_exit(app, code.unwrap_or(0))
            {
                api.prevent_exit();
            }
        }
        RunEvent::Exit => {
            window_geometry::save();
            cli_server::stop();
            if let Some(mgr) = app.try_state::<Arc<Manager>>() {
                let mgr = mgr.inner().clone();
                if !closing::saved() {
                    tauri::async_runtime::block_on(closing::within_limit(async move {
                        mgr.shutdown().await
                    }));
                }
                if (!cfg!(debug_assertions) || updates::test_mode()) && !display::will_relaunch() {
                    let installed =
                        closing::undisturbed(|| selfupdate::install_ready(false, false));
                    if let Err(e) = installed {
                        tracing::warn!("could not install the update: {e:#}");
                    }
                }
            }
            if !selfupdate::relaunches() {
                closing::make_room(app);
                display::relaunch_if_asked();
            }
            closing::skip_farewells();
        }
        _ => {}
    });
}

fn started_again(app: &tauri::AppHandle, args: Vec<String>) {
    if closing::active() {
        closing::reopen_with(args);
        return;
    }
    cli_server::show_again();
    show_main_window(app);
    handle_args(app, args);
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
