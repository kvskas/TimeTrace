use crate::autostart;
use crate::db::Database;
use crate::media_covers;
use crate::models::{
    AppInfo, AppSettings, BackupFileInfo, BackupSettings, BuiltinPluginTemplate, Category,
    ConflictMode, DeleteRangePreview, DeviceInfo, ExeInspectResult, HomeStats, LanSyncStatus,
    ManualSegmentPreview, ManualSegmentResult, MediaCleanupPreview, MediaCleanupResult,
    MediaRetentionSettings, MigrateMode, NowPlayingInfo, PatinaImportPreview, PatinaImportResult,
    PluginAudioSegment, PluginBundle, PluginInfo, PluginMediaPlay, PluginSegment, ReassignResult,
    RestoreBackupResult, SyncImportResult, TargetDirCheck, TimelineSegment, TrackingStatus,
};
use crate::plugins;
use crate::sync_server::LanSyncController;
use crate::tracker::{win32_app, TrackerController};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::menu::MenuItem;
use tauri::{AppHandle, Emitter, State, Wry};

pub struct AppState {
    pub db: Arc<Database>,
    pub tracker: Arc<TrackerController>,
    pub sync_server: Arc<LanSyncController>,
    pub tray_pause_item: Mutex<Option<MenuItem<Wry>>>,
    pub allow_exit: Arc<AtomicBool>,
}

impl AppState {
    pub fn update_tray_pause_label(&self, paused: bool) {
        if let Some(item) = self.tray_pause_item.lock().as_ref() {
            let label = if paused { "恢复记录" } else { "暂停记录" };
            let _ = item.set_text(label);
        }
    }
}

// ==================== Home & Timeline ====================

#[tauri::command]
pub fn get_home_stats(
    state: State<'_, AppState>,
    start_ts: i64,
    end_ts: i64,
    device_id: Option<String>,
) -> Result<HomeStats, String> {
    state.tracker.flush_now();
    state
        .db
        .get_home_stats_for_device(start_ts, end_ts, device_id.as_deref())
}

#[tauri::command]
pub fn get_timeline_segments(
    state: State<'_, AppState>,
    day_start_ts: i64,
    day_end_ts: i64,
    device_id: Option<String>,
) -> Result<Vec<TimelineSegment>, String> {
    state.tracker.flush_now();
    state
        .db
        .get_timeline_segments_for_device(day_start_ts, day_end_ts, device_id.as_deref())
}

// ==================== Categories ====================

#[tauri::command]
pub fn list_categories(
    state: State<'_, AppState>,
    device_id: Option<String>,
) -> Result<Vec<Category>, String> {
    state.db.list_categories_for_device(device_id.as_deref())
}

#[tauri::command]
pub fn create_category(
    state: State<'_, AppState>,
    name: String,
    color: String,
    platform: Option<String>,
) -> Result<Category, String> {
    state.db.create_category_for_platform(
        &name,
        &color,
        platform.as_deref().unwrap_or("windows"),
    )
}

#[tauri::command]
pub fn update_category(
    state: State<'_, AppState>,
    id: i64,
    name: String,
    color: String,
) -> Result<(), String> {
    state.db.update_category(id, &name, &color)
}

#[tauri::command]
pub fn delete_category(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    state.db.delete_category(id)
}

// ==================== Apps ====================

#[tauri::command]
pub fn list_apps(
    state: State<'_, AppState>,
    include_ignored: Option<bool>,
    device_id: Option<String>,
) -> Result<Vec<AppInfo>, String> {
    state.tracker.flush_now();
    state
        .db
        .list_apps_for_device(include_ignored.unwrap_or(true), device_id.as_deref())
}

#[tauri::command]
pub fn assign_app_category(
    state: State<'_, AppState>,
    app_ids: Vec<i64>,
    category_id: i64,
) -> Result<(), String> {
    state.db.assign_app_category(&app_ids, category_id)
}

