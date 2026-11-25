import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ChevronLeft,
  ChevronRight,
  RefreshCw,
  Trash2,
  X,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { api } from "../api";
import { AppIcon } from "../components/AppIcon";
import type { DeleteRangePreset, TimelineSegment } from "../types";
import {
  formatClock,
  formatDuration,
  formatDurationCompact,
  getDayRange,
  shiftDateStr,
  toDateInputValue,
} from "../utils/time";

interface TimelinePageProps {
  onJumpToDelete: (preset: DeleteRangePreset) => void;
  onNotify: (msg: string, type?: "info" | "error") => void;
}

const DAY_SECONDS = 86400;
const ZOOM_LEVELS = [1, 2, 4, 8, 16];

export function TimelinePage({ onJumpToDelete, onNotify }: TimelinePageProps) {
  const todayStr = useMemo(() => toDateInputValue(new Date()), []);
  const [dateStr, setDateStr] = useState<string>(todayStr);
  const [rawSegments, setRawSegments] = useState<TimelineSegment[]>([]);
  const [loading, setLoading] = useState(false);
  const [foldShort, setFoldShort] = useState(true); // Fold <3s fragments on frontend per spec
  const [zoom, setZoom] = useState<number>(1);
  const [searchText, setSearchText] = useState("");

  // Brush selection in seconds offset from dayStart [0, 86400]
  const [brushStart, setBrushStart] = useState<number | null>(null);
  const [brushEnd, setBrushEnd] = useState<number | null>(null);
  const [isBrushing, setIsBrushing] = useState(false);

  // Hover tooltip state
  const [hoveredSeg, setHoveredSeg] = useState<{
    seg: TimelineSegment;
    x: number;
    y: number;
  } | null>(null);

  const scrollContainerRef = useRef<HTMLDivElement | null>(null);
  const svgRef = useRef<SVGSVGElement | null>(null);

  const dayRange = useMemo(() => getDayRange(dateStr), [dateStr]);

  const loadSegments = useCallback(async () => {
    setLoading(true);
    try {
      const data = await api.getTimelineSegments(dayRange.startTs, dayRange.endTs);
      setRawSegments(data);
    } catch (err) {
      onNotify(`加载时间轴失败：${String(err)}`, "error");
    } finally {
      setLoading(false);
    }
  }, [dayRange.startTs, dayRange.endTs, onNotify]);

  useEffect(() => {
    loadSegments();
    setBrushStart(null);
    setBrushEnd(null);
  }, [loadSegments]);

  const segments = useMemo(() => {
    if (!foldShort) return rawSegments;
    return rawSegments.filter((s) => s.durationSeconds >= 3);
  }, [rawSegments, foldShort]);

  const foldedCount = rawSegments.length - segments.length;

  const selectionRange = useMemo(() => {
    if (brushStart === null || brushEnd === null) return null;
    const s = Math.max(0, Math.min(brushStart, brushEnd));
    const e = Math.min(DAY_SECONDS, Math.max(brushStart, brushEnd));
    if (e - s < 5) return null;
    return {
      offsetStart: Math.floor(s),
      offsetEnd: Math.ceil(e),
      startTs: dayRange.startTs + Math.floor(s),
      endTs: dayRange.startTs + Math.ceil(e),
    };
  }, [brushStart, brushEnd, dayRange.startTs]);

  const filteredList = useMemo(() => {
    const q = searchText.trim().toLowerCase();
    return segments.filter((seg) => {
      if (selectionRange) {
        if (seg.endTs <= selectionRange.startTs || seg.startTs >= selectionRange.endTs) {
          return false;
        }
      }
      if (q) {
        return (
          seg.appName.toLowerCase().includes(q) ||
          seg.exeName.toLowerCase().includes(q) ||
          seg.categoryName.toLowerCase().includes(q)
        );
      }
      return true;
    });
  }, [segments, selectionRange, searchText]);

  const totalDaySeconds = useMemo(
    () => segments.reduce((acc, s) => acc + s.durationSeconds, 0),
    [segments],
  );

  // SVG dimensions
  const baseWidth = 960;
  const svgWidth = baseWidth * zoom;
  const svgHeight = 132;
  const trackY = 44;
  const trackHeight = 56;

  // Tick step in minutes based on zoom
  const tickMinutes = zoom >= 16 ? 5 : zoom >= 8 ? 15 : zoom >= 4 ? 30 : zoom >= 2 ? 60 : 120;

  const ticks = useMemo(() => {
    const arr: { sec: number; label: string; major: boolean }[] = [];
    for (let m = 0; m <= 24 * 60; m += tickMinutes) {
      const hh = String(Math.floor(m / 60)).padStart(2, "0");
      const mm = String(m % 60).padStart(2, "0");
      arr.push({ sec: m * 60, label: `${hh}:${mm}`, major: m % 60 === 0 });
    }
    return arr;
  }, [tickMinutes]);

  const clientXToOffsetSec = (clientX: number): number => {
    if (!svgRef.current) return 0;
    const rect = svgRef.current.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
    return ratio * DAY_SECONDS;
  };

  const handleSvgMouseDown = (e: React.MouseEvent<SVGSVGElement>) => {
    if (e.button !== 0) return;
    const sec = clientXToOffsetSec(e.clientX);
    setBrushStart(sec);
    setBrushEnd(sec);
    setIsBrushing(true);
  };

  const handleSvgMouseMove = (e: React.MouseEvent<SVGSVGElement>) => {
    if (!isBrushing) return;
    setBrushEnd(clientXToOffsetSec(e.clientX));
  };

  useEffect(() => {
    if (!isBrushing) return;
    const handleUp = () => setIsBrushing(false);
    window.addEventListener("mouseup", handleUp);
    return () => window.removeEventListener("mouseup", handleUp);
  }, [isBrushing]);

  const handleWheelZoom = (e: React.WheelEvent<HTMLDivElement>) => {
    if (!e.ctrlKey) return;
    e.preventDefault();
    const idx = ZOOM_LEVELS.indexOf(zoom);
    if (e.deltaY < 0 && idx < ZOOM_LEVELS.length - 1) {
      setZoom(ZOOM_LEVELS[idx + 1]);
    } else if (e.deltaY > 0 && idx > 0) {
      setZoom(ZOOM_LEVELS[idx - 1]);
    }
  };

  const stepZoom = (dir: -1 | 1) => {
    const idx = ZOOM_LEVELS.indexOf(zoom);
    const next = Math.max(0, Math.min(ZOOM_LEVELS.length - 1, idx + dir));
    setZoom(ZOOM_LEVELS[next]);
  };

  return (
    <div className="flex h-full flex-col gap-5 overflow-y-auto p-6">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-xl font-bold text-slate-900 dark:text-slate-100">24 小时时间轴</h2>
          <p className="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
            当日累计 {formatDuration(totalDaySeconds)} · 鼠标左键拖拽时间轴可框选区间并快捷删除
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => setDateStr((d) => shiftDateStr(d, -1))}
            className="inline-flex h-8 w-8 items-center justify-center rounded-lg border border-slate-200 bg-white text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300 dark:hover:bg-slate-800"
          >
            <ChevronLeft className="h-4 w-4" />
          </button>
          <input
            type="date"
            value={dateStr}
            onChange={(e) => e.target.value && setDateStr(e.target.value)}
            className="h-8 rounded-lg border border-slate-200 bg-white px-2.5 text-xs text-slate-700 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200"
          />
          <button
            type="button"
            onClick={() => setDateStr((d) => shiftDateStr(d, 1))}
            className="inline-flex h-8 w-8 items-center justify-center rounded-lg border border-slate-200 bg-white text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300 dark:hover:bg-slate-800"
          >
            <ChevronRight className="h-4 w-4" />
          </button>
          {dateStr !== todayStr && (
            <button
              type="button"
              onClick={() => setDateStr(todayStr)}
              className="h-8 rounded-lg border border-slate-200 bg-white px-2.5 text-xs text-indigo-600 hover:bg-indigo-50 dark:border-slate-700 dark:bg-slate-900 dark:text-indigo-400"
            >
              今天
            </button>
          )}
          <button
            type="button"
            onClick={loadSegments}
            disabled={loading}
            title="刷新"
            className="inline-flex h-8 w-8 items-center justify-center rounded-lg border border-slate-200 bg-white text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
          </button>
        </div>
      </div>

      {/* Timeline Canvas Card */}
      <div className="relative rounded-xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
        {/* Controls Toolbar */}
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-3">
            <label className="inline-flex cursor-pointer items-center gap-1.5 text-xs text-slate-600 dark:text-slate-300">
              <input
                type="checkbox"
                checked={foldShort}
                onChange={(e) => setFoldShort(e.target.checked)}
                className="rounded border-slate-300 text-indigo-600 focus:ring-indigo-500"
              />
              折叠小于 3 秒的极短碎片
              {foldedCount > 0 && (
                <span className="text-slate-400">（已折叠 {foldedCount} 条）</span>
              )}
            </label>
          </div>

          <div className="flex items-center gap-1.5">
            <span className="text-xs text-slate-400">缩放：</span>
            <button
              type="button"
              onClick={() => stepZoom(-1)}
              disabled={zoom === ZOOM_LEVELS[0]}
              className="inline-flex h-7 w-7 items-center justify-center rounded-md border border-slate-200 text-slate-600 disabled:opacity-40 dark:border-slate-700 dark:text-slate-300"
            >
              <ZoomOut className="h-3.5 w-3.5" />
            </button>
            <span className="w-9 text-center text-xs font-semibold text-slate-700 dark:text-slate-200">
              {zoom}x
            </span>
            <button
              type="button"
              onClick={() => stepZoom(1)}
              disabled={zoom === ZOOM_LEVELS[ZOOM_LEVELS.length - 1]}
              className="inline-flex h-7 w-7 items-center justify-center rounded-md border border-slate-200 text-slate-600 disabled:opacity-40 dark:border-slate-700 dark:text-slate-300"
            >
              <ZoomIn className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        {/* Scrollable SVG Timeline */}
        <div
          ref={scrollContainerRef}
          onWheel={handleWheelZoom}
          className="overflow-x-auto rounded-lg border border-slate-100 bg-slate-50/70 pb-2 dark:border-slate-800 dark:bg-slate-950/60"
        >
          <svg
            ref={svgRef}
            width={svgWidth}
            height={svgHeight}
            onMouseDown={handleSvgMouseDown}
            onMouseMove={handleSvgMouseMove}
            onMouseLeave={() => setHoveredSeg(null)}
            className="block cursor-crosshair select-none"
          >
            {/* Background Track */}
            <rect
              x={0}
              y={trackY}
              width={svgWidth}
              height={trackHeight}
              rx={6}
              className="fill-slate-200/70 dark:fill-slate-800/80"
            />

            {/* Grid & Ticks */}
            {ticks.map((t) => {
              const x = (t.sec / DAY_SECONDS) * svgWidth;
              return (
                <g key={t.sec}>
                  <line
                    x1={x}
                    y1={28}
                    x2={x}
                    y2={trackY + trackHeight + 8}
                    strokeWidth={t.major ? 1 : 0.6}
                    className={
                      t.major
                        ? "stroke-slate-300 dark:stroke-slate-700"
                        : "stroke-slate-200 dark:stroke-slate-800"
                    }
                  />
                  <text
                    x={Math.min(Math.max(x, 18), svgWidth - 18)}
                    y={20}
                    textAnchor="middle"
                    fontSize={10}
                    className="fill-slate-400 dark:fill-slate-500"
                  >
                    {t.label}
                  </text>
                </g>
              );
            })}

            {/* Usage Segments */}
            {segments.map((seg) => {
              const startOff = Math.max(0, seg.startTs - dayRange.startTs);
              const endOff = Math.min(DAY_SECONDS, seg.endTs - dayRange.startTs);
              const x = (startOff / DAY_SECONDS) * svgWidth;
              const w = Math.max(1.5, ((endOff - startOff) / DAY_SECONDS) * svgWidth);
              return (
                <rect
                  key={seg.id}
                  x={x}
                  y={trackY + 4}
                  width={w}
                  height={trackHeight - 8}
                  rx={2}
                  fill={seg.categoryColor}
                  fillOpacity={0.9}
                  className="transition-opacity hover:opacity-100"
                  onMouseEnter={(e) =>
                    setHoveredSeg({ seg, x: e.clientX, y: e.clientY })
                  }
                  onMouseMove={(e) =>
                    setHoveredSeg({ seg, x: e.clientX, y: e.clientY })
                  }
                  onMouseLeave={() => setHoveredSeg(null)}
                />
              );
            })}

            {/* Brush Overlay */}
            {brushStart !== null && brushEnd !== null && Math.abs(brushEnd - brushStart) >= 5 && (
              <rect
                x={(Math.min(brushStart, brushEnd) / DAY_SECONDS) * svgWidth}
                y={trackY - 4}
                width={(Math.abs(brushEnd - brushStart) / DAY_SECONDS) * svgWidth}
                height={trackHeight + 8}
                rx={4}
                fill="#6366f1"
                fillOpacity={0.22}
                stroke="#6366f1"
                strokeWidth={1.5}
              />
            )}
          </svg>
        </div>

        {/* Brush Selection Action Bar */}
        {selectionRange && (
          <div className="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-indigo-200 bg-indigo-50 px-3.5 py-2 text-xs dark:border-indigo-500/40 dark:bg-indigo-500/15">
            <div className="flex items-center gap-2 text-indigo-800 dark:text-indigo-200">
              <span className="font-semibold">已框选区间：</span>
              <span>
                {formatClock(selectionRange.startTs)} – {formatClock(selectionRange.endTs)}
              </span>
              <span className="text-indigo-600/80 dark:text-indigo-300/80">
                （跨度 {formatDuration(selectionRange.endTs - selectionRange.startTs)}）
              </span>
            </div>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() =>
                  onJumpToDelete({
                    startTs: selectionRange.startTs,
                    endTs: selectionRange.endTs,
                  })
                }
                className="inline-flex items-center gap-1 rounded-md bg-rose-600 px-2.5 py-1 font-medium text-white hover:bg-rose-700"
              >
                <Trash2 className="h-3.5 w-3.5" />
                快捷删除此区间
              </button>
              <button
                type="button"
                onClick={() => {
                  setBrushStart(null);
                  setBrushEnd(null);
                }}
                className="inline-flex h-6 w-6 items-center justify-center rounded-md text-indigo-600 hover:bg-indigo-100 dark:text-indigo-300 dark:hover:bg-indigo-500/20"
                title="取消框选"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>
          </div>
        )}

        {/* Hover Floating Tooltip */}
        {hoveredSeg && !isBrushing && (
          <div
            className="pointer-events-none fixed z-50 rounded-lg border border-slate-200 bg-white/95 px-3 py-2 text-xs shadow-lg backdrop-blur dark:border-slate-700 dark:bg-slate-900/95"
            style={{
              left: Math.min(hoveredSeg.x + 14, window.innerWidth - 240),
              top: Math.max(12, hoveredSeg.y - 72),
            }}
          >
            <div className="flex items-center gap-2">
              <AppIcon
                iconBase64={hoveredSeg.seg.iconBase64}
                name={hoveredSeg.seg.appName}
                color={hoveredSeg.seg.categoryColor}
                size={18}
              />
              <span className="font-semibold text-slate-900 dark:text-slate-100">
                {hoveredSeg.seg.appName}
              </span>
              <span
                className="rounded px-1.5 py-0.5 text-[10px]"
                style={{
                  backgroundColor: `${hoveredSeg.seg.categoryColor}20`,
                  color: hoveredSeg.seg.categoryColor,
                }}
              >
                {hoveredSeg.seg.categoryName}
              </span>
            </div>
            <div className="mt-1 text-slate-500 dark:text-slate-400">
              {formatClock(hoveredSeg.seg.startTs)} – {formatClock(hoveredSeg.seg.endTs)} ·{" "}
              <span className="font-medium text-slate-700 dark:text-slate-200">
                {formatDuration(hoveredSeg.seg.durationSeconds)}
              </span>
            </div>
          </div>
        )}
      </div>

      {/* Detailed Segment Table */}
      <div className="flex flex-1 flex-col rounded-xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
            片段明细
            <span className="ml-2 text-xs font-normal text-slate-400">
              共 {filteredList.length} 条
            </span>
          </h3>
          <input
            type="text"
            placeholder="搜索应用名或分类..."
            value={searchText}
            onChange={(e) => setSearchText(e.target.value)}
            className="h-8 w-52 rounded-lg border border-slate-200 bg-white px-3 text-xs text-slate-700 placeholder:text-slate-400 dark:border-slate-700 dark:bg-slate-950 dark:text-slate-200"
          />
        </div>

        {filteredList.length === 0 ? (
          <div className="flex flex-1 items-center justify-center py-10 text-sm text-slate-400">
            暂无符合条件的片段记录
          </div>
        ) : (
          <div className="max-h-[340px] overflow-y-auto">
            <table className="w-full text-left text-xs">
              <thead className="sticky top-0 bg-slate-50 text-slate-500 dark:bg-slate-800/90 dark:text-slate-400">
                <tr>
                  <th className="rounded-l-md px-3 py-2 font-medium">应用</th>
                  <th className="px-3 py-2 font-medium">分类</th>
                  <th className="px-3 py-2 font-medium">起止时间</th>
                  <th className="rounded-r-md px-3 py-2 text-right font-medium">持续时长</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100 dark:divide-slate-800">
                {filteredList.map((seg) => (
                  <tr
                    key={seg.id}
                    className="hover:bg-slate-50/80 dark:hover:bg-slate-800/40"
                  >
                    <td className="px-3 py-2">
                      <div className="flex items-center gap-2">
                        <AppIcon
                          iconBase64={seg.iconBase64}
                          name={seg.appName}
                          color={seg.categoryColor}
                          size={20}
                        />
                        <span className="font-medium text-slate-800 dark:text-slate-100">
                          {seg.appName}
                        </span>
                      </div>
                    </td>
                    <td className="px-3 py-2">
                      <span
                        className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium"
                        style={{
                          backgroundColor: `${seg.categoryColor}20`,
                          color: seg.categoryColor,
                        }}
                      >
                        <span
                          className="h-1.5 w-1.5 rounded-full"
                          style={{ backgroundColor: seg.categoryColor }}
                        />
                        {seg.categoryName}
                      </span>
                    </td>
                    <td className="px-3 py-2 font-mono text-slate-600 dark:text-slate-300">
                      {formatClock(seg.startTs)} – {formatClock(seg.endTs)}
                    </td>
                    <td className="px-3 py-2 text-right font-medium text-slate-800 dark:text-slate-100">
                      {formatDurationCompact(seg.durationSeconds)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </div>
  );
}
