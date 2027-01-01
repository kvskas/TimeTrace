package com.timetrace.companion.sync

import java.net.URI
import java.net.URLDecoder

data class PairingInfo(
    val protocolVersion: Int,
    val host: String,
    val port: Int,
    val token: String,
    val pcName: String?
)

/**
 * Pure Kotlin parser for `timetrace://pair?v=1&host=<ip>&port=<port>&token=<token>&name=<encoded>`.
 */
object PairingUriParser {
    fun parse(rawUri: String): PairingInfo? {
        val trimmed = rawUri.trim()
        if (trimmed.isEmpty()) return null
        val uri = runCatching { URI(trimmed) }.getOrNull() ?: return null
        if (!"timetrace".equals(uri.scheme, ignoreCase = true)) return null
        if (!"pair".equals(uri.host, ignoreCase = true)) return null

        val query = uri.rawQuery ?: return null
        val params = LinkedHashMap<String, String>()
        for (pair in query.split('&')) {
            if (pair.isEmpty()) continue
            val idx = pair.indexOf('=')
            val rawKey = if (idx >= 0) pair.substring(0, idx) else pair
            val rawVal = if (idx >= 0) pair.substring(idx + 1) else ""
            val key = decode(rawKey).trim()
            val value = decode(rawVal).trim()
            if (key.isNotEmpty()) {
                params[key] = value
            }
        }

        val version = params["v"]?.toIntOrNull() ?: 1
        if (version != 1) return null
        val rawHost = params["host"]?.takeIf { it.isNotBlank() } ?: return null
        val host = LanAddressValidator.normalizeAndValidateHost(rawHost) ?: return null
        val port = params["port"]?.toIntOrNull()?.takeIf { it in 1..65535 } ?: return null
        val token = params["token"]?.takeIf { it.isNotBlank() } ?: return null
        val name = params["name"]?.takeIf { it.isNotBlank() }

        return PairingInfo(
            protocolVersion = version,
            host = host,
            port = port,
            token = token,
            pcName = name
        )
    }

    private fun decode(s: String): String =
        runCatching { URLDecoder.decode(s, Charsets.UTF_8.name()) }.getOrDefault(s)
}
