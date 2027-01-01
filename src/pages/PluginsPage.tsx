import { useCallback, useEffect, useState } from "react";
import {
  AlertTriangle,
  ChevronDown,
  ChevronRight,
  Download,
  ExternalLink,
  FolderOpen,
  Globe,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
} from "lucide-react";
import { api } from "../api";
import { PluginIcon } from "../components/PluginIcon";
import type { BuiltinPluginTemplate, PluginInfo } from "../types";

interface PluginsPageProps {
  plugins: PluginInfo[];
  onReloadPlugins: () => Promise<void>;
  onOpenPlugin: (pluginId: string) => void;
  onNotify: (msg: string, type?: "info" | "error") => void;
}

const PERMISSION_LABELS: Record<string, string> = {
  "categories:read": "读取分类",
  "apps:read": "读取应用",
  "stats:read": "读取统计",
  "segments:read": "读取片段",
  "audio:read": "读取音频记录",
  "media:read": "读取媒体曲目与封面",
  "media:write": "修改媒体白名单与清理数据",
  storage: "本地存储",
  network: "联网权限 (HTTPS)",
};

const MANIFEST_EXAMPLE = `{
  "id": "my-plugin",
  "name": "我的自定义插件",
  "version": "1.0.0",
  "description": "插件简介",
  "author": "You",
  "icon": "sparkles",
  "entry": "index.html",
  "permissions": ["categories:read", "apps:read", "stats:read", "segments:read", "storage"],
  "libs": ["echarts"]
}`;