#[tauri::command]
pub fn set_app_alias(
    state: State<'_, AppState>,
    app_id: i64,
    alias: Option<String>,
) -> Result<(), String> {
    let trimmed = alias.as_deref().map(str::trim).filter(|s| !s.is_empty());
    state.db.set_app_alias(app_id, trimmed)
}

#[tauri::command]
pub fn set_app_ignored(
    state: State<'_, AppState>,
    app_id: i64,
    ignored: bool,
) -> Result<(), String> {
    state.db.set_app_ignored(app_id, ignored)?;
    if ignored {
        state.tracker.flush_and_detach_active();
    }
    Ok(())
}

#[tauri::command]
pub fn add_ignored_app_by_key(
    state: State<'_, AppState>,
    exe_or_key: String,
) -> Result<i64, String> {
    let id = state.db.add_ignored_app_by_key(&exe_or_key)?;
    state.tracker.flush_and_detach_active();
    Ok(id)
}

// ==================== Tracking Control ====================

#[tauri::command]
pub fn get_tracking_status(state: State<'_, AppState>) -> TrackingStatus {
    state.tracker.status()
}

#[tauri::command]
pub fn set_tracking_paused(
    state: State<'_, AppState>,
    paused: bool,
    auto_resume_minutes: Option<u32>,
) -> TrackingStatus {
    state.tracker.set_paused(paused, auto_resume_minutes);
    state.update_tray_pause_label(paused);
    state.tracker.status()
}

// ==================== Settings ====================

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    let autostart_actual = autostart::is_autostart_enabled();
    state.db.get_settings(autostart_actual)
}

#[tauri::command]
pub fn update_idle_threshold(
    state: State<'_, AppState>,
    minutes: u32,
) -> Result<AppSettings, String> {
    let clamped = minutes.clamp(1, 60);
    state
        .db
        .set_setting("idle_threshold_minutes", &clamped.to_string())?;
    state.tracker.set_idle_threshold_minutes(clamped);
    let autostart_actual = autostart::is_autostart_enabled();
    state.db.get_settings(autostart_actual)
}

#[tauri::command]
pub fn update_theme(state: State<'_, AppState>, theme: String) -> Result<AppSettings, String> {
    let valid = match theme.as_str() {
        "light" | "dark" | "system" => theme,
        _ => "system".to_string(),
    };
    state.db.set_setting("theme", &valid)?;
    let autostart_actual = autostart::is_autostart_enabled();
    state.db.get_settings(autostart_actual)
}

#[tauri::command]
pub fn set_tray_visible(
    app: AppHandle,
    state: State<'_, AppState>,
    visible: bool,
) -> Result<AppSettings, String> {
    state
        .db
        .set_setting("show_tray_icon", if visible { "true" } else { "false" })?;
    if let Some(tray) = app.tray_by_id("main-tray") {
        let _ = tray.set_visible(visible);
    }
    let autostart_actual = autostart::is_autostart_enabled();
    state.db.get_settings(autostart_actual)
}

#[tauri::command]
pub fn set_autostart(state: State<'_, AppState>, enabled: bool) -> Result<AppSettings, String> {
    autostart::set_autostart_enabled(enabled)?;
    let autostart_actual = autostart::is_autostart_enabled();
    state.db.get_settings(autostart_actual)
}

// ==================== Delete Range ====================

#[tauri::command]
pub fn preview_delete_range(
    state: State<'_, AppState>,
    start_ts: i64,
    end_ts: i64,
    app_ids: Option<Vec<i64>>,
    device_id: Option<String>,
) -> Result<DeleteRangePreview, String> {
    state.tracker.flush_now();
    state.db.preview_delete_range_for_device(
        start_ts,
        end_ts,
        app_ids.as_deref(),
        device_id.as_deref(),
    )
}

#[tauri::command]
pub fn execute_delete_range(
    state: State<'_, AppState>,
    start_ts: i64,
    end_ts: i64,
    app_ids: Option<Vec<i64>>,
    device_id: Option<String>,
) -> Result<DeleteRangePreview, String> {
    state.tracker.flush_and_detach_active();
    let res = state.db.execute_delete_range_for_device(
        start_ts,
        end_ts,
        app_ids.as_deref(),
        device_id.as_deref(),
    )?;
    let _ = state.db.checkpoint();
    Ok(res)
}

