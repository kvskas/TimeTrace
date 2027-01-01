package com.timetrace.companion.sync

data class SyncDeviceMeta(
    val id: String,
    val name: String,
    val platform: String = "android",
    val model: String = ""
)

data class SyncAppItem(
    val appKey: String,
    val packageName: String = "",
    val displayName: String = "",
    val iconBase64: String? = null
)

data class SyncUsageSegmentItem(
    val remoteUid: String,
    val appKey: String,
    val startTs: Long,
    val endTs: Long
)

data class SyncMediaPlayItem(
    val remoteUid: String,
    val appKey: String,
    val sourceAppId: String,
    val title: String,
    val artist: String = "",
    val album: String = "",
    val coverHash: String? = null,
    val startTs: Long,
    val endTs: Long,
    val alsoRecordAudioSegment: Boolean = true
)

data class SyncPayload(
    val protocolVersion: Int = 1,
    val device: SyncDeviceMeta,
    val apps: List<SyncAppItem> = emptyList(),
    val usageSegments: List<SyncUsageSegmentItem> = emptyList(),
    val mediaPlays: List<SyncMediaPlayItem> = emptyList(),
    val covers: Map<String, String> = emptyMap()
)

data class SyncImportResult(
    val deviceId: String,
    val deviceName: String,
    val upsertedApps: Int,
    val insertedUsageSegments: Int,
    val skippedDuplicateUsageSegments: Int,
    val insertedMediaPlays: Int,
    val skippedDuplicateMediaPlays: Int,
    val insertedAudioSegments: Int,
    val savedCovers: Int,
    val syncedAtTs: Long
)

data class PingResponse(
    val ok: Boolean,
    val protocolVersion: Int,
    val appVersion: String = "",
    val hostName: String = "",
    val serverTs: Long = 0L
)

data class CoverCheckRequest(
    val hashes: List<String>
)

data class CoverCheckResponse(
    val missing: List<String> = emptyList()
)

data class DiscoveryReply(
    val magic: String = "",
    val protocolVersion: Int = 0,
    val port: Int = 0,
    val hostName: String = "",
    val lanIps: List<String> = emptyList()
)

data class ErrorResponse(
    val error: String = ""
)

data class DiscoveredPc(
    val hostName: String,
    val port: Int,
    val candidateIps: List<String>
)

data class RemoteNowPlayingPush(
    val deviceId: String,
    val deviceName: String,
    val packageName: String,
    val appName: String,
    val title: String,
    val artist: String,
    val album: String,
    val isPlaying: Boolean,
    val coverHash: String? = null,
    val coverBase64: String? = null,
    val startedAtTs: Long? = null
)

data class SyncCategoryItem(
    val id: Long = 0,
    val name: String = "",
    val color: String = "#6366F1",
    val isSystem: Boolean = false,
    val sortOrder: Int = 0
)

data class SyncAppCategoryBinding(
    val appKey: String = "",
    val categoryId: Long = 0,
    val categoryName: String = ""
)

data class SyncCategoriesSnapshot(
    val categories: List<SyncCategoryItem> = emptyList(),
    val appCategories: List<SyncAppCategoryBinding> = emptyList()
)

data class SyncCreateCategoryItem(
    val name: String,
    val color: String
)

data class SyncCategoryAssignmentItem(
    val appKey: String,
    val categoryName: String,
    val categoryColor: String? = null
)

data class SyncCategoryChangeRequest(
    val createCategories: List<SyncCreateCategoryItem> = emptyList(),
    val assignments: List<SyncCategoryAssignmentItem> = emptyList()
)
