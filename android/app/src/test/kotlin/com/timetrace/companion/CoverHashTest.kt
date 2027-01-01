package com.timetrace.companion.media

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Base64

class CoverHashTest {

    @Test
    fun goldenRedPngMatchesRustImplementation() {
        // Exact 1x1 red PNG sample from src-tauri/tests/db_tests.rs
        val pngBytes = Base64.getDecoder().decode(
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
        )
        val (ext, mime) = CoverHash.detectImageFormat(pngBytes)!!
        assertEquals("png", ext)
        assertEquals("image/png", mime)

        val hash = CoverHash.computeContentHashHex(pngBytes)
        val key = "$hash.$ext"
        assertEquals("5286f514e71b21cb21c17378fd9577f1.png", key)
        assertTrue(CoverHash.validateCoverKey(key))
    }

    @Test
    fun detectFormatsByMagicBytes() {
        assertEquals("jpg" to "image/jpeg", CoverHash.detectImageFormat(byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0xE0.toByte())))
        assertEquals("webp" to "image/webp", CoverHash.detectImageFormat("RIFF1234WEBP".toByteArray(Charsets.ISO_8859_1)))
        assertEquals("gif" to "image/gif", CoverHash.detectImageFormat("GIF89a".toByteArray(Charsets.ISO_8859_1)))
        assertEquals("bmp" to "image/bmp", CoverHash.detectImageFormat("BM____".toByteArray(Charsets.ISO_8859_1)))
        assertNull(CoverHash.detectImageFormat("not-an-image".toByteArray()))
        assertNull(CoverHash.detectImageFormat(byteArrayOf()))
    }

    @Test
    fun validateCoverKeyRejectsTraversalAndBadFormat() {
        assertTrue(CoverHash.validateCoverKey("0123456789abcdef0123456789abcdef.jpg"))
        assertFalse(CoverHash.validateCoverKey("../0123456789abcdef0123456789abcdef.png"))
        assertFalse(CoverHash.validateCoverKey("0123456789ABCDEF0123456789abcdef.png"))
        assertFalse(CoverHash.validateCoverKey("0123456789abcdef.png"))
        assertFalse(CoverHash.validateCoverKey("0123456789abcdef0123456789abcdef.svg"))
        assertFalse(CoverHash.validateCoverKey("0123456789abcdef0123456789abcdef.png.exe"))
    }
}
