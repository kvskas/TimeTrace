package com.timetrace.companion.media

import android.app.Notification
import android.content.ComponentName
import android.content.Context
import android.graphics.drawable.Icon
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import com.timetrace.companion.TimeTraceApp
import com.timetrace.companion.data.db.MediaPlayEntity
import com.timetrace.companion.sync.RemoteNowPlayingPush
import com.timetrace.companion.usage.UsageAndSyncWorker
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.util.concurrent.ConcurrentHashMap

class TimeTraceNotificationListenerService : NotificationListenerService() {
    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val tracker = MediaSessionTracker()
    private val controllers = ConcurrentHashMap<String, Pair<MediaController, MediaController.Callback>>()
    private val notificationIcons = ConcurrentHashMap<String, Icon>()
    private val notificationTickers = ConcurrentHashMap<String, String>()
    private var mediaSessionManager: MediaSessionManager? = null
    private var tickJob: Job? = null
    private lateinit var coverResolver: CoverResolver
    @Volatile
    private var lastPushedNpKey: String? = null
    @Volatile
    private var lastPushedCoverHash: String? = null
    @Volatile
    private var lastNpPushMs: Long = 0L

    private val sessionsChangedListener =
        MediaSessionManager.OnActiveSessionsChangedListener { activeControllers ->
            syncControllers(activeControllers.orEmpty())
        }

    override fun onCreate() {
        super.onCreate()
        val app = applicationContext as TimeTraceApp
        coverResolver = CoverResolver(app, app.coverStore)
    }

    override fun onListenerConnected() {
        super.onListenerConnected()
        _isConnected.value = true
        val manager = getSystemService(Context.MEDIA_SESSION_SERVICE) as? MediaSessionManager
        mediaSessionManager = manager
        val component = ComponentName(this, TimeTraceNotificationListenerService::class.java)
        runCatching {
            manager?.addOnActiveSessionsChangedListener(sessionsChangedListener, component)
            val current = manager?.getActiveSessions(component).orEmpty()
            syncControllers(current)
        }
        startTicker()
    }

    override fun onListenerDisconnected() {
        _isConnected.value = false
        stopMonitoring()
        val nowSec = System.currentTimeMillis() / 1000L
        val flushed = tracker.flushAll(nowSec)
        serviceScope.launch { persistPlays(flushed) }
        _nowPlaying.value = null
        super.onListenerDisconnected()
    }

    override fun onDestroy() {
        stopMonitoring()
        val nowSec = System.currentTimeMillis() / 1000L
        val flushed = tracker.flushAll(nowSec)
        if (flushed.isNotEmpty()) {
            val app = applicationContext as TimeTraceApp
            CoroutineScope(Dispatchers.IO).launch {
                flushed.forEach { play ->
                    runCatching {
                        app.appMetadataHelper.ensureAppCached(play.packageName)
                        app.database.mediaPlayDao().insertIgnore(play.toEntity())
                    }
                }
            }
        }
        _isConnected.value = false
        _nowPlaying.value = null
        serviceScope.cancel()
        super.onDestroy()
    }

    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        if (sbn == null) return
        val pkg = sbn.packageName ?: return
        val app = applicationContext as TimeTraceApp
        val whitelist = app.preferences.current.musicWhitelist
        if (pkg !in whitelist) return

        val notification = sbn.notification ?: return
        val largeIcon = notification.getLargeIcon()
        if (largeIcon != null) {
            notificationIcons[pkg] = largeIcon
        }
        val ticker = notification.tickerText?.toString()?.trim()?.takeIf { it.isNotEmpty() }
        val prevTicker = if (ticker != null) {
            notificationTickers.put(pkg, ticker)
        } else {
            notificationTickers[pkg]
        }

        // If tickerText updated for an active controller, immediately re-normalize the ongoing track.
        val activeEntry = controllers[pkg]
        if (activeEntry != null) {
            if (ticker != null && ticker != prevTicker) {
                handleControllerUpdate(activeEntry.first, activeEntry.first.playbackState, activeEntry.first.metadata)
            }
            return
        }

