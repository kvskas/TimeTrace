package com.timetrace.companion.usage

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import com.timetrace.companion.TimeTraceApp
import java.util.concurrent.TimeUnit

class UsageAndSyncWorker(
    appContext: Context,
    params: WorkerParameters
) : CoroutineWorker(appContext, params) {

    override suspend fun doWork(): Result {
        val app = applicationContext as TimeTraceApp
        runCatching { app.usageCollector.collectNow() }
        runCatching { app.cacheCleanupManager.cleanupSyncedOlderThan30Days() }
        if (app.preferences.current.isPaired && isWifiConnected(applicationContext)) {
            runCatching { app.syncManager.syncIncremental(auto = true) }
        }
        return Result.success()
    }

    companion object {
        private const val WORK_NAME = "timetrace_periodic_collect_sync"

        fun schedulePeriodic(context: Context) {
            val request = PeriodicWorkRequestBuilder<UsageAndSyncWorker>(6, TimeUnit.HOURS)
                .build()
            WorkManager.getInstance(context.applicationContext).enqueueUniquePeriodicWork(
                WORK_NAME,
                ExistingPeriodicWorkPolicy.KEEP,
                request
            )
        }

        fun isWifiConnected(context: Context): Boolean {
            val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
                ?: return false
            val active = cm.activeNetwork ?: return false
            val caps = cm.getNetworkCapabilities(active) ?: return false
            return caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
        }
    }
}
