package com.timetrace.companion.data.prefs

import android.content.Context
import android.content.SharedPreferences
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import com.timetrace.companion.media.MusicWhitelistDefaults
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

data class AppPrefsState(
    val deviceId: String,
    val deviceName: String,
    val deviceModel: String,
    val pairedHost: String?,
    val pairedPort: Int,
    val pairedToken: String?,
    val pairedPcName: String?,
    val lastSyncTs: Long?,
    val lastSyncSummary: String?,
    val lastUsageEventTsMs: Long,
    val openUsagePkg: String?,
    val openUsageStartMs: Long,
    val foregroundKeepAliveEnabled: Boolean,
    val allowHttpsCoverFetch: Boolean,
    val musicWhitelist: Set<String>,
    val miuiAutostartConfirmed: Boolean
) {
    val isPaired: Boolean
        get() = !pairedHost.isNullOrBlank() && !pairedToken.isNullOrBlank() && pairedPort in 1..65535
}

class AppPreferences(context: Context) {
    private val prefsLock = Any()
    private val prefs: SharedPreferences =
        context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    private val _state = MutableStateFlow(loadState())
    val state: StateFlow<AppPrefsState> = _state.asStateFlow()

    val current: AppPrefsState
        get() = _state.value

    private fun loadState(): AppPrefsState = synchronized(prefsLock) {
        var deviceId = prefs.getString(KEY_DEVICE_ID, null)?.trim().orEmpty()
        if (deviceId.isEmpty() || deviceId == "local" || deviceId == "all") {
            deviceId = "android-${UUID.randomUUID()}"
            prefs.edit().putString(KEY_DEVICE_ID, deviceId).apply()
        }

        val model = (Build.MODEL ?: "Android").trim().ifEmpty { "Android" }
        val defaultName = buildDefaultDeviceName(Build.MANUFACTURER.orEmpty(), model)
        val deviceName = prefs.getString(KEY_DEVICE_NAME, null)?.trim()
            ?.takeIf { it.isNotEmpty() } ?: defaultName

        val whitelist = if (prefs.contains(KEY_MUSIC_WHITELIST)) {
            prefs.getStringSet(KEY_MUSIC_WHITELIST, emptySet())?.toSet() ?: emptySet()
        } else {
            MusicWhitelistDefaults.DEFAULT_ENABLED_PACKAGES
        }

        val encToken = prefs.getString(KEY_PAIRED_TOKEN_ENC, null)?.takeIf { it.isNotBlank() }
        val token = if (encToken != null) {
            TokenCipher.decrypt(encToken)?.takeIf { it.isNotBlank() }
        } else {
            val legacyPlain = prefs.getString(KEY_PAIRED_TOKEN, null)?.takeIf { it.isNotBlank() }
            if (legacyPlain != null) {
                val migratedEnc = TokenCipher.encrypt(legacyPlain)
                if (migratedEnc != null) {
                    prefs.edit()
                        .putString(KEY_PAIRED_TOKEN_ENC, migratedEnc)
                        .remove(KEY_PAIRED_TOKEN)
                        .apply()
                }
            }
            legacyPlain
        }

        return AppPrefsState(
            deviceId = deviceId,
            deviceName = deviceName,
            deviceModel = model,
            pairedHost = prefs.getString(KEY_PAIRED_HOST, null)?.takeIf { it.isNotBlank() },
            pairedPort = prefs.getInt(KEY_PAIRED_PORT, DEFAULT_SYNC_PORT).let {
                if (it in 1..65535) it else DEFAULT_SYNC_PORT
            },
            pairedToken = token,
            pairedPcName = prefs.getString(KEY_PAIRED_PC_NAME, null)?.takeIf { it.isNotBlank() },
            lastSyncTs = prefs.getLong(KEY_LAST_SYNC_TS, 0L).takeIf { it > 0L },
            lastSyncSummary = prefs.getString(KEY_LAST_SYNC_SUMMARY, null)?.takeIf { it.isNotBlank() },
            lastUsageEventTsMs = prefs.getLong(KEY_LAST_USAGE_EVENT_TS_MS, 0L),
            openUsagePkg = prefs.getString(KEY_OPEN_USAGE_PKG, null)?.takeIf { it.isNotBlank() },
            openUsageStartMs = prefs.getLong(KEY_OPEN_USAGE_START_MS, 0L),
            foregroundKeepAliveEnabled = prefs.getBoolean(KEY_FG_KEEP_ALIVE, false),
            allowHttpsCoverFetch = prefs.getBoolean(KEY_ALLOW_HTTPS_COVER, false),
            musicWhitelist = whitelist,
            miuiAutostartConfirmed = prefs.getBoolean(KEY_MIUI_AUTOSTART_CONFIRMED, false)
        )
    }

