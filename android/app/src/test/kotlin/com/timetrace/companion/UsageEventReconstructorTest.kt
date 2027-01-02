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

    @Test
    fun mergesIntraAppPausedBeforeResumedTransitions() {
        val qq = "com.tencent.mobileqq"
        val events = listOf(
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_000_000L, "SplashActivity"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_029_000L, "SplashActivity"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_029_080L, "ChatActivity"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_STOPPED, 1_029_500L, "SplashActivity"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_042_000L, "ChatActivity"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_042_600L, "GalleryActivity"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_069_000L, "GalleryActivity")
        )
        val out = UsageEventReconstructor.reconstruct(events)
        assertEquals(1, out.segments.size)
        assertEquals("android:com.tencent.mobileqq", out.segments[0].appKey)
        assertEquals(1000L, out.segments[0].startTs)
        assertEquals(1069L, out.segments[0].endTs)
        assertNull(out.openPkg)
    }

    @Test
    fun doesNotCloseSameClassActivityOnDelayedStopped() {
        val qq = "com.tencent.mobileqq"
        val events = listOf(
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_000_000L, "ChatActivity"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_010_000L, "ChatActivity"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_010_080L, "ChatActivity"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_STOPPED, 1_010_500L, "ChatActivity"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_040_000L, "ChatActivity")
        )
        val out = UsageEventReconstructor.reconstruct(events)
        assertEquals(1, out.segments.size)
        assertEquals(1000L, out.segments[0].startTs)
        assertEquals(1040L, out.segments[0].endTs)
        assertNull(out.openPkg)
    }

    @Test
    fun doesNotMergeAcrossScreenOffOrOtherAppOrLongGap() {
        val qq = "com.tencent.mobileqq"
        val wx = "com.tencent.mm"

        // Screen off breaks merge
        val screenOffEvents = listOf(
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_000_000L, "Main"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_010_000L, "Main"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_SCREEN_NON_INTERACTIVE, 1_010_200L),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_010_500L, "Main"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_020_000L, "Main")
        )
        val screenOffOut = UsageEventReconstructor.reconstruct(screenOffEvents)
        assertEquals(2, screenOffOut.segments.size)
        assertEquals(1000L, screenOffOut.segments[0].startTs)
        assertEquals(1010L, screenOffOut.segments[0].endTs)
        assertEquals(1010L, screenOffOut.segments[1].startTs)
        assertEquals(1020L, screenOffOut.segments[1].endTs)

        // Switching to another real app breaks merge
        val otherAppEvents = listOf(
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_000_000L, "Main"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_010_000L, "Main"),
            RawUsageEvent(wx, UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_010_200L, "Launcher"),
            RawUsageEvent(wx, UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_011_500L, "Launcher"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_011_800L, "Main"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_020_000L, "Main")
        )
        val otherAppOut = UsageEventReconstructor.reconstruct(otherAppEvents)
        assertEquals(3, otherAppOut.segments.size)
        assertEquals("android:com.tencent.mobileqq", otherAppOut.segments[0].appKey)
        assertEquals("android:com.tencent.mm", otherAppOut.segments[1].appKey)
        assertEquals("android:com.tencent.mobileqq", otherAppOut.segments[2].appKey)

        // Gap > INTRA_APP_TRANSITION_GAP_MS breaks merge
        val longGapEvents = listOf(
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_000_000L, "Main"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_010_000L, "Main"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_013_000L, "Chat"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_020_000L, "Chat")
        )
        val longGapOut = UsageEventReconstructor.reconstruct(longGapEvents)
        assertEquals(2, longGapOut.segments.size)
        assertEquals(1000L, longGapOut.segments[0].startTs)
        assertEquals(1010L, longGapOut.segments[0].endTs)
        assertEquals(1013L, longGapOut.segments[1].startTs)
        assertEquals(1020L, longGapOut.segments[1].endTs)
    }

    @Test
    fun mergesBriefIgnoredOverlayAndHoldsPendingNearNowMs() {
        val qq = "com.tencent.mobileqq"
        val overlayEvents = listOf(
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_000_000L, "Chat"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_010_000L, "Chat"),
            RawUsageEvent("com.android.systemui", UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_010_100L, "Shade"),
            RawUsageEvent("com.android.systemui", UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_010_900L, "Shade"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 1_011_000L, "Chat"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 1_030_000L, "Chat")
        )
        val overlayOut = UsageEventReconstructor.reconstruct(overlayEvents)
        assertEquals(1, overlayOut.segments.size)
        assertEquals(1000L, overlayOut.segments[0].startTs)
        assertEquals(1030L, overlayOut.segments[0].endTs)

        // Pass 1 stops right after PAUSED(Splash) within INTRA_APP_TRANSITION_GAP_MS of nowMs
        val pass1Events = listOf(
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 2_000_000L, "Splash"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 2_020_000L, "Splash")
        )
        val pass1 = UsageEventReconstructor.reconstruct(pass1Events, nowMs = 2_020_200L)
        assertTrue(pass1.segments.isEmpty())
        assertEquals(qq, pass1.openPkg)
        assertEquals(2_000_000L, pass1.openStartMs)

        // Pass 2 re-reads overlap plus RESUMED(Chat) 80ms later -> emits one continuous segment
        val pass2Events = pass1Events + listOf(
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_RESUMED, 2_020_080L, "Chat"),
            RawUsageEvent(qq, UsageEventReconstructor.EVENT_ACTIVITY_PAUSED, 2_050_000L, "Chat")
        )
        val pass2 = UsageEventReconstructor.reconstruct(
            events = pass2Events,
            initialOpenPkg = pass1.openPkg,
            initialOpenStartMs = pass1.openStartMs,
            nowMs = 2_060_000L
        )
        assertEquals(1, pass2.segments.size)
        assertEquals(2000L, pass2.segments[0].startTs)
        assertEquals(2050L, pass2.segments[0].endTs)
        assertNull(pass2.openPkg)
    }
}