// ==================== Reassign Segments ====================

#[tauri::command]
pub fn reassign_segment(
    state: State<'_, AppState>,
    segment_id: i64,
    target_app_id: i64,
) -> Result<ReassignResult, String> {
    state.tracker.flush_and_detach_active();
    let res = state.db.reassign_segment(segment_id, target_app_id)?;
    let _ = state.db.checkpoint();
    Ok(res)
}

#[tauri::command]
pub fn reassign_range(
    state: State<'_, AppState>,
    start_ts: i64,
    end_ts: i64,
    target_app_id: i64,
    source_app_ids: Option<Vec<i64>>,
    device_id: Option<String>,
) -> Result<ReassignResult, String> {
    state.tracker.flush_and_detach_active();
    let res = state.db.reassign_range_for_device(
        start_ts,
        end_ts,
        target_app_id,
        source_app_ids.as_deref(),
        device_id.as_deref(),
    )?;
    let _ = state.db.checkpoint();
    Ok(res)
}

// ==================== Manual Segments & Custom Apps ====================

#[tauri::command]
pub fn inspect_exe_file(
    state: State<'_, AppState>,
    exe_path: String,
) -> Result<ExeInspectResult, String> {
    let (app_key, exe_name, display_name, icon_base64) = win32_app::inspect_exe_path(&exe_path)?;
    let existing = state.db.find_app_summary_by_key(&app_key)?;
    Ok(ExeInspectResult {
        app_key,
        exe_name,
        display_name,
        exe_path,
        icon_base64,
        existing_app_id: existing.as_ref().map(|(id, _, _)| *id),
        existing_app_name: existing.as_ref().map(|(_, name, _)| name.clone()),
        existing_category_id: existing.as_ref().map(|(_, _, cat_id)| *cat_id),
    })
}

#[tauri::command]
pub fn create_custom_app(
    state: State<'_, AppState>,
    name: String,
    category_id: i64,
    exe_path: Option<String>,
    exe_name: Option<String>,
    icon_base64: Option<String>,
) -> Result<AppInfo, String> {
    state.db.create_custom_app(
        &name,
        category_id,
        exe_path.as_deref(),
        exe_name.as_deref(),
        icon_base64.as_deref(),
    )
}

#[tauri::command]
pub fn preview_manual_segment(
    state: State<'_, AppState>,
    start_ts: i64,
    end_ts: i64,
    exclude_segment_id: Option<i64>,
) -> Result<ManualSegmentPreview, String> {
    state.tracker.flush_now();
    state
        .db
        .preview_manual_segment(start_ts, end_ts, exclude_segment_id)
}

#[tauri::command]
pub fn add_manual_segment(
    state: State<'_, AppState>,
    app_id: i64,
    start_ts: i64,
    end_ts: i64,
    note: Option<String>,
    conflict_mode: ConflictMode,
) -> Result<ManualSegmentResult, String> {
    state.tracker.flush_and_detach_active();
    state
        .db
        .add_manual_segment(app_id, start_ts, end_ts, note.as_deref(), conflict_mode)
}

#[tauri::command]
pub fn update_manual_segment(
    state: State<'_, AppState>,
    segment_id: i64,
    app_id: i64,
    start_ts: i64,
    end_ts: i64,
    note: Option<String>,
    conflict_mode: ConflictMode,
) -> Result<ManualSegmentResult, String> {
    state.tracker.flush_and_detach_active();
    state.db.update_manual_segment(
        segment_id,
        app_id,
        start_ts,
        end_ts,
        note.as_deref(),
        conflict_mode,
    )
}

#[tauri::command]
pub fn update_segment_note(
    state: State<'_, AppState>,
    segment_id: i64,
    note: Option<String>,
) -> Result<(), String> {
    state.db.update_segment_note(segment_id, note.as_deref())
}

