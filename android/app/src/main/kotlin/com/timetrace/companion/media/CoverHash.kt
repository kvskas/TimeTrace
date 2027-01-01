package com.timetrace.companion.media

import java.util.Locale

/**
 * Deterministic 128-bit cover content hash matching PC Rust `src-tauri/src/media_covers.rs`
 * byte-for-byte (dual-seeded FNV-1a-64).
 */
object CoverHash {
    private const val FNV_OFFSET_1 = 0xcbf29ce484222325uL
    private const val FNV_OFFSET_2 = 0x84222325cbf29ce4uL
    private const val FNV_PRIME = 0x00000100000001b3uL

    private val VALID_EXTENSIONS = setOf("jpg", "png", "webp", "gif", "bmp")

    fun computeContentHashHex(bytes: ByteArray): String {
        var h1 = FNV_OFFSET_1
        var h2 = FNV_OFFSET_2
        for (i in bytes.indices) {
            val b = (bytes[i].toInt() and 0xff).toULong()
            h1 = (h1 xor b) * FNV_PRIME
            h2 = (h2 xor b xor (i and 0xff).toULong()) * FNV_PRIME
        }
        return String.format(Locale.US, "%016x%016x", h1.toLong(), h2.toLong())
    }

    /**
     * Detect image format `(extension, mimeType)` strictly via magic bytes.
     */
    fun detectImageFormat(bytes: ByteArray): Pair<String, String>? {
        if (bytes.size >= 8 &&
            bytes[0] == 0x89.toByte() &&
            bytes[1] == 'P'.code.toByte() &&
            bytes[2] == 'N'.code.toByte() &&
            bytes[3] == 'G'.code.toByte() &&
            bytes[4] == 0x0D.toByte() &&
            bytes[5] == 0x0A.toByte() &&
            bytes[6] == 0x1A.toByte() &&
            bytes[7] == 0x0A.toByte()
        ) {
            return "png" to "image/png"
        }
        if (bytes.size >= 3 &&
            bytes[0] == 0xFF.toByte() &&
            bytes[1] == 0xD8.toByte() &&
            bytes[2] == 0xFF.toByte()
        ) {
            return "jpg" to "image/jpeg"
        }
        if (bytes.size >= 12 &&
            bytes[0] == 'R'.code.toByte() &&
            bytes[1] == 'I'.code.toByte() &&
            bytes[2] == 'F'.code.toByte() &&
            bytes[3] == 'F'.code.toByte() &&
            bytes[8] == 'W'.code.toByte() &&
            bytes[9] == 'E'.code.toByte() &&
            bytes[10] == 'B'.code.toByte() &&
            bytes[11] == 'P'.code.toByte()
        ) {
            return "webp" to "image/webp"
        }
        if (bytes.size >= 6 &&
            bytes[0] == 'G'.code.toByte() &&
            bytes[1] == 'I'.code.toByte() &&
            bytes[2] == 'F'.code.toByte() &&
            bytes[3] == '8'.code.toByte() &&
            (bytes[4] == '7'.code.toByte() || bytes[4] == '9'.code.toByte()) &&
            bytes[5] == 'a'.code.toByte()
        ) {
            return "gif" to "image/gif"
        }
        if (bytes.size >= 2 &&
            bytes[0] == 'B'.code.toByte() &&
            bytes[1] == 'M'.code.toByte()
        ) {
            return "bmp" to "image/bmp"
        }
        return null
    }

    /**
     * Strictly validate cover keys (`<32 lowercase hex>.<ext>`) to prevent path traversal.
     */
    fun validateCoverKey(key: String): Boolean {
        val dot = key.indexOf('.')
        if (dot <= 0 || dot != key.lastIndexOf('.')) return false
        val stem = key.substring(0, dot)
        val ext = key.substring(dot + 1)
        if (stem.length != 32 || ext !in VALID_EXTENSIONS) return false
        return stem.all { it in '0'..'9' || it in 'a'..'f' }
    }

    /**
     * Compute a deterministic 16-char lowercase hex FNV-1a-64 digest for stable `remote_uid` suffixes.
     */
    fun shortHash(input: String): String {
        val bytes = input.toByteArray(Charsets.UTF_8)
        var h = FNV_OFFSET_1
        for (b in bytes) {
            h = (h xor (b.toInt() and 0xff).toULong()) * FNV_PRIME
        }
        return String.format(Locale.US, "%016x", h.toLong())
    }
}
