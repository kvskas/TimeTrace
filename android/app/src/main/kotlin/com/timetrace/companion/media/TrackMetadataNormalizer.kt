package com.timetrace.companion.media

data class NormalizedTrack(
    val title: String,
    val artist: String,
    val album: String,
    val isLyricMode: Boolean
)

data class ActiveTrackContext(
    val title: String,
    val artist: String,
    val rawArtist: String,
    val album: String,
    val durationMs: Long,
    val isLyricMode: Boolean
)

/**
 * Normalizes player metadata when Chinese music apps (e.g. QQ Music, NetEase Cloud Music)
 * overwrite `METADATA_KEY_TITLE` with scrolling Bluetooth/status-bar lyrics while putting
 * the constant `"<SongTitle>-<Artist>"` string in `METADATA_KEY_ARTIST`.
 */
object TrackMetadataNormalizer {
    val LYRIC_TICKER_PACKAGES: Set<String> = setOf(
        "com.tencent.qqmusic",
        "com.netease.cloudmusic",
        "com.kugou.android",
        "com.kuwo.player",
        "com.luna.music",
        "com.miui.player"
    )

    private val CREDIT_LINE_REGEX = Regex(
        """^(词|作词|曲|作曲|编曲|演唱|歌手|制作人?|混音|和声|吉他|贝斯|鼓|原唱|翻唱|录音|母带|监制|出品|Lyrics?|Composed|Arranged)\s*[:：]""",
        RegexOption.IGNORE_CASE
    )

    fun normalize(
        packageName: String,
        rawTitle: String,
        rawArtist: String,
        rawAlbum: String,
        durationMs: Long = 0L,
        tickerText: String? = null,
        activeContext: ActiveTrackContext? = null
    ): NormalizedTrack {
        val cleanTitle = rawTitle.trim()
        val cleanArtist = rawArtist.trim()
        val cleanAlbum = rawAlbum.trim()
        val cleanTicker = tickerText?.trim()?.takeIf { it.isNotEmpty() }

        // Rule 1: Ticker-verified compound split (exact match, works immediately at second 0).
        if (cleanTicker != null && cleanArtist.startsWith(cleanTicker, ignoreCase = true)) {
            val remainder = cleanArtist.substring(cleanTicker.length).trimStart()
            if (remainder.startsWith("-")) {
                val singer = remainder.substring(1).trim()
                if (singer.isNotEmpty()) {
                    return NormalizedTrack(
                        title = cleanTicker,
                        artist = singer,
                        album = cleanAlbum,
                        isLyricMode = true
                    )
                }
            }
        }

        // Rule 2: Fallback for known lyric-ticker players when tickerText is missing/late.
        if (packageName in LYRIC_TICKER_PACKAGES) {
            val split = splitCompoundTitleArtist(cleanArtist)
            if (split != null) {
                val (songTitle, singer) = split
                val isCreditLine = CREDIT_LINE_REGEX.containsMatchIn(cleanTitle)
                val matchesTitleDashSinger =
                    cleanTitle.endsWith(" - $singer", ignoreCase = true) ||
                        cleanTitle.endsWith("-$singer", ignoreCase = true)
                val matchesActiveSameSong = activeContext != null &&
                    activeContext.rawArtist == cleanArtist &&
                    cleanAlbum.isNotEmpty() &&
                    activeContext.album == cleanAlbum &&
                    (activeContext.isLyricMode || (durationMs > 0L && activeContext.durationMs == durationMs))

                if (isCreditLine || matchesTitleDashSinger || matchesActiveSameSong) {
                    return NormalizedTrack(
                        title = songTitle,
                        artist = singer,
                        album = cleanAlbum,
                        isLyricMode = true
                    )
                }
            }
        }

        return NormalizedTrack(
            title = cleanTitle,
            artist = cleanArtist,
            album = cleanAlbum,
            isLyricMode = false
        )
    }

    private fun splitCompoundTitleArtist(rawArtist: String): Pair<String, String>? {
        val idx = rawArtist.lastIndexOf('-')
        if (idx <= 0 || idx >= rawArtist.length - 1) return null
        val left = rawArtist.substring(0, idx).trim()
        val right = rawArtist.substring(idx + 1).trim()
        if (left.isEmpty() || right.isEmpty()) return null
        return left to right
    }
}
