use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub is_system: bool,
    pub sort_order: i64,
    pub app_count: i64,
    #[serde(default = "default_windows_platform")]
    pub platform: String,
}

fn default_windows_platform() -> String {
    "windows".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub id: i64,
    pub app_key: String,
    pub exe_name: String,
    pub display_name: String,
    pub custom_alias: Option<String>,
    pub effective_name: String,
    pub exe_path: Option<String>,
    pub icon_base64: Option<String>,
    pub category_id: i64,
    pub category_name: String,
    pub category_color: String,
    pub is_ignored: bool,
    pub platform: String,
    pub first_seen_at: i64,
    pub last_seen_at: i64,
    pub total_seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub model: String,
    pub last_sync_ts: Option<i64>,
    pub created_at: i64,
    pub total_seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceDurationStat {
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
    pub duration_seconds: i64,
    pub percentage: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryStat {
    pub category_id: i64,
    pub name: String,
    pub color: String,
    pub duration_seconds: i64,
    pub percentage: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStat {
    pub app_id: i64,
    pub app_key: String,
    pub name: String,
    pub display_name: String,
    pub custom_alias: Option<String>,
    pub exe_name: String,
    pub icon_base64: Option<String>,
    pub category_id: i64,
    pub category_name: String,
    pub category_color: String,
    pub duration_seconds: i64,
    pub percentage: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeStats {
    pub start_ts: i64,
    pub end_ts: i64,
    pub total_seconds: i64,
    pub by_category: Vec<CategoryStat>,
    pub by_app: Vec<AppStat>,
    pub by_device: Vec<DeviceDurationStat>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineSegment {
    pub id: i64,
    pub app_id: i64,
    pub app_key: String,
    pub app_name: String,
    pub exe_name: String,
    pub icon_base64: Option<String>,
    pub category_id: i64,
    pub category_name: String,
    pub category_color: String,
    pub start_ts: i64,
    pub end_ts: i64,
    pub raw_start_ts: i64,
    pub raw_end_ts: i64,
    pub duration_seconds: i64,
    pub is_manual: bool,
    pub note: Option<String>,
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictMode {
    FillGaps,
    Overwrite,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExeInspectResult {
    pub app_key: String,
    pub exe_name: String,
    pub display_name: String,
    pub exe_path: String,
    pub icon_base64: Option<String>,
    pub existing_app_id: Option<i64>,
    pub existing_app_name: Option<String>,
    pub existing_category_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualSegmentPreview {
    pub requested_seconds: i64,
    pub overlapping_segments: i64,
    pub overlapping_seconds: i64,
    pub gap_count: i64,
    pub fillable_seconds: i64,
    pub deleted_segments: i64,
    pub trimmed_segments: i64,
    pub split_segments: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualSegmentResult {
    pub inserted_segments: i64,
    pub inserted_seconds: i64,
    pub deleted_segments: i64,
    pub trimmed_segments: i64,
    pub split_segments: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub idle_threshold_minutes: u32,
    pub show_tray_icon: bool,
    pub theme: String,
    pub autostart: bool,
    pub data_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackingStatus {
    pub is_paused: bool,
    pub resume_at_ts: Option<i64>,
    pub current_app_name: Option<String>,
    pub current_app_key: Option<String>,
    pub is_idle: bool,
    pub is_locked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteRangePreview {
    pub affected_segments: i64,
    pub deleted_segments: i64,
    pub trimmed_segments: i64,
    pub split_segments: i64,
    pub total_removed_seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReassignResult {
    pub affected_segments: i64,
    pub total_reassigned_seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetDirCheck {
    pub target_dir: String,
    pub is_same_as_current: bool,
    pub has_existing_db: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrateMode {
    Move,
    LoadExisting,
    Overwrite,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PatinaImportPreview {
    pub source_path: String,
    pub total_rows: usize,
    pub valid_segments: usize,
    pub skipped_short_or_invalid: usize,
    pub overlapping_or_duplicate: usize,
    pub importable_segments: usize,
    pub anonymous_rows: usize,
    pub unique_apps: usize,
    pub new_apps: usize,
    pub new_categories: Vec<String>,
    pub total_duration_seconds: i64,
    pub min_ts: Option<i64>,
    pub max_ts: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PatinaImportResult {
    pub imported_segments: usize,
    pub skipped_short_or_invalid: usize,
    pub skipped_overlapping_or_duplicate: usize,
    pub created_apps: usize,
    pub created_categories: usize,
    pub imported_duration_seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub icon: String,
    pub entry: String,
    pub permissions: Vec<String>,
    pub libs: Vec<String>,
    pub has_network_permission: bool,
    pub enabled: bool,
    pub dir_path: String,
    pub load_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginBundle {
    pub id: String,
    pub html: String,
    pub permissions: Vec<String>,
    pub libs: Vec<String>,
    pub has_network_permission: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuiltinPluginTemplate {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub icon: String,
    pub installed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSegment {
    pub id: i64,
    pub app_id: i64,
    pub start_ts: i64,
    pub end_ts: i64,
    pub duration_seconds: i64,
    pub is_manual: bool,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginAudioSegment {
    pub id: i64,
    pub app_id: i64,
    pub start_ts: i64,
    pub end_ts: i64,
    pub duration_seconds: i64,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginMediaPlay {
    pub id: i64,
    pub app_id: Option<i64>,
    pub source_app_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover_hash: Option<String>,
    pub start_ts: i64,
    pub end_ts: i64,
    pub duration_seconds: i64,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlayingInfo {
    pub app_id: Option<i64>,
    pub app_key: Option<String>,
    pub app_name: Option<String>,
    pub source_app_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub is_playing: bool,
    pub cover_hash: Option<String>,
    pub cover_data_url: Option<String>,
    pub started_at_ts: Option<i64>,
    #[serde(default)]
    pub device_id: Option<String>,
    #[serde(default)]
    pub device_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaRetentionSettings {
    pub enabled: bool,
    pub retention_days: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaCleanupPreview {
    pub eligible_plays: usize,
    pub orphan_covers: usize,
    pub reclaimable_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaCleanupResult {
    pub deleted_plays: usize,
    pub deleted_covers: usize,
    pub reclaimed_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupKind {
    Scheduled,
    PreUpgrade,
    Manual,
    PreRestore,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSettings {
    pub auto_backup_enabled: bool,
    pub interval_days: u32,
    pub retention_days: u32,
    pub pre_upgrade_backup_enabled: bool,
    pub last_auto_backup_ts: Option<i64>,
    pub backups_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupFileInfo {
    pub file_name: String,
    pub file_path: String,
    pub kind: BackupKind,
    pub created_ts: i64,
    pub size_bytes: u64,
    pub version_tag: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreBackupResult {
    pub restored_file_name: String,
    pub safety_backup_file_name: String,
}

// ==================== Multi-Device Sync DTOs ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncDeviceMeta {
    pub id: String,
    pub name: String,
    pub platform: String,
    #[serde(default)]
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncAppItem {
    pub app_key: String,
    #[serde(default)]
    pub package_name: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub icon_base64: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncUsageSegmentItem {
    pub remote_uid: String,
    pub app_key: String,
    pub start_ts: i64,
    pub end_ts: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncMediaPlayItem {
    pub remote_uid: String,
    #[serde(default)]
    pub app_key: String,
    #[serde(default)]
    pub source_app_id: String,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub cover_hash: Option<String>,
    pub start_ts: i64,
    pub end_ts: i64,
    #[serde(default)]
    pub also_record_audio_segment: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPayload {
    pub protocol_version: u32,
    pub device: SyncDeviceMeta,
    #[serde(default)]
    pub apps: Vec<SyncAppItem>,
    #[serde(default)]
    pub usage_segments: Vec<SyncUsageSegmentItem>,
    #[serde(default)]
    pub media_plays: Vec<SyncMediaPlayItem>,
    #[serde(default)]
    pub covers: std::collections::HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncImportResult {
    pub device_id: String,
    pub device_name: String,
    pub upserted_apps: usize,
    pub inserted_usage_segments: usize,
    pub skipped_duplicate_usage_segments: usize,
    pub inserted_media_plays: usize,
    pub skipped_duplicate_media_plays: usize,
    pub inserted_audio_segments: usize,
    pub saved_covers: usize,
    pub synced_at_ts: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanSyncStatus {
    pub running: bool,
    pub auto_start: bool,
    pub port: Option<u16>,
    pub lan_ips: Vec<String>,
    pub selected_ip: Option<String>,
    pub token: String,
    pub pairing_uri: Option<String>,
    pub last_sync_ts: Option<i64>,
    pub last_sync_device_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteNowPlayingPush {
    pub device_id: String,
    #[serde(default)]
    pub device_name: String,
    pub package_name: String,
    #[serde(default)]
    pub app_name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    pub is_playing: bool,
    #[serde(default)]
    pub cover_hash: Option<String>,
    #[serde(default)]
    pub cover_base64: Option<String>,
    #[serde(default)]
    pub started_at_ts: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncCategoryItem {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub is_system: bool,
    pub sort_order: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncAppCategoryBinding {
    pub app_key: String,
    pub category_id: i64,
    pub category_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncCategoriesSnapshot {
    pub categories: Vec<SyncCategoryItem>,
    pub app_categories: Vec<SyncAppCategoryBinding>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncCreateCategoryItem {
    pub name: String,
    #[serde(default)]
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncCategoryAssignmentItem {
    pub app_key: String,
    pub category_name: String,
    #[serde(default)]
    pub category_color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncCategoryChangeRequest {
    #[serde(default)]
    pub create_categories: Vec<SyncCreateCategoryItem>,
    #[serde(default)]
    pub assignments: Vec<SyncCategoryAssignmentItem>,
}
