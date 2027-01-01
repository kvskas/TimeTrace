package com.timetrace.companion.ui.components

import android.graphics.BitmapFactory
import android.util.Base64
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.timetrace.companion.media.CoverStore
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

object BitmapMemoryCache {
    private val maxCacheKb: Int =
        ((Runtime.getRuntime().maxMemory() / 1024L).toInt() / 16).coerceIn(4 * 1024, 16 * 1024)

    private val cache = object : LruCache<String, ImageBitmap>(maxCacheKb) {
        override fun sizeOf(key: String, value: ImageBitmap): Int {
            return ((value.width.toLong() * value.height.toLong() * 4L) / 1024L)
                .toInt()
                .coerceAtLeast(1)
        }
    }

    fun get(key: String): ImageBitmap? = cache.get(key)
    fun put(key: String, bitmap: ImageBitmap) {
        cache.put(key, bitmap)
    }
}

@Composable
fun AppIconImage(
    packageName: String,
    displayName: String,
    iconBase64: String?,
    size: Dp = 38.dp
) {
    val bitmap by produceState<ImageBitmap?>(initialValue = null, packageName, iconBase64) {
        if (iconBase64.isNullOrBlank()) {
            value = null
            return@produceState
        }
        val cacheKey = "icon:$packageName:${iconBase64.hashCode()}"
        BitmapMemoryCache.get(cacheKey)?.let {
            value = it
            return@produceState
        }
        value = withContext(Dispatchers.IO) {
            runCatching {
                val bytes = Base64.decode(iconBase64, Base64.DEFAULT)
                BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()?.also {
                    BitmapMemoryCache.put(cacheKey, it)
                }
            }.getOrNull()
        }
    }

    if (bitmap != null) {
        Image(
            bitmap = bitmap!!,
            contentDescription = displayName,
            modifier = Modifier
                .size(size)
                .clip(RoundedCornerShape(10.dp)),
            contentScale = ContentScale.Crop
        )
    } else {
        val initial = displayName.trim().firstOrNull()?.uppercaseChar()?.toString() ?: "?"
        Box(
            modifier = Modifier
                .size(size)
                .clip(RoundedCornerShape(10.dp))
                .background(MaterialTheme.colorScheme.primaryContainer),
            contentAlignment = Alignment.Center
        ) {
            Text(
                text = initial,
                color = MaterialTheme.colorScheme.onPrimaryContainer,
                fontWeight = FontWeight.Bold,
                fontSize = 16.sp
            )
        }
    }
}

@Composable
fun AlbumCoverImage(
    coverStore: CoverStore,
    coverHash: String?,
    title: String,
    size: Dp = 52.dp
) {
    val bitmap by produceState<ImageBitmap?>(initialValue = null, coverHash) {
        if (coverHash.isNullOrBlank()) {
            value = null
            return@produceState
        }
        val cacheKey = "cover:$coverHash"
        BitmapMemoryCache.get(cacheKey)?.let {
            value = it
            return@produceState
        }
        value = withContext(Dispatchers.IO) {
            runCatching {
                val file = coverStore.getCoverFile(coverHash) ?: return@runCatching null
                BitmapFactory.decodeFile(file.absolutePath)?.asImageBitmap()?.also {
                    BitmapMemoryCache.put(cacheKey, it)
                }
            }.getOrNull()
        }
    }

    if (bitmap != null) {
        Image(
            bitmap = bitmap!!,
            contentDescription = title,
            modifier = Modifier
                .size(size)
                .clip(RoundedCornerShape(10.dp)),
            contentScale = ContentScale.Crop
        )
    } else {
        val initial = title.trim().firstOrNull()?.uppercaseChar()?.toString() ?: "♪"
        Box(
            modifier = Modifier
                .size(size)
                .clip(RoundedCornerShape(10.dp))
                .background(Color(0xFF312E81)),
            contentAlignment = Alignment.Center
        ) {
            Text(
                text = initial,
                color = Color.White,
                fontWeight = FontWeight.SemiBold,
                fontSize = 18.sp
            )
        }
    }
}
