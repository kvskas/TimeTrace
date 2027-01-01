package com.timetrace.companion.ui

import android.app.Application
import android.content.Intent
import android.content.pm.PackageManager
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.timetrace.companion.TimeTraceApp
import com.timetrace.companion.data.db.AppEntity
import com.timetrace.companion.data.db.CategoryEntity
import com.timetrace.companion.data.db.MediaPlayEntity
import com.timetrace.companion.data.prefs.AppPrefsState
import com.timetrace.companion.media.MusicWhitelistDefaults
import com.timetrace.companion.media.NowPlayingState
import com.timetrace.companion.media.TimeTraceNotificationListenerService
import com.timetrace.companion.sync.DiscoveredPc
import com.timetrace.companion.sync.PairingUriParser
import com.timetrace.companion.system.KeepAliveForegroundService
import com.timetrace.companion.system.MiuiHealthChecker
import com.timetrace.companion.system.MiuiHealthSnapshot
import com.timetrace.companion.usage.UsageAndSyncWorker
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.OutputStream
import java.util.Calendar
import kotlin.math.max
import kotlin.math.min

data class DayOption(
    val index: Int, // 0 = today, 6 = 6 days ago
    val label: String,
    val shortDate: String,
    val startTs: Long,
    val endTs: Long
)

data class AppUsageStatItem(
    val packageName: String,
    val displayName: String,
    val iconBase64: String?,
    val categoryName: String,
    val categoryColor: String,
    val durationSeconds: Long,
    val fraction: Float
)

data class CategoryUsageStatItem(
    val name: String,
    val color: String,
    val appCount: Int,
    val durationSeconds: Long,
    val fraction: Float
)

data class DayOverviewState(
    val selectedDay: DayOption,
    val totalSeconds: Long,
    val items: List<AppUsageStatItem>,
    val byCategory: List<CategoryUsageStatItem>
)

data class InstalledAppItem(
    val packageName: String,
    val label: String,
    val iconBase64: String?,
    val isPreset: Boolean,
    val isInstalled: Boolean,
    val enabled: Boolean
)

@OptIn(ExperimentalCoroutinesApi::class)
class MainViewModel(application: Application) : AndroidViewModel(application) {
    private val app = application as TimeTraceApp
    private val db = app.database
    val prefs: StateFlow<AppPrefsState> = app.preferences.state
    val coverStore = app.coverStore

    private val _selectedDayIndex = MutableStateFlow(0)
    val selectedDayIndex: StateFlow<Int> = _selectedDayIndex.asStateFlow()

    private val _dayOptions = MutableStateFlow(buildLast7Days())
    val dayOptions: StateFlow<List<DayOption>> = _dayOptions.asStateFlow()

    private val _health = MutableStateFlow(
        MiuiHealthChecker.check(app, app.preferences.current.miuiAutostartConfirmed)
    )
    val health: StateFlow<MiuiHealthSnapshot> = _health.asStateFlow()

    val nowPlaying: StateFlow<NowPlayingState?> = TimeTraceNotificationListenerService.nowPlaying

    private val _isSyncing = MutableStateFlow(false)
    val isSyncing: StateFlow<Boolean> = _isSyncing.asStateFlow()

    private val _isDiscovering = MutableStateFlow(false)
    val isDiscovering: StateFlow<Boolean> = _isDiscovering.asStateFlow()

    private val _discoveredPcs = MutableStateFlow<List<DiscoveredPc>>(emptyList())
    val discoveredPcs: StateFlow<List<DiscoveredPc>> = _discoveredPcs.asStateFlow()

    private val _statusBanner = MutableStateFlow<String?>(null)
    val statusBanner: StateFlow<String?> = _statusBanner.asStateFlow()

    private val _whitelistApps = MutableStateFlow<List<InstalledAppItem>>(emptyList())
    val whitelistApps: StateFlow<List<InstalledAppItem>> = _whitelistApps.asStateFlow()

    private val _allInstalledAppsLoaded = MutableStateFlow(false)
    val allInstalledAppsLoaded: StateFlow<Boolean> = _allInstalledAppsLoaded.asStateFlow()