#[tauri::command]
pub fn delete_single_segment(state: State<'_, AppState>, segment_id: i64) -> Result<i64, String> {
    state.tracker.flush_and_detach_active();
    state.db.delete_single_segment(segment_id)
}

// ==================== Data Dir & Export ====================

#[tauri::command]
pub fn open_data_dir(state: State<'_, AppState>) -> Result<(), String> {
    let dir = state.db.data_dir();
    #[cfg(windows)]
    {
        Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("无法打开数据目录: {}", e))?;
    }
    Ok(())
}

#[tauri::command]
pub fn check_target_data_dir(
    state: State<'_, AppState>,
    target_dir: String,
) -> Result<TargetDirCheck, String> {
    state.db.check_target_data_dir(&PathBuf::from(target_dir))
}

#[tauri::command]
pub fn migrate_data_dir(
    app: AppHandle,
    state: State<'_, AppState>,
    target_dir: String,
    mode: MigrateMode,
) -> Result<String, String> {
    let prev_sync = state.sync_server.running_config();
    let is_load_existing = matches!(mode, MigrateMode::LoadExisting);
    state.sync_server.stop();
    state.sync_server.clear_remote_now_playing();
    state.tracker.begin_migration_pause();
    let res = state.db.migrate_data_dir(PathBuf::from(target_dir), mode);
    state.tracker.end_migration_pause();

    if res.is_ok() {
        // Reload idle threshold, tray visibility, and plugin tracking flags from newly loaded database
        if let Ok(settings) = state.db.get_settings(autostart::is_autostart_enabled()) {
            state
                .tracker
                .set_idle_threshold_minutes(settings.idle_threshold_minutes);
            if let Some(tray) = app.tray_by_id("main-tray") {
                let _ = tray.set_visible(settings.show_tray_icon);
            }
        }
        sync_plugin_tracking_state(&state.db, &state.tracker);

        let should_restart_sync = state.db.get_lan_sync_auto_start().unwrap_or(false)
            || (!is_load_existing && prev_sync.is_some());
        if should_restart_sync {
            let port = prev_sync.as_ref().map(|(p, _)| *p);
            let ip = prev_sync.as_ref().and_then(|(_, ip)| ip.clone());
            if let Err(err) = state.sync_server.start(port, ip) {
                log::warn!("Restart LAN sync server after migration failed: {}", err);
            }
        }
    } else if let Some((port, ip)) = prev_sync {
        let _ = state.sync_server.start(Some(port), ip);
    }
    res
}

#[tauri::command]
pub fn export_sqlite_backup(
    state: State<'_, AppState>,
    dest_path: String,
) -> Result<(), String> {
    state.tracker.flush_now();
    state.db.export_sqlite_backup(&PathBuf::from(dest_path))
}

#[tauri::command]
pub fn get_backup_settings(state: State<'_, AppState>) -> Result<BackupSettings, String> {
    state.db.get_backup_settings()
}

#[tauri::command]
pub fn update_backup_settings(
    state: State<'_, AppState>,
    auto_backup_enabled: bool,
    interval_days: u32,
    retention_days: u32,
    pre_upgrade_backup_enabled: bool,
) -> Result<BackupSettings, String> {
    state.db.update_backup_settings(
        auto_backup_enabled,
        interval_days,
        retention_days,
        pre_upgrade_backup_enabled,
    )
}

#[tauri::command]
pub fn list_backups(state: State<'_, AppState>) -> Result<Vec<BackupFileInfo>, String> {
    state.db.list_backups()
}

#[tauri::command]
pub fn create_backup_now(state: State<'_, AppState>) -> Result<BackupFileInfo, String> {
    state.tracker.flush_now();
    state.db.create_manual_backup(chrono::Utc::now().timestamp())
}

#[tauri::command]
pub fn delete_backup(state: State<'_, AppState>, file_name: String) -> Result<(), String> {
    state.db.delete_backup(&file_name)
}

