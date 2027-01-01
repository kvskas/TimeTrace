package com.timetrace.companion.system

import android.app.AppOpsManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.os.Process
import android.provider.Settings
import com.timetrace.companion.media.TimeTraceNotificationListenerService

data class MiuiHealthSnapshot(
    val hasUsageStats: Boolean,
    val hasNotificationListener: Boolean,
    val needsRestrictedSettingsHint: Boolean,
    val restrictedSettingsPassed: Boolean,
    val autostartConfirmed: Boolean,
    val ignoringBatteryOptimizations: Boolean
) {
    val hasCriticalIssue: Boolean
        get() = !hasUsageStats || !hasNotificationListener || !ignoringBatteryOptimizations

    val issueCount: Int
        get() = listOf(
            hasUsageStats,
            hasNotificationListener,
            ignoringBatteryOptimizations
        ).count { !it }
}

object MiuiHealthChecker {
    fun check(context: Context, autostartConfirmed: Boolean): MiuiHealthSnapshot {
        val usage = hasUsageStatsPermission(context)
        val notif = hasNotificationListenerPermission(context)
        val battery = isIgnoringBatteryOptimizations(context)
        val api33Plus = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
        return MiuiHealthSnapshot(
            hasUsageStats = usage,
            hasNotificationListener = notif,
            needsRestrictedSettingsHint = api33Plus,
            restrictedSettingsPassed = !api33Plus || (usage && notif),
            autostartConfirmed = autostartConfirmed,
            ignoringBatteryOptimizations = battery
        )
    }

    fun hasUsageStatsPermission(context: Context): Boolean {
        val appOps = context.getSystemService(Context.APP_OPS_SERVICE) as? AppOpsManager ?: return false
        val mode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            appOps.unsafeCheckOpNoThrow(
                AppOpsManager.OPSTR_GET_USAGE_STATS,
                Process.myUid(),
                context.packageName
            )
        } else {
            @Suppress("DEPRECATION")
            appOps.checkOpNoThrow(
                AppOpsManager.OPSTR_GET_USAGE_STATS,
                Process.myUid(),
                context.packageName
            )
        }
        return mode == AppOpsManager.MODE_ALLOWED
    }

    fun hasNotificationListenerPermission(context: Context): Boolean {
        val flat = Settings.Secure.getString(
            context.contentResolver,
            "enabled_notification_listeners"
        ) ?: return false
        val expected = ComponentName(context, TimeTraceNotificationListenerService::class.java)
            .flattenToString()
        val expectedShort = ComponentName(context, TimeTraceNotificationListenerService::class.java)
            .flattenToShortString()
        return flat.split(':').any { it.equals(expected, ignoreCase = true) || it.equals(expectedShort, ignoreCase = true) }
    }

    fun isIgnoringBatteryOptimizations(context: Context): Boolean {
        val pm = context.getSystemService(Context.POWER_SERVICE) as? PowerManager ?: return false
        return pm.isIgnoringBatteryOptimizations(context.packageName)
    }

    fun openUsageAccessSettings(context: Context) {
        launchSafe(context, Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS))
    }

    fun openNotificationListenerSettings(context: Context) {
        launchSafe(context, Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))
    }

    fun openAppDetailsSettings(context: Context) {
        val intent = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
            data = Uri.parse("package:${context.packageName}")
        }
        launchSafe(context, intent)
    }

    fun openMiuiAutostartSettings(context: Context) {
        val miuiIntent = Intent().apply {
            component = ComponentName(
                "com.miui.securitycenter",
                "com.miui.permcenter.autostart.AutoStartManagementActivity"
            )
        }
        if (!tryStart(context, miuiIntent)) {
            openAppDetailsSettings(context)
        }
    }

    fun openBatteryOptimizationSettings(context: Context) {
        val requestIntent = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS).apply {
            data = Uri.parse("package:${context.packageName}")
        }
        if (tryStart(context, requestIntent)) return

        val miuiPowerIntent = Intent().apply {
            component = ComponentName(
                "com.miui.powerkeeper",
                "com.miui.powerkeeper.ui.HiddenAppsConfigActivity"
            )
            putExtra("package_name", context.packageName)
            putExtra("package_label", "TimeTrace")
        }
        if (tryStart(context, miuiPowerIntent)) return

        openAppDetailsSettings(context)
    }

    private fun launchSafe(context: Context, intent: Intent) {
        if (!tryStart(context, intent)) {
            tryStart(
                context,
                Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
                    data = Uri.parse("package:${context.packageName}")
                }
            )
        }
    }

    private fun tryStart(context: Context, intent: Intent): Boolean {
        return runCatching {
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            context.startActivity(intent)
            true
        }.getOrDefault(false)
    }
}
