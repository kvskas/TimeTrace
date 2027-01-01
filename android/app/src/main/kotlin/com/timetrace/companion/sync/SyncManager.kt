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
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.io.OutputStream
import java.util.Locale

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
    private val gson: Gson = Gson(),
    private val runInTransaction: suspend (suspend () -> Unit) -> Unit = { block -> block() }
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

            // 1. Probe saved endpoint with short timeout; fallback to concurrent UDP LAN discovery probes.
            var pingResp = syncClient.ping(host, port, token, fast = true).getOrNull()
            if (pingResp == null) {
                val discovered = lanDiscoveryClient.discover()
                val match = probeFirstReachable(discovered, token)
                if (match != null) {
                    host = match.ip
                    port = match.port
                    pingResp = match.ping
                    preferences.updatePairedEndpoint(
                        match.ip,
                        match.port,
                        match.ping.hostName.ifBlank { match.fallbackHostName }
                    )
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

            val batches = SyncPayloadBatcher.buildBatches(
                usageList = unsyncedUsage,
                mediaList = unsyncedMedia,
                appsByPkg = allApps,
                missingCoverSet = missingCovers,
                deviceMeta = deviceMeta,
                maxPayloadBytes = MAX_HTTP_PAYLOAD_BYTES,
                gson = gson,
                loadCoverBase64 = { coverKey -> coverStore.readCoverBase64(coverKey) }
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
                    if (totalInsertedUsage > 0 || totalInsertedMedia > 0 || totalUploadedCovers > 0) {
                        val partialSummary = "部分同步（中断）：时长 +$totalInsertedUsage 段，听歌 +$totalInsertedMedia 首" +
                            if (totalUploadedCovers > 0) "，封面 +$totalUploadedCovers" else ""
                        preferences.recordSyncResult(syncedAtTs, partialSummary)
                    }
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
            var basePayload = SyncPayload(
                protocolVersion = 1,
                device = deviceMeta,
                apps = appItems,
                usageSegments = usageItems,
                mediaPlays = mediaItems,
                covers = emptyMap()
            )
            var currentBytes = gson.toJson(basePayload).toByteArray(Charsets.UTF_8).size
            if (currentBytes > MAX_OFFLINE_PACKAGE_BYTES) {
                basePayload = basePayload.copy(apps = appItems.map { it.copy(iconBase64 = null) })
                currentBytes = gson.toJson(basePayload).toByteArray(Charsets.UTF_8).size
            }
            if (currentBytes > MAX_OFFLINE_PACKAGE_HARD_LIMIT_BYTES) {
                return@runCatching ExportOutcome(
                    ok = false,
                    message = "待导出数据量超过 32 MB 离线包上限，请改用局域网分批同步或勾选「仅导出未同步」"
                )
            }

            val covers = LinkedHashMap<String, String>()
            val coverHashes = mediaList.mapNotNull { it.coverHash?.trim()?.lowercase(Locale.ROOT)?.takeIf { h -> h.isNotEmpty() } }
                .distinct()
            for (hash in coverHashes) {
                val b64 = coverStore.readCoverBase64(hash) ?: continue
                val addedSize = hash.toByteArray(Charsets.UTF_8).size + b64.toByteArray(Charsets.UTF_8).size + 16
                if (currentBytes + addedSize > MAX_OFFLINE_PACKAGE_BYTES) continue
                covers[hash] = b64
                currentBytes += addedSize
            }

            val finalJson = gson.toJson(basePayload.copy(covers = covers))
            val outBytes = finalJson.toByteArray(Charsets.UTF_8)
            if (outBytes.size > PC_MAX_OFFLINE_BYTES) {
                return@runCatching ExportOutcome(
                    ok = false,
                    message = "离线包体积超过 32 MB 上限，请改用局域网分批同步"
                )
            }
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
                runInTransaction {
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
                        val key = binding.appKey.trim().lowercase(Locale.ROOT)
                        val catName = binding.categoryName.trim()
                        if (key.isNotEmpty() && catName.isNotEmpty()) {
                            appDao.applyRemoteCategory(key, catName)
                        }
                    }
                }
                true
            }.getOrDefault(false)
        }

    private data class CandidateEndpoint(
        val ip: String,
        val port: Int,
        val fallbackHostName: String
    )

    private data class ProbeMatch(
        val ip: String,
        val port: Int,
        val fallbackHostName: String,
        val ping: PingResponse
    )

    private suspend fun probeFirstReachable(
        discovered: List<DiscoveredPc>,
        token: String
    ): ProbeMatch? {
        val seen = LinkedHashSet<Pair<String, Int>>()
        val candidates = ArrayList<CandidateEndpoint>()
        for (pc in discovered) {
            for (rawIp in pc.candidateIps) {
                val ip = rawIp.trim()
                if (ip.isEmpty()) continue
                if (seen.add(ip to pc.port)) {
                    candidates.add(CandidateEndpoint(ip, pc.port, pc.hostName))
                }
            }
        }
        if (candidates.isEmpty()) return null

        return coroutineScope {
            val channel = Channel<ProbeMatch?>(capacity = candidates.size)
            val jobs = candidates.map { cand ->
                async(Dispatchers.IO) {
                    val resp = syncClient.ping(cand.ip, cand.port, token, fast = true).getOrNull()
                    val match = if (resp != null && resp.ok) {
                        ProbeMatch(cand.ip, cand.port, cand.fallbackHostName, resp)
                    } else {
                        null
                    }
                    channel.trySend(match)
                }
            }
            var winner: ProbeMatch? = null
            try {
                for (i in 0 until candidates.size) {
                    val item = channel.receive()
                    if (item != null) {
                        winner = item
                        break
                    }
                }
            } finally {
                jobs.forEach { it.cancel() }
                channel.close()
            }
            winner
        }
    }

    companion object {
        internal const val MAX_USAGE_PER_BATCH = 1500
        internal const val MAX_MEDIA_PER_BATCH = 200
        internal const val MAX_HTTP_PAYLOAD_BYTES = 8 * 1024 * 1024
        private const val MAX_OFFLINE_PACKAGE_BYTES = 28 * 1024 * 1024
        private const val MAX_OFFLINE_PACKAGE_HARD_LIMIT_BYTES = 31 * 1024 * 1024
        private const val PC_MAX_OFFLINE_BYTES = 32 * 1024 * 1024
    }
}

