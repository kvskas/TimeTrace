(function () {
  "use strict";

  const TT = window.TimeTrace;
  const DEFAULT_TAGS = ["RPG", "动作", "射击", "策略", "Galgame", "联机", "独立游戏"];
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
    rangeMode: "all",
    customStart: "",
    customEnd: "",
    pieMode: "game",
    selectedAppId: null,
    selectedTag: null,
    drawerAppId: null,
    allSegments: [],
    totalPcSeconds: 0,
    computed: null,
    draftConfig: null,
    activeModalTab: "pool",
  };

  let pieChart = null;
  let hourChart = null;
  let toastTimer = null;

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
    if (h > 0) {
      return m > 0 ? `${h} 小时 ${m} 分钟` : `${h} 小时`;
    }
    if (m > 0) {
      return s > 0 && m < 10 ? `${m} 分 ${s} 秒` : `${m} 分钟`;
    }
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
    if (state.computed) {
      renderCharts();
    }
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
    const nowTs = Math.floor(now.getTime() / 1000);
    if (state.rangeMode === "all") {
      return { startTs: null, endTs: null, statsStart: 0, statsEnd: nowTs + 60, label: "全部历史" };
    }
    if (state.rangeMode === "year") {
      const s = Math.floor(new Date(now.getFullYear(), 0, 1, 0, 0, 0).getTime() / 1000);
      const e = Math.floor(new Date(now.getFullYear() + 1, 0, 1, 0, 0, 0).getTime() / 1000);
      return { startTs: s, endTs: e, statsStart: s, statsEnd: e, label: `${now.getFullYear()} 年` };
    }
    if (state.rangeMode === "month") {
      const s = Math.floor(new Date(now.getFullYear(), now.getMonth(), 1, 0, 0, 0).getTime() / 1000);
      const e = Math.floor(new Date(now.getFullYear(), now.getMonth() + 1, 1, 0, 0, 0).getTime() / 1000);
      return { startTs: s, endTs: e, statsStart: s, statsEnd: e, label: `${now.getFullYear()} 年 ${now.getMonth() + 1} 月` };
    }
    if (state.rangeMode === "week") {
      const dayOfWeek = (now.getDay() + 6) % 7;
      const start = new Date(now.getFullYear(), now.getMonth(), now.getDate() - dayOfWeek, 0, 0, 0);
      const end = new Date(start.getFullYear(), start.getMonth(), start.getDate() + 7, 0, 0, 0);
      const endDisp = new Date(start.getFullYear(), start.getMonth(), start.getDate() + 6);
      const s = Math.floor(start.getTime() / 1000);
      const e = Math.floor(end.getTime() / 1000);
      return { startTs: s, endTs: e, statsStart: s, statsEnd: e, label: `${toDateStr(start)} ~ ${toDateStr(endDisp)}` };
    }
    if (state.rangeMode === "day") {
      const start = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 0, 0, 0);
      const end = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 0, 0, 0);
      const s = Math.floor(start.getTime() / 1000);
      const e = Math.floor(end.getTime() / 1000);
      return { startTs: s, endTs: e, statsStart: s, statsEnd: e, label: `今日 (${toDateStr(start)})` };
    }
    // custom
    const cs = state.customStart || toDateStr(now);
    const ce = state.customEnd || cs;
    const sDate = cs <= ce ? cs : ce;
    const eDate = cs <= ce ? ce : cs;
    const [sy, sm, sd] = sDate.split("-").map(Number);
    const [ey, em, ed] = eDate.split("-").map(Number);
    const s = Math.floor(new Date(sy, sm - 1, sd, 0, 0, 0).getTime() / 1000);
    const e = Math.floor(new Date(ey, em - 1, ed + 1, 0, 0, 0).getTime() / 1000);
    return { startTs: s, endTs: e, statsStart: s, statsEnd: e, label: `${sDate} ~ ${eDate}` };
  }

  function normalizeConfig(raw) {
    if (!raw || typeof raw !== "object") {
      const gameCat = state.categories.find((c) => c.name === "游戏");
      const entCat = state.categories.find((c) => c.name === "娱乐");
      const autoCat = gameCat || entCat;
      return {
        schemaVersion: 1,
        selectedCategoryIds: autoCat ? [autoCat.id] : [],
        includedAppIds: [],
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

  function getGameAppIds(cfg) {
    const catSet = new Set(cfg.selectedCategoryIds);
    const incSet = new Set(cfg.includedAppIds);
    const excSet = new Set(cfg.excludedAppIds);
    const ids = [];
    for (const app of state.apps) {
      if (app.isIgnored) continue;
      if (excSet.has(app.id)) continue;
      if (catSet.has(app.categoryId) || incSet.has(app.id)) {
        ids.push(app.id);
      }
    }
    return ids;
  }

  function getAppTags(appId) {
    const list = state.config.appTags[String(appId)];
    return Array.isArray(list) ? list : [];
  }

  // ==================== Computation ====================

  function splitSegmentByLocalDays(seg) {
    const days = [];
    let cur = seg.startTs;
    const end = seg.endTs;
    while (cur < end) {
      const d = new Date(cur * 1000);
      days.push(toDateStr(d));
      const nextMidnight = Math.floor(
        new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1, 0, 0, 0).getTime() / 1000
      );
      if (nextMidnight <= cur) break;
      cur = nextMidnight;
    }
    return days;
  }

  function addSegmentToHours(seg, hours) {
    let cur = seg.startTs;
    const end = seg.endTs;
    while (cur < end) {
      const d = new Date(cur * 1000);
      const h = d.getHours();
      const nextHour = Math.floor(
        new Date(d.getFullYear(), d.getMonth(), d.getDate(), h + 1, 0, 0).getTime() / 1000
      );
      const boundary = nextHour > cur ? Math.min(end, nextHour) : end;
      hours[h] += Math.max(0, boundary - cur);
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

  function computeAnalytics() {
    const gapSeconds = state.config.mergeGapMinutes * 60;
    const appMap = new Map(state.apps.map((a) => [a.id, a]));
    const byAppSegs = new Map();

    for (const seg of state.allSegments) {
      if (seg.durationSeconds <= 0) continue;
      if (!byAppSegs.has(seg.appId)) byAppSegs.set(seg.appId, []);
      byAppSegs.get(seg.appId).push(seg);
    }

    let totalSeconds = 0;
    let totalSessions = 0;
    let longestSession = null;
    const allDays = new Set();
    const gameStats = [];

    for (const [appId, segs] of byAppSegs.entries()) {
      const app = appMap.get(appId);
      if (!app) continue;
      const sessions = mergeSessionsForApp(segs, gapSeconds);
      const daySet = new Set();
      let appTotal = 0;
      let firstTs = Infinity;
      let lastTs = 0;
      let appLongest = null;
      const appHours = new Array(24).fill(0);

      for (const seg of segs) {
        appTotal += seg.durationSeconds;
        if (seg.startTs < firstTs) firstTs = seg.startTs;
        if (seg.endTs > lastTs) lastTs = seg.endTs;
        for (const dayStr of splitSegmentByLocalDays(seg)) {
          daySet.add(dayStr);
          allDays.add(dayStr);
        }
        addSegmentToHours(seg, appHours);
      }

      for (const sess of sessions) {
        if (!appLongest || sess.activeSeconds > appLongest.activeSeconds) {
          appLongest = sess;
        }
        if (!longestSession || sess.activeSeconds > longestSession.activeSeconds) {
          longestSession = { ...sess, appName: app.effectiveName };
        }
      }

      totalSeconds += appTotal;
      totalSessions += sessions.length;

      gameStats.push({
        app,
        totalSeconds: appTotal,
        sessionCount: sessions.length,
        avgSessionSeconds: sessions.length > 0 ? appTotal / sessions.length : 0,
        longestSession: appLongest,
        activeDays: daySet.size,
        firstTs: firstTs === Infinity ? null : firstTs,
        lastTs: lastTs === 0 ? null : lastTs,
        sessions: sessions.sort((a, b) => b.startTs - a.startTs),
        hours: appHours,
        tags: getAppTags(appId),
      });
    }

    gameStats.sort((a, b) => b.totalSeconds - a.totalSeconds);

    // Aggregate tags
    const tagTotals = new Map();
    for (const g of gameStats) {
      if (g.tags.length === 0) {
        tagTotals.set("未打标签", (tagTotals.get("未打标签") || 0) + g.totalSeconds);
      } else {
        for (const t of g.tags) {
          tagTotals.set(t, (tagTotals.get(t) || 0) + g.totalSeconds);
        }
      }
    }
    const tagStats = Array.from(tagTotals.entries())
      .map(([name, durationSeconds]) => ({ name, durationSeconds }))
      .sort((a, b) => b.durationSeconds - a.durationSeconds);

    state.computed = {
      totalSeconds,
      gameCount: gameStats.length,
      totalSessions,
      activeDays: allDays.size,
      longestStreak: computeLongestStreak(allDays),
      longestSession,
      gameStats,
      tagStats,
    };
  }

  function getFilteredGames() {
    if (!state.computed) return [];
    let list = state.computed.gameStats;
    if (state.selectedTag !== null) {
      if (state.selectedTag === "未打标签") {
        list = list.filter((g) => g.tags.length === 0);
      } else {
        list = list.filter((g) => g.tags.includes(state.selectedTag));
      }
    }
    if (state.selectedAppId !== null) {
      list = list.filter((g) => g.app.id === state.selectedAppId);
    }
    return list;
  }

  // ==================== Rendering ====================

  function renderAll() {
    const bounds = getRangeBounds();
    $("range-badge").textContent = bounds.label;

    const poolIds = getGameAppIds(state.config);
    $("pool-summary").textContent = `当前游戏池包含 ${poolIds.length} 款应用 · 会话合并阈值 ${state.config.mergeGapMinutes} 分钟`;

    const c = state.computed;
    const hasData = c && c.totalSeconds > 0 && c.gameStats.length > 0;

    if (!hasData) {
      $("dashboard").classList.add("hidden");
      $("empty-state").classList.remove("hidden");
      $("filter-banner").classList.add("hidden");
      if (poolIds.length === 0) {
        $("empty-title").textContent = "尚未配置游戏池";
        $("empty-desc").textContent = "点击「游戏池与设置」，勾选你的游戏分类或手动添加游戏应用即可开始统计。";
      } else {
        $("empty-title").textContent = "当前时间范围内暂无游戏记录";
        $("empty-desc").textContent = "可以尝试切换为「全部历史」，或在「游戏池与设置」中检查所选分类和应用。";
      }
      return;
    }

    $("empty-state").classList.add("hidden");
    $("dashboard").classList.remove("hidden");

    // Active filter banner
    const banner = $("filter-banner");
    if (state.selectedAppId !== null) {
      const target = c.gameStats.find((g) => g.app.id === state.selectedAppId);
      if (target) {
        $("filter-banner-text").textContent = `当前筛选游戏：${target.app.effectiveName}`;
        banner.classList.remove("hidden");
      } else {
        state.selectedAppId = null;
        banner.classList.add("hidden");
      }
    } else if (state.selectedTag !== null) {
      $("filter-banner-text").textContent = `当前筛选标签：${state.selectedTag}`;
      banner.classList.remove("hidden");
    } else {
      banner.classList.add("hidden");
    }

    // KPI Cards
    const pcRatio =
      state.totalPcSeconds > 0
        ? Math.min(100, (c.totalSeconds / state.totalPcSeconds) * 100).toFixed(1)
        : "0.0";
    const equivDays = (c.totalSeconds / 86400).toFixed(1);
    $("kpi-total-time").textContent = formatDuration(c.totalSeconds);
    $("kpi-total-sub").textContent = `占同期总时长 ${pcRatio}% · 折合 ${equivDays} 天`;

    $("kpi-game-count").textContent = `${c.gameCount} 款`;
    $("kpi-session-sub").textContent = `共 ${c.totalSessions} 次游玩会话`;

    $("kpi-streak").textContent = `${c.longestStreak} 天`;
    $("kpi-active-days-sub").textContent = `累计活跃 ${c.activeDays} 天`;

    if (c.longestSession) {
      $("kpi-longest-session").textContent = formatDuration(c.longestSession.activeSeconds);
      $("kpi-longest-sub").textContent = `${c.longestSession.appName} · ${formatDate(c.longestSession.startTs)}`;
    } else {
      $("kpi-longest-session").textContent = "0 秒";
      $("kpi-longest-sub").textContent = "暂无记录";
    }

    // Sync toggle buttons
    document.querySelectorAll("#pie-mode-toggle .seg-btn").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.mode === state.pieMode);
    });

    renderLeaderboard();
    renderCharts();
  }

  function renderLeaderboard() {
    const filtered = getFilteredGames();
    const container = $("leaderboard");
    const denom = state.computed ? state.computed.totalSeconds : 0;
    $("rank-count").textContent = `${filtered.length} 款`;

    if (filtered.length === 0) {
      container.innerHTML = `<div class="page-subtitle" style="text-align:center;padding:30px 0;">筛选条件下没有匹配的游戏</div>`;
      return;
    }

    container.innerHTML = filtered
      .map((g, idx) => {
        const pct = denom > 0 ? ((g.totalSeconds / denom) * 100).toFixed(1) : "0.0";
        const barPct = denom > 0 ? Math.max(2, (g.totalSeconds / filtered[0].totalSeconds) * 100) : 0;
        const color = sanitizeHexColor(PALETTE[idx % PALETTE.length]);
        const isSelected = state.selectedAppId === g.app.id;
        const chips = g.tags
          .slice(0, 2)
          .map((t) => `<span class="tag-chip">${escapeHtml(t)}</span>`)
          .join("");
        const lastStr = g.lastTs ? formatDate(g.lastTs) : "-";
        return `
          <div class="rank-item${isSelected ? " selected" : ""}" data-app-id="${g.app.id}">
            <div class="rank-num${idx < 3 ? " top" : ""}">${idx + 1}</div>
            ${renderIconHtml(g.app, false)}
            <div class="rank-body">
              <div class="rank-top">
                <div class="rank-name-wrap">
                  <span class="rank-name" title="${escapeHtml(g.app.effectiveName)}">${escapeHtml(g.app.effectiveName)}</span>
                  ${chips}
                </div>
                <span class="rank-dur">${escapeHtml(formatDurationCompact(g.totalSeconds))}</span>
              </div>
              <div class="bar-track">
                <div class="bar-fill" style="width:${barPct.toFixed(1)}%;background:${color};"></div>
              </div>
              <div class="rank-meta">
                <span>${pct}% · ${g.sessionCount} 次游玩</span>
                <span>最近：${lastStr}</span>
              </div>
            </div>
          </div>
        `;
      })
      .join("");

    container.querySelectorAll(".rank-item").forEach((el) => {
      el.addEventListener("click", () => {
        const appId = Number(el.dataset.appId);
        openDrawer(appId);
      });
    });
  }

  function renderCharts() {
    if (!window.echarts || !state.computed) return;
    const isDark = state.theme === "dark";
    const textMain = isDark ? "#f1f5f9" : "#0f172a";
    const textSub = isDark ? "#94a3b8" : "#64748b";
    const borderColor = isDark ? "#0f172a" : "#ffffff";
    const tooltipBg = isDark ? "#1e293b" : "#ffffff";
    const tooltipBorder = isDark ? "#334155" : "#e2e8f0";
    const splitLine = isDark ? "#1e293b" : "#e2e8f0";

    // Pie Chart
    if (!pieChart) {
      pieChart = window.echarts.init($("pie-chart"));
    }
    const c = state.computed;
    let pieData = [];
    if (state.pieMode === "game") {
      const top = c.gameStats.slice(0, 12);
      const rest = c.gameStats.slice(12);
      pieData = top.map((g, idx) => ({
        name: g.app.effectiveName,
        value: g.totalSeconds,
        appId: g.app.id,
        itemStyle: { color: PALETTE[idx % PALETTE.length] },
        selected: state.selectedAppId === g.app.id,
      }));
      const restSum = rest.reduce((acc, g) => acc + g.totalSeconds, 0);
      if (restSum > 0) {
        pieData.push({
          name: `其他 ${rest.length} 款`,
          value: restSum,
          itemStyle: { color: isDark ? "#475569" : "#cbd5e1" },
        });
      }
    } else {
      pieData = c.tagStats.map((t, idx) => ({
        name: t.name,
        value: t.durationSeconds,
        tagName: t.name,
        itemStyle: { color: PALETTE[idx % PALETTE.length] },
        selected: state.selectedTag === t.name,
      }));
    }

    pieChart.setOption(
      {
        backgroundColor: "transparent",
        tooltip: {
          trigger: "item",
          backgroundColor: tooltipBg,
          borderColor: tooltipBorder,
          textStyle: { color: textMain, fontSize: 12 },
          formatter: (p) => {
            return `<div style="font-weight:600;margin-bottom:3px;">${escapeHtml(p.name)}</div>
                    <div>${escapeHtml(formatDuration(p.value))}（${p.percent}%）</div>`;
          },
        },
        title: {
          text: state.pieMode === "game" ? `${c.gameCount} 款` : `${c.tagStats.length} 类`,
          subtext: state.pieMode === "game" ? "游玩游戏" : "标签分布",
          left: "center",
          top: "38%",
          itemGap: 4,
          textStyle: { color: textMain, fontSize: 18, fontWeight: 700 },
          subtextStyle: { color: textSub, fontSize: 11 },
        },
        legend: {
          bottom: 0,
          type: "scroll",
          textStyle: { color: textSub, fontSize: 11 },
          pageTextStyle: { color: textSub },
        },
        series: [
          {
            type: "pie",
            radius: ["50%", "74%"],
            center: ["50%", "43%"],
            selectedMode: "single",
            selectedOffset: 7,
            itemStyle: { borderRadius: 5, borderColor, borderWidth: 2 },
            label: { show: false },
            data: pieData,
          },
        ],
      },
      true
    );

    pieChart.off("click");
    pieChart.on("click", (params) => {
      const d = params.data || {};
      if (state.pieMode === "game" && typeof d.appId === "number") {
        state.selectedTag = null;
        state.selectedAppId = state.selectedAppId === d.appId ? null : d.appId;
        renderAll();
      } else if (state.pieMode === "tag" && typeof d.tagName === "string") {
        state.selectedAppId = null;
        state.selectedTag = state.selectedTag === d.tagName ? null : d.tagName;
        renderAll();
      }
    });

    // 24-Hour Bar Chart
    if (!hourChart) {
      hourChart = window.echarts.init($("hour-chart"));
    }
    const filteredGames = getFilteredGames();
    const hours = new Array(24).fill(0);
    for (const g of filteredGames) {
      for (let h = 0; h < 24; h++) hours[h] += g.hours[h];
    }
    const hourMinutes = hours.map((sec) => Math.round((sec / 60) * 10) / 10);
    let peakHour = 0;
    for (let h = 1; h < 24; h++) {
      if (hours[h] > hours[peakHour]) peakHour = h;
    }
    const totalHourSec = hours.reduce((a, b) => a + b, 0);
    let persona = "暂无作息特征";
    if (totalHourSec > 0) {
      const hh = String(peakHour).padStart(2, "0");
      if (peakHour >= 5 && peakHour < 12) persona = `峰值 ${hh}:00 · 早起鸟玩家`;
      else if (peakHour >= 12 && peakHour < 18) persona = `峰值 ${hh}:00 · 午后战士`;
      else if (peakHour >= 18 && peakHour < 23) persona = `峰值 ${hh}:00 · 晚间黄金档`;
      else persona = `峰值 ${hh}:00 · 深夜夜猫子`;
    }
    $("chronotype-badge").textContent = persona;
    $("hour-hint").textContent =
      state.selectedAppId !== null || state.selectedTag !== null
        ? "已按当前筛选条件展示 00:00–23:59 各时段的实际游戏时长"
        : "统计全部游戏在 00:00–23:59 各时段的实际游戏时长";

    hourChart.setOption(
      {
        backgroundColor: "transparent",
        grid: { left: 46, right: 16, top: 18, bottom: 28 },
        tooltip: {
          trigger: "axis",
          axisPointer: { type: "shadow" },
          backgroundColor: tooltipBg,
          borderColor: tooltipBorder,
          textStyle: { color: textMain, fontSize: 12 },
          formatter: (params) => {
            const p = params[0];
            const sec = hours[p.dataIndex] || 0;
            const hh = String(p.dataIndex).padStart(2, "0");
            return `<strong>${hh}:00 – ${hh}:59</strong><br/>${escapeHtml(formatDuration(sec))}`;
          },
        },
        xAxis: {
          type: "category",
          data: Array.from({ length: 24 }, (_, h) => `${String(h).padStart(2, "0")}`),
          axisLine: { lineStyle: { color: splitLine } },
          axisLabel: { color: textSub, fontSize: 11 },
        },
        yAxis: {
          type: "value",
          name: "分钟",
          nameTextStyle: { color: textSub, fontSize: 10 },
          splitLine: { lineStyle: { color: splitLine, type: "dashed" } },
          axisLabel: { color: textSub, fontSize: 11 },
        },
        series: [
          {
            type: "bar",
            data: hourMinutes.map((val, idx) => ({
              value: val,
              itemStyle: {
                color:
                  idx === peakHour && totalHourSec > 0
                    ? "#6366f1"
                    : isDark
                      ? "rgba(129, 140, 248, 0.45)"
                      : "rgba(99, 102, 241, 0.45)",
                borderRadius: [5, 5, 0, 0],
              },
            })),
            barMaxWidth: 26,
          },
        ],
      },
      true
    );
  }

  // ==================== Drawer ====================

  function openDrawer(appId) {
    if (!state.computed) return;
    const g = state.computed.gameStats.find((item) => item.app.id === appId);
    if (!g) return;
    state.drawerAppId = appId;

    $("drawer-icon").outerHTML = renderIconHtml(g.app, true).replace('class="app-icon app-icon-lg"', 'id="drawer-icon" class="app-icon app-icon-lg"');
    $("drawer-name").textContent = g.app.effectiveName;
    $("drawer-cat-badge").textContent = g.app.categoryName;
    $("drawer-exe").textContent = g.app.exeName;

    renderDrawerTags(appId);

    const statsHtml = [
      ["总时长", formatDuration(g.totalSeconds)],
      ["游玩天数", `${g.activeDays} 天`],
      ["游玩次数", `${g.sessionCount} 次`],
      ["单次平均", formatDuration(g.avgSessionSeconds)],
      ["单次最长", g.longestSession ? formatDuration(g.longestSession.activeSeconds) : "0 秒"],
      ["首次 / 最近", g.firstTs && g.lastTs ? `${formatDate(g.firstTs).slice(5)} ~ ${formatDate(g.lastTs).slice(5)}` : "-"],
    ]
      .map(
        ([label, val]) => `
        <div class="mini-stat">
          <div class="mini-stat-label">${escapeHtml(label)}</div>
          <div class="mini-stat-value">${escapeHtml(val)}</div>
        </div>`
      )
      .join("");
    $("drawer-stats").innerHTML = statsHtml;

    const rowsHtml = g.sessions
      .slice(0, 30)
      .map(
        (s) => `
        <tr>
          <td>${formatDate(s.startTs)}</td>
          <td>${formatClock(s.startTs)} – ${formatClock(s.endTs)}</td>
          <td><strong>${escapeHtml(formatDurationCompact(s.activeSeconds))}</strong></td>
          <td>${s.fragmentCount}</td>
        </tr>`
      )
      .join("");
    $("drawer-sessions").innerHTML = rowsHtml || `<tr><td colspan="4" style="text-align:center;color:var(--text-muted);">暂无会话</td></tr>`;

    $("drawer-backdrop").classList.remove("hidden");
    $("game-drawer").classList.remove("hidden");
  }

  function renderDrawerTags(appId) {
    const active = new Set(getAppTags(appId));
    const allTags = Array.from(new Set([...state.config.tags, ...active]));
    $("drawer-tags").innerHTML = allTags
      .map(
        (tag) => `
        <button type="button" class="tag-toggle${active.has(tag) ? " active" : ""}" data-tag="${escapeHtml(tag)}">
          ${active.has(tag) ? "✓ " : ""}${escapeHtml(tag)}
        </button>`
      )
      .join("");

    $("drawer-tags").querySelectorAll(".tag-toggle").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const tag = btn.dataset.tag;
        await toggleAppTag(appId, tag);
      });
    });
  }

  async function toggleAppTag(appId, tag) {
    const key = String(appId);
    const cur = new Set(getAppTags(appId));
    if (cur.has(tag)) cur.delete(tag);
    else cur.add(tag);
    if (cur.size > 0) state.config.appTags[key] = Array.from(cur);
    else delete state.config.appTags[key];
    try {
      await TT.storage.set(state.config);
      computeAnalytics();
      renderDrawerTags(appId);
      renderAll();
    } catch (e) {
      showToast(`保存标签失败：${e.message || e}`);
    }
  }

  function closeDrawer() {
    state.drawerAppId = null;
    $("drawer-backdrop").classList.add("hidden");
    $("game-drawer").classList.add("hidden");
  }

  // ==================== Settings Modal ====================

  function openSettingsModal() {
    state.draftConfig = {
      selectedCategoryIds: state.config.selectedCategoryIds.slice(),
      includedAppIds: state.config.includedAppIds.slice(),
      excludedAppIds: state.config.excludedAppIds.slice(),
      mergeGapMinutes: state.config.mergeGapMinutes,
      tags: state.config.tags.slice(),
      appTags: JSON.parse(JSON.stringify(state.config.appTags)),
    };
    state.activeModalTab = "pool";
    $("app-search").value = "";
    renderSettingsModal();
    $("modal-backdrop").classList.remove("hidden");
    $("settings-modal").classList.remove("hidden");
  }

  function closeSettingsModal() {
    state.draftConfig = null;
    $("modal-backdrop").classList.add("hidden");
    $("settings-modal").classList.add("hidden");
  }

  function renderSettingsModal() {
    const d = state.draftConfig;
    if (!d) return;

    document.querySelectorAll(".modal-tabs .tab-btn").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.tab === state.activeModalTab);
    });
    $("tab-pool").classList.toggle("hidden", state.activeModalTab !== "pool");
    $("tab-rules").classList.toggle("hidden", state.activeModalTab !== "rules");

    // Category checkboxes
    const catSet = new Set(d.selectedCategoryIds);
    $("category-checks").innerHTML = state.categories
      .map(
        (cat) => `
        <label class="cat-check${catSet.has(cat.id) ? " checked" : ""}">
          <input type="checkbox" data-cat-id="${cat.id}" ${catSet.has(cat.id) ? "checked" : ""} />
          <span class="cat-dot" style="background:${sanitizeHexColor(cat.color)};"></span>
          <span>${escapeHtml(cat.name)}</span>
          <span class="cat-count">${cat.appCount}</span>
        </label>`
      )
      .join("");

    $("category-checks").querySelectorAll("input[type='checkbox']").forEach((cb) => {
      cb.addEventListener("change", () => {
        const id = Number(cb.dataset.catId);
        if (cb.checked) {
          if (!d.selectedCategoryIds.includes(id)) d.selectedCategoryIds.push(id);
        } else {
          d.selectedCategoryIds = d.selectedCategoryIds.filter((x) => x !== id);
        }
        renderSettingsModal();
      });
    });

    // App pool list
    renderAppPoolList();

    // Gap threshold
    $("merge-gap-range").value = String(d.mergeGapMinutes);
    $("merge-gap-number").value = String(d.mergeGapMinutes);

    // Tag library
    $("tag-library-list").innerHTML = d.tags
      .map(
        (tag) => `
        <span class="tag-lib-chip">
          <span>${escapeHtml(tag)}</span>
          <button type="button" class="tag-remove" data-tag="${escapeHtml(tag)}" title="移除标签">✕</button>
        </span>`
      )
      .join("");

    $("tag-library-list").querySelectorAll(".tag-remove").forEach((btn) => {
      btn.addEventListener("click", () => {
        const tag = btn.dataset.tag;
        d.tags = d.tags.filter((t) => t !== tag);
        renderSettingsModal();
      });
    });
  }

  function renderAppPoolList() {
    const d = state.draftConfig;
    if (!d) return;
    const kw = ($("app-search").value || "").trim().toLowerCase();
    const catSet = new Set(d.selectedCategoryIds);
    const incSet = new Set(d.includedAppIds);
    const excSet = new Set(d.excludedAppIds);

    const visibleApps = state.apps
      .filter((a) => !a.isIgnored)
      .filter((a) => {
        if (!kw) return true;
        return (
          a.effectiveName.toLowerCase().includes(kw) ||
          a.exeName.toLowerCase().includes(kw) ||
          a.categoryName.toLowerCase().includes(kw)
        );
      })
      .slice(0, 120);

    $("app-pool-list").innerHTML =
      visibleApps
        .map((a) => {
          const inCat = catSet.has(a.categoryId);
          const isInc = incSet.has(a.id);
          const isExc = excSet.has(a.id);
          let pillClass = "status-none";
          let pillText = "未计入";
          let actionHtml = `<button type="button" class="btn btn-secondary btn-sm" data-act="include" data-id="${a.id}">加入</button>`;

          if (isExc) {
            pillClass = "status-exclude";
            pillText = "已排除";
            actionHtml = `<button type="button" class="btn btn-secondary btn-sm" data-act="clear" data-id="${a.id}">恢复</button>`;
          } else if (isInc && !inCat) {
            pillClass = "status-include";
            pillText = "手动加入";
            actionHtml = `<button type="button" class="btn btn-secondary btn-sm" data-act="clear" data-id="${a.id}">移除</button>`;
          } else if (inCat) {
            pillClass = "status-cat";
            pillText = "来自所选分类";
            actionHtml = `<button type="button" class="btn btn-secondary btn-sm" data-act="exclude" data-id="${a.id}">排除</button>`;
          }

          return `
            <div class="pool-row">
              ${renderIconHtml(a, false)}
              <div class="pool-row-info">
                <div class="pool-row-name">${escapeHtml(a.effectiveName)}</div>
                <div class="pool-row-sub">${escapeHtml(a.categoryName)} · 历史总计 ${escapeHtml(formatDurationCompact(a.totalSeconds))}</div>
              </div>
              <span class="status-pill ${pillClass}">${pillText}</span>
              <div class="pool-actions">${actionHtml}</div>
            </div>`;
        })
        .join("") || `<div class="page-subtitle" style="text-align:center;padding:18px 0;">未找到匹配应用</div>`;

    $("app-pool-list").querySelectorAll("button[data-act]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const id = Number(btn.dataset.id);
        const act = btn.dataset.act;
        if (act === "include") {
          d.excludedAppIds = d.excludedAppIds.filter((x) => x !== id);
          if (!d.includedAppIds.includes(id)) d.includedAppIds.push(id);
        } else if (act === "exclude") {
          d.includedAppIds = d.includedAppIds.filter((x) => x !== id);
          if (!d.excludedAppIds.includes(id)) d.excludedAppIds.push(id);
        } else {
          d.includedAppIds = d.includedAppIds.filter((x) => x !== id);
          d.excludedAppIds = d.excludedAppIds.filter((x) => x !== id);
        }
        renderAppPoolList();
      });
    });
  }

  // ==================== Data Loading ====================

  let loadSeq = 0;

  async function loadData(isInit) {
    const seq = ++loadSeq;
    try {
      const [categories, apps] = await Promise.all([
        TT.getCategories(),
        TT.getApps(true),
      ]);
      if (seq !== loadSeq) return;
      state.categories = categories;
      state.apps = apps;

      if (isInit) {
        const saved = await TT.storage.get();
        if (seq !== loadSeq) return;
        state.config = normalizeConfig(saved);
        if (!saved) {
          await TT.storage.set(state.config);
          if (seq !== loadSeq) return;
        }
      }

      const bounds = getRangeBounds();
      const gameAppIds = getGameAppIds(state.config);

      const [homeStats, segments] = await Promise.all([
        TT.getStats(bounds.statsStart, bounds.statsEnd),
        gameAppIds.length > 0
          ? TT.querySegments({
              startTs: bounds.startTs,
              endTs: bounds.endTs,
              appIds: gameAppIds,
            })
          : Promise.resolve([]),
      ]);
      if (seq !== loadSeq) return;

      state.totalPcSeconds = homeStats?.totalSeconds || 0;
      state.allSegments = segments || [];
      computeAnalytics();
      renderAll();

      if (state.drawerAppId !== null) {
        const stillExists = state.computed?.gameStats.some((g) => g.app.id === state.drawerAppId);
        if (stillExists) openDrawer(state.drawerAppId);
        else closeDrawer();
      }
    } catch (e) {
      showToast(`加载数据失败：${e.message || e}`);
      $("pool-summary").textContent = `加载失败：${e.message || e}`;
    }
  }

  // ==================== Event Binding ====================

  function bindEvents() {
    document.querySelectorAll("#range-pills .seg-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        state.rangeMode = btn.dataset.range;
        document.querySelectorAll("#range-pills .seg-btn").forEach((b) => {
          b.classList.toggle("active", b === btn);
        });
        $("custom-dates").classList.toggle("hidden", state.rangeMode !== "custom");
        void loadData(false);
      });
    });

    $("custom-start").addEventListener("change", (e) => {
      state.customStart = e.target.value;
      if (state.rangeMode === "custom") void loadData(false);
    });
    $("custom-end").addEventListener("change", (e) => {
      state.customEnd = e.target.value;
      if (state.rangeMode === "custom") void loadData(false);
    });

    $("btn-refresh").addEventListener("click", () => {
      void loadData(false);
      showToast("已刷新统计数据");
    });
    $("btn-settings").addEventListener("click", openSettingsModal);
    $("btn-empty-settings").addEventListener("click", openSettingsModal);

    $("btn-clear-filter").addEventListener("click", () => {
      state.selectedAppId = null;
      state.selectedTag = null;
      renderAll();
    });

    document.querySelectorAll("#pie-mode-toggle .seg-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        state.pieMode = btn.dataset.mode;
        state.selectedAppId = null;
        state.selectedTag = null;
        renderAll();
      });
    });

    // Drawer
    $("btn-close-drawer").addEventListener("click", closeDrawer);
    $("drawer-backdrop").addEventListener("click", closeDrawer);
    $("btn-drawer-add-tag").addEventListener("click", async () => {
      if (state.drawerAppId === null) return;
      const val = ($("drawer-new-tag").value || "").trim();
      if (!val) return;
      if (!state.config.tags.includes(val)) state.config.tags.push(val);
      $("drawer-new-tag").value = "";
      await toggleAppTag(state.drawerAppId, val);
    });
    $("drawer-new-tag").addEventListener("keydown", (e) => {
      if (e.key === "Enter") $("btn-drawer-add-tag").click();
    });

    // Modal
    $("btn-close-modal").addEventListener("click", closeSettingsModal);
    $("btn-cancel-modal").addEventListener("click", closeSettingsModal);
    $("modal-backdrop").addEventListener("click", closeSettingsModal);
    document.querySelectorAll(".modal-tabs .tab-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        state.activeModalTab = btn.dataset.tab;
        renderSettingsModal();
      });
    });
    $("app-search").addEventListener("input", renderAppPoolList);

    const syncGap = (val) => {
      if (!state.draftConfig) return;
      const n = Math.max(0, Math.min(60, Math.round(Number(val) || 0)));
      state.draftConfig.mergeGapMinutes = n;
      $("merge-gap-range").value = String(n);
      $("merge-gap-number").value = String(n);
    };
    $("merge-gap-range").addEventListener("input", (e) => syncGap(e.target.value));
    $("merge-gap-number").addEventListener("change", (e) => syncGap(e.target.value));

    $("btn-add-tag").addEventListener("click", () => {
      if (!state.draftConfig) return;
      const val = ($("new-tag-input").value || "").trim();
      if (!val) return;
      if (!state.draftConfig.tags.includes(val)) {
        state.draftConfig.tags.push(val);
      }
      $("new-tag-input").value = "";
      renderSettingsModal();
    });
    $("new-tag-input").addEventListener("keydown", (e) => {
      if (e.key === "Enter") $("btn-add-tag").click();
    });

    $("btn-save-modal").addEventListener("click", async () => {
      if (!state.draftConfig) return;
      state.config = state.draftConfig;
      try {
        await TT.storage.set(state.config);
        closeSettingsModal();
        state.selectedAppId = null;
        state.selectedTag = null;
        await loadData(false);
        showToast("已保存游戏池与设置");
      } catch (e) {
        showToast(`保存失败：${e.message || e}`);
      }
    });

    // Resize
    const resizeAll = () => {
      if (pieChart) pieChart.resize();
      if (hourChart) hourChart.resize();
    };
    window.addEventListener("resize", resizeAll);
    if (window.ResizeObserver) {
      const ro = new ResizeObserver(resizeAll);
      ro.observe(document.body);
    }
  }

  async function init() {
    const today = toDateStr(new Date());
    state.customStart = today;
    state.customEnd = today;
    $("custom-start").value = today;
    $("custom-end").value = today;

    bindEvents();

    const theme = await TT.getTheme();
    applyTheme(theme);
    TT.onThemeChange(applyTheme);

    await loadData(true);
  }

  void init();
})();