        // Fallback for non-standard players that post media notifications without firing session callbacks.
        val isMediaStyle = notification.category == Notification.CATEGORY_TRANSPORT ||
            notification.extras?.containsKey(Notification.EXTRA_MEDIA_SESSION) == true
        if (!isMediaStyle) return

        val title = notification.extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString()?.trim().orEmpty()
        val text = notification.extras?.getCharSequence(Notification.EXTRA_TEXT)?.toString()?.trim().orEmpty()
        if (title.isEmpty()) return

        serviceScope.launch {
            val coverHash = coverResolver.resolveCoverHash(
                metadata = null,
                notificationLargeIcon = notificationIcons[pkg],
                allowHttpsCoverFetch = app.preferences.current.allowHttpsCoverFetch
            )
            val nowSec = System.currentTimeMillis() / 1000L
            val emitted = tracker.onTrackUpdate(
                packageName = pkg,
                title = title,
                artist = text,
                album = "",
                isPlaying = true,
                coverHash = coverHash,
                nowSec = nowSec,
                whitelist = app.preferences.current.musicWhitelist
            )
            persistPlays(emitted)
            val current = tracker.currentNowPlaying()
            _nowPlaying.value = current
            pushNowPlayingToPcIfPossible(current, forceHeartbeat = false)
        }
    }

    private fun startTicker() {
        tickJob?.cancel()
        tickJob = serviceScope.launch {
            while (isActive) {
                delay(5_000L)
                val nowSec = System.currentTimeMillis() / 1000L
                val emitted = tracker.onTick(nowSec)
                if (emitted.isNotEmpty()) {
                    persistPlays(emitted)
                }
                val current = tracker.currentNowPlaying()
                _nowPlaying.value = current
                pushNowPlayingToPcIfPossible(current, forceHeartbeat = true)
            }
        }
    }

    private fun stopMonitoring() {
        tickJob?.cancel()
        tickJob = null
        runCatching {
            mediaSessionManager?.removeOnActiveSessionsChangedListener(sessionsChangedListener)
        }
        controllers.values.forEach { (controller, callback) ->
            runCatching { controller.unregisterCallback(callback) }
        }
        controllers.clear()
    }

    private fun syncControllers(activeControllers: List<MediaController>) {
        val activePkgs = activeControllers.mapNotNull { it.packageName }.toSet()
        val nowSec = System.currentTimeMillis() / 1000L

        // Unregister stale controllers
        val staleKeys = controllers.keys.filter { it !in activePkgs }
        for (pkg in staleKeys) {
            controllers.remove(pkg)?.let { (controller, callback) ->
                runCatching { controller.unregisterCallback(callback) }
            }
            val emitted = tracker.onSessionRemoved(pkg, nowSec)
            if (emitted != null) {
                serviceScope.launch { persistPlays(listOf(emitted)) }
            }
        }

        // Register new controllers
        for (controller in activeControllers) {
            val pkg = controller.packageName ?: continue
            val existing = controllers[pkg]
            if (existing != null && existing.first.sessionToken == controller.sessionToken) {
                continue
            }
            if (existing != null) {
                runCatching { existing.first.unregisterCallback(existing.second) }
                controllers.remove(pkg)
            }

            val callback = object : MediaController.Callback() {
                override fun onPlaybackStateChanged(state: PlaybackState?) {
                    handleControllerUpdate(controller, state, controller.metadata)
                }

                override fun onMetadataChanged(metadata: MediaMetadata?) {
                    handleControllerUpdate(controller, controller.playbackState, metadata)
                }

                override fun onSessionDestroyed() {
                    controllers.remove(pkg)
                    val destroyedSec = System.currentTimeMillis() / 1000L
                    val emitted = tracker.onSessionRemoved(pkg, destroyedSec)
                    serviceScope.launch {
                        if (emitted != null) persistPlays(listOf(emitted))
                        _nowPlaying.value = tracker.currentNowPlaying()
                    }
                }
            }
            runCatching {
                controller.registerCallback(callback)
                controllers[pkg] = controller to callback
                handleControllerUpdate(controller, controller.playbackState, controller.metadata)
            }
        }
    }

    private fun handleControllerUpdate(
        controller: MediaController,
        playbackState: PlaybackState?,
        metadata: MediaMetadata?
    ) {
        val pkg = controller.packageName ?: return
        val app = applicationContext as TimeTraceApp
        val whitelist = app.preferences.current.musicWhitelist
        if (pkg !in whitelist) {
            val nowSec = System.currentTimeMillis() / 1000L
            val removed = tracker.onSessionRemoved(pkg, nowSec)
            if (removed != null) {
                serviceScope.launch {
                    persistPlays(listOf(removed))
                    _nowPlaying.value = tracker.currentNowPlaying()
                }
            }
            return
        }

        val meta = metadata ?: return
        val title = meta.getString(MediaMetadata.METADATA_KEY_TITLE)
            ?: meta.getString(MediaMetadata.METADATA_KEY_DISPLAY_TITLE)
            ?: return
        val artist = meta.getString(MediaMetadata.METADATA_KEY_ARTIST)
            ?: meta.getString(MediaMetadata.METADATA_KEY_ALBUM_ARTIST)
            ?: meta.getString(MediaMetadata.METADATA_KEY_DISPLAY_SUBTITLE)
            ?: ""
        val album = meta.getString(MediaMetadata.METADATA_KEY_ALBUM)
            ?: meta.getString(MediaMetadata.METADATA_KEY_DISPLAY_DESCRIPTION)
            ?: ""
        val durationMs = meta.getLong(MediaMetadata.METADATA_KEY_DURATION).coerceAtLeast(0L)
        val tickerText = notificationTickers[pkg]
        val isPlaying = playbackState?.state == PlaybackState.STATE_PLAYING
        val nowSec = System.currentTimeMillis() / 1000L

        serviceScope.launch {
            val coverHash = coverResolver.resolveCoverHash(
                metadata = metadata,
                notificationLargeIcon = notificationIcons[pkg],
                allowHttpsCoverFetch = app.preferences.current.allowHttpsCoverFetch
            )
            val emitted = tracker.onTrackUpdate(
                packageName = pkg,
                title = title,
                artist = artist,
                album = album,
                isPlaying = isPlaying,
                coverHash = coverHash,
                nowSec = nowSec,
                whitelist = app.preferences.current.musicWhitelist,
                durationMs = durationMs,
                tickerText = tickerText
            )
            persistPlays(emitted)
            val current = tracker.currentNowPlaying()
            _nowPlaying.value = current
            pushNowPlayingToPcIfPossible(current, forceHeartbeat = false)
        }
    }

    private suspend fun pushNowPlayingToPcIfPossible(
        state: NowPlayingState?,
        forceHeartbeat: Boolean
    ) {
        val app = applicationContext as TimeTraceApp
        val prefs = app.preferences.current
        if (!prefs.isPaired || !UsageAndSyncWorker.isWifiConnected(app)) return
        val host = prefs.pairedHost ?: return
        val token = prefs.pairedToken ?: return
        val nowMs = System.currentTimeMillis()

        val key = if (state != null && state.isPlaying && state.title.isNotBlank()) {
            "${state.packageName}|${state.title}|${state.artist}|${state.coverHash.orEmpty()}|1"
        } else {
            "idle"
        }
        val stateChanged = key != lastPushedNpKey
        val heartbeatDue = forceHeartbeat && state?.isPlaying == true && (nowMs - lastNpPushMs >= 20_000L)
        if (!stateChanged && !heartbeatDue) return
        if (key == "idle" && lastPushedNpKey == null) {
            lastPushedNpKey = "idle"
            return
        }

        val includeCoverBytes = state?.isPlaying == true &&
            !state.coverHash.isNullOrBlank() &&
            state.coverHash != lastPushedCoverHash
        val coverB64 = if (includeCoverBytes) app.coverStore.readCoverBase64(state!!.coverHash) else null

        val push = if (state != null && state.isPlaying && state.title.isNotBlank()) {
            RemoteNowPlayingPush(
                deviceId = prefs.deviceId,
                deviceName = prefs.deviceName,
                packageName = state.packageName,
                appName = app.appMetadataHelper.resolveLabelSync(state.packageName),
                title = state.title,
                artist = state.artist,
                album = state.album,
                isPlaying = true,
                coverHash = state.coverHash,
                coverBase64 = coverB64,
                startedAtTs = state.startedAtTs
            )
        } else {
            RemoteNowPlayingPush(
                deviceId = prefs.deviceId,
                deviceName = prefs.deviceName,
                packageName = "",
                appName = "",
                title = "",
                artist = "",
                album = "",
                isPlaying = false
            )
        }

        val res = app.syncClient.pushNowPlaying(host, prefs.pairedPort, token, push)
        if (res.isSuccess) {
            lastPushedNpKey = key
            lastNpPushMs = nowMs
            if (state?.isPlaying == true && !state.coverHash.isNullOrBlank()) {
                lastPushedCoverHash = state.coverHash
            } else if (key == "idle") {
                lastPushedCoverHash = null
            }
        }
    }

    private suspend fun persistPlays(plays: List<CompletedMediaPlay>) {
        if (plays.isEmpty()) return
        val app = applicationContext as TimeTraceApp
        val dao = app.database.mediaPlayDao()
        var insertedAny = false
        for (play in plays) {
            runCatching {
                app.appMetadataHelper.ensureAppCached(play.packageName)
                val reusableCover = resolveReusableCover(dao, app, play)
                val entity = play.toEntity().copy(coverHash = reusableCover ?: play.coverHash)
                val rowId = dao.insertIgnore(entity)
                if (rowId != -1L) insertedAny = true
            }
        }
        if (insertedAny && app.preferences.current.isPaired && UsageAndSyncWorker.isWifiConnected(app)) {
            serviceScope.launch {
                runCatching { app.syncManager.syncIncremental(auto = true) }
            }
        }
    }

    private suspend fun resolveReusableCover(
        dao: com.timetrace.companion.data.db.MediaPlayDao,
        app: TimeTraceApp,
        play: CompletedMediaPlay
    ): String? {
        if (play.album.isNotBlank() && play.artist.isNotBlank()) {
            val byAlbum = dao.findCoverByAlbumAndArtist(play.album, play.artist)
            if (!byAlbum.isNullOrBlank() && app.coverStore.getCoverFile(byAlbum) != null) {
                return byAlbum
            }
        }
        if (play.title.isNotBlank() && play.artist.isNotBlank()) {
            val byTitle = dao.findCoverByTitleAndArtist(play.title, play.artist)
            if (!byTitle.isNullOrBlank() && app.coverStore.getCoverFile(byTitle) != null) {
                return byTitle
            }
        }
        return null
    }

    private fun CompletedMediaPlay.toEntity(): MediaPlayEntity = MediaPlayEntity(
        remoteUid = remoteUid,
        appKey = appKey,
        sourceAppId = sourceAppId,
        title = title,
        artist = artist,
        album = album,
        coverHash = coverHash,
        startTs = startTs,
        endTs = endTs,
        syncedAtTs = null
    )

    companion object {
        private val _nowPlaying = MutableStateFlow<NowPlayingState?>(null)
        val nowPlaying: StateFlow<NowPlayingState?> = _nowPlaying.asStateFlow()

        private val _isConnected = MutableStateFlow(false)
        val isConnected: StateFlow<Boolean> = _isConnected.asStateFlow()
    }
}