#[tauri::command]
pub fn restore_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    file_name: String,
) -> Result<RestoreBackupResult, String> {
    let prev_sync = state.sync_server.running_config();
    state.sync_server.stop();
    state.sync_server.clear_remote_now_playing();
    state.tracker.begin_migration_pause();
    let res = state.db.restore_from_backup(&file_name);
    state.tracker.end_migration_pause();

    if res.is_ok() {
        if let Ok(settings) = state.db.get_settings(autostart::is_autostart_enabled()) {
            state
                .tracker
                .set_idle_threshold_minutes(settings.idle_threshold_minutes);
            if let Some(tray) = app.tray_by_id("main-tray") {
                let _ = tray.set_visible(settings.show_tray_icon);
            }
        }
        sync_plugin_tracking_state(&state.db, &state.tracker);

        if state.db.get_lan_sync_auto_start().unwrap_or(false) {
            let port = prev_sync.as_ref().map(|(p, _)| *p);
            let ip = prev_sync.as_ref().and_then(|(_, ip)| ip.clone());
            if let Err(err) = state.sync_server.start(port, ip) {
                log::warn!("Restart LAN sync server after backup restore failed: {}", err);
            }
        }
    } else if let Some((port, ip)) = prev_sync {
        let _ = state.sync_server.start(Some(port), ip);
    }
    res
}

#[tauri::command]
pub fn open_backups_dir(state: State<'_, AppState>) -> Result<(), String> {
    let dir = state.db.backups_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("无法创建备份目录: {}", e))?;
    #[cfg(windows)]
    {
        Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("无法打开备份目录: {}", e))?;
    }
    Ok(())
}

#[tauri::command]
pub fn export_csv(
    state: State<'_, AppState>,
    dest_path: String,
    start_ts: Option<i64>,
    end_ts: Option<i64>,
) -> Result<usize, String> {
    state.tracker.flush_now();
    state
        .db
        .export_csv(&PathBuf::from(dest_path), start_ts, end_ts)
}

#[tauri::command]
pub fn preview_patina_import(
    state: State<'_, AppState>,
    source_path: String,
    import_categories: bool,
    skip_overlapping: bool,
) -> Result<PatinaImportPreview, String> {
    state.tracker.flush_now();
    state.db.preview_patina_import(
        &PathBuf::from(source_path),
        import_categories,
        skip_overlapping,
    )
}

#[tauri::command]
pub fn execute_patina_import(
    state: State<'_, AppState>,
    source_path: String,
    import_categories: bool,
    skip_overlapping: bool,
) -> Result<PatinaImportResult, String> {
    state.tracker.flush_now();
    state.db.execute_patina_import(
        &PathBuf::from(source_path),
        import_categories,
        skip_overlapping,
    )
}

// ==================== Plugins ====================

pub fn sync_plugin_tracking_state(db: &Database, tracker: &TrackerController) {
    let enabled = db.get_enabled_plugins().unwrap_or_default();
    let (audio_enabled, media_enabled) =
        plugins::compute_enabled_plugin_capabilities(&db.data_dir(), &enabled);
    if let Ok(keys) = db.get_media_tracked_app_keys() {
        tracker.set_media_tracked_app_keys(keys);
    }
    tracker.set_plugin_tracking_flags(audio_enabled, media_enabled);
}

#[tauri::command]
pub fn list_plugins(state: State<'_, AppState>) -> Result<Vec<PluginInfo>, String> {
    let enabled = state.db.get_enabled_plugins()?;
    plugins::list_plugins(&state.db.data_dir(), &enabled)
}

#[tauri::command]
pub fn list_builtin_plugin_templates(state: State<'_, AppState>) -> Vec<BuiltinPluginTemplate> {
    plugins::list_builtin_templates(&state.db.data_dir())
}

#[tauri::command]
pub fn install_builtin_plugin_template(
    state: State<'_, AppState>,
    template_id: String,
    overwrite: bool,
) -> Result<PluginInfo, String> {
    let info = plugins::install_builtin_template(&state.db.data_dir(), &template_id, overwrite)?;
    let _ = state.db.set_plugin_enabled(&info.id, true)?;
    sync_plugin_tracking_state(&state.db, &state.tracker);
    Ok(info)
}

