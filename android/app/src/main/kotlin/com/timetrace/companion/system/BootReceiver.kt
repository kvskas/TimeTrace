package com.timetrace.companion.system

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import com.timetrace.companion.TimeTraceApp
import com.timetrace.companion.usage.UsageAndSyncWorker

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent?) {
        val action = intent?.action ?: return
        if (action != Intent.ACTION_BOOT_COMPLETED && action != Intent.ACTION_MY_PACKAGE_REPLACED) {
            return
        }
        UsageAndSyncWorker.schedulePeriodic(context)
        val app = context.applicationContext as? TimeTraceApp ?: return
        if (app.preferences.current.foregroundKeepAliveEnabled &&
            Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE
        ) {
            KeepAliveForegroundService.start(context)
        }
    }
}