export function PluginsPage({
  plugins,
  onReloadPlugins,
  onOpenPlugin,
  onNotify,
}: PluginsPageProps) {
  const [templates, setTemplates] = useState<BuiltinPluginTemplate[]>([]);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [confirmResetId, setConfirmResetId] = useState<string | null>(null);
  const [showDevGuide, setShowDevGuide] = useState(false);

  const loadTemplates = useCallback(async () => {
    try {
      const list = await api.listBuiltinPluginTemplates();
      setTemplates(list);
    } catch (e) {
      onNotify(`获取示例模板失败: ${String(e)}`, "error");
    }
  }, [onNotify]);

  useEffect(() => {
    void loadTemplates();
  }, [loadTemplates]);

  const handleRefreshAll = async () => {
    setRefreshing(true);
    try {
      await Promise.all([onReloadPlugins(), loadTemplates()]);
      onNotify("已重新扫描 plugins 目录");
    } catch (e) {
      onNotify(`刷新插件列表失败: ${String(e)}`, "error");
    } finally {
      setRefreshing(false);
    }
  };

  const handleOpenDir = async () => {
    try {
      await api.openPluginsDir();
    } catch (e) {
      onNotify(`打开 plugins 目录失败: ${String(e)}`, "error");
    }
  };

  const handleInstallTemplate = async (templateId: string, overwrite: boolean) => {
    setBusyId(templateId);
    try {
      const info = await api.installBuiltinPluginTemplate(templateId, overwrite);
      await Promise.all([onReloadPlugins(), loadTemplates()]);
      setConfirmResetId(null);
      onNotify(
        overwrite
          ? `已重置官方模板「${info.name}」`
          : `已安装并启用「${info.name}」，可直接打开使用或修改源码`
      );
      if (!overwrite) {
        onOpenPlugin(info.id);
      }
    } catch (e) {
      onNotify(`操作失败: ${String(e)}`, "error");
    } finally {
      setBusyId(null);
    }
  };

  const handleToggleEnabled = async (plugin: PluginInfo) => {
    if (plugin.loadError) return;
    setBusyId(plugin.id);
    try {
      await api.setPluginEnabled(plugin.id, !plugin.enabled);
      await onReloadPlugins();
      onNotify(!plugin.enabled ? `已启用「${plugin.name}」` : `已停用「${plugin.name}」`);
    } catch (e) {
      onNotify(`切换插件状态失败: ${String(e)}`, "error");
    } finally {
      setBusyId(null);
    }
  };

  return (
    <div className="mx-auto max-w-5xl space-y-6 pb-8">
      {/* Header */}
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div>
          <h2 className="text-xl font-bold tracking-tight text-slate-900 dark:text-slate-100">
            插件扩展
          </h2>
          <p className="mt-1 text-xs text-slate-500 dark:text-slate-400">
            插件以隔离沙箱运行在本地 <code className="rounded bg-slate-100 px-1 py-0.5 dark:bg-slate-800">plugins/</code> 目录中，免编译修改、默认零联网、关闭窗口零后台内存。
          </p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => void handleOpenDir()}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs font-medium text-slate-700 transition hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200 dark:hover:bg-slate-800"
          >
            <FolderOpen className="h-3.5 w-3.5" />
            打开 plugins 目录
          </button>
          <button
            type="button"
            onClick={() => void handleRefreshAll()}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs font-medium text-slate-700 transition hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200 dark:hover:bg-slate-800"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${refreshing ? "animate-spin" : ""}`} />
            重新扫描
          </button>
        </div>
      </div>

      {/* Built-in Templates */}
      <section className="space-y-3">
        <h3 className="text-sm font-semibold text-slate-800 dark:text-slate-200">
          官方示例模板
        </h3>
        <div className="grid gap-3">
          {templates.map((tpl) => {
            const isBusy = busyId === tpl.id;
            const confirming = confirmResetId === tpl.id;
            return (
              <div
                key={tpl.id}
                className="flex flex-wrap items-center justify-between gap-4 rounded-2xl border border-slate-200 bg-white p-4 shadow-xs dark:border-slate-800 dark:bg-slate-900"
              >
                <div className="flex min-w-0 flex-1 items-start gap-3">
                  <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-indigo-50 text-indigo-600 dark:bg-indigo-500/15 dark:text-indigo-400">
                    <PluginIcon name={tpl.icon} className="h-5 w-5" />
                  </div>
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="text-sm font-semibold text-slate-900 dark:text-slate-100">
                        {tpl.name}
                      </span>
                      <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium text-slate-500 dark:bg-slate-800 dark:text-slate-400">
                        v{tpl.version}
                      </span>
                      {tpl.installed && (
                        <span className="rounded-full bg-emerald-50 px-2 py-0.5 text-[10px] font-semibold text-emerald-700 dark:bg-emerald-500/15 dark:text-emerald-300">
                          已释放到本地
                        </span>
                      )}
                    </div>
                    <p className="mt-1 text-xs text-slate-500 dark:text-slate-400">
                      {tpl.description}
                    </p>
                  </div>
                </div>

                <div className="flex shrink-0 items-center gap-2">
                  {!tpl.installed ? (
                    <button
                      type="button"
                      disabled={isBusy}
                      onClick={() => void handleInstallTemplate(tpl.id, false)}
                      className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 py-2 text-xs font-semibold text-white transition hover:bg-indigo-700 disabled:opacity-60"
                    >
                      <Download className="h-3.5 w-3.5" />
                      安装示例插件：{tpl.name}
                    </button>
                  ) : confirming ? (
                    <div className="flex items-center gap-2 rounded-lg border border-amber-300 bg-amber-50 px-2.5 py-1.5 dark:border-amber-700/60 dark:bg-amber-950/30">
                      <span className="text-[11px] font-medium text-amber-800 dark:text-amber-300">
                        将覆盖本地修改
                      </span>
                      <button
                        type="button"
                        disabled={isBusy}
                        onClick={() => void handleInstallTemplate(tpl.id, true)}
                        className="rounded bg-amber-600 px-2 py-1 text-[11px] font-semibold text-white hover:bg-amber-700"
                      >
                        确认重置
                      </button>
                      <button
                        type="button"
                        onClick={() => setConfirmResetId(null)}
                        className="rounded px-1.5 py-1 text-[11px] font-medium text-slate-600 hover:bg-white dark:text-slate-300 dark:hover:bg-slate-800"
                      >
                        取消
                      </button>
                    </div>
                  ) : (
                    <>
                      <button
                        type="button"
                        onClick={() => onOpenPlugin(tpl.id)}
                        className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-2 text-xs font-semibold text-white transition hover:bg-indigo-700"
                      >
                        <ExternalLink className="h-3.5 w-3.5" />
                        打开页面
                      </button>
                      <button
                        type="button"
                        onClick={() => setConfirmResetId(tpl.id)}
                        className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-2 text-xs font-medium text-slate-600 transition hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-300 dark:hover:bg-slate-700"
                      >
                        <RotateCcw className="h-3.5 w-3.5" />
                        重置官方模板
                      </button>
                    </>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </section>

      {/* Installed Local Plugins */}
      <section className="space-y-3">
        <div className="flex items-center justify-between">
          <h3 className="text-sm font-semibold text-slate-800 dark:text-slate-200">
            本地插件列表
          </h3>
          <span className="text-xs text-slate-400 dark:text-slate-500">
            共 {plugins.length} 个
          </span>
        </div>

        {plugins.length === 0 ? (
          <div className="rounded-2xl border border-dashed border-slate-300 bg-white px-6 py-10 text-center dark:border-slate-700 dark:bg-slate-900">
            <p className="text-sm font-medium text-slate-700 dark:text-slate-300">
              plugins/ 目录中还没有插件
            </p>
            <p className="mt-1 text-xs text-slate-500 dark:text-slate-400">
              点击上方「安装示例插件：游戏时间统计」释放模板，或手动将插件文件夹放入 plugins 目录后重新扫描。
            </p>
          </div>
        ) : (
          <div className="space-y-3">
            {plugins.map((plugin) => {
              const isBusy = busyId === plugin.id;
              return (
                <div
                  key={plugin.id}
                  className="rounded-2xl border border-slate-200 bg-white p-4 shadow-xs dark:border-slate-800 dark:bg-slate-900"
                >
                  <div className="flex flex-wrap items-start justify-between gap-4">
                    <div className="flex min-w-0 flex-1 items-start gap-3">
                      <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-300">
                        <PluginIcon name={plugin.icon} className="h-5 w-5" />
                      </div>
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="text-sm font-semibold text-slate-900 dark:text-slate-100">
                            {plugin.name}
                          </span>
                          <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] font-medium text-slate-500 dark:bg-slate-800 dark:text-slate-400">
                            v{plugin.version}
                          </span>
                          <code className="text-[11px] text-slate-400 dark:text-slate-500">
                            {plugin.id}
                          </code>
                          {plugin.hasNetworkPermission ? (
                            <span className="inline-flex items-center gap-1 rounded-full bg-amber-50 px-2 py-0.5 text-[10px] font-semibold text-amber-700 dark:bg-amber-500/15 dark:text-amber-300">
                              <Globe className="h-3 w-3" />
                              联网权限 (HTTPS)
                            </span>
                          ) : (
                            !plugin.loadError && (
                              <span className="inline-flex items-center gap-1 rounded-full bg-emerald-50 px-2 py-0.5 text-[10px] font-semibold text-emerald-700 dark:bg-emerald-500/15 dark:text-emerald-300">
                                <ShieldCheck className="h-3 w-3" />
                                纯离线沙箱
                              </span>
                            )
                          )}
                        </div>
                        {plugin.description && (
                          <p className="mt-1 text-xs text-slate-500 dark:text-slate-400">
                            {plugin.description}
                          </p>
                        )}
                        <div className="mt-2 flex flex-wrap items-center gap-1.5">
                          {plugin.permissions.map((perm) => (
                            <span
                              key={perm}
                              className={`rounded-md px-1.5 py-0.5 text-[10px] font-medium ${
                                perm === "network" || perm === "media:write"
                                  ? "bg-amber-100 text-amber-800 dark:bg-amber-500/20 dark:text-amber-200"
                                  : "bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-300"
                              }`}
                            >
                              {PERMISSION_LABELS[perm] ?? perm}
                            </span>
                          ))}
                          {plugin.libs.map((lib) => (
                            <span
                              key={lib}
                              className="rounded-md bg-indigo-50 px-1.5 py-0.5 text-[10px] font-medium text-indigo-700 dark:bg-indigo-500/15 dark:text-indigo-300"
                            >
                              库: {lib}
                            </span>
                          ))}
                        </div>
                        <p className="mt-2 truncate text-[11px] text-slate-400 dark:text-slate-500" title={plugin.dirPath}>
                          路径：{plugin.dirPath}
                        </p>
                      </div>
                    </div>

                    <div className="flex shrink-0 items-center gap-3">
                      {plugin.enabled && !plugin.loadError && (
                        <button
                          type="button"
                          onClick={() => onOpenPlugin(plugin.id)}
                          className="rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
                        >
                          打开
                        </button>
                      )}
                      <button
                        type="button"
                        role="switch"
                        aria-checked={plugin.enabled}
                        disabled={isBusy || Boolean(plugin.loadError)}
                        onClick={() => void handleToggleEnabled(plugin)}
                        className={`relative inline-flex h-6 w-11 shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${
                          plugin.enabled
                            ? "bg-indigo-600"
                            : "bg-slate-300 dark:bg-slate-700"
                        }`}
                      >
                        <span
                          className={`inline-block h-4 w-4 transform rounded-full bg-white shadow transition-transform ${
                            plugin.enabled ? "translate-x-6" : "translate-x-1"
                          }`}
                        />
                      </button>
                    </div>
                  </div>

                  {plugin.loadError && (
                    <div className="mt-3 flex items-start gap-2 rounded-xl border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-700 dark:border-rose-900/50 dark:bg-rose-950/30 dark:text-rose-300">
                      <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
                      <span className="break-all">清单校验失败：{plugin.loadError}</span>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* Collapsible Developer Guide */}
      <section className="rounded-2xl border border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900">
        <button
          type="button"
          onClick={() => setShowDevGuide((v) => !v)}
          className="flex w-full items-center justify-between px-4 py-3 text-left text-sm font-semibold text-slate-800 dark:text-slate-200"
        >
          <span>开发者速查（manifest.json 与 window.TimeTrace SDK）</span>
          {showDevGuide ? (
            <ChevronDown className="h-4 w-4 text-slate-400" />
          ) : (
            <ChevronRight className="h-4 w-4 text-slate-400" />
          )}
        </button>
        {showDevGuide && (
          <div className="space-y-4 border-t border-slate-200 px-4 py-4 text-xs dark:border-slate-800">
            <div>
              <p className="font-semibold text-slate-700 dark:text-slate-300">
                1. manifest.json 示例
              </p>
              <pre className="mt-2 overflow-x-auto rounded-xl bg-slate-900 p-3 text-[11px] leading-relaxed text-slate-100 dark:bg-slate-950">
                {MANIFEST_EXAMPLE}
              </pre>
            </div>
            <div>
              <p className="font-semibold text-slate-700 dark:text-slate-300">
                2. 可用 SDK 方法（按权限自动放行）
              </p>
              <ul className="mt-2 space-y-1 text-slate-600 dark:text-slate-400">
                <li><code>TimeTrace.getTheme()</code> / <code>onThemeChange(cb)</code> — 默认可用，同步明暗主题</li>
                <li><code>TimeTrace.getPluginMeta()</code> — 默认可用，获取当前插件元信息</li>
                <li><code>TimeTrace.getCategories()</code> — 需 <code>categories:read</code></li>
                <li><code>TimeTrace.getApps(includeIgnored?)</code> — 需 <code>apps:read</code></li>
                <li><code>TimeTrace.getStats(startTs, endTs)</code> — 需 <code>stats:read</code></li>
                <li><code>TimeTrace.querySegments({`{ startTs, endTs, appIds }`})</code> — 需 <code>segments:read</code></li>
                <li><code>TimeTrace.queryAudioSegments({`{ startTs, endTs, appIds }`})</code> — 需 <code>audio:read</code>（启用后宿主按需开启 WASAPI 多设备音频采集）</li>
                <li><code>TimeTrace.getNowPlaying()</code> / <code>queryMediaPlays(...)</code> / <code>getMediaCovers(hashes)</code> / <code>getMediaTrackedApps()</code> / <code>getMediaRetentionSettings()</code> / <code>previewMediaCleanup(...)</code> — 需 <code>media:read</code>（仅读取白名单应用 SMTC 曲目与封面）</li>
                <li><code>TimeTrace.setMediaTrackedApps(appKeys)</code> / <code>setMediaRetentionSettings(...)</code> / <code>runMediaCleanup(...)</code> — 需 <code>media:write</code>（修改白名单、保留策略与执行清理）</li>
                <li><code>TimeTrace.storage.get()</code> / <code>set(data)</code> — 需 <code>storage</code>（独立保存至 plugin_data/）</li>
                <li>声明 <code>"network"</code> 权限后，沙箱 CSP 额外放行 HTTPS 请求与外链图片/字体。</li>
                <li>声明 <code>"libs": ["echarts"]</code> 可直接使用宿主注入的本地 <code>window.echarts</code>。</li>
              </ul>
            </div>
          </div>
        )}
      </section>
    </div>
  );
}
