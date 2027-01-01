package com.timetrace.companion.sync

import com.timetrace.companion.data.db.AppEntity
import com.timetrace.companion.data.db.MediaPlayEntity
import com.timetrace.companion.data.db.UsageSegmentEntity
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SyncBatchingTest {

    @Test
    fun splitsLargeIconsAndCoversWithinUtf8ByteBudget() {
        val maxBytes = 64 * 1024
        val bigIcon = "A".repeat(12_000)
        val apps = (1..8).associate { i ->
            val pkg = "com.example.app$i"
            pkg to AppEntity(
                packageName = pkg,
                appKey = "android:$pkg",
                displayName = "应用$i",
                iconBase64 = bigIcon,
                updatedAtTs = 1000L
            )
        }
        val usage = (1..8).map { i ->
            val pkg = "com.example.app$i"
            UsageSegmentEntity(
                remoteUid = "u$i",
                packageName = pkg,
                appKey = "android:$pkg",
                startTs = 1000L + i * 10L,
                endTs = 1005L + i * 10L
            )
        }
        val media = (1..4).map { i ->
            MediaPlayEntity(
                remoteUid = "m$i",
                sourceAppId = "com.example.app1",
                appKey = "android:com.example.app1",
                title = "歌曲$i",
                artist = "歌手$i",
                album = "专辑$i",
                coverHash = "cover$i",
                startTs = 2000L + i * 30L,
                endTs = 2025L + i * 30L
            )
        }
        val coverData = "B".repeat(25_000)
        val batches = SyncPayloadBatcher.buildBatches(
            usageList = usage,
            mediaList = media,
            appsByPkg = apps,
            missingCoverSet = setOf("cover1", "cover2", "cover3", "cover4"),
            deviceMeta = SyncDeviceMeta(id = "d1", name = "测试手机"),
            maxPayloadBytes = maxBytes,
            loadCoverBase64 = { coverData }
        )

        assertTrue("expected multiple batches, got ${batches.size}", batches.size > 1)
        for (batch in batches) {
            val bytes = batch.json.toByteArray(Charsets.UTF_8).size
            assertTrue("batch exceeded budget: $bytes > $maxBytes", bytes <= maxBytes)
        }

        val allUsageUids = batches.flatMap { it.usageUids }
        val allMediaUids = batches.flatMap { it.mediaUids }
        assertEquals(usage.map { it.remoteUid }.toSet(), allUsageUids.toSet())
        assertEquals(usage.size, allUsageUids.size)
        assertEquals(media.map { it.remoteUid }.toSet(), allMediaUids.toSet())
        assertEquals(media.size, allMediaUids.size)
    }

    @Test
    fun skipsSingleOversizedCoverWhileKeepingMediaPlay() {
        val maxBytes = 16 * 1024
        val apps = mapOf(
            "com.example.music" to AppEntity(
                packageName = "com.example.music",
                appKey = "android:com.example.music",
                displayName = "音乐",
                iconBase64 = null,
                updatedAtTs = 1000L
            )
        )
        val media = listOf(
            MediaPlayEntity(
                remoteUid = "m-big",
                sourceAppId = "com.example.music",
                appKey = "android:com.example.music",
                title = "超大封面歌曲",
                artist = "歌手",
                album = "专辑",
                coverHash = "hugecover",
                startTs = 1000L,
                endTs = 1200L
            )
        )
        val batches = SyncPayloadBatcher.buildBatches(
            usageList = emptyList(),
            mediaList = media,
            appsByPkg = apps,
            missingCoverSet = setOf("hugecover"),
            deviceMeta = SyncDeviceMeta(id = "d1", name = "测试手机"),
            maxPayloadBytes = maxBytes,
            loadCoverBase64 = { "C".repeat(maxBytes * 2) }
        )

        assertEquals(1, batches.size)
        assertEquals(listOf("m-big"), batches[0].mediaUids)
        assertTrue(batches[0].coverKeys.isEmpty())
        assertTrue(batches[0].json.toByteArray(Charsets.UTF_8).size <= maxBytes)
    }
}
