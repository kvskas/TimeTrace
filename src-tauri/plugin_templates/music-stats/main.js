(function () {
  "use strict";

  const TT = window.TimeTrace;
  const DEFAULT_TAGS = ["流媒体", "本地无损", "ACG / OST", "纯音乐 / 助眠", "播客 / 有声书"];
  const KNOWN_MUSIC_EXES = new Set([
    "cloudmusic.exe",
    "qqmusic.exe",
    "kugou.exe",
    "kwmusic.exe",
    "spotify.exe",
    "applemusic.exe",
    "itunes.exe",
    "foobar2000.exe",
    "musicbee.exe",
    "aimp.exe",
    "lx-music-desktop.exe",
    "yesplaymusic.exe",
    "splayer.exe",
    "cider.exe",
    "tidal.exe",
    "qobuz.exe",
    "listen1.exe",
    "dopamine.exe",
    "hyplayer.exe",
    "zyplayer.exe",
    "vlc.exe",
    "potplayermini64.exe",
    "potplayermini.exe",
  ]);
  const KNOWN_MUSIC_UWP_PREFIXES = [
    "uwp:appleinc.applemusicwin",
    "uwp:spotifyab.spotifymusic",
    "uwp:netease",
    "uwp:tencent.qqmusic",
  ];
  const KNOWN_MUSIC_ANDROID_KEYS = new Set([
    // Priority players
    "android:com.tencent.qqmusic",
    "android:com.apple.android.music",
    "android:com.spotify.music",
    // Other common Android players
    "android:com.netease.cloudmusic",
    "android:com.luna.music",
    "android:com.kugou.android",
    "android:com.kuwo.player",
    "android:com.salt.music",
    "android:com.maxmpz.audioplayer",
    "android:cn.toside.music.mobile",
    "android:com.miui.player",
    "android:com.google.android.apps.youtube.music",
    "android:com.aspiro.tidal",
  ]);
  const PALETTE = [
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

  const state = {
    theme: "light",
    devices: [],
    deviceFilter: "all",
    activityMatchMode: "cross", // "cross" | "same"
    categories: [],
    apps: [],
    config: {
      selectedCategoryIds: [],
      includedAppIds: [],
      excludedAppIds: [],
      mergeGapMinutes: 10,
      tags: DEFAULT_TAGS.slice(),
      appTags: {},
    },
    viewMode: "music", // "music" | "all"
    rangeMode: "all",
    customStart: "",
    customEnd: "",
    pieMode: "app", // "app" | "tag"
    mediaTab: "albums", // "albums" | "tracks" | "artists" | "recent"
    selectedAppId: null,
    selectedTag: null,
    selectedAlbumKey: null,
    drawerAppId: null,
    audioSegments: [],
    fgSegments: [],
    mediaPlays: [],
    coverCache: new Map(),
    nowPlaying: null,
    mediaRetention: { enabled: true, retentionDays: 30 },
    draftRetention: null,
    cleanupConfirmArmed: false,
    computed: null,
    draftConfig: null,
    activeModalTab: "pool",
  };

  let pieChart = null;
  let hourChart = null;
  let trendChart = null;
  let npTimer = null;
  let dataTimer = null;
  let reloadDebounceTimer = null;
  let toastTimer = null;
  let isLoadingData = false;
  let pendingReload = false;
  let lastNpSig = "";

  function isModalOpen() {
    const el = $("settings-modal");
    return Boolean(el && !el.classList.contains("hidden"));
  }

  function scheduleDataReload(delayMs = 800) {
    if (reloadDebounceTimer) clearTimeout(reloadDebounceTimer);
    reloadDebounceTimer = setTimeout(() => {
      reloadDebounceTimer = null;
      if (!isModalOpen()) {
        void loadAllData();
      }
    }, delayMs);
  }

  // ==================== Helpers ====================

  function $(id) {
    return document.getElementById(id);
  }

  function escapeHtml(raw) {
    return String(raw ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  const HEX_COLOR_RE = /^#[0-9a-fA-F]{3,8}$/;
  const IMAGE_DATA_URL_RE =
    /^data:image\/(?:png|jpe?g|webp|gif|bmp|x-icon|vnd\.microsoft\.icon);base64,[A-Za-z0-9+/=\s]+$/i;
  const RAW_BASE64_RE = /^[A-Za-z0-9+/=\s]+$/;

  function sanitizeHexColor(raw, fallback = "#6366f1") {
    const s = typeof raw === "string" ? raw.trim() : "";
    return HEX_COLOR_RE.test(s) ? s : fallback;
  }

  function sanitizeImageSrc(raw) {
    if (typeof raw !== "string") return null;
    const s = raw.trim();
    if (!s) return null;
    if (s.toLowerCase().startsWith("data:")) {
      return IMAGE_DATA_URL_RE.test(s) ? s : null;
    }
    return RAW_BASE64_RE.test(s) ? `data:image/png;base64,${s}` : null;
  }

  function formatDuration(totalSeconds) {
    const safe = Number.isFinite(totalSeconds) ? totalSeconds : 0;
    const sec = Math.max(0, Math.floor(safe));
    const h = Math.floor(sec / 3600);
    const m = Math.floor((sec % 3600) / 60);
    const s = sec % 60;
    if (h > 0) return m > 0 ? `${h} 小时 ${m} 分钟` : `${h} 小时`;
    if (m > 0) return s > 0 && m < 10 ? `${m} 分 ${s} 秒` : `${m} 分钟`;
    return `${s} 秒`;
  }

  function formatDurationCompact(totalSeconds) {
    const safe = Number.isFinite(totalSeconds) ? totalSeconds : 0;
    const sec = Math.max(0, Math.floor(safe));
    const h = Math.floor(sec / 3600);
    const m = Math.floor((sec % 3600) / 60);
    const s = sec % 60;
    if (h > 0) return `${h}h ${m}m`;
    if (m > 0) return `${m}m`;
    return `${s}s`;
  }

  function formatMmSs(totalSeconds) {
    const sec = Math.max(0, Math.floor(Number.isFinite(totalSeconds) ? totalSeconds : 0));
    const m = Math.floor(sec / 60);
    const s = sec % 60;
    return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  }

  function formatBytes(bytes) {
    const b = Math.max(0, Number.isFinite(bytes) ? bytes : 0);
    if (b >= 1024 * 1024) return `${(b / (1024 * 1024)).toFixed(2)} MB`;
    if (b >= 1024) return `${(b / 1024).toFixed(1)} KB`;
    return `${Math.round(b)} B`;
  }

  function toDateStr(d) {
    const y = d.getFullYear();
    const m = String(d.getMonth() + 1).padStart(2, "0");
    const da = String(d.getDate()).padStart(2, "0");
    return `${y}-${m}-${da}`;
  }

  function formatDate(ts) {
    return toDateStr(new Date(ts * 1000));
  }

  function formatClock(ts) {
    const d = new Date(ts * 1000);
    return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  }

  function showToast(msg) {
    const el = $("toast");
    el.textContent = msg;
    el.classList.remove("hidden");
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.add("hidden"), 2600);
  }

  function applyTheme(theme) {
    state.theme = theme === "dark" ? "dark" : "light";
    document.documentElement.classList.toggle("dark", state.theme === "dark");
    if (state.computed) renderCharts();
  }

  function isKnownMusicApp(app) {
    const key = String(app.appKey || "").toLowerCase();
    const exe = String(app.exeName || "").toLowerCase();
    if (KNOWN_MUSIC_EXES.has(key) || KNOWN_MUSIC_EXES.has(exe)) return true;
    if (KNOWN_MUSIC_ANDROID_KEYS.has(key)) return true;
    for (const prefix of KNOWN_MUSIC_UWP_PREFIXES) {
      if (key.startsWith(prefix)) return true;
    }
    return false;
  }

  function renderIconHtml(app, large) {
    const cls = large ? "app-icon app-icon-lg" : "app-icon";
    const safeSrc = sanitizeImageSrc(app && app.iconBase64);
    if (safeSrc) {
      return `<span class="${cls}"><img src="${escapeHtml(safeSrc)}" alt="" /></span>`;
    }
    const ch = (app?.effectiveName || app?.displayName || "?").slice(0, 1).toUpperCase();
    return `<span class="${cls}">${escapeHtml(ch)}</span>`;
  }

  function getRangeBounds() {
    const now = new Date();
    if (state.rangeMode === "all") {
      return { startTs: null, endTs: null, label: "全部历史" };
    }
    if (state.rangeMode === "year") {
      const s = Math.floor(new Date(now.getFullYear(), 0, 1, 0, 0, 0).getTime() / 1000);
      const e = Math.floor(new Date(now.getFullYear() + 1, 0, 1, 0, 0, 0).getTime() / 1000);
      return { startTs: s, endTs: e, label: `${now.getFullYear()} 年` };
    }
    if (state.rangeMode === "month") {
      const s = Math.floor(new Date(now.getFullYear(), now.getMonth(), 1, 0, 0, 0).getTime() / 1000);
      const e = Math.floor(new Date(now.getFullYear(), now.getMonth() + 1, 1, 0, 0, 0).getTime() / 1000);
      return { startTs: s, endTs: e, label: `${now.getFullYear()} 年 ${now.getMonth() + 1} 月` };
    }
    if (state.rangeMode === "week") {
      const dow = (now.getDay() + 6) % 7;
      const start = new Date(now.getFullYear(), now.getMonth(), now.getDate() - dow, 0, 0, 0);
      const end = new Date(start.getFullYear(), start.getMonth(), start.getDate() + 7, 0, 0, 0);
      const endDisp = new Date(start.getFullYear(), start.getMonth(), start.getDate() + 6);
      return {
        startTs: Math.floor(start.getTime() / 1000),
        endTs: Math.floor(end.getTime() / 1000),
        label: `${toDateStr(start)} ~ ${toDateStr(endDisp)}`,
      };
    }
    if (state.rangeMode === "day") {
      const start = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 0, 0, 0);
      const end = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 0, 0, 0);
      return {
        startTs: Math.floor(start.getTime() / 1000),
        endTs: Math.floor(end.getTime() / 1000),
        label: `今日 (${toDateStr(start)})`,
      };
    }
    const cs = state.customStart || toDateStr(now);
    const ce = state.customEnd || cs;
    const sDate = cs <= ce ? cs : ce;
    const eDate = cs <= ce ? ce : cs;
    const [sy, sm, sd] = sDate.split("-").map(Number);
    const [ey, em, ed] = eDate.split("-").map(Number);
    return {
      startTs: Math.floor(new Date(sy, sm - 1, sd, 0, 0, 0).getTime() / 1000),
      endTs: Math.floor(new Date(ey, em - 1, ed + 1, 0, 0, 0).getTime() / 1000),
      label: `${sDate} ~ ${eDate}`,
    };
  }

  function normalizeConfig(raw) {
    if (!raw || typeof raw !== "object") {
      const musicCats = state.categories
        .filter((c) => String(c.name || "").includes("音乐"))
        .map((c) => c.id);
      const autoAppIds = state.apps
        .filter((a) => !a.isIgnored && isKnownMusicApp(a))
        .map((a) => a.id);
      return {
        schemaVersion: 1,
        selectedCategoryIds: musicCats,
        includedAppIds: autoAppIds,
        excludedAppIds: [],
        mergeGapMinutes: 10,
        tags: DEFAULT_TAGS.slice(),
        appTags: {},
      };
    }
    const validCatIds = new Set(state.categories.map((c) => c.id));
    return {
      schemaVersion: 1,
      selectedCategoryIds: Array.isArray(raw.selectedCategoryIds)
        ? raw.selectedCategoryIds.filter((id) => validCatIds.has(id))
        : [],
      includedAppIds: Array.isArray(raw.includedAppIds) ? raw.includedAppIds : [],
      excludedAppIds: Array.isArray(raw.excludedAppIds) ? raw.excludedAppIds : [],
      mergeGapMinutes:
        typeof raw.mergeGapMinutes === "number" && Number.isFinite(raw.mergeGapMinutes)
          ? Math.max(0, Math.min(60, Math.round(raw.mergeGapMinutes)))
          : 10,
      tags: Array.isArray(raw.tags)
        ? raw.tags.map((t) => String(t).trim()).filter(Boolean)
        : DEFAULT_TAGS.slice(),
      appTags: raw.appTags && typeof raw.appTags === "object" ? raw.appTags : {},
    };
  }

  function getMusicPoolApps(cfg) {
    const catSet = new Set(cfg.selectedCategoryIds);
    const incSet = new Set(cfg.includedAppIds);
    const excSet = new Set(cfg.excludedAppIds);
    return state.apps.filter((app) => {
      if (app.isIgnored) return false;
      if (excSet.has(app.id)) return false;
      return catSet.has(app.categoryId) || incSet.has(app.id) || isKnownMusicApp(app);
    });
  }

  function getAppTags(appId) {
    const list = state.config.appTags[String(appId)];
    return Array.isArray(list) ? list : [];
  }

  async function syncTrackedAppsToHost() {
    const poolApps = getMusicPoolApps(state.config);
    const keys = poolApps.map((a) => String(a.appKey || "").toLowerCase()).filter(Boolean);
    // Keep well-known player keys active even before first launch if user has not excluded them?
    // Respect strict user pool: only send keys present in poolApps.
    try {
      await TT.setMediaTrackedApps(keys);
    } catch (e) {
      // Ignore if host rejects
    }
  }

  // ==================== Interval Math ====================

  function mergeIntervals(segs) {
    if (!segs || segs.length === 0) return [];
    const sorted = segs
      .map((s) => [s.startTs, s.endTs])
      .filter(([s, e]) => e > s)
      .sort((a, b) => a[0] - b[0] || a[1] - b[1]);
    if (sorted.length === 0) return [];
    const merged = [[sorted[0][0], sorted[0][1]]];
    for (let i = 1; i < sorted.length; i++) {
      const [s, e] = sorted[i];
      const last = merged[merged.length - 1];
      if (s <= last[1]) {
        if (e > last[1]) last[1] = e;
      } else {
        merged.push([s, e]);
      }
    }
    return merged;
  }

  function addIntervalToHours(startTs, endTs, hours) {
    let cur = startTs;
    while (cur < endTs) {
      const d = new Date(cur * 1000);
      const h = d.getHours();
      const nextHour = Math.floor(
        new Date(d.getFullYear(), d.getMonth(), d.getDate(), h + 1, 0, 0).getTime() / 1000
      );
      const boundary = nextHour > cur ? Math.min(endTs, nextHour) : endTs;
      hours[h] += Math.max(0, boundary - cur);
      if (boundary <= cur) break;
      cur = boundary;
    }
  }

  function addIntervalToDays(startTs, endTs, dayMap) {
    let cur = startTs;
    while (cur < endTs) {
      const d = new Date(cur * 1000);
      const key = toDateStr(d);
      const nextMidnight = Math.floor(
        new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1, 0, 0, 0).getTime() / 1000
      );
      const boundary = nextMidnight > cur ? Math.min(endTs, nextMidnight) : endTs;
      const dur = Math.max(0, boundary - cur);
      if (dur > 0) {
        dayMap.set(key, (dayMap.get(key) || 0) + dur);
      }
      if (boundary <= cur) break;
      cur = boundary;
    }
  }

  function computeLongestStreak(daySet) {
    if (daySet.size === 0) return 0;
    const sorted = Array.from(daySet).sort();
    let best = 1;
    let cur = 1;
    for (let i = 1; i < sorted.length; i++) {
      const [py, pm, pd] = sorted[i - 1].split("-").map(Number);
      const [cy, cm, cd] = sorted[i].split("-").map(Number);
      const prevUtc = Date.UTC(py, pm - 1, pd);
      const curUtc = Date.UTC(cy, cm - 1, cd);
      if (Math.round((curUtc - prevUtc) / 86400000) === 1) {
        cur += 1;
        if (cur > best) best = cur;
      } else {
        cur = 1;
      }
    }
    return best;
  }

  function mergeSessionsForApp(segs, gapSeconds) {
    if (segs.length === 0) return [];
    const sorted = segs.slice().sort((a, b) => a.startTs - b.startTs || a.id - b.id);
    const sessions = [];
    let cur = {
      appId: sorted[0].appId,
      startTs: sorted[0].startTs,
      endTs: sorted[0].endTs,
      activeSeconds: Math.max(0, sorted[0].durationSeconds),
      fragmentCount: 1,
    };
    for (let i = 1; i < sorted.length; i++) {
      const s = sorted[i];
      if (s.startTs - cur.endTs <= gapSeconds) {
        cur.endTs = Math.max(cur.endTs, s.endTs);
        cur.activeSeconds += Math.max(0, s.durationSeconds);
        cur.fragmentCount += 1;
      } else {
        sessions.push(cur);
        cur = {
          appId: s.appId,
          startTs: s.startTs,
          endTs: s.endTs,
          activeSeconds: Math.max(0, s.durationSeconds),
          fragmentCount: 1,
        };
      }
    }
    sessions.push(cur);
    return sessions;
  }

  function subtractCoveredIntervals(start, end, covered) {
    let pieces = [[start, end]];
    for (const [cs, ce] of covered) {
      const next = [];
      for (const [ps, pe] of pieces) {
        if (ce <= ps || cs >= pe) {
          next.push([ps, pe]);
        } else {
          if (cs > ps) next.push([ps, cs]);
          if (ce < pe) next.push([ce, pe]);
        }
      }
      pieces = next;
      if (pieces.length === 0) break;
    }
    return pieces;
  }

  function mergeCoveredInterval(covered, s, e) {
    covered.push([s, e]);
    covered.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
    const out = [covered[0]];
    for (let i = 1; i < covered.length; i++) {
      const last = out[out.length - 1];
      if (covered[i][0] <= last[1]) {
        if (covered[i][1] > last[1]) last[1] = covered[i][1];
      } else {
        out.push(covered[i]);
      }
    }
    return out;
  }

  function intersectAudioUnionWithForeground(audioUnion, fgList, appSeconds, catSeconds, appMap) {
    const unionTotal = audioUnion.reduce((acc, [s, e]) => acc + Math.max(0, e - s), 0);
    if (unionTotal <= 0) return { unionTotal: 0, coveredTotal: 0 };

    const sortedFg = fgList
      .filter((s) => s.endTs > s.startTs)
      .slice()
      .sort((a, b) => {
        if (a.startTs !== b.startTs) return a.startTs - b.startTs;
        const aLocal = (a.deviceId || "local") === "local" ? 0 : 1;
        const bLocal = (b.deviceId || "local") === "local" ? 0 : 1;
        return aLocal - bLocal;
      });

    let coveredTotal = 0;
    let fgIdx = 0;
    for (const [as, ae] of audioUnion) {
      while (fgIdx < sortedFg.length && sortedFg[fgIdx].endTs <= as) {
        fgIdx += 1;
      }
      let covered = [];
      let j = fgIdx;
      while (j < sortedFg.length && sortedFg[j].startTs < ae) {
        const fg = sortedFg[j];
        const os = Math.max(as, fg.startTs);
        const oe = Math.min(ae, fg.endTs);
        if (oe > os) {
          const uncoveredPieces = subtractCoveredIntervals(os, oe, covered);
          let dur = 0;
          for (const [us, ue] of uncoveredPieces) {
            dur += ue - us;
          }
          if (dur > 0) {
            coveredTotal += dur;
            appSeconds.set(fg.appId, (appSeconds.get(fg.appId) || 0) + dur);
            const app = appMap.get(fg.appId);
            if (app) {
              catSeconds.set(app.categoryId, (catSeconds.get(app.categoryId) || 0) + dur);
            }
            covered = mergeCoveredInterval(covered, os, oe);
          }
        }
        j += 1;
      }
    }
    return { unionTotal, coveredTotal };
  }

  function computeAccompanyingActivity(audioSegs, fgSegments, appMap, catMap, matchMode) {
    const catSeconds = new Map();
    const appSeconds = new Map();
    let unionTotal = 0;
    let coveredTotal = 0;

    if (matchMode === "same") {
      const audioByDev = new Map();
      for (const s of audioSegs) {
        if (s.durationSeconds <= 0) continue;
        const dev = s.deviceId || "local";
        if (!audioByDev.has(dev)) audioByDev.set(dev, []);
        audioByDev.get(dev).push(s);
      }
      const fgByDev = new Map();
      for (const fg of fgSegments) {
        if (fg.endTs <= fg.startTs) continue;
        const dev = fg.deviceId || "local";
        if (!fgByDev.has(dev)) fgByDev.set(dev, []);
        fgByDev.get(dev).push(fg);
      }
      for (const [dev, devAudio] of audioByDev.entries()) {
        const devUnion = mergeIntervals(devAudio);
        const devFg = fgByDev.get(dev) || [];
        const res = intersectAudioUnionWithForeground(devUnion, devFg, appSeconds, catSeconds, appMap);
        unionTotal += res.unionTotal;
        coveredTotal += res.coveredTotal;
      }
    } else {
      const audioUnion = mergeIntervals(audioSegs);
      const res = intersectAudioUnionWithForeground(audioUnion, fgSegments, appSeconds, catSeconds, appMap);
      unionTotal = res.unionTotal;
      coveredTotal = res.coveredTotal;
    }

    if (unionTotal <= 0) {
      return { total: 0, idleSeconds: 0, categories: [], apps: [] };
    }

    const idleSeconds = Math.max(0, unionTotal - coveredTotal);
    const categories = [];
    for (const [catId, secs] of catSeconds.entries()) {
      const cat = catMap.get(catId);
      categories.push({
        id: catId,
        name: cat ? cat.name : "未分类",
        color: cat ? cat.color : "#94a3b8",
        seconds: secs,
        pct: (secs / unionTotal) * 100,
      });
    }
    if (idleSeconds > 0) {
      categories.push({
        id: -1,
        name: "息屏 / 桌面纯听",
        color: "#64748b",
        seconds: idleSeconds,
        pct: (idleSeconds / unionTotal) * 100,
      });
    }
    categories.sort((a, b) => b.seconds - a.seconds);

    const apps = Array.from(appSeconds.entries())
      .map(([appId, secs]) => {
        const app = appMap.get(appId);
        return {
          appId,
          name: app ? app.effectiveName || app.displayName : `应用 #${appId}`,
          color: app ? app.categoryColor : "#6366f1",
          seconds: secs,
          pct: (secs / unionTotal) * 100,
        };
      })
      .sort((a, b) => b.seconds - a.seconds)
      .slice(0, 8);

    return { total: unionTotal, idleSeconds, categories, apps };
  }

  function computeMediaAnalytics(plays) {
    const albumMap = new Map();
    const trackMap = new Map();
    const artistMap = new Map();

    for (const p of plays) {
      const title = String(p.title || "未知曲目").trim();
      const artist = String(p.artist || "未知歌手").trim();
      const album = String(p.album || title || "单曲").trim();
      const dur = Math.max(0, Number(p.durationSeconds) || 0);

      const albumKey = `${album.toLowerCase()}||${artist.toLowerCase()}`;
      if (!albumMap.has(albumKey)) {
        albumMap.set(albumKey, {
          key: albumKey,
          album,
          artist,
          coverHash: p.coverHash || null,
          totalSeconds: 0,
          playCount: 0,
          lastPlayedTs: 0,
        });
      }
      const alb = albumMap.get(albumKey);
      alb.totalSeconds += dur;
      alb.playCount += 1;
      if (!alb.coverHash && p.coverHash) alb.coverHash = p.coverHash;
      if (p.endTs > alb.lastPlayedTs) alb.lastPlayedTs = p.endTs;

      const trackKey = `${title.toLowerCase()}||${artist.toLowerCase()}||${album.toLowerCase()}`;
      if (!trackMap.has(trackKey)) {
        trackMap.set(trackKey, {
          key: trackKey,
          title,
          artist,
          album,
          albumKey,
          coverHash: p.coverHash || null,
          totalSeconds: 0,
          playCount: 0,
          lastPlayedTs: 0,
        });
      }
      const trk = trackMap.get(trackKey);
      trk.totalSeconds += dur;
      trk.playCount += 1;
      if (!trk.coverHash && p.coverHash) trk.coverHash = p.coverHash;
      if (p.endTs > trk.lastPlayedTs) trk.lastPlayedTs = p.endTs;

      const artistKey = artist.toLowerCase();
      if (!artistMap.has(artistKey)) {
        artistMap.set(artistKey, {
          artist,
          totalSeconds: 0,
          playCount: 0,
          tracks: new Set(),
        });
      }
      const art = artistMap.get(artistKey);
      art.totalSeconds += dur;
      art.playCount += 1;
      art.tracks.add(title.toLowerCase());
    }

    const albums = Array.from(albumMap.values()).sort((a, b) => b.totalSeconds - a.totalSeconds);
    const tracks = Array.from(trackMap.values()).sort((a, b) => b.totalSeconds - a.totalSeconds);
    const artists = Array.from(artistMap.values())
      .map((a) => ({
        artist: a.artist,
        totalSeconds: a.totalSeconds,
        playCount: a.playCount,
        uniqueTracks: a.tracks.size,
      }))
      .sort((a, b) => b.totalSeconds - a.totalSeconds);
    const recent = plays.slice().sort((a, b) => b.startTs - a.startTs).slice(0, 50);

    return { albums, tracks, artists, recent };
  }

  function computeAnalytics() {
    const gapSeconds = state.config.mergeGapMinutes * 60;
    const appMap = new Map(state.apps.map((a) => [a.id, a]));
    const catMap = new Map(state.categories.map((c) => [c.id, c]));

    const filteredSegs = state.audioSegments.filter((seg) => {
      if (seg.durationSeconds <= 0) return false;
      if (state.selectedAppId !== null && seg.appId !== state.selectedAppId) return false;
      if (state.selectedTag !== null) {
        const tags = getAppTags(seg.appId);
        if (state.selectedTag === "__untagged__") {
          if (tags.length > 0) return false;
        } else if (!tags.includes(state.selectedTag)) {
          return false;
        }
      }
      return true;
    });

    const allUnion = mergeIntervals(state.audioSegments);
    const filteredUnion = mergeIntervals(filteredSegs);
    const totalSeconds = filteredUnion.reduce((acc, [s, e]) => acc + (e - s), 0);

    const hours = new Array(24).fill(0);
    const dayMap = new Map();
    for (const [s, e] of filteredUnion) {
      addIntervalToHours(s, e, hours);
      addIntervalToDays(s, e, dayMap);
    }

    const byAppSegs = new Map();
    for (const seg of state.audioSegments) {
      if (seg.durationSeconds <= 0) continue;
      if (!byAppSegs.has(seg.appId)) byAppSegs.set(seg.appId, []);
      byAppSegs.get(seg.appId).push(seg);
    }

    const appStats = [];
    let totalSessions = 0;
    let longestSession = null;

    for (const [appId, segs] of byAppSegs.entries()) {
      const app = appMap.get(appId);
      if (!app) continue;
      const sessions = mergeSessionsForApp(segs, gapSeconds);
      let appTotal = 0;
      let firstTs = Infinity;
      let lastTs = 0;
      let appLongest = null;
      const appDayMap = new Map();
      const appHours = new Array(24).fill(0);

      for (const seg of segs) {
        appTotal += seg.durationSeconds;
        if (seg.startTs < firstTs) firstTs = seg.startTs;
        if (seg.endTs > lastTs) lastTs = seg.endTs;
        addIntervalToDays(seg.startTs, seg.endTs, appDayMap);
        addIntervalToHours(seg.startTs, seg.endTs, appHours);
      }
      for (const sess of sessions) {
        if (!appLongest || sess.activeSeconds > appLongest.activeSeconds) {
          appLongest = sess;
        }
      }

      const inFilter =
        (state.selectedAppId === null || state.selectedAppId === appId) &&
        (state.selectedTag === null ||
          (state.selectedTag === "__untagged__"
            ? getAppTags(appId).length === 0
            : getAppTags(appId).includes(state.selectedTag)));

      if (inFilter) {
        totalSessions += sessions.length;
        if (appLongest && (!longestSession || appLongest.activeSeconds > longestSession.activeSeconds)) {
          longestSession = {
            ...appLongest,
            appName: app.effectiveName || app.displayName,
          };
        }
      }

      appStats.push({
        app,
        totalSeconds: appTotal,
        sessionCount: sessions.length,
        activeDays: appDayMap.size,
        longestSession: appLongest,
        firstTs: firstTs === Infinity ? null : firstTs,
        lastTs: lastTs === 0 ? null : lastTs,
        sessions: sessions.sort((a, b) => b.startTs - a.startTs),
        hours: appHours,
        tags: getAppTags(appId),
      });
    }

    appStats.sort((a, b) => b.totalSeconds - a.totalSeconds);

    // Filtered leaderboard rows
    const leaderboard = appStats.filter((item) => {
      if (state.selectedTag !== null) {
        if (state.selectedTag === "__untagged__") return item.tags.length === 0;
        return item.tags.includes(state.selectedTag);
      }
      return true;
    });

    // Tag distribution
    const tagMap = new Map();
    for (const item of appStats) {
      if (item.tags.length === 0) {
        tagMap.set("__untagged__", (tagMap.get("__untagged__") || 0) + item.totalSeconds);
      } else {
        for (const t of item.tags) {
          tagMap.set(t, (tagMap.get(t) || 0) + item.totalSeconds);
        }
      }
    }
    const tagStats = Array.from(tagMap.entries())
      .map(([tag, seconds]) => ({
        tag,
        name: tag === "__untagged__" ? "未打标签" : tag,
        seconds,
      }))
      .sort((a, b) => b.seconds - a.seconds);

    const daySet = new Set(dayMap.keys());
    const trendDays = Array.from(dayMap.entries())
      .sort((a, b) => a[0].localeCompare(b[0]))
      .map(([day, seconds]) => ({ day, seconds }));

    const activity = computeAccompanyingActivity(
      filteredSegs.length > 0 ? filteredSegs : state.audioSegments,
      state.fgSegments,
      appMap,
      catMap,
      state.devices.length > 1 && state.deviceFilter === "all"
        ? state.activityMatchMode
        : "cross"
    );

    const mediaFiltered = state.mediaPlays.filter((p) => {
      if (state.selectedAppId !== null && p.appId !== state.selectedAppId) return false;
      return true;
    });
    const media = computeMediaAnalytics(mediaFiltered);

    return {
      totalSeconds,
      rawSumSeconds: state.audioSegments.reduce((a, s) => a + s.durationSeconds, 0),
      appCount: leaderboard.length,
      totalSessions,
      longestStreak: computeLongestStreak(daySet),
      activeDays: daySet.size,
      longestSession,
      hours,
      trendDays,
      appStats,
      leaderboard,
      tagStats,
      activity,
      media,
    };
  }

  function inferChronotype(hours) {
    const total = hours.reduce((a, b) => a + b, 0);
    if (total <= 0) return "暂无作息特征";
    const morning = hours.slice(6, 12).reduce((a, b) => a + b, 0);
    const afternoon = hours.slice(12, 18).reduce((a, b) => a + b, 0);
    const evening = hours.slice(18, 23).reduce((a, b) => a + b, 0);
    const lateNight = hours[23] + hours.slice(0, 6).reduce((a, b) => a + b, 0);
    const pairs = [
      ["晨间听歌党", morning],
      ["午后旋律派", afternoon],
      ["晚间沉浸党", evening],
      ["深夜耳机控", lateNight],
    ].sort((a, b) => b[1] - a[1]);
    return `${pairs[0][0]} · ${Math.round((pairs[0][1] / total) * 100)}%`;
  }

  // ==================== Data Loading ====================

  async function ensureCoversLoaded(plays) {
    const needed = [];
    const seen = new Set();
    for (const p of plays) {
      const h = p.coverHash;
      if (h && !state.coverCache.has(h) && !seen.has(h)) {
        seen.add(h);
        needed.push(h);
      }
    }
    if (needed.length === 0) return;
    // Fetch in batches of 100
    for (let i = 0; i < needed.length; i += 100) {
      const batch = needed.slice(i, i + 100);
      try {
        const map = await TT.getMediaCovers(batch);
        if (map && typeof map === "object") {
          for (const [k, v] of Object.entries(map)) {
            state.coverCache.set(k, v);
          }
        }
      } catch (_) {}
    }
  }

  function renderActivityModeToggle() {
    const el = $("activity-mode-toggle");
    if (!el) return;
    const show = Array.isArray(state.devices) && state.devices.length > 1 && state.deviceFilter === "all";
    el.classList.toggle("hidden", !show);
    if (show) {
      el.querySelectorAll(".seg-btn").forEach((btn) => {
        btn.classList.toggle("active", btn.dataset.mode === state.activityMatchMode);
      });
    }
  }

  function renderDeviceFilterBar() {
    renderActivityModeToggle();
    const el = $("device-filter-toggle");
    if (!el) return;
    if (!Array.isArray(state.devices) || state.devices.length <= 1) {
      el.classList.add("hidden");
      el.innerHTML = "";
      return;
    }
    el.classList.remove("hidden");
    const items = [{ id: "all", name: "全部设备" }].concat(
      state.devices.map((d) => ({ id: d.id, name: d.name }))
    );
    el.innerHTML = items
      .map(
        (d) =>
          `<button type="button" data-device="${escapeHtml(d.id)}" class="seg-btn ${
            state.deviceFilter === d.id ? "active" : ""
          }">${escapeHtml(d.name)}</button>`
      )
      .join("");
    el.querySelectorAll(".seg-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        state.deviceFilter = btn.dataset.device || "all";
        state.selectedAppId = null;
        void loadAllData();
      });
    });
  }

  async function loadAllData() {
    if (isLoadingData) {
      pendingReload = true;
      return;
    }
    isLoadingData = true;
    try {
      const [categories, apps, savedCfg, devices] = await Promise.all([
        TT.getCategories(),
        TT.getApps(true),
        TT.storage.get(),
        typeof TT.getDevices === "function" ? TT.getDevices().catch(() => []) : Promise.resolve([]),
      ]);
      state.categories = Array.isArray(categories) ? categories : [];
      state.apps = Array.isArray(apps) ? apps : [];
      state.devices = Array.isArray(devices) ? devices : [];
      if (
        state.deviceFilter !== "all" &&
        !state.devices.some((d) => d.id === state.deviceFilter)
      ) {
        state.deviceFilter = "all";
      }
      renderDeviceFilterBar();

      state.config = normalizeConfig(savedCfg);
      if (!savedCfg) {
        await TT.storage.set(state.config);
      }
      await syncTrackedAppsToHost();

      const bounds = getRangeBounds();
      const poolApps = getMusicPoolApps(state.config);
      const poolIds = poolApps.map((a) => a.id);
      const activeDeviceId = state.deviceFilter === "all" ? null : state.deviceFilter;

      let audioSegs = [];
      let mediaPlays = [];
      if (state.viewMode === "all") {
        audioSegs = await TT.queryAudioSegments({
          startTs: bounds.startTs,
          endTs: bounds.endTs,
          appIds: null,
          deviceId: activeDeviceId,
        });
        mediaPlays = await TT.queryMediaPlays({
          startTs: bounds.startTs,
          endTs: bounds.endTs,
          appIds: null,
          deviceId: activeDeviceId,
        });
      } else if (poolIds.length > 0) {
        [audioSegs, mediaPlays] = await Promise.all([
          TT.queryAudioSegments({
            startTs: bounds.startTs,
            endTs: bounds.endTs,
            appIds: poolIds,
            deviceId: activeDeviceId,
          }),
          TT.queryMediaPlays({
            startTs: bounds.startTs,
            endTs: bounds.endTs,
            appIds: poolIds,
            deviceId: activeDeviceId,
          }),
        ]);
      }

      const fgSegs = await TT.querySegments({
        startTs: bounds.startTs,
        endTs: bounds.endTs,
        appIds: null,
        deviceId: activeDeviceId,
      });

      state.audioSegments = Array.isArray(audioSegs) ? audioSegs : [];
      state.mediaPlays = Array.isArray(mediaPlays) ? mediaPlays : [];
      state.fgSegments = Array.isArray(fgSegs) ? fgSegs : [];

      await ensureCoversLoaded(state.mediaPlays);

      try {
        const ret = await TT.getMediaRetentionSettings();
        if (ret && typeof ret.enabled === "boolean" && Number.isFinite(ret.retentionDays)) {
          state.mediaRetention = {
            enabled: ret.enabled,
            retentionDays: Math.max(1, Math.min(3650, Math.round(ret.retentionDays))),
          };
        }
      } catch (_) {}

      state.computed = computeAnalytics();
      render();
    } catch (err) {
      showToast(`读取数据失败: ${err.message || err}`);
    } finally {
      isLoadingData = false;
      if (pendingReload) {
        pendingReload = false;
        scheduleDataReload(250);
      }
    }
  }

  function applyNowPlaying(np) {
    state.nowPlaying = np || null;
    const sig = np && np.isPlaying && np.title
      ? `${np.deviceId || ""}|${np.sourceAppId || ""}|${np.title}|${np.artist || ""}|1`
      : "idle";
    if (lastNpSig && lastNpSig !== sig) {
      scheduleDataReload(800);
    }
    lastNpSig = sig;
    renderNowPlaying();
  }

  async function pollNowPlaying() {
    try {
      const deviceId = state.deviceFilter === "all" ? null : state.deviceFilter;
      const np = await TT.getNowPlaying({ deviceId });
      applyNowPlaying(np);
    } catch (_) {}
  }

  // ==================== Rendering ====================

  function renderNowPlaying() {
    const card = $("now-playing-card");
    const dotLabel = $("np-status-label");
    const appBadge = $("np-app-badge");
    const titleEl = $("np-title");
    const metaEl = $("np-meta");
    const coverEl = $("np-cover");
    const eqEl = $("np-eq");
    const elapsedEl = $("np-elapsed");

    const np = state.nowPlaying;
    if (np && np.isPlaying && np.title) {
      card.classList.add("is-playing");
      dotLabel.textContent = "正在播放";
      const baseAppName = np.appName || np.appKey || "音乐播放器";
      appBadge.textContent =
        np.deviceName && np.deviceId && np.deviceId !== "local"
          ? `${baseAppName} · ${np.deviceName}`
          : baseAppName;
      appBadge.classList.remove("hidden");
      titleEl.textContent = np.title;
      const parts = [];
      if (np.artist) parts.push(np.artist);
      if (np.album) parts.push(np.album);
      metaEl.textContent = parts.length > 0 ? parts.join(" · ") : "未知歌手";

      const coverSrc = sanitizeImageSrc(
        np.coverDataUrl || (np.coverHash ? state.coverCache.get(np.coverHash) : null)
      );
      if (coverSrc) {
        coverEl.innerHTML = `<img src="${escapeHtml(coverSrc)}" alt="" />`;
      } else {
        coverEl.innerHTML = `<div class="disc-placeholder">♪</div>`;
      }

      eqEl.classList.remove("hidden");
      if (np.startedAtTs) {
        const elapsed = Math.floor(Date.now() / 1000) - np.startedAtTs;
        elapsedEl.textContent = formatMmSs(elapsed);
        elapsedEl.classList.remove("hidden");
      } else {
        elapsedEl.classList.add("hidden");
      }
    } else {
      card.classList.remove("is-playing");
      dotLabel.textContent = "当前未检测到音乐池播放";
      appBadge.classList.add("hidden");
      titleEl.textContent = "等待音乐播放器发声…";
      const poolCount = getMusicPoolApps(state.config).length;
      metaEl.textContent =
        poolCount > 0
          ? `已监听 ${poolCount} 个音乐池应用（PC SMTC / 已配对手机实时推送），单曲满 10 秒自动归档。`
          : "当前音乐池为空，请点击「音乐池与设置」勾选音乐播放器。";
      coverEl.innerHTML = `<div class="disc-placeholder">♪</div>`;
      eqEl.classList.add("hidden");
      elapsedEl.classList.add("hidden");
    }
  }

  function render() {
    const bounds = getRangeBounds();
    $("range-badge").textContent = bounds.label;

    const poolApps = getMusicPoolApps(state.config);
    $("pool-summary").textContent =
      state.viewMode === "all"
        ? `当前视角：全部发声应用（已识别 ${state.computed?.appCount || 0} 个）`
        : `当前视角：音乐播放器（音乐池 ${poolApps.length} 个应用，同时作为 SMTC 白名单）`;

    // Sync toggle buttons
    document.querySelectorAll("#view-mode-toggle .seg-btn").forEach((b) => {
      b.classList.toggle("active", b.dataset.view === state.viewMode);
    });
    document.querySelectorAll("#range-pills .seg-btn").forEach((b) => {
      b.classList.toggle("active", b.dataset.range === state.rangeMode);
    });
    $("custom-dates").classList.toggle("hidden", state.rangeMode !== "custom");
    document.querySelectorAll("#pie-mode-toggle .seg-btn").forEach((b) => {
      b.classList.toggle("active", b.dataset.mode === state.pieMode);
    });
    document.querySelectorAll("#media-tab-toggle .seg-btn").forEach((b) => {
      b.classList.toggle("active", b.dataset.mtab === state.mediaTab);
    });

    // Filter banner
    const banner = $("filter-banner");
    if (state.selectedAppId !== null || state.selectedTag !== null) {
      const parts = [];
      if (state.selectedAppId !== null) {
        const app = state.apps.find((a) => a.id === state.selectedAppId);
        parts.push(`应用：${app ? app.effectiveName || app.displayName : state.selectedAppId}`);
      }
      if (state.selectedTag !== null) {
        parts.push(`标签：${state.selectedTag === "__untagged__" ? "未打标签" : state.selectedTag}`);
      }
      $("filter-banner-text").textContent = `已筛选 · ${parts.join(" / ")}`;
      banner.classList.remove("hidden");
    } else {
      banner.classList.add("hidden");
    }

    const c = state.computed;
    const hasData = c && (c.totalSeconds > 0 || state.audioSegments.length > 0 || state.mediaPlays.length > 0);
    $("empty-state").classList.toggle("hidden", hasData);
    $("dashboard").classList.toggle("hidden", !hasData);

    renderNowPlaying();

    if (!hasData) {
      if (state.viewMode === "music" && poolApps.length === 0) {
        $("empty-title").textContent = "音乐池还没有添加播放器";
        $("empty-desc").textContent =
          "点击「配置音乐池」，勾选你的桌面音乐客户端（或切换右上角「全部发声应用」先查看已录到的声音）。";
      } else {
        $("empty-title").textContent = "所选范围内还没有音频播放记录";
        $("empty-desc").textContent =
          "后台 WASAPI 多设备音频采集已开启。播放音频超过 3 秒后会自动记录到此处。";
      }
      return;
    }

    // KPIs
    $("kpi-total-label").textContent = state.viewMode === "all" ? "总发声时长" : "总听歌时长";
    $("kpi-total-time").textContent = formatDuration(c.totalSeconds);
    $("kpi-total-sub").textContent =
      c.rawSumSeconds > c.totalSeconds + 5
        ? `并发去重后（分轨合计 ${formatDurationCompact(c.rawSumSeconds)}）`
        : "已对并发音轨区间并集去重";
    $("kpi-app-count").textContent = `${c.appCount} 个`;
    $("kpi-session-sub").textContent = `共 ${c.totalSessions} 次播放会话`;
    $("kpi-streak").textContent = `${c.longestStreak} 天`;
    $("kpi-active-days-sub").textContent = `累计活跃 ${c.activeDays} 天`;
    if (c.longestSession) {
      $("kpi-longest-session").textContent = formatDuration(c.longestSession.activeSeconds);
      $("kpi-longest-sub").textContent = `${c.longestSession.appName} · ${formatDate(c.longestSession.startTs)}`;
    } else {
      $("kpi-longest-session").textContent = "0 秒";
      $("kpi-longest-sub").textContent = "暂无记录";
    }

    $("rank-title").textContent = state.viewMode === "all" ? "发声应用排行榜" : "播放器时长排行榜";
    $("rank-count").textContent = `${c.leaderboard.length} 个`;
    $("chronotype-badge").textContent = inferChronotype(c.hours);
    $("trend-count").textContent = `${c.trendDays.length} 天`;

    renderLeaderboard(c);
    renderMediaSection(c);
    renderActivityLinkage(c);
    renderCharts();
  }

  function renderLeaderboard(c) {
    const container = $("leaderboard");
    if (c.leaderboard.length === 0) {
      container.innerHTML = `<div class="media-empty">当前筛选条件下暂无应用</div>`;
      return;
    }
    const maxSec = c.leaderboard[0].totalSeconds || 1;
    container.innerHTML = c.leaderboard
      .map((item, idx) => {
        const color = sanitizeHexColor(PALETTE[idx % PALETTE.length]);
        const pct = Math.max(2, (item.totalSeconds / maxSec) * 100);
        const tagsHtml = item.tags
          .map((t) => `<span class="mini-tag">${escapeHtml(t)}</span>`)
          .join("");
        return `
          <div class="rank-row" data-app-id="${item.app.id}">
            <span class="rank-num">${idx + 1}</span>
            ${renderIconHtml(item.app, false)}
            <div class="rank-main">
              <div class="rank-top">
                <span class="rank-name">${escapeHtml(item.app.effectiveName || item.app.displayName)}</span>
                <span class="rank-time">${formatDuration(item.totalSeconds)}</span>
              </div>
              <div class="rank-bar-bg">
                <div class="rank-bar-fill" style="width:${pct.toFixed(1)}%;background:${color};"></div>
              </div>
              ${tagsHtml ? `<div class="rank-tags">${tagsHtml}</div>` : ""}
            </div>
          </div>
        `;
      })
      .join("");

    container.querySelectorAll(".rank-row").forEach((el) => {
      el.addEventListener("click", () => {
        openDrawer(Number(el.dataset.appId));
      });
    });
  }

  function renderMediaSection(c) {
    const container = $("media-content");
    const filterBar = $("album-filter-bar");
    const media = c.media;
    const hintEl = $("media-hint");
    if (hintEl) {
      hintEl.textContent = state.mediaRetention.enabled
        ? `来自音乐池应用的 SMTC 本地记录（单曲满 10 秒归档 · 自动清理：>${state.mediaRetention.retentionDays} 天且仅听 1 次）`
        : "来自音乐池应用的 SMTC 本地记录（单曲满 10 秒归档 · 已关闭单次曲目自动清理）";
    }

    if (state.selectedAlbumKey) {
      const alb = media.albums.find((a) => a.key === state.selectedAlbumKey);
      if (alb) {
        $("album-filter-text").textContent = `当前专辑筛选：${alb.album}（${alb.artist}）`;
        filterBar.classList.remove("hidden");
      } else {
        state.selectedAlbumKey = null;
        filterBar.classList.add("hidden");
      }
    } else {
      filterBar.classList.add("hidden");
    }

    if (state.mediaPlays.length === 0) {
      container.innerHTML = `<div class="media-empty">暂未记录到曲目与专辑封面。请确认播放器在「音乐池」中且支持 Windows SMTC，单曲播放满 10 秒后会自动归档。</div>`;
      return;
    }

    if (state.mediaTab === "albums") {
      if (media.albums.length === 0) {
        container.innerHTML = `<div class="media-empty">暂无专辑数据</div>`;
        return;
      }
      container.innerHTML = `<div class="album-grid">${media.albums
        .slice(0, 48)
        .map((alb) => {
          const coverSrc = sanitizeImageSrc(alb.coverHash ? state.coverCache.get(alb.coverHash) : null);
          const coverInner = coverSrc
            ? `<img src="${escapeHtml(coverSrc)}" alt="" />`
            : `<span class="album-cover-fallback">♪</span>`;
          return `
            <button type="button" class="album-card" data-album-key="${escapeHtml(alb.key)}">
              <div class="album-cover-box">${coverInner}</div>
              <div class="album-title" title="${escapeHtml(alb.album)}">${escapeHtml(alb.album)}</div>
              <div class="album-artist" title="${escapeHtml(alb.artist)}">${escapeHtml(alb.artist)}</div>
              <div class="album-stats">${alb.playCount} 次 · ${formatDurationCompact(alb.totalSeconds)}</div>
            </button>
          `;
        })
        .join("")}</div>`;
      container.querySelectorAll(".album-card").forEach((btn) => {
        btn.addEventListener("click", () => {
          state.selectedAlbumKey = btn.dataset.albumKey;
          state.mediaTab = "tracks";
          document.querySelectorAll("#media-tab-toggle .seg-btn").forEach((b) => {
            b.classList.toggle("active", b.dataset.mtab === "tracks");
          });
          renderMediaSection(state.computed);
        });
      });
      return;
    }

    if (state.mediaTab === "tracks") {
      const tracks = state.selectedAlbumKey
        ? media.tracks.filter((t) => t.albumKey === state.selectedAlbumKey)
        : media.tracks;
      if (tracks.length === 0) {
        container.innerHTML = `<div class="media-empty">暂无曲目记录</div>`;
        return;
      }
      container.innerHTML = `
        <div class="media-table-wrap">
          <table class="media-table">
            <thead>
              <tr><th>#</th><th>歌曲</th><th>专辑</th><th>播放次数</th><th>累计时长</th></tr>
            </thead>
            <tbody>
              ${tracks
                .slice(0, 50)
                .map((t, i) => {
                  const coverSrc = sanitizeImageSrc(t.coverHash ? state.coverCache.get(t.coverHash) : null);
                  const thumb = coverSrc ? `<img src="${escapeHtml(coverSrc)}" alt="" />` : "♪";
                  return `
                    <tr>
                      <td>${i + 1}</td>
                      <td>
                        <div class="track-cell">
                          <div class="track-thumb">${thumb}</div>
                          <div>
                            <div class="track-title-text">${escapeHtml(t.title)}</div>
                            <div class="track-sub-text">${escapeHtml(t.artist)}</div>
                          </div>
                        </div>
                      </td>
                      <td>${escapeHtml(t.album)}</td>
                      <td>${t.playCount}</td>
                      <td>${formatDuration(t.totalSeconds)}</td>
                    </tr>
                  `;
                })
                .join("")}
            </tbody>
          </table>
        </div>
      `;
      return;
    }

    if (state.mediaTab === "artists") {
      container.innerHTML = `
        <div class="media-table-wrap">
          <table class="media-table">
            <thead>
              <tr><th>#</th><th>歌手</th><th>曲目数</th><th>播放次数</th><th>累计时长</th></tr>
            </thead>
            <tbody>
              ${media.artists
                .slice(0, 50)
                .map(
                  (a, i) => `
                  <tr>
                    <td>${i + 1}</td>
                    <td><strong>${escapeHtml(a.artist)}</strong></td>
                    <td>${a.uniqueTracks} 首</td>
                    <td>${a.playCount} 次</td>
                    <td>${formatDuration(a.totalSeconds)}</td>
                  </tr>
                `
                )
                .join("")}
            </tbody>
          </table>
        </div>
      `;
      return;
    }

    // recent
    container.innerHTML = `
      <div class="media-table-wrap">
        <table class="media-table">
          <thead>
            <tr><th>时间</th><th>歌曲</th><th>专辑</th><th>时长</th></tr>
          </thead>
          <tbody>
            ${media.recent
              .map((p) => {
                const coverSrc = sanitizeImageSrc(p.coverHash ? state.coverCache.get(p.coverHash) : null);
                const thumb = coverSrc ? `<img src="${escapeHtml(coverSrc)}" alt="" />` : "♪";
                return `
                  <tr>
                    <td>${formatDate(p.startTs)} ${formatClock(p.startTs)}</td>
                    <td>
                      <div class="track-cell">
                        <div class="track-thumb">${thumb}</div>
                        <div>
                          <div class="track-title-text">${escapeHtml(p.title)}</div>
                          <div class="track-sub-text">${escapeHtml(p.artist || "未知歌手")}</div>
                        </div>
                      </div>
                    </td>
                    <td>${escapeHtml(p.album || "-")}</td>
                    <td>${formatDuration(p.durationSeconds)}</td>
                  </tr>
                `;
              })
              .join("")}
          </tbody>
        </table>
      </div>
    `;
  }

  function renderActivityLinkage(c) {
    const act = c.activity;
    const badge = $("activity-badge");
    const catEl = $("activity-categories");
    const appEl = $("activity-apps");

    if (!act || act.total <= 0) {
      badge.textContent = "暂无伴随数据";
      catEl.innerHTML = `<div class="media-empty">暂无可分析的音频区间</div>`;
      appEl.innerHTML = `<div class="media-empty">暂无伴随前台应用</div>`;
      return;
    }

    const top = act.categories[0];
    badge.textContent = top ? `最常伴随：${top.name} (${top.pct.toFixed(0)}%)` : "暂无伴随数据";

    catEl.innerHTML = act.categories
      .map(
        (cat) => {
          const safeColor = sanitizeHexColor(cat.color);
          return `
        <div class="activity-row">
          <div class="activity-row-top">
            <div class="activity-name-wrap">
              <span class="color-dot" style="background:${safeColor};"></span>
              <span class="activity-name">${escapeHtml(cat.name)}</span>
            </div>
            <span class="activity-val">${formatDuration(cat.seconds)} · ${cat.pct.toFixed(1)}%</span>
          </div>
          <div class="activity-bar-bg">
            <div class="activity-bar-fill" style="width:${Math.max(1, cat.pct).toFixed(1)}%;background:${safeColor};"></div>
          </div>
        </div>
      `;
        }
      )
      .join("");

    if (act.apps.length === 0) {
      appEl.innerHTML = `<div class="media-empty">所选音频时段均处于息屏 / 桌面纯听状态</div>`;
    } else {
      appEl.innerHTML = act.apps
        .map(
          (app) => {
            const safeColor = sanitizeHexColor(app.color);
            return `
          <div class="activity-row">
            <div class="activity-row-top">
              <div class="activity-name-wrap">
                <span class="color-dot" style="background:${safeColor};"></span>
                <span class="activity-name">${escapeHtml(app.name)}</span>
              </div>
              <span class="activity-val">${formatDuration(app.seconds)} · ${app.pct.toFixed(1)}%</span>
            </div>
            <div class="activity-bar-bg">
              <div class="activity-bar-fill" style="width:${Math.max(1, app.pct).toFixed(1)}%;background:${safeColor};"></div>
            </div>
          </div>
        `;
          }
        )
        .join("");
    }
  }

  function renderCharts() {
    if (!window.echarts || !state.computed) return;
    const isDark = state.theme === "dark";
    const textColor = isDark ? "#cbd5e1" : "#475569";
    const mutedColor = isDark ? "#94a3b8" : "#64748b";
    const gridColor = isDark ? "#1e293b" : "#e2e8f0";
    const c = state.computed;

    // 1. Pie chart
    if (!pieChart) {
      pieChart = window.echarts.init($("pie-chart"));
      pieChart.on("click", (params) => {
        if (!params || !params.data) return;
        if (state.pieMode === "app") {
          const aid = params.data.appId;
          state.selectedAppId = state.selectedAppId === aid ? null : aid;
          state.selectedTag = null;
        } else {
          const tag = params.data.tagKey;
          state.selectedTag = state.selectedTag === tag ? null : tag;
          state.selectedAppId = null;
        }
        state.computed = computeAnalytics();
        render();
      });
    }

    const pieData =
      state.pieMode === "app"
        ? c.appStats.slice(0, 12).map((item, i) => ({
            value: item.totalSeconds,
            name: item.app.effectiveName || item.app.displayName,
            appId: item.app.id,
            itemStyle: { color: PALETTE[i % PALETTE.length] },
          }))
        : c.tagStats.map((t, i) => ({
            value: t.seconds,
            name: t.name,
            tagKey: t.tag,
            itemStyle: { color: PALETTE[i % PALETTE.length] },
          }));

    pieChart.setOption(
      {
        backgroundColor: "transparent",
        tooltip: {
          trigger: "item",
          formatter: (p) => `${escapeHtml(p.name)}<br/>${formatDuration(p.value)} (${p.percent}%)`,
        },
        legend: {
          bottom: 0,
          textStyle: { color: mutedColor, fontSize: 11 },
        },
        series: [
          {
            type: "pie",
            radius: ["44%", "70%"],
            center: ["50%", "44%"],
            avoidLabelOverlap: true,
            itemStyle: {
              borderRadius: 6,
              borderColor: isDark ? "#0f172a" : "#ffffff",
              borderWidth: 2,
            },
            label: { show: false },
            data: pieData,
          },
        ],
      },
      true
    );

    // 2. 24-hour distribution
    if (!hourChart) {
      hourChart = window.echarts.init($("hour-chart"));
    }
    hourChart.setOption(
      {
        backgroundColor: "transparent",
        tooltip: {
          trigger: "axis",
          formatter: (items) => {
            const it = items[0];
            return `${String(it.dataIndex).padStart(2, "0")}:00 – ${String(it.dataIndex).padStart(2, "0")}:59<br/>${formatDuration(it.value * 60)}`;
          },
        },
        grid: { left: 42, right: 16, top: 18, bottom: 26 },
        xAxis: {
          type: "category",
          data: Array.from({ length: 24 }, (_, h) => `${h}`),
          axisLabel: { color: mutedColor, fontSize: 10 },
          axisLine: { lineStyle: { color: gridColor } },
        },
        yAxis: {
          type: "value",
          name: "分钟",
          nameTextStyle: { color: mutedColor, fontSize: 10 },
          axisLabel: { color: mutedColor, fontSize: 10 },
          splitLine: { lineStyle: { color: gridColor } },
        },
        series: [
          {
            type: "bar",
            barMaxWidth: 18,
            data: c.hours.map((s) => Number((s / 60).toFixed(1))),
            itemStyle: {
              color: "#6366f1",
              borderRadius: [4, 4, 0, 0],
            },
          },
        ],
      },
      true
    );

    // 3. Daily trend chart
    if (!trendChart) {
      trendChart = window.echarts.init($("trend-chart"));
    }
    trendChart.setOption(
      {
        backgroundColor: "transparent",
        tooltip: {
          trigger: "axis",
          formatter: (items) => {
            const it = items[0];
            return `${it.name}<br/>${formatDuration(it.value * 60)}`;
          },
        },
        grid: { left: 44, right: 16, top: 18, bottom: 28 },
        xAxis: {
          type: "category",
          data: c.trendDays.map((d) => d.day.slice(5)),
          axisLabel: { color: mutedColor, fontSize: 10 },
          axisLine: { lineStyle: { color: gridColor } },
        },
        yAxis: {
          type: "value",
          name: "分钟",
          nameTextStyle: { color: mutedColor, fontSize: 10 },
          axisLabel: { color: mutedColor, fontSize: 10 },
          splitLine: { lineStyle: { color: gridColor } },
        },
        series: [
          {
            type: "line",
            smooth: true,
            symbolSize: 5,
            data: c.trendDays.map((d) => Number((d.seconds / 60).toFixed(1))),
            lineStyle: { color: "#10b981", width: 2.5 },
            itemStyle: { color: "#10b981" },
            areaStyle: {
              color: isDark ? "rgba(16, 185, 129, 0.16)" : "rgba(16, 185, 129, 0.14)",
            },
          },
        ],
      },
      true
    );

    void textColor;
  }

  // ==================== Drawer ====================

  function openDrawer(appId) {
    state.drawerAppId = appId;
    renderDrawer();
    $("drawer-backdrop").classList.remove("hidden");
    $("app-drawer").classList.remove("hidden");
  }

  function closeDrawer() {
    state.drawerAppId = null;
    $("drawer-backdrop").classList.add("hidden");
    $("app-drawer").classList.add("hidden");
  }

  function renderDrawer() {
    if (state.drawerAppId === null || !state.computed) return;
    const item = state.computed.appStats.find((x) => x.app.id === state.drawerAppId);
    if (!item) return;

    const app = item.app;
    $("drawer-icon").innerHTML = renderIconHtml(app, true);
    $("drawer-name").textContent = app.effectiveName || app.displayName;
    $("drawer-cat-badge").textContent = app.categoryName || "未分类";
    $("drawer-exe").textContent = app.exeName || "";

    // Tag picker
    const assigned = new Set(getAppTags(app.id));
    $("drawer-tags").innerHTML = state.config.tags
      .map(
        (tag) => `
        <button type="button" class="tag-chip ${assigned.has(tag) ? "active" : ""}" data-tag="${escapeHtml(tag)}">
          ${escapeHtml(tag)}
        </button>
      `
      )
      .join("");
    $("drawer-tags")
      .querySelectorAll(".tag-chip")
      .forEach((btn) => {
        btn.addEventListener("click", async () => {
          const tag = btn.dataset.tag;
          const next = new Set(getAppTags(app.id));
          if (next.has(tag)) next.delete(tag);
          else next.add(tag);
          state.config.appTags[String(app.id)] = Array.from(next);
          await TT.storage.set(state.config);
          state.computed = computeAnalytics();
          render();
          renderDrawer();
        });
      });

    // Stats grid
    const avgSession = item.sessionCount > 0 ? item.totalSeconds / item.sessionCount : 0;
    const avgDay = item.activeDays > 0 ? item.totalSeconds / item.activeDays : 0;
    $("drawer-stats").innerHTML = [
      ["累计时长", formatDuration(item.totalSeconds)],
      ["会话次数", `${item.sessionCount} 次`],
      ["活跃天数", `${item.activeDays} 天`],
      ["单次平均", formatDuration(avgSession)],
      ["日均时长", formatDuration(avgDay)],
      ["单次最长", item.longestSession ? formatDuration(item.longestSession.activeSeconds) : "0 秒"],
    ]
      .map(
        ([label, val]) => `
        <div class="mini-stat">
          <div class="mini-stat-label">${label}</div>
          <div class="mini-stat-val">${val}</div>
        </div>
      `
      )
      .join("");

    // Sessions table
    $("drawer-sessions").innerHTML = item.sessions
      .slice(0, 30)
      .map(
        (s) => `
        <tr>
          <td>${formatDate(s.startTs)}</td>
          <td>${formatClock(s.startTs)} – ${formatClock(s.endTs)}</td>
          <td>${formatDuration(s.activeSeconds)}</td>
          <td>${s.fragmentCount}</td>
        </tr>
      `
      )
      .join("");
  }

  // ==================== Settings Modal ====================

  function openModal() {
    state.draftConfig = JSON.parse(JSON.stringify(state.config));
    state.draftRetention = {
      enabled: Boolean(state.mediaRetention.enabled),
      retentionDays: state.mediaRetention.retentionDays || 30,
    };
    state.cleanupConfirmArmed = false;
    state.activeModalTab = "pool";
    const box = $("cleanup-preview-box");
    if (box) {
      box.classList.add("hidden");
      box.className = "cleanup-preview-box hidden";
      box.textContent = "";
    }
    const runBtn = $("btn-run-cleanup");
    if (runBtn) {
      runBtn.classList.remove("confirming");
      runBtn.textContent = "立即清理";
    }
    renderModal();
    $("modal-backdrop").classList.remove("hidden");
    $("settings-modal").classList.remove("hidden");
  }

  function closeModal() {
    state.draftConfig = null;
    state.draftRetention = null;
    state.cleanupConfirmArmed = false;
    $("modal-backdrop").classList.add("hidden");
    $("settings-modal").classList.add("hidden");
  }

  function renderRetentionControls() {
    if (!state.draftRetention) return;
    $("media-prune-enabled").checked = Boolean(state.draftRetention.enabled);
    $("media-prune-days").value = String(state.draftRetention.retentionDays);
    document.querySelectorAll("#prune-presets .preset-chip").forEach((chip) => {
      chip.classList.toggle(
        "active",
        Number(chip.dataset.days) === state.draftRetention.retentionDays
      );
    });
  }

  function resetCleanupConfirm() {
    state.cleanupConfirmArmed = false;
    const runBtn = $("btn-run-cleanup");
    if (runBtn) {
      runBtn.classList.remove("confirming");
      runBtn.textContent = "立即清理";
    }
  }

  function renderModal() {
    if (!state.draftConfig) return;
    document.querySelectorAll(".modal-tabs .tab-btn").forEach((b) => {
      b.classList.toggle("active", b.dataset.tab === state.activeModalTab);
    });
    $("tab-pool").classList.toggle("hidden", state.activeModalTab !== "pool");
    $("tab-rules").classList.toggle("hidden", state.activeModalTab !== "rules");

    // Category checks
    const catSet = new Set(state.draftConfig.selectedCategoryIds);
    $("category-checks").innerHTML = state.categories
      .map(
        (cat) => `
        <label class="cat-check-item">
          <input type="checkbox" data-cat-id="${cat.id}" ${catSet.has(cat.id) ? "checked" : ""} />
          <span class="color-dot" style="background:${sanitizeHexColor(cat.color)};"></span>
          <span>${escapeHtml(cat.name)}</span>
        </label>
      `
      )
      .join("");
    $("category-checks")
      .querySelectorAll("input[type=checkbox]")
      .forEach((cb) => {
        cb.addEventListener("change", () => {
          const cid = Number(cb.dataset.catId);
          const next = new Set(state.draftConfig.selectedCategoryIds);
          if (cb.checked) next.add(cid);
          else next.delete(cid);
          state.draftConfig.selectedCategoryIds = Array.from(next);
          renderAppPoolList();
        });
      });

    renderAppPoolList();

    $("merge-gap-range").value = String(state.draftConfig.mergeGapMinutes);
    $("merge-gap-number").value = String(state.draftConfig.mergeGapMinutes);
    renderTagLibrary();
    renderRetentionControls();
  }

  function renderAppPoolList() {
    if (!state.draftConfig) return;
    const q = ($("app-search").value || "").trim().toLowerCase();
    const catSet = new Set(state.draftConfig.selectedCategoryIds);
    const incSet = new Set(state.draftConfig.includedAppIds);
    const excSet = new Set(state.draftConfig.excludedAppIds);

    const list = state.apps
      .filter((a) => !a.isIgnored)
      .filter((a) => {
        if (!q) return true;
        return (
          String(a.effectiveName || "").toLowerCase().includes(q) ||
          String(a.exeName || "").toLowerCase().includes(q)
        );
      })
      .sort((a, b) => {
        const am = isKnownMusicApp(a) ? 0 : 1;
        const bm = isKnownMusicApp(b) ? 0 : 1;
        if (am !== bm) return am - bm;
        return (b.totalSeconds || 0) - (a.totalSeconds || 0);
      });

    $("app-pool-list").innerHTML = list
      .map((app) => {
        const inCat = catSet.has(app.categoryId);
        const isInc = incSet.has(app.id);
        const isExc = excSet.has(app.id);
        const effectiveIn = !isExc && (inCat || isInc || isKnownMusicApp(app));
        const hint = isKnownMusicApp(app) ? " · 推荐播放器" : "";
        const plat = app.platform === "android" || String(app.appKey || "").startsWith("android:") ? " [Android]" : "";
        return `
          <div class="pool-app-row">
            <div class="pool-app-info">
              ${renderIconHtml(app, false)}
              <div style="min-width:0;">
                <div class="pool-app-name">${escapeHtml(app.effectiveName || app.displayName)}${escapeHtml(plat)}</div>
                <div class="pool-app-sub">${escapeHtml(app.exeName)} · ${escapeHtml(app.categoryName)}${hint}</div>
              </div>
            </div>
            <div class="pool-status-btns">
              <button type="button" class="pool-pill ${effectiveIn ? "active-inc" : ""}" data-act="inc" data-app-id="${app.id}">计入</button>
              <button type="button" class="pool-pill ${isExc ? "active-exc" : ""}" data-act="exc" data-app-id="${app.id}">排除</button>
            </div>
          </div>
        `;
      })
      .join("");

    $("app-pool-list")
      .querySelectorAll(".pool-pill")
      .forEach((btn) => {
        btn.addEventListener("click", () => {
          const aid = Number(btn.dataset.appId);
          const act = btn.dataset.act;
          const inc = new Set(state.draftConfig.includedAppIds);
          const exc = new Set(state.draftConfig.excludedAppIds);
          if (act === "inc") {
            exc.delete(aid);
            inc.add(aid);
          } else {
            inc.delete(aid);
            exc.add(aid);
          }
          state.draftConfig.includedAppIds = Array.from(inc);
          state.draftConfig.excludedAppIds = Array.from(exc);
          renderAppPoolList();
        });
      });
  }

  function renderTagLibrary() {
    if (!state.draftConfig) return;
    $("tag-library-list").innerHTML = state.draftConfig.tags
      .map(
        (tag) => `
        <span class="tag-lib-item">
          <span>${escapeHtml(tag)}</span>
          <button type="button" class="tag-del-btn" data-tag="${escapeHtml(tag)}" aria-label="删除">×</button>
        </span>
      `
      )
      .join("");
    $("tag-library-list")
      .querySelectorAll(".tag-del-btn")
      .forEach((btn) => {
        btn.addEventListener("click", () => {
          const tag = btn.dataset.tag;
          state.draftConfig.tags = state.draftConfig.tags.filter((t) => t !== tag);
          renderTagLibrary();
        });
      });
  }

  // ==================== Events ====================

  function bindEvents() {
    document.querySelectorAll("#activity-mode-toggle .seg-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        state.activityMatchMode = btn.dataset.mode === "same" ? "same" : "cross";
        renderActivityModeToggle();
        state.computed = computeAnalytics();
        render();
      });
    });

    document.querySelectorAll("#view-mode-toggle .seg-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        state.viewMode = btn.dataset.view;
        state.selectedAppId = null;
        state.selectedTag = null;
        void loadAllData();
      });
    });

    document.querySelectorAll("#range-pills .seg-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        state.rangeMode = btn.dataset.range;
        if (state.rangeMode === "custom" && !state.customStart) {
          const now = new Date();
          const past = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 6);
          state.customStart = toDateStr(past);
          state.customEnd = toDateStr(now);
          $("custom-start").value = state.customStart;
          $("custom-end").value = state.customEnd;
        }
        void loadAllData();
      });
    });

    $("custom-start").addEventListener("change", () => {
      state.customStart = $("custom-start").value;
      if (state.rangeMode === "custom") void loadAllData();
    });
    $("custom-end").addEventListener("change", () => {
      state.customEnd = $("custom-end").value;
      if (state.rangeMode === "custom") void loadAllData();
    });

    $("btn-refresh").addEventListener("click", async () => {
      await Promise.all([loadAllData(), pollNowPlaying()]);
      showToast("已刷新音乐统计数据");
    });
    $("btn-settings").addEventListener("click", openModal);
    $("btn-empty-settings").addEventListener("click", openModal);
    $("btn-clear-filter").addEventListener("click", () => {
      state.selectedAppId = null;
      state.selectedTag = null;
      state.computed = computeAnalytics();
      render();
    });

    document.querySelectorAll("#pie-mode-toggle .seg-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        state.pieMode = btn.dataset.mode;
        render();
      });
    });

    document.querySelectorAll("#media-tab-toggle .seg-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        state.mediaTab = btn.dataset.mtab;
        render();
      });
    });

    $("btn-clear-album-filter").addEventListener("click", () => {
      state.selectedAlbumKey = null;
      renderMediaSection(state.computed);
    });

    // Drawer
    $("btn-close-drawer").addEventListener("click", closeDrawer);
    $("drawer-backdrop").addEventListener("click", closeDrawer);
    $("btn-drawer-add-tag").addEventListener("click", async () => {
      if (state.drawerAppId === null) return;
      const val = ($("drawer-new-tag").value || "").trim();
      if (!val) return;
      if (!state.config.tags.includes(val)) state.config.tags.push(val);
      const next = new Set(getAppTags(state.drawerAppId));
      next.add(val);
      state.config.appTags[String(state.drawerAppId)] = Array.from(next);
      $("drawer-new-tag").value = "";
      await TT.storage.set(state.config);
      state.computed = computeAnalytics();
      render();
      renderDrawer();
    });

    // Modal
    $("btn-close-modal").addEventListener("click", closeModal);
    $("btn-cancel-modal").addEventListener("click", closeModal);
    $("modal-backdrop").addEventListener("click", closeModal);
    document.querySelectorAll(".modal-tabs .tab-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        state.activeModalTab = btn.dataset.tab;
        renderModal();
      });
    });
    $("app-search").addEventListener("input", renderAppPoolList);
    $("merge-gap-range").addEventListener("input", () => {
      const v = Math.max(0, Math.min(60, Number($("merge-gap-range").value) || 0));
      state.draftConfig.mergeGapMinutes = v;
      $("merge-gap-number").value = String(v);
    });
    $("merge-gap-number").addEventListener("change", () => {
      const v = Math.max(0, Math.min(60, Number($("merge-gap-number").value) || 0));
      state.draftConfig.mergeGapMinutes = v;
      $("merge-gap-range").value = String(v);
      $("merge-gap-number").value = String(v);
    });
    $("btn-add-tag").addEventListener("click", () => {
      const val = ($("new-tag-input").value || "").trim();
      if (!val || state.draftConfig.tags.includes(val)) return;
      state.draftConfig.tags.push(val);
      $("new-tag-input").value = "";
      renderTagLibrary();
    });
    $("media-prune-enabled").addEventListener("change", () => {
      if (!state.draftRetention) return;
      state.draftRetention.enabled = $("media-prune-enabled").checked;
    });
    $("media-prune-days").addEventListener("change", () => {
      if (!state.draftRetention) return;
      const v = Math.max(1, Math.min(3650, Math.round(Number($("media-prune-days").value) || 30)));
      state.draftRetention.retentionDays = v;
      resetCleanupConfirm();
      renderRetentionControls();
    });
    document.querySelectorAll("#prune-presets .preset-chip").forEach((chip) => {
      chip.addEventListener("click", () => {
        if (!state.draftRetention) return;
        state.draftRetention.retentionDays = Number(chip.dataset.days) || 30;
        resetCleanupConfirm();
        renderRetentionControls();
      });
    });
    $("btn-preview-cleanup").addEventListener("click", async () => {
      if (!state.draftRetention) return;
      const box = $("cleanup-preview-box");
      try {
        const preview = await TT.previewMediaCleanup(state.draftRetention.retentionDays);
        box.classList.remove("hidden", "is-warn", "is-ok");
        if (preview.eligiblePlays === 0 && preview.orphanCovers === 0) {
          box.classList.add("is-ok");
          box.textContent = `当前没有超过 ${state.draftRetention.retentionDays} 天且仅听 1 次的曲目，也没有孤立封面需要清理。`;
        } else {
          box.classList.add("is-warn");
          box.textContent = `预览：将删除 ${preview.eligiblePlays} 条曲目记录、回收 ${preview.orphanCovers} 张孤立封面（约释放 ${formatBytes(preview.reclaimableBytes)}）。`;
        }
      } catch (err) {
        box.classList.remove("hidden", "is-ok");
        box.classList.add("is-warn");
        box.textContent = `预览失败: ${err.message || err}`;
      }
    });
    $("btn-run-cleanup").addEventListener("click", async () => {
      if (!state.draftRetention) return;
      const runBtn = $("btn-run-cleanup");
      const box = $("cleanup-preview-box");
      if (!state.cleanupConfirmArmed) {
        try {
          const preview = await TT.previewMediaCleanup(state.draftRetention.retentionDays);
          box.classList.remove("hidden", "is-warn", "is-ok");
          if (preview.eligiblePlays === 0 && preview.orphanCovers === 0) {
            box.classList.add("is-ok");
            box.textContent = `当前没有超过 ${state.draftRetention.retentionDays} 天且仅听 1 次的曲目或孤立封面需要清理。`;
            return;
          }
          box.classList.add("is-warn");
          box.textContent = `待确认：将删除 ${preview.eligiblePlays} 条曲目记录、回收 ${preview.orphanCovers} 张孤立封面（约 ${formatBytes(preview.reclaimableBytes)}）。再次点击「确认清理」立即执行。`;
          state.cleanupConfirmArmed = true;
          runBtn.classList.add("confirming");
          runBtn.textContent = "确认清理";
        } catch (err) {
          showToast(`预览失败: ${err.message || err}`);
        }
        return;
      }
      try {
        const res = await TT.runMediaCleanup(state.draftRetention.retentionDays);
        resetCleanupConfirm();
        state.coverCache.clear();
        box.classList.remove("hidden", "is-warn");
        box.classList.add("is-ok");
        box.textContent = `已清理 ${res.deletedPlays} 条曲目记录、回收 ${res.deletedCovers} 张封面，释放 ${formatBytes(res.reclaimedBytes)}。`;
        await loadAllData();
        showToast(`已释放 ${formatBytes(res.reclaimedBytes)} 空间`);
      } catch (err) {
        resetCleanupConfirm();
        showToast(`清理失败: ${err.message || err}`);
      }
    });
    $("btn-save-modal").addEventListener("click", async () => {
      if (!state.draftConfig) return;
      state.config = normalizeConfig(state.draftConfig);
      await TT.storage.set(state.config);
      if (state.draftRetention) {
        try {
          const saved = await TT.setMediaRetentionSettings(
            state.draftRetention.enabled,
            state.draftRetention.retentionDays
          );
          state.mediaRetention = saved;
        } catch (_) {}
      }
      await syncTrackedAppsToHost();
      closeModal();
      await Promise.all([loadAllData(), pollNowPlaying()]);
      showToast("已保存音乐池、SMTC 白名单与清理策略");
    });

    window.addEventListener("resize", () => {
      if (pieChart) pieChart.resize();
      if (hourChart) hourChart.resize();
      if (trendChart) trendChart.resize();
    });
  }

  async function init() {
    try {
      const theme = await TT.getTheme();
      applyTheme(theme);
      TT.onThemeChange(applyTheme);
    } catch (_) {}

    bindEvents();
    await loadAllData();
    await pollNowPlaying();
    if (typeof TT.onDataUpdated === "function") {
      TT.onDataUpdated(() => {
        if (!isModalOpen()) scheduleDataReload(300);
        void pollNowPlaying();
      });
    }
    if (typeof TT.onNowPlayingUpdated === "function") {
      TT.onNowPlayingUpdated((payload) => {
        if (payload && payload.isPlaying && payload.title) {
          const payloadDev = payload.deviceId || null;
          if (state.deviceFilter === "all") {
            const currentLocalActive =
              state.nowPlaying &&
              state.nowPlaying.isPlaying &&
              (!state.nowPlaying.deviceId || state.nowPlaying.deviceId === "local");
            if (currentLocalActive && payloadDev && payloadDev !== "local") {
              return;
            }
            applyNowPlaying(payload);
          } else if (state.deviceFilter === payloadDev) {
            applyNowPlaying(payload);
          }
          return;
        }
        if (state.deviceFilter === "local") return;
        const currentIsLocal =
          state.nowPlaying &&
          state.nowPlaying.isPlaying &&
          (!state.nowPlaying.deviceId || state.nowPlaying.deviceId === "local");
        if (currentIsLocal) return;
        applyNowPlaying(null);
      });
    }
    npTimer = setInterval(pollNowPlaying, 3000);
    dataTimer = setInterval(() => {
      if (!document.hidden && !isModalOpen()) {
        void loadAllData();
      }
    }, 15000);
    window.addEventListener("beforeunload", () => {
      if (npTimer) clearInterval(npTimer);
      if (dataTimer) clearInterval(dataTimer);
      if (reloadDebounceTimer) clearTimeout(reloadDebounceTimer);
    });
  }

  init();
})();