#[tauri::command]
pub fn set_plugin_enabled(
    state: State<'_, AppState>,
    plugin_id: String,
    enabled: bool,
) -> Result<Vec<String>, String> {
    plugins::validate_plugin_id(&plugin_id)?;
    let list = state.db.set_plugin_enabled(&plugin_id, enabled)?;
    sync_plugin_tracking_state(&state.db, &state.tracker);
    Ok(list)
}

#[tauri::command]
pub fn load_plugin_bundle(
    state: State<'_, AppState>,
    plugin_id: String,
) -> Result<PluginBundle, String> {
    let enabled = state.db.get_enabled_plugins()?;
    plugins::ensure_plugin_enabled_with_permission(
        &state.db.data_dir(),
        &enabled,
        &plugin_id,
        None,
    )?;
    plugins::load_plugin_bundle(&state.db.data_dir(), &plugin_id)
}

#[tauri::command]
pub fn get_plugin_storage(
    state: State<'_, AppState>,
    plugin_id: String,
) -> Result<serde_json::Value, String> {
    let enabled = state.db.get_enabled_plugins()?;
    plugins::ensure_plugin_enabled_with_permission(
        &state.db.data_dir(),
        &enabled,
        &plugin_id,
        Some("storage"),
    )?;
    plugins::get_plugin_storage(&state.db.data_dir(), &plugin_id)
}

#[tauri::command]
pub fn set_plugin_storage(
    state: State<'_, AppState>,
    plugin_id: String,
    data: serde_json::Value,
) -> Result<(), String> {
    let enabled = state.db.get_enabled_plugins()?;
    plugins::ensure_plugin_enabled_with_permission(
        &state.db.data_dir(),
        &enabled,
        &plugin_id,
        Some("storage"),
    )?;
    plugins::set_plugin_storage(&state.db.data_dir(), &plugin_id, &data)
}

#[tauri::command]
pub fn query_plugin_segments(
    state: State<'_, AppState>,
    start_ts: Option<i64>,
    end_ts: Option<i64>,
    app_ids: Option<Vec<i64>>,
    device_id: Option<String>,
) -> Result<Vec<PluginSegment>, String> {
    let enabled = state.db.get_enabled_plugins()?;
    plugins::ensure_any_enabled_plugin_has_permission(
        &state.db.data_dir(),
        &enabled,
        "segments:read",
    )?;
    state.tracker.flush_now();
    state.db.query_segments_for_device(
        start_ts,
        end_ts,
        app_ids.as_deref(),
        device_id.as_deref(),
    )
}

#[tauri::command]
pub fn query_plugin_audio_segments(
    state: State<'_, AppState>,
    start_ts: Option<i64>,
    end_ts: Option<i64>,
    app_ids: Option<Vec<i64>>,
    device_id: Option<String>,
) -> Result<Vec<PluginAudioSegment>, String> {
    let enabled = state.db.get_enabled_plugins()?;
    plugins::ensure_any_enabled_plugin_has_permission(
        &state.db.data_dir(),
        &enabled,
        "audio:read",
    )?;
    state.tracker.flush_now();
    state.db.query_audio_segments_for_device(
        start_ts,
        end_ts,
        app_ids.as_deref(),
        device_id.as_deref(),
    )
}

#[tauri::command]
pub fn get_plugin_now_playing(
    state: State<'_, AppState>,
    device_id: Option<String>,
) -> Result<Option<NowPlayingInfo>, String> {
    let enabled = state.db.get_enabled_plugins()?;
    plugins::ensure_any_enabled_plugin_has_permission(
        &state.db.data_dir(),
        &enabled,
        "media:read",
    )?;
    let filter = device_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");
    match filter {
        None => {
            if let Some(local) = state.tracker.now_playing() {
                Ok(Some(local))
            } else {
                Ok(state.sync_server.current_remote_now_playing(None))
            }
        }
        Some("local") => Ok(state.tracker.now_playing()),
        Some(remote_id) => Ok(state.sync_server.current_remote_now_playing(Some(remote_id))),
    }
}

