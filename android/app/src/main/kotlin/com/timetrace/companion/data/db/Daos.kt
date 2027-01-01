package com.timetrace.companion.data.db

import androidx.room.Dao
import androidx.room.Insert
import androidx.room.OnConflictStrategy
import androidx.room.Query
import androidx.room.Transaction
import kotlinx.coroutines.flow.Flow

@Dao
interface CategoryDao {
    @Query("SELECT * FROM categories ORDER BY isSystem ASC, sortOrder ASC, id ASC")
    fun observeAll(): Flow<List<CategoryEntity>>

    @Query("SELECT * FROM categories ORDER BY isSystem ASC, sortOrder ASC, id ASC")
    suspend fun getAll(): List<CategoryEntity>

    @Query("SELECT * FROM categories WHERE name = :name LIMIT 1")
    suspend fun getByName(name: String): CategoryEntity?

    @Insert(onConflict = OnConflictStrategy.IGNORE)
    suspend fun insertIgnore(category: CategoryEntity): Long

    @Insert(onConflict = OnConflictStrategy.IGNORE)
    suspend fun insertAllIgnore(categories: List<CategoryEntity>)

    @Query("UPDATE categories SET remoteId = :remoteId, color = :color, isSystem = :isSystem, sortOrder = :sortOrder WHERE name = :name")
    suspend fun updateByName(
        name: String,
        remoteId: Long?,
        color: String,
        isSystem: Boolean,
        sortOrder: Int
    )

    @Transaction
    suspend fun upsertByName(category: CategoryEntity) {
        val inserted = insertIgnore(category)
        if (inserted == -1L) {
            updateByName(
                name = category.name,
                remoteId = category.remoteId,
                color = category.color,
                isSystem = category.isSystem,
                sortOrder = category.sortOrder
            )
        }
    }

    @Query("DELETE FROM categories WHERE name = :name AND isSystem = 0")
    suspend fun deleteByName(name: String)

    @Query("DELETE FROM categories")
    suspend fun deleteAll()

    @Transaction
    suspend fun replaceAll(categories: List<CategoryEntity>) {
        deleteAll()
        insertAllIgnore(categories)
    }

    @Query("SELECT COUNT(*) FROM categories")
    suspend fun count(): Int
}

@Dao
interface AppDao {
    @Insert(onConflict = OnConflictStrategy.IGNORE)
    suspend fun insertAllIgnore(apps: List<AppEntity>)

    @Insert(onConflict = OnConflictStrategy.IGNORE)
    suspend fun insertIgnore(app: AppEntity): Long

    @Query("UPDATE apps SET appKey = :appKey, displayName = :displayName, iconBase64 = COALESCE(:iconBase64, iconBase64), updatedAtTs = :updatedAtTs WHERE packageName = :packageName")
    suspend fun updateMetadataPreservingCategory(
        packageName: String,
        appKey: String,
        displayName: String,
        iconBase64: String?,
        updatedAtTs: Long
    )

    @Transaction
    suspend fun upsertMetadata(app: AppEntity) {
        val row = insertIgnore(app)
        if (row == -1L) {
            updateMetadataPreservingCategory(
                packageName = app.packageName,
                appKey = app.appKey,
                displayName = app.displayName,
                iconBase64 = app.iconBase64,
                updatedAtTs = app.updatedAtTs
            )
        }
    }

    @Transaction
    suspend fun upsertMetadataAll(apps: List<AppEntity>) {
        apps.forEach { upsertMetadata(it) }
    }

    @Query("UPDATE apps SET categoryName = :categoryName, categoryDirty = :dirty WHERE packageName = :packageName")
    suspend fun updateCategory(packageName: String, categoryName: String, dirty: Boolean)

    @Query("UPDATE apps SET categoryName = :categoryName WHERE appKey = :appKey AND categoryDirty = 0")
    suspend fun applyRemoteCategoryIfClean(appKey: String, categoryName: String)

    @Query("UPDATE apps SET categoryName = :categoryName, categoryDirty = 0 WHERE appKey = :appKey")
    suspend fun applyRemoteCategory(appKey: String, categoryName: String)

    @Query("UPDATE apps SET categoryName = '未分类', categoryDirty = 0")
    suspend fun resetAllCategoriesToUncategorized()

    @Query("UPDATE apps SET categoryName = :toName, categoryDirty = :markDirty WHERE categoryName = :fromName")
    suspend fun reassignCategoryName(fromName: String, toName: String, markDirty: Boolean)

    @Query("SELECT * FROM apps WHERE categoryDirty = 1")
    suspend fun getDirtyCategoryApps(): List<AppEntity>

