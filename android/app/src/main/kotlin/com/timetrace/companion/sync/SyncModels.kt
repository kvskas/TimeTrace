package com.timetrace.companion.sync

import com.google.gson.annotations.SerializedName

data class SyncDeviceMeta(
    @SerializedName("id") val id: String,
    @SerializedName("name") val name: String,
    @SerializedName("platform") val platform: String = "android",
    @SerializedName("model") val model: String = ""
)

data class SyncAppItem(
    @SerializedName("appKey") val appKey: String,
    @SerializedName("packageName") val packageName: String = "",
    @SerializedName("displayName") val displayName: String = "",
    @SerializedName("iconBase64") val iconBase64: String? = null
)

data class SyncUsageSegmentItem(
    @SerializedName("remoteUid") val remoteUid: String,
    @SerializedName("appKey") val appKey: String,
    @SerializedName("startTs") val startTs: Long,
    @SerializedName("endTs") val endTs: Long
)

data class SyncMediaPlayItem(
    @SerializedName("remoteUid") val remoteUid: String,
    @SerializedName("appKey") val appKey: String,
    @SerializedName("sourceAppId") val sourceAppId: String,
    @SerializedName("title") val title: String,
    @SerializedName("artist") val artist: String = "",
    @SerializedName("album") val album: String = "",
    @SerializedName("coverHash") val coverHash: String? = null,
    @SerializedName("startTs") val startTs: Long,
    @SerializedName("endTs") val endTs: Long,
    @SerializedName("alsoRecordAudioSegment") val alsoRecordAudioSegment: Boolean = true
)

data class SyncPayload(
    @SerializedName("protocolVersion") val protocolVersion: Int = 1,
    @SerializedName("device") val device: SyncDeviceMeta,
    @SerializedName("apps") val apps: List<SyncAppItem> = emptyList(),
    @SerializedName("usageSegments") val usageSegments: List<SyncUsageSegmentItem> = emptyList(),
    @SerializedName("mediaPlays") val mediaPlays: List<SyncMediaPlayItem> = emptyList(),
    @SerializedName("covers") val covers: Map<String, String> = emptyMap()
)

data class SyncImportResult(
    @SerializedName("deviceId") val deviceId: String,
    @SerializedName("deviceName") val deviceName: String,
    @SerializedName("upsertedApps") val upsertedApps: Int,
    @SerializedName("insertedUsageSegments") val insertedUsageSegments: Int,
    @SerializedName("skippedDuplicateUsageSegments") val skippedDuplicateUsageSegments: Int,
    @SerializedName("insertedMediaPlays") val insertedMediaPlays: Int,
    @SerializedName("skippedDuplicateMediaPlays") val skippedDuplicateMediaPlays: Int,
    @SerializedName("insertedAudioSegments") val insertedAudioSegments: Int,
    @SerializedName("savedCovers") val savedCovers: Int,
    @SerializedName("syncedAtTs") val syncedAtTs: Long
)

data class PingResponse(
    @SerializedName("ok") val ok: Boolean,
    @SerializedName("protocolVersion") val protocolVersion: Int,
    @SerializedName("appVersion") val appVersion: String = "",
    @SerializedName("hostName") val hostName: String = "",
    @SerializedName("serverTs") val serverTs: Long = 0L
)

data class CoverCheckRequest(
    @SerializedName("hashes") val hashes: List<String>
)

data class CoverCheckResponse(
    @SerializedName("missing") val missing: List<String> = emptyList()
)

data class DiscoveryReply(
    @SerializedName("magic") val magic: String = "",
    @SerializedName("protocolVersion") val protocolVersion: Int = 0,
    @SerializedName("port") val port: Int = 0,
    @SerializedName("hostName") val hostName: String = "",
    @SerializedName("lanIps") val lanIps: List<String> = emptyList()
)

data class ErrorResponse(
    @SerializedName("error") val error: String = ""
)

data class DiscoveredPc(
    val hostName: String,
    val port: Int,
    val candidateIps: List<String>
)

data class RemoteNowPlayingPush(
    @SerializedName("deviceId") val deviceId: String,
    @SerializedName("deviceName") val deviceName: String,
    @SerializedName("packageName") val packageName: String,
    @SerializedName("appName") val appName: String,
    @SerializedName("title") val title: String,
    @SerializedName("artist") val artist: String,
    @SerializedName("album") val album: String,
    @SerializedName("isPlaying") val isPlaying: Boolean,
    @SerializedName("coverHash") val coverHash: String? = null,
    @SerializedName("coverBase64") val coverBase64: String? = null,
    @SerializedName("startedAtTs") val startedAtTs: Long? = null
)

data class SyncCategoryItem(
    @SerializedName("id") val id: Long = 0,
    @SerializedName("name") val name: String = "",
    @SerializedName("color") val color: String = "#6366F1",
    @SerializedName("isSystem") val isSystem: Boolean = false,
    @SerializedName("sortOrder") val sortOrder: Int = 0
)

data class SyncAppCategoryBinding(
    @SerializedName("appKey") val appKey: String = "",
    @SerializedName("categoryId") val categoryId: Long = 0,
    @SerializedName("categoryName") val categoryName: String = ""
)

data class SyncCategoriesSnapshot(
    @SerializedName("categories") val categories: List<SyncCategoryItem> = emptyList(),
    @SerializedName("appCategories") val appCategories: List<SyncAppCategoryBinding> = emptyList()
)
