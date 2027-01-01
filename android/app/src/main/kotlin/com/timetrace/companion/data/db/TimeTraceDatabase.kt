package com.timetrace.companion.data.db

import android.content.Context
import androidx.room.Database
import androidx.room.Room
import androidx.room.RoomDatabase
import androidx.room.migration.Migration
import androidx.sqlite.db.SupportSQLiteDatabase

@Database(
    entities = [
        CategoryEntity::class,
        AppEntity::class,
        UsageSegmentEntity::class,
        MediaPlayEntity::class
    ],
    version = 2,
    exportSchema = false
)
abstract class TimeTraceDatabase : RoomDatabase() {
    abstract fun categoryDao(): CategoryDao
    abstract fun appDao(): AppDao
    abstract fun usageSegmentDao(): UsageSegmentDao
    abstract fun mediaPlayDao(): MediaPlayDao

    companion object {
        val DEFAULT_CATEGORIES: List<CategoryEntity> = listOf(
            CategoryEntity(name = "音乐", color = "#EC4899", isSystem = false, sortOrder = 1),
            CategoryEntity(name = "社交", color = "#10B981", isSystem = false, sortOrder = 2),
            CategoryEntity(name = "娱乐", color = "#F59E0B", isSystem = false, sortOrder = 3),
            CategoryEntity(name = "游戏", color = "#6366F1", isSystem = false, sortOrder = 4),
            CategoryEntity(name = "工具", color = "#06B6D4", isSystem = false, sortOrder = 5),
            CategoryEntity(name = "学习", color = "#8B5CF6", isSystem = false, sortOrder = 6),
            CategoryEntity(name = "未分类", color = "#94A3B8", isSystem = true, sortOrder = 999)
        )

        val MIGRATION_1_2 = object : Migration(1, 2) {
            override fun migrate(db: SupportSQLiteDatabase) {
                db.execSQL(
                    """
                    CREATE TABLE IF NOT EXISTS `categories` (
                        `id` INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
                        `remoteId` INTEGER,
                        `name` TEXT NOT NULL,
                        `color` TEXT NOT NULL,
                        `isSystem` INTEGER NOT NULL,
                        `sortOrder` INTEGER NOT NULL
                    )
                    """.trimIndent()
                )
                db.execSQL(
                    "CREATE UNIQUE INDEX IF NOT EXISTS `index_categories_name` ON `categories` (`name`)"
                )
                db.execSQL(
                    "ALTER TABLE `apps` ADD COLUMN `categoryName` TEXT NOT NULL DEFAULT '未分类'"
                )
                db.execSQL(
                    "ALTER TABLE `apps` ADD COLUMN `categoryDirty` INTEGER NOT NULL DEFAULT 0"
                )
                seedDefaultCategoriesSql(db)
            }
        }

        private fun seedDefaultCategoriesSql(db: SupportSQLiteDatabase) {
            for (cat in DEFAULT_CATEGORIES) {
                db.execSQL(
                    "INSERT OR IGNORE INTO `categories` (`remoteId`, `name`, `color`, `isSystem`, `sortOrder`) VALUES (NULL, ?, ?, ?, ?)",
                    arrayOf<Any>(cat.name, cat.color, if (cat.isSystem) 1 else 0, cat.sortOrder)
                )
            }
        }

        @Volatile
        private var instance: TimeTraceDatabase? = null

        fun getInstance(context: Context): TimeTraceDatabase {
            return instance ?: synchronized(this) {
                instance ?: Room.databaseBuilder(
                    context.applicationContext,
                    TimeTraceDatabase::class.java,
                    "timetrace_companion.db"
                )
                    .addMigrations(MIGRATION_1_2)
                    .addCallback(object : Callback() {
                        override fun onCreate(db: SupportSQLiteDatabase) {
                            super.onCreate(db)
                            seedDefaultCategoriesSql(db)
                        }
                    })
                    .build()
                    .also { instance = it }
            }
        }
    }
}
