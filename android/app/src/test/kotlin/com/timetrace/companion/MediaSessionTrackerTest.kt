package com.timetrace.companion.media

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class MediaSessionTrackerTest {
    private val whitelist = setOf("com.tencent.qqmusic", "com.spotify.music")

    @Test
    fun ignoresNonWhitelistedAndSub10SecondPlays() {
        val tracker = MediaSessionTracker()

        // Non-whitelisted video app
        assertTrue(
            tracker.onTrackUpdate("com.ss.android.ugc.aweme", "Short", "Author", "", true, null, 100L, whitelist)
                .isEmpty()
        )
        assertTrue(tracker.flushAll(160L).isEmpty())

        // Whitelisted player, only 8s played
        assertTrue(
            tracker.onTrackUpdate("com.tencent.qqmusic", "晴天", "周杰伦", "叶惠美", true, null, 200L, whitelist)
                .isEmpty()
        )
        val emitted = tracker.onTrackUpdate("com.tencent.qqmusic", "七里香", "周杰伦", "七里香", true, null, 208L, whitelist)
        assertTrue(emitted.isEmpty())
    }

    @Test
    fun resumesWithinShortPauseAndSettlesAfter15Seconds() {
        val tracker = MediaSessionTracker()
        val cover1 = "5286f514e71b21cb21c17378fd9577f1.png"

        tracker.onTrackUpdate("com.tencent.qqmusic", "晴天", "周杰伦", "叶惠美", true, null, 1000L, whitelist)
        // Pause after 6s
        tracker.onTrackUpdate("com.tencent.qqmusic", "晴天", "周杰伦", "叶惠美", false, null, 1006L, whitelist)
        // Resume after 10s (< 15s) -> stays same session, late cover attached
        tracker.onTrackUpdate("com.tencent.qqmusic", "晴天", "周杰伦", "叶惠美", true, cover1, 1016L, whitelist)
        // Pause after 8 more seconds (total effective play = 14s >= 10s)
        tracker.onTrackUpdate("com.tencent.qqmusic", "晴天", "周杰伦", "叶惠美", false, null, 1024L, whitelist)

        // Tick at +10s paused -> not settled yet
        assertTrue(tracker.onTick(1034L).isEmpty())
        // Tick at +15s paused -> settled!
        val settled = tracker.onTick(1039L)
        assertEquals(1, settled.size)
        val play = settled[0]
        assertEquals("晴天", play.title)
        assertEquals("android:com.tencent.qqmusic", play.appKey)
        assertEquals(cover1, play.coverHash)
        assertEquals(1000L, play.startTs)
        assertEquals(1024L, play.endTs)
    }

    @Test
    fun trackSwitchEmitsPreviousPlay() {
        val tracker = MediaSessionTracker()
        tracker.onTrackUpdate("com.spotify.music", "Track A", "Artist A", "Album", true, null, 500L, whitelist)
        val emitted = tracker.onTrackUpdate("com.spotify.music", "Track B", "Artist B", "Album", true, null, 590L, whitelist)
        assertEquals(1, emitted.size)
        assertEquals("Track A", emitted[0].title)
        assertEquals(500L, emitted[0].startTs)
        assertEquals(590L, emitted[0].endTs)
    }

    @Test
    fun qqMusicLyricTickerWithNotificationTickerMergesIntoSinglePlay() {
        val tracker = MediaSessionTracker()
        val rawArtist = "Fall in the Dark (坠入黑暗)-Yana"
        val album = "マジコカタストロフィ - Digital Edition"
        val ticker = "Fall in the Dark (坠入黑暗)"
        val cover = "3918a412804af25537176463696e8367.jpg"

        assertTrue(tracker.onTrackUpdate("com.tencent.qqmusic", "Fall in the Dark - Yana", rawArtist, album, true, cover, 1000L, whitelist, 240_000L, ticker).isEmpty())
        assertTrue(tracker.onTrackUpdate("com.tencent.qqmusic", "词：ZUN", rawArtist, album, true, cover, 1020L, whitelist, 240_000L, ticker).isEmpty())
        assertTrue(tracker.onTrackUpdate("com.tencent.qqmusic", "曲：ShibayanRecords", rawArtist, album, true, cover, 1040L, whitelist, 240_000L, ticker).isEmpty())
        assertTrue(tracker.onTrackUpdate("com.tencent.qqmusic", "宵闇が創りだした", rawArtist, album, true, cover, 1060L, whitelist, 240_000L, ticker).isEmpty())

        val flushed = tracker.flushAll(1080L)
        assertEquals(1, flushed.size)
        assertEquals("Fall in the Dark (坠入黑暗)", flushed[0].title)
        assertEquals("Yana", flushed[0].artist)
        assertEquals(album, flushed[0].album)
        assertEquals(1000L, flushed[0].startTs)
        assertEquals(1080L, flushed[0].endTs)
    }

    @Test
    fun qqMusicLyricTickerWithoutNotificationTickerMergesIntoSinglePlay() {
        val tracker = MediaSessionTracker()
        val rawArtist = "Fall in the Dark (坠入黑暗)-Yana"
        val album = "マジコカタストロフィ - Digital Edition"

        assertTrue(tracker.onTrackUpdate("com.tencent.qqmusic", "Fall in the Dark - Yana", rawArtist, album, true, null, 2000L, whitelist, 240_000L, null).isEmpty())
        assertTrue(tracker.onTrackUpdate("com.tencent.qqmusic", "词：ZUN", rawArtist, album, true, null, 2020L, whitelist, 240_000L, null).isEmpty())
        assertTrue(tracker.onTrackUpdate("com.tencent.qqmusic", "曲：ShibayanRecords", rawArtist, album, true, null, 2040L, whitelist, 240_000L, null).isEmpty())
        assertTrue(tracker.onTrackUpdate("com.tencent.qqmusic", "宵闇が創りだした", rawArtist, album, true, null, 2060L, whitelist, 240_000L, null).isEmpty())

        val flushed = tracker.flushAll(2080L)
        assertEquals(1, flushed.size)
        assertEquals("Fall in the Dark (坠入黑暗)", flushed[0].title)
        assertEquals("Yana", flushed[0].artist)
        assertEquals(2000L, flushed[0].startTs)
        assertEquals(2080L, flushed[0].endTs)
    }

    @Test
    fun normalSameArtistSameAlbumStillSplitsTracks() {
        val tracker = MediaSessionTracker()
        tracker.onTrackUpdate("com.spotify.music", "Song One", "Yana", "Same Album", true, null, 3000L, whitelist, 180_000L, null)
        val emitted = tracker.onTrackUpdate("com.spotify.music", "Song Two", "Yana", "Same Album", true, null, 3060L, whitelist, 180_000L, null)
        assertEquals(1, emitted.size)
        assertEquals("Song One", emitted[0].title)
        assertEquals("Yana", emitted[0].artist)
        assertEquals(3000L, emitted[0].startTs)
        assertEquals(3060L, emitted[0].endTs)
    }

    @Test
    fun lowercasesMixedCasePackageNameInAppKey() {
        val tracker = MediaSessionTracker()
        val mixedPkg = "com.Example.Music"
        tracker.onTrackUpdate(mixedPkg, "Song", "Artist", "Album", true, null, 1000L, setOf(mixedPkg))
        val flushed = tracker.flushAll(1030L)
        assertEquals(1, flushed.size)
        assertEquals("android:com.example.music", flushed[0].appKey)
    }
}
