import { useCallback, useEffect, useState } from "react";
import { api } from "./api";
import { Sidebar } from "./components/Sidebar";
import { CategoriesPage } from "./pages/CategoriesPage";
import { HomePage } from "./pages/HomePage";
import { SettingsPage } from "./pages/SettingsPage";
import { TimelinePage } from "./pages/TimelinePage";
import type { AppSettings, DeleteRangePreset, NavPage, TrackingStatus } from "./types";

interface ToastState {
  id: number;
  message: string;
  type: "info" | "error";
}

export function App() {
  const [activePage, setActivePage] = useState<NavPage>("home");
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [status, setStatus] = useState<TrackingStatus | null>(null);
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

  useEffect(() => {
    let active = true;
    void (async () => {
      try {
        const [s, st] = await Promise.all([api.getSettings(), api.getTrackingStatus()]);
        if (!active) return;
        setSettings(s);
        setStatus(st);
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

    return () => {
      active = false;
      clearInterval(timer);
      if (unlisten) unlisten();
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

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-slate-50 text-slate-900 dark:bg-slate-950 dark:text-slate-100">
      <Sidebar
        activePage={activePage}
        onSelectPage={setActivePage}
        status={status}
        onTogglePause={() => void handleTogglePause()}
      />

      <main className="flex-1 overflow-y-auto px-6 py-6">
        {activePage === "home" && <HomePage isDark={isDark} onNotify={notify} />}
        {activePage === "timeline" && (
          <TimelinePage onJumpToDelete={handleJumpToDelete} onNotify={notify} />
        )}
        {activePage === "categories" && <CategoriesPage onNotify={notify} />}
        {activePage === "settings" && (
          <SettingsPage
            settings={settings}
            status={status}
            onSettingsChange={setSettings}
            onStatusChange={setStatus}
            deletePreset={deletePreset}
            onClearDeletePreset={() => setDeletePreset(null)}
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
