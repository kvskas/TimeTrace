package com.timetrace.companion.data.db

import androidx.room.Entity
import androidx.room.Index
import androidx.room.PrimaryKey

@Entity(
    tableName = "categories",
    indices = [Index(value = ["name"], unique = true)]
)
data class CategoryEntity(
    @PrimaryKey(autoGenerate = true) val id: Long = 0,
    val remoteId: Long? = null,
    val name: String,
    val color: String,
    val isSystem: Boolean = false,
    val sortOrder: Int = 0
)

@Entity(tableName = "apps")
data class AppEntity(
    @PrimaryKey val packageName: String,
    val appKey: String,
    val displayName: String,
    val iconBase64: String? = null,
    val updatedAtTs: Long,
    val categoryName: String = "未分类",
    val categoryDirty: Boolean = false
)

@Entity(
    tableName = "usage_segments",
    indices = [
        Index(value = ["startTs"]),
        Index(value = ["endTs"]),
        Index(value = ["syncedAtTs"])
    ]
)
data class UsageSegmentEntity(
    @PrimaryKey val remoteUid: String,
    val packageName: String,
    val appKey: String,
    val startTs: Long,
    val endTs: Long,
    val syncedAtTs: Long? = null
)

@Entity(
    tableName = "media_plays",
    indices = [
        Index(value = ["startTs"]),
        Index(value = ["syncedAtTs"])
    ]
)
data class MediaPlayEntity(
    @PrimaryKey val remoteUid: String,
    val appKey: String,
    val sourceAppId: String,
    val title: String,
    val artist: String,
    val album: String,
    val coverHash: String? = null,
    val startTs: Long,
    val endTs: Long,
    val syncedAtTs: Long? = null
)
