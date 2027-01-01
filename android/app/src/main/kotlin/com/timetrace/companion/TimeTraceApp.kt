package com.timetrace.companion

import android.app.Application
import com.timetrace.companion.data.CacheCleanupManager
import com.timetrace.companion.data.db.TimeTraceDatabase
import com.timetrace.companion.data.prefs.AppPreferences
import com.timetrace.companion.media.CoverStore
import com.timetrace.companion.sync.LanDiscoveryClient
import com.timetrace.companion.sync.SyncClient
import com.timetrace.companion.sync.SyncManager
import com.timetrace.companion.system.KeepAliveForegroundService
import com.timetrace.companion.usage.AppMetadataHelper
import com.timetrace.companion.usage.UsageAndSyncWorker
import com.timetrace.companion.usage.UsageCollector

class TimeTraceApp : Application() {
    val database: TimeTraceDatabase by lazy { TimeTraceDatabase.getInstance(this) }
    val preferences: AppPreferences by lazy { AppPreferences(this) }
    val coverStore: CoverStore by lazy { CoverStore(this) }
    val appMetadataHelper: AppMetadataHelper by lazy {
        AppMetadataHelper(this, database.appDao())
    }
    val usageCollector: UsageCollector by lazy {
        UsageCollector(this, database.usageSegmentDao(), appMetadataHelper, preferences)
    }
    val cacheCleanupManager: CacheCleanupManager by lazy {
        CacheCleanupManager(database.usageSegmentDao(), database.mediaPlayDao(), coverStore)
    }
    val lanDiscoveryClient: LanDiscoveryClient by lazy { LanDiscoveryClient() }
    val syncClient: SyncClient by lazy { SyncClient() }
    val syncManager: SyncManager by lazy {
        SyncManager(
            categoryDao = database.categoryDao(),
            appDao = database.appDao(),
            usageSegmentDao = database.usageSegmentDao(),
            mediaPlayDao = database.mediaPlayDao(),
            coverStore = coverStore,
            preferences = preferences,
            usageCollector = usageCollector,
            cacheCleanupManager = cacheCleanupManager,
            lanDiscoveryClient = lanDiscoveryClient,
            syncClient = syncClient
        )
    }

    override fun onCreate() {
        super.onCreate()
        UsageAndSyncWorker.schedulePeriodic(this)
        if (preferences.current.foregroundKeepAliveEnabled) {
            KeepAliveForegroundService.start(this)
        }
    }
}
