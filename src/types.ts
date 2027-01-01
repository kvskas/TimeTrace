export interface Category {
  id: number;
  name: string;
  color: string;
  isSystem: boolean;
  sortOrder: number;
  appCount: number;
  platform: string;
}

export interface AppInfo {
  id: number;
  appKey: string;
  exeName: string;
  displayName: string;
  customAlias: string | null;
  effectiveName: string;
  exePath: string | null;
  iconBase64: string | null;
  categoryId: number;
  categoryName: string;
  categoryColor: string;
  isIgnored: boolean;
  platform: string;
  firstSeenAt: number;
  lastSeenAt: number;
  totalSeconds: number;
}

export interface DeviceInfo {
  id: string;
  name: string;
  platform: string;
  model: string;
  lastSyncTs: number | null;
  createdAt: number;
  totalSeconds: number;
}

export interface DeviceDurationStat {
  deviceId: string;
  deviceName: string;
  platform: string;
  durationSeconds: number;
  percentage: number;
}

export interface CategoryStatItem {
  categoryId: number;
  name: string;
  color: string;
  durationSeconds: number;
  percentage: number;
  mergedCategoryIds?: number[];
}

export interface AppStatItem {
  appId: number;
  appKey: string;
  name: string;
  displayName: string;
  customAlias: string | null;
  exeName: string;
  iconBase64: string | null;
  categoryId: number;
  categoryName: string;
  categoryColor: string;
  durationSeconds: number;
  percentage: number;
}

export interface HomeStats {
  startTs: number;
  endTs: number;
  totalSeconds: number;
  byCategory: CategoryStatItem[];
  byApp: AppStatItem[];
  byDevice: DeviceDurationStat[];
}

export interface TimelineSegment {
  id: number;
  appId: number;
  appKey: string;
  appName: string;
  exeName: string;
  iconBase64: string | null;
  categoryId: number;
  categoryName: string;
  categoryColor: string;
  startTs: number;
  endTs: number;
  rawStartTs: number;
  rawEndTs: number;
  durationSeconds: number;
  isManual: boolean;
  note: string | null;
  deviceId: string;
  deviceName: string;
  platform: string;
}

export type ConflictMode = "fill_gaps" | "overwrite";

export interface ExeInspectResult {
  appKey: string;
  exeName: string;
  displayName: string;
  exePath: string;
  iconBase64: string | null;
  existingAppId: number | null;
  existingAppName: string | null;
  existingCategoryId: number | null;
}

export interface ManualSegmentPreview {
  requestedSeconds: number;
  overlappingSegments: number;
  overlappingSeconds: number;
  gapCount: number;
  fillableSeconds: number;
  deletedSegments: number;
  trimmedSegments: number;
  splitSegments: number;
}

export interface ManualSegmentResult {
  insertedSegments: number;
  insertedSeconds: number;
  deletedSegments: number;
  trimmedSegments: number;
  splitSegments: number;
}

export interface AppSettings {
  idleThresholdMinutes: number;
  showTrayIcon: boolean;
  theme: "system" | "light" | "dark";
  autostart: boolean;
  dataDir: string;
}

export interface TrackingStatus {
  isPaused: boolean;
  resumeAtTs: number | null;
  currentAppName: string | null;
  currentAppKey: string | null;
  isIdle: boolean;
  isLocked: boolean;
}

export interface DeleteRangePreview {
  affectedSegments: number;
  deletedSegments: number;
  trimmedSegments: number;
  splitSegments: number;
  totalRemovedSeconds: number;
}

export interface ReassignResult {
  affectedSegments: number;
  totalReassignedSeconds: number;
}

export interface TargetDirCheck {
  targetDir: string;
  isSameAsCurrent: boolean;
  hasExistingDb: boolean;
}

export type MigrateMode = "move" | "load_existing" | "overwrite";

export type NavPage =
  | "home"
  | "timeline"
  | "categories"
  | "plugins"
  | "settings"
  | `plugin:${string}`;

