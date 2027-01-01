package com.timetrace.companion.sync

import java.net.Inet6Address
import java.net.InetAddress

/**
 * Pure JVM validator restricting companion sync endpoints to RFC1918 private LAN,
 * link-local, IPv6 ULA/link-local, and loopback (127/8, ::1 for USB ADB reverse debugging).
 * Rejects domains and public IP addresses without performing DNS resolution.
 */
object LanAddressValidator {
    private val IPV6_CHARS_REGEX = Regex("^[0-9a-fA-F:]+$")

    fun normalizeAndValidateHost(rawHost: String): String? {
        val trimmed = rawHost.trim()
        if (trimmed.isEmpty()) return null

        // Fast reject URL injection characters, schemes, or whitespace.
        if (trimmed.any { it.isWhitespace() || it in "/\\?#@;%" }) {
            return null
        }

        // Try IPv4 strict decimal parsing first.
        parseStrictIpv4(trimmed)?.let { octets ->
            return if (isAllowedIpv4(octets)) {
                octets.joinToString(".")
            } else {
                null
            }
        }

        // Try IPv6 literal (with optional surrounding square brackets).
        val bareV6 = if (trimmed.startsWith('[') && trimmed.endsWith(']') && trimmed.length > 2) {
            trimmed.substring(1, trimmed.length - 1)
        } else if (trimmed.startsWith('[') || trimmed.endsWith(']')) {
            return null
        } else {
            trimmed
        }

        if (bareV6.count { it == ':' } < 2 || !IPV6_CHARS_REGEX.matches(bareV6)) {
            return null
        }

        val addr = runCatching { InetAddress.getByName("[$bareV6]") }.getOrNull() as? Inet6Address
            ?: return null
        val bytes = addr.address
        if (bytes.size != 16) return null

        return if (isAllowedIpv6(bytes)) bareV6.lowercase() else null
    }

    private fun parseStrictIpv4(s: String): IntArray? {
        val parts = s.split('.')
        if (parts.size != 4) return null
        val out = IntArray(4)
        for (i in 0 until 4) {
            val p = parts[i]
            if (p.isEmpty() || p.length > 3) return null
            if (!p.all { it in '0'..'9' }) return null
            if (p.length > 1 && p[0] == '0') return null
            val v = p.toIntOrNull() ?: return null
            if (v !in 0..255) return null
            out[i] = v
        }
        return out
    }

    private fun isAllowedIpv4(o: IntArray): Boolean {
        val a = o[0]
        val b = o[1]
        return when {
            a == 127 -> true // Loopback (ADB reverse)
            a == 10 -> true // 10.0.0.0/8
            a == 172 && b in 16..31 -> true // 172.16.0.0/12
            a == 192 && b == 168 -> true // 192.168.0.0/16
            a == 169 && b == 254 -> true // 169.254.0.0/16 link-local
            else -> false
        }
    }

    private fun isAllowedIpv6(b: ByteArray): Boolean {
        // ::1 loopback
        var isLoopback = true
        for (i in 0 until 15) {
            if (b[i].toInt() != 0) {
                isLoopback = false
                break
            }
        }
        if (isLoopback && b[15].toInt() == 1) return true

        val b0 = b[0].toInt() and 0xFF
        val b1 = b[1].toInt() and 0xFF
        // ULA fc00::/7
        if ((b0 and 0xFE) == 0xFC) return true
        // Link-local fe80::/10
        if (b0 == 0xFE && (b1 and 0xC0) == 0x80) return true

        return false
    }
}
