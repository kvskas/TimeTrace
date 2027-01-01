package com.timetrace.companion

import com.google.gson.Gson
import com.timetrace.companion.sync.PingResponse
import com.timetrace.companion.sync.RemoteNowPlayingPush
import com.timetrace.companion.sync.SyncAppCategoryBinding
import com.timetrace.companion.sync.SyncAppItem
import com.timetrace.companion.sync.SyncCategoriesSnapshot
import com.timetrace.companion.sync.SyncCategoryItem
import com.timetrace.companion.sync.SyncDeviceMeta
import com.timetrace.companion.sync.SyncMediaPlayItem
import com.timetrace.companion.sync.SyncPayload
import com.timetrace.companion.sync.SyncUsageSegmentItem
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SyncModelsTest {
    private val gson = Gson()

    @Test
    fun syncPayloadRoundTripUsesExpectedCamelCaseKeys() {
        val payload = SyncPayload(
            protocolVersion = 1,
            device = SyncDeviceMeta(
                id = "android-test-1",
                name = "Xiaomi 14",
                platform = "android",
                model = "23127PN0CC"
            ),
            apps = listOf(
                SyncAppItem(
                    appKey = "android:com.tencent.qqmusic",
                    packageName = "com.tencent.qqmusic",
                    displayName = "QQ音乐",
                    iconBase64 = "abc123"
                )
            ),
            usageSegments = listOf(
                SyncUsageSegmentItem(
                    remoteUid = "u-1",
                    appKey = "android:com.tencent.qqmusic",
                    startTs = 1000L,
                    endTs = 1600L
                )
            ),
            mediaPlays = listOf(
                SyncMediaPlayItem(
                    remoteUid = "m-1",
                    appKey = "android:com.tencent.qqmusic",
                    sourceAppId = "com.tencent.qqmusic",
                    title = "晴天",
                    artist = "周杰伦",
                    album = "叶惠美",
                    coverHash = "deadbeef.jpg",
                    startTs = 1000L,
                    endTs = 1240L,
                    alsoRecordAudioSegment = true
                )
            ),
            covers = mapOf("deadbeef.jpg" to "Zm9v")
        )

        val json = gson.toJson(payload)
        assertTrue(json.contains("\"protocolVersion\":1"))
        assertTrue(json.contains("\"usageSegments\""))
        assertTrue(json.contains("\"mediaPlays\""))
        assertTrue(json.contains("\"alsoRecordAudioSegment\":true"))
        val restored = gson.fromJson(json, SyncPayload::class.java)
        assertEquals(payload, restored)
    }

    @Test
    fun nowPlayingCategoriesAndPingRoundTrip() {
        val push = RemoteNowPlayingPush(
            deviceId = "android-test-1",
            deviceName = "Xiaomi 14",
            packageName = "com.tencent.qqmusic",
            appName = "QQ音乐",
            title = "稻香",
            artist = "周杰伦",
            album = "魔杰座",
            isPlaying = true,
            coverHash = "cafebabe.jpg",
            coverBase64 = "YmFy",
            startedAtTs = 1700000000L
        )
        val pushJson = gson.toJson(push)
        assertTrue(pushJson.contains("\"isPlaying\":true"))
        assertTrue(pushJson.contains("\"startedAtTs\":1700000000"))
        assertEquals(push, gson.fromJson(pushJson, RemoteNowPlayingPush::class.java))

        val snap = SyncCategoriesSnapshot(
            categories = listOf(
                SyncCategoryItem(id = 1L, name = "音乐", color = "#EC4899", isSystem = false, sortOrder = 1)
            ),
            appCategories = listOf(
                SyncAppCategoryBinding(appKey = "android:com.tencent.qqmusic", categoryId = 1L, categoryName = "音乐")
            )
        )
        val snapJson = gson.toJson(snap)
        assertTrue(snapJson.contains("\"appCategories\""))
        assertTrue(snapJson.contains("\"sortOrder\":1"))
        assertEquals(snap, gson.fromJson(snapJson, SyncCategoriesSnapshot::class.java))

        val ping = PingResponse(
            ok = true,
            protocolVersion = 1,
            appVersion = "0.2.1",
            hostName = "TimeTrace-PC",
            serverTs = 1700000100L
        )
        val pingJson = gson.toJson(ping)
        assertTrue(pingJson.contains("\"hostName\":\"TimeTrace-PC\""))
        assertEquals(ping, gson.fromJson(pingJson, PingResponse::class.java))
    }
}