    val appsMap: StateFlow<Map<String, AppEntity>> = db.appDao().observeAll()
        .map { apps -> apps.associateBy { it.packageName } }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5000), emptyMap())

    val pendingCount: StateFlow<Int> = combine(
        db.usageSegmentDao().countUnsynced(),
        db.mediaPlayDao().countUnsynced()
    ) { u, m -> u + m }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5000), 0)

    val categories: StateFlow<List<CategoryEntity>> = db.categoryDao().observeAll()
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5000), emptyList())

    val recentPlays: StateFlow<List<MediaPlayEntity>> = db.mediaPlayDao().observeRecent(200)
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5000), emptyList())

    val dayOverview: StateFlow<DayOverviewState> = combine(
        _dayOptions,
        _selectedDayIndex
    ) { options, idx ->
        options.getOrElse(idx) { options.first() }
    }.flatMapLatest { day ->
        combine(
            db.usageSegmentDao().observeOverlapping(day.startTs, day.endTs),
            db.appDao().observeAll(),
            db.categoryDao().observeAll()
        ) { segments, apps, cats ->
            val appByPkg = apps.associateBy { it.packageName }
            val catColorByName = cats.associate { it.name to it.color }
            val totals = LinkedHashMap<String, Long>()
            for (seg in segments) {
                val clippedStart = max(seg.startTs, day.startTs)
                val clippedEnd = min(seg.endTs, day.endTs)
                val dur = clippedEnd - clippedStart
                if (dur > 0L) {
                    totals[seg.packageName] = (totals[seg.packageName] ?: 0L) + dur
                }
            }
            val totalSeconds = totals.values.sum()
            val catTotals = LinkedHashMap<String, Pair<Long, Int>>()
            val sorted = totals.entries
                .sortedByDescending { it.value }
                .map { (pkg, dur) ->
                    val appEntity = appByPkg[pkg]
                    val catName = appEntity?.categoryName?.takeIf { it.isNotBlank() } ?: "未分类"
                    val catColor = catColorByName[catName] ?: "#94A3B8"
                    val prev = catTotals[catName] ?: (0L to 0)
                    catTotals[catName] = (prev.first + dur) to (prev.second + 1)
                    AppUsageStatItem(
                        packageName = pkg,
                        displayName = appEntity?.displayName?.ifBlank { pkg } ?: pkg,
                        iconBase64 = appEntity?.iconBase64,
                        categoryName = catName,
                        categoryColor = catColor,
                        durationSeconds = dur,
                        fraction = if (totalSeconds > 0L) dur.toFloat() / totalSeconds.toFloat() else 0f
                    )
                }
            val byCategory = catTotals.entries
                .sortedByDescending { it.value.first }
                .map { (name, pair) ->
                    CategoryUsageStatItem(
                        name = name,
                        color = catColorByName[name] ?: "#94A3B8",
                        appCount = pair.second,
                        durationSeconds = pair.first,
                        fraction = if (totalSeconds > 0L) pair.first.toFloat() / totalSeconds.toFloat() else 0f
                    )
                }
            DayOverviewState(
                selectedDay = day,
                totalSeconds = totalSeconds,
                items = sorted,
                byCategory = byCategory
            )
        }
    }.stateIn(
        viewModelScope,
        SharingStarted.WhileSubscribed(5000),
        DayOverviewState(
            selectedDay = buildLast7Days().first(),
            totalSeconds = 0L,
            items = emptyList(),
            byCategory = emptyList()
        )
    )

    private var lastAutoSyncAttemptMs = 0L

    init {
        refreshWhitelistApps(includeAllInstalled = false)
    }

    fun onAppResumed() {
        _dayOptions.value = buildLast7Days()
        refreshHealth()
        if (app.preferences.current.foregroundKeepAliveEnabled) {
            val hasNotifPerm = android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.TIRAMISU ||
                androidx.core.content.ContextCompat.checkSelfPermission(
                    app,
                    android.Manifest.permission.POST_NOTIFICATIONS
                ) == PackageManager.PERMISSION_GRANTED
            if (hasNotifPerm) {
                com.timetrace.companion.system.KeepAliveForegroundService.start(app)
            }
        }
        viewModelScope.launch {
            runCatching { app.usageCollector.collectNow() }
            val p = app.preferences.current
            val nowMs = System.currentTimeMillis()
            if (p.isPaired &&
                UsageAndSyncWorker.isWifiConnected(app) &&
                nowMs - lastAutoSyncAttemptMs > 60_000L
            ) {
                lastAutoSyncAttemptMs = nowMs
                val outcome = app.syncManager.syncIncremental(auto = true)
                if (outcome.ok && (outcome.insertedUsage > 0 || outcome.insertedMedia > 0)) {
                    _statusBanner.value = outcome.message
                }
            }
        }
    }

    fun refreshHealth() {
        _health.value = MiuiHealthChecker.check(app, app.preferences.current.miuiAutostartConfirmed)
    }

    fun selectDay(index: Int) {
        _selectedDayIndex.value = index.coerceIn(0, 6)
    }

    fun clearBanner() {
        _statusBanner.value = null
    }

    fun setBanner(msg: String) {
        _statusBanner.value = msg
    }

    fun triggerManualSync() {
        if (_isSyncing.value) return
        viewModelScope.launch {
            _isSyncing.value = true
            try {
                val res = app.syncManager.syncIncremental(auto = false)
                _statusBanner.value = res.message
            } finally {
                _isSyncing.value = false
            }
        }
    }

    fun discoverPcs() {
        if (_isDiscovering.value) return
        viewModelScope.launch {
            _isDiscovering.value = true
            try {
                val list = app.lanDiscoveryClient.discover()
                _discoveredPcs.value = list
                _statusBanner.value = if (list.isEmpty()) {
                    "未在局域网发现 PC，请确认电脑端已开启局域网同步且在同一 Wi-Fi"
                } else {
                    "发现 ${list.size} 台局域网 PC"
                }
            } finally {
                _isDiscovering.value = false
            }
        }
    }

    fun handleScannedPairingUri(raw: String) {
        val parsed = PairingUriParser.parse(raw)
        if (parsed == null) {
            _statusBanner.value = "无效的 TimeTrace 配对二维码"
            return
        }
        saveAndTestPairing(parsed.host, parsed.port, parsed.token, parsed.pcName)
    }

    fun saveAndTestPairing(host: String, port: Int, token: String, pcName: String? = null) {
        val rawHost = host.trim()
        val cleanToken = token.trim()
        if (rawHost.isEmpty() || cleanToken.isEmpty() || port !in 1..65535) {
            _statusBanner.value = "请填写有效的 IP、端口和配对密钥"
            return
        }
        val cleanHost = com.timetrace.companion.sync.LanAddressValidator.normalizeAndValidateHost(rawHost)
        if (cleanHost == null) {
            _statusBanner.value = "仅允许局域网私网 IP 或本机回环地址（127.0.0.1 / ::1），已拒绝域名或公网地址"
            return
        }
        viewModelScope.launch {
            _isSyncing.value = true
            try {
                val pingRes = app.syncClient.ping(cleanHost, port, cleanToken)
                if (pingRes.isSuccess) {
                    val info = pingRes.getOrThrow()
                    val resolvedName = info.hostName.ifBlank { pcName ?: cleanHost }
                    app.preferences.savePairing(cleanHost, port, cleanToken, resolvedName)
                    _statusBanner.value = "配对成功：已连接 $resolvedName ($cleanHost:$port)"
                } else {
                    val msg = pingRes.exceptionOrNull()?.message ?: "连接失败"
                    _statusBanner.value = "配对测试失败：$msg"
                }
            } finally {
                _isSyncing.value = false
            }
        }
    }

    fun clearPairing() {
        app.preferences.clearPairing()
        _statusBanner.value = "已解除与 PC 的配对"
    }

    fun exportOfflinePackage(outputStream: OutputStream, onlyUnsynced: Boolean) {
        viewModelScope.launch {
            _isSyncing.value = true
            try {
                val outcome = app.syncManager.exportOfflinePackage(outputStream, onlyUnsynced)
                _statusBanner.value = outcome.message
            } finally {
                _isSyncing.value = false
            }
        }
    }

    fun refreshWhitelistApps(includeAllInstalled: Boolean) {
        viewModelScope.launch {
            val loaded = withContext(Dispatchers.IO) {
                val pm = app.packageManager
                val whitelist = app.preferences.current.musicWhitelist
                val dbApps = app.database.appDao().getAll().associateBy { it.packageName }
                val installedLaunchable = runCatching {
                    val mainIntent = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
                    pm.queryIntentActivities(mainIntent, PackageManager.MATCH_ALL)
                        .mapNotNull { it.activityInfo?.packageName }
                        .toSet()
                }.getOrDefault(emptySet())

                val items = LinkedHashMap<String, InstalledAppItem>()
                for (preset in MusicWhitelistDefaults.PRESET_PLAYERS) {
                    val pkg = preset.packageName
                    val isInstalled = pkg in installedLaunchable
                    items[pkg] = InstalledAppItem(
                        packageName = pkg,
                        label = preset.label,
                        iconBase64 = dbApps[pkg]?.iconBase64,
                        isPreset = true,
                        isInstalled = isInstalled,
                        enabled = pkg in whitelist
                    )
                }

                // Also include any custom whitelisted packages.
                for (pkg in whitelist) {
                    if (pkg !in items) {
                        val label = app.appMetadataHelper.resolveLabelSync(pkg)
                        items[pkg] = InstalledAppItem(
                            packageName = pkg,
                            label = label,
                            iconBase64 = dbApps[pkg]?.iconBase64,
                            isPreset = false,
                            isInstalled = pkg in installedLaunchable,
                            enabled = true
                        )
                    }
                }

                if (includeAllInstalled) {
                    val others = installedLaunchable
                        .filter { it !in items && it != app.packageName }
                        .map { pkg ->
                            InstalledAppItem(
                                packageName = pkg,
                                label = app.appMetadataHelper.resolveLabelSync(pkg),
                                iconBase64 = dbApps[pkg]?.iconBase64,
                                isPreset = false,
                                isInstalled = true,
                                enabled = pkg in whitelist
                            )
                        }
                        .sortedBy { it.label.lowercase() }
                    others.forEach { items[it.packageName] = it }
                }

                items.values.toList()
            }
            _allInstalledAppsLoaded.value = includeAllInstalled
            _whitelistApps.value = loaded
        }
    }

    fun toggleMusicWhitelist(packageName: String, enabled: Boolean) {
        app.preferences.toggleMusicWhitelistPackage(packageName, enabled)
        _whitelistApps.value = _whitelistApps.value.map {
            if (it.packageName == packageName) it.copy(enabled = enabled) else it
        }
    }

    fun setForegroundKeepAliveEnabled(enabled: Boolean) {
        app.preferences.setForegroundKeepAliveEnabled(enabled)
        if (enabled) {
            KeepAliveForegroundService.start(app)
            _statusBanner.value = "已开启防杀后台常驻通知"
        } else {
            KeepAliveForegroundService.stop(app)
            _statusBanner.value = "已关闭防杀后台常驻通知"
        }
    }

    fun setAllowHttpsCoverFetch(enabled: Boolean) {
        app.preferences.setAllowHttpsCoverFetch(enabled)
        _statusBanner.value = if (enabled) {
            "已允许在本地封面缺失时请求播放器自带 https:// 直链"
        } else {
            "已关闭封面直链联网拉取"
        }
    }

    fun setDeviceName(name: String) {
        app.preferences.setDeviceName(name)
        _statusBanner.value = "设备名称已更新"
    }

    fun setMiuiAutostartConfirmed(confirmed: Boolean) {
        app.preferences.setMiuiAutostartConfirmed(confirmed)
        refreshHealth()
    }

    fun cleanupSyncedCacheNow() {
        viewModelScope.launch {
            val res = app.cacheCleanupManager.cleanupSyncedOlderThan30Days()
            _statusBanner.value = if (res.deletedUsageSegments == 0 && res.deletedMediaPlays == 0 && res.deletedCovers == 0) {
                "没有超过 30 天的已同步缓存需要清理"
            } else {
                "已清理：时长 ${res.deletedUsageSegments} 段、听歌 ${res.deletedMediaPlays} 首、孤立封面 ${res.deletedCovers} 张"
            }
        }
    }

    private fun buildLast7Days(): List<DayOption> {
        val base = Calendar.getInstance().apply {
            set(Calendar.HOUR_OF_DAY, 0)
            set(Calendar.MINUTE, 0)
            set(Calendar.SECOND, 0)
            set(Calendar.MILLISECOND, 0)
        }
        return (0..6).map { offset ->
            val startCal = (base.clone() as Calendar).apply {
                add(Calendar.DAY_OF_YEAR, -offset)
            }
            val endCal = (startCal.clone() as Calendar).apply {
                add(Calendar.DAY_OF_YEAR, 1)
            }
            val dayStart = startCal.timeInMillis / 1000L
            val dayEnd = endCal.timeInMillis / 1000L
            val month = startCal.get(Calendar.MONTH) + 1
            val dayOfMonth = startCal.get(Calendar.DAY_OF_MONTH)
            val label = when (offset) {
                0 -> "今天"
                1 -> "昨天"
                else -> "${month}/${dayOfMonth}"
            }
            DayOption(
                index = offset,
                label = label,
                shortDate = "${month}月${dayOfMonth}日",
                startTs = dayStart,
                endTs = dayEnd
            )
        }
    }
}
