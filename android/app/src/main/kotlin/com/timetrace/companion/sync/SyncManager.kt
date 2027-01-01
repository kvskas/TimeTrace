package com.timetrace.companion.sync

import com.google.gson.Gson
import com.timetrace.companion.data.CacheCleanupManager
import com.timetrace.companion.data.db.AppDao
import com.timetrace.companion.data.db.AppEntity
import com.timetrace.companion.data.db.CategoryDao
import com.timetrace.companion.data.db.CategoryEntity
import com.timetrace.companion.data.db.MediaPlayDao
import com.timetrace.companion.data.db.MediaPlayEntity
import com.timetrace.companion.data.db.UsageSegmentDao
import com.timetrace.companion.data.db.UsageSegmentEntity
import com.timetrace.companion.data.prefs.AppPreferences
import com.timetrace.companion.media.CoverStore
import com.timetrace.companion.usage.UsageCollector
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.io.OutputStream

data class SyncRunOutcome(
    val ok: Boolean,
    val message: String,
    val insertedUsage: Int = 0,
    val insertedMedia: Int = 0,
    val uploadedCovers: Int = 0,
    val skippedNoPairing: Boolean = false
)

data class ExportOutcome(
    val ok: Boolean,
    val message: String,
    val usageCount: Int = 0,
    val mediaCount: Int = 0,
    val coverCount: Int = 0,
    val bytesWritten: Long = 0L
)

