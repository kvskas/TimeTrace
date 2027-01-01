export function formatDuration(totalSeconds: number): string {
  const safe = Number.isFinite(totalSeconds) ? totalSeconds : 0;
  const sec = Math.max(0, Math.floor(safe));
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = sec % 60;
  if (h > 0) {
    return m > 0 ? `${h} 小时 ${m} 分钟` : `${h} 小时`;
  }
  if (m > 0) {
    return s > 0 && m < 10 ? `${m} 分 ${s} 秒` : `${m} 分钟`;
  }
  return `${s} 秒`;
}

export function formatDurationCompact(totalSeconds: number): string {
  const safe = Number.isFinite(totalSeconds) ? totalSeconds : 0;
  const sec = Math.max(0, Math.floor(safe));
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = sec % 60;
  if (h > 0) return `${h}h ${m}m`;
  if (m > 0) return `${m}m ${s}s`;
  return `${s}s`;
}

export function formatClock(tsSeconds: number, withSeconds = true): string {
  if (!Number.isFinite(tsSeconds)) return withSeconds ? "--:--:--" : "--:--";
  const d = new Date(tsSeconds * 1000);
  if (Number.isNaN(d.getTime())) return withSeconds ? "--:--:--" : "--:--";
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  const ss = String(d.getSeconds()).padStart(2, "0");
  return withSeconds ? `${hh}:${mm}:${ss}` : `${hh}:${mm}`;
}

export function formatDateTime(tsSeconds: number): string {
  if (!Number.isFinite(tsSeconds)) return "";
  const d = new Date(tsSeconds * 1000);
  if (Number.isNaN(d.getTime())) return "";
  const y = d.getFullYear();
  const mo = String(d.getMonth() + 1).padStart(2, "0");
  const da = String(d.getDate()).padStart(2, "0");
  return `${y}-${mo}-${da} ${formatClock(tsSeconds, true)}`;
}

export function toDateInputValue(d: Date): string {
  const safe = Number.isNaN(d.getTime()) ? new Date() : d;
  const y = safe.getFullYear();
  const mo = String(safe.getMonth() + 1).padStart(2, "0");
  const da = String(safe.getDate()).padStart(2, "0");
  return `${y}-${mo}-${da}`;
}

export function isValidDateStr(dateStr: string): boolean {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(dateStr)) return false;
  const [y, m, d] = dateStr.split("-").map(Number);
  if (!Number.isFinite(y) || !Number.isFinite(m) || !Number.isFinite(d)) return false;
  const dt = new Date(y, m - 1, d);
  return dt.getFullYear() === y && dt.getMonth() === m - 1 && dt.getDate() === d;
}

function parseDatePartsOrToday(dateStr: string): [number, number, number] {
  if (isValidDateStr(dateStr)) {
    const [y, m, d] = dateStr.split("-").map(Number);
    return [y, m, d];
  }
  const now = new Date();
  return [now.getFullYear(), now.getMonth() + 1, now.getDate()];
}

export function toDateTimeLocalValue(tsSeconds: number): string {
  if (!Number.isFinite(tsSeconds)) return "";
  const d = new Date(tsSeconds * 1000);
  if (Number.isNaN(d.getTime())) return "";
  const y = d.getFullYear();
  const mo = String(d.getMonth() + 1).padStart(2, "0");
  const da = String(d.getDate()).padStart(2, "0");
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  const ss = String(d.getSeconds()).padStart(2, "0");
  return `${y}-${mo}-${da}T${hh}:${mm}:${ss}`;
}

export function parseDateTimeLocal(val: string): number | null {
  if (!val) return null;
  const ms = new Date(val).getTime();
  if (Number.isNaN(ms)) return null;
  return Math.floor(ms / 1000);
}

/** Local natural day [00:00:00, next day 00:00:00) in unix seconds */
export function getDayRange(dateStr: string): { startTs: number; endTs: number } {
  const [y, m, d] = parseDatePartsOrToday(dateStr);
  const start = new Date(y, m - 1, d, 0, 0, 0, 0);
  const end = new Date(y, m - 1, d + 1, 0, 0, 0, 0);
  return {
    startTs: Math.floor(start.getTime() / 1000),
    endTs: Math.floor(end.getTime() / 1000),
  };
}

/** Local week (Monday 00:00 to next Monday 00:00) containing dateStr */
export function getWeekRange(dateStr: string): { startTs: number; endTs: number; label: string } {
  const [y, m, d] = parseDatePartsOrToday(dateStr);
  const cur = new Date(y, m - 1, d, 0, 0, 0, 0);
  const dayOfWeek = (cur.getDay() + 6) % 7; // Monday = 0
  const start = new Date(cur);
  start.setDate(cur.getDate() - dayOfWeek);
  const end = new Date(start);
  end.setDate(start.getDate() + 7);
  const endDisplay = new Date(start);
  endDisplay.setDate(start.getDate() + 6);
  return {
    startTs: Math.floor(start.getTime() / 1000),
    endTs: Math.floor(end.getTime() / 1000),
    label: `${toDateInputValue(start)} ~ ${toDateInputValue(endDisplay)}`,
  };
}

/** Local month [1st 00:00, next month 1st 00:00) containing dateStr */
export function getMonthRange(dateStr: string): { startTs: number; endTs: number; label: string } {
  const [y, m] = parseDatePartsOrToday(dateStr);
  const start = new Date(y, m - 1, 1, 0, 0, 0, 0);
  const end = new Date(y, m, 1, 0, 0, 0, 0);
  return {
    startTs: Math.floor(start.getTime() / 1000),
    endTs: Math.floor(end.getTime() / 1000),
    label: `${y} 年 ${m} 月`,
  };
}

export function shiftDateStr(dateStr: string, deltaDays: number): string {
  const [y, m, d] = parseDatePartsOrToday(dateStr);
  const safeDelta = Number.isFinite(deltaDays) ? deltaDays : 0;
  const dt = new Date(y, m - 1, d + safeDelta);
  return toDateInputValue(dt);
}

export function shiftMonthStr(dateStr: string, deltaMonths: number): string {
  const [y, m] = parseDatePartsOrToday(dateStr);
  const safeDelta = Number.isFinite(deltaMonths) ? deltaMonths : 0;
  const dt = new Date(y, m - 1 + safeDelta, 1);
  return toDateInputValue(dt);
}
