import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import * as echarts from "echarts";
import { ChevronLeft, ChevronRight, RefreshCw } from "lucide-react";
import { api } from "../api";
import { AppIcon } from "../components/AppIcon";
import type { DeviceInfo, HomeStats } from "../types";
import {
  formatDuration,
  getDayRange,
  getMonthRange,
  getWeekRange,
  shiftDateStr,
  shiftMonthStr,
  toDateInputValue,
} from "../utils/time";
import { escapeHtml, sanitizeHexColor } from "../utils/html";
import { useRememberedDeviceId } from "../utils/deviceSelection";

type RangeMode = "day" | "week" | "month" | "custom";
type ChartMode = "category" | "app";

interface HomePageProps {
  isDark: boolean;
  onNotify: (msg: string, type?: "info" | "error") => void;
}

const APP_PALETTE = [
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
  "#a855f7",
];

export function HomePage({ isDark, onNotify }: HomePageProps) {
  const [todayStr, setTodayStr] = useState<string>(() => toDateInputValue(new Date()));
  const todayStrRef = useRef(todayStr);
  todayStrRef.current = todayStr;
  const [rangeMode, setRangeMode] = useState<RangeMode>("day");
  const [anchorDate, setAnchorDate] = useState<string>(todayStr);
  const [customStart, setCustomStart] = useState<string>(todayStr);
  const [customEnd, setCustomEnd] = useState<string>(todayStr);
  const [chartMode, setChartMode] = useState<ChartMode>("category");
  const [devices, setDevices] = useState<DeviceInfo[]>([]);
  const [selectedDeviceId, setSelectedDeviceId] = useRememberedDeviceId("home");
  const [stats, setStats] = useState<HomeStats | null>(null);
  const [loading, setLoading] = useState(false);

  // Linked selection: categoryId when chartMode === "category", or appId when chartMode === "app"
  const [selectedCategoryId, setSelectedCategoryId] = useState<number | null>(null);
  const [selectedAppId, setSelectedAppId] = useState<number | null>(null);

  const chartRef = useRef<HTMLDivElement | null>(null);
  const chartInstanceRef = useRef<echarts.ECharts | null>(null);

  const range = useMemo(() => {
    if (rangeMode === "day") {
      const r = getDayRange(anchorDate);
      return { ...r, label: anchorDate === todayStr ? `今日 (${anchorDate})` : anchorDate };
    }
    if (rangeMode === "week") {
      return getWeekRange(anchorDate);
    }
    if (rangeMode === "month") {
      return getMonthRange(anchorDate);
    }
    const s = customStart <= customEnd ? customStart : customEnd;
    const e = customStart <= customEnd ? customEnd : customStart;
    const startTs = getDayRange(s).startTs;
    const endTs = getDayRange(e).endTs;
    return { startTs, endTs, label: `${s} ~ ${e}` };
  }, [rangeMode, anchorDate, customStart, customEnd, todayStr]);

  const loadReqIdRef = useRef(0);
  const loadStats = useCallback(async () => {
    const reqId = ++loadReqIdRef.current;
    setLoading(true);
    try {
      const [data, devList] = await Promise.all([
        api.getHomeStats(range.startTs, range.endTs, selectedDeviceId),
        api.listDevices(),
      ]);
      if (reqId !== loadReqIdRef.current) return;
      setStats(data);
      setDevices(devList);
      if (devList.length > 0 && selectedDeviceId !== "all" && !devList.some((d) => d.id === selectedDeviceId)) {
        setSelectedDeviceId("all");
      }
    } catch (err) {
      if (reqId !== loadReqIdRef.current) return;
      onNotify(`加载统计数据失败：${String(err)}`, "error");
    } finally {
      if (reqId === loadReqIdRef.current) {
        setLoading(false);
      }
    }
  }, [range.startTs, range.endTs, selectedDeviceId, onNotify]);

  useEffect(() => {
    loadStats();
  }, [loadStats]);

  // Refresh immediately on mobile sync completion
  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | null = null;
    void api.onDeviceSyncCompleted(() => {
      void loadStats();
    }).then((fn) => {
      if (active) unlisten = fn;
      else fn();
    });
    return () => {
      active = false;
      if (unlisten) unlisten();
    };
  }, [loadStats]);

  // Keep todayStr in sync across midnight and advance anchorDate when tracking "today"
  useEffect(() => {
    const syncToday = () => {
      const nextToday = toDateInputValue(new Date());
      const prevToday = todayStrRef.current;
      if (nextToday !== prevToday) {
        todayStrRef.current = nextToday;
        setTodayStr(nextToday);
        setAnchorDate((prev) => (prev === prevToday ? nextToday : prev));
        setCustomStart((prev) => (prev === prevToday ? nextToday : prev));
        setCustomEnd((prev) => (prev === prevToday ? nextToday : prev));
      }
    };
    const timer = window.setInterval(syncToday, 30000);
    const onVisibility = () => {
      if (!document.hidden) syncToday();
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, []);

  // Auto refresh every 15s only when page is visible and range includes current time
  useEffect(() => {
    const nowInit = Math.floor(Date.now() / 1000);
    if (range.endTs <= nowInit) {
      return;
    }
    const coversNow = () => {
      const nowSec = Math.floor(Date.now() / 1000);
      return range.startTs <= nowSec && nowSec < range.endTs;
    };
    const timer = window.setInterval(() => {
      if (!document.hidden && coversNow()) {
        void loadStats();
      }
    }, 15000);
    const onVisibility = () => {
      if (!document.hidden && coversNow()) {
        void loadStats();
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [loadStats, range.startTs, range.endTs]);

  const handleShift = (dir: -1 | 1) => {
    if (rangeMode === "day") {
      setAnchorDate((d) => shiftDateStr(d, dir));
    } else if (rangeMode === "week") {
      setAnchorDate((d) => shiftDateStr(d, dir * 7));
    } else if (rangeMode === "month") {
      setAnchorDate((d) => shiftMonthStr(d, dir));
    }
  };

  // Filtered ranking list based on linked pie selection (handles merged cross-device categories)
  const rankedApps = useMemo(() => {
    if (!stats) return [];
    if (chartMode === "category" && selectedCategoryId !== null) {
      const cat = stats.byCategory.find(
        (c) => c.categoryId === selectedCategoryId || c.mergedCategoryIds?.includes(selectedCategoryId),
      );
      const idSet = new Set(
        cat?.mergedCategoryIds && cat.mergedCategoryIds.length > 0
          ? cat.mergedCategoryIds
          : [selectedCategoryId],
      );
      return stats.byApp.filter((a) => idSet.has(a.categoryId));
    }
    return stats.byApp;
  }, [stats, chartMode, selectedCategoryId]);

  const topCategory = stats?.byCategory[0] ?? null;

  // Initialize ECharts instance and bind resize listeners once on mount
  useEffect(() => {
    const el = chartRef.current;
    if (!el) return;
    const chart = echarts.init(el);
    chartInstanceRef.current = chart;
    const handleResize = () => chart.resize();
    window.addEventListener("resize", handleResize);
    const resizeObserver = new ResizeObserver(handleResize);
    resizeObserver.observe(el);
    return () => {
      window.removeEventListener("resize", handleResize);
      resizeObserver.disconnect();
      chart.dispose();
      chartInstanceRef.current = null;
    };
  }, []);

  // Render ECharts donut chart
  useEffect(() => {
    const chart = chartInstanceRef.current;
    if (!chart) return;

    const seriesData =
      chartMode === "category"
        ? (stats?.byCategory ?? []).map((c) => ({
            value: c.durationSeconds,
            name: c.name,
            itemId: c.categoryId,
            itemStyle: { color: c.color },
            selected: selectedCategoryId === c.categoryId,
          }))
        : (stats?.byApp ?? []).slice(0, 12).map((a, idx) => ({
            value: a.durationSeconds,
            name: a.name,
            itemId: a.appId,
            itemStyle: { color: APP_PALETTE[idx % APP_PALETTE.length] },
            selected: selectedAppId === a.appId,
          }));

    const hasData = seriesData.length > 0 && (stats?.totalSeconds ?? 0) > 0;

    chart.setOption(
      {
        backgroundColor: "transparent",
        tooltip: {
          trigger: "item",
          backgroundColor: isDark ? "#1e293b" : "#ffffff",
          borderColor: isDark ? "#334155" : "#e2e8f0",
          textStyle: { color: isDark ? "#f1f5f9" : "#0f172a", fontSize: 12 },
          formatter: (params: unknown) => {
            const p = params as { name: string; value: number; percent: number; color: string };
            const safeColor = sanitizeHexColor(p.color);
            const safeName = escapeHtml(p.name);
            const safePercent = Number.isFinite(p.percent) ? p.percent : 0;
            return `<div style="display:flex;align-items:center;gap:6px;">
              <span style="display:inline-block;width:8px;height:8px;border-radius:50%;background:${safeColor}"></span>
              <strong>${safeName}</strong>
            </div>
            <div style="margin-top:4px;">${formatDuration(p.value)}（${safePercent}%）</div>`;
          },
        },
        title: {
          text: hasData ? formatDuration(stats?.totalSeconds ?? 0) : "暂无数据",
          subtext: hasData ? "总使用时长" : "当前区间无记录",
          left: "center",
          top: "38%",
          itemGap: 6,
          textStyle: {
            color: isDark ? "#f8fafc" : "#0f172a",
            fontSize: 18,
            fontWeight: 700,
          },
          subtextStyle: {
            color: isDark ? "#94a3b8" : "#64748b",
            fontSize: 12,
          },
        },
        legend: {
          bottom: 4,
          type: "scroll",
          textStyle: { color: isDark ? "#cbd5e1" : "#475569", fontSize: 12 },
          pageTextStyle: { color: isDark ? "#94a3b8" : "#64748b" },
        },
        series: [
          {
            name: chartMode === "category" ? "分类占比" : "应用占比",
            type: "pie",
            radius: ["52%", "76%"],
            center: ["50%", "43%"],
            avoidLabelOverlap: true,
            selectedMode: "single",
            selectedOffset: 8,
            itemStyle: {
              borderRadius: 6,
              borderColor: isDark ? "#0f172a" : "#ffffff",
              borderWidth: 2,
            },
            label: {
              show: false,
            },
            emphasis: {
              scale: true,
              scaleSize: 6,
            },
            data: hasData
              ? seriesData
              : [{ value: 1, name: "暂无记录", itemStyle: { color: isDark ? "#1e293b" : "#e2e8f0" } }],
          },
        ],
      },
      true,
    );

    chart.off("click");
    chart.on("click", (params: unknown) => {
      if (!hasData) return;
      const p = params as { data?: { itemId?: number } };
      const id = p.data?.itemId;
      if (id === undefined) return;
      if (chartMode === "category") {
        setSelectedCategoryId((prev) => (prev === id ? null : id));
      } else {
        setSelectedAppId((prev) => (prev === id ? null : id));
      }
    });
  }, [stats, chartMode, isDark, selectedCategoryId, selectedAppId]);

  const handleRowClick = (appId: number, categoryId: number) => {
    if (chartMode === "app") {
      setSelectedAppId((prev) => (prev === appId ? null : appId));
    } else {
      const canonicalCatId =
        stats?.byCategory.find(
          (c) => c.categoryId === categoryId || c.mergedCategoryIds?.includes(categoryId),
        )?.categoryId ?? categoryId;
      setSelectedCategoryId((prev) => (prev === canonicalCatId ? null : canonicalCatId));
    }
  };

  return (
    <div className="flex h-full flex-col gap-5 overflow-y-auto p-6">
      {/* Header & Range Controls */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-xl font-bold text-slate-900 dark:text-slate-100">使用概览</h2>
          <p className="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
            统计区间：{range.label}（按自然日 00:00–24:00 精准截断）
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {/* Device Filter (only shown when >1 device exists) */}
          {devices.length > 1 && (
            <div className="inline-flex rounded-lg border border-slate-200 bg-slate-100/80 p-0.5 dark:border-slate-700 dark:bg-slate-800">
              <button
                type="button"
                onClick={() => {
                  setSelectedDeviceId("all");
                  setSelectedCategoryId(null);
                  setSelectedAppId(null);
                }}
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
                  onClick={() => {
                    setSelectedDeviceId(dev.id);
                    setSelectedCategoryId(null);
                    setSelectedAppId(null);
                  }}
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

          {/* Mode Tabs */}
          <div className="inline-flex rounded-lg border border-slate-200 bg-slate-100/80 p-0.5 dark:border-slate-700 dark:bg-slate-800">
            {(
              [
                ["day", "日"],
                ["week", "周"],
                ["month", "月"],
                ["custom", "自定义"],
              ] as [RangeMode, string][]
            ).map(([m, label]) => (
              <button
                key={m}
                type="button"
                onClick={() => {
                  setRangeMode(m);
                  setSelectedCategoryId(null);
                  setSelectedAppId(null);
                }}
                className={`rounded-md px-3 py-1.5 text-xs font-medium transition ${
                  rangeMode === m
                    ? "bg-white text-indigo-600 shadow-xs dark:bg-slate-900 dark:text-indigo-400"
                    : "text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200"
                }`}
              >
                {label}
              </button>
            ))}
          </div>

          {/* Date Navigation */}
          {rangeMode !== "custom" ? (
            <div className="flex items-center gap-1">
              <button
                type="button"
                onClick={() => handleShift(-1)}
                className="inline-flex h-8 w-8 items-center justify-center rounded-lg border border-slate-200 bg-white text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300 dark:hover:bg-slate-800"
              >
                <ChevronLeft className="h-4 w-4" />
              </button>
              <input
                type="date"
                value={anchorDate}
                onChange={(e) => e.target.value && setAnchorDate(e.target.value)}
                className="h-8 rounded-lg border border-slate-200 bg-white px-2.5 text-xs text-slate-700 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200"
              />
              <button
                type="button"
                onClick={() => handleShift(1)}
                className="inline-flex h-8 w-8 items-center justify-center rounded-lg border border-slate-200 bg-white text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300 dark:hover:bg-slate-800"
              >
                <ChevronRight className="h-4 w-4" />
              </button>
              {anchorDate !== todayStr && (
                <button
                  type="button"
                  onClick={() => setAnchorDate(todayStr)}
                  className="h-8 rounded-lg border border-slate-200 bg-white px-2.5 text-xs text-indigo-600 hover:bg-indigo-50 dark:border-slate-700 dark:bg-slate-900 dark:text-indigo-400 dark:hover:bg-slate-800"
                >
                  今天
                </button>
              )}
            </div>
          ) : (
            <div className="flex items-center gap-1.5">
              <input
                type="date"
                value={customStart}
                onChange={(e) => e.target.value && setCustomStart(e.target.value)}
                className="h-8 rounded-lg border border-slate-200 bg-white px-2.5 text-xs text-slate-700 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200"
              />
              <span className="text-xs text-slate-400">至</span>
              <input
                type="date"
                value={customEnd}
                onChange={(e) => e.target.value && setCustomEnd(e.target.value)}
                className="h-8 rounded-lg border border-slate-200 bg-white px-2.5 text-xs text-slate-700 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200"
              />
            </div>
          )}

          <button
            type="button"
            onClick={loadStats}
            disabled={loading}
            title="立即刷新"
            className="inline-flex h-8 w-8 items-center justify-center rounded-lg border border-slate-200 bg-white text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300 dark:hover:bg-slate-800"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
          </button>
        </div>
      </div>

      {/* Summary Metric Cards */}
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
        <div className="rounded-xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
          <p className="text-xs font-medium text-slate-500 dark:text-slate-400">总使用时长</p>
          <p className="mt-1.5 text-2xl font-bold text-slate-900 dark:text-slate-100">
            {formatDuration(stats?.totalSeconds ?? 0)}
          </p>
          {selectedDeviceId === "all" && (stats?.byDevice.length ?? 0) > 1 && (
            <p className="mt-1 truncate text-[11px] text-slate-500 dark:text-slate-400">
              {stats?.byDevice
                .map((d) => `${d.deviceName} ${formatDuration(d.durationSeconds)}`)
                .join(" · ")}
            </p>
          )}
        </div>
        <div className="rounded-xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
          <p className="text-xs font-medium text-slate-500 dark:text-slate-400">活跃应用数</p>
          <p className="mt-1.5 text-2xl font-bold text-slate-900 dark:text-slate-100">
            {stats?.byApp.length ?? 0} <span className="text-sm font-normal text-slate-400">个</span>
          </p>
        </div>
        <div className="rounded-xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
          <p className="text-xs font-medium text-slate-500 dark:text-slate-400">主要分类</p>
          {topCategory ? (
            <div className="mt-1.5 flex items-center gap-2">
              <span
                className="h-3 w-3 shrink-0 rounded-full"
                style={{ backgroundColor: topCategory.color }}
              />
              <span className="truncate text-xl font-bold text-slate-900 dark:text-slate-100">
                {topCategory.name}
              </span>
              <span className="text-xs text-slate-400">{topCategory.percentage.toFixed(1)}%</span>
            </div>
          ) : (
            <p className="mt-1.5 text-xl font-bold text-slate-400">—</p>
          )}
        </div>
      </div>

      {/* Main Content: Pie Chart + Linked Ranking */}
      <div className="grid grid-cols-1 items-start gap-5 lg:grid-cols-12">
        {/* Donut Chart Card */}
        <div className="flex flex-col rounded-xl border border-slate-200 bg-white p-5 lg:sticky lg:top-0 lg:col-span-5 dark:border-slate-800 dark:bg-slate-900">
          <div className="mb-3 flex items-center justify-between">
            <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">时长分布</h3>
            <div className="inline-flex rounded-lg border border-slate-200 bg-slate-100/80 p-0.5 dark:border-slate-700 dark:bg-slate-800">
              <button
                type="button"
                onClick={() => {
                  setChartMode("category");
                  setSelectedAppId(null);
                }}
                className={`rounded-md px-2.5 py-1 text-xs font-medium transition ${
                  chartMode === "category"
                    ? "bg-white text-indigo-600 shadow-xs dark:bg-slate-900 dark:text-indigo-400"
                    : "text-slate-600 dark:text-slate-400"
                }`}
              >
                按分类
              </button>
              <button
                type="button"
                onClick={() => {
                  setChartMode("app");
                  setSelectedCategoryId(null);
                }}
                className={`rounded-md px-2.5 py-1 text-xs font-medium transition ${
                  chartMode === "app"
                    ? "bg-white text-indigo-600 shadow-xs dark:bg-slate-900 dark:text-indigo-400"
                    : "text-slate-600 dark:text-slate-400"
                }`}
              >
                按应用
              </button>
            </div>
          </div>

          <div ref={chartRef} className="h-[380px] w-full" />

          {(selectedCategoryId !== null || selectedAppId !== null) && (
            <div className="mt-2 flex items-center justify-between rounded-lg bg-indigo-50 px-3 py-1.5 text-xs text-indigo-700 dark:bg-indigo-500/15 dark:text-indigo-300">
              <span>已选中联动筛选</span>
              <button
                type="button"
                onClick={() => {
                  setSelectedCategoryId(null);
                  setSelectedAppId(null);
                }}
                className="font-medium underline"
              >
                清除选中
              </button>
            </div>
          )}
        </div>

        {/* Ranking List Card */}
        <div className="flex flex-col rounded-xl border border-slate-200 bg-white p-5 lg:col-span-7 dark:border-slate-800 dark:bg-slate-900">
          <div className="mb-3 flex items-center justify-between">
            <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
              应用使用时长排行
              {selectedCategoryId !== null && (
                <span className="ml-2 text-xs font-normal text-indigo-500">（已按分类筛选）</span>
              )}
            </h3>
            <span className="text-xs text-slate-400">共 {rankedApps.length} 项</span>
          </div>

          {rankedApps.length === 0 ? (
            <div className="flex flex-1 flex-col items-center justify-center py-12 text-center text-sm text-slate-400">
              当前时间范围内暂无使用记录
            </div>
          ) : (
            <div className="flex-1 space-y-2 overflow-y-auto pr-1">
              {rankedApps.map((app) => {
                const isSelected =
                  (chartMode === "app" && selectedAppId === app.appId) ||
                  (chartMode === "category" && selectedCategoryId === app.categoryId);
                return (
                  <button
                    key={app.appId}
                    type="button"
                    onClick={() => handleRowClick(app.appId, app.categoryId)}
                    className={`flex w-full items-center gap-3 rounded-lg border px-3 py-2.5 text-left transition ${
                      isSelected
                        ? "border-indigo-300 bg-indigo-50/70 dark:border-indigo-500/50 dark:bg-indigo-500/10"
                        : "border-transparent hover:bg-slate-50 dark:hover:bg-slate-800/70"
                    }`}
                  >
                    <AppIcon
                      iconBase64={app.iconBase64}
                      name={app.name}
                      color={app.categoryColor}
                      size={28}
                    />
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex min-w-0 items-center gap-2">
                          <span className="truncate text-sm font-medium text-slate-800 dark:text-slate-100">
                            {app.name}
                          </span>
                          {app.appKey.startsWith("android:") && (
                            <span className="shrink-0 rounded bg-emerald-50 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
                              Android
                            </span>
                          )}
                          <span
                            className="shrink-0 rounded-full px-2 py-0.5 text-[11px] font-medium"
                            style={{
                              backgroundColor: `${app.categoryColor}20`,
                              color: app.categoryColor,
                            }}
                          >
                            {app.categoryName}
                          </span>
                        </div>
                        <div className="shrink-0 text-right">
                          <span className="text-sm font-semibold text-slate-800 dark:text-slate-100">
                            {formatDuration(app.durationSeconds)}
                          </span>
                          <span className="ml-2 text-xs text-slate-400">
                            {app.percentage.toFixed(1)}%
                          </span>
                        </div>
                      </div>
                      <div className="mt-1.5 h-1.5 w-full overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800">
                        <div
                          className="h-full rounded-full transition-all duration-300"
                          style={{
                            width: `${Math.max(1.5, Math.min(100, app.percentage))}%`,
                            backgroundColor: app.categoryColor,
                          }}
                        />
                      </div>
                    </div>
                  </button>
                );
              })}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
