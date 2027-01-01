package com.timetrace.companion.usage

import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.drawable.Drawable
import android.util.Base64
import com.timetrace.companion.data.db.AppDao
import com.timetrace.companion.data.db.AppEntity
import com.timetrace.companion.media.MusicWhitelistDefaults
import java.io.ByteArrayOutputStream
import java.util.concurrent.ConcurrentHashMap

class AppMetadataHelper(
    context: Context,
    private val appDao: AppDao
) {
    private val appContext = context.applicationContext
    private val pm: PackageManager = appContext.packageManager
    private val memCache = ConcurrentHashMap<String, AppEntity>()

    suspend fun ensureAppCached(packageName: String): AppEntity {
        val pkg = packageName.trim()
        memCache[pkg]?.let { return it }
        appDao.getByPackage(pkg)?.let { existing ->
            memCache[pkg] = existing
            return existing
        }
        val entity = resolveFromPackageManager(pkg)
        appDao.upsertMetadata(entity)
        val stored = appDao.getByPackage(pkg) ?: entity
        memCache[pkg] = stored
        return stored
    }

    suspend fun ensureAppsCached(packageNames: Collection<String>) {
        val distinct = packageNames.map { it.trim() }.filter { it.isNotEmpty() }.distinct()
        if (distinct.isEmpty()) return

        val missing = mutableListOf<String>()
        for (pkg in distinct) {
            if (!memCache.containsKey(pkg)) {
                missing.add(pkg)
            }
        }
        if (missing.isEmpty()) return

        val fromDb = missing.chunked(500).flatMap { appDao.getByPackages(it) }
        fromDb.forEach { memCache[it.packageName] = it }
        val stillMissing = missing.filter { !memCache.containsKey(it) }
        if (stillMissing.isEmpty()) return

        val resolved = stillMissing.map { resolveFromPackageManager(it) }
        appDao.upsertMetadataAll(resolved)
        val persisted = stillMissing.chunked(500).flatMap { appDao.getByPackages(it) }
        persisted.forEach { memCache[it.packageName] = it }
    }

    fun resolveLabelSync(packageName: String): String {
        memCache[packageName]?.displayName?.let { if (it.isNotBlank()) return it }
        return runCatching {
            val info = pm.getApplicationInfo(packageName, 0)
            pm.getApplicationLabel(info)?.toString()?.trim()?.takeIf { it.isNotEmpty() }
        }.getOrNull() ?: MusicWhitelistDefaults.PRESET_PACKAGE_LABELS[packageName] ?: packageName
    }

    private fun resolveFromPackageManager(packageName: String): AppEntity {
        var displayName = MusicWhitelistDefaults.PRESET_PACKAGE_LABELS[packageName] ?: packageName
        var iconBase64: String? = null
        runCatching {
            val info = pm.getApplicationInfo(packageName, 0)
            pm.getApplicationLabel(info)?.toString()?.trim()?.takeIf { it.isNotEmpty() }?.let {
                displayName = it
            }
            val drawable = pm.getApplicationIcon(info)
            iconBase64 = drawableToPngBase64(drawable, ICON_SIZE_PX)
        }
        return AppEntity(
            packageName = packageName,
            appKey = "android:${packageName.trim().lowercase(java.util.Locale.ROOT)}",
            displayName = displayName,
            iconBase64 = iconBase64,
            updatedAtTs = System.currentTimeMillis() / 1000L
        )
    }

    private fun drawableToPngBase64(drawable: Drawable, sizePx: Int): String? {
        return runCatching {
            val bitmap = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888)
            val canvas = Canvas(bitmap)
            drawable.setBounds(0, 0, sizePx, sizePx)
            drawable.draw(canvas)
            val out = ByteArrayOutputStream()
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)
            bitmap.recycle()
            Base64.encodeToString(out.toByteArray(), Base64.NO_WRAP)
        }.getOrNull()
    }

    companion object {
        private const val ICON_SIZE_PX = 64
    }
}