export interface DeleteRangePreset {
  startTs: number;
  endTs: number;
  appId?: number;
  deviceId?: string;
}

export interface PatinaImportPreview {
  sourcePath: string;
  totalRows: number;
  validSegments: number;
  skippedShortOrInvalid: number;
  overlappingOrDuplicate: number;
  importableSegments: number;
  anonymousRows: number;
  uniqueApps: number;
  newApps: number;
  newCategories: string[];
  totalDurationSeconds: number;
  minTs: number | null;
  maxTs: number | null;
}

export interface PatinaImportResult {
  importedSegments: number;
  skippedShortOrInvalid: number;
  skippedOverlappingOrDuplicate: number;
  createdApps: number;
  createdCategories: number;
  importedDurationSeconds: number;
}

export interface PluginInfo {
  id: string;
  name: string;
  version: string;
  description: string;
  author: string;
  icon: string;
  entry: string;
  permissions: string[];
  libs: string[];
  hasNetworkPermission: boolean;
  enabled: boolean;
  dirPath: string;
  loadError: string | null;
}

export interface PluginBundle {
  id: string;
  html: string;
  permissions: string[];
  libs: string[];
  hasNetworkPermission: boolean;
}

export interface BuiltinPluginTemplate {
  id: string;
  name: string;
  version: string;
  description: string;
  icon: string;
  installed: boolean;
}

export interface PluginSegment {
  id: number;
  appId: number;
  startTs: number;
  endTs: number;
  durationSeconds: number;
  isManual: boolean;
  deviceId: string;
}

export interface PluginAudioSegment {
  id: number;
  appId: number;
  startTs: number;
  endTs: number;
  durationSeconds: number;
  deviceId: string;
}

export interface PluginMediaPlay {
  id: number;
  appId: number | null;
  sourceAppId: string;
  title: string;
  artist: string;
  album: string;
  coverHash: string | null;
  startTs: number;
  endTs: number;
  durationSeconds: number;
  deviceId: string;
}

export interface NowPlayingInfo {
  appId: number | null;
  appKey: string | null;
  appName: string | null;
  sourceAppId: string;
  title: string;
  artist: string;
  album: string;
  isPlaying: boolean;
  coverHash: string | null;
  coverDataUrl: string | null;
  startedAtTs: number | null;
  deviceId?: string | null;
  deviceName?: string | null;
}

export interface MediaRetentionSettings {
  enabled: boolean;
  retentionDays: number;
}

export interface MediaCleanupPreview {
  eligiblePlays: number;
  orphanCovers: number;
  reclaimableBytes: number;
}

export interface MediaCleanupResult {
  deletedPlays: number;
  deletedCovers: number;
  reclaimedBytes: number;
}

export type BackupKind = "scheduled" | "pre_upgrade" | "manual" | "pre_restore";

export interface BackupSettings {
  autoBackupEnabled: boolean;
  intervalDays: number;
  retentionDays: number;
  preUpgradeBackupEnabled: boolean;
  lastAutoBackupTs: number | null;
  backupsDir: string;
}

export interface BackupFileInfo {
  fileName: string;
  filePath: string;
  kind: BackupKind;
  createdTs: number;
  sizeBytes: number;
  versionTag: string | null;
}

export interface RestoreBackupResult {
  restoredFileName: string;
  safetyBackupFileName: string;
}

export interface SyncImportResult {
  deviceId: string;
  deviceName: string;
  upsertedApps: number;
  insertedUsageSegments: number;
  skippedDuplicateUsageSegments: number;
  insertedMediaPlays: number;
  skippedDuplicateMediaPlays: number;
  insertedAudioSegments: number;
  savedCovers: number;
  syncedAtTs: number;
}

export interface LanSyncStatus {
  running: boolean;
  autoStart: boolean;
  port: number | null;
  lanIps: string[];
  selectedIp: string | null;
  token: string;
  pairingUri: string | null;
  lastSyncTs: number | null;
  lastSyncDeviceName: string | null;
}
