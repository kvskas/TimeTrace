package com.timetrace.companion.media

import kotlin.math.max

data class CompletedMediaPlay(
    val remoteUid: String,
    val packageName: String,
    val appKey: String,
    val sourceAppId: String,
    val title: String,
    val artist: String,
    val album: String,
    val coverHash: String?,
    val startTs: Long,
    val endTs: Long
)

data class NowPlayingState(
    val packageName: String,
    val title: String,
    val artist: String,
    val album: String,
    val coverHash: String?,
    val isPlaying: Boolean,
    val startedAtTs: Long
)

/**
 * Pure Kotlin track-change and pause-settlement state machine.
 * - Tracks only whitelisted packages.
 * - Emits a play record only when accumulated effective play duration >= 10s.
 * - Short pauses (< 15s) resume the same play session; pauses >= 15s settle it.
 */
class MediaSessionTracker {
    private data class ActiveSession(
        val packageName: String,
        var title: String,
        var artist: String,
        var rawArtist: String,
        val album: String,
        var durationMs: Long,
        var isLyricMode: Boolean,
        var coverHash: String?,
        val sessionStartSec: Long,
        var lastPlayingSec: Long,
        var accumulatedPlaySec: Long,
        var isPlaying: Boolean,
        var pausedAtSec: Long?
    ) {
        fun matches(pkg: String, t: String, a: String, al: String): Boolean =
            packageName == pkg && title == t && artist == a && album == al

        fun toContext(): ActiveTrackContext = ActiveTrackContext(
            title = title,
            artist = artist,
            rawArtist = rawArtist,
            album = album,
            durationMs = durationMs,
            isLyricMode = isLyricMode
        )
    }

    private val sessions = LinkedHashMap<String, ActiveSession>()

    @Synchronized
    fun onTrackUpdate(
        packageName: String,
        title: String,
        artist: String,
        album: String,
        isPlaying: Boolean,
        coverHash: String?,
        nowSec: Long,
        whitelist: Set<String>,
        durationMs: Long = 0L,
        tickerText: String? = null
    ): List<CompletedMediaPlay> {
        val cleanPkg = packageName.trim()
        val rawTitle = title.trim()
        val rawArtist = artist.trim()
        val rawAlbum = album.trim()
        val cleanCover = coverHash?.trim()?.takeIf { it.isNotEmpty() }

        if (cleanPkg !in whitelist) {
            // If removed from whitelist while active, finalize any existing session cleanly.
            val removed = onSessionRemoved(cleanPkg, nowSec)
            return if (removed != null) listOf(removed) else emptyList()
        }
        if (rawTitle.isEmpty()) {
            return emptyList()
        }

        val existing = sessions[cleanPkg]
        val normalized = TrackMetadataNormalizer.normalize(
            packageName = cleanPkg,
            rawTitle = rawTitle,
            rawArtist = rawArtist,
            rawAlbum = rawAlbum,
            durationMs = durationMs,
            tickerText = tickerText,
            activeContext = existing?.toContext()
        )
        val cleanTitle = normalized.title
        val cleanArtist = normalized.artist
        val cleanAlbum = normalized.album

        val emitted = mutableListOf<CompletedMediaPlay>()

        // Late ticker/lyric-mode upgrade for the exact same ongoing song: mutate session in-place.
        val isSameRawLyricSong = existing != null &&
            normalized.isLyricMode &&
            existing.rawArtist == rawArtist &&
            existing.album == cleanAlbum &&
            rawArtist.isNotEmpty()

        if (existing != null && (existing.matches(cleanPkg, cleanTitle, cleanArtist, cleanAlbum) || isSameRawLyricSong)) {
            if (isSameRawLyricSong && (existing.title != cleanTitle || existing.artist != cleanArtist)) {
                existing.title = cleanTitle
                existing.artist = cleanArtist
                existing.isLyricMode = true
            }
            if (durationMs > 0L) {
                existing.durationMs = durationMs
            }
            if (cleanCover != null) {
                existing.coverHash = cleanCover
            }

            if (existing.isPlaying) {
                existing.accumulatedPlaySec += max(0L, nowSec - existing.lastPlayingSec)
                existing.lastPlayingSec = max(existing.lastPlayingSec, nowSec)
                if (!isPlaying) {
                    existing.isPlaying = false
                    existing.pausedAtSec = nowSec
                }
            } else {
                val pausedAt = existing.pausedAtSec ?: existing.lastPlayingSec
                if (isPlaying) {
                    if (nowSec - pausedAt >= PAUSE_SETTLE_SECONDS) {
                        sessions.remove(cleanPkg)
                        finalizeSession(existing)?.let { emitted.add(it) }
                        sessions[cleanPkg] = ActiveSession(
                            packageName = cleanPkg,
                            title = cleanTitle,
                            artist = cleanArtist,
                            rawArtist = rawArtist,
                            album = cleanAlbum,
                            durationMs = durationMs,
                            isLyricMode = normalized.isLyricMode,
                            coverHash = cleanCover ?: existing.coverHash,
                            sessionStartSec = nowSec,
                            lastPlayingSec = nowSec,
                            accumulatedPlaySec = 0L,
                            isPlaying = true,
                            pausedAtSec = null
                        )
                    } else {
                        // Resume within short pause window.
                        existing.isPlaying = true
                        existing.pausedAtSec = null
                        existing.lastPlayingSec = nowSec
                    }
                } else if (nowSec - pausedAt >= PAUSE_SETTLE_SECONDS) {
                    sessions.remove(cleanPkg)
                    finalizeSession(existing)?.let { emitted.add(it) }
                }
            }
            return emitted
        }

        // Different track on the same package: finalize previous session first.
        if (existing != null) {
            if (existing.isPlaying) {
                existing.accumulatedPlaySec += max(0L, nowSec - existing.lastPlayingSec)
                existing.lastPlayingSec = max(existing.lastPlayingSec, nowSec)
            }
            sessions.remove(cleanPkg)
            finalizeSession(existing)?.let { emitted.add(it) }
        }

        if (isPlaying) {
            sessions[cleanPkg] = ActiveSession(
                packageName = cleanPkg,
                title = cleanTitle,
                artist = cleanArtist,
                rawArtist = rawArtist,
                album = cleanAlbum,
                durationMs = durationMs,
                isLyricMode = normalized.isLyricMode,
                coverHash = cleanCover,
                sessionStartSec = nowSec,
                lastPlayingSec = nowSec,
                accumulatedPlaySec = 0L,
                isPlaying = true,
                pausedAtSec = null
            )
        }
        return emitted
    }

