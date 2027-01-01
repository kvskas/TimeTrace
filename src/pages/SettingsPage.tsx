import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Database,
  Download,
  EyeOff,
  FolderOpen,
  FolderSync,
  History,
  Monitor,
  Moon,
  Pause,
  Play,
  Plus,
  Power,
  RefreshCw,
  RotateCcw,
  Save,
  ShieldCheck,
  Sun,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { api } from "../api";
import { AppIcon } from "../components/AppIcon";
import { MobileSyncSection } from "../components/MobileSyncSection";
import type {
  AppInfo,
  AppSettings,
  BackupFileInfo,
  BackupKind,
  BackupSettings,
  DeleteRangePreset,
  DeleteRangePreview,
  DeviceInfo,
  MigrateMode,
  PatinaImportPreview,
  PatinaImportResult,
  TargetDirCheck,
  TrackingStatus,
} from "../types";
import {
  formatClock,
  formatDateTime,
  formatDuration,
  getDayRange,
  isValidDateStr,
  parseDateTimeLocal,
  toDateInputValue,
  toDateTimeLocalValue,
} from "../utils/time";

interface SettingsPageProps {
  settings: AppSettings | null;
  status: TrackingStatus | null;
  onSettingsChange: (next: AppSettings) => void;
  onStatusChange: (next: TrackingStatus) => void;
  onDataReloaded: () => Promise<void>;
  deletePreset: DeleteRangePreset | null;
  onClearDeletePreset: () => void;
  onNotify: (msg: string, type?: "info" | "error") => void;
}

const BACKUP_KIND_META: Record<
  BackupKind,
  { label: string; badgeClass: string }
> = {
  scheduled: {
    label: "定时备份",
    badgeClass:
      "bg-indigo-50 text-indigo-700 border-indigo-200 dark:bg-indigo-950/50 dark:text-indigo-300 dark:border-indigo-800/70",
  },
  pre_upgrade: {
    label: "更新前备份",
    badgeClass:
      "bg-amber-50 text-amber-700 border-amber-200 dark:bg-amber-950/50 dark:text-amber-300 dark:border-amber-800/70",
  },
  manual: {
    label: "手动备份",
    badgeClass:
      "bg-emerald-50 text-emerald-700 border-emerald-200 dark:bg-emerald-950/50 dark:text-emerald-300 dark:border-emerald-800/70",
  },
  pre_restore: {
    label: "恢复前保护",
    badgeClass:
      "bg-sky-50 text-sky-700 border-sky-200 dark:bg-sky-950/50 dark:text-sky-300 dark:border-sky-800/70",
  },
};

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let unitIdx = 0;
  while (value >= 1024 && unitIdx < units.length - 1) {
    value /= 1024;
    unitIdx += 1;
  }
  return unitIdx === 0 ? `${Math.round(value)} B` : `${value.toFixed(1)} ${units[unitIdx]}`;
}