class SyncManager(
    private val categoryDao: CategoryDao,
    private val appDao: AppDao,
    private val usageSegmentDao: UsageSegmentDao,
    private val mediaPlayDao: MediaPlayDao,
    private val coverStore: CoverStore,
    private val preferences: AppPreferences,
    private val usageCollector: UsageCollector,
    private val cacheCleanupManager: CacheCleanupManager,
    private val lanDiscoveryClient: LanDiscoveryClient,
    private val syncClient: SyncClient,
    private val gson: Gson = Gson()
) {
    private val syncMutex = Mutex()

    suspend fun syncIncremental(auto: Boolean = false): SyncRunOutcome = syncMutex.withLock {
        withContext(Dispatchers.IO) {
            val prefs = preferences.current
            if (!prefs.isPaired) {
                return@withContext SyncRunOutcome(
                    ok = false,
                    message = "尚未配对电脑",
                    skippedNoPairing = true
                )
            }
            val token = prefs.pairedToken!!
            var host = prefs.pairedHost!!
            var port = prefs.pairedPort

            runCatching { usageCollector.collectNow() }

            // 1. Probe saved endpoint; fallback to UDP LAN discovery if IP/port changed.
            var pingResp = syncClient.ping(host, port, token).getOrNull()
            if (pingResp == null) {
                val discovered = lanDiscoveryClient.discover()
                var reconnected = false
                for (pc in discovered) {
                    for (ip in pc.candidateIps) {
                        val candidatePing = syncClient.ping(ip, pc.port, token).getOrNull()
                        if (candidatePing != null && candidatePing.ok) {
                            host = ip
                            port = pc.port
                            pingResp = candidatePing
                            preferences.updatePairedEndpoint(ip, pc.port, candidatePing.hostName.ifBlank { pc.hostName })
                            reconnected = true
                            break
                        }
                    }
                    if (reconnected) break
                }
            }
            if (pingResp == null) {
                val err = if (auto) "未检测到局域网 PC（后台自动跳过）" else "无法连接电脑 $host:$port，请确认同一 Wi-Fi 且 PC 端已开启局域网同步"
                return@withContext SyncRunOutcome(ok = false, message = err)
            } else if (!pingResp.hostName.isNullOrBlank()) {
                preferences.updatePairedEndpoint(host, port, pingResp.hostName)
            }

            // 2. Load unsynced data.
            val unsyncedUsage = usageSegmentDao.getUnsynced()
            val unsyncedMedia = mediaPlayDao.getUnsynced()
            if (unsyncedUsage.isEmpty() && unsyncedMedia.isEmpty()) {
                runCatching { syncCategoriesWithPc(host, port, token) }
                val nowTs = System.currentTimeMillis() / 1000L
                val msg = "已是最新，暂无待同步记录"
                preferences.recordSyncResult(nowTs, msg)
                return@withContext SyncRunOutcome(ok = true, message = msg)
            }

            // 3. Deduplicate cover uploads via PC check endpoint.
            val allCoverHashes = unsyncedMedia.mapNotNull { it.coverHash?.trim()?.lowercase()?.takeIf { h -> h.isNotEmpty() } }
                .distinct()
            val missingCovers = LinkedHashSet<String>()
            for (chunk in allCoverHashes.chunked(200)) {
                val checkRes = syncClient.checkMissingCovers(host, port, token, chunk)
                if (checkRes.isFailure) {
                    val msg = checkRes.exceptionOrNull()?.message ?: "封面校验失败"
                    return@withContext SyncRunOutcome(ok = false, message = msg)
                }
                missingCovers.addAll(checkRes.getOrThrow().map { it.lowercase() })
            }

            val allApps = appDao.getAll().associateBy { it.packageName }
            val deviceMeta = SyncDeviceMeta(
                id = preferences.current.deviceId,
                name = preferences.current.deviceName,
                platform = "android",
                model = preferences.current.deviceModel
            )

            val batches = buildBatches(
                usageList = unsyncedUsage,
                mediaList = unsyncedMedia,
                appsByPkg = allApps,
                missingCoverSet = missingCovers,
                deviceMeta = deviceMeta,
                maxPayloadBytes = MAX_HTTP_PAYLOAD_BYTES
            )

            var totalInsertedUsage = 0
            var totalInsertedMedia = 0
            var totalUploadedCovers = 0
            val sentCovers = HashSet<String>()
            val syncedAtTs = System.currentTimeMillis() / 1000L

            for (batch in batches) {
                val pushRes = syncClient.pushPayload(host, port, token, batch.json)
                if (pushRes.isFailure) {
                    val msg = pushRes.exceptionOrNull()?.message ?: "上传失败"
                    return@withContext SyncRunOutcome(
                        ok = false,
                        message = "同步中断：$msg",
                        insertedUsage = totalInsertedUsage,
                        insertedMedia = totalInsertedMedia,
                        uploadedCovers = totalUploadedCovers
                    )
                }
                val result = pushRes.getOrThrow()
                totalInsertedUsage += result.insertedUsageSegments
                totalInsertedMedia += result.insertedMediaPlays
                totalUploadedCovers += batch.coverKeys.count { sentCovers.add(it) }

                batch.usageUids.chunked(500).forEach { usageSegmentDao.markSynced(it, syncedAtTs) }
                batch.mediaUids.chunked(500).forEach { mediaPlayDao.markSynced(it, syncedAtTs) }
            }

            runCatching { syncCategoriesWithPc(host, port, token) }
            runCatching { cacheCleanupManager.cleanupSyncedOlderThan30Days() }

            val summary = "已同步：时长 +$totalInsertedUsage 段，听歌 +$totalInsertedMedia 首" +
                if (totalUploadedCovers > 0) "，封面 +$totalUploadedCovers" else ""
            preferences.recordSyncResult(syncedAtTs, summary)
            SyncRunOutcome(
                ok = true,
                message = summary,
                insertedUsage = totalInsertedUsage,
                insertedMedia = totalInsertedMedia,
                uploadedCovers = totalUploadedCovers
            )
        }
    }

    suspend fun exportOfflinePackage(
        outputStream: OutputStream,
        onlyUnsynced: Boolean
    ): ExportOutcome = withContext(Dispatchers.IO) {
        runCatching {
            runCatching { usageCollector.collectNow() }
            val usageList = if (onlyUnsynced) usageSegmentDao.getUnsynced() else usageSegmentDao.getAll()
            val mediaList = if (onlyUnsynced) mediaPlayDao.getUnsynced() else mediaPlayDao.getAll()
            val appsByPkg = appDao.getAll().associateBy { it.packageName }

            val referencedPkgs = LinkedHashSet<String>()
            usageList.forEach { referencedPkgs.add(it.packageName) }
            mediaList.forEach { referencedPkgs.add(it.sourceAppId) }

            val appItems = referencedPkgs.mapNotNull { pkg ->
                appsByPkg[pkg]?.toSyncAppItem()
            }
            val usageItems = usageList.map { it.toSyncItem() }
            val mediaItems = mediaList.map { it.toSyncItem() }

            val deviceMeta = SyncDeviceMeta(
                id = preferences.current.deviceId,
                name = preferences.current.deviceName,
                platform = "android",
                model = preferences.current.deviceModel
            )

            // Include covers while keeping file safely under PC 32 MB import limit.
            val basePayload = SyncPayload(
                protocolVersion = 1,
                device = deviceMeta,
                apps = appItems,
                usageSegments = usageItems,
                mediaPlays = mediaItems,
                covers = emptyMap()
            )
            var currentBytes = gson.toJson(basePayload).toByteArray(Charsets.UTF_8).size
            val covers = LinkedHashMap<String, String>()
            val coverHashes = mediaList.mapNotNull { it.coverHash?.trim()?.lowercase()?.takeIf { h -> h.isNotEmpty() } }
                .distinct()
            for (hash in coverHashes) {
                val b64 = coverStore.readCoverBase64(hash) ?: continue
                val addedSize = hash.length + b64.length + 12
                if (currentBytes + addedSize > MAX_OFFLINE_PACKAGE_BYTES) break
                covers[hash] = b64
                currentBytes += addedSize
            }

            val finalJson = gson.toJson(basePayload.copy(covers = covers))
            val outBytes = finalJson.toByteArray(Charsets.UTF_8)
            outputStream.use { stream ->
                stream.write(outBytes)
                stream.flush()
            }
            ExportOutcome(
                ok = true,
                message = "已导出：${usageItems.size} 段时长、${mediaItems.size} 首听歌、${covers.size} 张封面",
                usageCount = usageItems.size,
                mediaCount = mediaItems.size,
                coverCount = covers.size,
                bytesWritten = outBytes.size.toLong()
            )
        }.getOrElse { err ->
            ExportOutcome(ok = false, message = "导出失败：${err.message ?: "未知错误"}")
        }
    }

    /**
     * Pull authoritative categories & app assignments from PC (PC is the single source of truth).
     */
    suspend fun syncCategoriesWithPc(host: String, port: Int, token: String): Boolean =
        withContext(Dispatchers.IO) {
            runCatching {
                val res = syncClient.fetchCategories(host, port, token)
                if (res.isFailure) return@runCatching false
                val snapshot = res.getOrThrow()
                if (snapshot.categories.isNotEmpty()) {
                    categoryDao.replaceAll(
                        snapshot.categories
                            .filter { it.name.isNotBlank() }
                            .map { remoteCat ->
                                CategoryEntity(
                                    remoteId = remoteCat.id,
                                    name = remoteCat.name.trim(),
                                    color = remoteCat.color.ifBlank { "#6366F1" },
                                    isSystem = remoteCat.isSystem,
                                    sortOrder = remoteCat.sortOrder
                                )
                            }
                    )
                }
                appDao.resetAllCategoriesToUncategorized()
                for (binding in snapshot.appCategories) {
                    if (binding.appKey.isNotBlank() && binding.categoryName.isNotBlank()) {
                        appDao.applyRemoteCategory(binding.appKey, binding.categoryName)
                    }
                }
                true
            }.getOrDefault(false)
        }

    private data class PreparedBatch(
        val json: String,
        val usageUids: List<String>,
        val mediaUids: List<String>,
        val coverKeys: Set<String>
    )

    private fun buildBatches(
        usageList: List<UsageSegmentEntity>,
        mediaList: List<MediaPlayEntity>,
        appsByPkg: Map<String, AppEntity>,
        missingCoverSet: Set<String>,
        deviceMeta: SyncDeviceMeta,
        maxPayloadBytes: Int
    ): List<PreparedBatch> {
        val batches = mutableListOf<PreparedBatch>()
        val sentAppPkgs = HashSet<String>()
        val queuedCoverKeys = HashSet<String>()

        var uIdx = 0
        var mIdx = 0

        while (uIdx < usageList.size || mIdx < mediaList.size) {
            val batchUsage = mutableListOf<UsageSegmentEntity>()
            val batchMedia = mutableListOf<MediaPlayEntity>()
            val batchCovers = LinkedHashMap<String, String>()
            val batchPkgs = LinkedHashSet<String>()

            while (uIdx < usageList.size && batchUsage.size < MAX_USAGE_PER_BATCH) {
                val seg = usageList[uIdx++]
                batchUsage.add(seg)
                if (seg.packageName !in sentAppPkgs) {
                    batchPkgs.add(seg.packageName)
                }
            }

            var approxCoverBytes = 0
            while (mIdx < mediaList.size && batchMedia.size < MAX_MEDIA_PER_BATCH) {
                val play = mediaList[mIdx]
                val coverKey = play.coverHash?.trim()?.lowercase()?.takeIf { it.isNotEmpty() }
                var nextCoverB64: String? = null
                if (coverKey != null && coverKey in missingCoverSet && coverKey !in queuedCoverKeys && coverKey !in batchCovers) {
                    val loaded = coverStore.readCoverBase64(coverKey)
                    if (loaded != null) {
                        if (batchMedia.isNotEmpty() && approxCoverBytes + loaded.length > maxPayloadBytes / 2) {
                            break
                        }
                        nextCoverB64 = loaded
                    }
                }
                batchMedia.add(play)
                if (play.sourceAppId !in sentAppPkgs) {
                    batchPkgs.add(play.sourceAppId)
                }
                if (coverKey != null && nextCoverB64 != null) {
                    batchCovers[coverKey] = nextCoverB64
                    approxCoverBytes += nextCoverB64.length + coverKey.length + 12
                }
                mIdx++
            }

            val batchApps = batchPkgs.mapNotNull { appsByPkg[it]?.toSyncAppItem() }
            sentAppPkgs.addAll(batchPkgs)
            queuedCoverKeys.addAll(batchCovers.keys)

            val payload = SyncPayload(
                protocolVersion = 1,
                device = deviceMeta,
                apps = batchApps,
                usageSegments = batchUsage.map { it.toSyncItem() },
                mediaPlays = batchMedia.map { it.toSyncItem() },
                covers = batchCovers
            )
            batches.add(
                PreparedBatch(
                    json = gson.toJson(payload),
                    usageUids = batchUsage.map { it.remoteUid },
                    mediaUids = batchMedia.map { it.remoteUid },
                    coverKeys = batchCovers.keys.toSet()
                )
            )
        }
        return batches
    }

    private fun AppEntity.toSyncAppItem(): SyncAppItem = SyncAppItem(
        appKey = appKey,
        packageName = packageName,
        displayName = displayName,
        iconBase64 = iconBase64
    )

    private fun UsageSegmentEntity.toSyncItem(): SyncUsageSegmentItem = SyncUsageSegmentItem(
        remoteUid = remoteUid,
        appKey = appKey,
        startTs = startTs,
        endTs = endTs
    )

    private fun MediaPlayEntity.toSyncItem(): SyncMediaPlayItem = SyncMediaPlayItem(
        remoteUid = remoteUid,
        appKey = appKey,
        sourceAppId = sourceAppId,
        title = title,
        artist = artist,
        album = album,
        coverHash = coverHash,
        startTs = startTs,
        endTs = endTs,
        alsoRecordAudioSegment = true
    )

    companion object {
        private const val MAX_USAGE_PER_BATCH = 1500
        private const val MAX_MEDIA_PER_BATCH = 200
        private const val MAX_HTTP_PAYLOAD_BYTES = 8 * 1024 * 1024
        private const val MAX_OFFLINE_PACKAGE_BYTES = 28 * 1024 * 1024
    }
}
