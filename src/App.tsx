import { useCallback, useEffect, useMemo, useState } from "react";
import { api } from "./api";
import { PluginFrame } from "./components/PluginFrame";
import { Sidebar } from "./components/Sidebar";
import { CategoriesPage } from "./pages/CategoriesPage";
import { HomePage } from "./pages/HomePage";
import { PluginsPage } from "./pages/PluginsPage";
import { SettingsPage } from "./pages/SettingsPage";
import { TimelinePage } from "./pages/TimelinePage";
import type {
  AppSettings,
  DeleteRangePreset,
  NavPage,
  PluginInfo,
  TrackingStatus,
} from "./types";

interface ToastState {
  id: number;
  message: string;
  type: "info" | "error";
}

export function App() {
  const [activePage, setActivePage] = useState<NavPage>("home");
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [status, setStatus] = useState<TrackingStatus | null>(null);
  const [plugins, setPlugins] = useState<PluginInfo[]>([]);
  const [systemDark, setSystemDark] = useState<boolean>(() =>
    window.matchMedia("(prefers-color-scheme: dark)").matches
  );
  const [deletePreset, setDeletePreset] = useState<DeleteRangePreset | null>(null);
  const [toast, setToast] = useState<ToastState | null>(null);

  const notify = useCallback((message: string, type: "info" | "error" = "info") => {
    const id = Date.now();
    setToast({ id, message, type });
    setTimeout(() => {
      setToast((prev) => (prev?.id === id ? null : prev));
    }, 3600);
  }, []);

  // Listen to OS dark mode changes
  useEffect(() => {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const listener = (e: MediaQueryListEvent) => setSystemDark(e.matches);
    mq.addEventListener("change", listener);
    return () => mq.removeEventListener("change", listener);
  }, []);

  const theme = settings?.theme ?? "system";
  const isDark = theme === "dark" || (theme === "system" && systemDark);

  useEffect(() => {
    document.documentElement.classList.toggle("dark", isDark);
  }, [isDark]);

  // Initial load & status polling
  const refreshStatus = useCallback(async () => {
    try {
      const next = await api.getTrackingStatus();
      setStatus(next);
    } catch {
      // ignore transient errors during startup
    }
  }, []);

  const reloadPlugins = useCallback(async () => {
    try {
      const list = await api.listPlugins();
      setPlugins(list);
    } catch (e) {
      notify(`加载插件列表失败: ${String(e)}`, "error");
    }
  }, [notify]);

  const reloadAllAppData = useCallback(async () => {
    const [s, st, p] = await Promise.all([
      api.getSettings(),
      api.getTrackingStatus(),
      api.listPlugins().catch(() => [] as PluginInfo[]),
    ]);
    setSettings(s);
    setStatus(st);
    setPlugins(p);
  }, []);

  const enabledPlugins = useMemo(
    () => plugins.filter((p) => p.enabled && !p.loadError),
    [plugins]
  );

  // Redirect back to plugins page if active plugin gets disabled or removed
  useEffect(() => {
    if (!activePage.startsWith("plugin:")) return;
    const activeId = activePage.slice("plugin:".length);
    const exists = enabledPlugins.some((p) => p.id === activeId);
    if (!exists) {
      setActivePage("plugins");
    }
  }, [activePage, enabledPlugins]);

  useEffect(() => {
    let active = true;
    void (async () => {
      try {
        const [s, st, p] = await Promise.all([
          api.getSettings(),
          api.getTrackingStatus(),
          api.listPlugins().catch(() => [] as PluginInfo[]),
        ]);
        if (!active) return;
        setSettings(s);
        setStatus(st);
        setPlugins(p);
      } catch (e) {
        if (active) notify(`初始化配置失败: ${String(e)}`, "error");
      }
    })();

    const timer = setInterval(() => {
      void refreshStatus();
    }, 5000);

    let unlisten: (() => void) | null = null;
    void api.onTrackingStatusChanged(() => {
      void refreshStatus();
    }).then((fn) => {
      if (active) {
        unlisten = fn;
      } else {
        fn();
      }
    });

    let unlistenSync: (() => void) | null = null;
    void api.onDeviceSyncCompleted((res) => {
      notify(
        `已同步「${res.deviceName}」：应用记录 +${res.insertedUsageSegments} 条，听歌 +${res.insertedMediaPlays} 首`
      );
    }).then((fn) => {
      if (active) {
        unlistenSync = fn;
      } else {
        fn();
      }
    });

    return () => {
      active = false;
      clearInterval(timer);
      if (unlisten) unlisten();
      if (unlistenSync) unlistenSync();
    };
  }, [notify, refreshStatus]);

  const handleTogglePause = useCallback(async () => {
    try {
      const nextPaused = !(status?.isPaused ?? false);
      const next = await api.setTrackingPaused(nextPaused, null);
      setStatus(next);
      notify(next.isPaused ? "已暂停记录" : "已恢复记录");
    } catch (e) {
      notify(`切换暂停状态失败: ${String(e)}`, "error");
    }
  }, [notify, status]);

  const handleJumpToDelete = useCallback((preset: DeleteRangePreset) => {
    setDeletePreset(preset);
    setActivePage("settings");
  }, []);

  const activePlugin = activePage.startsWith("plugin:")
    ? enabledPlugins.find((p) => p.id === activePage.slice("plugin:".length)) ?? null
    : null;

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-slate-50 text-slate-900 dark:bg-slate-950 dark:text-slate-100">
      <Sidebar
        activePage={activePage}
        onSelectPage={setActivePage}
        enabledPlugins={enabledPlugins}
        status={status}
        onTogglePause={() => void handleTogglePause()}
      />

      <main
        className={
          activePlugin
            ? "flex flex-1 flex-col overflow-hidden"
            : "flex-1 overflow-y-auto px-6 py-6"
        }
      >
        {activePage === "home" && <HomePage isDark={isDark} onNotify={notify} />}
        {activePage === "timeline" && (
          <TimelinePage onJumpToDelete={handleJumpToDelete} onNotify={notify} />
        )}
        {activePage === "categories" && <CategoriesPage onNotify={notify} />}
        {activePage === "plugins" && (
          <PluginsPage
            plugins={plugins}
            onReloadPlugins={reloadPlugins}
            onOpenPlugin={(id) => setActivePage(`plugin:${id}`)}
            onNotify={notify}
          />
        )}
        {activePage === "settings" && (
          <SettingsPage
            settings={settings}
            status={status}
            onSettingsChange={setSettings}
            onStatusChange={setStatus}
            onDataReloaded={reloadAllAppData}
            deletePreset={deletePreset}
            onClearDeletePreset={() => setDeletePreset(null)}
            onNotify={notify}
          />
        )}
        {activePlugin && (
          <PluginFrame
            plugin={activePlugin}
            isDark={isDark}
            onBackToPlugins={() => setActivePage("plugins")}
            onNotify={notify}
          />
        )}
      </main>

      {toast && (
        <div
          className={`fixed right-5 bottom-5 z-50 max-w-sm rounded-xl px-4 py-3 text-xs font-medium shadow-lg transition-all ${
            toast.type === "error"
              ? "bg-rose-600 text-white"
              : "bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900"
          }`}
        >
          {toast.message}
        </div>
      )}
    </div>
  );
}

export default App;
