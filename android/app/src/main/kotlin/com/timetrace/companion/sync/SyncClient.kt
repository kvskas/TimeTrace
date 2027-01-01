package com.timetrace.companion.sync

import com.google.gson.Gson
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.IOException
import java.util.concurrent.TimeUnit

class SyncClient(
    private val gson: Gson = Gson()
) {
    private val httpClient = OkHttpClient.Builder()
        .connectTimeout(5, TimeUnit.SECONDS)
        .readTimeout(15, TimeUnit.SECONDS)
        .writeTimeout(15, TimeUnit.SECONDS)
        .build()

    private val fastHttpClient = OkHttpClient.Builder()
        .connectTimeout(2, TimeUnit.SECONDS)
        .readTimeout(3, TimeUnit.SECONDS)
        .writeTimeout(3, TimeUnit.SECONDS)
        .build()

    private val jsonMediaType = "application/json; charset=utf-8".toMediaType()

    suspend fun ping(host: String, port: Int, token: String): Result<PingResponse> =
        withContext(Dispatchers.IO) {
            runCatching {
                val req = Request.Builder()
                    .url(buildUrl(host, port, "/api/v1/ping"))
                    .header("Authorization", "Bearer ${token.trim()}")
                    .get()
                    .build()
                httpClient.newCall(req).execute().use { resp ->
                    val bodyStr = resp.body?.string().orEmpty()
                    if (!resp.isSuccessful) {
                        throw IOException(extractError(resp.code, bodyStr))
                    }
                    gson.fromJson(bodyStr, PingResponse::class.java)
                        ?: throw IOException("PC 返回了空的响应")
                }
            }
        }

    suspend fun checkMissingCovers(
        host: String,
        port: Int,
        token: String,
        hashes: List<String>
    ): Result<List<String>> = withContext(Dispatchers.IO) {
        if (hashes.isEmpty()) return@withContext Result.success(emptyList())
        runCatching {
            val payloadJson = gson.toJson(CoverCheckRequest(hashes))
            val req = Request.Builder()
                .url(buildUrl(host, port, "/api/v1/sync/covers/check"))
                .header("Authorization", "Bearer ${token.trim()}")
                .post(payloadJson.toRequestBody(jsonMediaType))
                .build()
            httpClient.newCall(req).execute().use { resp ->
                val bodyStr = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) {
                    throw IOException(extractError(resp.code, bodyStr))
                }
                gson.fromJson(bodyStr, CoverCheckResponse::class.java)?.missing.orEmpty()
            }
        }
    }

    suspend fun pushPayload(
        host: String,
        port: Int,
        token: String,
        payloadJson: String
    ): Result<SyncImportResult> = withContext(Dispatchers.IO) {
        runCatching {
            val req = Request.Builder()
                .url(buildUrl(host, port, "/api/v1/sync/push"))
                .header("Authorization", "Bearer ${token.trim()}")
                .post(payloadJson.toRequestBody(jsonMediaType))
                .build()
            httpClient.newCall(req).execute().use { resp ->
                val bodyStr = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) {
                    throw IOException(extractError(resp.code, bodyStr))
                }
                gson.fromJson(bodyStr, SyncImportResult::class.java)
                    ?: throw IOException("PC 返回了空的同步结果")
            }
        }
    }

    suspend fun pushNowPlaying(
        host: String,
        port: Int,
        token: String,
        push: RemoteNowPlayingPush
    ): Result<Unit> = withContext(Dispatchers.IO) {
        runCatching {
            val payloadJson = gson.toJson(push)
            val req = Request.Builder()
                .url(buildUrl(host, port, "/api/v1/now-playing"))
                .header("Authorization", "Bearer ${token.trim()}")
                .post(payloadJson.toRequestBody(jsonMediaType))
                .build()
            fastHttpClient.newCall(req).execute().use { resp ->
                if (!resp.isSuccessful) {
                    throw IOException(extractError(resp.code, resp.body?.string().orEmpty()))
                }
            }
        }
    }

    suspend fun fetchCategories(
        host: String,
        port: Int,
        token: String
    ): Result<SyncCategoriesSnapshot> = withContext(Dispatchers.IO) {
        runCatching {
            val req = Request.Builder()
                .url(buildUrl(host, port, "/api/v1/sync/categories"))
                .header("Authorization", "Bearer ${token.trim()}")
                .get()
                .build()
            httpClient.newCall(req).execute().use { resp ->
                val bodyStr = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) {
                    throw IOException(extractError(resp.code, bodyStr))
                }
                gson.fromJson(bodyStr, SyncCategoriesSnapshot::class.java)
                    ?: SyncCategoriesSnapshot()
            }
        }
    }

    suspend fun pushCategoryChanges(
        host: String,
        port: Int,
        token: String,
        change: SyncCategoryChangeRequest
    ): Result<SyncCategoriesSnapshot> = withContext(Dispatchers.IO) {
        runCatching {
            val payloadJson = gson.toJson(change)
            val req = Request.Builder()
                .url(buildUrl(host, port, "/api/v1/sync/categories/push"))
                .header("Authorization", "Bearer ${token.trim()}")
                .post(payloadJson.toRequestBody(jsonMediaType))
                .build()
            httpClient.newCall(req).execute().use { resp ->
                val bodyStr = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) {
                    throw IOException(extractError(resp.code, bodyStr))
                }
                gson.fromJson(bodyStr, SyncCategoriesSnapshot::class.java)
                    ?: SyncCategoriesSnapshot()
            }
        }
    }

    private fun buildUrl(host: String, port: Int, path: String): String {
        val cleanHost = host.trim().removePrefix("http://").removePrefix("https://").trimEnd('/')
        return "http://$cleanHost:$port$path"
    }

    private fun extractError(code: Int, bodyStr: String): String {
        val parsed = runCatching { gson.fromJson(bodyStr, ErrorResponse::class.java)?.error }.getOrNull()
        if (!parsed.isNullOrBlank()) {
            return "HTTP $code：$parsed"
        }
        return when (code) {
            401 -> "配对密钥无效或已在 PC 端重置，请重新扫码配对"
            413 -> "单批同步数据过大（超过 16 MB 上限）"
            else -> "同步请求失败（HTTP $code）"
        }
    }
}
