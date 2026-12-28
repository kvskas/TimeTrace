import { Clock, FolderKanban, LayoutDashboard, Pause, Play, Puzzle, Settings } from "lucide-react";
import type { NavPage, PluginInfo, TrackingStatus } from "../types";
import { formatClock } from "../utils/time";
import { PluginIcon } from "./PluginIcon";

interface SidebarProps {
  activePage: NavPage;
  onSelectPage: (page: NavPage) => void;
  enabledPlugins: PluginInfo[];
  status: TrackingStatus | null;
  onTogglePause: () => void;
}

const NAV_ITEMS: { id: NavPage; label: string; icon: typeof LayoutDashboard }[] = [
  { id: "home", label: "首页概览", icon: LayoutDashboard },
  { id: "timeline", label: "时间轴", icon: Clock },
  { id: "categories", label: "应用分类", icon: FolderKanban },
  { id: "plugins", label: "插件", icon: Puzzle },
  { id: "settings", label: "设置", icon: Settings },
];

export function Sidebar({
  activePage,
  onSelectPage,
  enabledPlugins,
  status,
  onTogglePause,
}: SidebarProps) {
  const isPaused = status?.isPaused ?? false;

  return (
    <aside className="flex h-screen w-56 shrink-0 flex-col border-r border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
      {/* Brand */}
      <div className="flex items-center gap-2.5 px-5 py-5">
        <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-indigo-600 text-white shadow-sm">
          <Clock className="h-4.5 w-4.5" />
        </div>
        <div>
          <h1 className="text-base font-bold tracking-tight text-slate-900 dark:text-slate-100">
            TimeTrace
          </h1>
          <p className="text-[11px] text-slate-400 dark:text-slate-500">本地屏幕时间记录</p>
        </div>
      </div>

      {/* Navigation */}
      <nav className="flex-1 overflow-y-auto px-3 py-2">
        <div className="space-y-1">
          {NAV_ITEMS.map((item) => {
            const Icon = item.icon;
            const active = activePage === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => onSelectPage(item.id)}
                className={`flex w-full items-center gap-3 rounded-lg px-3 py-2.5 text-sm font-medium transition-colors ${
                  active
                    ? "bg-indigo-50 text-indigo-600 dark:bg-indigo-500/15 dark:text-indigo-400"
                    : "text-slate-600 hover:bg-slate-100 hover:text-slate-900 dark:text-slate-400 dark:hover:bg-slate-800 dark:hover:text-slate-100"
                }`}
              >
                <Icon className="h-4.5 w-4.5 shrink-0" />
                <span>{item.label}</span>
              </button>
            );
          })}
        </div>

        {enabledPlugins.length > 0 && (
          <div className="mt-4 border-t border-slate-200 pt-3 dark:border-slate-800">
            <div className="mb-1.5 px-3 text-[10px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500">
              扩展插件
            </div>
            <div className="space-y-1">
              {enabledPlugins.map((plugin) => {
                const pageId: NavPage = `plugin:${plugin.id}`;
                const active = activePage === pageId;
                return (
                  <button
                    key={plugin.id}
                    type="button"
                    onClick={() => onSelectPage(pageId)}
                    className={`flex w-full items-center gap-3 rounded-lg px-3 py-2 text-sm font-medium transition-colors ${
                      active
                        ? "bg-indigo-50 text-indigo-600 dark:bg-indigo-500/15 dark:text-indigo-400"
                        : "text-slate-600 hover:bg-slate-100 hover:text-slate-900 dark:text-slate-400 dark:hover:bg-slate-800 dark:hover:text-slate-100"
                    }`}
                  >
                    <PluginIcon name={plugin.icon} className="h-4 w-4 shrink-0" />
                    <span className="truncate">{plugin.name}</span>
                  </button>
                );
              })}
            </div>
          </div>
        )}
      </nav>

      {/* Live Tracking Status Card */}
      <div className="border-t border-slate-200 p-3 dark:border-slate-800">
        <div className="rounded-xl bg-slate-50 p-3 dark:bg-slate-800/70">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2">
              <span
                className={`h-2.5 w-2.5 rounded-full ${
                  isPaused
                    ? "bg-amber-500"
                    : status?.isIdle || status?.isLocked
                      ? "bg-slate-400"
                      : "bg-emerald-500 animate-pulse"
                }`}
              />
              <span className="text-xs font-semibold text-slate-700 dark:text-slate-200">
                {isPaused
                  ? "已暂停记录"
                  : status?.isLocked
                    ? "锁屏休眠中"
                    : status?.isIdle
                      ? "空闲待机中"
                      : "正在记录"}
              </span>
            </div>
            <button
              type="button"
              onClick={onTogglePause}
              title={isPaused ? "恢复记录" : "暂停记录"}
              className="inline-flex h-7 w-7 items-center justify-center rounded-md border border-slate-200 bg-white text-slate-600 transition hover:bg-slate-100 hover:text-slate-900 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300 dark:hover:bg-slate-700"
            >
              {isPaused ? <Play className="h-3.5 w-3.5" /> : <Pause className="h-3.5 w-3.5" />}
            </button>
          </div>
          {isPaused && status?.resumeAtTs ? (
            <p className="mt-1.5 text-[11px] text-amber-600 dark:text-amber-400">
              将于 {formatClock(status.resumeAtTs, false)} 自动恢复
            </p>
          ) : status?.currentAppName && !isPaused ? (
            <p
              className="mt-1.5 truncate text-[11px] text-slate-500 dark:text-slate-400"
              title={status.currentAppName}
            >
              当前：{status.currentAppName}
            </p>
          ) : (
            <p className="mt-1.5 text-[11px] text-slate-400 dark:text-slate-500">
              纯本地记录，零网络传输
            </p>
          )}
        </div>
      </div>
    </aside>
  );
}
