import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import type {
  AppInfo,
  AppSettings,
  Category,
  DeleteRangePreview,
  HomeStats,
  MigrateMode,
  PatinaImportPreview,
  PatinaImportResult,
  ReassignResult,
  TargetDirCheck,
  TimelineSegment,
  TrackingStatus,
} from "./types";

export const api = {
  // Home & Timeline
  getHomeStats: (startTs: number, endTs: number) =>
    invoke<HomeStats>("get_home_stats", { startTs, endTs }),

  getTimelineSegments: (dayStartTs: number, dayEndTs: number) =>
    invoke<TimelineSegment[]>("get_timeline_segments", { dayStartTs, dayEndTs }),

  // Categories
  listCategories: () => invoke<Category[]>("list_categories"),

  createCategory: (name: string, color: string) =>
    invoke<Category>("create_category", { name, color }),

  updateCategory: (id: number, name: string, color: string) =>
    invoke<void>("update_category", { id, name, color }),

  deleteCategory: (id: number) => invoke<void>("delete_category", { id }),

  // Apps
  listApps: (includeIgnored = true) =>
    invoke<AppInfo[]>("list_apps", { includeIgnored }),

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
  previewDeleteRange: (startTs: number, endTs: number, appIds?: number[] | null) =>
    invoke<DeleteRangePreview>("preview_delete_range", {
      startTs,
      endTs,
      appIds: appIds && appIds.length > 0 ? appIds : null,
    }),

  executeDeleteRange: (startTs: number, endTs: number, appIds?: number[] | null) =>
    invoke<DeleteRangePreview>("execute_delete_range", {
      startTs,
      endTs,
      appIds: appIds && appIds.length > 0 ? appIds : null,
    }),

  // Reassign Segments
  reassignSegment: (segmentId: number, targetAppId: number) =>
    invoke<ReassignResult>("reassign_segment", { segmentId, targetAppId }),

  reassignRange: (
    startTs: number,
    endTs: number,
    targetAppId: number,
    sourceAppIds?: number[] | null
  ) =>
    invoke<ReassignResult>("reassign_range", {
      startTs,
      endTs,
      targetAppId,
      sourceAppIds: sourceAppIds && sourceAppIds.length > 0 ? sourceAppIds : null,
    }),

  // Data Dir & Export
  openDataDir: () => invoke<void>("open_data_dir"),

  checkTargetDataDir: (targetDir: string) =>
    invoke<TargetDirCheck>("check_target_data_dir", { targetDir }),

  migrateDataDir: (targetDir: string, mode: MigrateMode) =>
    invoke<string>("migrate_data_dir", { targetDir, mode }),

  exportSqliteBackup: (destPath: string) =>
    invoke<void>("export_sqlite_backup", { destPath }),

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
    const today = new Date().toISOString().slice(0, 10);
    return save({
      title: "导出 SQLite 数据库备份",
      defaultPath: `timetrace-backup-${today}.db`,
      filters: [{ name: "SQLite 数据库", extensions: ["db", "sqlite"] }],
    });
  },

  pickSaveCsv: async (): Promise<string | null> => {
    const today = new Date().toISOString().slice(0, 10);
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

  quitApp: () => invoke<void>("quit_app"),
};
