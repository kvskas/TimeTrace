import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AlertTriangle, ArrowLeft, Globe, RefreshCw } from "lucide-react";
import { api } from "../api";
import type { PluginBundle, PluginInfo } from "../types";
import { PluginIcon } from "./PluginIcon";

interface PluginFrameProps {
  plugin: PluginInfo;
  isDark: boolean;
  onBackToPlugins: () => void;
  onNotify: (msg: string, type?: "info" | "error") => void;
}

interface BridgeRequestMessage {
  __timetrace: true;
  type: "request";
  token: string;
  id: number;
  method: string;
  params?: Record<string, unknown>;
}

const RPC_PERMISSION_MAP: Record<string, string | null> = {
  getPluginMeta: null,
  getTheme: null,
  getDevices: null,
  getCategories: "categories:read",
  getApps: "apps:read",
  getStats: "stats:read",
  querySegments: "segments:read",
  queryAudioSegments: "audio:read",
  getNowPlaying: "media:read",
  queryMediaPlays: "media:read",
  getMediaCovers: "media:read",
  getMediaTrackedApps: "media:read",
  setMediaTrackedApps: "media:write",
  getMediaRetentionSettings: "media:read",
  setMediaRetentionSettings: "media:write",
  previewMediaCleanup: "media:read",
  runMediaCleanup: "media:write",
  "storage.get": "storage",
  "storage.set": "storage",
};

const DATA_READ_PERMISSIONS = [
  "categories:read",
  "apps:read",
  "stats:read",
  "segments:read",
  "audio:read",
  "media:read",
];

