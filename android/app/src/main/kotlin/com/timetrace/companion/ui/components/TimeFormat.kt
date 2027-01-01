package com.timetrace.companion.ui.components

import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

object TimeFormat {
    fun formatDuration(seconds: Long): String {
        if (seconds <= 0L) return "0秒"
        val h = seconds / 3600L
        val m = (seconds % 3600L) / 60L
        val s = seconds % 60L
        return when {
            h > 0 && m > 0 -> "${h}小时${m}分"
            h > 0 -> "${h}小时"
            m > 0 && s > 0 -> "${m}分${s}秒"
            m > 0 -> "${m}分钟"
            else -> "${s}秒"
        }
    }

    fun formatDurationShort(seconds: Long): String {
        if (seconds <= 0L) return "0s"
        val h = seconds / 3600L
        val m = (seconds % 3600L) / 60L
        val s = seconds % 60L
        return when {
            h > 0 -> "${h}h ${m}m"
            m > 0 -> "${m}m ${s}s"
            else -> "${s}s"
        }
    }

    fun formatTimestamp(epochSec: Long): String {
        if (epochSec <= 0L) return "从未"
        val fmt = SimpleDateFormat("MM-dd HH:mm", Locale.getDefault())
        return fmt.format(Date(epochSec * 1000L))
    }

    fun formatTimeOnly(epochSec: Long): String {
        if (epochSec <= 0L) return "--:--"
        val fmt = SimpleDateFormat("HH:mm", Locale.getDefault())
        return fmt.format(Date(epochSec * 1000L))
    }

    fun formatBytes(bytes: Long): String {
        if (bytes < 1024L) return "$bytes B"
        val kb = bytes / 1024.0
        if (kb < 1024.0) return String.format(Locale.US, "%.1f KB", kb)
        val mb = kb / 1024.0
        return String.format(Locale.US, "%.2f MB", mb)
    }
}