export function SettingsPage({
  settings,
  status,
  onSettingsChange,
  onStatusChange,
  onDataReloaded,
  deletePreset,
  onClearDeletePreset,
  onNotify,
}: SettingsPageProps) {
  const [idleInput, setIdleInput] = useState<number>(settings?.idleThresholdMinutes ?? 5);
  const [savingIdle, setSavingIdle] = useState(false);

  // Ignored apps
  const [apps, setApps] = useState<AppInfo[]>([]);
  const [loadingApps, setLoadingApps] = useState(false);
  const [manualIgnoreKey, setManualIgnoreKey] = useState("");
  const [selectedAppToIgnore, setSelectedAppToIgnore] = useState<string>("");

  // Physical delete range
  const deleteSectionRef = useRef<HTMLDivElement | null>(null);
  const defaultEnd = useMemo(() => Math.floor(Date.now() / 1000), []);
  const [delStartStr, setDelStartStr] = useState<string>(() =>
    toDateTimeLocalValue(defaultEnd - 3600)
  );
  const [delEndStr, setDelEndStr] = useState<string>(() => toDateTimeLocalValue(defaultEnd));
  const [delAppIds, setDelAppIds] = useState<number[]>([]);
  const [devices, setDevices] = useState<DeviceInfo[]>([]);
  const [delDeviceId, setDelDeviceId] = useState<string>("local");
  const [delPreview, setDelPreview] = useState<DeleteRangePreview | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [deleting, setDeleting] = useState(false);

  // Migration modal
  const [migrateCheck, setMigrateCheck] = useState<TargetDirCheck | null>(null);
  const [migrating, setMigrating] = useState(false);

  // CSV export range
  const todayStr = useMemo(() => toDateInputValue(new Date()), []);
  const [csvAllTime, setCsvAllTime] = useState(true);
  const [csvStartDate, setCsvStartDate] = useState(todayStr);
  const [csvEndDate, setCsvEndDate] = useState(todayStr);

  // Patina import
  const [patinaPath, setPatinaPath] = useState<string>("");
  const [patinaImportCategories, setPatinaImportCategories] = useState(true);
  const [patinaSkipOverlapping, setPatinaSkipOverlapping] = useState(true);
  const [patinaPreview, setPatinaPreview] = useState<PatinaImportPreview | null>(null);
  const [patinaPreviewLoading, setPatinaPreviewLoading] = useState(false);
  const [patinaImporting, setPatinaImporting] = useState(false);
  const [patinaResult, setPatinaResult] = useState<PatinaImportResult | null>(null);

  // Automated backups & snapshots
  const [backupSettings, setBackupSettings] = useState<BackupSettings | null>(null);
  const [backups, setBackups] = useState<BackupFileInfo[]>([]);
  const [loadingBackups, setLoadingBackups] = useState(false);
  const [autoBackupEnabled, setAutoBackupEnabled] = useState(true);
  const [backupIntervalDays, setBackupIntervalDays] = useState(1);
  const [backupRetentionDays, setBackupRetentionDays] = useState(14);
  const [preUpgradeBackupEnabled, setPreUpgradeBackupEnabled] = useState(true);
  const [savingBackupSettings, setSavingBackupSettings] = useState(false);
  const [creatingBackup, setCreatingBackup] = useState(false);
  const [deletingBackupName, setDeletingBackupName] = useState<string | null>(null);
  const [confirmDeleteBackupName, setConfirmDeleteBackupName] = useState<string | null>(null);
  const [restoreTarget, setRestoreTarget] = useState<BackupFileInfo | null>(null);
  const [restoringBackup, setRestoringBackup] = useState(false);

  // Quit confirm
  const [confirmQuit, setConfirmQuit] = useState(false);

  useEffect(() => {
    if (settings) {
      setIdleInput(settings.idleThresholdMinutes);
    }
  }, [settings]);

  const loadApps = useCallback(async () => {
    setLoadingApps(true);
    try {
      const [list, devList] = await Promise.all([
        api.listApps(true),
        api.listDevices(),
      ]);
      setApps(list);
      setDevices(devList);
    } catch (e) {
      onNotify(`加载应用列表失败: ${String(e)}`, "error");
    } finally {
      setLoadingApps(false);
    }
  }, [onNotify]);

  const loadBackups = useCallback(async () => {
    setLoadingBackups(true);
    try {
      const [bs, list] = await Promise.all([
        api.getBackupSettings(),
        api.listBackups(),
      ]);
      setBackupSettings(bs);
      setAutoBackupEnabled(bs.autoBackupEnabled);
      setBackupIntervalDays(bs.intervalDays);
      setBackupRetentionDays(bs.retentionDays);
      setPreUpgradeBackupEnabled(bs.preUpgradeBackupEnabled);
      setBackups(list);
    } catch (e) {
      onNotify(`加载备份信息失败: ${String(e)}`, "error");
    } finally {
      setLoadingBackups(false);
    }
  }, [onNotify]);

  useEffect(() => {
    void loadApps();
    void loadBackups();
  }, [loadApps, loadBackups]);

  // Apply delete preset from TimelinePage
  useEffect(() => {
    if (!deletePreset) return;
    setDelStartStr(toDateTimeLocalValue(deletePreset.startTs));
    setDelEndStr(toDateTimeLocalValue(deletePreset.endTs));
    setDelAppIds(deletePreset.appId ? [deletePreset.appId] : []);
    setDelDeviceId(deletePreset.deviceId ?? "local");
    setDelPreview(null);
    setTimeout(() => {
      deleteSectionRef.current?.scrollIntoView({ behavior: "smooth", block: "start" });
    }, 80);
  }, [deletePreset]);

  const ignoredApps = useMemo(() => apps.filter((a) => a.isIgnored), [apps]);
  const activeApps = useMemo(() => apps.filter((a) => !a.isIgnored), [apps]);

  // Tracking pause controls
  const handlePause = async (paused: boolean, autoResumeMinutes?: number | null) => {
    try {
      const next = await api.setTrackingPaused(paused, autoResumeMinutes ?? null);
      onStatusChange(next);
      if (!paused) {
        onNotify("已恢复屏幕使用时间记录");
      } else if (autoResumeMinutes) {
        onNotify(`已暂停记录，将在 ${autoResumeMinutes} 分钟后自动恢复`);
      } else {
        onNotify("已暂停屏幕使用时间记录");
      }
    } catch (e) {
      onNotify(`切换记录状态失败: ${String(e)}`, "error");
    }
  };

  // Theme
  const handleTheme = async (theme: "system" | "light" | "dark") => {
    try {
      const next = await api.updateTheme(theme);
      onSettingsChange(next);
    } catch (e) {
      onNotify(`切换主题失败: ${String(e)}`, "error");
    }
  };

  // Tray
  const handleToggleTray = async () => {
    if (!settings) return;
    try {
      const next = await api.setTrayVisible(!settings.showTrayIcon);
      onSettingsChange(next);
      onNotify(next.showTrayIcon ? "已开启系统托盘图标" : "已隐藏系统托盘图标");
    } catch (e) {
      onNotify(`更新托盘设置失败: ${String(e)}`, "error");
    }
  };

  // Autostart
  const handleToggleAutostart = async () => {
    if (!settings) return;
    try {
      const next = await api.setAutostart(!settings.autostart);
      onSettingsChange(next);
      onNotify(next.autostart ? "已开启开机静默自启（任务计划程序）" : "已关闭开机自启");
    } catch (e) {
      onNotify(`更新开机自启失败: ${String(e)}`, "error");
    }
  };

  // Idle threshold
  const handleSaveIdle = async () => {
    const raw = Number.isFinite(idleInput) ? idleInput : (settings?.idleThresholdMinutes ?? 5);
    const clamped = Math.max(1, Math.min(60, Math.round(raw)));
    setIdleInput(clamped);
    setSavingIdle(true);
    try {
      const next = await api.updateIdleThreshold(clamped);
      onSettingsChange(next);
      onNotify(`空闲判定阈值已更新为 ${clamped} 分钟`);
    } catch (e) {
      onNotify(`保存空闲阈值失败: ${String(e)}`, "error");
    } finally {
      setSavingIdle(false);
    }
  };

  // Ignore list
  const handleAddManualIgnore = async () => {
    const key = manualIgnoreKey.trim();
    if (!key) return;
    try {
      await api.addIgnoredAppByKey(key);
      setManualIgnoreKey("");
      await loadApps();
      onNotify(`已将 ${key} 加入忽略名单`);
    } catch (e) {
      onNotify(`添加忽略应用失败: ${String(e)}`, "error");
    }
  };

  const handleIgnoreSelectedApp = async () => {
    const id = Number(selectedAppToIgnore);
    if (!id) return;
    try {
      await api.setAppIgnored(id, true);
      setSelectedAppToIgnore("");
      await loadApps();
      onNotify("已加入忽略名单");
    } catch (e) {
      onNotify(`设置忽略失败: ${String(e)}`, "error");
    }
  };

  const handleUnignore = async (app: AppInfo) => {
    try {
      await api.setAppIgnored(app.id, false);
      await loadApps();
      onNotify(`已恢复记录 ${app.effectiveName}`);
    } catch (e) {
      onNotify(`取消忽略失败: ${String(e)}`, "error");
    }
  };

  // Physical delete range
  const handlePreviewDelete = async () => {
    const startTs = parseDateTimeLocal(delStartStr);
    const endTs = parseDateTimeLocal(delEndStr);
    if (startTs === null || endTs === null || endTs <= startTs) {
      onNotify("请填写有效的起止时间（结束时间必须晚于开始时间）", "error");
      return;
    }
    setPreviewLoading(true);
    try {
      const preview = await api.previewDeleteRange(
        startTs,
        endTs,
        delAppIds.length > 0 ? delAppIds : null,
        devices.length > 1 ? delDeviceId : null
      );
      setDelPreview(preview);
    } catch (e) {
      onNotify(`预览删除失败: ${String(e)}`, "error");
    } finally {
      setPreviewLoading(false);
    }
  };

  const handleExecuteDelete = async () => {
    const startTs = parseDateTimeLocal(delStartStr);
    const endTs = parseDateTimeLocal(delEndStr);
    if (startTs === null || endTs === null || endTs <= startTs) {
      onNotify("起止时间无效", "error");
      return;
    }
    setDeleting(true);
    try {
      const result = await api.executeDeleteRange(
        startTs,
        endTs,
        delAppIds.length > 0 ? delAppIds : null,
        devices.length > 1 ? delDeviceId : null
      );
      setDelPreview(null);
      onClearDeletePreset();
      onNotify(
        `已物理删除 ${result.affectedSegments} 条受影响记录，共移除 ${formatDuration(
          result.totalRemovedSeconds
        )}`
      );
    } catch (e) {
      onNotify(`执行删除失败: ${String(e)}`, "error");
    } finally {
      setDeleting(false);
    }
  };

  // Data dir & migration
  const handleOpenDataDir = async () => {
    try {
      await api.openDataDir();
    } catch (e) {
      onNotify(`打开数据目录失败: ${String(e)}`, "error");
    }
  };

  const handlePickMigrateDir = async () => {
    try {
      const target = await api.pickDirectory("选择新的数据存储目录");
      if (!target) return;
      const check = await api.checkTargetDataDir(target);
      if (check.isSameAsCurrent) {
        onNotify("所选目录与当前数据目录相同");
        return;
      }
      setMigrateCheck(check);
    } catch (e) {
      onNotify(`检查目标目录失败: ${String(e)}`, "error");
    }
  };

  const handleConfirmMigrate = async (mode: MigrateMode) => {
    if (!migrateCheck) return;
    setMigrating(true);
    try {
      const newDir = await api.migrateDataDir(migrateCheck.targetDir, mode);
      setMigrateCheck(null);
      await onDataReloaded();
      onSettingsChange({ ...(settings ?? (await api.getSettings())), dataDir: newDir });
      await Promise.all([loadApps(), loadBackups()]);
      onNotify(`数据目录已切换至：${newDir}`);
    } catch (e) {
      onNotify(`数据迁移失败: ${String(e)}`, "error");
    } finally {
      setMigrating(false);
    }
  };

  const totalBackupBytes = useMemo(
    () => backups.reduce((sum, item) => sum + item.sizeBytes, 0),
    [backups]
  );

  // Automated backups & snapshots
  const handleSaveBackupSettings = async () => {
    const interval = Math.max(1, Math.min(30, Math.round(backupIntervalDays || 1)));
    const retention = Math.max(1, Math.min(365, Math.round(backupRetentionDays || 14)));
    setBackupIntervalDays(interval);
    setBackupRetentionDays(retention);
    setSavingBackupSettings(true);
    try {
      const updated = await api.updateBackupSettings({
        autoBackupEnabled,
        intervalDays: interval,
        retentionDays: retention,
        preUpgradeBackupEnabled,
      });
      setBackupSettings(updated);
      onNotify(
        updated.autoBackupEnabled
          ? `备份策略已保存：每 ${updated.intervalDays} 天备份一次，保留 ${updated.retentionDays} 天`
          : "备份策略已保存（已暂停定时自动备份）"
      );
    } catch (e) {
      onNotify(`保存备份策略失败: ${String(e)}`, "error");
    } finally {
      setSavingBackupSettings(false);
    }
  };

  const handleCreateBackupNow = async () => {
    setCreatingBackup(true);
    try {
      const info = await api.createBackupNow();
      await loadBackups();
      onNotify(`已创建手动备份快照：${info.fileName}`);
    } catch (e) {
      onNotify(`创建备份快照失败: ${String(e)}`, "error");
    } finally {
      setCreatingBackup(false);
    }
  };

  const handleOpenBackupsDir = async () => {
    try {
      await api.openBackupsDir();
    } catch (e) {
      onNotify(`打开备份目录失败: ${String(e)}`, "error");
    }
  };

  const handleDeleteBackup = async (fileName: string) => {
    setDeletingBackupName(fileName);
    try {
      await api.deleteBackup(fileName);
      setConfirmDeleteBackupName(null);
      await loadBackups();
      onNotify(`已删除备份快照：${fileName}`);
    } catch (e) {
      onNotify(`删除备份失败: ${String(e)}`, "error");
    } finally {
      setDeletingBackupName(null);
    }
  };

  const handleConfirmRestore = async () => {
    if (!restoreTarget) return;
    setRestoringBackup(true);
    try {
      const res = await api.restoreBackup(restoreTarget.fileName);
      setRestoreTarget(null);
      await Promise.all([onDataReloaded(), loadApps(), loadBackups()]);
      onNotify(
        `已恢复备份 ${res.restoredFileName}，原数据已自动保存为 ${res.safetyBackupFileName}`
      );
    } catch (e) {
      onNotify(`恢复备份失败: ${String(e)}`, "error");
    } finally {
      setRestoringBackup(false);
    }
  };

  // Backup & Export
  const handleExportSqlite = async () => {
    try {
      const dest = await api.pickSaveSqlite();
      if (!dest) return;
      await api.exportSqliteBackup(dest);
      onNotify("SQLite 数据库备份已成功导出");
    } catch (e) {
      onNotify(`导出备份失败: ${String(e)}`, "error");
    }
  };

  const handleExportCsv = async () => {
    try {
      const dest = await api.pickSaveCsv();
      if (!dest) return;
      let startTs: number | null = null;
      let endTs: number | null = null;
      if (!csvAllTime) {
        if (!isValidDateStr(csvStartDate) || !isValidDateStr(csvEndDate)) {
          onNotify("请选择有效的导出开始与结束日期", "error");
          return;
        }
        startTs = getDayRange(csvStartDate).startTs;
        endTs = getDayRange(csvEndDate).endTs;
        if (!Number.isFinite(startTs) || !Number.isFinite(endTs) || endTs <= startTs) {
          onNotify("导出日期范围无效", "error");
          return;
        }
      }
      const rows = await api.exportCsv(dest, startTs, endTs);
      onNotify(`已导出 ${rows} 条使用记录到 CSV 文件`);
    } catch (e) {
      onNotify(`导出 CSV 失败: ${String(e)}`, "error");
    }
  };

  // Patina Import
  const patinaReqIdRef = useRef(0);
  const refreshPatinaPreview = useCallback(
    async (filePath: string, importCats: boolean, skipOverlap: boolean) => {
      if (!filePath) return;
      const reqId = ++patinaReqIdRef.current;
      setPatinaPreviewLoading(true);
      setPatinaResult(null);
      try {
        const prev = await api.previewPatinaImport(filePath, importCats, skipOverlap);
        if (reqId !== patinaReqIdRef.current) return;
        setPatinaPreview(prev);
      } catch (e) {
        if (reqId !== patinaReqIdRef.current) return;
        setPatinaPreview(null);
        onNotify(`解析 Patina 数据库失败: ${String(e)}`, "error");
      } finally {
        if (reqId === patinaReqIdRef.current) {
          setPatinaPreviewLoading(false);
        }
      }
    },
    [onNotify]
  );

  const handlePickPatinaFile = async () => {
    try {
      const selected = await api.pickPatinaSqlite();
      if (!selected) return;
      setPatinaPath(selected);
      await refreshPatinaPreview(selected, patinaImportCategories, patinaSkipOverlapping);
    } catch (e) {
      onNotify(`选择文件失败: ${String(e)}`, "error");
    }
  };

  const handleTogglePatinaImportCategories = (checked: boolean) => {
    setPatinaImportCategories(checked);
    if (patinaPath) {
      void refreshPatinaPreview(patinaPath, checked, patinaSkipOverlapping);
    }
  };

  const handleTogglePatinaSkipOverlapping = (checked: boolean) => {
    setPatinaSkipOverlapping(checked);
    if (patinaPath) {
      void refreshPatinaPreview(patinaPath, patinaImportCategories, checked);
    }
  };

  const handleExecutePatinaImport = async () => {
    if (!patinaPath) return;
    setPatinaImporting(true);
    try {
      const res = await api.executePatinaImport(
        patinaPath,
        patinaImportCategories,
        patinaSkipOverlapping
      );
      setPatinaResult(res);
      setPatinaPreview(null);
      onNotify(
        `导入完成：新增 ${res.importedSegments} 条记录（${formatDuration(res.importedDurationSeconds)}），新建 ${res.createdApps} 个应用、${res.createdCategories} 个分类`
      );
      await loadApps();
    } catch (e) {
      onNotify(`导入 Patina 记录失败: ${String(e)}`, "error");
    } finally {
      setPatinaImporting(false);
    }
  };

  const handleQuit = async () => {
    try {
      await api.quitApp();
    } catch (e) {
      onNotify(`退出应用失败: ${String(e)}`, "error");
    }
  };

  const isPaused = status?.isPaused ?? false;

  return (
    <div className="mx-auto max-w-4xl space-y-6 pb-10">
      <div>
        <h2 className="text-xl font-bold text-slate-900 dark:text-slate-100">设置与数据管理</h2>
        <p className="mt-1 text-sm text-slate-500 dark:text-slate-400">
          控制采集行为、外观主题、忽略名单、物理范围删除以及本地数据迁移与备份
        </p>
      </div>

      {/* 1. Tracking Control */}
      <section className="rounded-2xl border border-slate-200 bg-white p-5 shadow-xs dark:border-slate-800 dark:bg-slate-900">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div>
            <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              采集状态与暂停控制
            </h3>
            <p className="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
              {isPaused
                ? status?.resumeAtTs
                  ? `当前已暂停记录，将于 ${formatClock(status.resumeAtTs, false)} 自动恢复`
                  : "当前已无限期暂停记录，不会写入新的使用时长"
                : status?.currentAppName
                  ? `正在记录前台应用：${status.currentAppName}`
                  : "正在后台监听前台应用活动"}
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {isPaused ? (
              <button
                type="button"
                onClick={() => void handlePause(false)}
                className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-2 text-xs font-medium text-white shadow-xs transition hover:bg-emerald-700"
              >
                <Play className="h-3.5 w-3.5" />
                立即恢复记录
              </button>
            ) : (
              <>
                <button
                  type="button"
                  onClick={() => void handlePause(true, 30)}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs font-medium text-slate-700 transition hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
                >
                  <Pause className="h-3.5 w-3.5" />
                  暂停 30 分钟
                </button>
                <button
                  type="button"
                  onClick={() => void handlePause(true, 60)}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs font-medium text-slate-700 transition hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
                >
                  <Pause className="h-3.5 w-3.5" />
                  暂停 1 小时
                </button>
                <button
                  type="button"
                  onClick={() => void handlePause(true, null)}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-amber-500 px-3 py-2 text-xs font-medium text-white transition hover:bg-amber-600"
                >
                  <Pause className="h-3.5 w-3.5" />
                  暂停记录
                </button>
              </>
            )}
          </div>
        </div>
      </section>

      {/* 2. General: Theme, Autostart, Tray, Idle */}
      <section className="rounded-2xl border border-slate-200 bg-white p-5 shadow-xs dark:border-slate-800 dark:bg-slate-900">
        <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">常规与采集参数</h3>
        <div className="mt-4 divide-y divide-slate-100 dark:divide-slate-800">
          {/* Theme */}
          <div className="flex flex-wrap items-center justify-between gap-3 py-3.5 first:pt-0">
            <div>
              <div className="text-sm font-medium text-slate-800 dark:text-slate-200">外观主题</div>
              <div className="text-xs text-slate-500 dark:text-slate-400">
                支持跟随 Windows 系统深浅色模式或手动锁定
              </div>
            </div>
            <div className="inline-flex rounded-lg border border-slate-200 bg-slate-50 p-1 dark:border-slate-700 dark:bg-slate-800">
              {(
                [
                  { id: "system", label: "跟随系统", icon: Monitor },
                  { id: "light", label: "浅色", icon: Sun },
                  { id: "dark", label: "深色", icon: Moon },
                ] as const
              ).map((item) => {
                const Icon = item.icon;
                const active = (settings?.theme ?? "system") === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => void handleTheme(item.id)}
                    className={`inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition ${
                      active
                        ? "bg-white text-indigo-600 shadow-xs dark:bg-slate-700 dark:text-indigo-300"
                        : "text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-100"
                    }`}
                  >
                    <Icon className="h-3.5 w-3.5" />
                    {item.label}
                  </button>
                );
              })}
            </div>
          </div>

          {/* Idle Threshold */}
          <div className="flex flex-wrap items-center justify-between gap-3 py-3.5">
            <div>
              <div className="text-sm font-medium text-slate-800 dark:text-slate-200">
                空闲判定阈值（1–60 分钟）
              </div>
              <div className="text-xs text-slate-500 dark:text-slate-400">
                无键鼠/手柄输入且前台无音频播放超过该时长后，自动截断并回滚至最后操作时间点
              </div>
            </div>
            <div className="flex items-center gap-2.5">
              <input
                type="range"
                min={1}
                max={60}
                value={idleInput}
                onChange={(e) => setIdleInput(Number(e.target.value))}
                className="w-28 accent-indigo-600"
              />
              <input
                type="number"
                min={1}
                max={60}
                value={idleInput}
                onChange={(e) => {
                  const v = Number(e.target.value);
                  if (Number.isFinite(v)) {
                    setIdleInput(v);
                  }
                }}
                className="w-16 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-center text-xs font-medium text-slate-800 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-100"
              />
              <span className="text-xs text-slate-500">分钟</span>
              <button
                type="button"
                disabled={savingIdle || idleInput === settings?.idleThresholdMinutes}
                onClick={() => void handleSaveIdle()}
                className="rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white transition hover:bg-indigo-700 disabled:opacity-40"
              >
                保存
              </button>
            </div>
          </div>

          {/* Autostart */}
          <div className="flex items-center justify-between gap-3 py-3.5">
            <div>
              <div className="text-sm font-medium text-slate-800 dark:text-slate-200">
                开机静默自启
              </div>
              <div className="text-xs text-slate-500 dark:text-slate-400">
                通过 Windows 任务计划程序（最高权限）在登录时后台启动，无 UAC 弹窗打扰
              </div>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={settings?.autostart ?? false}
              onClick={() => void handleToggleAutostart()}
              className={`relative inline-flex h-6 w-11 shrink-0 cursor-pointer rounded-full border-2 border-transparent transition-colors ${
                settings?.autostart ? "bg-indigo-600" : "bg-slate-300 dark:bg-slate-700"
              }`}
            >
              <span
                className={`inline-block h-5 w-5 transform rounded-full bg-white shadow-sm transition ${
                  settings?.autostart ? "translate-x-5" : "translate-x-0"
                }`}
              />
            </button>
          </div>

          {/* Tray icon */}
          <div className="flex items-center justify-between gap-3 py-3.5 last:pb-0">
            <div>
              <div className="text-sm font-medium text-slate-800 dark:text-slate-200">
                显示系统托盘图标
              </div>
              <div className="text-xs text-slate-500 dark:text-slate-400">
                关闭窗口后程序将释放界面内存并在后台持续采集；隐藏托盘后可再次启动主程序唤出界面
              </div>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={settings?.showTrayIcon ?? true}
              onClick={() => void handleToggleTray()}
              className={`relative inline-flex h-6 w-11 shrink-0 cursor-pointer rounded-full border-2 border-transparent transition-colors ${
                settings?.showTrayIcon ?? true ? "bg-indigo-600" : "bg-slate-300 dark:bg-slate-700"
              }`}
            >
              <span
                className={`inline-block h-5 w-5 transform rounded-full bg-white shadow-sm transition ${
                  settings?.showTrayIcon ?? true ? "translate-x-5" : "translate-x-0"
                }`}
              />
            </button>
          </div>
        </div>
      </section>

      {/* 3. Ignore List */}
      <section className="rounded-2xl border border-slate-200 bg-white p-5 shadow-xs dark:border-slate-800 dark:bg-slate-900">
        <div className="flex items-center justify-between">
          <div>
            <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              应用忽略名单
            </h3>
            <p className="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
              名单内的应用在前台时将自动跳过，不计入使用时长（系统外壳与锁屏进程已内置默认忽略）
            </p>
          </div>
          <button
            type="button"
            onClick={() => void loadApps()}
            className="inline-flex items-center gap-1 rounded-lg border border-slate-200 px-2.5 py-1.5 text-xs text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loadingApps ? "animate-spin" : ""}`} />
            刷新
          </button>
        </div>

        <div className="mt-4 flex flex-wrap gap-2">
          <div className="flex flex-1 min-w-[220px] gap-2">
            <input
              type="text"
              value={manualIgnoreKey}
              onChange={(e) => setManualIgnoreKey(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void handleAddManualIgnore();
              }}
              placeholder="输入进程名（如 notepad.exe）"
              className="flex-1 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs text-slate-800 outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-100"
            />
            <button
              type="button"
              onClick={() => void handleAddManualIgnore()}
              disabled={!manualIgnoreKey.trim()}
              className="inline-flex items-center gap-1 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-medium text-white hover:bg-slate-800 disabled:opacity-40 dark:bg-indigo-600 dark:hover:bg-indigo-700"
            >
              <Plus className="h-3.5 w-3.5" />
              添加
            </button>
          </div>

          {activeApps.length > 0 && (
            <div className="flex min-w-[240px] gap-2">
              <select
                value={selectedAppToIgnore}
                onChange={(e) => setSelectedAppToIgnore(e.target.value)}
                className="flex-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-800 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-100"
              >
                <option value="">从已记录应用中选择忽略...</option>
                {activeApps.map((app) => (
                  <option key={app.id} value={app.id}>
                    {app.effectiveName} ({app.exeName})
                  </option>
                ))}
              </select>
              <button
                type="button"
                disabled={!selectedAppToIgnore}
                onClick={() => void handleIgnoreSelectedApp()}
                className="rounded-lg border border-slate-200 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-40 dark:border-slate-700 dark:text-slate-200 dark:hover:bg-slate-800"
              >
                忽略
              </button>
            </div>
          )}
        </div>

        <div className="mt-4">
          {ignoredApps.length === 0 ? (
            <div className="flex items-center gap-2 rounded-xl border border-dashed border-slate-200 px-4 py-4 text-xs text-slate-400 dark:border-slate-800">
              <EyeOff className="h-4 w-4" />
              暂无自定义忽略应用
            </div>
          ) : (
            <div className="flex flex-wrap gap-2">
              {ignoredApps.map((app) => (
                <div
                  key={app.id}
                  className="inline-flex items-center gap-2 rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs dark:border-slate-700 dark:bg-slate-800"
                >
                  <AppIcon iconBase64={app.iconBase64} name={app.effectiveName} size={16} />
                  <span className="font-medium text-slate-700 dark:text-slate-200">
                    {app.effectiveName}
                  </span>
                  <span className="text-[11px] text-slate-400">({app.exeName})</span>
                  <button
                    type="button"
                    onClick={() => void handleUnignore(app)}
                    title="移出忽略名单"
                    className="ml-0.5 rounded p-0.5 text-slate-400 hover:bg-slate-200 hover:text-slate-700 dark:hover:bg-slate-700 dark:hover:text-slate-200"
                  >
                    <X className="h-3.5 w-3.5" />
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      </section>

      {/* 4. Physical Range Delete */}
      <section
        ref={deleteSectionRef}
        className="rounded-2xl border border-rose-200/80 bg-white p-5 shadow-xs dark:border-rose-900/50 dark:bg-slate-900"
      >
        <div className="flex items-start justify-between gap-3">
          <div>
            <h3 className="flex items-center gap-2 text-base font-semibold text-rose-600 dark:text-rose-400">
              <Trash2 className="h-4.5 w-4.5" />
              按时间范围物理删除记录
            </h3>
            <p className="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
              精准删除指定时间段内的使用数据。跨越边界的记录会自动截断或拆分为两段，删除后不可恢复。
            </p>
          </div>
          {deletePreset && (
            <button
              type="button"
              onClick={() => {
                onClearDeletePreset();
                setDelAppIds([]);
                setDelPreview(null);
              }}
              className="rounded-lg border border-slate-200 px-2.5 py-1 text-xs text-slate-500 hover:bg-slate-50 dark:border-slate-700 dark:text-slate-400"
            >
              清除时间轴预设
            </button>
          )}
        </div>

        <div className="mt-4 grid grid-cols-1 gap-3 sm:grid-cols-2">
          <div>
            <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-400">
              开始时间
            </label>
            <input
              type="datetime-local"
              step={1}
              value={delStartStr}
              onChange={(e) => {
                setDelStartStr(e.target.value);
                setDelPreview(null);
              }}
              className="w-full rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs text-slate-800 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-100"
            />
          </div>
          <div>
            <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-400">
              结束时间
            </label>
            <input
              type="datetime-local"
              step={1}
              value={delEndStr}
              onChange={(e) => {
                setDelEndStr(e.target.value);
                setDelPreview(null);
              }}
              className="w-full rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs text-slate-800 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-100"
            />
          </div>
        </div>

        <div className="mt-3">
          <label className="mb-1 block text-xs font-medium text-slate-600 dark:text-slate-400">
            限定应用（留空表示删除该时间段内的全部应用记录）
          </label>
          <div className="flex flex-wrap items-center gap-2">
            {devices.length > 1 && (
              <select
                value={delDeviceId}
                onChange={(e) => {
                  setDelDeviceId(e.target.value);
                  setDelPreview(null);
                }}
                aria-label="限定设备"
                className="rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs text-slate-800 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-100"
              >
                {devices.map((dev) => (
                  <option key={dev.id} value={dev.id}>
                    {dev.name}
                  </option>
                ))}
                <option value="all">全部设备（含手机）</option>
              </select>
            )}
            <select
              value={delAppIds[0] ?? ""}
              onChange={(e) => {
                const v = e.target.value ? Number(e.target.value) : null;
                setDelAppIds(v ? [v] : []);
                setDelPreview(null);
              }}
              className="min-w-[240px] rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs text-slate-800 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-100"
            >
              <option value="">全部应用</option>
              {apps.map((app) => (
                <option key={app.id} value={app.id}>
                  {app.effectiveName} ({app.exeName})
                </option>
              ))}
            </select>
            <button
              type="button"
              disabled={previewLoading}
              onClick={() => void handlePreviewDelete()}
              className="rounded-lg border border-slate-200 bg-slate-50 px-4 py-2 text-xs font-medium text-slate-700 transition hover:bg-slate-100 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
            >
              {previewLoading ? "正在统计..." : "预览影响范围"}
            </button>
          </div>
        </div>

        {delPreview && (
          <div className="mt-4 rounded-xl border border-rose-200 bg-rose-50/70 p-4 dark:border-rose-900/60 dark:bg-rose-950/30">
            <div className="flex items-start gap-2.5">
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-rose-600 dark:text-rose-400" />
              <div className="flex-1 text-xs text-rose-900 dark:text-rose-200">
                <div className="font-semibold">
                  共涉及 {delPreview.affectedSegments} 条片段，预计移除总时长{" "}
                  {formatDuration(delPreview.totalRemovedSeconds)}
                </div>
                <div className="mt-1 text-rose-700 dark:text-rose-300">
                  完整删除 {delPreview.deletedSegments} 条 · 边界截断 {delPreview.trimmedSegments}{" "}
                  条 · 中间拆分 {delPreview.splitSegments} 条
                </div>
                {delPreview.affectedSegments > 0 && (
                  <div className="mt-3 flex items-center gap-2">
                    <button
                      type="button"
                      disabled={deleting}
                      onClick={() => void handleExecuteDelete()}
                      className="rounded-lg bg-rose-600 px-4 py-1.5 text-xs font-semibold text-white shadow-xs transition hover:bg-rose-700 disabled:opacity-50"
                    >
                      {deleting ? "正在删除..." : "确认永久物理删除"}
                    </button>
                    <button
                      type="button"
                      onClick={() => setDelPreview(null)}
                      className="rounded-lg border border-rose-300 px-3 py-1.5 text-xs text-rose-700 hover:bg-rose-100 dark:border-rose-800 dark:text-rose-300 dark:hover:bg-rose-900/40"
                    >
                      取消
                    </button>
                  </div>
                )}
              </div>
            </div>
          </div>
        )}
      </section>

      {/* 5. Data Directory & Backup/Export */}
      <section className="rounded-2xl border border-slate-200 bg-white p-5 shadow-xs dark:border-slate-800 dark:bg-slate-900">
        <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
          数据存储、迁移与导出
        </h3>

        <div className="mt-4 space-y-4">
          {/* Data Dir */}
          <div className="rounded-xl bg-slate-50 p-4 dark:bg-slate-800/60">
            <div className="text-xs font-medium text-slate-500 dark:text-slate-400">
              当前 SQLite 数据目录
            </div>
            <div className="mt-1 break-all font-mono text-xs text-slate-800 dark:text-slate-200">
              {settings?.dataDir ?? "加载中..."}
            </div>
            <div className="mt-3 flex flex-wrap gap-2">
              <button
                type="button"
                onClick={() => void handleOpenDataDir()}
                className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200 dark:hover:bg-slate-700"
              >
                <FolderOpen className="h-3.5 w-3.5" />
                在资源管理器中打开
              </button>
              <button
                type="button"
                onClick={() => void handlePickMigrateDir()}
                className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200 dark:hover:bg-slate-700"
              >
                <FolderSync className="h-3.5 w-3.5" />
                迁移数据目录
              </button>
            </div>
          </div>

          {/* Automated Backups & Snapshot Manager */}
          <div className="rounded-xl border border-slate-200 p-4 dark:border-slate-800">
            <div className="flex flex-wrap items-start justify-between gap-3">
              <div>
                <div className="flex items-center gap-2 text-sm font-semibold text-slate-800 dark:text-slate-200">
                  <History className="h-4 w-4 text-indigo-500" />
                  自动备份与快照管理
                </div>
                <p className="mt-1 text-xs text-slate-500 dark:text-slate-400">
                  上次定时备份：
                  <span className="font-medium text-slate-700 dark:text-slate-200">
                    {backupSettings?.lastAutoBackupTs
                      ? formatDateTime(backupSettings.lastAutoBackupTs)
                      : "尚未执行"}
                  </span>
                  {" · "}共 {backups.length} 份快照（{formatBytes(totalBackupBytes)}）
                </p>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  disabled={creatingBackup}
                  onClick={() => void handleCreateBackupNow()}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
                >
                  <ShieldCheck className="h-3.5 w-3.5" />
                  {creatingBackup ? "备份中..." : "立即备份"}
                </button>
                <button
                  type="button"
                  onClick={() => void handleOpenBackupsDir()}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                  打开备份目录
                </button>
                <button
                  type="button"
                  disabled={loadingBackups}
                  onClick={() => void loadBackups()}
                  className="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs text-slate-600 hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-300 dark:hover:bg-slate-700"
                  title="刷新快照列表"
                >
                  <RefreshCw className={`h-3.5 w-3.5 ${loadingBackups ? "animate-spin" : ""}`} />
                </button>
              </div>
            </div>

            {/* Policy Controls */}
            <div className="mt-4 rounded-xl bg-slate-50 p-3.5 dark:bg-slate-800/50">
              <div className="flex flex-wrap items-center gap-x-6 gap-y-2.5 text-xs text-slate-700 dark:text-slate-300">
                <label className="inline-flex items-center gap-2 font-medium">
                  <input
                    type="checkbox"
                    checked={autoBackupEnabled}
                    onChange={(e) => setAutoBackupEnabled(e.target.checked)}
                    className="accent-indigo-600"
                  />
                  启用定时自动备份
                </label>
                <label className="inline-flex items-center gap-2 font-medium">
                  <input
                    type="checkbox"
                    checked={preUpgradeBackupEnabled}
                    onChange={(e) => setPreUpgradeBackupEnabled(e.target.checked)}
                    className="accent-indigo-600"
                  />
                  版本更新前自动备份
                </label>
              </div>
              <p className="mt-1.5 text-[11px] text-slate-500 dark:text-slate-400">
                版本更新前备份会在新版本首次启动、执行表结构迁移前自动生成旧库快照（独立保留最近 5 份，不受下方保留天数清理影响）。
              </p>

              <div className="mt-3 flex flex-wrap items-end gap-4">
                <div>
                  <label className="mb-1 block text-[11px] font-medium text-slate-600 dark:text-slate-400">
                    备份周期（天）
                  </label>
                  <div className="flex items-center gap-1.5 text-xs text-slate-700 dark:text-slate-300">
                    <span>每</span>
                    <input
                      type="number"
                      min={1}
                      max={30}
                      value={backupIntervalDays}
                      onChange={(e) => setBackupIntervalDays(Number(e.target.value))}
                      className="w-16 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-center text-xs text-slate-800 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
                    />
                    <span>天备份一次</span>
                  </div>
                </div>

                <div>
                  <label className="mb-1 block text-[11px] font-medium text-slate-600 dark:text-slate-400">
                    定时备份保留天数
                  </label>
                  <div className="flex items-center gap-1.5 text-xs text-slate-700 dark:text-slate-300">
                    <span>保留最近</span>
                    <input
                      type="number"
                      min={1}
                      max={365}
                      value={backupRetentionDays}
                      onChange={(e) => setBackupRetentionDays(Number(e.target.value))}
                      className="w-20 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-center text-xs text-slate-800 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
                    />
                    <span>天（至少保留最新 1 份）</span>
                  </div>
                </div>

                <button
                  type="button"
                  disabled={savingBackupSettings}
                  onClick={() => void handleSaveBackupSettings()}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-indigo-200 bg-white px-3.5 py-1.5 text-xs font-medium text-indigo-700 transition hover:bg-indigo-50 disabled:opacity-50 dark:border-indigo-800 dark:bg-slate-900 dark:text-indigo-300 dark:hover:bg-indigo-950/50"
                >
                  <Save className="h-3.5 w-3.5" />
                  {savingBackupSettings ? "保存中..." : "保存备份策略"}
                </button>
              </div>
            </div>

            {/* Snapshot List */}
            <div className="mt-4">
              {backups.length === 0 ? (
                <div className="rounded-xl border border-dashed border-slate-200 px-4 py-6 text-center text-xs text-slate-400 dark:border-slate-800 dark:text-slate-500">
                  暂无备份快照。可点击上方「立即备份」生成首份快照。
                </div>
              ) : (
                <div className="max-h-72 overflow-y-auto rounded-xl border border-slate-200 dark:border-slate-800">
                  <div className="divide-y divide-slate-100 dark:divide-slate-800">
                    {backups.map((item) => {
                      const meta = BACKUP_KIND_META[item.kind];
                      const isConfirmingDel = confirmDeleteBackupName === item.fileName;
                      const isDeleting = deletingBackupName === item.fileName;
                      return (
                        <div
                          key={item.fileName}
                          className="flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5 transition hover:bg-slate-50/80 dark:hover:bg-slate-800/40"
                        >
                          <div className="min-w-0 flex-1">
                            <div className="flex flex-wrap items-center gap-1.5">
                              <span
                                className={`inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10px] font-medium ${meta.badgeClass}`}
                              >
                                {meta.label}
                              </span>
                              {item.versionTag && (
                                <span className="inline-flex items-center rounded-md bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                                  {item.versionTag}
                                </span>
                              )}
                              <span className="truncate font-mono text-xs text-slate-800 dark:text-slate-200">
                                {item.fileName}
                              </span>
                            </div>
                            <div className="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400">
                              {formatDateTime(item.createdTs)} · {formatBytes(item.sizeBytes)}
                            </div>
                          </div>

                          <div className="flex shrink-0 items-center gap-1.5">
                            {isConfirmingDel ? (
                              <>
                                <button
                                  type="button"
                                  disabled={isDeleting}
                                  onClick={() => void handleDeleteBackup(item.fileName)}
                                  className="rounded-md bg-rose-600 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-rose-700 disabled:opacity-50"
                                >
                                  {isDeleting ? "删除中..." : "确认删除"}
                                </button>
                                <button
                                  type="button"
                                  disabled={isDeleting}
                                  onClick={() => setConfirmDeleteBackupName(null)}
                                  className="rounded-md border border-slate-200 px-2 py-1 text-[11px] text-slate-600 hover:bg-slate-100 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800"
                                >
                                  取消
                                </button>
                              </>
                            ) : (
                              <>
                                <button
                                  type="button"
                                  onClick={() => setRestoreTarget(item)}
                                  className="inline-flex items-center gap-1 rounded-md border border-slate-200 bg-white px-2.5 py-1 text-[11px] font-medium text-slate-700 hover:bg-slate-100 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200 dark:hover:bg-slate-800"
                                >
                                  <RotateCcw className="h-3 w-3" />
                                  恢复
                                </button>
                                <button
                                  type="button"
                                  onClick={() => setConfirmDeleteBackupName(item.fileName)}
                                  className="inline-flex items-center rounded-md border border-rose-200 bg-white p-1.5 text-rose-600 hover:bg-rose-50 dark:border-rose-900/60 dark:bg-slate-900 dark:text-rose-400 dark:hover:bg-rose-950/40"
                                  title="删除此备份"
                                >
                                  <Trash2 className="h-3 w-3" />
                                </button>
                              </>
                            )}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </div>
              )}
            </div>
          </div>

          {/* SQLite & CSV Export */}
          <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
            <div className="rounded-xl border border-slate-200 p-4 dark:border-slate-800">
              <div className="flex items-center gap-2 text-sm font-semibold text-slate-800 dark:text-slate-200">
                <Database className="h-4 w-4 text-indigo-500" />
                SQLite 完整备份
              </div>
              <p className="mt-1 text-xs text-slate-500 dark:text-slate-400">
                使用 SQLite 在线热备份 API 导出完整一致的单文件数据库快照（含全部应用、分类与时间记录）。
              </p>
              <button
                type="button"
                onClick={() => void handleExportSqlite()}
                className="mt-3 inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 py-2 text-xs font-medium text-white hover:bg-indigo-700"
              >
                <Download className="h-3.5 w-3.5" />
                导出 .db 备份
              </button>
            </div>

            <div className="rounded-xl border border-slate-200 p-4 dark:border-slate-800">
              <div className="flex items-center gap-2 text-sm font-semibold text-slate-800 dark:text-slate-200">
                <Download className="h-4 w-4 text-emerald-500" />
                CSV 表格导出
              </div>
              <p className="mt-1 text-xs text-slate-500 dark:text-slate-400">
                导出带 UTF-8 BOM 的 CSV 明细，可直接用 Excel 打开进行二次分析。
              </p>
              <div className="mt-2.5 flex flex-wrap items-center gap-2 text-xs">
                <label className="inline-flex items-center gap-1.5 text-slate-700 dark:text-slate-300">
                  <input
                    type="checkbox"
                    checked={csvAllTime}
                    onChange={(e) => setCsvAllTime(e.target.checked)}
                    className="accent-indigo-600"
                  />
                  全部时间
                </label>
                {!csvAllTime && (
                  <div className="flex items-center gap-1.5">
                    <input
                      type="date"
                      value={csvStartDate}
                      onChange={(e) => setCsvStartDate(e.target.value)}
                      className="rounded border border-slate-200 bg-white px-2 py-1 text-xs dark:border-slate-700 dark:bg-slate-800"
                    />
                    <span>至</span>
                    <input
                      type="date"
                      value={csvEndDate}
                      onChange={(e) => setCsvEndDate(e.target.value)}
                      className="rounded border border-slate-200 bg-white px-2 py-1 text-xs dark:border-slate-700 dark:bg-slate-800"
                    />
                  </div>
                )}
              </div>
              <button
                type="button"
                onClick={() => void handleExportCsv()}
                className="mt-3 inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-2 text-xs font-medium text-white hover:bg-emerald-700"
              >
                <Download className="h-3.5 w-3.5" />
                导出 .csv 明细
              </button>
            </div>
          </div>

          {/* Import from Patina */}
          <div className="rounded-xl border border-slate-200 p-4 dark:border-slate-800">
            <div className="flex flex-wrap items-start justify-between gap-3">
              <div>
                <div className="flex items-center gap-2 text-sm font-semibold text-slate-800 dark:text-slate-200">
                  <Upload className="h-4 w-4 text-amber-500" />
                  从 Patina 导入历史记录
                </div>
                <p className="mt-1 text-xs text-slate-500 dark:text-slate-400">
                  支持导入 Patina 导出的 <code className="rounded bg-slate-100 px-1 py-0.5 dark:bg-slate-800">.sqlite</code> 数据库中的使用记录，自动对齐应用标识、清洗异常名称并按需同步分类与配色。源文件仅只读访问，不会被修改。
                </p>
              </div>
              <button
                type="button"
                disabled={patinaPreviewLoading || patinaImporting}
                onClick={() => void handlePickPatinaFile()}
                className="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-amber-600 px-3.5 py-2 text-xs font-medium text-white hover:bg-amber-700 disabled:opacity-50"
              >
                <Upload className="h-3.5 w-3.5" />
                {patinaPreviewLoading ? "正在解析..." : "选择 Patina .sqlite 文件"}
              </button>
            </div>

            <div className="mt-3 flex flex-wrap items-center gap-x-5 gap-y-2 text-xs text-slate-700 dark:text-slate-300">
              <label className="inline-flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={patinaImportCategories}
                  onChange={(e) => handleTogglePatinaImportCategories(e.target.checked)}
                  className="accent-amber-600"
                />
                同步 Patina 分类与配色（保留已有应用的手动分类）
              </label>
              <label className="inline-flex items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={patinaSkipOverlapping}
                  onChange={(e) => handleTogglePatinaSkipOverlapping(e.target.checked)}
                  className="accent-amber-600"
                />
                跳过与现有记录重叠/重复的时段（推荐）
              </label>
            </div>

            {patinaPath && (
              <div className="mt-2.5 truncate font-mono text-[11px] text-slate-500 dark:text-slate-400">
                已选择：{patinaPath}
              </div>
            )}

            {patinaPreview && (
              <div className="mt-3 rounded-xl border border-amber-200 bg-amber-50/70 p-4 text-xs text-amber-950 dark:border-amber-900/60 dark:bg-amber-950/25 dark:text-amber-100">
                <div className="font-semibold">
                  解析完成：可导入 {patinaPreview.importableSegments.toLocaleString()} 条使用记录（总计{" "}
                  {formatDuration(patinaPreview.totalDurationSeconds)}）
                </div>
                <div className="mt-1.5 grid grid-cols-1 gap-1 text-amber-900/90 sm:grid-cols-2 dark:text-amber-200/90">
                  <div>
                    源文件 sessions 总行数：{patinaPreview.totalRows.toLocaleString()} 条
                  </div>
                  <div>
                    涉及应用：{patinaPreview.uniqueApps} 个（将新建 {patinaPreview.newApps} 个）
                  </div>
                  <div>
                    跳过不足 1 秒或无效记录：{patinaPreview.skippedShortOrInvalid.toLocaleString()} 条
                  </div>
                  <div>
                    跳过重叠/重复记录：{patinaPreview.overlappingOrDuplicate.toLocaleString()} 条
                  </div>
                  {patinaPreview.minTs !== null && patinaPreview.maxTs !== null && (
                    <div className="sm:col-span-2">
                      导入时间范围：{formatDateTime(patinaPreview.minTs)} ~{" "}
                      {formatDateTime(patinaPreview.maxTs)}
                    </div>
                  )}
                  {patinaPreview.anonymousRows > 0 && (
                    <div className="sm:col-span-2 text-amber-800/80 dark:text-amber-300/80">
                      注：源文件包含 {patinaPreview.anonymousRows.toLocaleString()} 条无应用名的匿名占位记录（anonymous_activity），将自动忽略。
                    </div>
                  )}
                  {patinaPreview.newCategories.length > 0 && (
                    <div className="sm:col-span-2">
                      将新建 {patinaPreview.newCategories.length} 个分类：
                      <span className="font-medium">
                        {patinaPreview.newCategories.join("、")}
                      </span>
                    </div>
                  )}
                </div>

                <div className="mt-3 flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    disabled={patinaImporting || patinaPreview.importableSegments === 0}
                    onClick={() => void handleExecutePatinaImport()}
                    className="rounded-lg bg-amber-600 px-4 py-1.5 text-xs font-semibold text-white shadow-xs transition hover:bg-amber-700 disabled:opacity-50"
                  >
                    {patinaImporting
                      ? "正在导入..."
                      : patinaPreview.importableSegments === 0
                        ? "无可新增记录"
                        : "确认导入到 TimeTrace"}
                  </button>
                  <button
                    type="button"
                    disabled={patinaImporting}
                    onClick={() => {
                      setPatinaPreview(null);
                      setPatinaPath("");
                    }}
                    className="rounded-lg border border-amber-300 bg-white px-3 py-1.5 text-xs text-amber-900 hover:bg-amber-50 dark:border-amber-800 dark:bg-slate-900 dark:text-amber-200 dark:hover:bg-slate-800"
                  >
                    取消
                  </button>
                </div>
              </div>
            )}

            {patinaResult && (
              <div className="mt-3 rounded-xl border border-emerald-200 bg-emerald-50/70 p-3.5 text-xs text-emerald-900 dark:border-emerald-900/60 dark:bg-emerald-950/30 dark:text-emerald-200">
                <div className="font-semibold">
                  导入成功：已写入 {patinaResult.importedSegments.toLocaleString()} 条记录（
                  {formatDuration(patinaResult.importedDurationSeconds)}）
                </div>
                <div className="mt-1 text-emerald-800/90 dark:text-emerald-300/90">
                  新建应用 {patinaResult.createdApps} 个 · 新建分类 {patinaResult.createdCategories}{" "}
                  个 · 跳过重叠/重复 {patinaResult.skippedOverlappingOrDuplicate.toLocaleString()} 条
                  · 跳过不足 1 秒/无效 {patinaResult.skippedShortOrInvalid.toLocaleString()} 条
                </div>
              </div>
            )}
          </div>
        </div>
      </section>

      {/* Mobile Companion Sync */}
      <MobileSyncSection onDataReloaded={onDataReloaded} onNotify={onNotify} />

      {/* 6. Quit App */}
      <section className="rounded-2xl border border-slate-200 bg-white p-5 shadow-xs dark:border-slate-800 dark:bg-slate-900">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              退出 TimeTrace
            </h3>
            <p className="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
              安全落盘当前正在记录的片段并彻底终止后台采集服务
            </p>
          </div>
          {confirmQuit ? (
            <div className="flex items-center gap-2">
              <span className="text-xs text-rose-600 dark:text-rose-400">确定彻底退出吗？</span>
              <button
                type="button"
                onClick={() => void handleQuit()}
                className="rounded-lg bg-rose-600 px-3.5 py-2 text-xs font-medium text-white hover:bg-rose-700"
              >
                确认退出
              </button>
              <button
                type="button"
                onClick={() => setConfirmQuit(false)}
                className="rounded-lg border border-slate-200 px-3 py-2 text-xs text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:text-slate-300"
              >
                取消
              </button>
            </div>
          ) : (
            <button
              type="button"
              onClick={() => setConfirmQuit(true)}
              className="inline-flex items-center gap-1.5 rounded-lg border border-rose-200 bg-rose-50 px-3.5 py-2 text-xs font-medium text-rose-700 hover:bg-rose-100 dark:border-rose-900/60 dark:bg-rose-950/30 dark:text-rose-300 dark:hover:bg-rose-900/50"
            >
              <Power className="h-3.5 w-3.5" />
              彻底退出程序
            </button>
          )}
        </div>
      </section>

      {/* Migration Confirmation Modal */}
      {migrateCheck && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-xs">
          <div className="w-full max-w-md rounded-2xl border border-slate-200 bg-white p-6 shadow-xl dark:border-slate-800 dark:bg-slate-900">
            <h4 className="text-base font-bold text-slate-900 dark:text-slate-100">
              {migrateCheck.hasExistingDb ? "目标目录已存在历史数据库" : "确认迁移数据目录"}
            </h4>
            <p className="mt-2 break-all rounded-lg bg-slate-50 px-3 py-2 font-mono text-xs text-slate-700 dark:bg-slate-800 dark:text-slate-300">
              {migrateCheck.targetDir}
            </p>
            {migrateCheck.hasExistingDb ? (
              <p className="mt-3 text-xs leading-relaxed text-slate-600 dark:text-slate-400">
                检测到目标目录中已存在 <code className="font-mono">timetrace.db</code>
                。请选择是直接加载目标目录的历史数据，还是用当前正在使用的数据库覆盖它：
              </p>
            ) : (
              <p className="mt-3 text-xs leading-relaxed text-slate-600 dark:text-slate-400">
                系统将先执行安全落盘与 WAL Checkpoint，再将数据库迁移至新目录并更新引导配置。
              </p>
            )}
            <div className="mt-5 flex flex-col gap-2">
              {migrateCheck.hasExistingDb ? (
                <>
                  <button
                    type="button"
                    disabled={migrating}
                    onClick={() => void handleConfirmMigrate("load_existing")}
                    className="w-full rounded-lg bg-indigo-600 px-4 py-2 text-xs font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
                  >
                    {migrating ? "正在切换..." : "加载目标目录已有数据（保留原目录备份）"}
                  </button>
                  <button
                    type="button"
                    disabled={migrating}
                    onClick={() => void handleConfirmMigrate("overwrite")}
                    className="w-full rounded-lg bg-rose-600 px-4 py-2 text-xs font-medium text-white hover:bg-rose-700 disabled:opacity-50"
                  >
                    {migrating ? "正在覆盖..." : "用当前数据覆盖目标目录"}
                  </button>
                </>
              ) : (
                <button
                  type="button"
                  disabled={migrating}
                  onClick={() => void handleConfirmMigrate("move")}
                  className="w-full rounded-lg bg-indigo-600 px-4 py-2 text-xs font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
                >
                  {migrating ? "正在迁移..." : "确认迁移数据"}
                </button>
              )}
              <button
                type="button"
                disabled={migrating}
                onClick={() => setMigrateCheck(null)}
                className="w-full rounded-lg border border-slate-200 px-4 py-2 text-xs font-medium text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800"
              >
                取消
              </button>
            </div>
          </div>
        </div>
      )}
      {/* Restore Backup Confirmation Modal */}
      {restoreTarget && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-xs">
          <div className="w-full max-w-md rounded-2xl border border-slate-200 bg-white p-6 shadow-xl dark:border-slate-800 dark:bg-slate-900">
            <div className="flex items-start gap-2.5">
              <AlertTriangle className="mt-0.5 h-5 w-5 shrink-0 text-amber-500" />
              <div>
                <h4 className="text-base font-bold text-slate-900 dark:text-slate-100">
                  确认恢复此备份快照？
                </h4>
                <p className="mt-1 text-xs text-slate-500 dark:text-slate-400">
                  恢复操作将用选定快照覆盖当前数据库中的全部记录、分类与设置。
                </p>
              </div>
            </div>
            <div className="mt-4 rounded-xl bg-slate-50 p-3 text-xs dark:bg-slate-800/70">
              <div className="flex flex-wrap items-center gap-1.5">
                <span
                  className={`inline-flex items-center rounded-md border px-1.5 py-0.5 text-[10px] font-medium ${BACKUP_KIND_META[restoreTarget.kind].badgeClass}`}
                >
                  {BACKUP_KIND_META[restoreTarget.kind].label}
                </span>
                {restoreTarget.versionTag && (
                  <span className="inline-flex items-center rounded-md bg-slate-200/70 px-1.5 py-0.5 text-[10px] font-medium text-slate-700 dark:bg-slate-700 dark:text-slate-200">
                    {restoreTarget.versionTag}
                  </span>
                )}
              </div>
              <div className="mt-1.5 break-all font-mono text-xs text-slate-800 dark:text-slate-200">
                {restoreTarget.fileName}
              </div>
              <div className="mt-1 text-[11px] text-slate-500 dark:text-slate-400">
                创建时间：{formatDateTime(restoreTarget.createdTs)} · 大小：
                {formatBytes(restoreTarget.sizeBytes)}
              </div>
            </div>
            <p className="mt-3 rounded-lg border border-sky-200 bg-sky-50/70 px-3 py-2 text-[11px] leading-relaxed text-sky-800 dark:border-sky-900/60 dark:bg-sky-950/30 dark:text-sky-200">
              安全提示：在覆盖之前，系统会自动为当前数据库创建一份「恢复前保护」快照，方便随时回退。
            </p>
            <div className="mt-5 flex items-center justify-end gap-2">
              <button
                type="button"
                disabled={restoringBackup}
                onClick={() => setRestoreTarget(null)}
                className="rounded-lg border border-slate-200 px-4 py-2 text-xs font-medium text-slate-600 hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800"
              >
                取消
              </button>
              <button
                type="button"
                disabled={restoringBackup}
                onClick={() => void handleConfirmRestore()}
                className="rounded-lg bg-amber-600 px-4 py-2 text-xs font-semibold text-white hover:bg-amber-700 disabled:opacity-50"
              >
                {restoringBackup ? "正在恢复..." : "确认恢复快照"}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
