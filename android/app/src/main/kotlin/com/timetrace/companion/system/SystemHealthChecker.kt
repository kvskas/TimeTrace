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

data class SystemHealthSnapshot(
    val romProfile: RomProfile,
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

object SystemHealthChecker {
    val currentRomProfile: RomProfile by lazy { RomDetector.detectCurrent() }

    fun check(context: Context, autostartConfirmed: Boolean): SystemHealthSnapshot {
        val usage = hasUsageStatsPermission(context)
        val notif = hasNotificationListenerPermission(context)
        val battery = isIgnoringBatteryOptimizations(context)
        val api33Plus = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
        return SystemHealthSnapshot(
            romProfile = currentRomProfile,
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

    fun openAutostartSettings(context: Context, romType: RomType = currentRomProfile.type) {
        val intents: List<Intent> = when (romType) {
            RomType.XIAOMI -> listOf(
                componentIntent(
                    "com.miui.securitycenter",
                    "com.miui.permcenter.autostart.AutoStartManagementActivity"
                ),
                componentIntent(
                    "com.miui.securitycenter",
                    "com.miui.permcenter.permissions.PermissionsEditorActivity"
                ).apply {
                    putExtra("extra_pkgname", context.packageName)
                }
            )

            RomType.HUAWEI -> listOf(
                componentIntent(
                    "com.huawei.systemmanager",
                    "com.huawei.systemmanager.startupmgr.ui.StartupNormalAppListActivity"
                ),
                componentIntent(
                    "com.huawei.systemmanager",
                    "com.huawei.systemmanager.appcontrol.activity.StartupAppControlActivity"
                ),
                componentIntent(
                    "com.huawei.systemmanager",
                    "com.huawei.systemmanager.optimize.process.ProtectActivity"
                )
            )

            RomType.HONOR -> listOf(
                componentIntent(
                    "com.hihonor.systemmanager",
                    "com.hihonor.systemmanager.startupmgr.ui.StartupNormalAppListActivity"
                ),
                componentIntent(
                    "com.hihonor.systemmanager",
                    "com.hihonor.systemmanager.appcontrol.activity.StartupAppControlActivity"
                ),
                componentIntent(
                    "com.huawei.systemmanager",
                    "com.huawei.systemmanager.startupmgr.ui.StartupNormalAppListActivity"
                )
            )

            RomType.OPPO_COLOROS -> listOf(
                componentIntent(
                    "com.coloros.safecenter",
                    "com.coloros.safecenter.permission.startup.StartupAppListActivity"
                ),
                componentIntent(
                    "com.coloros.safecenter",
                    "com.coloros.safecenter.startupapp.StartupAppListActivity"
                ),
                componentIntent(
                    "com.oppo.safe",
                    "com.oppo.safe.permission.startup.StartupAppListActivity"
                ),
                componentIntent(
                    "com.oplus.battery",
                    "com.oplus.powermanager.fuelgaue.PowerUsageModelActivity"
                ),
                componentIntent(
                    "com.oneplus.security",
                    "com.oneplus.security.chainlaunch.view.ChainLaunchAppListActivity"
                )
            )

            RomType.VIVO -> listOf(
                componentIntent(
                    "com.vivo.permissionmanager",
                    "com.vivo.permissionmanager.activity.BgStartUpManagerActivity"
                ),
                componentIntent(
                    "com.iqoo.secure",
                    "com.iqoo.secure.ui.phoneoptimize.BgStartUpManager"
                ),
                componentIntent(
                    "com.iqoo.secure",
                    "com.iqoo.secure.ui.phoneoptimize.AddWhiteListActivity"
                ),
                componentIntent(
                    "com.vivo.abe",
                    "com.vivo.applicationbehaviorengine.ui.ExcessivePowerManagerActivity"
                )
            )

            RomType.MEIZU -> listOf(
                Intent("com.meizu.safe.security.SHOW_APPSEC").apply {
                    `package` = "com.meizu.safe"
                    putExtra("packageName", context.packageName)
                },
                componentIntent(
                    "com.meizu.safe",
                    "com.meizu.safe.permission.SmartBGActivity"
                )
            )

            RomType.SAMSUNG, RomType.GENERIC -> emptyList()
        }

        for (intent in intents) {
            if (tryStart(context, intent)) return
        }
        openAppDetailsSettings(context)
    }

    fun openBatteryOptimizationSettings(context: Context, romType: RomType = currentRomProfile.type) {
        if (!isIgnoringBatteryOptimizations(context)) {
            val requestIntent = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS).apply {
                data = Uri.parse("package:${context.packageName}")
            }
            if (tryStart(context, requestIntent)) return
        }

        val oemIntents: List<Intent> = when (romType) {
            RomType.XIAOMI -> listOf(
                componentIntent(
                    "com.miui.powerkeeper",
                    "com.miui.powerkeeper.ui.HiddenAppsConfigActivity"
                ).apply {
                    putExtra("package_name", context.packageName)
                    putExtra("package_label", "TimeTrace")
                }
            )

            RomType.HUAWEI -> listOf(
                componentIntent(
                    "com.huawei.systemmanager",
                    "com.huawei.systemmanager.power.ui.HwPowerManagerActivity"
                )
            )

            RomType.HONOR -> listOf(
                componentIntent(
                    "com.hihonor.systemmanager",
                    "com.hihonor.systemmanager.power.ui.HwPowerManagerActivity"
                ),
                componentIntent(
                    "com.huawei.systemmanager",
                    "com.huawei.systemmanager.power.ui.HwPowerManagerActivity"
                )
            )

            RomType.OPPO_COLOROS -> listOf(
                componentIntent(
                    "com.oplus.battery",
                    "com.oplus.powermanager.fuelgaue.PowerUsageModelActivity"
                ),
                componentIntent(
                    "com.coloros.oppoguardelf",
                    "com.coloros.powermanager.fuelgaue.PowerUsageModelActivity"
                )
            )

            RomType.VIVO -> listOf(
                componentIntent(
                    "com.vivo.abe",
                    "com.vivo.applicationbehaviorengine.ui.ExcessivePowerManagerActivity"
                )
            )

            RomType.SAMSUNG -> listOf(
                componentIntent(
                    "com.samsung.android.lool",
                    "com.samsung.android.sm.battery.ui.BatteryActivity"
                ),
                componentIntent(
                    "com.samsung.android.sm_cn",
                    "com.samsung.android.sm.battery.ui.BatteryActivity"
                )
            )

            RomType.MEIZU -> listOf(
                componentIntent(
                    "com.meizu.safe",
                    "com.meizu.safe.powerui.PowerAppPermissionActivity"
                )
            )

            RomType.GENERIC -> emptyList()
        }

        for (intent in oemIntents) {
            if (tryStart(context, intent)) return
        }

        if (tryStart(context, Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))) return

        openAppDetailsSettings(context)
    }

    private fun componentIntent(packageName: String, className: String): Intent {
        return Intent().apply {
            component = ComponentName(packageName, className)
        }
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
