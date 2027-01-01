import { useEffect, useMemo, useState } from "react";
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  Clock,
  FileCode2,
  FolderPlus,
  Plus,
  Search,
  X,
} from "lucide-react";
import { api } from "../api";
import { AppIcon } from "./AppIcon";
import type {
  AppInfo,
  Category,
  ConflictMode,
  ExeInspectResult,
  ManualSegmentPreview,
  TimelineSegment,
} from "../types";
import {
  formatDuration,
  getDayRange,
  parseDateTimeLocal,
  toDateInputValue,
  toDateTimeLocalValue,
} from "../utils/time";

interface ManualRecordModalProps {
  open: boolean;
  mode: "create" | "edit";
  defaultDateStr: string;
  initialStartTs?: number;
  initialEndTs?: number;
  editingSegment?: TimelineSegment | null;
  onClose: () => void;
  onSaved: (message: string) => void;
  onNotify: (msg: string, type?: "info" | "error") => void;
}

const DURATION_PRESETS = [
  { label: "15分钟", minutes: 15 },
  { label: "30分钟", minutes: 30 },
  { label: "1小时", minutes: 60 },
  { label: "2小时", minutes: 120 },
];

export function ManualRecordModal({
  open,
  mode,
  defaultDateStr,
  initialStartTs,
  initialEndTs,
  editingSegment,
  onClose,
  onSaved,
  onNotify,
}: ManualRecordModalProps) {
  const [apps, setApps] = useState<AppInfo[]>([]);
  const [categories, setCategories] = useState<Category[]>([]);
  const [loadingMeta, setLoadingMeta] = useState(false);

  const [appSearch, setAppSearch] = useState("");
  const [selectedAppId, setSelectedAppId] = useState<number | null>(null);

  // Inline custom project/app creation state
  const [creatingCustom, setCreatingCustom] = useState(false);
  const [customName, setCustomName] = useState("");
  const [customCategoryId, setCustomCategoryId] = useState<number>(1);
  const [exeInspect, setExeInspect] = useState<ExeInspectResult | null>(null);
  const [inspectingExe, setInspectingExe] = useState(false);
  const [creatingAppBusy, setCreatingAppBusy] = useState(false);

  // Time & duration state
  const [startValue, setStartValue] = useState("");
  const [endValue, setEndValue] = useState("");
  const [durHours, setDurHours] = useState("0");
  const [durMinutes, setDurMinutes] = useState("30");

  // Note & conflict state
  const [note, setNote] = useState("");
  const [conflictMode, setConflictMode] = useState<ConflictMode>("fill_gaps");
  const [preview, setPreview] = useState<ManualSegmentPreview | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const syncDurationFields = (startTs: number, endTs: number) => {
    const diff = Math.max(0, endTs - startTs);
    const totalMins = Math.floor(diff / 60);
    setDurHours(String(Math.floor(totalMins / 60)));
    setDurMinutes(String(totalMins % 60));
  };

  // Initialize state whenever modal opens
  useEffect(() => {
    if (!open) return;
    let active = true;

    const nowSec = Math.floor(Date.now() / 1000);
    const todayStr = toDateInputValue(new Date());

    setAppSearch("");
    setCreatingCustom(false);
    setCustomName("");
    setExeInspect(null);
    setConflictMode("fill_gaps");
    setPreview(null);
    setPreviewError(null);

    if (mode === "edit" && editingSegment) {
      setSelectedAppId(editingSegment.appId);
      setStartValue(toDateTimeLocalValue(editingSegment.rawStartTs));
      setEndValue(toDateTimeLocalValue(editingSegment.rawEndTs));
      syncDurationFields(editingSegment.rawStartTs, editingSegment.rawEndTs);
      setNote(editingSegment.note ?? "");
    } else {
      setSelectedAppId(null);
      setNote("");
      const { startTs: dayStart } = getDayRange(defaultDateStr);
      let initStart: number;
      let initEnd: number;

      if (initialStartTs !== undefined && initialEndTs !== undefined) {
        initEnd = Math.min(initialEndTs, nowSec);
        initStart = initialStartTs;
        if (initStart >= initEnd) {
          initStart = Math.max(dayStart, initEnd - 1800);
        }
      } else if (defaultDateStr === todayStr) {
        initEnd = nowSec;
        initStart = Math.max(dayStart, nowSec - 1800);
      } else {
        const candidateEnd = dayStart + 13 * 3600;
        initEnd = Math.min(candidateEnd, nowSec);
        initStart = Math.min(dayStart + 12 * 3600, Math.max(dayStart, initEnd - 3600));
      }

      if (initEnd <= initStart) {
        initEnd = nowSec;
        initStart = Math.max(0, initEnd - 60);
      }
      setStartValue(toDateTimeLocalValue(initStart));
      setEndValue(toDateTimeLocalValue(initEnd));
      syncDurationFields(initStart, initEnd);
    }

    setLoadingMeta(true);
    void Promise.all([api.listApps(false, "local"), api.listCategories("local")])
      .then(([appList, catList]) => {
        if (!active) return;
        setApps(appList);
        setCategories(catList);
        const preferredCat = catList.find((c) => !c.isSystem) ?? catList[0];
        if (preferredCat) {
          setCustomCategoryId(preferredCat.id);
        }
      })
      .catch((err) => {
        if (active) onNotify(`加载应用或分类列表失败：${String(err)}`, "error");
      })
      .finally(() => {
        if (active) setLoadingMeta(false);
      });

    return () => {
      active = false;
    };
  }, [
    open,
    mode,
    defaultDateStr,
    initialStartTs,
    initialEndTs,
    editingSegment,
    onNotify,
  ]);

  const parsedStartTs = useMemo(() => parseDateTimeLocal(startValue), [startValue]);
  const parsedEndTs = useMemo(() => parseDateTimeLocal(endValue), [endValue]);

  const timeValidationError = useMemo(() => {
    if (parsedStartTs === null || parsedEndTs === null) {
      return "请填写有效的开始时间与结束时间";
    }
    if (parsedEndTs <= parsedStartTs) {
      return "结束时间必须晚于开始时间";
    }
    const nowSec = Math.floor(Date.now() / 1000);
    if (parsedEndTs > nowSec) {
      return "结束时间不能晚于当前时刻";
    }
    return null;
  }, [parsedStartTs, parsedEndTs]);

  // Debounced overlap preview
  useEffect(() => {
    if (!open || timeValidationError || parsedStartTs === null || parsedEndTs === null) {
      setPreview(null);
      setPreviewError(null);
      setPreviewLoading(false);
      return;
    }

    let active = true;
    setPreviewLoading(true);
    const excludeId = mode === "edit" && editingSegment ? editingSegment.id : null;
    const timer = window.setTimeout(() => {
      void api
        .previewManualSegment(parsedStartTs, parsedEndTs, excludeId)
        .then((res) => {
          if (!active) return;
          setPreview(res);
          setPreviewError(null);
        })
        .catch((err) => {
          if (!active) return;
          setPreview(null);
          setPreviewError(String(err));
        })
        .finally(() => {
          if (active) setPreviewLoading(false);
        });
    }, 150);

    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [open, mode, editingSegment, parsedStartTs, parsedEndTs, timeValidationError]);

  const filteredApps = useMemo(() => {
    const q = appSearch.trim().toLowerCase();
    if (!q) return apps;
    return apps.filter(
      (a) =>
        a.effectiveName.toLowerCase().includes(q) ||
        a.exeName.toLowerCase().includes(q) ||
        a.appKey.toLowerCase().includes(q) ||
        a.categoryName.toLowerCase().includes(q),
    );
  }, [apps, appSearch]);

  const selectedApp = useMemo(
    () => apps.find((a) => a.id === selectedAppId) ?? null,
    [apps, selectedAppId],
  );

  if (!open) return null;

  const handleStartChange = (nextVal: string) => {
    setStartValue(nextVal);
    const s = parseDateTimeLocal(nextVal);
    const e = parseDateTimeLocal(endValue);
    if (s !== null && e !== null && e > s) {
      syncDurationFields(s, e);
    }
  };

  const handleEndChange = (nextVal: string) => {
    setEndValue(nextVal);
    const s = parseDateTimeLocal(startValue);
    const e = parseDateTimeLocal(nextVal);
    if (s !== null && e !== null && e > s) {
      syncDurationFields(s, e);
    }
  };

  const applyDurationMinutes = (hoursVal: number, minsVal: number) => {
    const totalSeconds = Math.max(60, Math.round(hoursVal * 3600 + minsVal * 60));
    const s = parsedStartTs ?? Math.floor(Date.now() / 1000) - totalSeconds;
    const nextEnd = s + totalSeconds;
    setStartValue(toDateTimeLocalValue(s));
    setEndValue(toDateTimeLocalValue(nextEnd));
  };

  const handleHoursChange = (raw: string) => {
    setDurHours(raw);
    const h = Number(raw);
    const m = Number(durMinutes);
    if (Number.isFinite(h) && h >= 0 && Number.isFinite(m) && m >= 0 && h * 60 + m > 0) {
      applyDurationMinutes(h, m);
    }
  };

  const handleMinutesChange = (raw: string) => {
    setDurMinutes(raw);
    const h = Number(durHours);
    const m = Number(raw);
    if (Number.isFinite(h) && h >= 0 && Number.isFinite(m) && m >= 0 && h * 60 + m > 0) {
      applyDurationMinutes(h, m);
    }
  };

  const handleQuickPreset = (totalMinutes: number) => {
    const h = Math.floor(totalMinutes / 60);
    const m = totalMinutes % 60;
    setDurHours(String(h));
    setDurMinutes(String(m));
    applyDurationMinutes(h, m);
  };

  const handleSetEndNow = () => {
    const nowSec = Math.floor(Date.now() / 1000);
    setEndValue(toDateTimeLocalValue(nowSec));
    if (parsedStartTs !== null && nowSec > parsedStartTs) {
      syncDurationFields(parsedStartTs, nowSec);
    }
  };

  const handlePickExe = async () => {
    try {
      const path = await api.pickExeFile();
      if (!path) return;
      setInspectingExe(true);
      const info = await api.inspectExeFile(path);
      setExeInspect(info);
      if (!customName.trim()) {
        setCustomName(info.displayName);
      }
      if (info.existingCategoryId !== null) {
        setCustomCategoryId(info.existingCategoryId);
      }
    } catch (err) {
      onNotify(`读取可执行文件失败：${String(err)}`, "error");
    } finally {
      setInspectingExe(false);
    }
  };

  const handleUseExistingInspected = async () => {
    if (!exeInspect?.existingAppId) return;
    const existingInList = apps.find((a) => a.id === exeInspect.existingAppId);
    if (!existingInList) {
      try {
        const refreshed = await api.listApps(false, "local");
        setApps(refreshed);
      } catch {
        // ignore refresh failure
      }
    }
    setSelectedAppId(exeInspect.existingAppId);
    setCreatingCustom(false);
    setExeInspect(null);
    setCustomName("");
  };

  const handleCreateCustomApp = async () => {
    const trimmed = customName.trim();
    if (!trimmed) {
      onNotify("请输入项目或应用名称", "error");
      return;
    }
    setCreatingAppBusy(true);
    try {
      const created = await api.createCustomApp({
        name: trimmed,
        categoryId: customCategoryId,
        exePath: exeInspect?.exePath ?? null,
        exeName: exeInspect?.exeName ?? null,
        iconBase64: exeInspect?.iconBase64 ?? null,
      });
      setApps((prev) => {
        const withoutDup = prev.filter((a) => a.id !== created.id);
        return [created, ...withoutDup];
      });
      setSelectedAppId(created.id);
      setCreatingCustom(false);
      setCustomName("");
      setExeInspect(null);
      onNotify(`已创建并选中「${created.effectiveName}」`);
    } catch (err) {
      onNotify(`创建项目失败：${String(err)}`, "error");
    } finally {
      setCreatingAppBusy(false);
    }
  };

  const noFillableGap =
    conflictMode === "fill_gaps" && preview !== null && preview.fillableSeconds === 0;

  const canSubmit =
    !saving &&
    !previewLoading &&
    selectedAppId !== null &&
    parsedStartTs !== null &&
    parsedEndTs !== null &&
    !timeValidationError &&
    !previewError &&
    !noFillableGap;

  const handleSubmit = async () => {
    if (!canSubmit || selectedAppId === null || parsedStartTs === null || parsedEndTs === null) {
      return;
    }
    setSaving(true);
    try {
      const appName = selectedApp?.effectiveName ?? "所选项目";
      if (mode === "edit" && editingSegment) {
        const res = await api.updateManualSegment({
          segmentId: editingSegment.id,
          appId: selectedAppId,
          startTs: parsedStartTs,
          endTs: parsedEndTs,
          note: note.trim() || null,
          conflictMode,
        });
        onSaved(
          `已更新「${appName}」的手动记录（${formatDuration(res.insertedSeconds)}）`,
        );
      } else {
        const res = await api.addManualSegment({
          appId: selectedAppId,
          startTs: parsedStartTs,
          endTs: parsedEndTs,
          note: note.trim() || null,
          conflictMode,
        });
        onSaved(
          res.insertedSegments > 1
            ? `已为「${appName}」写入 ${res.insertedSegments} 段空白记录（共 ${formatDuration(res.insertedSeconds)}）`
            : `已为「${appName}」补录 ${formatDuration(res.insertedSeconds)}`,
        );
      }
    } catch (err) {
      onNotify(`保存记录失败：${String(err)}`, "error");
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-xs">
      <div className="flex max-h-[92vh] w-full max-w-2xl flex-col rounded-xl border border-slate-200 bg-white shadow-xl dark:border-slate-700 dark:bg-slate-900">
        {/* Header */}
        <div className="flex items-center justify-between border-b border-slate-100 px-5 py-3.5 dark:border-slate-800">
          <div>
            <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
              {mode === "edit" ? "编辑手动记录" : "手动补录使用记录"}
            </h3>
            <p className="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
              {mode === "edit"
                ? "修改项目归属、起止时间或备注信息"
                : "补录漏记软件时段或离线活动，自动纳入统计与时间轴"}
            </p>
          </div>
          <button
            type="button"
            disabled={saving}
            onClick={onClose}
            className="inline-flex h-7 w-7 items-center justify-center rounded-md text-slate-400 hover:bg-slate-100 hover:text-slate-600 dark:hover:bg-slate-800 dark:hover:text-slate-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Body */}
        <div className="flex-1 space-y-4 overflow-y-auto p-5 text-xs">
          {/* Step 1: App / Custom Project Selection */}
          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <label className="font-semibold text-slate-800 dark:text-slate-100">
                1. 归属应用 / 自定义项目
                {selectedApp && (
                  <span className="ml-2 font-normal text-indigo-600 dark:text-indigo-400">
                    已选：{selectedApp.effectiveName}
                  </span>
                )}
              </label>
              <button
                type="button"
                onClick={() => setCreatingCustom((v) => !v)}
                className="inline-flex items-center gap-1 rounded-md border border-indigo-200 bg-indigo-50 px-2.5 py-1 text-[11px] font-medium text-indigo-700 hover:bg-indigo-100 dark:border-indigo-500/40 dark:bg-indigo-500/15 dark:text-indigo-300 dark:hover:bg-indigo-500/25"
              >
                <FolderPlus className="h-3.5 w-3.5" />
                {creatingCustom ? "返回列表选择" : "新建自定义项目/应用"}
              </button>
            </div>

            {creatingCustom ? (
              <div className="space-y-3 rounded-lg border border-indigo-200 bg-indigo-50/40 p-3.5 dark:border-indigo-500/30 dark:bg-indigo-500/10">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="font-medium text-slate-700 dark:text-slate-200">
                    快速新建项目（可选关联本地 .exe 自动提取图标）
                  </span>
                  <button
                    type="button"
                    disabled={inspectingExe || creatingAppBusy}
                    onClick={() => void handlePickExe()}
                    className="inline-flex items-center gap-1.5 rounded-md border border-slate-200 bg-white px-2.5 py-1 text-[11px] font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200 dark:hover:bg-slate-800"
                  >
                    <FileCode2 className="h-3.5 w-3.5 text-indigo-500" />
                    {inspectingExe ? "读取中..." : "选择本地 .exe 提取图标"}
                  </button>
                </div>

                {exeInspect && (
                  <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 bg-white px-3 py-2 dark:border-slate-700 dark:bg-slate-900">
                    <div className="flex min-w-0 items-center gap-2.5">
                      <AppIcon
                        iconBase64={exeInspect.iconBase64}
                        name={exeInspect.displayName}
                        color="#6366f1"
                        size={26}
                      />
                      <div className="min-w-0">
                        <div className="truncate font-medium text-slate-800 dark:text-slate-100">
                          {exeInspect.displayName}
                        </div>
                        <div className="truncate font-mono text-[11px] text-slate-400">
                          {exeInspect.exeName}
                        </div>
                      </div>
                    </div>
                    <div className="flex items-center gap-2">
                      {exeInspect.existingAppId !== null && (
                        <button
                          type="button"
                          onClick={() => void handleUseExistingInspected()}
                          className="rounded-md bg-emerald-600 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-emerald-700"
                        >
                          已有「{exeInspect.existingAppName}」，直接选用
                        </button>
                      )}
                      <button
                        type="button"
                        onClick={() => setExeInspect(null)}
                        className="text-slate-400 hover:text-slate-600 dark:hover:text-slate-200"
                        title="清除关联 .exe"
                      >
                        <X className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  </div>
                )}

                <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-12">
                  <div className="sm:col-span-7">
                    <label className="mb-1 block text-[11px] text-slate-500 dark:text-slate-400">
                      项目 / 应用名称
                    </label>
                    <input
                      type="text"
                      placeholder="例如：纸质书阅读、Switch 主机游戏、Figma..."
                      value={customName}
                      onChange={(e) => setCustomName(e.target.value)}
                      className="h-8 w-full rounded-lg border border-slate-200 bg-white px-2.5 text-xs text-slate-800 placeholder:text-slate-400 focus:border-indigo-400 focus:outline-none dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
                    />
                  </div>
                  <div className="sm:col-span-5">
                    <label className="mb-1 block text-[11px] text-slate-500 dark:text-slate-400">
                      所属分类
                    </label>
                    <select
                      value={customCategoryId}
                      onChange={(e) => setCustomCategoryId(Number(e.target.value))}
                      className="h-8 w-full rounded-lg border border-slate-200 bg-white px-2 text-xs text-slate-800 focus:border-indigo-400 focus:outline-none dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
                    >
                      {categories.map((cat) => (
                        <option key={cat.id} value={cat.id}>
                          {cat.name}
                        </option>
                      ))}
                    </select>
                  </div>
                </div>

                <div className="flex justify-end">
                  <button
                    type="button"
                    disabled={creatingAppBusy || !customName.trim()}
                    onClick={() => void handleCreateCustomApp()}
                    className="inline-flex h-8 items-center gap-1 rounded-lg bg-indigo-600 px-3 font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
                  >
                    <Plus className="h-3.5 w-3.5" />
                    {creatingAppBusy ? "创建中..." : "创建并选中"}
                  </button>
                </div>
              </div>
            ) : (
              <div>
                <div className="relative mb-2">
                  <Search className="pointer-events-none absolute top-1/2 left-3 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
                  <input
                    type="text"
                    placeholder="搜索应用名称、进程名或分类..."
                    value={appSearch}
                    onChange={(e) => setAppSearch(e.target.value)}
                    className="h-8 w-full rounded-lg border border-slate-200 bg-slate-50 pr-3 pl-8 text-xs text-slate-800 placeholder:text-slate-400 focus:border-indigo-400 focus:bg-white focus:outline-none dark:border-slate-700 dark:bg-slate-950 dark:text-slate-100 dark:focus:bg-slate-900"
                  />
                </div>
                <div className="max-h-40 divide-y divide-slate-100 overflow-y-auto rounded-lg border border-slate-200 dark:divide-slate-800 dark:border-slate-800">
                  {loadingMeta ? (
                    <div className="py-6 text-center text-slate-400">正在加载应用列表...</div>
                  ) : filteredApps.length === 0 ? (
                    <div className="py-6 text-center text-slate-400">
                      未找到匹配应用，可点击右上角「新建自定义项目/应用」
                    </div>
                  ) : (
                    filteredApps.map((app) => {
                      const isSelected = selectedAppId === app.id;
                      const isManualItem = app.appKey.startsWith("manual:");
                      return (
                        <button
                          key={app.id}
                          type="button"
                          onClick={() => setSelectedAppId(app.id)}
                          className={`flex w-full items-center justify-between px-3 py-2 text-left transition-colors ${
                            isSelected
                              ? "bg-indigo-50 dark:bg-indigo-500/20"
                              : "hover:bg-slate-50 dark:hover:bg-slate-800/50"
                          }`}
                        >
                          <div className="flex min-w-0 items-center gap-2.5">
                            <AppIcon
                              iconBase64={app.iconBase64}
                              name={app.effectiveName}
                              color={app.categoryColor}
                              size={22}
                            />
                            <div className="min-w-0">
                              <div className="truncate font-medium text-slate-800 dark:text-slate-100">
                                {app.effectiveName}
                              </div>
                              <div className="truncate font-mono text-[11px] text-slate-400">
                                {isManualItem ? "自定义项目" : app.exeName}
                              </div>
                            </div>
                          </div>
                          <div className="flex shrink-0 items-center gap-2">
                            <span
                              className="rounded-full px-2 py-0.5 text-[10px] font-medium"
                              style={{
                                backgroundColor: `${app.categoryColor}20`,
                                color: app.categoryColor,
                              }}
                            >
                              {app.categoryName}
                            </span>
                            {isSelected && (
                              <Check className="h-4 w-4 text-indigo-600 dark:text-indigo-400" />
                            )}
                          </div>
                        </button>
                      );
                    })
                  )}
                </div>
              </div>
            )}
          </div>

          {/* Step 2: Time Range & Duration */}
          <div className="space-y-2.5 rounded-lg border border-slate-200 bg-slate-50/60 p-3.5 dark:border-slate-800 dark:bg-slate-950/50">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="flex items-center gap-1.5 font-semibold text-slate-800 dark:text-slate-100">
                <Clock className="h-3.5 w-3.5 text-indigo-500" />
                2. 起止时间与时长（支持跨午夜，不可晚于当前时刻）
              </span>
              <button
                type="button"
                onClick={handleSetEndNow}
                className="rounded-md border border-slate-200 bg-white px-2 py-0.5 text-[11px] font-medium text-slate-600 hover:bg-slate-100 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300 dark:hover:bg-slate-800"
              >
                结束设为现在
              </button>
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <div>
                <label className="mb-1 block text-[11px] text-slate-500 dark:text-slate-400">
                  开始时间
                </label>
                <input
                  type="datetime-local"
                  step="1"
                  value={startValue}
                  onChange={(e) => handleStartChange(e.target.value)}
                  className="h-8 w-full rounded-lg border border-slate-200 bg-white px-2.5 text-xs text-slate-800 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
                />
              </div>
              <div>
                <label className="mb-1 block text-[11px] text-slate-500 dark:text-slate-400">
                  结束时间
                </label>
                <input
                  type="datetime-local"
                  step="1"
                  value={endValue}
                  onChange={(e) => handleEndChange(e.target.value)}
                  className="h-8 w-full rounded-lg border border-slate-200 bg-white px-2.5 text-xs text-slate-800 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
                />
              </div>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-2 pt-0.5">
              <div className="flex items-center gap-1.5">
                <span className="text-[11px] text-slate-500 dark:text-slate-400">持续时长：</span>
                <input
                  type="number"
                  min={0}
                  max={240}
                  value={durHours}
                  onChange={(e) => handleHoursChange(e.target.value)}
                  className="h-7 w-14 rounded-md border border-slate-200 bg-white px-2 text-center text-xs text-slate-800 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
                />
                <span className="text-[11px] text-slate-500">小时</span>
                <input
                  type="number"
                  min={0}
                  max={59}
                  value={durMinutes}
                  onChange={(e) => handleMinutesChange(e.target.value)}
                  className="h-7 w-14 rounded-md border border-slate-200 bg-white px-2 text-center text-xs text-slate-800 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
                />
                <span className="text-[11px] text-slate-500">分钟</span>
              </div>

              <div className="flex flex-wrap items-center gap-1">
                {DURATION_PRESETS.map((preset) => (
                  <button
                    key={preset.minutes}
                    type="button"
                    onClick={() => handleQuickPreset(preset.minutes)}
                    className="rounded-md border border-slate-200 bg-white px-2 py-0.5 text-[11px] text-slate-600 hover:border-indigo-300 hover:text-indigo-600 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300 dark:hover:border-indigo-500/40 dark:hover:text-indigo-300"
                  >
                    {preset.label}
                  </button>
                ))}
              </div>
            </div>

            {timeValidationError && (
              <div className="flex items-center gap-1.5 rounded-md bg-rose-50 px-2.5 py-1.5 text-[11px] text-rose-700 dark:bg-rose-500/15 dark:text-rose-300">
                <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                {timeValidationError}
              </div>
            )}
          </div>

          {/* Step 3: Overlap Detection & Strategy */}
          {!timeValidationError && (
            <div>
              {previewLoading ? (
                <div className="rounded-lg border border-slate-200 px-3 py-2 text-[11px] text-slate-400 dark:border-slate-800">
                  正在检查时间段重叠情况...
                </div>
              ) : previewError ? (
                <div className="flex items-center gap-1.5 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-[11px] text-rose-700 dark:border-rose-500/40 dark:bg-rose-500/15 dark:text-rose-300">
                  <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                  {previewError}
                </div>
              ) : preview && preview.overlappingSegments > 0 ? (
                <div className="space-y-2 rounded-lg border border-amber-200 bg-amber-50/70 p-3 dark:border-amber-500/40 dark:bg-amber-500/10">
                  <div className="flex items-start gap-2 text-amber-800 dark:text-amber-200">
                    <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-600 dark:text-amber-400" />
                    <div>
                      <div className="font-semibold">
                        检测到与 {preview.overlappingSegments} 条已有记录重叠（重叠时长{" "}
                        {formatDuration(preview.overlappingSeconds)}）
                      </div>
                      <div className="mt-0.5 text-[11px] text-amber-700/90 dark:text-amber-300/90">
                        {preview.fillableSeconds > 0
                          ? `区间内仍有 ${preview.gapCount} 段空白可填（共 ${formatDuration(preview.fillableSeconds)}）`
                          : "该时间段已被已有记录完全占满，无空白时段可填充"}
                      </div>
                    </div>
                  </div>

                  <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    <label
                      className={`flex cursor-pointer items-start gap-2 rounded-lg border p-2.5 transition ${
                        conflictMode === "fill_gaps"
                          ? "border-indigo-400 bg-white dark:border-indigo-500 dark:bg-slate-900"
                          : "border-amber-200/80 bg-white/60 dark:border-slate-700 dark:bg-slate-900/50"
                      }`}
                    >
                      <input
                        type="radio"
                        name="conflictMode"
                        checked={conflictMode === "fill_gaps"}
                        onChange={() => setConflictMode("fill_gaps")}
                        className="mt-0.5 text-indigo-600"
                      />
                      <div>
                        <div className="font-medium text-slate-800 dark:text-slate-100">
                          仅填充空白时段（默认）
                        </div>
                        <div className="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400">
                          {preview.fillableSeconds > 0
                            ? `保留旧记录，写入 ${formatDuration(preview.fillableSeconds)}`
                            : "当前无空白时段，无法写入"}
                        </div>
                      </div>
                    </label>

                    <label
                      className={`flex cursor-pointer items-start gap-2 rounded-lg border p-2.5 transition ${
                        conflictMode === "overwrite"
                          ? "border-rose-400 bg-white dark:border-rose-500 dark:bg-slate-900"
                          : "border-amber-200/80 bg-white/60 dark:border-slate-700 dark:bg-slate-900/50"
                      }`}
                    >
                      <input
                        type="radio"
                        name="conflictMode"
                        checked={conflictMode === "overwrite"}
                        onChange={() => setConflictMode("overwrite")}
                        className="mt-0.5 text-rose-600"
                      />
                      <div>
                        <div className="font-medium text-slate-800 dark:text-slate-100">
                          覆盖已有记录
                        </div>
                        <div className="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400">
                          删除 {preview.deletedSegments} 条、裁剪 {preview.trimmedSegments} 条、劈分{" "}
                          {preview.splitSegments} 条，完整写入 {formatDuration(preview.requestedSeconds)}
                        </div>
                      </div>
                    </label>
                  </div>
                </div>
              ) : preview ? (
                <div className="flex items-center gap-2 rounded-lg border border-emerald-200 bg-emerald-50/70 px-3 py-2 text-[11px] text-emerald-700 dark:border-emerald-500/30 dark:bg-emerald-500/10 dark:text-emerald-300">
                  <CheckCircle2 className="h-4 w-4 shrink-0" />
                  <span>
                    无时间冲突，将写入 {formatDuration(preview.requestedSeconds)} 的记录
                  </span>
                </div>
              ) : null}
            </div>
          )}

          {/* Step 4: Optional Note */}
          <div>
            <label className="mb-1 block font-semibold text-slate-800 dark:text-slate-100">
              3. 备注（可选）
            </label>
            <input
              type="text"
              maxLength={200}
              placeholder="例如：阅读《代码整洁之道》、Switch 游玩、线下会议讨论..."
              value={note}
              onChange={(e) => setNote(e.target.value)}
              className="h-8 w-full rounded-lg border border-slate-200 bg-white px-3 text-xs text-slate-800 placeholder:text-slate-400 focus:border-indigo-400 focus:outline-none dark:border-slate-700 dark:bg-slate-950 dark:text-slate-100"
            />
          </div>
        </div>

        {/* Footer */}
        <div className="flex items-center justify-end gap-2 border-t border-slate-100 px-5 py-3 dark:border-slate-800">
          <button
            type="button"
            disabled={saving}
            onClick={onClose}
            className="h-8 rounded-lg border border-slate-200 px-3 text-xs font-medium text-slate-600 hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800"
          >
            取消
          </button>
          <button
            type="button"
            disabled={!canSubmit}
            onClick={() => void handleSubmit()}
            className="inline-flex h-8 items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 text-xs font-medium text-white hover:bg-indigo-700 disabled:cursor-not-allowed disabled:opacity-50"
          >
            <Check className="h-3.5 w-3.5" />
            {saving ? "保存中..." : mode === "edit" ? "保存修改" : "确认补录"}
          </button>
        </div>
      </div>
    </div>
  );
}
