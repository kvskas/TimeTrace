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
 */
object UsageEventReconstructor {
    const val EVENT_ACTIVITY_RESUMED = 1
    const val EVENT_ACTIVITY_PAUSED = 2
    const val EVENT_SCREEN_NON_INTERACTIVE = 16
    const val EVENT_KEYGUARD_SHOWN = 17
    const val EVENT_ACTIVITY_STOPPED = 23
    const val EVENT_DEVICE_SHUTDOWN = 26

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
        extraIgnoredPackages: Set<String> = emptySet()
    ): ReconstructOutput {
        val sorted = events.sortedBy { it.timestampMs }
        var openPkg: String? = initialOpenPkg?.takeIf { it.isNotBlank() && initialOpenStartMs > 0L }
        var openStartMs: Long = if (openPkg != null) initialOpenStartMs else 0L
        var maxTsMs = if (openPkg != null) openStartMs else 0L
        val activeComponents = LinkedHashSet<String>()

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

        for (ev in sorted) {
            if (ev.timestampMs > maxTsMs) {
                maxTsMs = ev.timestampMs
            }
            val cls = ev.className.trim()
            when (ev.eventType) {
                EVENT_ACTIVITY_RESUMED -> {
                    val pkg = ev.packageName.trim()
                    if (pkg.isEmpty()) continue
                    if (openPkg == pkg) {
                        // Intra-app Activity transition or overlap re-read: preserve open start.
                        if (cls.isNotEmpty()) activeComponents.add(cls)
                        continue
                    }
                    if (openPkg != null && openStartMs > 0L) {
                        emitIfValid(openPkg!!, openStartMs, ev.timestampMs)
                    }
                    openPkg = pkg
                    openStartMs = ev.timestampMs
                    activeComponents.clear()
                    if (cls.isNotEmpty()) activeComponents.add(cls)
                }

                EVENT_ACTIVITY_PAUSED, EVENT_ACTIVITY_STOPPED -> {
                    val pkg = ev.packageName.trim()
                    if (openPkg != null && openPkg == pkg) {
                        if (cls.isNotEmpty() && activeComponents.isNotEmpty()) {
                            activeComponents.remove(cls)
                            if (activeComponents.isNotEmpty()) {
                                // Another Activity of the same package is still resumed.
                                continue
                            }
                        }
                        emitIfValid(openPkg!!, openStartMs, ev.timestampMs)
                        openPkg = null
                        openStartMs = 0L
                        activeComponents.clear()
                    }
                }

                EVENT_SCREEN_NON_INTERACTIVE, EVENT_KEYGUARD_SHOWN, EVENT_DEVICE_SHUTDOWN -> {
                    if (openPkg != null && openStartMs > 0L) {
                        emitIfValid(openPkg!!, openStartMs, ev.timestampMs)
                        openPkg = null
                        openStartMs = 0L
                        activeComponents.clear()
                    }
                }
            }
        }

        return ReconstructOutput(
            segments = segments,
            openPkg = openPkg,
            openStartMs = openStartMs,
            maxEventTsMs = maxTsMs
        )
    }
}