    private fun update(block: SharedPreferences.Editor.() -> Unit) {
        synchronized(prefsLock) {
            prefs.edit().apply(block).apply()
            _state.value = loadState()
        }
    }

    fun setDeviceName(name: String) {
        val cleaned = name.trim()
        if (cleaned.isEmpty()) return
        update { putString(KEY_DEVICE_NAME, cleaned) }
    }

    fun savePairing(host: String, port: Int, token: String, pcName: String?) {
        val cleanToken = token.trim()
        update {
            putString(KEY_PAIRED_HOST, host.trim())
            putInt(KEY_PAIRED_PORT, port)
            val encrypted = TokenCipher.encrypt(cleanToken)
            if (encrypted != null) {
                putString(KEY_PAIRED_TOKEN_ENC, encrypted)
                remove(KEY_PAIRED_TOKEN)
            } else {
                putString(KEY_PAIRED_TOKEN, cleanToken)
                remove(KEY_PAIRED_TOKEN_ENC)
            }
            if (!pcName.isNullOrBlank()) {
                putString(KEY_PAIRED_PC_NAME, pcName.trim())
            }
        }
    }

    fun updatePairedEndpoint(host: String, port: Int, pcName: String?) {
        update {
            putString(KEY_PAIRED_HOST, host.trim())
            putInt(KEY_PAIRED_PORT, port)
            if (!pcName.isNullOrBlank()) {
                putString(KEY_PAIRED_PC_NAME, pcName.trim())
            }
        }
    }

    fun clearPairing() {
        update {
            remove(KEY_PAIRED_HOST)
            remove(KEY_PAIRED_TOKEN)
            remove(KEY_PAIRED_TOKEN_ENC)
            remove(KEY_PAIRED_PC_NAME)
            putInt(KEY_PAIRED_PORT, DEFAULT_SYNC_PORT)
        }
    }

    fun recordSyncResult(syncedAtTs: Long, summary: String) {
        update {
            putLong(KEY_LAST_SYNC_TS, syncedAtTs)
            putString(KEY_LAST_SYNC_SUMMARY, summary)
        }
    }

    fun updateUsageWatermark(
        lastEventTsMs: Long,
        openPkg: String?,
        openStartMs: Long
    ) {
        update {
            putLong(KEY_LAST_USAGE_EVENT_TS_MS, lastEventTsMs)
            if (openPkg.isNullOrBlank() || openStartMs <= 0L) {
                remove(KEY_OPEN_USAGE_PKG)
                putLong(KEY_OPEN_USAGE_START_MS, 0L)
            } else {
                putString(KEY_OPEN_USAGE_PKG, openPkg)
                putLong(KEY_OPEN_USAGE_START_MS, openStartMs)
            }
        }
    }

    fun setForegroundKeepAliveEnabled(enabled: Boolean) {
        update { putBoolean(KEY_FG_KEEP_ALIVE, enabled) }
    }

    fun setAllowHttpsCoverFetch(enabled: Boolean) {
        update { putBoolean(KEY_ALLOW_HTTPS_COVER, enabled) }
    }

    fun setMusicWhitelist(packages: Set<String>) {
        update { putStringSet(KEY_MUSIC_WHITELIST, packages.toSet()) }
    }

