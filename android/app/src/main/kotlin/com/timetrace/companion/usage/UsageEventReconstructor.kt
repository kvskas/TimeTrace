package com.timetrace.companion.usage

import com.timetrace.companion.media.CoverHash

data class RawUsageEvent(
    val packageName: String,
    val eventType: Int,
    val timestampMs: Long,
    val className: String = ""
)

data class ReconstructedSegment(
    val remoteUid: String,
    val packageName: String,
    val appKey: String,
    val startTs: Long,
    val endTs: Long
)

data class ReconstructOutput(
    val segments: List<ReconstructedSegment>,
    val openPkg: String?,
    val openStartMs: Long,
    val maxEventTsMs: Long
)

/**
 * Pure Kotlin `UsageStatsManager.queryEvents()` interval reconstructor.
 * - Opens on ACTIVITY_RESUMED (keeps existing start if same package resumes again).
 * - Closes on ACTIVITY_PAUSED, ACTIVITY_STOPPED, SCREEN_NON_INTERACTIVE, KEYGUARD_SHOWN, DEVICE_SHUTDOWN.
 * - Discards segments shorter than 1 second and default MIUI/Android system noise packages.
 * - Merges intra-app Activity transitions (`PAUSED` shortly before `RESUMED` within [INTRA_APP_TRANSITION_GAP_MS])
 *   and ignores delayed `STOPPED` events corresponding to a recently paused Activity.
 */
object UsageEventReconstructor {
    const val EVENT_ACTIVITY_RESUMED = 1
    const val EVENT_ACTIVITY_PAUSED = 2
    const val EVENT_SCREEN_NON_INTERACTIVE = 16
    const val EVENT_KEYGUARD_SHOWN = 17
    const val EVENT_ACTIVITY_STOPPED = 23
    const val EVENT_DEVICE_SHUTDOWN = 26

    const val INTRA_APP_TRANSITION_GAP_MS = 2_000L
    private const val STOPPED_AFTER_PAUSE_WINDOW_MS = 5_000L

    val DEFAULT_IGNORED_PACKAGES: Set<String> = setOf(
        "com.miui.home",
        "com.android.systemui",
        "com.lbe.security.miui",
        "com.miui.securitycenter",
        "com.android.settings",
        "com.sohu.inputmethod.sogou.xiaomi",
        "com.baidu.input_mi",
        "com.iflytek.inputmethod.miui",
        "com.android.permissioncontroller",
        "com.google.android.permissioncontroller"
    )

    fun isIgnoredPackage(packageName: String, extraIgnored: Set<String> = emptySet()): Boolean {
        if (packageName.isBlank()) return true
        if (packageName in DEFAULT_IGNORED_PACKAGES || packageName in extraIgnored) return true
        if (packageName.startsWith("com.google.android.inputmethod.")) return true
        return false
    }