function generateToken(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 12)}`;
}

function generateScriptNonce(): string {
  const bytes = new Uint8Array(16);
  if (typeof crypto !== "undefined" && typeof crypto.getRandomValues === "function") {
    crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < bytes.length; i += 1) {
      bytes[i] = Math.floor(Math.random() * 256);
    }
  }
  let binary = "";
  bytes.forEach((b) => {
    binary += String.fromCharCode(b);
  });
  return btoa(binary);
}

function escapeClosingScript(js: string): string {
  return js.replace(/<\/script/gi, "<\\/script");
}

function buildCsp(hasNetworkPermission: boolean, scriptNonce: string): string {
  if (hasNetworkPermission) {
    return [
      "default-src 'none'",
      `script-src 'nonce-${scriptNonce}' https:`,
      "style-src 'unsafe-inline' https:",
      "img-src data: blob: https:",
      "font-src data: https:",
      "connect-src https:",
      "base-uri 'none'",
      "object-src 'none'",
      "form-action 'none'",
    ].join("; ");
  }
  return [
    "default-src 'none'",
    `script-src 'nonce-${scriptNonce}'`,
    "style-src 'unsafe-inline'",
    "img-src data: blob:",
    "font-src data:",
    "connect-src 'none'",
    "base-uri 'none'",
    "object-src 'none'",
    "form-action 'none'",
  ].join("; ");
}

function buildBridgeScript(params: {
  token: string;
  pluginMeta: { id: string; name: string; version: string; permissions: string[]; libs: string[] };
  initialTheme: "dark" | "light";
}): string {
  const safeToken = JSON.stringify(params.token);
  const safeMeta = JSON.stringify(params.pluginMeta);
  const safeTheme = JSON.stringify(params.initialTheme);

  return `(function(){
  "use strict";
  const TOKEN = ${safeToken};
  const META = ${safeMeta};
  let currentTheme = ${safeTheme};
  let nextId = 1;
  const pending = new Map();
  const themeListeners = new Set();
  const dataListeners = new Set();
  const nowPlayingListeners = new Set();

  function applyRootTheme(t) {
    currentTheme = t === "dark" ? "dark" : "light";
    document.documentElement.classList.toggle("dark", currentTheme === "dark");
    document.documentElement.setAttribute("data-theme", currentTheme);
  }
  applyRootTheme(currentTheme);

  window.addEventListener("message", function(event) {
    const msg = event.data;
    if (!msg || msg.__timetrace !== true || msg.token !== TOKEN) return;
    if (msg.type === "response") {
      const entry = pending.get(msg.id);
      if (!entry) return;
      pending.delete(msg.id);
      if (msg.ok) {
        entry.resolve(msg.result);
      } else {
        entry.reject(new Error(msg.error || "Plugin RPC failed"));
      }
    } else if (msg.type === "event") {
      if (msg.name === "theme-change") {
        applyRootTheme(msg.payload);
        themeListeners.forEach(function(cb) {
          try { cb(currentTheme); } catch (_) {}
        });
      } else if (msg.name === "data-updated") {
        dataListeners.forEach(function(cb) {
          try { cb(msg.payload); } catch (_) {}
        });
      } else if (msg.name === "now-playing-updated") {
        nowPlayingListeners.forEach(function(cb) {
          try { cb(msg.payload); } catch (_) {}
        });
      }
    }
  });

  function call(method, params) {
    return new Promise(function(resolve, reject) {
      const id = nextId++;
      pending.set(id, { resolve: resolve, reject: reject });
      window.parent.postMessage({
        __timetrace: true,
        type: "request",
        token: TOKEN,
        id: id,
        method: method,
        params: params || {}
      }, "*");
    });
  }

  window.TimeTrace = {
    getPluginMeta: function() { return Promise.resolve(META); },
    getTheme: function() { return Promise.resolve(currentTheme); },
    getDevices: function() { return call("getDevices"); },
    onThemeChange: function(cb) {
      if (typeof cb === "function") themeListeners.add(cb);
      return function() { themeListeners.delete(cb); };
    },
    onDataUpdated: function(cb) {
      if (typeof cb === "function") dataListeners.add(cb);
      return function() { dataListeners.delete(cb); };
    },
    onNowPlayingUpdated: function(cb) {
      if (typeof cb === "function") nowPlayingListeners.add(cb);
      return function() { nowPlayingListeners.delete(cb); };
    },
    getCategories: function() { return call("getCategories"); },
    getApps: function(includeIgnored) {
      return call("getApps", { includeIgnored: includeIgnored !== false });
    },
    getStats: function(startTs, endTs) {
      return call("getStats", { startTs: startTs, endTs: endTs });
    },
    querySegments: function(params) {
      return call("querySegments", params || {});
    },
    queryAudioSegments: function(params) {
      return call("queryAudioSegments", params || {});
    },
    getNowPlaying: function(params) {
      return call("getNowPlaying", params || {});
    },
    queryMediaPlays: function(params) {
      return call("queryMediaPlays", params || {});
    },
    getMediaCovers: function(hashes) {
      return call("getMediaCovers", { hashes: Array.isArray(hashes) ? hashes : [] });
    },
    getMediaTrackedApps: function() {
      return call("getMediaTrackedApps");
    },
    setMediaTrackedApps: function(appKeys) {
      return call("setMediaTrackedApps", { appKeys: Array.isArray(appKeys) ? appKeys : [] });
    },
    getMediaRetentionSettings: function() {
      return call("getMediaRetentionSettings");
    },
    setMediaRetentionSettings: function(enabled, retentionDays) {
      return call("setMediaRetentionSettings", { enabled: Boolean(enabled), retentionDays: retentionDays });
    },
    previewMediaCleanup: function(retentionDays) {
      return call("previewMediaCleanup", { retentionDays: typeof retentionDays === "number" ? retentionDays : null });
    },
    runMediaCleanup: function(retentionDays) {
      return call("runMediaCleanup", { retentionDays: typeof retentionDays === "number" ? retentionDays : null });
    },
    storage: {
      get: function() { return call("storage.get"); },
      set: function(data) { return call("storage.set", { data: data }); }
    }
  };
})();`;
}

function isExternalHttpUrl(raw: string | null): boolean {
  if (!raw) return false;
  const lower = raw.trim().toLowerCase();
  return lower.startsWith("http://") || lower.startsWith("https://") || lower.startsWith("//");
}

function buildSandboxedSrcDoc(params: {
  rawHtml: string;
  csp: string;
  scriptNonce: string;
  bridgeCode: string;
  echartsCode: string | null;
  hasNetworkPermission: boolean;
}): string {
  const parser = new DOMParser();
  const doc = parser.parseFromString(params.rawHtml, "text/html");

  // Remove any plugin-supplied CSP/refresh meta tags and base tags
  doc.querySelectorAll("meta").forEach((meta) => {
    const equiv = (meta.getAttribute("http-equiv") ?? "").trim().toLowerCase();
    if (equiv === "content-security-policy" || equiv === "refresh") {
      meta.remove();
    }
  });
  doc.querySelectorAll("base").forEach((el) => el.remove());

  if (!params.hasNetworkPermission) {
    doc.querySelectorAll("script[src]").forEach((el) => el.remove());
    doc.querySelectorAll("link[href]").forEach((el) => {
      if (isExternalHttpUrl(el.getAttribute("href"))) {
        el.remove();
      }
    });
  }

  // Authorize legitimate bundled inline scripts with the per-load nonce
  doc.querySelectorAll("script").forEach((el) => {
    if (!el.hasAttribute("src")) {
      el.setAttribute("nonce", params.scriptNonce);
    }
  });

  const head = doc.head ?? doc.createElement("head");
  if (!doc.head) {
    doc.documentElement.insertBefore(head, doc.documentElement.firstChild);
  }

  const cspMeta = doc.createElement("meta");
  cspMeta.setAttribute("http-equiv", "Content-Security-Policy");
  cspMeta.setAttribute("content", params.csp);

  const bridgeEl = doc.createElement("script");
  bridgeEl.setAttribute("nonce", params.scriptNonce);
  bridgeEl.textContent = escapeClosingScript(params.bridgeCode);

  const nodesToPrepend: Node[] = [cspMeta, bridgeEl];
  if (params.echartsCode) {
    const echartsEl = doc.createElement("script");
    echartsEl.setAttribute("nonce", params.scriptNonce);
    echartsEl.textContent = escapeClosingScript(params.echartsCode);
    nodesToPrepend.push(echartsEl);
  }

  const firstChild = head.firstChild;
  for (const node of nodesToPrepend) {
    head.insertBefore(node, firstChild);
  }

  return `<!DOCTYPE html>\n${doc.documentElement.outerHTML}`;
}

export function PluginFrame({ plugin, isDark, onBackToPlugins, onNotify }: PluginFrameProps) {
  const iframeRef = useRef<HTMLIFrameElement | null>(null);
  const [bundle, setBundle] = useState<PluginBundle | null>(null);
  const [echartsRaw, setEchartsRaw] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadNonce, setReloadNonce] = useState(0);
  const isDarkRef = useRef(isDark);
  isDarkRef.current = isDark;

  const { token, scriptNonce } = useMemo(
    () => ({ token: generateToken(), scriptNonce: generateScriptNonce() }),
    [plugin.id, reloadNonce]
  );

  const loadReqIdRef = useRef(0);
  const load = useCallback(async () => {
    const reqId = ++loadReqIdRef.current;
    setLoading(true);
    setLoadError(null);
    try {
      const nextBundle = await api.loadPluginBundle(plugin.id);
      if (reqId !== loadReqIdRef.current) return;
      if (nextBundle.libs.includes("echarts")) {
        const mod = await import("echarts/dist/echarts.min.js?raw");
        if (reqId !== loadReqIdRef.current) return;
        setEchartsRaw(escapeClosingScript(mod.default));
      } else {
        setEchartsRaw(null);
      }
      setBundle(nextBundle);
    } catch (e) {
      if (reqId !== loadReqIdRef.current) return;
      setBundle(null);
      setLoadError(String(e));
    } finally {
      if (reqId === loadReqIdRef.current) {
        setLoading(false);
      }
    }
  }, [plugin.id]);

  useEffect(() => {
    void load();
  }, [load, reloadNonce]);

  const srcDoc = useMemo(() => {
    if (!bundle) return "";
    const csp = buildCsp(bundle.hasNetworkPermission, scriptNonce);
    const bridgeCode = buildBridgeScript({
      token,
      pluginMeta: {
        id: plugin.id,
        name: plugin.name,
        version: plugin.version,
        permissions: bundle.permissions,
        libs: bundle.libs,
      },
      initialTheme: isDarkRef.current ? "dark" : "light",
    });
    return buildSandboxedSrcDoc({
      rawHtml: bundle.html,
      csp,
      scriptNonce,
      bridgeCode,
      echartsCode: bundle.libs.includes("echarts") && echartsRaw ? echartsRaw : null,
      hasNetworkPermission: bundle.hasNetworkPermission,
    });
  }, [bundle, echartsRaw, token, scriptNonce, plugin.id, plugin.name, plugin.version]);

  // Push theme changes into sandboxed iframe
  useEffect(() => {
    const win = iframeRef.current?.contentWindow;
    if (!win || !bundle) return;
    win.postMessage(
      {
        __timetrace: true,
        type: "event",
        token,
        name: "theme-change",
        payload: isDark ? "dark" : "light",
      },
      "*"
    );
  }, [isDark, token, bundle]);

  // Forward device sync & live now-playing events into sandboxed plugin iframe (permission-gated)
  useEffect(() => {
    if (!bundle) return;
    let active = true;
    const permSet = new Set(bundle.permissions);
    const canReceiveDataUpdates = DATA_READ_PERMISSIONS.some((perm) => permSet.has(perm));
    const canReceiveNowPlaying = permSet.has("media:read");
    const unlisteners: Array<() => void> = [];

    if (canReceiveDataUpdates) {
      void api.onDeviceSyncCompleted((payload) => {
        const win = iframeRef.current?.contentWindow;
        if (!win || !active) return;
        win.postMessage(
          { __timetrace: true, type: "event", token, name: "data-updated", payload },
          "*"
        );
      }).then((u) => {
        if (active) unlisteners.push(u);
        else u();
      });
    }
    if (canReceiveNowPlaying) {
      void api.onNowPlayingUpdated((payload) => {
        const win = iframeRef.current?.contentWindow;
        if (!win || !active) return;
        win.postMessage(
          { __timetrace: true, type: "event", token, name: "now-playing-updated", payload },
          "*"
        );
      }).then((u) => {
        if (active) unlisteners.push(u);
        else u();
      });
    }
    return () => {
      active = false;
      unlisteners.forEach((u) => u());
    };
  }, [bundle, token]);

  // Handle RPC calls from plugin iframe
  useEffect(() => {
    if (!bundle) return;
    const permSet = new Set(bundle.permissions);

    const handleMessage = async (event: MessageEvent) => {
      if (event.source !== iframeRef.current?.contentWindow) return;
      const msg = event.data as Partial<BridgeRequestMessage> | null;
      if (
        !msg ||
        msg.__timetrace !== true ||
        msg.type !== "request" ||
        msg.token !== token ||
        typeof msg.id !== "number" ||
        typeof msg.method !== "string"
      ) {
        return;
      }

      const targetWin = iframeRef.current?.contentWindow;
      const reply = (ok: boolean, payload: unknown) => {
        if (!targetWin) return;
        targetWin.postMessage(
          ok
            ? { __timetrace: true, type: "response", token, id: msg.id, ok: true, result: payload }
            : {
                __timetrace: true,
                type: "response",
                token,
                id: msg.id,
                ok: false,
                error: String(payload),
              },
          "*"
        );
      };

      if (!(msg.method in RPC_PERMISSION_MAP)) {
        reply(false, `未知的 SDK 方法: ${msg.method}`);
        return;
      }
      const requiredPerm = RPC_PERMISSION_MAP[msg.method];
      if (requiredPerm && !permSet.has(requiredPerm)) {
        reply(false, `插件未声明权限 "${requiredPerm}"`);
        return;
      }

      const p = msg.params ?? {};
      try {
        switch (msg.method) {
          case "getPluginMeta":
            reply(true, {
              id: plugin.id,
              name: plugin.name,
              version: plugin.version,
              permissions: bundle.permissions,
              libs: bundle.libs,
            });
            break;
          case "getTheme":
            reply(true, isDarkRef.current ? "dark" : "light");
            break;
          case "getDevices":
            reply(true, await api.listDevices());
            break;
          case "getCategories":
            reply(true, await api.listCategories());
            break;
          case "getApps":
            reply(true, await api.listApps(p.includeIgnored !== false));
            break;
          case "getStats": {
            const startTs = Number(p.startTs);
            const endTs = Number(p.endTs);
            if (!Number.isFinite(startTs) || !Number.isFinite(endTs)) {
              reply(false, "getStats 参数 startTs / endTs 必须为数字");
              return;
            }
            const deviceId = typeof p.deviceId === "string" ? p.deviceId : null;
            reply(true, await api.getHomeStats(Math.floor(startTs), Math.floor(endTs), deviceId));
            break;
          }
          case "querySegments": {
            const startTs =
              typeof p.startTs === "number" && Number.isFinite(p.startTs)
                ? Math.floor(p.startTs)
                : null;
            const endTs =
              typeof p.endTs === "number" && Number.isFinite(p.endTs)
                ? Math.floor(p.endTs)
                : null;
            const appIds = Array.isArray(p.appIds)
              ? p.appIds
                  .map((x) => Number(x))
                  .filter((n) => Number.isFinite(n))
                  .map((n) => Math.floor(n))
              : null;
            const deviceId = typeof p.deviceId === "string" ? p.deviceId : null;
            reply(true, await api.queryPluginSegments({ startTs, endTs, appIds, deviceId }));
            break;
          }
          case "queryAudioSegments": {
            const startTs =
              typeof p.startTs === "number" && Number.isFinite(p.startTs)
                ? Math.floor(p.startTs)
                : null;
            const endTs =
              typeof p.endTs === "number" && Number.isFinite(p.endTs)
                ? Math.floor(p.endTs)
                : null;
            const appIds = Array.isArray(p.appIds)
              ? p.appIds
                  .map((x) => Number(x))
                  .filter((n) => Number.isFinite(n))
                  .map((n) => Math.floor(n))
              : null;
            const deviceId = typeof p.deviceId === "string" ? p.deviceId : null;
            reply(true, await api.queryPluginAudioSegments({ startTs, endTs, appIds, deviceId }));
            break;
          }
          case "getNowPlaying": {
            const deviceId = typeof p.deviceId === "string" ? p.deviceId : null;
            reply(true, await api.getPluginNowPlaying(deviceId));
            break;
          }
          case "queryMediaPlays": {
            const startTs =
              typeof p.startTs === "number" && Number.isFinite(p.startTs)
                ? Math.floor(p.startTs)
                : null;
            const endTs =
              typeof p.endTs === "number" && Number.isFinite(p.endTs)
                ? Math.floor(p.endTs)
                : null;
            const appIds = Array.isArray(p.appIds)
              ? p.appIds
                  .map((x) => Number(x))
                  .filter((n) => Number.isFinite(n))
                  .map((n) => Math.floor(n))
              : null;
            const deviceId = typeof p.deviceId === "string" ? p.deviceId : null;
            reply(true, await api.queryPluginMediaPlays({ startTs, endTs, appIds, deviceId }));
            break;
          }
          case "getMediaCovers": {
            const hashes = Array.isArray(p.hashes)
              ? p.hashes.filter((h): h is string => typeof h === "string")
              : [];
            reply(true, await api.getPluginMediaCovers(hashes));
            break;
          }
          case "getMediaTrackedApps":
            reply(true, await api.getPluginMediaTrackedApps());
            break;
          case "setMediaTrackedApps": {
            const appKeys = Array.isArray(p.appKeys)
              ? p.appKeys.filter((k): k is string => typeof k === "string")
              : [];
            reply(true, await api.setPluginMediaTrackedApps(appKeys));
            break;
          }
          case "getMediaRetentionSettings":
            reply(true, await api.getPluginMediaRetentionSettings());
            break;
          case "setMediaRetentionSettings": {
            const enabled = Boolean(p.enabled);
            const retentionDays = Number(p.retentionDays);
            if (!Number.isFinite(retentionDays) || retentionDays < 1 || retentionDays > 3650) {
              reply(false, "retentionDays 必须为 1~3650 之间的数字");
              return;
            }
            reply(
              true,
              await api.setPluginMediaRetentionSettings(enabled, Math.floor(retentionDays))
            );
            break;
          }
          case "previewMediaCleanup": {
            const retentionDays =
              typeof p.retentionDays === "number" && Number.isFinite(p.retentionDays)
                ? Math.floor(p.retentionDays)
                : null;
            reply(true, await api.previewPluginMediaCleanup(retentionDays));
            break;
          }
          case "runMediaCleanup": {
            const retentionDays =
              typeof p.retentionDays === "number" && Number.isFinite(p.retentionDays)
                ? Math.floor(p.retentionDays)
                : null;
            if (retentionDays !== null && (retentionDays < 1 || retentionDays > 3650)) {
              reply(false, "retentionDays 必须为 1~3650 之间的数字");
              return;
            }
            reply(true, await api.runPluginMediaCleanup(retentionDays));
            break;
          }
          case "storage.get":
            reply(true, await api.getPluginStorage(plugin.id));
            break;
          case "storage.set":
            await api.setPluginStorage(plugin.id, p.data ?? null);
            reply(true, true);
            break;
        }
      } catch (err) {
        reply(false, err);
      }
    };

    window.addEventListener("message", handleMessage);
    return () => window.removeEventListener("message", handleMessage);
  }, [bundle, token, plugin.id, plugin.name, plugin.version]);

  const handleHotReload = () => {
    setReloadNonce((n) => n + 1);
    onNotify(`已重新加载插件「${plugin.name}」`);
  };

  return (
    <div className="flex h-full w-full flex-col overflow-hidden">
      {/* Compact plugin header */}
      <div className="flex shrink-0 items-center justify-between gap-3 border-b border-slate-200 bg-white px-5 py-2.5 dark:border-slate-800 dark:bg-slate-900">
        <div className="flex min-w-0 items-center gap-2.5">
          <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-indigo-50 text-indigo-600 dark:bg-indigo-500/15 dark:text-indigo-400">
            <PluginIcon name={plugin.icon} className="h-4 w-4" />
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <span className="truncate text-sm font-semibold text-slate-900 dark:text-slate-100">
                {plugin.name}
              </span>
              <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium text-slate-500 dark:bg-slate-800 dark:text-slate-400">
                v{plugin.version}
              </span>
              {bundle?.hasNetworkPermission && (
                <span
                  className="inline-flex items-center gap-1 rounded-full bg-amber-50 px-2 py-0.5 text-[10px] font-semibold text-amber-700 dark:bg-amber-500/15 dark:text-amber-300"
                  title="该插件在 manifest.json 中声明了 network 权限，可访问 HTTPS 外部资源"
                >
                  <Globe className="h-3 w-3" />
                  已开启联网权限
                </span>
              )}
            </div>
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <button
            type="button"
            onClick={handleHotReload}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-600 transition hover:bg-slate-50 hover:text-slate-900 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-300 dark:hover:bg-slate-700"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            刷新插件
          </button>
          <button
            type="button"
            onClick={onBackToPlugins}
            className="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-600 transition hover:bg-slate-50 hover:text-slate-900 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-300 dark:hover:bg-slate-700"
          >
            <ArrowLeft className="h-3.5 w-3.5" />
            插件管理
          </button>
        </div>
      </div>

      {/* Content */}
      {loading && !bundle ? (
        <div className="flex flex-1 items-center justify-center text-sm text-slate-500 dark:text-slate-400">
          正在加载插件资源…
        </div>
      ) : loadError ? (
        <div className="flex flex-1 items-center justify-center p-6">
          <div className="max-w-lg rounded-2xl border border-rose-200 bg-rose-50 p-6 text-rose-800 dark:border-rose-900/50 dark:bg-rose-950/30 dark:text-rose-200">
            <div className="flex items-center gap-2 font-semibold">
              <AlertTriangle className="h-5 w-5" />
              <span>插件加载失败</span>
            </div>
            <p className="mt-2 break-all text-xs leading-relaxed opacity-90">{loadError}</p>
            <div className="mt-4 flex gap-2">
              <button
                type="button"
                onClick={handleHotReload}
                className="rounded-lg bg-rose-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-rose-700"
              >
                重试加载
              </button>
              <button
                type="button"
                onClick={onBackToPlugins}
                className="rounded-lg border border-rose-300 bg-white px-3 py-1.5 text-xs font-medium text-rose-700 dark:border-rose-800 dark:bg-slate-900 dark:text-rose-300"
              >
                返回插件管理
              </button>
            </div>
          </div>
        </div>
      ) : (
        <iframe
          key={`${plugin.id}-${reloadNonce}`}
          ref={iframeRef}
          title={plugin.name}
          sandbox="allow-scripts"
          srcDoc={srcDoc}
          className="w-full flex-1 border-0 bg-slate-50 dark:bg-slate-950"
        />
      )}
    </div>
  );
}
