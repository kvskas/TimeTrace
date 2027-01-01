import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import { toDateInputValue } from "./utils/time";
import type {
  AppInfo,
  AppSettings,
  BackupFileInfo,
  BackupSettings,
  BuiltinPluginTemplate,
  Category,
  ConflictMode,
  DeleteRangePreview,
  DeviceInfo,
  ExeInspectResult,
  HomeStats,
  LanSyncStatus,
  ManualSegmentPreview,
  ManualSegmentResult,
  MediaCleanupPreview,
  MediaCleanupResult,
  MediaRetentionSettings,
  MigrateMode,
  NowPlayingInfo,
  PatinaImportPreview,
  PatinaImportResult,
  PluginAudioSegment,
  PluginBundle,
  PluginInfo,
  PluginMediaPlay,
  PluginSegment,
  ReassignResult,
  RestoreBackupResult,
  SyncImportResult,
  TargetDirCheck,
  TimelineSegment,
  TrackingStatus,
} from "./types";

export const api = {
  // Home & Timeline
  getHomeStats: (startTs: number, endTs: number, deviceId?: string | null) =>
    invoke<HomeStats>("get_home_stats", {
      startTs,
      endTs,
      deviceId: deviceId && deviceId !== "all" ? deviceId : null,
    }),

  getTimelineSegments: (
    dayStartTs: number,
    dayEndTs: number,
    deviceId?: string | null
  ) =>
    invoke<TimelineSegment[]>("get_timeline_segments", {
      dayStartTs,
      dayEndTs,
      deviceId: deviceId && deviceId !== "all" ? deviceId : null,
    }),

  // Categories
  listCategories: (deviceId?: string | null) =>
    invoke<Category[]>("list_categories", { deviceId: deviceId ?? null }),

  createCategory: (name: string, color: string, platform?: string | null) =>
    invoke<Category>("create_category", { name, color, platform: platform ?? null }),

  updateCategory: (id: number, name: string, color: string) =>
    invoke<void>("update_category", { id, name, color }),

  deleteCategory: (id: number) => invoke<void>("delete_category", { id }),

  // Apps
  listApps: (includeIgnored = true, deviceId?: string | null) =>
    invoke<AppInfo[]>("list_apps", { includeIgnored, deviceId: deviceId ?? null }),

  assignAppCategory: (appIds: number[], categoryId: number) =>
    invoke<void>("assign_app_category", { appIds, categoryId }),

  setAppAlias: (appId: number, alias: string | null) =>
    invoke<void>("set_app_alias", { appId, alias }),

  setAppIgnored: (appId: number, ignored: boolean) =>
    invoke<void>("set_app_ignored", { appId, ignored }),

  addIgnoredAppByKey: (exeOrKey: string) =>
    invoke<number>("add_ignored_app_by_key", { exeOrKey }),

  // Tracking Control
  getTrackingStatus: () => invoke<TrackingStatus>("get_tracking_status"),

  setTrackingPaused: (paused: boolean, autoResumeMinutes?: number | null) =>
    invoke<TrackingStatus>("set_tracking_paused", {
      paused,
      autoResumeMinutes: autoResumeMinutes ?? null,
    }),

  onTrackingStatusChanged: (handler: (paused: boolean) => void): Promise<UnlistenFn> =>
    listen<boolean>("tracking-status-changed", (event) => handler(event.payload)),

  // Settings
  getSettings: () => invoke<AppSettings>("get_settings"),

  updateIdleThreshold: (minutes: number) =>
    invoke<AppSettings>("update_idle_threshold", { minutes }),

  updateTheme: (theme: "system" | "light" | "dark") =>
    invoke<AppSettings>("update_theme", { theme }),

  setTrayVisible: (visible: boolean) =>
    invoke<AppSettings>("set_tray_visible", { visible }),

  setAutostart: (enabled: boolean) =>
    invoke<AppSettings>("set_autostart", { enabled }),

  // Delete Range
  previewDeleteRange: (
    startTs: number,
    endTs: number,
    appIds?: number[] | null,
    deviceId?: string | null
  ) =>
    invoke<DeleteRangePreview>("preview_delete_range", {
      startTs,
      endTs,
      appIds: appIds && appIds.length > 0 ? appIds : null,
      deviceId: deviceId && deviceId !== "all" ? deviceId : null,
    }),

  executeDeleteRange: (
    startTs: number,
    endTs: number,
    appIds?: number[] | null,
    deviceId?: string | null
  ) =>
    invoke<DeleteRangePreview>("execute_delete_range", {
      startTs,
      endTs,
      appIds: appIds && appIds.length > 0 ? appIds : null,
      deviceId: deviceId && deviceId !== "all" ? deviceId : null,
    }),

  // Reassign Segments
  reassignSegment: (segmentId: number, targetAppId: number) =>
    invoke<ReassignResult>("reassign_segment", { segmentId, targetAppId }),

  reassignRange: (
    startTs: number,
    endTs: number,
    targetAppId: number,
    sourceAppIds?: number[] | null,
    deviceId?: string | null
  ) =>
    invoke<ReassignResult>("reassign_range", {
      startTs,
      endTs,
      targetAppId,
      sourceAppIds: sourceAppIds && sourceAppIds.length > 0 ? sourceAppIds : null,
      deviceId: deviceId && deviceId !== "all" ? deviceId : null,
    }),

  // Manual Segments & Custom Apps
  pickExeFile: async (): Promise<string | null> => {
    const selected = await open({
      directory: false,
      multiple: false,
      title: "选择本地应用程序 (.exe)",
      filters: [{ name: "可执行文件", extensions: ["exe"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  inspectExeFile: (exePath: string) =>
    invoke<ExeInspectResult>("inspect_exe_file", { exePath }),

  createCustomApp: (params: {
    name: string;
    categoryId: number;
    exePath?: string | null;
    exeName?: string | null;
    iconBase64?: string | null;
  }) =>
    invoke<AppInfo>("create_custom_app", {
      name: params.name,
      categoryId: params.categoryId,
      exePath: params.exePath ?? null,
      exeName: params.exeName ?? null,
      iconBase64: params.iconBase64 ?? null,
    }),

  previewManualSegment: (
    startTs: number,
    endTs: number,
    excludeSegmentId?: number | null
  ) =>
    invoke<ManualSegmentPreview>("preview_manual_segment", {
      startTs,
      endTs,
      excludeSegmentId: excludeSegmentId ?? null,
    }),

  addManualSegment: (params: {
    appId: number;
    startTs: number;
    endTs: number;
    note?: string | null;
    conflictMode: ConflictMode;
  }) =>
    invoke<ManualSegmentResult>("add_manual_segment", {
      appId: params.appId,
      startTs: params.startTs,
      endTs: params.endTs,
      note: params.note ?? null,
      conflictMode: params.conflictMode,
    }),

  updateManualSegment: (params: {
    segmentId: number;
    appId: number;
    startTs: number;
    endTs: number;
    note?: string | null;
    conflictMode: ConflictMode;
  }) =>
    invoke<ManualSegmentResult>("update_manual_segment", {
      segmentId: params.segmentId,
      appId: params.appId,
      startTs: params.startTs,
      endTs: params.endTs,
      note: params.note ?? null,
      conflictMode: params.conflictMode,
    }),

  updateSegmentNote: (segmentId: number, note: string | null) =>
    invoke<void>("update_segment_note", { segmentId, note }),

  deleteSingleSegment: (segmentId: number) =>
    invoke<number>("delete_single_segment", { segmentId }),

  // Data Dir & Export
  openDataDir: () => invoke<void>("open_data_dir"),

  checkTargetDataDir: (targetDir: string) =>
    invoke<TargetDirCheck>("check_target_data_dir", { targetDir }),

  migrateDataDir: (targetDir: string, mode: MigrateMode) =>
    invoke<string>("migrate_data_dir", { targetDir, mode }),

  exportSqliteBackup: (destPath: string) =>
    invoke<void>("export_sqlite_backup", { destPath }),

  // Automated Backups & Snapshots
  getBackupSettings: () => invoke<BackupSettings>("get_backup_settings"),

  updateBackupSettings: (params: {
    autoBackupEnabled: boolean;
    intervalDays: number;
    retentionDays: number;
    preUpgradeBackupEnabled: boolean;
  }) =>
    invoke<BackupSettings>("update_backup_settings", {
      autoBackupEnabled: params.autoBackupEnabled,
      intervalDays: params.intervalDays,
      retentionDays: params.retentionDays,
      preUpgradeBackupEnabled: params.preUpgradeBackupEnabled,
    }),

  listBackups: () => invoke<BackupFileInfo[]>("list_backups"),

  createBackupNow: () => invoke<BackupFileInfo>("create_backup_now"),

  deleteBackup: (fileName: string) =>
    invoke<void>("delete_backup", { fileName }),

  restoreBackup: (fileName: string) =>
    invoke<RestoreBackupResult>("restore_backup", { fileName }),

  openBackupsDir: () => invoke<void>("open_backups_dir"),

  exportCsv: (destPath: string, startTs?: number | null, endTs?: number | null) =>
    invoke<number>("export_csv", {
      destPath,
      startTs: startTs ?? null,
      endTs: endTs ?? null,
    }),

  // Dialog helpers
  pickDirectory: async (title = "选择数据存储目录"): Promise<string | null> => {
    const selected = await open({ directory: true, multiple: false, title });
    return typeof selected === "string" ? selected : null;
  },

  pickSaveSqlite: async (): Promise<string | null> => {
    const today = toDateInputValue(new Date());
    return save({
      title: "导出 SQLite 数据库备份",
      defaultPath: `timetrace-backup-${today}.db`,
      filters: [{ name: "SQLite 数据库", extensions: ["db", "sqlite"] }],
    });
  },

  pickSaveCsv: async (): Promise<string | null> => {
    const today = toDateInputValue(new Date());
    return save({
      title: "导出 CSV 使用记录",
      defaultPath: `timetrace-export-${today}.csv`,
      filters: [{ name: "CSV 表格", extensions: ["csv"] }],
    });
  },

  pickPatinaSqlite: async (): Promise<string | null> => {
    const selected = await open({
      directory: false,
      multiple: false,
      title: "选择 Patina 导出的 SQLite 文件",
      filters: [{ name: "Patina SQLite 数据库", extensions: ["sqlite", "db", "sqlite3"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  previewPatinaImport: (
    sourcePath: string,
    importCategories: boolean,
    skipOverlapping: boolean
  ) =>
    invoke<PatinaImportPreview>("preview_patina_import", {
      sourcePath,
      importCategories,
      skipOverlapping,
    }),

  executePatinaImport: (
    sourcePath: string,
    importCategories: boolean,
    skipOverlapping: boolean
  ) =>
    invoke<PatinaImportResult>("execute_patina_import", {
      sourcePath,
      importCategories,
      skipOverlapping,
    }),

  // Plugins
  listPlugins: () => invoke<PluginInfo[]>("list_plugins"),

  listBuiltinPluginTemplates: () =>
    invoke<BuiltinPluginTemplate[]>("list_builtin_plugin_templates"),

  installBuiltinPluginTemplate: (templateId: string, overwrite: boolean) =>
    invoke<PluginInfo>("install_builtin_plugin_template", {
      templateId,
      overwrite,
    }),

  setPluginEnabled: (pluginId: string, enabled: boolean) =>
    invoke<string[]>("set_plugin_enabled", { pluginId, enabled }),

  loadPluginBundle: (pluginId: string) =>
    invoke<PluginBundle>("load_plugin_bundle", { pluginId }),

  getPluginStorage: (pluginId: string) =>
    invoke<unknown>("get_plugin_storage", { pluginId }),

  setPluginStorage: (pluginId: string, data: unknown) =>
    invoke<void>("set_plugin_storage", { pluginId, data }),

  queryPluginSegments: (params: {
    startTs?: number | null;
    endTs?: number | null;
    appIds?: number[] | null;
    deviceId?: string | null;
  }) =>
    invoke<PluginSegment[]>("query_plugin_segments", {
      startTs: params.startTs ?? null,
      endTs: params.endTs ?? null,
      appIds: params.appIds && params.appIds.length > 0 ? params.appIds : null,
      deviceId: params.deviceId && params.deviceId !== "all" ? params.deviceId : null,
    }),

  queryPluginAudioSegments: (params: {
    startTs?: number | null;
    endTs?: number | null;
    appIds?: number[] | null;
    deviceId?: string | null;
  }) =>
    invoke<PluginAudioSegment[]>("query_plugin_audio_segments", {
      startTs: params.startTs ?? null,
      endTs: params.endTs ?? null,
      appIds: params.appIds && params.appIds.length > 0 ? params.appIds : null,
      deviceId: params.deviceId && params.deviceId !== "all" ? params.deviceId : null,
    }),

  getPluginNowPlaying: (deviceId?: string | null) =>
    invoke<NowPlayingInfo | null>("get_plugin_now_playing", { deviceId: deviceId ?? null }),

  queryPluginMediaPlays: (params: {
    startTs?: number | null;
    endTs?: number | null;
    appIds?: number[] | null;
    deviceId?: string | null;
  }) =>
    invoke<PluginMediaPlay[]>("query_plugin_media_plays", {
      startTs: params.startTs ?? null,
      endTs: params.endTs ?? null,
      appIds: params.appIds && params.appIds.length > 0 ? params.appIds : null,
      deviceId: params.deviceId && params.deviceId !== "all" ? params.deviceId : null,
    }),

  getPluginMediaCovers: (hashes: string[]) =>
    invoke<Record<string, string>>("get_plugin_media_covers", { hashes }),

  getPluginMediaTrackedApps: () =>
    invoke<string[]>("get_plugin_media_tracked_apps"),

  setPluginMediaTrackedApps: (appKeys: string[]) =>
    invoke<string[]>("set_plugin_media_tracked_apps", { appKeys }),

  getPluginMediaRetentionSettings: () =>
    invoke<MediaRetentionSettings>("get_plugin_media_retention_settings"),

  setPluginMediaRetentionSettings: (enabled: boolean, retentionDays: number) =>
    invoke<MediaRetentionSettings>("set_plugin_media_retention_settings", {
      enabled,
      retentionDays,
    }),

  previewPluginMediaCleanup: (retentionDays?: number | null) =>
    invoke<MediaCleanupPreview>("preview_plugin_media_cleanup", {
      retentionDays: retentionDays ?? null,
    }),

  runPluginMediaCleanup: (retentionDays?: number | null) =>
    invoke<MediaCleanupResult>("run_plugin_media_cleanup", {
      retentionDays: retentionDays ?? null,
    }),

  openPluginsDir: () => invoke<void>("open_plugins_dir"),

  // Multi-Device & LAN/Offline Sync
  listDevices: () => invoke<DeviceInfo[]>("list_devices"),

  renameDevice: (deviceId: string, name: string) =>
    invoke<void>("rename_device", { deviceId, name }),

  deleteDeviceData: (deviceId: string) =>
    invoke<void>("delete_device_data", { deviceId }),

  getLanSyncStatus: () => invoke<LanSyncStatus>("get_lan_sync_status"),

  startLanSyncServer: (port?: number | null, selectedIp?: string | null) =>
    invoke<LanSyncStatus>("start_lan_sync_server", {
      port: port ?? null,
      selectedIp: selectedIp ?? null,
    }),

  stopLanSyncServer: () => invoke<LanSyncStatus>("stop_lan_sync_server"),

  setLanSyncAutoStart: (enabled: boolean) =>
    invoke<LanSyncStatus>("set_lan_sync_auto_start", { enabled }),

  resetSyncToken: () => invoke<LanSyncStatus>("reset_sync_token"),

  pickOfflineSyncFile: async (): Promise<string | null> => {
    const selected = await open({
      directory: false,
      multiple: false,
      title: "选择 Android 离线同步包 (.ttsync / .json)",
      filters: [{ name: "TimeTrace 同步包", extensions: ["ttsync", "json"] }],
    });
    return typeof selected === "string" ? selected : null;
  },

  importOfflineSyncFile: (filePath: string) =>
    invoke<SyncImportResult>("import_offline_sync_file", { filePath }),

  onDeviceSyncCompleted: (
    handler: (result: SyncImportResult) => void
  ): Promise<UnlistenFn> =>
    listen<SyncImportResult>("device-sync-completed", (event) =>
      handler(event.payload)
    ),

  onNowPlayingUpdated: (
    handler: (info: NowPlayingInfo | null) => void
  ): Promise<UnlistenFn> =>
    listen<NowPlayingInfo | null>("now-playing-updated", (event) =>
      handler(event.payload)
    ),

  quitApp: () => invoke<void>("quit_app"),
};