internal data class PreparedBatch(
    val json: String,
    val usageUids: List<String>,
    val mediaUids: List<String>,
    val coverKeys: Set<String>
)

internal object SyncPayloadBatcher {
    private const val PC_MAX_BODY_BYTES = 16 * 1024 * 1024

    fun buildBatches(
        usageList: List<UsageSegmentEntity>,
        mediaList: List<MediaPlayEntity>,
        appsByPkg: Map<String, AppEntity>,
        missingCoverSet: Set<String>,
        deviceMeta: SyncDeviceMeta,
        maxPayloadBytes: Int,
        gson: Gson = Gson(),
        loadCoverBase64: (String) -> String?
    ): List<PreparedBatch> {
        val batches = mutableListOf<PreparedBatch>()
        val sentAppPkgs = HashSet<String>()
        val queuedCoverKeys = HashSet<String>()
        val normalizedMissing = missingCoverSet.map { it.trim().lowercase(Locale.ROOT) }.toSet()

        fun utf8Len(s: String): Int = s.toByteArray(Charsets.UTF_8).size
        val baseOverheadBytes = utf8Len(
            gson.toJson(SyncPayload(protocolVersion = 1, device = deviceMeta))
        ) + 256

        val appItemCache = HashMap<String, Pair<SyncAppItem, Int>>()
        fun getAppItemWithSize(pkg: String): Pair<SyncAppItem, Int>? {
            appItemCache[pkg]?.let { return it }
            val entity = appsByPkg[pkg] ?: return null
            var item = SyncAppItem(
                appKey = entity.appKey.trim().lowercase(Locale.ROOT),
                packageName = entity.packageName,
                displayName = entity.displayName,
                iconBase64 = entity.iconBase64
            )
            var size = utf8Len(gson.toJson(item)) + 16
            if (size > maxPayloadBytes / 2) {
                item = item.copy(iconBase64 = null)
                size = utf8Len(gson.toJson(item)) + 16
            }
            return (item to size).also { appItemCache[pkg] = it }
        }

        val coverCache = HashMap<String, String?>()
        fun getCover(key: String): String? {
            if (key in coverCache) return coverCache[key]
            val loaded = loadCoverBase64(key)
            coverCache[key] = loaded
            return loaded
        }

        var uIdx = 0
        var mIdx = 0

        while (uIdx < usageList.size || mIdx < mediaList.size) {
            val batchUsage = mutableListOf<SyncUsageSegmentItem>()
            val batchUsageUids = mutableListOf<String>()
            val batchMedia = mutableListOf<SyncMediaPlayItem>()
            val batchMediaUids = mutableListOf<String>()
            val batchApps = LinkedHashMap<String, SyncAppItem>()
            val batchCovers = LinkedHashMap<String, String>()
            var currentBytes = baseOverheadBytes

            while (uIdx < usageList.size && batchUsage.size < SyncManager.MAX_USAGE_PER_BATCH) {
                val seg = usageList[uIdx]
                val segItem = SyncUsageSegmentItem(
                    remoteUid = seg.remoteUid,
                    appKey = seg.appKey.trim().lowercase(Locale.ROOT),
                    startTs = seg.startTs,
                    endTs = seg.endTs
                )
                val segBytes = utf8Len(gson.toJson(segItem)) + 8
                val needApp = seg.packageName !in sentAppPkgs && seg.packageName !in batchApps
                val appPair = if (needApp) getAppItemWithSize(seg.packageName) else null
                val appBytes = appPair?.second ?: 0

                val hasItems = batchUsage.isNotEmpty() || batchMedia.isNotEmpty()
                if (hasItems && currentBytes + segBytes + appBytes > maxPayloadBytes) {
                    break
                }

                batchUsage.add(segItem)
                batchUsageUids.add(seg.remoteUid)
                currentBytes += segBytes
                if (appPair != null) {
                    batchApps[seg.packageName] = appPair.first
                    currentBytes += appPair.second
                }
                uIdx++
            }

            while (mIdx < mediaList.size && batchMedia.size < SyncManager.MAX_MEDIA_PER_BATCH) {
                val play = mediaList[mIdx]
                val playItem = SyncMediaPlayItem(
                    remoteUid = play.remoteUid,
                    appKey = play.appKey.trim().lowercase(Locale.ROOT),
                    sourceAppId = play.sourceAppId,
                    title = play.title,
                    artist = play.artist,
                    album = play.album,
                    coverHash = play.coverHash,
                    startTs = play.startTs,
                    endTs = play.endTs,
                    alsoRecordAudioSegment = true
                )
                val playBytes = utf8Len(gson.toJson(playItem)) + 8
                val needApp = play.sourceAppId !in sentAppPkgs && play.sourceAppId !in batchApps
                val appPair = if (needApp) getAppItemWithSize(play.sourceAppId) else null
                val appBytes = appPair?.second ?: 0

                val coverKey = play.coverHash?.trim()?.lowercase(Locale.ROOT)?.takeIf { it.isNotEmpty() }
                var candidateCover: String? = null
                var coverBytes = 0
                if (coverKey != null &&
                    coverKey in normalizedMissing &&
                    coverKey !in queuedCoverKeys &&
                    coverKey !in batchCovers
                ) {
                    val loaded = getCover(coverKey)
                    if (loaded != null) {
                        val est = utf8Len(coverKey) + utf8Len(loaded) + 16
                        if (baseOverheadBytes + playBytes + appBytes + est > maxPayloadBytes) {
                            // Single cover exceeds budget even alone; skip it so the play record still syncs.
                            coverCache[coverKey] = null
                        } else {
                            candidateCover = loaded
                            coverBytes = est
                        }
                    }
                }

                val hasItems = batchUsage.isNotEmpty() || batchMedia.isNotEmpty()
                if (hasItems && currentBytes + playBytes + appBytes + coverBytes > maxPayloadBytes) {
                    break
                }

                batchMedia.add(playItem)
                batchMediaUids.add(play.remoteUid)
                currentBytes += playBytes
                if (appPair != null) {
                    batchApps[play.sourceAppId] = appPair.first
                    currentBytes += appPair.second
                }
                if (coverKey != null && candidateCover != null) {
                    batchCovers[coverKey] = candidateCover
                    currentBytes += coverBytes
                }
                mIdx++
            }

            sentAppPkgs.addAll(batchApps.keys)
            queuedCoverKeys.addAll(batchCovers.keys)

            var payload = SyncPayload(
                protocolVersion = 1,
                device = deviceMeta,
                apps = batchApps.values.toList(),
                usageSegments = batchUsage,
                mediaPlays = batchMedia,
                covers = batchCovers
            )
            var json = gson.toJson(payload)
            var emittedCovers = batchCovers.keys.toSet()

            // Final exact UTF-8 byte safety check against PC hard limit.
            if (utf8Len(json) > maxPayloadBytes && payload.covers.isNotEmpty()) {
                payload = payload.copy(covers = emptyMap())
                emittedCovers = emptySet()
                queuedCoverKeys.removeAll(batchCovers.keys)
                json = gson.toJson(payload)
            }
            if (utf8Len(json) > PC_MAX_BODY_BYTES && payload.apps.any { it.iconBase64 != null }) {
                payload = payload.copy(apps = payload.apps.map { it.copy(iconBase64 = null) })
                json = gson.toJson(payload)
            }

            batches.add(
                PreparedBatch(
                    json = json,
                    usageUids = batchUsageUids,
                    mediaUids = batchMediaUids,
                    coverKeys = emittedCovers
                )
            )
        }
        return batches
    }
}

private fun AppEntity.toSyncAppItem(): SyncAppItem = SyncAppItem(
    appKey = appKey.trim().lowercase(Locale.ROOT),
    packageName = packageName,
    displayName = displayName,
    iconBase64 = iconBase64
)

private fun UsageSegmentEntity.toSyncItem(): SyncUsageSegmentItem = SyncUsageSegmentItem(
    remoteUid = remoteUid,
    appKey = appKey.trim().lowercase(Locale.ROOT),
    startTs = startTs,
    endTs = endTs
)

private fun MediaPlayEntity.toSyncItem(): SyncMediaPlayItem = SyncMediaPlayItem(
    remoteUid = remoteUid,
    appKey = appKey.trim().lowercase(Locale.ROOT),
    sourceAppId = sourceAppId,
    title = title,
    artist = artist,
    album = album,
    coverHash = coverHash,
    startTs = startTs,
    endTs = endTs,
    alsoRecordAudioSegment = true
)
