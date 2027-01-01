import { useCallback, useEffect, useState } from "react";
import QRCode from "qrcode";
import {
  Check,
  Copy,
  Edit3,
  Eye,
  EyeOff,
  RefreshCw,
  Smartphone,
  Trash2,
  Upload,
  Wifi,
  WifiOff,
  X,
} from "lucide-react";
import { api } from "../api";
import type { DeviceInfo, LanSyncStatus } from "../types";
import { formatDateTime, formatDuration } from "../utils/time";

interface MobileSyncSectionProps {
  onDataReloaded: () => Promise<void>;
  onNotify: (msg: string, type?: "info" | "error") => void;
}

export function MobileSyncSection({
  onDataReloaded,
  onNotify,
}: MobileSyncSectionProps) {
  const [syncStatus, setSyncStatus] = useState<LanSyncStatus | null>(null);
  const [devices, setDevices] = useState<DeviceInfo[]>([]);
  const [loading, setLoading] = useState(false);
  const [toggling, setToggling] = useState(false);
  const [importing, setImporting] = useState(false);
  const [savingAutoStart, setSavingAutoStart] = useState(false);
  const [resettingToken, setResettingToken] = useState(false);
  const [selectedIp, setSelectedIp] = useState<string>("");
  const [qrDataUrl, setQrDataUrl] = useState<string>("");
  const [showToken, setShowToken] = useState(false);
  const [copiedUri, setCopiedUri] = useState(false);
  const [editingDeviceId, setEditingDeviceId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

  const loadSyncState = useCallback(async () => {
    setLoading(true);
    try {
      const [st, devList] = await Promise.all([
        api.getLanSyncStatus(),
        api.listDevices(),
      ]);
      setSyncStatus(st);
      setDevices(devList);
      setSelectedIp(st.selectedIp ?? st.lanIps[0] ?? "");
    } catch (err) {
      onNotify(`加载手机同步状态失败：${String(err)}`, "error");
    } finally {
      setLoading(false);
    }
  }, [onNotify]);

  useEffect(() => {
    void loadSyncState();
  }, [loadSyncState]);

  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | null = null;
    void api
      .onDeviceSyncCompleted(() => {
        void loadSyncState();
      })
      .then((fn) => {
        if (active) unlisten = fn;
        else fn();
      });
    return () => {
      active = false;
      if (unlisten) unlisten();
    };
  }, [loadSyncState]);

  useEffect(() => {
    const uri = syncStatus?.pairingUri;
    if (!syncStatus?.running || !uri) {
      setQrDataUrl("");
      return;
    }
    let cancelled = false;
    void QRCode.toDataURL(uri, {
      width: 184,
      margin: 1,
      errorCorrectionLevel: "M",
      color: {
        dark: "#0f172a",
        light: "#ffffff",
      },
    })
      .then((url) => {
        if (!cancelled) setQrDataUrl(url);
      })
      .catch(() => {
        if (!cancelled) setQrDataUrl("");
      });
    return () => {
      cancelled = true;
    };
  }, [syncStatus?.running, syncStatus?.pairingUri]);

  const handleToggleServer = async () => {
    setToggling(true);
    try {
      if (syncStatus?.running) {
        const next = await api.stopLanSyncServer();
        setSyncStatus(next);
        onNotify("已关闭局域网同步接收服务");
      } else {
        const next = await api.startLanSyncServer(null, selectedIp || null);
        setSyncStatus(next);
        setSelectedIp(next.selectedIp ?? next.lanIps[0] ?? "");
        onNotify(`局域网同步服务已启动（端口 ${next.port ?? ""}）`);
      }
    } catch (err) {
      onNotify(`切换局域网同步服务失败：${String(err)}`, "error");
    } finally {
      setToggling(false);
    }
  };

  const handleToggleAutoStart = async (enabled: boolean) => {
    setSavingAutoStart(true);
    try {
      const next = await api.setLanSyncAutoStart(enabled);
      setSyncStatus(next);
      setSelectedIp(next.selectedIp ?? next.lanIps[0] ?? "");
      onNotify(
        enabled
          ? "已开启随 TimeTrace 启动自动接收局域网同步"
          : "已关闭启动自动接收（当前服务保持不变）"
      );
    } catch (err) {
      onNotify(`更新自动接收设置失败：${String(err)}`, "error");
    } finally {
      setSavingAutoStart(false);
    }
  };

  const handleIpChange = async (ip: string) => {
    setSelectedIp(ip);
    if (!syncStatus?.running) return;
    try {
      const next = await api.startLanSyncServer(syncStatus.port, ip);
      setSyncStatus(next);
    } catch (err) {
      onNotify(`切换监听网卡地址失败：${String(err)}`, "error");
    }
  };

  const handleResetToken = async () => {
    setResettingToken(true);
    try {
      const next = await api.resetSyncToken();
      setSyncStatus(next);
      onNotify("已重置配对密钥，请使用手机重新扫码配对");
    } catch (err) {
      onNotify(`重置配对密钥失败：${String(err)}`, "error");
    } finally {
      setResettingToken(false);
    }
  };

  const handleCopyPairingUri = async () => {
    if (!syncStatus?.pairingUri) return;
    try {
      await navigator.clipboard.writeText(syncStatus.pairingUri);
      setCopiedUri(true);
      onNotify("已复制配对链接");
      setTimeout(() => setCopiedUri(false), 2000);
    } catch {
      onNotify("复制失败，请手动复制", "error");
    }
  };

  const handleImportOfflineFile = async () => {
    try {
      const filePath = await api.pickOfflineSyncFile();
      if (!filePath) return;
      setImporting(true);
      const res = await api.importOfflineSyncFile(filePath);
      onNotify(
        `已导入「${res.deviceName}」：应用记录 +${res.insertedUsageSegments} 条（跳过重复 ${res.skippedDuplicateUsageSegments}），听歌 +${res.insertedMediaPlays} 首`
      );
      await loadSyncState();
      await onDataReloaded();
    } catch (err) {
      onNotify(`导入离线同步包失败：${String(err)}`, "error");
    } finally {
      setImporting(false);
    }
  };

  const handleSaveRename = async (deviceId: string) => {
    const trimmed = renameDraft.trim();
    if (!trimmed) {
      onNotify("设备名称不能为空", "error");
      return;
    }
    try {
      await api.renameDevice(deviceId, trimmed);
      setEditingDeviceId(null);
      onNotify("已更新设备名称");
      await loadSyncState();
    } catch (err) {
      onNotify(`重命名设备失败：${String(err)}`, "error");
    }
  };

  const handleDeleteDevice = async (dev: DeviceInfo) => {
    try {
      await api.deleteDeviceData(dev.id);
      setConfirmDeleteId(null);
      onNotify(`已删除设备「${dev.name}」的同步数据`);
      await loadSyncState();
      await onDataReloaded();
    } catch (err) {
      onNotify(`删除设备数据失败：${String(err)}`, "error");
    }
  };

  const mobileDevices = devices.filter((d) => d.id !== "local");

  return (
    <section className="rounded-2xl border border-slate-200 bg-white p-5 shadow-xs dark:border-slate-800 dark:bg-slate-900">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex items-start gap-3">
          <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-emerald-50 text-emerald-600 dark:bg-emerald-950/60 dark:text-emerald-400">
            <Smartphone className="h-5 w-5" />
          </div>
          <div>
            <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              手机伴侣同步（Android）
            </h3>
            <p className="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
              纯局域网直连或离线导入，零云端。同步后自动在首页、双轨时间轴与「音乐时间统计」中汇总。
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            disabled={importing}
            onClick={() => void handleImportOfflineFile()}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
          >
            <Upload className="h-3.5 w-3.5" />
            {importing ? "导入中..." : "导入离线同步包"}
          </button>
          <button
            type="button"
            disabled={toggling || loading}
            onClick={() => void handleToggleServer()}
            className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition disabled:opacity-50 ${
              syncStatus?.running
                ? "bg-rose-600 text-white hover:bg-rose-700"
                : "bg-indigo-600 text-white hover:bg-indigo-700"
            }`}
          >
            {syncStatus?.running ? (
              <>
                <WifiOff className="h-3.5 w-3.5" />
                关闭局域网接收
              </>
            ) : (
              <>
                <Wifi className="h-3.5 w-3.5" />
                开启局域网接收
              </>
            )}
          </button>
        </div>
      </div>

      {/* Auto-start toggle */}
      <label className="mt-4 flex cursor-pointer items-start gap-2.5 rounded-xl border border-slate-200/80 bg-slate-50/70 px-3.5 py-2.5 text-xs dark:border-slate-800 dark:bg-slate-800/40">
        <input
          type="checkbox"
          disabled={savingAutoStart || loading}
          checked={syncStatus?.autoStart ?? false}
          onChange={(e) => void handleToggleAutoStart(e.target.checked)}
          className="mt-0.5 rounded border-slate-300 text-indigo-600 focus:ring-indigo-500 disabled:opacity-50"
        />
        <span className="min-w-0 flex-1">
          <span className="block font-medium text-slate-800 dark:text-slate-100">
            随 TimeTrace 启动自动开启局域网接收
          </span>
          <span className="mt-0.5 block text-[11px] leading-relaxed text-slate-500 dark:text-slate-400">
            开启后电脑启动即在后台监听局域网同步与 UDP 自动发现（仅本机配对密钥可访问），手机同 Wi-Fi 打开伴侣 App 即可自动增量同步。
          </span>
        </span>
      </label>

      {/* LAN Server Pairing Panel */}
      {syncStatus?.running && (
        <div className="mt-4 flex flex-col gap-4 rounded-xl border border-indigo-200/80 bg-indigo-50/40 p-4 sm:flex-row sm:items-center dark:border-indigo-900/60 dark:bg-indigo-950/20">
          <div className="flex shrink-0 flex-col items-center">
            {qrDataUrl ? (
              <div className="rounded-xl border border-slate-200 bg-white p-2 shadow-xs">
                <img
                  src={qrDataUrl}
                  alt="Android 扫码配对二维码"
                  className="h-[168px] w-[168px]"
                />
              </div>
            ) : (
              <div className="flex h-[184px] w-[184px] items-center justify-center rounded-xl border border-dashed border-slate-300 bg-white/70 px-3 text-center text-xs text-slate-500 dark:border-slate-700 dark:bg-slate-900/60">
                未检测到局域网 IPv4 地址
              </div>
            )}
            <span className="mt-1.5 text-[11px] text-slate-500 dark:text-slate-400">
              同 Wi-Fi 下用伴侣 App 扫码
            </span>
          </div>

          <div className="min-w-0 flex-1 space-y-2.5 text-xs">
            <div className="flex flex-wrap items-center gap-2">
              <span className="inline-flex items-center gap-1 rounded-full bg-emerald-100 px-2.5 py-0.5 text-[11px] font-medium text-emerald-700 dark:bg-emerald-950/70 dark:text-emerald-300">
                <span className="h-1.5 w-1.5 rounded-full bg-emerald-500" />
                监听中
              </span>
              <span className="font-mono text-slate-700 dark:text-slate-200">
                {selectedIp || "0.0.0.0"}:{syncStatus.port}
              </span>
            </div>

            {syncStatus.lanIps.length > 1 && (
              <div className="flex items-center gap-2">
                <span className="text-slate-500 dark:text-slate-400">局域网网卡：</span>
                <select
                  value={selectedIp}
                  onChange={(e) => void handleIpChange(e.target.value)}
                  className="rounded-md border border-slate-200 bg-white px-2 py-1 font-mono text-xs text-slate-700 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200"
                >
                  {syncStatus.lanIps.map((ip) => (
                    <option key={ip} value={ip}>
                      {ip}
                    </option>
                  ))}
                </select>
              </div>
            )}

            <div className="flex flex-wrap items-center gap-2">
              <span className="text-slate-500 dark:text-slate-400">配对密钥：</span>
              <code className="rounded bg-white px-2 py-0.5 font-mono text-[11px] text-slate-700 dark:bg-slate-900 dark:text-slate-300">
                {showToken
                  ? syncStatus.token
                  : `${syncStatus.token.slice(0, 6)}••••••••${syncStatus.token.slice(-4)}`}
              </code>
              <button
                type="button"
                onClick={() => setShowToken((v) => !v)}
                className="rounded p-1 text-slate-500 hover:bg-white hover:text-slate-800 dark:hover:bg-slate-800"
                title={showToken ? "隐藏密钥" : "显示密钥"}
              >
                {showToken ? <EyeOff className="h-3.5 w-3.5" /> : <Eye className="h-3.5 w-3.5" />}
              </button>
              <button
                type="button"
                disabled={resettingToken}
                onClick={() => void handleResetToken()}
                className="inline-flex items-center gap-1 rounded-md border border-slate-200 bg-white px-2 py-0.5 text-[11px] text-slate-600 hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300"
              >
                <RefreshCw className={`h-3 w-3 ${resettingToken ? "animate-spin" : ""}`} />
                重置密钥
              </button>
            </div>

            {syncStatus.pairingUri && (
              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={() => void handleCopyPairingUri()}
                  className="inline-flex items-center gap-1 rounded-md border border-indigo-200 bg-white px-2.5 py-1 text-[11px] font-medium text-indigo-700 hover:bg-indigo-50 dark:border-indigo-800 dark:bg-slate-900 dark:text-indigo-300"
                >
                  {copiedUri ? <Check className="h-3 w-3" /> : <Copy className="h-3 w-3" />}
                  {copiedUri ? "已复制" : "复制配对链接"}
                </button>
                {syncStatus.lastSyncTs && syncStatus.lastSyncDeviceName && (
                  <span className="text-[11px] text-slate-500 dark:text-slate-400">
                    最近接收：{syncStatus.lastSyncDeviceName}（{formatDateTime(syncStatus.lastSyncTs)}）
                  </span>
                )}
              </div>
            )}

            <p className="text-[11px] leading-relaxed text-slate-500 dark:text-slate-400">
              提示：若手机提示连接超时，请检查 Windows 防火墙是否放行端口{" "}
              <code className="font-mono">{syncStatus.port}</code>（专用网络）及手机是否与电脑连接同一路由器 Wi-Fi。
            </p>
          </div>
        </div>
      )}

      {/* Synced Mobile Devices */}
      <div className="mt-4">
        <div className="mb-2 flex items-center justify-between">
          <h4 className="text-xs font-semibold text-slate-700 dark:text-slate-300">
            已同步移动设备（{mobileDevices.length}）
          </h4>
          <button
            type="button"
            onClick={() => void loadSyncState()}
            className="inline-flex items-center gap-1 text-[11px] text-slate-500 hover:text-indigo-600 dark:text-slate-400 dark:hover:text-indigo-400"
          >
            <RefreshCw className={`h-3 w-3 ${loading ? "animate-spin" : ""}`} />
            刷新
          </button>
        </div>

        {mobileDevices.length === 0 ? (
          <div className="rounded-xl border border-dashed border-slate-200 px-4 py-4 text-center text-xs text-slate-400 dark:border-slate-800">
            暂无已同步的手机设备。开启上方局域网接收或导入离线同步包即可合并数据。
          </div>
        ) : (
          <div className="divide-y divide-slate-100 rounded-xl border border-slate-200 dark:divide-slate-800 dark:border-slate-800">
            {mobileDevices.map((dev) => {
              const isEditing = editingDeviceId === dev.id;
              const isConfirmDelete = confirmDeleteId === dev.id;
              return (
                <div
                  key={dev.id}
                  className="flex flex-wrap items-center justify-between gap-3 px-3.5 py-2.5 text-xs"
                >
                  <div className="min-w-0 flex-1">
                    {isEditing ? (
                      <div className="flex items-center gap-1.5">
                        <input
                          type="text"
                          autoFocus
                          value={renameDraft}
                          onChange={(e) => setRenameDraft(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter") void handleSaveRename(dev.id);
                            if (e.key === "Escape") setEditingDeviceId(null);
                          }}
                          className="w-44 rounded border border-indigo-400 bg-white px-2 py-0.5 text-xs text-slate-900 outline-none dark:bg-slate-800 dark:text-slate-100"
                        />
                        <button
                          type="button"
                          onClick={() => void handleSaveRename(dev.id)}
                          className="rounded p-1 text-emerald-600 hover:bg-emerald-50 dark:hover:bg-emerald-950"
                        >
                          <Check className="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          onClick={() => setEditingDeviceId(null)}
                          className="rounded p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800"
                        >
                          <X className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    ) : (
                      <div className="flex items-center gap-1.5">
                        <span className="font-semibold text-slate-800 dark:text-slate-100">
                          {dev.name}
                        </span>
                        <span className="rounded bg-emerald-50 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:bg-emerald-950/60 dark:text-emerald-300">
                          Android
                        </span>
                        {dev.model && (
                          <span className="text-[11px] text-slate-400">{dev.model}</span>
                        )}
                        <button
                          type="button"
                          title="重命名设备"
                          onClick={() => {
                            setEditingDeviceId(dev.id);
                            setRenameDraft(dev.name);
                          }}
                          className="rounded p-0.5 text-slate-400 hover:bg-slate-100 hover:text-slate-700 dark:hover:bg-slate-800"
                        >
                          <Edit3 className="h-3 w-3" />
                        </button>
                      </div>
                    )}
                    <div className="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400">
                      累计记录 {formatDuration(dev.totalSeconds)} · 上次同步：
                      {dev.lastSyncTs ? formatDateTime(dev.lastSyncTs) : "未知"}
                    </div>
                  </div>

                  {isConfirmDelete ? (
                    <div className="flex items-center gap-1.5">
                      <span className="text-[11px] text-rose-600 dark:text-rose-400">
                        确定清除该设备全部数据？
                      </span>
                      <button
                        type="button"
                        onClick={() => void handleDeleteDevice(dev)}
                        className="rounded-md bg-rose-600 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-rose-700"
                      >
                        确认删除
                      </button>
                      <button
                        type="button"
                        onClick={() => setConfirmDeleteId(null)}
                        className="rounded-md border border-slate-200 px-2 py-1 text-[11px] text-slate-600 hover:bg-slate-50 dark:border-slate-700 dark:text-slate-300"
                      >
                        取消
                      </button>
                    </div>
                  ) : (
                    <button
                      type="button"
                      onClick={() => setConfirmDeleteId(dev.id)}
                      className="inline-flex items-center gap-1 rounded-md border border-slate-200 px-2.5 py-1 text-[11px] font-medium text-rose-600 hover:border-rose-300 hover:bg-rose-50 dark:border-slate-700 dark:text-rose-400 dark:hover:bg-rose-950/40"
                    >
                      <Trash2 className="h-3 w-3" />
                      删除数据
                    </button>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>
    </section>
  );
}