#[tauri::command]
pub fn query_plugin_media_plays(
    state: State<'_, AppState>,
    start_ts: Option<i64>,
    end_ts: Option<i64>,
    app_ids: Option<Vec<i64>>,
    device_id: Option<String>,
) -> Result<Vec<PluginMediaPlay>, String> {
    let enabled = state.db.get_enabled_plugins()?;
    plugins::ensure_any_enabled_plugin_has_permission(
        &state.db.data_dir(),
        &enabled,
        "media:read",
    )?;
    state.tracker.flush_now();
    state.db.query_media_plays_for_device(
        start_ts,
        end_ts,
        app_ids.as_deref(),
        device_id.as_deref(),
    )
}

#[tauri::command]
pub fn get_plugin_media_covers(
    state: State<'_, AppState>,
    hashes: Vec<String>,
) -> Result<HashMap<String, String>, String> {
    let enabled = state.db.get_enabled_plugins()?;
    plugins::ensure_any_enabled_plugin_has_permission(
        &state.db.data_dir(),
        &enabled,
        "media:read",
    )?;
    Ok(media_covers::load_covers_as_data_urls(
        &state.db.data_dir(),
        &hashes,
    ))
}

#[tauri::command]
pub fn get_plugin_media_tracked_apps(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let enabled = state.db.get_enabled_plugins()?;
    plugins::ensure_any_enabled_plugin_has_permission(
        &state.db.data_dir(),
        &enabled,
        "media:read",
    )?;
    let mut keys: Vec<String> = state
        .db
        .get_media_tracked_app_keys()?
        .into_iter()
        .collect();
    keys.sort();
    Ok(keys)
}

#[tauri::command]
pub fn set_plugin_media_tracked_apps(
    state: State<'_, AppState>,
    app_keys: Vec<String>,
) -> Result<Vec<String>, String> {
    let enabled = state.db.get_enabled_plugins()?;
    plugins::ensure_any_enabled_plugin_has_permission(
        &state.db.data_dir(),
        &enabled,
        "media:write",
    )?;
    let saved = state.db.set_media_tracked_app_keys(&app_keys)?;
    state
        .tracker
        .set_media_tracked_app_keys(saved.iter().cloned().collect());
    Ok(saved)
}

#[tauri::command]
pub fn get_plugin_media_retention_settings(
    state: State<'_, AppState>,
) -> Result<MediaRetentionSettings, String> {
    let enabled = state.db.get_enabled_plugins()?;
    plugins::ensure_any_enabled_plugin_has_permission(
        &state.db.data_dir(),
        &enabled,
        "media:read",
    )?;
    state.db.get_media_retention_settings()
}

#[tauri::command]
pub fn set_plugin_media_retention_settings(
    state: State<'_, AppState>,
    enabled: bool,
    retention_days: u32,
) -> Result<MediaRetentionSettings, String> {
    let enabled_plugins = state.db.get_enabled_plugins()?;
    plugins::ensure_any_enabled_plugin_has_permission(
        &state.db.data_dir(),
        &enabled_plugins,
        "media:write",
    )?;
    state
        .db
        .set_media_retention_settings(enabled, retention_days)
}

#[tauri::command]
pub fn preview_plugin_media_cleanup(
    state: State<'_, AppState>,
    retention_days: Option<u32>,
) -> Result<MediaCleanupPreview, String> {
    let enabled = state.db.get_enabled_plugins()?;
    plugins::ensure_any_enabled_plugin_has_permission(
        &state.db.data_dir(),
        &enabled,
        "media:read",
    )?;
    state.tracker.flush_now();
    let days = match retention_days {
        Some(d) => d,
        None => state.db.get_media_retention_settings()?.retention_days,
    };
    let mut protected = Vec::new();
    if let Some(c) = state.tracker.active_cover_hash() {
        protected.push(c);
    }
    if let Some(c) = state.sync_server.active_cover_hash() {
        protected.push(c);
    }
    state.db.preview_media_cleanup_with_protected(
        chrono::Utc::now().timestamp(),
        days,
        &protected,
    )
}

