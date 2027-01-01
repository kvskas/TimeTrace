mod autostart;
pub mod bootstrap;
mod commands;
pub mod db;
pub mod media_covers;
pub mod models;
pub mod patina_import;
pub mod plugins;
pub mod sync_server;
pub mod tracker;

use commands::AppState;
use db::Database;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use sync_server::LanSyncController;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};
use tracker::TrackerController;

pub fn show_or_create_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        return;
    }

    let builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("TimeTrace")
        .inner_size(1160.0, 760.0)
        .min_inner_size(920.0, 620.0)
        .center()
        .resizable(true)
        .visible(true);

    if let Ok(window) = builder.build() {
        let _ = window.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = env_logger::try_init();
    let is_autostart = std::env::args().any(|a| a == "--autostart");
    let allow_exit = Arc::new(AtomicBool::new(false));
    let allow_exit_for_run = Arc::clone(&allow_exit);

    let data_dir = bootstrap::resolve_data_dir().expect("Failed to resolve TimeTrace data directory");
    let db = Arc::new(Database::open(data_dir).expect("Failed to initialize TimeTrace database"));
    let _ = plugins::sync_outdated_builtin_plugins(&db.data_dir());
    let _ = db.deduplicate_media_covers(None);
    let _ = db.maybe_run_scheduled_media_cleanup(chrono::Utc::now().timestamp(), None);
    let _ = db.maybe_run_scheduled_backup(chrono::Utc::now().timestamp());
    let initial_settings = db
        .get_settings(autostart::is_autostart_enabled())
        .unwrap_or(models::AppSettings {
            idle_threshold_minutes: 5,
            show_tray_icon: true,
            theme: "system".to_string(),
            autostart: false,
            data_dir: db.data_dir().to_string_lossy().to_string(),
        });

    let tracker = Arc::new(TrackerController::start(
        Arc::clone(&db),
        initial_settings.idle_threshold_minutes,
    ));
    let sync_server = Arc::new(LanSyncController::new(Arc::clone(&db)));
    if db.get_lan_sync_auto_start().unwrap_or(false) {
        if let Err(err) = sync_server.start(None, None) {
            log::warn!("Auto-start LAN sync server failed: {}", err);
        }
    }
    commands::sync_plugin_tracking_state(&db, &tracker);

    let tracker_for_exit = Arc::clone(&tracker);
    let sync_server_for_exit = Arc::clone(&sync_server);
    let show_tray_initial = initial_settings.show_tray_icon;

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_or_create_main_window(app);
        }))
        .manage(AppState {
            db: Arc::clone(&db),
            tracker: Arc::clone(&tracker),
            sync_server: Arc::clone(&sync_server),
            tray_pause_item: Mutex::new(None),
            allow_exit: Arc::clone(&allow_exit),
        })
        .setup(move |app| {
            let open_item = MenuItem::with_id(app, "open", "打开 TimeTrace", true, None::<&str>)?;
            let pause_item = MenuItem::with_id(app, "toggle_pause", "暂停记录", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;

            let menu = Menu::with_items(app, &[&open_item, &pause_item, &quit_item])?;

            if let Some(state) = app.try_state::<AppState>() {
                *state.tray_pause_item.lock() = Some(pause_item.clone());
            }

            let app_handle_for_cb = app.handle().clone();
            tracker.set_on_pause_changed(move |paused| {
                if let Some(state) = app_handle_for_cb.try_state::<AppState>() {
                    state.update_tray_pause_label(paused);
                }
                let _ = app_handle_for_cb.emit("tracking-status-changed", paused);
            });

            let app_handle_for_sync = app.handle().clone();
            sync_server.set_on_sync_completed(move |result| {
                let _ = app_handle_for_sync.emit("device-sync-completed", result);
            });

            let app_handle_for_np = app.handle().clone();
            sync_server.set_on_now_playing_updated(move |info| {
                let _ = app_handle_for_np.emit("now-playing-updated", info);
            });

            let mut tray_builder = TrayIconBuilder::with_id("main-tray")
                .menu(&menu)
                .tooltip("TimeTrace - 电脑使用时间记录")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => {
                        show_or_create_main_window(app);
                    }
                    "toggle_pause" => {
                        if let Some(state) = app.try_state::<AppState>() {
                            let paused = state.tracker.toggle_paused();
                            state.update_tray_pause_label(paused);
                            let _ = app.emit("tracking-status-changed", paused);
                        }
                    }
                    "quit" => {
                        if let Some(state) = app.try_state::<AppState>() {
                            state.allow_exit.store(true, Ordering::SeqCst);
                            state.sync_server.shutdown();
                            state.tracker.shutdown();
                        }
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_or_create_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }

            let tray = tray_builder.build(app)?;
            if !show_tray_initial {
                let _ = tray.set_visible(false);
            }

            // Launch main window unless started with --autostart
            if !is_autostart {
                show_or_create_main_window(app.handle());
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_home_stats,
            commands::get_timeline_segments,
            commands::list_categories,
            commands::create_category,
            commands::update_category,
            commands::delete_category,
            commands::list_apps,
            commands::assign_app_category,
            commands::set_app_alias,
            commands::set_app_ignored,
            commands::add_ignored_app_by_key,
            commands::get_tracking_status,
            commands::set_tracking_paused,
            commands::get_settings,
            commands::update_idle_threshold,
            commands::update_theme,
            commands::set_tray_visible,
            commands::set_autostart,
            commands::preview_delete_range,
            commands::execute_delete_range,
            commands::reassign_segment,
            commands::reassign_range,
            commands::inspect_exe_file,
            commands::create_custom_app,
            commands::preview_manual_segment,
            commands::add_manual_segment,
            commands::update_manual_segment,
            commands::update_segment_note,
            commands::delete_single_segment,
            commands::open_data_dir,
            commands::check_target_data_dir,
            commands::migrate_data_dir,
            commands::export_sqlite_backup,
            commands::export_csv,
            commands::get_backup_settings,
            commands::update_backup_settings,
            commands::list_backups,
            commands::create_backup_now,
            commands::delete_backup,
            commands::restore_backup,
            commands::open_backups_dir,
            commands::preview_patina_import,
            commands::execute_patina_import,
            commands::list_plugins,
            commands::list_builtin_plugin_templates,
            commands::install_builtin_plugin_template,
            commands::set_plugin_enabled,
            commands::load_plugin_bundle,
            commands::get_plugin_storage,
            commands::set_plugin_storage,
            commands::query_plugin_segments,
            commands::query_plugin_audio_segments,
            commands::get_plugin_now_playing,
            commands::query_plugin_media_plays,
            commands::get_plugin_media_covers,
            commands::get_plugin_media_tracked_apps,
            commands::set_plugin_media_tracked_apps,
            commands::get_plugin_media_retention_settings,
            commands::set_plugin_media_retention_settings,
            commands::preview_plugin_media_cleanup,
            commands::run_plugin_media_cleanup,
            commands::open_plugins_dir,
            commands::list_devices,
            commands::rename_device,
            commands::delete_device_data,
            commands::get_lan_sync_status,
            commands::start_lan_sync_server,
            commands::stop_lan_sync_server,
            commands::set_lan_sync_auto_start,
            commands::reset_sync_token,
            commands::import_offline_sync_file,
            commands::quit_app,
        ])
        .build(tauri::generate_context!())
        .expect("Error while building TimeTrace application");

    app.run(move |_app_handle, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            // Keep running in background when the main WebView window is closed/destroyed.
            if !allow_exit_for_run.load(Ordering::SeqCst) {
                api.prevent_exit();
            } else {
                sync_server_for_exit.shutdown();
                tracker_for_exit.shutdown();
            }
        }
    });
}
