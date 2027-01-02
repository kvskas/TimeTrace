import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Check,
  Edit3,
  EyeOff,
  FolderPlus,
  Layers,
  RefreshCw,
  RotateCcw,
  Search,
  Tag,
  Trash2,
  X,
} from "lucide-react";
import { api } from "../api";
import { AppIcon } from "../components/AppIcon";
import type { AppInfo, Category, DeviceInfo } from "../types";
import { formatDuration } from "../utils/time";
import { useRememberedDeviceId } from "../utils/deviceSelection";

interface CategoriesPageProps {
  onNotify: (msg: string, type?: "info" | "error") => void;
}

const PRESET_COLORS = [
  "#6366f1",
  "#10b981",
  "#f59e0b",
  "#ec4899",
  "#06b6d4",
  "#8b5cf6",
  "#ef4444",
  "#14b8a6",
  "#f97316",
  "#3b82f6",
  "#84cc16",
  "#64748b",
];

export function CategoriesPage({ onNotify }: CategoriesPageProps) {
  const [categories, setCategories] = useState<Category[]>([]);
  const [apps, setApps] = useState<AppInfo[]>([]);
  const [devices, setDevices] = useState<DeviceInfo[]>([]);
  const [selectedDeviceId, setSelectedDeviceId] = useRememberedDeviceId("categories");
  const [loading, setLoading] = useState(false);

  // Filter: "all" | categoryId
  const [selectedCatFilter, setSelectedCatFilter] = useState<"all" | number>("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [showIgnored, setShowIgnored] = useState(false);

  // Batch selection
  const [selectedAppIds, setSelectedAppIds] = useState<Set<number>>(new Set());
  const [batchTargetCatId, setBatchTargetCatId] = useState<number>(1);

  // Create/Edit category modal state
  const [catFormOpen, setCatFormOpen] = useState(false);
  const [editingCat, setEditingCat] = useState<Category | null>(null);
  const [catName, setCatName] = useState("");
  const [catColor, setCatColor] = useState(PRESET_COLORS[0]);
  const [catPlatform, setCatPlatform] = useState<"windows" | "android">("windows");
  const [submittingCat, setSubmittingCat] = useState(false);

  // Inline alias editing
  const [editingAliasAppId, setEditingAliasAppId] = useState<number | null>(null);
  const [aliasDraft, setAliasDraft] = useState("");

  const loadReqIdRef = useRef(0);
  const loadData = useCallback(async () => {
    const reqId = ++loadReqIdRef.current;
    setLoading(true);
    try {
      const [catList, appList, devList] = await Promise.all([
        api.listCategories(selectedDeviceId),
        api.listApps(true, selectedDeviceId),
        api.listDevices(),
      ]);
      if (reqId !== loadReqIdRef.current) return;
      setCategories(catList);
      setApps(appList);
      setDevices(devList);
      if (devList.length > 0 && selectedDeviceId !== "all" && !devList.some((d) => d.id === selectedDeviceId)) {
        setSelectedDeviceId("all");
      }
    } catch (err) {
      if (reqId !== loadReqIdRef.current) return;
      onNotify(`加载分类数据失败: ${String(err)}`, "error");
    } finally {
      if (reqId === loadReqIdRef.current) {
        setLoading(false);
      }
    }
  }, [onNotify, selectedDeviceId]);

  useEffect(() => {
    void loadData();
  }, [loadData]);

  useEffect(() => {
    setSelectedAppIds(new Set());
    setSelectedCatFilter("all");
  }, [selectedDeviceId]);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | null = null;
    void api.onDeviceSyncCompleted(() => {
      void loadData();
    }).then((fn) => {
      if (active) unlisten = fn;
      else fn();
    });
    return () => {
      active = false;
      if (unlisten) unlisten();
    };
  }, [loadData]);

  const uncategorizedCat = useMemo(
    () => categories.find((c) => c.isSystem) ?? categories[0] ?? null,
    [categories],
  );

  const categoryAppCounts = useMemo(() => {
    const counts = new Map<number, number>();
    for (const a of apps) {
      if (!showIgnored && a.isIgnored) continue;
      counts.set(a.categoryId, (counts.get(a.categoryId) ?? 0) + 1);
    }
    return counts;
  }, [apps, showIgnored]);

  const visibleApps = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return apps.filter((a) => {
      if (!showIgnored && a.isIgnored) return false;
      if (selectedCatFilter !== "all" && a.categoryId !== selectedCatFilter) return false;
      if (q) {
        const hay = `${a.effectiveName} ${a.displayName} ${a.exeName} ${a.appKey}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [apps, searchQuery, selectedCatFilter, showIgnored]);

  const toggleSelectApp = (appId: number) => {
    setSelectedAppIds((prev) => {
      const next = new Set(prev);
      if (next.has(appId)) next.delete(appId);
      else next.add(appId);
      return next;
    });
  };

  const toggleSelectAllVisible = () => {
    const visibleIds = visibleApps.map((a) => a.id);
    const allSelected = visibleIds.length > 0 && visibleIds.every((id) => selectedAppIds.has(id));
    if (allSelected) {
      setSelectedAppIds((prev) => {
        const next = new Set(prev);
        for (const id of visibleIds) next.delete(id);
        return next;
      });
    } else {
      setSelectedAppIds((prev) => {
        const next = new Set(prev);
        for (const id of visibleIds) next.add(id);
        return next;
      });
    }
  };

  const openCreateCategory = () => {
    setEditingCat(null);
    setCatName("");
    setCatColor(PRESET_COLORS[categories.length % PRESET_COLORS.length]);
    setCatPlatform(
      selectedDeviceId !== "all" && selectedDeviceId !== "local" ? "android" : "windows",
    );
    setCatFormOpen(true);
  };

  const openEditCategory = (cat: Category) => {
    setEditingCat(cat);
    setCatName(cat.name);
    setCatColor(cat.color);
    setCatPlatform(cat.platform === "android" ? "android" : "windows");
    setCatFormOpen(true);
  };

  const handleSaveCategory = async () => {
    const trimmed = catName.trim();
    if (!trimmed) {
      onNotify("请输入分类名称", "error");
      return;
    }
    setSubmittingCat(true);
    try {
      if (editingCat) {
        await api.updateCategory(editingCat.id, trimmed, catColor);
        onNotify(`已更新分类「${trimmed}」`);
      } else {
        await api.createCategory(trimmed, catColor, catPlatform);
        onNotify(`已创建${catPlatform === "android" ? "手机" : "电脑"}分类「${trimmed}」`);
      }
      setCatFormOpen(false);
      await loadData();
    } catch (err) {
      onNotify(`保存分类失败: ${String(err)}`, "error");
    } finally {
      setSubmittingCat(false);
    }
  };

  const handleDeleteCategory = async (cat: Category) => {
    if (cat.isSystem) return;
    const isAndroid = cat.platform === "android";
    const confirmed = window.confirm(
      `确定删除${isAndroid ? "手机" : "电脑"}分类「${cat.name}」吗？该分类下的 ${cat.appCount} 个${isAndroid ? "手机" : "电脑"}应用将自动移回「未分类」，不会影响${isAndroid ? "电脑" : "手机"}分类。`,
    );
    if (!confirmed) return;
    try {
      await api.deleteCategory(cat.id);
      if (selectedCatFilter === cat.id) {
        setSelectedCatFilter("all");
      }
      onNotify(`已删除${isAndroid ? "手机" : "电脑"}分类「${cat.name}」`);
      await loadData();
    } catch (err) {
      onNotify(`删除分类失败: ${String(err)}`, "error");
    }
  };

  const handleAssignSingle = async (appId: number, categoryId: number) => {
    try {
      await api.assignAppCategory([appId], categoryId);
      await loadData();
    } catch (err) {
      onNotify(`修改应用分类失败: ${String(err)}`, "error");
    }
  };

  const handleBatchAssign = async () => {
    const ids = Array.from(selectedAppIds);
    if (ids.length === 0) return;
    try {
      await api.assignAppCategory(ids, batchTargetCatId);
      setSelectedAppIds(new Set());
      const targetName = categories.find((c) => c.id === batchTargetCatId)?.name ?? "";
      onNotify(`已将 ${ids.length} 个应用归入「${targetName}」`);
      await loadData();
    } catch (err) {
      onNotify(`批量归类失败: ${String(err)}`, "error");
    }
  };

  const startEditAlias = (app: AppInfo) => {
    setEditingAliasAppId(app.id);
    setAliasDraft(app.customAlias ?? "");
  };

  const saveAlias = async (appId: number) => {
    const trimmed = aliasDraft.trim();
    try {
      await api.setAppAlias(appId, trimmed.length > 0 ? trimmed : null);
      setEditingAliasAppId(null);
      onNotify(trimmed ? `已设置别名「${trimmed}」` : "已恢复默认应用名称");
      await loadData();
    } catch (err) {
      onNotify(`更新别名失败: ${String(err)}`, "error");
    }
  };

  const ignoredCount = useMemo(
    () => apps.filter((a) => a.isIgnored).length,
    [apps],
  );

  const selectedApps = useMemo(
    () => apps.filter((a) => selectedAppIds.has(a.id)),
    [apps, selectedAppIds],
  );
  const selectedActiveIds = useMemo(
    () => selectedApps.filter((a) => !a.isIgnored).map((a) => a.id),
    [selectedApps],
  );
  const selectedIgnoredIds = useMemo(
    () => selectedApps.filter((a) => a.isIgnored).map((a) => a.id),
    [selectedApps],
  );
  const selectedPlatforms = useMemo(() => {
    const s = new Set<string>();
    for (const a of selectedApps) s.add(a.platform || "windows");
    return s;
  }, [selectedApps]);
  const batchSinglePlatform =
    selectedPlatforms.size === 1 ? Array.from(selectedPlatforms)[0] : null;
  const batchPlatformCategories = useMemo(
    () =>
      batchSinglePlatform
        ? categories.filter((c) => (c.platform || "windows") === batchSinglePlatform)
        : [],
    [batchSinglePlatform, categories],
  );
  useEffect(() => {
    const pool = batchPlatformCategories.length > 0 ? batchPlatformCategories : categories;
    if (pool.length > 0 && !pool.some((c) => c.id === batchTargetCatId)) {
      setBatchTargetCatId(pool[0].id);
    }
  }, [batchPlatformCategories, categories, batchTargetCatId]);

  const handleToggleIgnore = async (app: AppInfo) => {
    const nextIgnored = !app.isIgnored;
    try {
      await api.setAppIgnored(app.id, nextIgnored);
      if (nextIgnored) {
        setSelectedAppIds((prev) => {
          if (!prev.has(app.id)) return prev;
          const next = new Set(prev);
          next.delete(app.id);
          return next;
        });
        onNotify(`已将「${app.effectiveName}」排除统计（勾选「显示已排除」可随时恢复）`);
      } else {
        onNotify(`已恢复统计「${app.effectiveName}」`);
      }
      await loadData();
    } catch (err) {
      onNotify(`${nextIgnored ? "排除统计" : "恢复统计"}失败: ${String(err)}`, "error");
    }
  };

  const handleBatchIgnore = async (ignored: boolean) => {
    const ids = ignored ? selectedActiveIds : selectedIgnoredIds;
    if (ids.length === 0) return;
    try {
      await Promise.all(ids.map((id) => api.setAppIgnored(id, ignored)));
      setSelectedAppIds(new Set());
      onNotify(
        ignored
          ? `已将 ${ids.length} 个应用排除统计（勾选「显示已排除」可随时恢复）`
          : `已恢复统计 ${ids.length} 个应用`,
      );
      await loadData();
    } catch (err) {
      onNotify(`${ignored ? "批量排除统计" : "批量恢复统计"}失败: ${String(err)}`, "error");
    }
  };

  const allVisibleSelected =
    visibleApps.length > 0 && visibleApps.every((a) => selectedAppIds.has(a.id));

  return (
    <div className="flex h-full flex-col gap-5 p-6">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-xl font-bold text-slate-900 dark:text-slate-100">应用分类</h2>
          <p className="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
            每个应用属于且仅属于一个分类；修改归类实时追溯生效，历史统计同步更新。
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {devices.length > 1 && (
            <div className="inline-flex rounded-lg border border-slate-200 bg-slate-100/80 p-0.5 dark:border-slate-700 dark:bg-slate-800">
              <button
                type="button"
                onClick={() => setSelectedDeviceId("all")}
                className={`rounded-md px-2.5 py-1.5 text-xs font-medium transition ${
                  selectedDeviceId === "all"
                    ? "bg-white text-indigo-600 shadow-xs dark:bg-slate-900 dark:text-indigo-400"
                    : "text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200"
                }`}
              >
                全部设备
              </button>
              {devices.map((dev) => (
                <button
                  key={dev.id}
                  type="button"
                  onClick={() => setSelectedDeviceId(dev.id)}
                  className={`rounded-md px-2.5 py-1.5 text-xs font-medium transition ${
                    selectedDeviceId === dev.id
                      ? "bg-white text-indigo-600 shadow-xs dark:bg-slate-900 dark:text-indigo-400"
                      : "text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200"
                  }`}
                >
                  {dev.name}
                </button>
              ))}
            </div>
          )}
          <button
            type="button"
            onClick={() => void loadData()}
            disabled={loading}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            刷新
          </button>
          <button
            type="button"
            onClick={openCreateCategory}
            className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-1.5 text-xs font-medium text-white shadow-sm hover:bg-indigo-700"
          >
            <FolderPlus className="h-3.5 w-3.5" />
            新建分类
          </button>
        </div>
      </div>

      {/* Main Split */}
      <div className="grid min-h-0 flex-1 grid-cols-1 gap-5 lg:grid-cols-12">
        {/* Left: Categories */}
        <section className="flex flex-col rounded-xl border border-slate-200 bg-white p-4 shadow-xs lg:col-span-4 dark:border-slate-800 dark:bg-slate-900">
          <div className="mb-3 flex items-center justify-between">
            <h3 className="flex items-center gap-1.5 text-sm font-semibold text-slate-800 dark:text-slate-100">
              <Layers className="h-4 w-4 text-indigo-500" />
              分类列表
            </h3>
            <span className="text-xs text-slate-400">{categories.length} 个分类</span>
          </div>

          <div className="flex-1 space-y-1 overflow-y-auto pr-1">
            {/* All Apps */}
            <button
              type="button"
              onClick={() => setSelectedCatFilter("all")}
              className={`flex w-full items-center justify-between rounded-lg px-3 py-2 text-left text-sm transition-colors ${
                selectedCatFilter === "all"
                  ? "bg-indigo-50 font-medium text-indigo-700 dark:bg-indigo-950/60 dark:text-indigo-300"
                  : "text-slate-700 hover:bg-slate-50 dark:text-slate-300 dark:hover:bg-slate-800/70"
              }`}
            >
              <span className="flex items-center gap-2">
                <span className="h-2.5 w-2.5 rounded-full bg-slate-400" />
                全部应用
              </span>
              <span className="rounded-full bg-slate-100 px-2 py-0.5 text-xs text-slate-600 dark:bg-slate-800 dark:text-slate-400">
                {apps.filter((a) => showIgnored || !a.isIgnored).length}
              </span>
            </button>

            {/* Category items */}
            {categories.map((cat) => {
              const active = selectedCatFilter === cat.id;
              const isUncat = uncategorizedCat?.id === cat.id;
              return (
                <div
                  key={cat.id}
                  className={`group flex items-center justify-between rounded-lg px-3 py-2 text-sm transition-colors ${
                    active
                      ? "bg-indigo-50 font-medium text-indigo-700 dark:bg-indigo-950/60 dark:text-indigo-300"
                      : "text-slate-700 hover:bg-slate-50 dark:text-slate-300 dark:hover:bg-slate-800/70"
                  }`}
                >
                  <button
                    type="button"
                    onClick={() => setSelectedCatFilter(cat.id)}
                    className="flex min-w-0 flex-1 items-center gap-2 text-left"
                  >
                    <span
                      className="h-2.5 w-2.5 shrink-0 rounded-full"
                      style={{ backgroundColor: cat.color }}
                    />
                    <span className="truncate">{cat.name}</span>
                    {selectedDeviceId === "all" && devices.length > 1 && (
                      <span
                        className={`shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium ${
                          cat.platform === "android"
                            ? "bg-emerald-50 text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300"
                            : "bg-slate-100 text-slate-500 dark:bg-slate-800 dark:text-slate-400"
                        }`}
                      >
                        {cat.platform === "android" ? "手机" : "电脑"}
                      </span>
                    )}
                    {isUncat && (categoryAppCounts.get(cat.id) ?? 0) > 0 && (
                      <span className="rounded bg-amber-100 px-1.5 py-0.5 text-[10px] font-medium text-amber-700 dark:bg-amber-900/40 dark:text-amber-300">
                        待整理
                      </span>
                    )}
                  </button>

                  <div className="ml-2 flex items-center gap-1">
                    <span className="rounded-full bg-slate-100 px-2 py-0.5 text-xs text-slate-600 dark:bg-slate-800 dark:text-slate-400">
                      {categoryAppCounts.get(cat.id) ?? 0}
                    </span>
                    <button
                      type="button"
                      title="编辑分类"
                      onClick={() => openEditCategory(cat)}
                      className="rounded p-1 text-slate-400 opacity-0 transition hover:bg-slate-200/70 hover:text-slate-700 group-hover:opacity-100 dark:hover:bg-slate-700 dark:hover:text-slate-200"
                    >
                      <Edit3 className="h-3.5 w-3.5" />
                    </button>
                    {!cat.isSystem && (
                      <button
                        type="button"
                        title="删除分类"
                        onClick={() => void handleDeleteCategory(cat)}
                        className="rounded p-1 text-slate-400 opacity-0 transition hover:bg-red-100 hover:text-red-600 group-hover:opacity-100 dark:hover:bg-red-900/40 dark:hover:text-red-400"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </section>

        {/* Right: Apps */}
        <section className="flex min-h-0 flex-col rounded-xl border border-slate-200 bg-white p-4 shadow-xs lg:col-span-8 dark:border-slate-800 dark:bg-slate-900">
          {/* Toolbar */}
          <div className="mb-3 flex flex-wrap items-center gap-2.5">
            <div className="relative min-w-[200px] flex-1">
              <Search className="pointer-events-none absolute top-1/2 left-3 h-4 w-4 -translate-y-1/2 text-slate-400" />
              <input
                type="text"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="搜索应用名称或进程名..."
                className="w-full rounded-lg border border-slate-200 bg-slate-50 py-1.5 pr-3 pl-9 text-sm text-slate-800 outline-none focus:border-indigo-500 focus:bg-white dark:border-slate-700 dark:bg-slate-800 dark:text-slate-100 dark:focus:border-indigo-400"
              />
            </div>

            <label className="flex cursor-pointer items-center gap-1.5 text-xs text-slate-600 select-none dark:text-slate-400">
              <input
                type="checkbox"
                checked={showIgnored}
                onChange={(e) => setShowIgnored(e.target.checked)}
                className="rounded border-slate-300 text-indigo-600 focus:ring-indigo-500"
              />
              显示已排除{ignoredCount > 0 ? ` (${ignoredCount})` : ""}
            </label>
          </div>

          {/* Batch Bar */}
          {selectedAppIds.size > 0 && (
            <div className="mb-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-indigo-200 bg-indigo-50/70 px-3 py-2 text-xs dark:border-indigo-900 dark:bg-indigo-950/50">
              <span className="font-medium text-indigo-800 dark:text-indigo-200">
                已选择 {selectedAppIds.size} 个应用
              </span>
              <div className="flex flex-wrap items-center gap-2">
                {batchSinglePlatform ? (
                  <>
                    <select
                      value={batchTargetCatId}
                      onChange={(e) => setBatchTargetCatId(Number(e.target.value))}
                      className="rounded-md border border-indigo-200 bg-white px-2 py-1 text-xs text-slate-800 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-100"
                    >
                      {batchPlatformCategories.map((c) => (
                        <option key={c.id} value={c.id}>
                          {c.name}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      onClick={() => void handleBatchAssign()}
                      className="rounded-md bg-indigo-600 px-2.5 py-1 font-medium text-white hover:bg-indigo-700"
                    >
                      批量归类
                    </button>
                  </>
                ) : (
                  <span className="text-[11px] text-amber-700 dark:text-amber-300">
                    已跨设备选择，请先切换单个设备标签后再批量归类
                  </span>
                )}
                {selectedActiveIds.length > 0 && (
                  <button
                    type="button"
                    onClick={() => void handleBatchIgnore(true)}
                    className="inline-flex items-center gap-1 rounded-md border border-amber-300 bg-amber-50 px-2.5 py-1 font-medium text-amber-700 hover:bg-amber-100 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-300 dark:hover:bg-amber-900/60"
                  >
                    <EyeOff className="h-3.5 w-3.5" />
                    排除统计
                  </button>
                )}
                {selectedIgnoredIds.length > 0 && (
                  <button
                    type="button"
                    onClick={() => void handleBatchIgnore(false)}
                    className="inline-flex items-center gap-1 rounded-md border border-emerald-300 bg-emerald-50 px-2.5 py-1 font-medium text-emerald-700 hover:bg-emerald-100 dark:border-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-300 dark:hover:bg-emerald-900/60"
                  >
                    <RotateCcw className="h-3.5 w-3.5" />
                    恢复统计
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => setSelectedAppIds(new Set())}
                  className="rounded-md px-2 py-1 text-slate-500 hover:bg-slate-200/70 dark:text-slate-400 dark:hover:bg-slate-800"
                >
                  取消选择
                </button>
              </div>
            </div>
          )}

          {/* Table Header */}
          <div className="flex items-center gap-3 border-b border-slate-100 px-2 py-2 text-xs font-medium text-slate-500 dark:border-slate-800 dark:text-slate-400">
            <input
              type="checkbox"
              checked={allVisibleSelected}
              onChange={toggleSelectAllVisible}
              className="rounded border-slate-300 text-indigo-600 focus:ring-indigo-500"
            />
            <span className="flex-1">应用</span>
            <span className="w-24 text-right">累计时长</span>
            <span className="w-36 text-right">所属分类</span>
            <span className="w-20 text-right">统计</span>
          </div>

          {/* App List */}
          <div className="flex-1 divide-y divide-slate-100 overflow-y-auto dark:divide-slate-800/80">
            {visibleApps.length === 0 ? (
              <div className="flex h-40 flex-col items-center justify-center text-sm text-slate-400">
                <Tag className="mb-2 h-6 w-6 opacity-50" />
                暂无匹配的应用记录
              </div>
            ) : (
              visibleApps.map((app) => {
                const isEditingAlias = editingAliasAppId === app.id;
                return (
                  <div
                    key={app.id}
                    className={`flex items-center gap-3 px-2 py-2.5 hover:bg-slate-50/80 dark:hover:bg-slate-800/40 ${
                      app.isIgnored ? "opacity-75" : ""
                    }`}
                  >
                    <input
                      type="checkbox"
                      checked={selectedAppIds.has(app.id)}
                      onChange={() => toggleSelectApp(app.id)}
                      className="rounded border-slate-300 text-indigo-600 focus:ring-indigo-500"
                    />
                    <AppIcon
                      iconBase64={app.iconBase64}
                      name={app.effectiveName}
                      color={app.categoryColor}
                      size={28}
                    />
                    <div className="min-w-0 flex-1">
                      {isEditingAlias ? (
                        <div className="flex items-center gap-1.5">
                          <input
                            type="text"
                            autoFocus
                            value={aliasDraft}
                            onChange={(e) => setAliasDraft(e.target.value)}
                            onKeyDown={(e) => {
                              if (e.key === "Enter") void saveAlias(app.id);
                              if (e.key === "Escape") setEditingAliasAppId(null);
                            }}
                            placeholder={app.displayName}
                            className="w-48 rounded border border-indigo-400 bg-white px-2 py-0.5 text-sm text-slate-900 outline-none dark:bg-slate-800 dark:text-slate-100"
                          />
                          <button
                            type="button"
                            onClick={() => void saveAlias(app.id)}
                            className="rounded p-1 text-emerald-600 hover:bg-emerald-50 dark:hover:bg-emerald-950"
                            title="保存别名（留空恢复默认）"
                          >
                            <Check className="h-3.5 w-3.5" />
                          </button>
                          <button
                            type="button"
                            onClick={() => setEditingAliasAppId(null)}
                            className="rounded p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800"
                            title="取消"
                          >
                            <X className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      ) : (
                        <div className="flex items-center gap-1.5">
                          <span className="truncate text-sm font-medium text-slate-800 dark:text-slate-100">
                            {app.effectiveName}
                          </span>
                          {app.platform === "android" && (
                            <span className="shrink-0 rounded bg-emerald-50 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
                              Android
                            </span>
                          )}
                          <button
                            type="button"
                            onClick={() => startEditAlias(app)}
                            title="自定义显示名称"
                            className="rounded p-0.5 text-slate-400 hover:bg-slate-200/70 hover:text-slate-700 dark:hover:bg-slate-700 dark:hover:text-slate-200"
                          >
                            <Edit3 className="h-3 w-3" />
                          </button>
                          {app.isIgnored && (
                            <span className="rounded bg-amber-100 px-1.5 py-0.5 text-[10px] font-medium text-amber-700 dark:bg-amber-950/70 dark:text-amber-300">
                              已排除
                            </span>
                          )}
                        </div>
                      )}
                      <div className="truncate text-xs text-slate-400">
                        {app.exeName}
                        {app.customAlias ? ` · 原名: ${app.displayName}` : ""}
                      </div>
                    </div>

                    <div className="w-24 text-right text-xs text-slate-500 dark:text-slate-400">
                      {formatDuration(app.totalSeconds)}
                    </div>

                    <div className="w-36 text-right">
                      <select
                        value={app.categoryId}
                        onChange={(e) => void handleAssignSingle(app.id, Number(e.target.value))}
                        className="w-full rounded-md border border-slate-200 bg-white px-2 py-1 text-xs text-slate-700 outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200"
                      >
                        {categories
                          .filter((c) => (c.platform || "windows") === (app.platform || "windows"))
                          .map((c) => (
                            <option key={c.id} value={c.id}>
                              {c.name}
                            </option>
                          ))}
                      </select>
                    </div>

                    <div className="w-20 text-right">
                      {app.isIgnored ? (
                        <button
                          type="button"
                          onClick={() => void handleToggleIgnore(app)}
                          title="恢复统计该应用"
                          className="inline-flex items-center gap-1 rounded-md border border-emerald-200 bg-emerald-50 px-2 py-1 text-xs font-medium text-emerald-700 transition hover:bg-emerald-100 dark:border-emerald-800 dark:bg-emerald-950/50 dark:text-emerald-300 dark:hover:bg-emerald-900/60"
                        >
                          <RotateCcw className="h-3 w-3" />
                          恢复
                        </button>
                      ) : (
                        <button
                          type="button"
                          onClick={() => void handleToggleIgnore(app)}
                          title="排除统计（不计入首页、时间轴与后续采集，可随时恢复）"
                          className="inline-flex items-center gap-1 rounded-md border border-slate-200 bg-white px-2 py-1 text-xs font-medium text-slate-600 transition hover:border-amber-300 hover:bg-amber-50 hover:text-amber-700 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-300 dark:hover:border-amber-700 dark:hover:bg-amber-950/50 dark:hover:text-amber-300"
                        >
                          <EyeOff className="h-3 w-3" />
                          排除
                        </button>
                      )}
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </section>
      </div>

      {/* Category Modal */}
      {catFormOpen && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4 backdrop-blur-[1px]">
          <div className="w-full max-w-md rounded-2xl border border-slate-200 bg-white p-5 shadow-xl dark:border-slate-700 dark:bg-slate-900">
            <div className="mb-4 flex items-center justify-between">
              <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
                {editingCat ? "编辑分类" : "新建分类"}
              </h3>
              <button
                type="button"
                onClick={() => setCatFormOpen(false)}
                className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="space-y-4">
              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-600 dark:text-slate-400">
                  分类名称
                </label>
                <input
                  type="text"
                  value={catName}
                  onChange={(e) => setCatName(e.target.value)}
                  disabled={editingCat?.isSystem}
                  placeholder="例如：工作开发、影音娱乐、阅读学习"
                  className="w-full rounded-lg border border-slate-200 bg-white px-3 py-2 text-sm text-slate-900 outline-none focus:border-indigo-500 disabled:opacity-60 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-100"
                />
                {editingCat?.isSystem && (
                  <p className="mt-1 text-[11px] text-slate-400">
                    系统默认分类名称不可修改，但可调整显示颜色。
                  </p>
                )}
              </div>

              {!editingCat && selectedDeviceId === "all" && (
                <div>
                  <label className="mb-1.5 block text-xs font-medium text-slate-600 dark:text-slate-400">
                    所属设备平台
                  </label>
                  <div className="inline-flex rounded-lg border border-slate-200 bg-slate-100/80 p-0.5 dark:border-slate-700 dark:bg-slate-800">
                    <button
                      type="button"
                      onClick={() => setCatPlatform("windows")}
                      className={`rounded-md px-3 py-1 text-xs font-medium transition ${
                        catPlatform === "windows"
                          ? "bg-white text-indigo-600 shadow-xs dark:bg-slate-900 dark:text-indigo-400"
                          : "text-slate-600 hover:text-slate-900 dark:text-slate-400"
                      }`}
                    >
                      电脑 (Windows)
                    </button>
                    <button
                      type="button"
                      onClick={() => setCatPlatform("android")}
                      className={`rounded-md px-3 py-1 text-xs font-medium transition ${
                        catPlatform === "android"
                          ? "bg-white text-emerald-600 shadow-xs dark:bg-slate-900 dark:text-emerald-400"
                          : "text-slate-600 hover:text-slate-900 dark:text-slate-400"
                      }`}
                    >
                      手机 (Android)
                    </button>
                  </div>
                </div>
              )}

              <div>
                <label className="mb-1.5 block text-xs font-medium text-slate-600 dark:text-slate-400">
                  标识颜色
                </label>
                <div className="flex flex-wrap items-center gap-2">
                  {PRESET_COLORS.map((hex) => (
                    <button
                      key={hex}
                      type="button"
                      onClick={() => setCatColor(hex)}
                      className={`h-7 w-7 rounded-full border-2 transition-transform ${
                        catColor.toLowerCase() === hex.toLowerCase()
                          ? "scale-110 border-slate-900 dark:border-white"
                          : "border-transparent hover:scale-105"
                      }`}
                      style={{ backgroundColor: hex }}
                    />
                  ))}
                  <input
                    type="color"
                    value={catColor}
                    onChange={(e) => setCatColor(e.target.value)}
                    title="自定义颜色"
                    className="h-7 w-9 cursor-pointer rounded border border-slate-200 bg-transparent p-0.5 dark:border-slate-700"
                  />
                </div>
              </div>
            </div>

            <div className="mt-6 flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setCatFormOpen(false)}
                className="rounded-lg border border-slate-200 px-4 py-1.5 text-xs font-medium text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800"
              >
                取消
              </button>
              <button
                type="button"
                onClick={() => void handleSaveCategory()}
                disabled={submittingCat}
                className="rounded-lg bg-indigo-600 px-4 py-1.5 text-xs font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
              >
                {submittingCat ? "保存中..." : "保存"}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