    fun toggleMusicWhitelistPackage(packageName: String, enabled: Boolean) {
        synchronized(prefsLock) {
            val next = current.musicWhitelist.toMutableSet()
            if (enabled) next.add(packageName) else next.remove(packageName)
            setMusicWhitelist(next)
        }
    }

    fun setMiuiAutostartConfirmed(confirmed: Boolean) {
        update { putBoolean(KEY_MIUI_AUTOSTART_CONFIRMED, confirmed) }
    }

    private object TokenCipher {
        private const val KEYSTORE_PROVIDER = "AndroidKeyStore"
        private const val KEY_ALIAS = "timetrace_paired_token_aes_v1"
        private const val TRANSFORMATION = "AES/GCM/NoPadding"
        private const val PREFIX = "v1:"
        private const val GCM_TAG_BITS = 128

        private fun getOrCreateKey(): SecretKey {
            val ks = KeyStore.getInstance(KEYSTORE_PROVIDER).apply { load(null) }
            val existing = ks.getKey(KEY_ALIAS, null) as? SecretKey
            if (existing != null) return existing

            val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE_PROVIDER)
            val spec = KeyGenParameterSpec.Builder(
                KEY_ALIAS,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build()
            gen.init(spec)
            return gen.generateKey()
        }

        fun encrypt(plain: String): String? = runCatching {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKey())
            val ivB64 = Base64.encodeToString(cipher.iv, Base64.NO_WRAP)
            val ctB64 = Base64.encodeToString(
                cipher.doFinal(plain.toByteArray(Charsets.UTF_8)),
                Base64.NO_WRAP
            )
            "$PREFIX$ivB64:$ctB64"
        }.getOrNull()

        fun decrypt(encoded: String): String? = runCatching {
            if (!encoded.startsWith(PREFIX)) return null
            val body = encoded.removePrefix(PREFIX)
            val parts = body.split(':')
            if (parts.size != 2) return null
            val iv = Base64.decode(parts[0], Base64.NO_WRAP)
            val ct = Base64.decode(parts[1], Base64.NO_WRAP)
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, getOrCreateKey(), GCMParameterSpec(GCM_TAG_BITS, iv))
            String(cipher.doFinal(ct), Charsets.UTF_8)
        }.getOrNull()
    }

    companion object {
        const val DEFAULT_SYNC_PORT = 47832
        private const val PREFS_NAME = "timetrace_companion_prefs"
        private const val KEY_DEVICE_ID = "device_id"
        private const val KEY_DEVICE_NAME = "device_name"
        private const val KEY_PAIRED_HOST = "paired_host"
        private const val KEY_PAIRED_PORT = "paired_port"
        private const val KEY_PAIRED_TOKEN = "paired_token"
        private const val KEY_PAIRED_TOKEN_ENC = "paired_token_enc"
        private const val KEY_PAIRED_PC_NAME = "paired_pc_name"
        private const val KEY_LAST_SYNC_TS = "last_sync_ts"
        private const val KEY_LAST_SYNC_SUMMARY = "last_sync_summary"
        private const val KEY_LAST_USAGE_EVENT_TS_MS = "last_usage_event_ts_ms"
        private const val KEY_OPEN_USAGE_PKG = "open_usage_pkg"
        private const val KEY_OPEN_USAGE_START_MS = "open_usage_start_ms"
        private const val KEY_FG_KEEP_ALIVE = "foreground_keep_alive_enabled"
        private const val KEY_ALLOW_HTTPS_COVER = "allow_https_cover_fetch"
        private const val KEY_MUSIC_WHITELIST = "music_whitelist"
        private const val KEY_MIUI_AUTOSTART_CONFIRMED = "miui_autostart_confirmed"

        private fun buildDefaultDeviceName(manufacturer: String, model: String): String {
            val cleanMfg = manufacturer.trim()
            val cleanModel = model.trim()
            if (cleanMfg.isEmpty()) return cleanModel
            if (cleanModel.startsWith(cleanMfg, ignoreCase = true)) return cleanModel
            val titledMfg = cleanMfg.replaceFirstChar { it.uppercase() }
            return "$titledMfg $cleanModel"
        }
    }
}
