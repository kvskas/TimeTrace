package com.timetrace.companion.media

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.Icon
import android.media.MediaMetadata
import android.net.Uri
import okhttp3.OkHttpClient
import okhttp3.Request
import java.util.concurrent.TimeUnit

/**
 * 3-level local cover resolver + opt-in player-provided `https://` direct URI download.
 * Never calls any third-party metadata API.
 */
class CoverResolver(
    private val context: Context,
    private val coverStore: CoverStore
) {
    private val httpClient = OkHttpClient.Builder()
        .connectTimeout(5, TimeUnit.SECONDS)
        .readTimeout(5, TimeUnit.SECONDS)
        .callTimeout(8, TimeUnit.SECONDS)
        .build()

    fun resolveCoverHash(
        metadata: MediaMetadata?,
        notificationLargeIcon: Icon?,
        allowHttpsCoverFetch: Boolean
    ): String? {
        if (metadata != null) {
            // Level 1: METADATA_KEY_ALBUM_ART Bitmap
            metadata.getBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART)?.let { bmp ->
                coverStore.saveBitmap(bmp)?.let { return it }
            }

            // Level 2: METADATA_KEY_ART / METADATA_KEY_DISPLAY_ICON Bitmap
            metadata.getBitmap(MediaMetadata.METADATA_KEY_ART)?.let { bmp ->
                coverStore.saveBitmap(bmp)?.let { return it }
            }
            metadata.getBitmap(MediaMetadata.METADATA_KEY_DISPLAY_ICON)?.let { bmp ->
                coverStore.saveBitmap(bmp)?.let { return it }
            }

            // Level 3a: Local content:// or file:// URI from metadata
            val uriStrings = listOfNotNull(
                metadata.getString(MediaMetadata.METADATA_KEY_ALBUM_ART_URI),
                metadata.getString(MediaMetadata.METADATA_KEY_ART_URI),
                metadata.getString(MediaMetadata.METADATA_KEY_DISPLAY_ICON_URI)
            ).map { it.trim() }.filter { it.isNotEmpty() }.distinct()

            for (rawUri in uriStrings) {
                if (rawUri.startsWith("content://", ignoreCase = true) ||
                    rawUri.startsWith("file://", ignoreCase = true)
                ) {
                    readLocalUri(rawUri)?.let { bytes ->
                        coverStore.saveRawBytes(bytes)?.let { return it }
                    }
                }
            }

            // Level 3b: Notification largeIcon
            notificationLargeIcon?.let { icon ->
                iconToBitmap(icon)?.let { bmp ->
                    val hash = coverStore.saveBitmap(bmp)
                    if (hash != null) return hash
                }
            }

            // Optional Level 4 (OFF by default): player-provided https:// cover URI only
            if (allowHttpsCoverFetch) {
                for (rawUri in uriStrings) {
                    if (rawUri.startsWith("https://", ignoreCase = true)) {
                        fetchHttpsBytes(rawUri)?.let { bytes ->
                            coverStore.saveRawBytes(bytes)?.let { return it }
                        }
                    }
                }
            }
            return null
        }

        // Metadata missing fallback: notification largeIcon only
        notificationLargeIcon?.let { icon ->
            iconToBitmap(icon)?.let { bmp ->
                return coverStore.saveBitmap(bmp)
            }
        }
        return null
    }

    private fun readLocalUri(rawUri: String): ByteArray? {
        return runCatching {
            val uri = Uri.parse(rawUri)
            context.contentResolver.openInputStream(uri)?.use { input ->
                readCapped(input, CoverStore.MAX_RAW_COVER_BYTES)
            }
        }.getOrNull()
    }

    private fun fetchHttpsBytes(url: String): ByteArray? {
        return runCatching {
            val req = Request.Builder().url(url).get().build()
            httpClient.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) return@use null
                val body = resp.body ?: return@use null
                if (body.contentLength() > CoverStore.MAX_RAW_COVER_BYTES) return@use null
                body.byteStream().use { readCapped(it, CoverStore.MAX_RAW_COVER_BYTES) }
            }
        }.getOrNull()
    }

    private fun readCapped(stream: java.io.InputStream, maxBytes: Int): ByteArray? {
        val buffer = ByteArray(8192)
        val out = java.io.ByteArrayOutputStream()
        var total = 0
        while (true) {
            val n = stream.read(buffer)
            if (n <= 0) break
            total += n
            if (total > maxBytes) return null
            out.write(buffer, 0, n)
        }
        return out.toByteArray()
    }

    private fun iconToBitmap(icon: Icon): Bitmap? {
        return runCatching {
            val drawable = icon.loadDrawable(context) ?: return null
            if (drawable is BitmapDrawable && drawable.bitmap != null) {
                return drawable.bitmap
            }
            val w = drawable.intrinsicWidth.takeIf { it > 0 } ?: 192
            val h = drawable.intrinsicHeight.takeIf { it > 0 } ?: 192
            val targetW = w.coerceAtMost(CoverStore.MAX_COVER_DIM)
            val targetH = h.coerceAtMost(CoverStore.MAX_COVER_DIM)
            val bmp = Bitmap.createBitmap(targetW, targetH, Bitmap.Config.ARGB_8888)
            val canvas = Canvas(bmp)
            drawable.setBounds(0, 0, targetW, targetH)
            drawable.draw(canvas)
            bmp
        }.getOrNull()
    }
}