    @Query("UPDATE apps SET categoryDirty = 0 WHERE packageName IN (:packageNames)")
    suspend fun clearCategoryDirty(packageNames: List<String>)

    @Query("SELECT * FROM apps")
    suspend fun getAll(): List<AppEntity>

    @Query("SELECT * FROM apps WHERE packageName IN (:packages)")
    suspend fun getByPackages(packages: List<String>): List<AppEntity>

    @Query("SELECT * FROM apps WHERE packageName = :packageName LIMIT 1")
    suspend fun getByPackage(packageName: String): AppEntity?

    @Query("SELECT * FROM apps")
    fun observeAll(): Flow<List<AppEntity>>
}

@Dao
interface UsageSegmentDao {
    @Insert(onConflict = OnConflictStrategy.IGNORE)
    suspend fun insertAllIgnore(segments: List<UsageSegmentEntity>): List<Long>

    @Query("SELECT * FROM usage_segments WHERE syncedAtTs IS NULL ORDER BY startTs ASC")
    suspend fun getUnsynced(): List<UsageSegmentEntity>

    @Query("SELECT * FROM usage_segments ORDER BY startTs ASC")
    suspend fun getAll(): List<UsageSegmentEntity>

    @Query("SELECT * FROM usage_segments WHERE endTs > :rangeStartTs AND startTs < :rangeEndTs ORDER BY startTs ASC")
    fun observeOverlapping(rangeStartTs: Long, rangeEndTs: Long): Flow<List<UsageSegmentEntity>>

    @Query("UPDATE usage_segments SET syncedAtTs = :syncedAtTs WHERE remoteUid IN (:uids)")
    suspend fun markSynced(uids: List<String>, syncedAtTs: Long)

    @Query("SELECT COUNT(*) FROM usage_segments WHERE syncedAtTs IS NULL")
    fun countUnsynced(): Flow<Int>

    @Query("SELECT COUNT(*) FROM usage_segments WHERE syncedAtTs IS NULL")
    suspend fun countUnsyncedSync(): Int

    @Query("DELETE FROM usage_segments WHERE syncedAtTs IS NOT NULL AND syncedAtTs < :cutoffTs AND endTs < :cutoffTs")
    suspend fun deleteSyncedOlderThan(cutoffTs: Long): Int
}

@Dao
interface MediaPlayDao {
    @Insert(onConflict = OnConflictStrategy.IGNORE)
    suspend fun insertIgnore(play: MediaPlayEntity): Long

    @Query("SELECT * FROM media_plays WHERE syncedAtTs IS NULL ORDER BY startTs ASC")
    suspend fun getUnsynced(): List<MediaPlayEntity>

    @Query("SELECT * FROM media_plays ORDER BY startTs ASC")
    suspend fun getAll(): List<MediaPlayEntity>

    @Query("SELECT * FROM media_plays ORDER BY startTs DESC LIMIT :limit")
    fun observeRecent(limit: Int = 200): Flow<List<MediaPlayEntity>>

    @Query("UPDATE media_plays SET syncedAtTs = :syncedAtTs WHERE remoteUid IN (:uids)")
    suspend fun markSynced(uids: List<String>, syncedAtTs: Long)

    @Query("SELECT COUNT(*) FROM media_plays WHERE syncedAtTs IS NULL")
    fun countUnsynced(): Flow<Int>

    @Query("SELECT COUNT(*) FROM media_plays WHERE syncedAtTs IS NULL")
    suspend fun countUnsyncedSync(): Int

    @Query("SELECT DISTINCT coverHash FROM media_plays WHERE coverHash IS NOT NULL")
    suspend fun getAllReferencedCoverHashes(): List<String>

    @Query("SELECT coverHash FROM media_plays WHERE LOWER(TRIM(album)) = LOWER(TRIM(:album)) AND LOWER(TRIM(artist)) = LOWER(TRIM(:artist)) AND coverHash IS NOT NULL ORDER BY startTs DESC LIMIT 1")
    suspend fun findCoverByAlbumAndArtist(album: String, artist: String): String?

    @Query("SELECT coverHash FROM media_plays WHERE LOWER(TRIM(title)) = LOWER(TRIM(:title)) AND LOWER(TRIM(artist)) = LOWER(TRIM(:artist)) AND coverHash IS NOT NULL ORDER BY startTs DESC LIMIT 1")
    suspend fun findCoverByTitleAndArtist(title: String, artist: String): String?

    @Query("DELETE FROM media_plays WHERE syncedAtTs IS NOT NULL AND syncedAtTs < :cutoffTs AND endTs < :cutoffTs")
    suspend fun deleteSyncedOlderThan(cutoffTs: Long): Int
}
