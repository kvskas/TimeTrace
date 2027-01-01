package com.timetrace.companion.media

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Base64
import java.io.ByteArrayOutputStream
import java.io.File
import kotlin.math.max
import kotlin.math.roundToInt

class CoverStore(context: Context) {
    private val coversDir = File(context.applicationContext.filesDir, DIR_NAME)

    fun saveBitmap(bitmap: Bitmap): String? {
        if (bitmap.width <= 0 || bitmap.height <= 0 || bitmap.isRecycled) return null
        val maxDim = max(bitmap.width, bitmap.height)
        val scaled = if (maxDim > MAX_COVER_DIM) {
            val scale = MAX_COVER_DIM.toFloat() / maxDim.toFloat()
            val targetW = max(1, (bitmap.width * scale).roundToInt())
            val targetH = max(1, (bitmap.height * scale).roundToInt())
            Bitmap.createScaledBitmap(bitmap, targetW, targetH, true)
        } else {
            bitmap
        }

        val out = ByteArrayOutputStream()
        val ok = if (hasVisibleTransparency(scaled)) {
            scaled.compress(Bitmap.CompressFormat.PNG, 100, out)
        } else {
            scaled.compress(Bitmap.CompressFormat.JPEG, 88, out)
        }
        if (scaled !== bitmap) {
            scaled.recycle()
        }
        if (!ok) return null
        val bytes = out.toByteArray()
        return persistValidatedBytes(bytes)
    }

    private fun hasVisibleTransparency(bitmap: Bitmap): Boolean {
        if (!bitmap.hasAlpha()) return false
        val w = bitmap.width
        val h = bitmap.height
        val row = IntArray(w)
        for (y in 0 until h) {
            bitmap.getPixels(row, 0, w, 0, y, w, 1)
            for (pixel in row) {
                if ((pixel ushr 24) < 0xFF) {
                    return true
                }
            }
        }
        return false
    }

    fun saveRawBytes(bytes: ByteArray): String? {
        if (bytes.isEmpty() || bytes.size > MAX_RAW_COVER_BYTES) return null
        CoverHash.detectImageFormat(bytes) ?: return null

        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) {
            return null
        }
        val needsResize = bytes.size > RESIZE_TRIGGER_BYTES ||
            bounds.outWidth > MAX_COVER_DIM ||
            bounds.outHeight > MAX_COVER_DIM

        if (needsResize) {
            val sampleSize = computeInSampleSize(bounds.outWidth, bounds.outHeight, MAX_COVER_DIM)
            val decodeOpts = BitmapFactory.Options().apply { inSampleSize = sampleSize }
            val decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, decodeOpts) ?: return null
            val saved = saveBitmap(decoded)
            decoded.recycle()
            return saved
        }

        return persistValidatedBytes(bytes)
    }

    private fun persistValidatedBytes(bytes: ByteArray): String? {
        if (bytes.isEmpty() || bytes.size > MAX_STORED_COVER_BYTES) return null
        val (ext, _) = CoverHash.detectImageFormat(bytes) ?: return null
        val key = "${CoverHash.computeContentHashHex(bytes)}.$ext"
        if (!CoverHash.validateCoverKey(key)) return null

        if (!coversDir.exists()) {
            coversDir.mkdirs()
        }
        val target = File(coversDir, key)
        if (!target.exists()) {
            val tmp = File(coversDir, "$key.tmp")
            runCatching {
                tmp.writeBytes(bytes)
                if (!tmp.renameTo(target)) {
                    target.writeBytes(bytes)
                    tmp.delete()
                }
            }.onFailure {
                tmp.delete()
                return null
            }
        }
        return key
    }

    fun getCoverFile(key: String?): File? {
        if (key.isNullOrBlank() || !CoverHash.validateCoverKey(key)) return null
        val file = File(coversDir, key)
        return if (file.isFile) file else null
    }

    fun readCoverBase64(key: String?): String? {
        val file = getCoverFile(key) ?: return null
        return runCatching {
            Base64.encodeToString(file.readBytes(), Base64.NO_WRAP)
        }.getOrNull()
    }

    fun deleteOrphans(referenced: Set<String>): Pair<Int, Long> {
        if (!coversDir.isDirectory) return 0 to 0L
        val normalized = referenced.map { it.trim().lowercase() }.toSet()
        var deletedCount = 0
        var reclaimedBytes = 0L
        coversDir.listFiles()?.forEach { file ->
            if (!file.isFile) return@forEach
            val name = file.name.lowercase()
            if (!CoverHash.validateCoverKey(name)) return@forEach
            if (name !in normalized) {
                val len = file.length()
                if (file.delete()) {
                    deletedCount++
                    reclaimedBytes += len
                }
            }
        }
        return deletedCount to reclaimedBytes
    }

    private fun computeInSampleSize(width: Int, height: Int, maxDim: Int): Int {
        var sample = 1
        while ((width / sample) > maxDim * 2 || (height / sample) > maxDim * 2) {
            sample *= 2
        }
        return sample
    }

    companion object {
        private const val DIR_NAME = "media_covers"
        const val MAX_COVER_DIM = 300
        private const val RESIZE_TRIGGER_BYTES = 128 * 1024
        private const val MAX_STORED_COVER_BYTES = 1024 * 1024
        const val MAX_RAW_COVER_BYTES = 4 * 1024 * 1024
    }
}
