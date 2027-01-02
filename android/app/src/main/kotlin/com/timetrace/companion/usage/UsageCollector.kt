package com.timetrace.companion.usage

import android.app.usage.UsageEvents
import android.app.usage.UsageStatsManager
import android.content.Context
import com.timetrace.companion.data.db.UsageSegmentDao
import com.timetrace.companion.data.db.UsageSegmentEntity
import com.timetrace.companion.data.prefs.AppPreferences
import com.timetrace.companion.system.SystemHealthChecker
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlin.math.max

data class CollectResult(
    val collectedCount: Int,
    val permissionMissing: Boolean = false
)

class UsageCollector(
    context: Context,
    private val usageSegmentDao: UsageSegmentDao,
    private val appMetadataHelper: AppMetadataHelper,
    private val preferences: AppPreferences
) {
    private val appContext = context.applicationContext
    private val mutex = Mutex()

    suspend fun collectNow(nowMs: Long = System.currentTimeMillis()): CollectResult = mutex.withLock {
        withContext(Dispatchers.IO) {
            if (!SystemHealthChecker.hasUsageStatsPermission(appContext)) {
                return@withContext CollectResult(collectedCount = 0, permissionMissing = true)
            }
            val manager = appContext.getSystemService(Context.USAGE_STATS_SERVICE) as? UsageStatsManager
                ?: return@withContext CollectResult(collectedCount = 0, permissionMissing = true)

            val prefs = preferences.current
            val isFirstScan = prefs.lastUsageEventTsMs <= 0L
            val startMs = if (isFirstScan) {
                nowMs - FIRST_LOOKBACK_MS
            } else {
                max(0L, prefs.lastUsageEventTsMs - OVERLAP_MS)
            }
            if (startMs >= nowMs) {
                return@withContext CollectResult(collectedCount = 0)
            }

            val usageEvents = manager.queryEvents(startMs, nowMs)
                ?: return@withContext CollectResult(collectedCount = 0)
            val rawList = ArrayList<RawUsageEvent>(256)
            val event = UsageEvents.Event()
            while (usageEvents.hasNextEvent()) {
                usageEvents.getNextEvent(event)
                val type = event.eventType
                if (type == UsageEventReconstructor.EVENT_ACTIVITY_RESUMED ||
                    type == UsageEventReconstructor.EVENT_ACTIVITY_PAUSED ||
                    type == UsageEventReconstructor.EVENT_ACTIVITY_STOPPED ||
                    type == UsageEventReconstructor.EVENT_SCREEN_NON_INTERACTIVE ||
                    type == UsageEventReconstructor.EVENT_KEYGUARD_SHOWN ||
                    type == UsageEventReconstructor.EVENT_DEVICE_SHUTDOWN
                ) {
                    rawList.add(
                        RawUsageEvent(
                            packageName = event.packageName.orEmpty(),
                            eventType = type,
                            timestampMs = event.timeStamp,
                            className = event.className.orEmpty()
                        )
                    )
                }
            }

            if (rawList.isEmpty() && !isFirstScan) {
                return@withContext CollectResult(collectedCount = 0)
            }

            val initOpenPkg = if (!isFirstScan && prefs.openUsageStartMs in 1..startMs) {
                prefs.openUsagePkg
            } else {
                null
            }
            val initOpenStartMs = if (initOpenPkg != null) prefs.openUsageStartMs else 0L

            val output = UsageEventReconstructor.reconstruct(
                events = rawList,
                initialOpenPkg = initOpenPkg,
                initialOpenStartMs = initOpenStartMs,
                nowMs = nowMs
            )

            if (output.segments.isNotEmpty()) {
                val pkgs = output.segments.map { it.packageName }.toSet()
                appMetadataHelper.ensureAppsCached(pkgs)
                val entities = output.segments.map { seg ->
                    UsageSegmentEntity(
                        remoteUid = seg.remoteUid,
                        packageName = seg.packageName,
                        appKey = seg.appKey,
                        startTs = seg.startTs,
                        endTs = seg.endTs,
                        syncedAtTs = null
                    )
                }
                entities.chunked(500).forEach { chunk ->
                    usageSegmentDao.insertAllIgnore(chunk)
                }
            }

            val nextWatermark = when {
                output.maxEventTsMs > prefs.lastUsageEventTsMs -> output.maxEventTsMs
                isFirstScan -> nowMs
                else -> prefs.lastUsageEventTsMs
            }
            preferences.updateUsageWatermark(
                lastEventTsMs = nextWatermark,
                openPkg = output.openPkg,
                openStartMs = output.openStartMs
            )

            CollectResult(collectedCount = output.segments.size)
        }
    }

    companion object {
        private const val FIRST_LOOKBACK_MS = 7L * 24L * 3600L * 1000L
        private const val OVERLAP_MS = 60_000L
    }
}
