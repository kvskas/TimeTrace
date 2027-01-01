package com.timetrace.companion.data

import com.timetrace.companion.data.db.MediaPlayDao
import com.timetrace.companion.data.db.UsageSegmentDao
import com.timetrace.companion.media.CoverStore

data class CleanupResult(
    val deletedUsageSegments: Int,
    val deletedMediaPlays: Int,
    val deletedCovers: Int,
    val reclaimedBytes: Long
)

class CacheCleanupManager(
    private val usageSegmentDao: UsageSegmentDao,
    private val mediaPlayDao: MediaPlayDao,
    private val coverStore: CoverStore
) {
    suspend fun cleanupSyncedOlderThan30Days(
        nowSec: Long = System.currentTimeMillis() / 1000L
    ): CleanupResult {
        val cutoffTs = nowSec - RETENTION_SECONDS
        // Never deletes unsynced records (SQL strictly filters syncedAtTs IS NOT NULL).
        val deletedUsage = usageSegmentDao.deleteSyncedOlderThan(cutoffTs)
        val deletedMedia = mediaPlayDao.deleteSyncedOlderThan(cutoffTs)
        val referenced = mediaPlayDao.getAllReferencedCoverHashes().toSet()
        val (deletedCovers, reclaimedBytes) = coverStore.deleteOrphans(referenced)
        return CleanupResult(
            deletedUsageSegments = deletedUsage,
            deletedMediaPlays = deletedMedia,
            deletedCovers = deletedCovers,
            reclaimedBytes = reclaimedBytes
        )
    }

    companion object {
        const val RETENTION_DAYS = 30L
        const val RETENTION_SECONDS = RETENTION_DAYS * 86_400L
    }
}
