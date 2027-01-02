import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowLeftRight,
  Check,
  ChevronLeft,
  ChevronRight,
  Edit3,
  MessageSquareText,
  Plus,
  RefreshCw,
  Search,
  Trash2,
  X,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { api } from "../api";
import { AppIcon } from "../components/AppIcon";
import { ManualRecordModal } from "../components/ManualRecordModal";
import type { AppInfo, DeleteRangePreset, DeviceInfo, TimelineSegment } from "../types";
import {
  formatClock,
  formatDuration,
  formatDurationCompact,
  getDayRange,
  shiftDateStr,
  toDateInputValue,
} from "../utils/time";
import { useRememberedDeviceId } from "../utils/deviceSelection";

interface TimelinePageProps {
  onJumpToDelete: (preset: DeleteRangePreset) => void;
  onNotify: (msg: string, type?: "info" | "error") => void;
}

const ZOOM_LEVELS = [1, 2, 4, 8, 16];

export function TimelinePage({ onJumpToDelete, onNotify }: TimelinePageProps) {
  const todayStr = useMemo(() => toDateInputValue(new Date()), []);
  const [dateStr, setDateStr] = useState<string>(todayStr);
  const [devices, setDevices] = useState<DeviceInfo[]>([]);
  const [selectedDeviceId, setSelectedDeviceId] = useRememberedDeviceId("timeline");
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

  // Reassign modal state (single segment or brushed time range)
  const [reassignTarget, setReassignTarget] = useState<
    | { mode: "segment"; seg: TimelineSegment }
    | { mode: "range"; startTs: number; endTs: number }
    | null
  >(null);
  const [availableApps, setAvailableApps] = useState<AppInfo[]>([]);
  const [appsLoading, setAppsLoading] = useState(false);
  const [appSearch, setAppSearch] = useState("");
  const [selectedAppId, setSelectedAppId] = useState<number | null>(null);
  const [reassignDeviceId, setReassignDeviceId] = useState<string>("local");
  const [reassigning, setReassigning] = useState(false);

  // Manual record create / edit modal state
  const [manualModalState, setManualModalState] = useState<
    | { open: false }
    | { open: true; mode: "create"; startTs?: number; endTs?: number; clearBrushOnSave?: boolean }
    | { open: true; mode: "edit"; seg: TimelineSegment }
  >({ open: false });

  // Note edit modal state (for auto segments)
  const [noteTarget, setNoteTarget] = useState<TimelineSegment | null>(null);
  const [noteDraft, setNoteDraft] = useState("");
  const [savingNote, setSavingNote] = useState(false);

  // Single segment delete confirm modal state
  const [deleteTarget, setDeleteTarget] = useState<TimelineSegment | null>(null);
  const [deletingSingle, setDeletingSingle] = useState(false);

  const scrollContainerRef = useRef<HTMLDivElement | null>(null);
  const svgRef = useRef<SVGSVGElement | null>(null);

  const dayRange = useMemo(() => getDayRange(dateStr), [dateStr]);
  const daySeconds = Math.max(1, dayRange.endTs - dayRange.startTs);

  const loadReqIdRef = useRef(0);
  const loadSegments = useCallback(async () => {
    const reqId = ++loadReqIdRef.current;
    setLoading(true);
    try {
      const [data, devList] = await Promise.all([
        api.getTimelineSegments(dayRange.startTs, dayRange.endTs, selectedDeviceId),
        api.listDevices(),
      ]);
      if (reqId !== loadReqIdRef.current) return;
      setRawSegments(data);
      setDevices(devList);
      if (devList.length > 0 && selectedDeviceId !== "all" && !devList.some((d) => d.id === selectedDeviceId)) {
        setSelectedDeviceId("all");
      }
    } catch (err) {
      if (reqId !== loadReqIdRef.current) return;
      onNotify(`加载时间轴失败：${String(err)}`, "error");
    } finally {
      if (reqId === loadReqIdRef.current) {
        setLoading(false);
      }
    }
  }, [dayRange.startTs, dayRange.endTs, selectedDeviceId, onNotify]);

  useEffect(() => {
    loadSegments();
    setBrushStart(null);
    setBrushEnd(null);
  }, [loadSegments]);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | null = null;
    void api.onDeviceSyncCompleted(() => {
      void loadSegments();
    }).then((fn) => {
      if (active) unlisten = fn;
      else fn();
    });
    return () => {
      active = false;
      if (unlisten) unlisten();
    };
  }, [loadSegments]);

  const openReassignModal = useCallback(
    async (
      target:
        | { mode: "segment"; seg: TimelineSegment }
        | { mode: "range"; startTs: number; endTs: number },
    ) => {
      setReassignTarget(target);
      if (target.mode === "range") {
        setReassignDeviceId(selectedDeviceId === "all" ? "local" : selectedDeviceId);
      }
      setAppSearch("");
      setSelectedAppId(null);
      setAppsLoading(true);
      try {
        const apps = await api.listApps(false);
        setAvailableApps(apps);
      } catch (err) {
        onNotify(`加载应用列表失败：${String(err)}`, "error");
        setReassignTarget(null);
      } finally {
        setAppsLoading(false);
      }
    },
    [onNotify, selectedDeviceId],
  );

  const filteredModalApps = useMemo(() => {
    const targetPlatform = (() => {
      if (!reassignTarget) return null;
      if (reassignTarget.mode === "segment") {
        return reassignTarget.seg.platform || (reassignTarget.seg.deviceId === "local" ? "windows" : "android");
      }
      const dev = devices.find((d) => d.id === reassignDeviceId);
      return dev?.platform || (reassignDeviceId === "local" ? "windows" : "android");
    })();
    const q = appSearch.trim().toLowerCase();
    return availableApps.filter((a) => {
      if (targetPlatform && (a.platform || "windows") !== targetPlatform) {
        return false;
      }
      if (!q) return true;
      return (
        a.effectiveName.toLowerCase().includes(q) ||
        a.exeName.toLowerCase().includes(q) ||
        a.appKey.toLowerCase().includes(q) ||
        a.categoryName.toLowerCase().includes(q)
      );
    });
  }, [availableApps, appSearch, reassignTarget, devices, reassignDeviceId]);

  const handleConfirmReassign = async () => {
    if (!reassignTarget || selectedAppId === null) return;
    setReassigning(true);
    try {
      const targetApp = availableApps.find((a) => a.id === selectedAppId);
      const targetName = targetApp ? targetApp.effectiveName : "目标应用";
      if (reassignTarget.mode === "segment") {
        const res = await api.reassignSegment(reassignTarget.seg.id, selectedAppId);
        onNotify(
          res.affectedSegments > 0
            ? `已将 ${formatDuration(res.totalReassignedSeconds)} 的记录改归属到「${targetName}」`
            : "所选片段已属于该应用",
        );
      } else {
        const res = await api.reassignRange(
          reassignTarget.startTs,
          reassignTarget.endTs,
          selectedAppId,
          null,
          devices.length > 1 ? reassignDeviceId : null,
        );
        onNotify(
          res.affectedSegments > 0
            ? `已将区间内 ${res.affectedSegments} 条片段（共 ${formatDuration(res.totalReassignedSeconds)}）改归属到「${targetName}」`
            : "该时间区间内没有需要改归属的记录",
        );
        setBrushStart(null);
        setBrushEnd(null);
      }
      setReassignTarget(null);
      await loadSegments();
    } catch (err) {
      onNotify(`修改归属失败：${String(err)}`, "error");
    } finally {
      setReassigning(false);
    }
  };

  const segments = useMemo(() => {
    if (!foldShort) return rawSegments;
    return rawSegments.filter((s) => s.isManual || s.durationSeconds >= 3);
  }, [rawSegments, foldShort]);

  const foldedCount = rawSegments.length - segments.length;

  const selectionRange = useMemo(() => {
    if (brushStart === null || brushEnd === null) return null;
    const s = Math.max(0, Math.min(brushStart, brushEnd));
    const e = Math.min(daySeconds, Math.max(brushStart, brushEnd));
    if (e - s < 5) return null;
    return {
      offsetStart: Math.floor(s),
      offsetEnd: Math.ceil(e),
      startTs: dayRange.startTs + Math.floor(s),
      endTs: dayRange.startTs + Math.ceil(e),
    };
  }, [brushStart, brushEnd, dayRange.startTs, daySeconds]);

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
          seg.categoryName.toLowerCase().includes(q) ||
          (seg.note ?? "").toLowerCase().includes(q)
        );
      }
      return true;
    });
  }, [segments, selectionRange, searchText]);

  const totalDaySeconds = useMemo(
    () => segments.reduce((acc, s) => acc + s.durationSeconds, 0),
    [segments],
  );

  const activeTracks = useMemo(() => {
    const map = new Map<string, { deviceId: string; deviceName: string; platform: string; segments: TimelineSegment[] }>();
    for (const seg of segments) {
      const key = seg.deviceId || "local";
      const existing = map.get(key);
      if (existing) {
        existing.segments.push(seg);
      } else {
        map.set(key, {
          deviceId: key,
          deviceName: seg.deviceName || (key === "local" ? "本机电脑" : key),
          platform: seg.platform || (key === "local" ? "windows" : "android"),
          segments: [seg],
        });
      }
    }
    const list = Array.from(map.values());
    list.sort((a, b) => {
      if (a.deviceId === "local") return -1;
      if (b.deviceId === "local") return 1;
      return a.deviceName.localeCompare(b.deviceName);
    });
    return list;
  }, [segments]);

  const isMultiTrack = activeTracks.length > 1;

  // SVG dimensions
  const baseWidth = 960;
  const svgWidth = baseWidth * zoom;
  const trackStartY = 44;
  const trackHeight = isMultiTrack ? 44 : 56;
  const trackGap = isMultiTrack ? 26 : 0;
  const trackCount = Math.max(1, activeTracks.length);
  const totalTracksHeight = trackCount * trackHeight + (trackCount - 1) * trackGap;
  const svgHeight = trackStartY + totalTracksHeight + 28;

  // Tick step in minutes based on zoom
  const tickMinutes = zoom >= 16 ? 5 : zoom >= 8 ? 15 : zoom >= 4 ? 30 : zoom >= 2 ? 60 : 120;

  const ticks = useMemo(() => {
    const arr: { sec: number; label: string; major: boolean }[] = [];
    for (let m = 0; m * 60 <= daySeconds; m += tickMinutes) {
      const hh = String(Math.floor(m / 60)).padStart(2, "0");
      const mm = String(m % 60).padStart(2, "0");
      arr.push({ sec: m * 60, label: `${hh}:${mm}`, major: m % 60 === 0 });
    }
    return arr;
  }, [tickMinutes, daySeconds]);

  const clientXToOffsetSec = (clientX: number): number => {
    if (!svgRef.current) return 0;
    const rect = svgRef.current.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
    return ratio * daySeconds;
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

  useEffect(() => {
    const el = scrollContainerRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      setZoom((prev) => {
        const idx = ZOOM_LEVELS.indexOf(prev);
        if (e.deltaY < 0 && idx < ZOOM_LEVELS.length - 1) {
          return ZOOM_LEVELS[idx + 1];
        }
        if (e.deltaY > 0 && idx > 0) {
          return ZOOM_LEVELS[idx - 1];
        }
        return prev;
      });
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);

  const stepZoom = (dir: -1 | 1) => {
    const idx = ZOOM_LEVELS.indexOf(zoom);
    const next = Math.max(0, Math.min(ZOOM_LEVELS.length - 1, idx + dir));
    setZoom(ZOOM_LEVELS[next]);
  };

  const handleSaveNote = async () => {
    if (!noteTarget) return;
    setSavingNote(true);
    try {
      await api.updateSegmentNote(noteTarget.id, noteDraft.trim() || null);
      onNotify("已保存备注");
      setNoteTarget(null);
      await loadSegments();
    } catch (err) {
      onNotify(`保存备注失败：${String(err)}`, "error");
    } finally {
      setSavingNote(false);
    }
  };

  const handleConfirmDeleteSingle = async () => {
    if (!deleteTarget) return;
    setDeletingSingle(true);
    try {
      const removed = await api.deleteSingleSegment(deleteTarget.id);
      onNotify(`已删除「${deleteTarget.appName}」的 ${formatDuration(removed)} 记录`);
      setDeleteTarget(null);
      await loadSegments();
    } catch (err) {
      onNotify(`删除记录失败：${String(err)}`, "error");
    } finally {
      setDeletingSingle(false);
    }
  };

  return (
    <div className="flex h-full flex-col gap-5 overflow-y-auto p-6">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-xl font-bold text-slate-900 dark:text-slate-100">24 小时时间轴</h2>
          <p className="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
            当日累计 {formatDuration(totalDaySeconds)} · 支持拖拽框选区间、快捷改归属、删除或手动补录记录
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
            onClick={() => setManualModalState({ open: true, mode: "create" })}
            className="inline-flex h-8 items-center gap-1 rounded-lg bg-indigo-600 px-3 text-xs font-medium text-white hover:bg-indigo-700"
          >
            <Plus className="h-3.5 w-3.5" />
            手动补录
          </button>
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
            {/* Background Track(s) */}
            {(isMultiTrack
              ? activeTracks
              : [
                  {
                    deviceId: selectedDeviceId === "all" ? "local" : selectedDeviceId,
                    deviceName: "",
                    platform: "windows",
                    segments,
                  },
                ]
            ).map((track, trackIdx) => {
              const y = trackStartY + trackIdx * (trackHeight + trackGap);
              return (
                <g key={track.deviceId}>
                  {isMultiTrack && (
                    <text
                      x={6}
                      y={y - 7}
                      fontSize={10.5}
                      fontWeight={600}
                      className={
                        track.platform === "android"
                          ? "fill-emerald-600 dark:fill-emerald-400"
                          : "fill-slate-600 dark:fill-slate-300"
                      }
                    >
                      {track.deviceName}
                      {track.platform === "android" ? " (Android)" : " (PC)"}
                    </text>
                  )}
                  <rect
                    x={0}
                    y={y}
                    width={svgWidth}
                    height={trackHeight}
                    rx={6}
                    className="fill-slate-200/70 dark:fill-slate-800/80"
                  />
                </g>
              );
            })}

            {/* Grid & Ticks */}
            {ticks.map((t) => {
              const x = (t.sec / daySeconds) * svgWidth;
              return (
                <g key={t.sec}>
                  <line
                    x1={x}
                    y1={28}
                    x2={x}
                    y2={trackStartY + totalTracksHeight + 8}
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

            {/* Usage Segments per track */}
            {(isMultiTrack
              ? activeTracks
              : [{ deviceId: "single", deviceName: "", platform: "windows", segments }]
            ).map((track, trackIdx) => {
              const y = trackStartY + trackIdx * (trackHeight + trackGap);
              return (
                <g key={`segs-${track.deviceId}`}>
                  {track.segments.map((seg) => {
                    const startOff = Math.max(0, seg.startTs - dayRange.startTs);
                    const endOff = Math.min(daySeconds, seg.endTs - dayRange.startTs);
                    const x = (startOff / daySeconds) * svgWidth;
                    const w = Math.max(1.5, ((endOff - startOff) / daySeconds) * svgWidth);
                    return (
                      <rect
                        key={seg.id}
                        x={x}
                        y={y + 4}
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
                </g>
              );
            })}

            {/* Brush Overlay spanning all tracks */}
            {brushStart !== null && brushEnd !== null && Math.abs(brushEnd - brushStart) >= 5 && (
              <rect
                x={(Math.min(brushStart, brushEnd) / daySeconds) * svgWidth}
                y={trackStartY - 4}
                width={(Math.abs(brushEnd - brushStart) / daySeconds) * svgWidth}
                height={totalTracksHeight + 8}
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
                  setManualModalState({
                    open: true,
                    mode: "create",
                    startTs: selectionRange.startTs,
                    endTs: selectionRange.endTs,
                    clearBrushOnSave: true,
                  })
                }
                className="inline-flex items-center gap-1 rounded-md bg-emerald-600 px-2.5 py-1 font-medium text-white hover:bg-emerald-700"
              >
                <Plus className="h-3.5 w-3.5" />
                补录此区间
              </button>
              <button
                type="button"
                onClick={() =>
                  openReassignModal({
                    mode: "range",
                    startTs: selectionRange.startTs,
                    endTs: selectionRange.endTs,
                  })
                }
                className="inline-flex items-center gap-1 rounded-md bg-indigo-600 px-2.5 py-1 font-medium text-white hover:bg-indigo-700"
              >
                <ArrowLeftRight className="h-3.5 w-3.5" />
                改归属应用
              </button>
              <button
                type="button"
                onClick={() =>
                  onJumpToDelete({
                    startTs: selectionRange.startTs,
                    endTs: selectionRange.endTs,
                    deviceId: selectedDeviceId === "all" ? "local" : selectedDeviceId,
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
              {hoveredSeg.seg.isManual && (
                <span className="rounded bg-amber-100 px-1.5 py-0.5 text-[10px] font-medium text-amber-700 dark:bg-amber-500/20 dark:text-amber-300">
                  手动
                </span>
              )}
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
              {devices.length > 1 && (
                <span className="mr-1.5 rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                  {hoveredSeg.seg.deviceName}
                </span>
              )}
              {formatClock(hoveredSeg.seg.startTs)} – {formatClock(hoveredSeg.seg.endTs)} ·{" "}
              <span className="font-medium text-slate-700 dark:text-slate-200">
                {formatDuration(hoveredSeg.seg.durationSeconds)}
              </span>
            </div>
            {hoveredSeg.seg.note && (
              <div className="mt-1 max-w-[220px] truncate text-[11px] text-slate-600 dark:text-slate-300">
                备注：{hoveredSeg.seg.note}
              </div>
            )}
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
            placeholder="搜索应用名、分类或备注..."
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
                  <th className="px-3 py-2 text-right font-medium">持续时长</th>
                  <th className="rounded-r-md px-3 py-2 text-right font-medium">操作</th>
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
                        <div className="min-w-0">
                          <div className="flex items-center gap-1.5">
                            <span className="font-medium text-slate-800 dark:text-slate-100">
                              {seg.appName}
                            </span>
                            {seg.platform === "android" && (
                              <span className="rounded bg-emerald-50 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
                                {seg.deviceName || "Android"}
                              </span>
                            )}
                            {seg.isManual && (
                              <span className="rounded bg-amber-100 px-1.5 py-0.5 text-[10px] font-medium text-amber-700 dark:bg-amber-500/20 dark:text-amber-300">
                                手动
                              </span>
                            )}
                          </div>
                          {seg.note && (
                            <div
                              className="max-w-[260px] truncate text-[11px] text-slate-400 dark:text-slate-400"
                              title={seg.note}
                            >
                              {seg.note}
                            </div>
                          )}
                        </div>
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
                    <td className="px-3 py-2 text-right">
                      <div className="inline-flex items-center justify-end gap-1.5">
                        {seg.isManual ? (
                          <button
                            type="button"
                            onClick={() => setManualModalState({ open: true, mode: "edit", seg })}
                            className="inline-flex items-center gap-1 rounded-md border border-slate-200 px-2 py-1 text-[11px] font-medium text-slate-600 hover:border-indigo-300 hover:bg-indigo-50 hover:text-indigo-600 dark:border-slate-700 dark:text-slate-300 dark:hover:border-indigo-500/40 dark:hover:bg-indigo-500/15 dark:hover:text-indigo-300"
                          >
                            <Edit3 className="h-3 w-3" />
                            编辑
                          </button>
                        ) : (
                          <>
                            <button
                              type="button"
                              onClick={() => openReassignModal({ mode: "segment", seg })}
                              className="inline-flex items-center gap-1 rounded-md border border-slate-200 px-2 py-1 text-[11px] font-medium text-slate-600 hover:border-indigo-300 hover:bg-indigo-50 hover:text-indigo-600 dark:border-slate-700 dark:text-slate-300 dark:hover:border-indigo-500/40 dark:hover:bg-indigo-500/15 dark:hover:text-indigo-300"
                            >
                              <ArrowLeftRight className="h-3 w-3" />
                              改归属
                            </button>
                            <button
                              type="button"
                              onClick={() => {
                                setNoteTarget(seg);
                                setNoteDraft(seg.note ?? "");
                              }}
                              className="inline-flex items-center gap-1 rounded-md border border-slate-200 px-2 py-1 text-[11px] font-medium text-slate-600 hover:border-indigo-300 hover:bg-indigo-50 hover:text-indigo-600 dark:border-slate-700 dark:text-slate-300 dark:hover:border-indigo-500/40 dark:hover:bg-indigo-500/15 dark:hover:text-indigo-300"
                            >
                              <MessageSquareText className="h-3 w-3" />
                              备注
                            </button>
                          </>
                        )}
                        <button
                          type="button"
                          onClick={() => setDeleteTarget(seg)}
                          className="inline-flex items-center gap-1 rounded-md border border-slate-200 px-2 py-1 text-[11px] font-medium text-rose-600 hover:border-rose-300 hover:bg-rose-50 dark:border-slate-700 dark:text-rose-400 dark:hover:border-rose-500/40 dark:hover:bg-rose-500/15"
                        >
                          <Trash2 className="h-3 w-3" />
                          删除
                        </button>
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>

      {/* Reassign App Modal */}
      {reassignTarget && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-xs">
          <div className="flex w-full max-w-lg flex-col rounded-xl border border-slate-200 bg-white shadow-xl dark:border-slate-700 dark:bg-slate-900">
            <div className="flex items-center justify-between border-b border-slate-100 px-5 py-3.5 dark:border-slate-800">
              <div>
                <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
                  {reassignTarget.mode === "segment" ? "修改片段归属应用" : "修改区间归属应用"}
                </h3>
                <p className="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
                  {reassignTarget.mode === "segment"
                    ? `原记录：${reassignTarget.seg.appName}（${formatClock(reassignTarget.seg.startTs)} – ${formatClock(reassignTarget.seg.endTs)}，${formatDuration(reassignTarget.seg.durationSeconds)}）`
                    : `框选区间：${formatClock(reassignTarget.startTs)} – ${formatClock(reassignTarget.endTs)}（${formatDuration(reassignTarget.endTs - reassignTarget.startTs)}）`}
                </p>
              </div>
              <button
                type="button"
                onClick={() => !reassigning && setReassignTarget(null)}
                className="inline-flex h-7 w-7 items-center justify-center rounded-md text-slate-400 hover:bg-slate-100 hover:text-slate-600 dark:hover:bg-slate-800 dark:hover:text-slate-200"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="p-5">
              {reassignTarget.mode === "range" && devices.length > 1 && (
                <div className="mb-3 flex items-center gap-2 text-xs">
                  <span className="shrink-0 font-medium text-slate-600 dark:text-slate-400">
                    作用设备：
                  </span>
                  <select
                    value={reassignDeviceId}
                    onChange={(e) => {
                      setReassignDeviceId(e.target.value);
                      setSelectedAppId(null);
                    }}
                    className="rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1 text-xs text-slate-800 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-100"
                  >
                    {devices.map((dev) => (
                      <option key={dev.id} value={dev.id}>
                        {dev.name}
                      </option>
                    ))}
                  </select>
                </div>
              )}

              <div className="relative mb-3">
                <Search className="pointer-events-none absolute top-1/2 left-3 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
                <input
                  type="text"
                  autoFocus
                  placeholder="搜索目标应用名称、进程名或分类..."
                  value={appSearch}
                  onChange={(e) => setAppSearch(e.target.value)}
                  className="h-9 w-full rounded-lg border border-slate-200 bg-slate-50 pr-3 pl-8 text-xs text-slate-800 placeholder:text-slate-400 focus:border-indigo-400 focus:bg-white focus:outline-none dark:border-slate-700 dark:bg-slate-950 dark:text-slate-100 dark:focus:bg-slate-900"
                />
              </div>

              <div className="max-h-72 overflow-y-auto rounded-lg border border-slate-200 divide-y divide-slate-100 dark:border-slate-800 dark:divide-slate-800">
                {appsLoading ? (
                  <div className="py-10 text-center text-xs text-slate-400">
                    正在加载已记录应用列表...
                  </div>
                ) : filteredModalApps.length === 0 ? (
                  <div className="py-10 text-center text-xs text-slate-400">
                    未找到匹配的应用
                  </div>
                ) : (
                  filteredModalApps.map((app) => {
                    const isCurrent =
                      reassignTarget.mode === "segment" && reassignTarget.seg.appId === app.id;
                    const isSelected = selectedAppId === app.id;
                    return (
                      <button
                        key={app.id}
                        type="button"
                        disabled={isCurrent || reassigning}
                        onClick={() => setSelectedAppId(app.id)}
                        className={`flex w-full items-center justify-between px-3 py-2 text-left text-xs transition-colors ${
                          isCurrent
                            ? "cursor-not-allowed bg-slate-50/70 opacity-55 dark:bg-slate-800/30"
                            : isSelected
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
                              {app.exeName}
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
                          {isCurrent ? (
                            <span className="text-[11px] text-slate-400">当前归属</span>
                          ) : isSelected ? (
                            <Check className="h-4 w-4 text-indigo-600 dark:text-indigo-400" />
                          ) : null}
                        </div>
                      </button>
                    );
                  })
                )}
              </div>
            </div>

            <div className="flex items-center justify-end gap-2 border-t border-slate-100 px-5 py-3 dark:border-slate-800">
              <button
                type="button"
                disabled={reassigning}
                onClick={() => setReassignTarget(null)}
                className="h-8 rounded-lg border border-slate-200 px-3 text-xs font-medium text-slate-600 hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800"
              >
                取消
              </button>
              <button
                type="button"
                disabled={selectedAppId === null || reassigning}
                onClick={handleConfirmReassign}
                className="inline-flex h-8 items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 text-xs font-medium text-white hover:bg-indigo-700 disabled:cursor-not-allowed disabled:opacity-50"
              >
                <ArrowLeftRight className="h-3.5 w-3.5" />
                {reassigning ? "保存中..." : "确认改归属"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Manual Record Create / Edit Modal */}
      {manualModalState.open && (
        <ManualRecordModal
          open={manualModalState.open}
          mode={manualModalState.mode}
          defaultDateStr={dateStr}
          initialStartTs={
            manualModalState.mode === "create" ? manualModalState.startTs : undefined
          }
          initialEndTs={
            manualModalState.mode === "create" ? manualModalState.endTs : undefined
          }
          editingSegment={manualModalState.mode === "edit" ? manualModalState.seg : null}
          onClose={() => setManualModalState({ open: false })}
          onSaved={(msg) => {
            const shouldClearBrush =
              manualModalState.mode === "create" && manualModalState.clearBrushOnSave;
            setManualModalState({ open: false });
            if (shouldClearBrush) {
              setBrushStart(null);
              setBrushEnd(null);
            }
            onNotify(msg);
            void loadSegments();
          }}
          onNotify={onNotify}
        />
      )}

      {/* Note Edit Modal (Auto Segments) */}
      {noteTarget && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-xs">
          <div className="flex w-full max-w-md flex-col rounded-xl border border-slate-200 bg-white shadow-xl dark:border-slate-700 dark:bg-slate-900">
            <div className="flex items-center justify-between border-b border-slate-100 px-5 py-3.5 dark:border-slate-800">
              <div>
                <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
                  编辑片段备注
                </h3>
                <p className="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
                  {noteTarget.appName}（{formatClock(noteTarget.startTs)} –{" "}
                  {formatClock(noteTarget.endTs)}）
                </p>
              </div>
              <button
                type="button"
                onClick={() => !savingNote && setNoteTarget(null)}
                className="inline-flex h-7 w-7 items-center justify-center rounded-md text-slate-400 hover:bg-slate-100 hover:text-slate-600 dark:hover:bg-slate-800 dark:hover:text-slate-200"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <div className="p-5">
              <input
                type="text"
                autoFocus
                maxLength={200}
                placeholder="输入备注说明（留空表示清除备注）..."
                value={noteDraft}
                onChange={(e) => setNoteDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && !savingNote) {
                    void handleSaveNote();
                  }
                }}
                className="h-9 w-full rounded-lg border border-slate-200 bg-slate-50 px-3 text-xs text-slate-800 placeholder:text-slate-400 focus:border-indigo-400 focus:bg-white focus:outline-none dark:border-slate-700 dark:bg-slate-950 dark:text-slate-100 dark:focus:bg-slate-900"
              />
            </div>
            <div className="flex items-center justify-end gap-2 border-t border-slate-100 px-5 py-3 dark:border-slate-800">
              <button
                type="button"
                disabled={savingNote}
                onClick={() => setNoteTarget(null)}
                className="h-8 rounded-lg border border-slate-200 px-3 text-xs font-medium text-slate-600 hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800"
              >
                取消
              </button>
              <button
                type="button"
                disabled={savingNote}
                onClick={() => void handleSaveNote()}
                className="inline-flex h-8 items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 text-xs font-medium text-white hover:bg-indigo-700 disabled:opacity-50"
              >
                <Check className="h-3.5 w-3.5" />
                {savingNote ? "保存中..." : "保存备注"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Single Segment Delete Confirmation Modal */}
      {deleteTarget && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 p-4 backdrop-blur-xs">
          <div className="flex w-full max-w-md flex-col rounded-xl border border-slate-200 bg-white shadow-xl dark:border-slate-700 dark:bg-slate-900">
            <div className="flex items-center justify-between border-b border-slate-100 px-5 py-3.5 dark:border-slate-800">
              <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
                确认删除此记录片段
              </h3>
              <button
                type="button"
                onClick={() => !deletingSingle && setDeleteTarget(null)}
                className="inline-flex h-7 w-7 items-center justify-center rounded-md text-slate-400 hover:bg-slate-100 hover:text-slate-600 dark:hover:bg-slate-800 dark:hover:text-slate-200"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <div className="space-y-2 p-5 text-xs text-slate-600 dark:text-slate-300">
              <p>
                确定要删除{" "}
                <span className="font-semibold text-slate-900 dark:text-slate-100">
                  {deleteTarget.appName}
                </span>{" "}
                在{" "}
                <span className="font-mono font-medium">
                  {formatClock(deleteTarget.rawStartTs)} – {formatClock(deleteTarget.rawEndTs)}
                </span>{" "}
                的完整记录（{formatDuration(deleteTarget.rawEndTs - deleteTarget.rawStartTs)}）吗？
              </p>
              {deleteTarget.rawStartTs !== deleteTarget.startTs ||
              deleteTarget.rawEndTs !== deleteTarget.endTs ? (
                <p className="rounded-md bg-amber-50 px-2.5 py-1.5 text-[11px] text-amber-700 dark:bg-amber-500/15 dark:text-amber-300">
                  注意：该记录跨越了午夜，删除后相邻日期中的该段记录也会一并移除（此操作不可撤销）。
                </p>
              ) : (
                <p className="text-[11px] text-slate-400">此操作将从数据库物理移除，不可撤销。</p>
              )}
            </div>
            <div className="flex items-center justify-end gap-2 border-t border-slate-100 px-5 py-3 dark:border-slate-800">
              <button
                type="button"
                disabled={deletingSingle}
                onClick={() => setDeleteTarget(null)}
                className="h-8 rounded-lg border border-slate-200 px-3 text-xs font-medium text-slate-600 hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:text-slate-300 dark:hover:bg-slate-800"
              >
                取消
              </button>
              <button
                type="button"
                disabled={deletingSingle}
                onClick={() => void handleConfirmDeleteSingle()}
                className="inline-flex h-8 items-center gap-1.5 rounded-lg bg-rose-600 px-3.5 text-xs font-medium text-white hover:bg-rose-700 disabled:opacity-50"
              >
                <Trash2 className="h-3.5 w-3.5" />
                {deletingSingle ? "删除中..." : "确认删除"}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