    fun reconstruct(
        events: List<RawUsageEvent>,
        initialOpenPkg: String? = null,
        initialOpenStartMs: Long = 0L,
        extraIgnoredPackages: Set<String> = emptySet(),
        nowMs: Long? = null
    ): ReconstructOutput {
        val sorted = events.sortedBy { it.timestampMs }
        var openPkg: String? = initialOpenPkg?.takeIf { it.isNotBlank() && initialOpenStartMs > 0L }
        var openStartMs: Long = if (openPkg != null) initialOpenStartMs else 0L
        var maxTsMs = if (openPkg != null) openStartMs else 0L
        val activeComponents = LinkedHashSet<String>()

        // Pending closed non-ignored segment held briefly to merge intra-app transitions.
        var pendingPkg: String? = null
        var pendingStartMs = 0L
        var pendingEndMs = 0L

        // Recent pause timestamp per "$pkg/$cls" so delayed STOPPED events won't close resumed instances.
        val lastPausedAtMs = HashMap<String, Long>()

        val segments = mutableListOf<ReconstructedSegment>()

        fun emitIfValid(pkg: String, startMs: Long, endMs: Long) {
            if (isIgnoredPackage(pkg, extraIgnoredPackages)) return
            if (endMs <= startMs) return
            val startTs = startMs / 1000L
            val endTs = endMs / 1000L
            if (endTs - startTs < 1L) return
            val uid = "u_${startTs}_${endTs}_${CoverHash.shortHash(pkg)}"
            segments.add(
                ReconstructedSegment(
                    remoteUid = uid,
                    packageName = pkg,
                    appKey = "android:${pkg.trim().lowercase(java.util.Locale.ROOT)}",
                    startTs = startTs,
                    endTs = endTs
                )
            )
        }

        fun flushPending() {
            val pkg = pendingPkg ?: return
            emitIfValid(pkg, pendingStartMs, pendingEndMs)
            pendingPkg = null
            pendingStartMs = 0L
            pendingEndMs = 0L
        }

        fun closeOpenToPending(endMs: Long) {
            val pkg = openPkg ?: return
            val startMs = openStartMs
            openPkg = null
            openStartMs = 0L
            activeComponents.clear()
            if (startMs <= 0L) return
            if (!isIgnoredPackage(pkg, extraIgnoredPackages)) {
                val pPkg = pendingPkg
                if (pPkg != null && pPkg == pkg && startMs >= pendingEndMs &&
                    (startMs - pendingEndMs) <= INTRA_APP_TRANSITION_GAP_MS
                ) {
                    pendingEndMs = maxOf(pendingEndMs, endMs)
                } else {
                    flushPending()
                    pendingPkg = pkg
                    pendingStartMs = startMs
                    pendingEndMs = endMs
                }
            }
        }

        for (ev in sorted) {
            if (ev.timestampMs > maxTsMs) {
                maxTsMs = ev.timestampMs
            }
            val cls = ev.className.trim()
            when (ev.eventType) {
                EVENT_ACTIVITY_RESUMED -> {
                    val pkg = ev.packageName.trim()
                    if (pkg.isEmpty()) continue
                    val ignored = isIgnoredPackage(pkg, extraIgnoredPackages)
                    if (openPkg == pkg) {
                        // Intra-app Activity transition or overlap re-read: preserve open start.
                        if (cls.isNotEmpty()) activeComponents.add(cls)
                        continue
                    }
                    if (openPkg != null) {
                        closeOpenToPending(ev.timestampMs)
                    }
                    if (!ignored) {
                        val pPkg = pendingPkg
                        if (pPkg != null && pPkg == pkg &&
                            ev.timestampMs >= pendingEndMs &&
                            (ev.timestampMs - pendingEndMs) <= INTRA_APP_TRANSITION_GAP_MS
                        ) {
                            openPkg = pkg
                            openStartMs = pendingStartMs
                            pendingPkg = null
                            pendingStartMs = 0L
                            pendingEndMs = 0L
                        } else {
                            flushPending()
                            openPkg = pkg
                            openStartMs = ev.timestampMs
                        }
                    } else {
                        // Keep pending intact across brief ignored system overlays/dialogs.
                        openPkg = pkg
                        openStartMs = ev.timestampMs
                    }
                    activeComponents.clear()
                    if (cls.isNotEmpty()) activeComponents.add(cls)
                }

                EVENT_ACTIVITY_PAUSED -> {
                    val pkg = ev.packageName.trim()
                    if (pkg.isNotEmpty() && cls.isNotEmpty()) {
                        lastPausedAtMs["$pkg/$cls"] = ev.timestampMs
                    }
                    if (openPkg != null && openPkg == pkg) {
                        if (cls.isNotEmpty() && activeComponents.isNotEmpty()) {
                            activeComponents.remove(cls)
                            if (activeComponents.isNotEmpty()) {
                                // Another Activity of the same package is still resumed.
                                continue
                            }
                        }
                        closeOpenToPending(ev.timestampMs)
                    }
                }

                EVENT_ACTIVITY_STOPPED -> {
                    val pkg = ev.packageName.trim()
                    if (pkg.isNotEmpty() && cls.isNotEmpty()) {
                        val key = "$pkg/$cls"
                        val pausedAt = lastPausedAtMs[key]
                        if (pausedAt != null &&
                            ev.timestampMs >= pausedAt &&
                            (ev.timestampMs - pausedAt) <= STOPPED_AFTER_PAUSE_WINDOW_MS
                        ) {
                            lastPausedAtMs.remove(key)
                            continue
                        }
                    }
                    if (openPkg != null && openPkg == pkg) {
                        if (cls.isNotEmpty() && activeComponents.isNotEmpty()) {
                            activeComponents.remove(cls)
                            if (activeComponents.isNotEmpty()) {
                                // Another Activity of the same package is still resumed.
                                continue
                            }
                        }
                        closeOpenToPending(ev.timestampMs)
                    }
                }

                EVENT_SCREEN_NON_INTERACTIVE, EVENT_KEYGUARD_SHOWN, EVENT_DEVICE_SHUTDOWN -> {
                    closeOpenToPending(ev.timestampMs)
                    flushPending()
                    lastPausedAtMs.clear()
                }
            }
        }

        if (openPkg != null && !isIgnoredPackage(openPkg!!, extraIgnoredPackages)) {
            flushPending()
            return ReconstructOutput(
                segments = segments,
                openPkg = openPkg,
                openStartMs = openStartMs,
                maxEventTsMs = maxTsMs
            )
        }

        if (pendingPkg != null) {
            if (nowMs != null && nowMs >= pendingEndMs && (nowMs - pendingEndMs) <= INTRA_APP_TRANSITION_GAP_MS) {
                return ReconstructOutput(
                    segments = segments,
                    openPkg = pendingPkg,
                    openStartMs = pendingStartMs,
                    maxEventTsMs = maxTsMs
                )
            }
            flushPending()
        }

        return ReconstructOutput(
            segments = segments,
            openPkg = null,
            openStartMs = 0L,
            maxEventTsMs = maxTsMs
        )
    }
}