#[tauri::command]
pub fn run_plugin_media_cleanup(
    state: State<'_, AppState>,
    retention_days: Option<u32>,
) -> Result<MediaCleanupResult, String> {
    let enabled = state.db.get_enabled_plugins()?;
    plugins::ensure_any_enabled_plugin_has_permission(
        &state.db.data_dir(),
        &enabled,
        "media:write",
    )?;
    state.tracker.flush_now();
    let days = match retention_days {
        Some(d) => d,
        None => state.db.get_media_retention_settings()?.retention_days,
    };
    let mut protected = Vec::new();
    if let Some(c) = state.tracker.active_cover_hash() {
        protected.push(c);
    }
    if let Some(c) = state.sync_server.active_cover_hash() {
        protected.push(c);
    }
    state.db.execute_media_cleanup_with_protected(
        chrono::Utc::now().timestamp(),
        days,
        &protected,
    )
}

#[tauri::command]
pub fn open_plugins_dir(state: State<'_, AppState>) -> Result<(), String> {
    let dir = plugins::plugins_dir(&state.db.data_dir());
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("无法创建 plugins 目录: {}", e))?;
    #[cfg(windows)]
    {
        Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("无法打开 plugins 目录: {}", e))?;
    }
    Ok(())
}

// ==================== Multi-Device & Sync ====================

#[tauri::command]
pub fn list_devices(state: State<'_, AppState>) -> Result<Vec<DeviceInfo>, String> {
    state.tracker.flush_now();
    state.db.list_devices()
}

#[tauri::command]
pub fn rename_device(
    state: State<'_, AppState>,
    device_id: String,
    name: String,
) -> Result<(), String> {
    state.db.rename_device(&device_id, &name)
}

#[tauri::command]
pub fn delete_device_data(state: State<'_, AppState>, device_id: String) -> Result<(), String> {
    state.tracker.flush_now();
    state.db.delete_device_data(&device_id)?;
    state.sync_server.clear_remote_now_playing_for_device(&device_id);
    Ok(())
}

#[tauri::command]
pub fn get_lan_sync_status(state: State<'_, AppState>) -> Result<LanSyncStatus, String> {
    state.sync_server.status()
}

#[tauri::command]
pub fn start_lan_sync_server(
    state: State<'_, AppState>,
    port: Option<u16>,
    selected_ip: Option<String>,
) -> Result<LanSyncStatus, String> {
    state.sync_server.start(port, selected_ip)
}

#[tauri::command]
pub fn stop_lan_sync_server(state: State<'_, AppState>) -> Result<LanSyncStatus, String> {
    state.sync_server.stop();
    state.sync_server.status()
}

#[tauri::command]
pub fn set_lan_sync_auto_start(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<LanSyncStatus, String> {
    state.db.set_lan_sync_auto_start(enabled)?;
    if enabled {
        let _ = state.sync_server.start(None, None)?;
    }
    state.sync_server.status()
}

#[tauri::command]
pub fn reset_sync_token(state: State<'_, AppState>) -> Result<LanSyncStatus, String> {
    state.db.reset_sync_token()?;
    state.sync_server.status()
}

#[tauri::command]
pub fn import_offline_sync_file(
    app: AppHandle,
    state: State<'_, AppState>,
    file_path: String,
) -> Result<SyncImportResult, String> {
    let path = PathBuf::from(&file_path);
    let result = state.db.import_offline_sync_file(&path)?;
    state.sync_server.record_sync_result(&result);
    let _ = app.emit("device-sync-completed", &result);
    Ok(result)
}

// ==================== App Lifecycle ====================

#[tauri::command]
pub fn quit_app(app: AppHandle, state: State<'_, AppState>) {
    state.allow_exit.store(true, Ordering::SeqCst);
    state.sync_server.shutdown();
    state.tracker.shutdown();
    app.exit(0);
}