    @Synchronized
    fun onTick(nowSec: Long): List<CompletedMediaPlay> {
        val emitted = mutableListOf<CompletedMediaPlay>()
        val iterator = sessions.entries.iterator()
        while (iterator.hasNext()) {
            val session = iterator.next().value
            if (!session.isPlaying) {
                val pausedAt = session.pausedAtSec ?: session.lastPlayingSec
                if (nowSec - pausedAt >= PAUSE_SETTLE_SECONDS) {
                    iterator.remove()
                    finalizeSession(session)?.let { emitted.add(it) }
                }
            }
        }
        return emitted
    }

    @Synchronized
    fun onSessionRemoved(packageName: String, nowSec: Long): CompletedMediaPlay? {
        val session = sessions.remove(packageName) ?: return null
        if (session.isPlaying) {
            session.accumulatedPlaySec += max(0L, nowSec - session.lastPlayingSec)
            session.lastPlayingSec = max(session.lastPlayingSec, nowSec)
        }
        return finalizeSession(session)
    }

    @Synchronized
    fun flushAll(nowSec: Long): List<CompletedMediaPlay> {
        val emitted = mutableListOf<CompletedMediaPlay>()
        val snapshot = sessions.values.toList()
        sessions.clear()
        for (session in snapshot) {
            if (session.isPlaying) {
                session.accumulatedPlaySec += max(0L, nowSec - session.lastPlayingSec)
                session.lastPlayingSec = max(session.lastPlayingSec, nowSec)
            }
            finalizeSession(session)?.let { emitted.add(it) }
        }
        return emitted
    }

    @Synchronized
    fun currentNowPlaying(): NowPlayingState? {
        val active = sessions.values
            .sortedWith(compareByDescending<ActiveSession> { it.isPlaying }.thenByDescending { it.lastPlayingSec })
            .firstOrNull() ?: return null
        return NowPlayingState(
            packageName = active.packageName,
            title = active.title,
            artist = active.artist,
            album = active.album,
            coverHash = active.coverHash,
            isPlaying = active.isPlaying,
            startedAtTs = active.sessionStartSec
        )
    }

    private fun finalizeSession(session: ActiveSession): CompletedMediaPlay? {
        val endSec = session.lastPlayingSec
        val startSec = session.sessionStartSec
        if (session.accumulatedPlaySec < MIN_PLAY_SECONDS) return null
        if (endSec - startSec < MIN_PLAY_SECONDS) return null
        val suffix = CoverHash.shortHash("${session.packageName}|${session.title}|${session.artist}")
        return CompletedMediaPlay(
            remoteUid = "m_${startSec}_${endSec}_$suffix",
            packageName = session.packageName,
            appKey = "android:${session.packageName.trim().lowercase(java.util.Locale.ROOT)}",
            sourceAppId = session.packageName,
            title = session.title,
            artist = session.artist,
            album = session.album,
            coverHash = session.coverHash,
            startTs = startSec,
            endTs = endSec
        )
    }

    companion object {
        const val MIN_PLAY_SECONDS = 10L
        const val PAUSE_SETTLE_SECONDS = 15L
    }
}
