package com.timetrace.companion.usage

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UsageEventReconstructorTest {

    @Test
    fun reconstructsAppSwitchesAndClosesOnScreenOffOrKeyguard() {
        val events = listOf(
            RawUsageEvent("com.tencent.qqmusic", UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_000_000L),
            RawUsageEvent("com.tencent.qqmusic", UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_020_000L), // intra-app activity
            RawUsageEvent("com.tencent.mm", UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_100_000L),
            RawUsageEvent("com.tencent.mm", UsageEventReconstructor.EVENT_SCREEN_NON_INTERACTIVE, 1_160_000L),
            RawUsageEvent("com.spotify.music", UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_200_000L),
            RawUsageEvent("com.spotify.music", UsageEventReconstructor.EVENT_KEYGUARD_SHOWN, 1_230_000L),
            RawUsageEvent("com.apple.android.music", UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_300_000L),
            RawUsageEvent("com.apple.android.music", UsageEventReconstructor.EVENT_DEVICE_SHUTDOWN, 1_340_000L)
        )
        val out = UsageEventReconstructor.reconstruct(events)
        assertEquals(4, out.segments.size)
        assertEquals("android:com.tencent.qqmusic", out.segments[0].appKey)
        assertEquals(1000L, out.segments[0].startTs)
        assertEquals(1100L, out.segments[0].endTs)
        assertEquals("android:com.tencent.mm", out.segments[1].appKey)
        assertEquals(1100L, out.segments[1].startTs)
        assertEquals(1160L, out.segments[1].endTs)
        assertEquals("android:com.spotify.music", out.segments[2].appKey)
        assertEquals(1200L, out.segments[2].startTs)
        assertEquals(1230L, out.segments[2].endTs)
        assertEquals("android:com.apple.android.music", out.segments[3].appKey)
        assertEquals(1300L, out.segments[3].startTs)
        assertEquals(1340L, out.segments[3].endTs)
        assertNull(out.openPkg)
    }

    @Test
    fun filtersSubSecondJitterAndMiuiNoisePackages() {
        val events = listOf(
            RawUsageEvent("com.miui.home", UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_000_000L),
            RawUsageEvent("com.miui.home", UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_010_000L),
            RawUsageEvent("com.google.android.inputmethod.latin", UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_010_000L),
            RawUsageEvent("com.google.android.inputmethod.latin", UsageEventReconstructor.EVENT_ACTIVITY_STOPPED, 1_025_000L),
            RawUsageEvent("com.tencent.mm", UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_030_000L),
            RawUsageEvent("com.tencent.mm", UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_030_800L) // < 1s
        )
        val out = UsageEventReconstructor.reconstruct(events)
        assertTrue(out.segments.isEmpty())
    }

    @Test
    fun overlapRescanProducesDeterministicRemoteUidAndPreservesOpenSession() {
        val events = listOf(
            RawUsageEvent("com.tencent.qqmusic", UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 2_000_000L),
            RawUsageEvent("com.tencent.qqmusic", UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 2_050_000L),
            RawUsageEvent("com.spotify.music", UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 2_060_000L)
        )
        val pass1 = UsageEventReconstructor.reconstruct(events)
        assertEquals(1, pass1.segments.size)
        assertEquals("com.spotify.music", pass1.openPkg)
        assertEquals(2_060_000L, pass1.openStartMs)

        // Second pass re-reads overlapping events and continues open Spotify session
        val pass2 = UsageEventReconstructor.reconstruct(
            events = listOf(
                RawUsageEvent("com.tencent.qqmusic", UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 2_000_000L),
                RawUsageEvent("com.tencent.qqmusic", UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 2_050_000L),
                RawUsageEvent("com.spotify.music", UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 2_060_000L),
                RawUsageEvent("com.spotify.music", UsageEventReconstructor.EVENT_ACTIVITY_STOPPED, 2_120_000L)
            ),
            initialOpenPkg = pass1.openPkg,
            initialOpenStartMs = pass1.openStartMs
        )
        assertEquals(2, pass2.segments.size)
        assertEquals(pass1.segments[0].remoteUid, pass2.segments[0].remoteUid)
        assertEquals(2060L, pass2.segments[1].startTs)
        assertEquals(2120L, pass2.segments[1].endTs)
        assertNull(pass2.openPkg)
    }

    @Test
    fun lowercasesMixedCasePackageNameInAppKey() {
        val events = listOf(
            RawUsageEvent("com.Example.App", UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_000_000L),
            RawUsageEvent("com.Example.App", UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_010_000L)
        )
        val out = UsageEventReconstructor.reconstruct(events)
        assertEquals(1, out.segments.size)
        assertEquals("android:com.example.app", out.segments[0].appKey)
    }

    @Test
    fun keepsAppSessionOpenDuringMultiActivityTransitions() {
        val events = listOf(
            RawUsageEvent("com.example.reader", UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_000_000L, "MainActivity"),
            RawUsageEvent("com.example.reader", UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_010_000L, "DetailActivity"),
            RawUsageEvent("com.example.reader", UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_010_500L, "MainActivity"),
            RawUsageEvent("com.example.reader", UsageEventReconstructor.EVENT_ACTIVITY_STOPPED, 1_011_000L, "MainActivity"),
            RawUsageEvent("com.example.reader", UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_060_000L, "DetailActivity")
        )
        val out = UsageEventReconstructor.reconstruct(events)
        assertEquals(1, out.segments.size)
        assertEquals(1000L, out.segments[0].startTs)
        assertEquals(1060L, out.segments[0].endTs)
        assertNull(out.openPkg)
    }
}
