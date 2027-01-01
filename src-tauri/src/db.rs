use crate::bootstrap;
use crate::models::{
    AppInfo, AppSettings, AppStat, BackupFileInfo, BackupKind, BackupSettings, Category,
    CategoryStat, ConflictMode, DeleteRangePreview, DeviceDurationStat, DeviceInfo, HomeStats,
    ManualSegmentPreview, ManualSegmentResult, MediaCleanupPreview, MediaCleanupResult,
    MediaRetentionSettings, MigrateMode, PatinaImportPreview, PatinaImportResult,
    PluginAudioSegment, PluginMediaPlay, PluginSegment, ReassignResult, RestoreBackupResult,
    SyncAppCategoryBinding, SyncCategoriesSnapshot, SyncCategoryItem, SyncImportResult,
    SyncPayload, TargetDirCheck, TimelineSegment,
};
use crate::patina_import;
use base64::Engine;
use chrono::{Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use parking_lot::{Mutex, RwLock};
use rusqlite::{backup::Backup, params, Connection, OpenFlags, OptionalExtension, Transaction};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, UNIX_EPOCH};

static MANUAL_APP_SEQ: AtomicU64 = AtomicU64::new(1);

pub const DB_FILENAME: &str = "timetrace.db";
pub const BACKUPS_DIR_NAME: &str = "backups";
pub const LOCAL_DEVICE_ID: &str = "local";
pub const LOCAL_DEVICE_NAME: &str = "本机电脑";
pub const UNCATEGORIZED_NAME: &str = "未分类";
pub const UNCATEGORIZED_COLOR: &str = "#94A3B8";

const PRE_UPGRADE_MAX_KEEP: usize = 5;
const PRE_RESTORE_MAX_KEEP: usize = 5;
const AUTO_BACKUP_MIN_INTERVAL_DAYS: u32 = 1;
const AUTO_BACKUP_MAX_INTERVAL_DAYS: u32 = 30;
const AUTO_BACKUP_MIN_RETENTION_DAYS: u32 = 1;
const AUTO_BACKUP_MAX_RETENTION_DAYS: u32 = 365;

pub struct Database {
    inner: Mutex<DbInner>,
    read_conn: Mutex<Option<Connection>>,
    data_dir: RwLock<PathBuf>,
}

struct DbInner {
    conn: Connection,
    data_dir: PathBuf,
    uncategorized_id: i64,
    android_uncategorized_id: i64,
}

impl Database {
    pub fn open(data_dir: PathBuf) -> Result<Self, String> {
        Self::open_with_version(data_dir, env!("CARGO_PKG_VERSION"))
    }

    pub fn open_with_version(data_dir: PathBuf, current_version: &str) -> Result<Self, String> {
        fs::create_dir_all(&data_dir)
            .map_err(|e| format!("Failed to create data directory {:?}: {}", data_dir, e))?;
        let db_path = data_dir.join(DB_FILENAME);
        let db_existed = db_path.exists()
            && fs::metadata(&db_path).map(|m| m.len() > 0).unwrap_or(false);
        let conn = open_connection(&db_path)?;
        if db_existed {
            maybe_backup_before_schema_init(&conn, &data_dir, current_version);
        }
        let (uncategorized_id, android_uncategorized_id) = init_schema(&conn)?;
        upsert_setting_conn(&conn, "last_app_version", current_version)?;
        let read_conn = open_read_connection(&db_path)?;
        Ok(Self {
            inner: Mutex::new(DbInner {
                conn,
                data_dir: data_dir.clone(),
                uncategorized_id,
                android_uncategorized_id,
            }),
            read_conn: Mutex::new(Some(read_conn)),
            data_dir: RwLock::new(data_dir),
        })
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.data_dir().join(BACKUPS_DIR_NAME)
    }

    pub fn data_dir(&self) -> PathBuf {
        self.data_dir.read().clone()
    }

    #[allow(dead_code)]
    pub fn db_path(&self) -> PathBuf {
        self.data_dir.read().join(DB_FILENAME)
    }

    /// Execute a read-only query on the dedicated WAL read connection without blocking writers.
    /// Lock hierarchy: `inner` -> `read_conn` -> `data_dir`. Callers must never hold `inner` here.
    fn with_read_conn<T, F>(&self, f: F) -> Result<T, String>
    where
        F: FnOnce(&Connection) -> Result<T, String>,
    {
        let mut guard = self.read_conn.lock();
        if guard.is_none() {
            let db_path = self.data_dir.read().join(DB_FILENAME);
            *guard = Some(open_read_connection(&db_path)?);
        }
        let conn = guard.as_ref().expect("read_conn initialized");
        f(conn)
    }

    pub fn checkpoint(&self) -> Result<(), String> {
        let inner = self.inner.lock();
        inner
            .conn
            .execute_batch("PRAGMA wal_checkpoint(PASSIVE);")
            .map_err(|e| format!("WAL checkpoint failed: {}", e))
    }

    pub fn checkpoint_truncate(&self) -> Result<(), String> {
        let inner = self.inner.lock();
        inner
            .conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .map_err(|e| format!("WAL truncate checkpoint failed: {}", e))
    }

    /// Upsert an application record and return (app_id, is_ignored).
    pub fn upsert_app(
        &self,
        app_key: &str,
        exe_name: &str,
        display_name: &str,
        exe_path: Option<&str>,
        icon_base64: Option<&str>,
        now_ts: i64,
    ) -> Result<(i64, bool), String> {
        let inner = self.inner.lock();
        let existing: Option<(i64, bool, Option<String>, String)> = inner
            .conn
            .query_row(
                "SELECT id, is_ignored, icon_base64, display_name FROM apps WHERE app_key = ?1",
                params![app_key],
                |row| Ok((row.get(0)?, row.get::<_, i64>(1)? != 0, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(|e| format!("Query app failed: {}", e))?;

        if let Some((id, is_ignored, existing_icon, existing_display)) = existing {
            let next_icon = if existing_icon.is_none() {
                icon_base64
            } else {
                None
            };
            let next_display = if existing_display.is_empty() && !display_name.is_empty() {
                display_name
            } else {
                &existing_display
            };
            if let Some(icon) = next_icon {
                inner
                    .conn
                    .execute(
                        "UPDATE apps SET exe_path = COALESCE(?1, exe_path), icon_base64 = ?2, display_name = ?3, last_seen_at = ?4 WHERE id = ?5",
                        params![exe_path, icon, next_display, now_ts, id],
                    )
                    .map_err(|e| format!("Update app failed: {}", e))?;
            } else {
                inner
                    .conn
                    .execute(
                        "UPDATE apps SET exe_path = COALESCE(?1, exe_path), display_name = ?2, last_seen_at = ?3 WHERE id = ?4",
                        params![exe_path, next_display, now_ts, id],
                    )
                    .map_err(|e| format!("Update app failed: {}", e))?;
            }
            return Ok((id, is_ignored));
        }

        inner
            .conn
            .execute(
                "INSERT INTO apps (app_key, exe_name, display_name, exe_path, icon_base64, category_id, is_ignored, first_seen_at, last_seen_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?7)",
                params![
                    app_key,
                    exe_name,
                    display_name,
                    exe_path,
                    icon_base64,
                    inner.uncategorized_id,
                    now_ts
                ],
            )
            .map_err(|e| format!("Insert app failed: {}", e))?;

        let id = inner.conn.last_insert_rowid();
        Ok((id, false))
    }

    pub fn is_app_ignored(&self, app_id: i64) -> Result<bool, String> {
        self.with_read_conn(|conn| {
            let val: Option<i64> = conn
                .query_row(
                    "SELECT is_ignored FROM apps WHERE id = ?1",
                    params![app_id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| format!("Query is_ignored failed: {}", e))?;
            Ok(val.unwrap_or(0) != 0)
        })
    }

    /// Insert a new active segment and return its row id.
    pub fn insert_segment(&self, app_id: i64, start_ts: i64, end_ts: i64) -> Result<i64, String> {
        let inner = self.inner.lock();
        inner
            .conn
            .execute(
                "INSERT INTO usage_segments (app_id, start_ts, end_ts) VALUES (?1, ?2, ?3)",
                params![app_id, start_ts, end_ts.max(start_ts)],
            )
            .map_err(|e| format!("Insert segment failed: {}", e))?;
        Ok(inner.conn.last_insert_rowid())
    }

    /// Update the end timestamp of an active segment.
    pub fn update_segment_end(&self, segment_id: i64, end_ts: i64) -> Result<(), String> {
        let inner = self.inner.lock();
        inner
            .conn
            .execute(
                "UPDATE usage_segments SET end_ts = MAX(start_ts, ?1) WHERE id = ?2",
                params![end_ts, segment_id],
            )
            .map_err(|e| format!("Update segment failed: {}", e))?;
        Ok(())
    }

    /// Delete a segment (used when < 1s jitter or idle rollback makes duration < 1s).
    pub fn delete_segment(&self, segment_id: i64) -> Result<(), String> {
        let inner = self.inner.lock();
        inner
            .conn
            .execute("DELETE FROM usage_segments WHERE id = ?1", params![segment_id])
            .map_err(|e| format!("Delete segment failed: {}", e))?;
        Ok(())
    }

    pub fn find_app_by_key(&self, app_key: &str) -> Result<Option<(i64, String, bool)>, String> {
        let normalized = app_key.trim().to_lowercase();
        if normalized.is_empty() {
            return Ok(None);
        }
        self.with_read_conn(|conn| {
            conn.query_row(
                "SELECT id, display_name, custom_alias, is_ignored FROM apps WHERE LOWER(app_key) = ?1 LIMIT 1",
                params![normalized],
                |row| {
                    let id: i64 = row.get(0)?;
                    let display_name: String = row.get(1)?;
                    let custom_alias: Option<String> = row.get(2)?;
                    let is_ignored = row.get::<_, i64>(3)? != 0;
                    let effective = custom_alias
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&display_name)
                        .to_string();
                    Ok((id, effective, is_ignored))
                },
            )
            .optional()
            .map_err(|e| format!("Find app by key failed: {}", e))
        })
    }

    // ==================== Audio Segments ====================

    pub fn insert_audio_segment(
        &self,
        app_id: i64,
        start_ts: i64,
        end_ts: i64,
    ) -> Result<i64, String> {
        let inner = self.inner.lock();
        inner
            .conn
            .execute(
                "INSERT INTO audio_segments (app_id, start_ts, end_ts) VALUES (?1, ?2, ?3)",
                params![app_id, start_ts, end_ts.max(start_ts)],
            )
            .map_err(|e| format!("Insert audio segment failed: {}", e))?;
        Ok(inner.conn.last_insert_rowid())
    }

    pub fn update_audio_segment_end(&self, segment_id: i64, end_ts: i64) -> Result<(), String> {
        let inner = self.inner.lock();
        inner
            .conn
            .execute(
                "UPDATE audio_segments SET end_ts = MAX(start_ts, ?1) WHERE id = ?2",
                params![end_ts, segment_id],
            )
            .map_err(|e| format!("Update audio segment failed: {}", e))?;
        Ok(())
    }

    pub fn delete_audio_segment(&self, segment_id: i64) -> Result<(), String> {
        let inner = self.inner.lock();
        inner
            .conn
            .execute("DELETE FROM audio_segments WHERE id = ?1", params![segment_id])
            .map_err(|e| format!("Delete audio segment failed: {}", e))?;
        Ok(())
    }

    pub fn query_audio_segments_lightweight(
        &self,
        start_ts: Option<i64>,
        end_ts: Option<i64>,
        app_ids: Option<&[i64]>,
    ) -> Result<Vec<PluginAudioSegment>, String> {
        self.query_audio_segments_for_device(start_ts, end_ts, app_ids, None)
    }

    pub fn query_audio_segments_for_device(
        &self,
        start_ts: Option<i64>,
        end_ts: Option<i64>,
        app_ids: Option<&[i64]>,
        device_id: Option<&str>,
    ) -> Result<Vec<PluginAudioSegment>, String> {
        if let (Some(s), Some(e)) = (start_ts, end_ts) {
            if e <= s {
                return Ok(Vec::new());
            }
        }

        let app_filter: Option<HashSet<i64>> = match app_ids {
            Some(ids) if ids.is_empty() => return Ok(Vec::new()),
            Some(ids) => Some(ids.iter().copied().collect()),
            None => None,
        };
        let norm_device = normalize_device_filter(device_id);

        self.with_read_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT s.id, s.app_id, s.start_ts, s.end_ts, s.device_id
                     FROM audio_segments s
                     JOIN apps a ON a.id = s.app_id
                     WHERE a.is_ignored = 0
                       AND (?1 IS NULL OR s.end_ts > ?1)
                       AND (?2 IS NULL OR s.start_ts < ?2)
                       AND (?3 IS NULL OR s.device_id = ?3)
                     ORDER BY s.start_ts ASC, s.id ASC",
                )
                .map_err(|e| format!("Prepare query_audio_segments_lightweight failed: {}", e))?;

            let rows = stmt
                .query_map(params![start_ts, end_ts, norm_device], |row| {
                    let id: i64 = row.get(0)?;
                    let app_id: i64 = row.get(1)?;
                    let raw_start: i64 = row.get(2)?;
                    let raw_end: i64 = row.get(3)?;
                    let row_device_id: String = row.get(4)?;
                    Ok((id, app_id, raw_start, raw_end, row_device_id))
                })
                .map_err(|e| format!("Query audio segments failed: {}", e))?;

            let mut list = Vec::new();
            for r in rows {
                let (id, app_id, raw_start, raw_end, row_device_id) =
                    r.map_err(|e| format!("Read audio segment row failed: {}", e))?;
                if let Some(ref allowed) = app_filter {
                    if !allowed.contains(&app_id) {
                        continue;
                    }
                }
                let clipped_start = start_ts.map_or(raw_start, |s| raw_start.max(s));
                let clipped_end = end_ts.map_or(raw_end, |e| raw_end.min(e));
                let duration_seconds = clipped_end - clipped_start;
                if duration_seconds <= 0 {
                    continue;
                }
                list.push(PluginAudioSegment {
                    id,
                    app_id,
                    start_ts: clipped_start,
                    end_ts: clipped_end,
                    duration_seconds,
                    device_id: row_device_id,
                });
            }
            Ok(list)
        })
    }

    // ==================== Media Plays ====================

    #[allow(clippy::too_many_arguments)]
    pub fn insert_media_play(
        &self,
        app_id: Option<i64>,
        source_app_id: &str,
        title: &str,
        artist: &str,
        album: &str,
        cover_hash: Option<&str>,
        start_ts: i64,
        end_ts: i64,
    ) -> Result<i64, String> {
        let covers_dir = crate::media_covers::media_covers_dir(&self.data_dir());
        let inner = self.inner.lock();
        let existing_canonical =
            find_existing_cover_for_track(&inner.conn, &covers_dir, title, artist, album);
        let final_cover = existing_canonical.as_deref().or(cover_hash);
        inner
            .conn
            .execute(
                "INSERT INTO media_plays (app_id, source_app_id, title, artist, album, cover_hash, start_ts, end_ts)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    app_id,
                    source_app_id,
                    title,
                    artist,
                    album,
                    final_cover,
                    start_ts,
                    end_ts.max(start_ts)
                ],
            )
            .map_err(|e| format!("Insert media play failed: {}", e))?;
        Ok(inner.conn.last_insert_rowid())
    }

    pub fn update_media_play_end(
        &self,
        play_id: i64,
        end_ts: i64,
        cover_hash: Option<&str>,
    ) -> Result<(), String> {
        let covers_dir = crate::media_covers::media_covers_dir(&self.data_dir());
        let inner = self.inner.lock();
        let resolved_cover: Option<String> = if let Some(raw_cover) = cover_hash {
            let meta: Option<(String, String, String)> = inner
                .conn
                .query_row(
                    "SELECT title, artist, album FROM media_plays WHERE id = ?1",
                    params![play_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()
                .ok()
                .flatten();
            if let Some((title, artist, album)) = meta {
                find_existing_cover_for_track(&inner.conn, &covers_dir, &title, &artist, &album)
                    .or_else(|| Some(raw_cover.to_string()))
            } else {
                Some(raw_cover.to_string())
            }
        } else {
            None
        };
        inner
            .conn
            .execute(
                "UPDATE media_plays
                 SET end_ts = MAX(start_ts, ?1),
                     cover_hash = COALESCE(cover_hash, ?2)
                 WHERE id = ?3",
                params![end_ts, resolved_cover, play_id],
            )
            .map_err(|e| format!("Update media play failed: {}", e))?;
        Ok(())
    }

    pub fn delete_media_play(&self, play_id: i64) -> Result<(), String> {
        let inner = self.inner.lock();
        inner
            .conn
            .execute("DELETE FROM media_plays WHERE id = ?1", params![play_id])
            .map_err(|e| format!("Delete media play failed: {}", e))?;
        Ok(())
    }

    pub fn query_media_plays(
        &self,
        start_ts: Option<i64>,
        end_ts: Option<i64>,
        app_ids: Option<&[i64]>,
    ) -> Result<Vec<PluginMediaPlay>, String> {
        self.query_media_plays_for_device(start_ts, end_ts, app_ids, None)
    }

    pub fn query_media_plays_for_device(
        &self,
        start_ts: Option<i64>,
        end_ts: Option<i64>,
        app_ids: Option<&[i64]>,
        device_id: Option<&str>,
    ) -> Result<Vec<PluginMediaPlay>, String> {
        if let (Some(s), Some(e)) = (start_ts, end_ts) {
            if e <= s {
                return Ok(Vec::new());
            }
        }

        let app_filter: Option<HashSet<i64>> = match app_ids {
            Some(ids) if ids.is_empty() => return Ok(Vec::new()),
            Some(ids) => Some(ids.iter().copied().collect()),
            None => None,
        };
        let norm_device = normalize_device_filter(device_id);

        self.with_read_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT m.id, m.app_id, m.source_app_id, m.title, m.artist, m.album,
                            m.cover_hash, m.start_ts, m.end_ts, m.device_id
                     FROM media_plays m
                     LEFT JOIN apps a ON a.id = m.app_id
                     WHERE (a.id IS NULL OR a.is_ignored = 0)
                       AND (?1 IS NULL OR m.end_ts > ?1)
                       AND (?2 IS NULL OR m.start_ts < ?2)
                       AND (?3 IS NULL OR m.device_id = ?3)
                     ORDER BY m.start_ts ASC, m.id ASC",
                )
                .map_err(|e| format!("Prepare query_media_plays failed: {}", e))?;

            let rows = stmt
                .query_map(params![start_ts, end_ts, norm_device], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, Option<i64>>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, Option<String>>(6)?,
                        row.get::<_, i64>(7)?,
                        row.get::<_, i64>(8)?,
                        row.get::<_, String>(9)?,
                    ))
                })
                .map_err(|e| format!("Query media plays failed: {}", e))?;

            let mut list = Vec::new();
            for r in rows {
                let (
                    id,
                    app_id,
                    source_app_id,
                    title,
                    artist,
                    album,
                    cover_hash,
                    raw_start,
                    raw_end,
                    row_device_id,
                ) = r.map_err(|e| format!("Read media play row failed: {}", e))?;
                if let Some(ref allowed) = app_filter {
                    match app_id {
                        Some(aid) if allowed.contains(&aid) => {}
                        _ => continue,
                    }
                }
                let clipped_start = start_ts.map_or(raw_start, |s| raw_start.max(s));
                let clipped_end = end_ts.map_or(raw_end, |e| raw_end.min(e));
                let duration_seconds = clipped_end - clipped_start;
                if duration_seconds <= 0 {
                    continue;
                }
                list.push(PluginMediaPlay {
                    id,
                    app_id,
                    source_app_id,
                    title,
                    artist,
                    album,
                    cover_hash,
                    start_ts: clipped_start,
                    end_ts: clipped_end,
                    duration_seconds,
                    device_id: row_device_id,
                });
            }
            Ok(list)
        })
    }

    /// Preview how many single-play expired tracks and orphan cover files would be cleaned up.
    pub fn preview_media_cleanup(
        &self,
        now_ts: i64,
        retention_days: u32,
        active_cover_hash: Option<&str>,
    ) -> Result<MediaCleanupPreview, String> {
        let protected: Vec<String> = active_cover_hash
            .into_iter()
            .map(|s| s.to_string())
            .collect();
        self.preview_media_cleanup_with_protected(now_ts, retention_days, &protected)
    }

    pub fn preview_media_cleanup_with_protected(
        &self,
        now_ts: i64,
        retention_days: u32,
        protected_covers: &[String],
    ) -> Result<MediaCleanupPreview, String> {
        let days = retention_days.clamp(1, 3650) as i64;
        let cutoff = now_ts.saturating_sub(days.saturating_mul(86_400));

        let data_dir = self.data_dir();
        let (eligible_count, remaining_hashes, unlinked_hashes) = self.with_read_conn(|conn| {
            let eligible_ids = query_eligible_single_play_ids(conn, cutoff)?;
            let eligible_set: HashSet<i64> = eligible_ids.iter().copied().collect();

            let mut stmt = conn
                .prepare("SELECT id, cover_hash FROM media_plays WHERE cover_hash IS NOT NULL")
                .map_err(|e| format!("Prepare cover ref scan failed: {}", e))?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))
                .map_err(|e| format!("Query cover refs failed: {}", e))?;

            let mut remaining = HashSet::new();
            let mut unlinked = HashSet::new();
            for r in rows {
                let (id, hash) = r.map_err(|e| format!("Read cover ref failed: {}", e))?;
                if !eligible_set.contains(&id) {
                    remaining.insert(hash);
                } else {
                    unlinked.insert(hash.trim().to_lowercase());
                }
            }
            for active in protected_covers {
                let trimmed = active.trim().to_lowercase();
                if !trimmed.is_empty() {
                    remaining.insert(trimmed);
                }
            }
            Ok((eligible_ids.len(), remaining, unlinked))
        })?;

        let orphans = crate::media_covers::find_orphan_covers_with_grace(
            &data_dir,
            &remaining_hashes,
            &unlinked_hashes,
            crate::media_covers::ORPHAN_GRACE_SECS,
        );
        let reclaimable_bytes: u64 = orphans.iter().map(|(_, sz)| *sz).sum();

        Ok(MediaCleanupPreview {
            eligible_plays: eligible_count,
            orphan_covers: orphans.len(),
            reclaimable_bytes,
        })
    }

    /// Delete single-play expired tracks (`COUNT(*) = 1` across all history and `MAX(end_ts) < cutoff`),
    /// record `last_media_cleanup_ts`, and remove unreferenced cover files from `media_covers/`.
    pub fn execute_media_cleanup(
        &self,
        now_ts: i64,
        retention_days: u32,
        active_cover_hash: Option<&str>,
    ) -> Result<MediaCleanupResult, String> {
        let protected: Vec<String> = active_cover_hash
            .into_iter()
            .map(|s| s.to_string())
            .collect();
        self.execute_media_cleanup_with_protected(now_ts, retention_days, &protected)
    }

    pub fn execute_media_cleanup_with_protected(
        &self,
        now_ts: i64,
        retention_days: u32,
        protected_covers: &[String],
    ) -> Result<MediaCleanupResult, String> {
        let days = retention_days.clamp(1, 3650) as i64;
        let cutoff = now_ts.saturating_sub(days.saturating_mul(86_400));

        let (deleted_plays, remaining_hashes, unlinked_hashes, data_dir) = {
            let mut inner = self.inner.lock();
            let eligible_ids = query_eligible_single_play_ids(&inner.conn, cutoff)?;
            let tx = inner
                .conn
                .transaction()
                .map_err(|e| format!("Begin media cleanup tx failed: {}", e))?;

            let mut deleted = 0usize;
            let mut unlinked = HashSet::new();
            for id in &eligible_ids {
                if let Ok(Some(h)) = tx
                    .query_row(
                        "SELECT cover_hash FROM media_plays WHERE id = ?1",
                        params![id],
                        |row| row.get::<_, Option<String>>(0),
                    )
                    .optional()
                {
                    if let Some(hash) = h {
                        let clean = hash.trim().to_lowercase();
                        if !clean.is_empty() {
                            unlinked.insert(clean);
                        }
                    }
                }
                deleted += tx
                    .execute("DELETE FROM media_plays WHERE id = ?1", params![id])
                    .map_err(|e| format!("Delete expired media play failed: {}", e))?;
            }

            tx.execute(
                "INSERT INTO settings (key, value) VALUES ('last_media_cleanup_ts', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![now_ts.to_string()],
            )
            .map_err(|e| format!("Update last_media_cleanup_ts failed: {}", e))?;

            let mut remaining = HashSet::new();
            {
                let mut stmt = tx
                    .prepare(
                        "SELECT DISTINCT cover_hash FROM media_plays WHERE cover_hash IS NOT NULL",
                    )
                    .map_err(|e| format!("Prepare remaining cover query failed: {}", e))?;
                let rows = stmt
                    .query_map([], |row| row.get::<_, String>(0))
                    .map_err(|e| format!("Query remaining covers failed: {}", e))?;
                for r in rows {
                    remaining.insert(r.map_err(|e| format!("Read remaining cover failed: {}", e))?);
                }
            }
            for active in protected_covers {
                let trimmed = active.trim().to_lowercase();
                if !trimmed.is_empty() {
                    remaining.insert(trimmed);
                }
            }

            tx.commit()
                .map_err(|e| format!("Commit media cleanup tx failed: {}", e))?;

            (deleted, remaining, unlinked, inner.data_dir.clone())
        };

        let (deleted_covers, reclaimed_bytes) =
            crate::media_covers::delete_orphan_covers_with_grace(
                &data_dir,
                &remaining_hashes,
                &unlinked_hashes,
                crate::media_covers::ORPHAN_GRACE_SECS,
            );

        Ok(MediaCleanupResult {
            deleted_plays,
            deleted_covers,
            reclaimed_bytes,
        })
    }

    /// Run scheduled media cleanup if enabled and at least 24 hours elapsed since last run.
    pub fn maybe_run_scheduled_media_cleanup(
        &self,
        now_ts: i64,
        active_cover_hash: Option<&str>,
    ) -> Result<Option<MediaCleanupResult>, String> {
        let settings = self.get_media_retention_settings()?;
        if !settings.enabled {
            return Ok(None);
        }
        let last_ts = self.get_last_media_cleanup_ts()?;
        if last_ts > 0 && now_ts - last_ts < 86_400 {
            return Ok(None);
        }
        let res = self.execute_media_cleanup(now_ts, settings.retention_days, active_cover_hash)?;
        Ok(Some(res))
    }

    // ==================== Settings ====================

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, String> {
        self.with_read_conn(|conn| {
            conn.query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Get setting {} failed: {}", key, e))
        })
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        let inner = self.inner.lock();
        inner
            .conn
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(|e| format!("Set setting {} failed: {}", key, e))?;
        Ok(())
    }

    pub fn get_settings(&self, autostart_actual: bool) -> Result<AppSettings, String> {
        let idle = self
            .get_setting("idle_threshold_minutes")?
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(5)
            .clamp(1, 60);
        let show_tray_icon = self
            .get_setting("show_tray_icon")?
            .map(|v| v != "false")
            .unwrap_or(true);
        let theme = self
            .get_setting("theme")?
            .filter(|v| matches!(v.as_str(), "system" | "light" | "dark"))
            .unwrap_or_else(|| "system".to_string());
        let data_dir = self.data_dir().to_string_lossy().to_string();

        Ok(AppSettings {
            idle_threshold_minutes: idle,
            show_tray_icon,
            theme,
            autostart: autostart_actual,
            data_dir,
        })
    }

    // ==================== Automated Backups & Snapshots ====================

    pub fn get_backup_settings(&self) -> Result<BackupSettings, String> {
        let auto_backup_enabled = self
            .get_setting("auto_backup_enabled")?
            .map(|v| v != "false")
            .unwrap_or(true);
        let interval_days = self
            .get_setting("auto_backup_interval_days")?
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(1)
            .clamp(AUTO_BACKUP_MIN_INTERVAL_DAYS, AUTO_BACKUP_MAX_INTERVAL_DAYS);
        let retention_days = self
            .get_setting("auto_backup_retention_days")?
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(14)
            .clamp(
                AUTO_BACKUP_MIN_RETENTION_DAYS,
                AUTO_BACKUP_MAX_RETENTION_DAYS,
            );
        let pre_upgrade_backup_enabled = self
            .get_setting("pre_upgrade_backup_enabled")?
            .map(|v| v != "false")
            .unwrap_or(true);
        let last_auto_backup_ts = self
            .get_setting("last_auto_backup_ts")?
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|&ts| ts > 0);
        let backups_dir = self.backups_dir().to_string_lossy().to_string();

        Ok(BackupSettings {
            auto_backup_enabled,
            interval_days,
            retention_days,
            pre_upgrade_backup_enabled,
            last_auto_backup_ts,
            backups_dir,
        })
    }

    pub fn update_backup_settings(
        &self,
        auto_backup_enabled: bool,
        interval_days: u32,
        retention_days: u32,
        pre_upgrade_backup_enabled: bool,
    ) -> Result<BackupSettings, String> {
        let clamped_interval =
            interval_days.clamp(AUTO_BACKUP_MIN_INTERVAL_DAYS, AUTO_BACKUP_MAX_INTERVAL_DAYS);
        let clamped_retention = retention_days.clamp(
            AUTO_BACKUP_MIN_RETENTION_DAYS,
            AUTO_BACKUP_MAX_RETENTION_DAYS,
        );
        self.set_setting(
            "auto_backup_enabled",
            if auto_backup_enabled { "true" } else { "false" },
        )?;
        self.set_setting("auto_backup_interval_days", &clamped_interval.to_string())?;
        self.set_setting("auto_backup_retention_days", &clamped_retention.to_string())?;
        self.set_setting(
            "pre_upgrade_backup_enabled",
            if pre_upgrade_backup_enabled {
                "true"
            } else {
                "false"
            },
        )?;
        self.get_backup_settings()
    }

    pub fn list_backups(&self) -> Result<Vec<BackupFileInfo>, String> {
        list_backups_in_dir(&self.backups_dir())
    }

    pub fn create_manual_backup(&self, now_ts: i64) -> Result<BackupFileInfo, String> {
        let pending = {
            let inner = self.inner.lock();
            copy_backup_to_tmp(&inner.conn, &inner.data_dir, BackupKind::Manual, None, now_ts)?
        };
        verify_and_finalize_backup(pending)
    }

    pub fn is_scheduled_backup_due(&self, now_ts: i64) -> Result<bool, String> {
        let settings = self.get_backup_settings()?;
        if !settings.auto_backup_enabled {
            return Ok(false);
        }
        let today = local_date_from_ts(now_ts);
        if let Some(date_str) = self.get_setting("last_auto_backup_date")? {
            if let Ok(last_date) = NaiveDate::parse_from_str(date_str.trim(), "%Y-%m-%d") {
                let diff = (today - last_date).num_days();
                return Ok(diff >= settings.interval_days as i64);
            }
        }
        match settings.last_auto_backup_ts {
            None => Ok(true),
            Some(last_ts) => Ok(now_ts - last_ts >= (settings.interval_days as i64) * 86_400),
        }
    }

    pub fn maybe_run_scheduled_backup(&self, now_ts: i64) -> Result<Option<BackupFileInfo>, String> {
        if !self.is_scheduled_backup_due(now_ts)? {
            return Ok(None);
        }
        let retention_days = self.get_backup_settings()?.retention_days;
        let pending = {
            let inner = self.inner.lock();
            copy_backup_to_tmp(
                &inner.conn,
                &inner.data_dir,
                BackupKind::Scheduled,
                None,
                now_ts,
            )?
        };
        let backups_dir = pending.final_path.parent().map(Path::to_path_buf).unwrap_or_else(|| self.backups_dir());
        let info = verify_and_finalize_backup(pending)?;
        self.set_setting("last_auto_backup_ts", &now_ts.to_string())?;
        self.set_setting("last_auto_backup_date", &local_ymd_from_ts(now_ts))?;
        prune_scheduled_backups(&backups_dir, now_ts, retention_days);
        Ok(Some(info))
    }

    pub fn delete_backup(&self, file_name: &str) -> Result<(), String> {
        validate_backup_file_name(file_name)?;
        let path = self.backups_dir().join(file_name);
        if !path.is_file() {
            return Err("备份文件不存在".to_string());
        }
        fs::remove_file(&path).map_err(|e| format!("删除备份文件失败: {}", e))?;
        Ok(())
    }

    pub fn restore_from_backup(&self, file_name: &str) -> Result<RestoreBackupResult, String> {
        validate_backup_file_name(file_name)?;
        let backups_dir = self.backups_dir();
        let backup_path = backups_dir.join(file_name);
        if !backup_path.is_file() {
            return Err("目标备份文件不存在".to_string());
        }

        // Validate candidate backup BEFORE locking the live database writer
        let src_conn = Connection::open(&backup_path)
            .map_err(|e| format!("无法打开备份文件 {:?}: {}", backup_path, e))?;
        let src_check: String = src_conn
            .query_row("PRAGMA integrity_check;", [], |row| row.get(0))
            .map_err(|e| format!("备份文件完整性校验失败: {}", e))?;
        if src_check != "ok" {
            return Err(format!("备份文件已损坏: {}", src_check));
        }
        for table in ["apps", "categories", "usage_segments", "settings"] {
            let exists: i64 = src_conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    params![table],
                    |row| row.get(0),
                )
                .map_err(|e| format!("校验备份表结构失败: {}", e))?;
            if exists == 0 {
                return Err(format!("备份文件缺少核心数据表: {}", table));
            }
        }

        let safety = {
            let mut inner = self.inner.lock();
            // Close read_conn before overwriting the live database via SQLite Backup API
            *self.read_conn.lock() = None;

            // Create safety snapshot of current live database before overwriting
            let safety = create_backup_from_conn(
                &inner.conn,
                &inner.data_dir,
                BackupKind::PreRestore,
                None,
                Utc::now().timestamp(),
            )?;
            prune_backups_by_kind_count(&backups_dir, BackupKind::PreRestore, PRE_RESTORE_MAX_KEEP);

            // Restore contents from backup snapshot into live connection
            {
                let backup = Backup::new(&src_conn, &mut inner.conn)
                    .map_err(|e| format!("初始化数据库恢复失败: {}", e))?;
                backup
                    .run_to_completion(100, Duration::from_millis(10), None)
                    .map_err(|e| format!("执行数据库恢复失败: {}", e))?;
            }
            drop(src_conn);

            let _ = inner.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            let (new_uncat_id, new_android_uncat_id) = init_schema(&inner.conn)?;
            upsert_setting_conn(&inner.conn, "last_app_version", env!("CARGO_PKG_VERSION"))?;
            inner.uncategorized_id = new_uncat_id;
            inner.android_uncategorized_id = new_android_uncat_id;
            safety
        };

        // Run post-restore integrity check on the read connection outside the write lock
        let check: String = self.with_read_conn(|conn| {
            conn.query_row("PRAGMA integrity_check;", [], |row| row.get(0))
                .map_err(|e| format!("恢复后完整性校验失败: {}", e))
        })?;
        if check != "ok" {
            return Err(format!("恢复后数据库校验异常: {}", check));
        }

        Ok(RestoreBackupResult {
            restored_file_name: file_name.to_string(),
            safety_backup_file_name: safety.file_name,
        })
    }

    pub fn get_enabled_plugins(&self) -> Result<HashSet<String>, String> {
        let raw = self.get_setting("enabled_plugins")?;
        let Some(json) = raw else {
            return Ok(HashSet::new());
        };
        let list: Vec<String> = serde_json::from_str(&json).unwrap_or_default();
        Ok(list.into_iter().collect())
    }

    pub fn set_plugin_enabled(
        &self,
        plugin_id: &str,
        enabled: bool,
    ) -> Result<Vec<String>, String> {
        let mut set = self.get_enabled_plugins()?;
        if enabled {
            set.insert(plugin_id.to_string());
        } else {
            set.remove(plugin_id);
        }
        let mut sorted: Vec<String> = set.into_iter().collect();
        sorted.sort();
        let json = serde_json::to_string(&sorted)
            .map_err(|e| format!("Serialize enabled_plugins failed: {}", e))?;
        self.set_setting("enabled_plugins", &json)?;
        Ok(sorted)
    }

    pub fn get_media_tracked_app_keys(&self) -> Result<HashSet<String>, String> {
        let raw = self.get_setting("media_tracked_app_keys")?;
        let Some(json) = raw else {
            return Ok(HashSet::new());
        };
        let list: Vec<String> = serde_json::from_str(&json).unwrap_or_default();
        Ok(list
            .into_iter()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect())
    }

    pub fn set_media_tracked_app_keys(&self, app_keys: &[String]) -> Result<Vec<String>, String> {
        let mut set = HashSet::new();
        for key in app_keys {
            let trimmed = key.trim().to_lowercase();
            if !trimmed.is_empty() {
                set.insert(trimmed);
            }
        }
        let mut sorted: Vec<String> = set.into_iter().collect();
        sorted.sort();
        let json = serde_json::to_string(&sorted)
            .map_err(|e| format!("Serialize media_tracked_app_keys failed: {}", e))?;
        self.set_setting("media_tracked_app_keys", &json)?;
        Ok(sorted)
    }

    pub fn get_media_retention_settings(&self) -> Result<MediaRetentionSettings, String> {
        let enabled = self
            .get_setting("media_prune_enabled")?
            .map(|v| v != "false")
            .unwrap_or(true);
        let retention_days = self
            .get_setting("media_prune_days")?
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(30)
            .clamp(1, 3650);
        Ok(MediaRetentionSettings {
            enabled,
            retention_days,
        })
    }

    pub fn set_media_retention_settings(
        &self,
        enabled: bool,
        retention_days: u32,
    ) -> Result<MediaRetentionSettings, String> {
        let clamped = retention_days.clamp(1, 3650);
        self.set_setting("media_prune_enabled", if enabled { "true" } else { "false" })?;
        self.set_setting("media_prune_days", &clamped.to_string())?;
        Ok(MediaRetentionSettings {
            enabled,
            retention_days: clamped,
        })
    }

    pub fn get_last_media_cleanup_ts(&self) -> Result<i64, String> {
        Ok(self
            .get_setting("last_media_cleanup_ts")?
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0))
    }

    pub fn set_last_media_cleanup_ts(&self, ts: i64) -> Result<(), String> {
        self.set_setting("last_media_cleanup_ts", &ts.to_string())
    }

    // ==================== Categories ====================

    pub fn list_categories(&self) -> Result<Vec<Category>, String> {
        self.list_categories_for_device(None)
    }

    pub fn list_categories_for_device(
        &self,
        device_id: Option<&str>,
    ) -> Result<Vec<Category>, String> {
        let norm_device = normalize_device_filter(device_id);
        let (sql, bind_platform): (&str, Option<&str>) = match norm_device.as_deref() {
            None => (
                "SELECT c.id, c.name, c.color, c.is_system, c.sort_order,
                        (SELECT COUNT(*) FROM apps a WHERE a.category_id = c.id AND a.is_ignored = 0) AS app_count,
                        c.platform
                 FROM categories c
                 ORDER BY CASE WHEN c.platform = 'windows' THEN 0 ELSE 1 END,
                          c.is_system ASC, c.sort_order ASC, c.id ASC",
                None,
            ),
            Some("local") => (
                "SELECT c.id, c.name, c.color, c.is_system, c.sort_order,
                        (SELECT COUNT(*) FROM apps a WHERE a.category_id = c.id AND a.is_ignored = 0) AS app_count,
                        c.platform
                 FROM categories c
                 WHERE c.platform = ?1
                 ORDER BY c.is_system ASC, c.sort_order ASC, c.id ASC",
                Some("windows"),
            ),
            Some(_) => (
                "SELECT c.id, c.name, c.color, c.is_system, c.sort_order,
                        (SELECT COUNT(*) FROM apps a WHERE a.category_id = c.id AND a.is_ignored = 0) AS app_count,
                        c.platform
                 FROM categories c
                 WHERE c.platform = ?1
                 ORDER BY c.is_system ASC, c.sort_order ASC, c.id ASC",
                Some("android"),
            ),
        };

        self.with_read_conn(|conn| {
            let mut stmt = conn
                .prepare(sql)
                .map_err(|e| format!("Prepare list_categories failed: {}", e))?;

            let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<Category> {
                Ok(Category {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    color: row.get(2)?,
                    is_system: row.get::<_, i64>(3)? != 0,
                    sort_order: row.get(4)?,
                    app_count: row.get(5)?,
                    platform: row.get(6)?,
                })
            };

            let mut list = Vec::new();
            if let Some(p) = bind_platform {
                let rows = stmt
                    .query_map(params![p], map_row)
                    .map_err(|e| format!("Query categories failed: {}", e))?;
                for item in rows {
                    list.push(item.map_err(|e| format!("Row read failed: {}", e))?);
                }
            } else {
                let rows = stmt
                    .query_map([], map_row)
                    .map_err(|e| format!("Query categories failed: {}", e))?;
                for item in rows {
                    list.push(item.map_err(|e| format!("Row read failed: {}", e))?);
                }
            }
            Ok(list)
        })
    }

    pub fn create_category(&self, name: &str, color: &str) -> Result<Category, String> {
        self.create_category_for_platform(name, color, "windows")
    }

    pub fn create_category_for_platform(
        &self,
        name: &str,
        color: &str,
        platform: &str,
    ) -> Result<Category, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("分类名称不能为空".to_string());
        }
        let norm_platform = if platform.trim().eq_ignore_ascii_case("android") {
            "android"
        } else {
            "windows"
        };
        let inner = self.inner.lock();
        let max_order: i64 = inner
            .conn
            .query_row(
                "SELECT COALESCE(MAX(sort_order), 0) FROM categories WHERE platform = ?1 AND is_system = 0",
                params![norm_platform],
                |row| row.get(0),
            )
            .unwrap_or(0);
        let now = Utc::now().timestamp();
        inner
            .conn
            .execute(
                "INSERT INTO categories (name, color, is_system, sort_order, created_at, platform) VALUES (?1, ?2, 0, ?3, ?4, ?5)",
                params![trimmed, color, max_order + 1, now, norm_platform],
            )
            .map_err(|e| {
                if e.to_string().contains("UNIQUE") {
                    "当前设备下该分类名称已存在".to_string()
                } else {
                    format!("创建分类失败: {}", e)
                }
            })?;
        let id = inner.conn.last_insert_rowid();
        Ok(Category {
            id,
            name: trimmed.to_string(),
            color: color.to_string(),
            is_system: false,
            sort_order: max_order + 1,
            app_count: 0,
            platform: norm_platform.to_string(),
        })
    }

    pub fn update_category(&self, id: i64, name: &str, color: &str) -> Result<(), String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("分类名称不能为空".to_string());
        }
        let inner = self.inner.lock();
        let is_system: i64 = inner
            .conn
            .query_row(
                "SELECT is_system FROM categories WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .map_err(|_| "分类不存在".to_string())?;

        if is_system != 0 {
            // System category ("未分类") allows color customization, keeps name stable
            inner
                .conn
                .execute(
                    "UPDATE categories SET color = ?1 WHERE id = ?2",
                    params![color, id],
                )
                .map_err(|e| format!("更新分类颜色失败: {}", e))?;
        } else {
            inner
                .conn
                .execute(
                    "UPDATE categories SET name = ?1, color = ?2 WHERE id = ?3",
                    params![trimmed, color, id],
                )
                .map_err(|e| {
                    if e.to_string().contains("UNIQUE") {
                        "当前设备下该分类名称已存在".to_string()
                    } else {
                        format!("更新分类失败: {}", e)
                    }
                })?;
        }
        Ok(())
    }

    pub fn delete_category(&self, id: i64) -> Result<(), String> {
        let mut inner = self.inner.lock();
        let (is_system, platform): (i64, String) = inner
            .conn
            .query_row(
                "SELECT is_system, platform FROM categories WHERE id = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|_| "分类不存在".to_string())?;
        if is_system != 0 {
            return Err("系统默认「未分类」不可删除".to_string());
        }
        let uncat_id = if platform == "android" {
            inner.android_uncategorized_id
        } else {
            inner.uncategorized_id
        };
        let tx = inner
            .conn
            .transaction()
            .map_err(|e| format!("Begin tx failed: {}", e))?;
        tx.execute(
            "UPDATE apps SET category_id = ?1 WHERE category_id = ?2",
            params![uncat_id, id],
        )
        .map_err(|e| format!("Reassign apps failed: {}", e))?;
        tx.execute("DELETE FROM categories WHERE id = ?1", params![id])
            .map_err(|e| format!("Delete category failed: {}", e))?;
        tx.commit().map_err(|e| format!("Commit tx failed: {}", e))?;
        Ok(())
    }

    // ==================== Apps ====================

    pub fn list_apps(&self, include_ignored: bool) -> Result<Vec<AppInfo>, String> {
        self.list_apps_for_device(include_ignored, None)
    }

    pub fn list_apps_for_device(
        &self,
        include_ignored: bool,
        device_id: Option<&str>,
    ) -> Result<Vec<AppInfo>, String> {
        let norm_device = normalize_device_filter(device_id);
        let ignored_clause = if include_ignored {
            ""
        } else {
            " AND a.is_ignored = 0"
        };

        let (sql, bind_device): (String, Option<String>) = match norm_device.as_deref() {
            None => (
                format!(
                    "SELECT a.id, a.app_key, a.exe_name, a.display_name, a.custom_alias, a.exe_path,
                            a.icon_base64, a.category_id, c.name, c.color, a.is_ignored, a.platform,
                            a.first_seen_at, a.last_seen_at,
                            COALESCE((SELECT SUM(MAX(0, s.end_ts - s.start_ts)) FROM usage_segments s WHERE s.app_id = a.id), 0) AS total_seconds
                     FROM apps a
                     JOIN categories c ON c.id = a.category_id
                     WHERE 1 = 1{}
                     ORDER BY total_seconds DESC, a.last_seen_at DESC",
                    ignored_clause
                ),
                None,
            ),
            Some("local") => (
                format!(
                    "SELECT a.id, a.app_key, a.exe_name, a.display_name, a.custom_alias, a.exe_path,
                            a.icon_base64, a.category_id, c.name, c.color, a.is_ignored, a.platform,
                            a.first_seen_at, a.last_seen_at,
                            COALESCE((SELECT SUM(MAX(0, s.end_ts - s.start_ts)) FROM usage_segments s WHERE s.app_id = a.id AND s.device_id = ?1), 0) AS total_seconds
                     FROM apps a
                     JOIN categories c ON c.id = a.category_id
                     WHERE a.platform = 'windows'{}
                     ORDER BY total_seconds DESC, a.last_seen_at DESC",
                    ignored_clause
                ),
                Some("local".to_string()),
            ),
            Some(dev_id) => (
                format!(
                    "SELECT a.id, a.app_key, a.exe_name, a.display_name, a.custom_alias, a.exe_path,
                            a.icon_base64, a.category_id, c.name, c.color, a.is_ignored, a.platform,
                            a.first_seen_at, a.last_seen_at,
                            COALESCE((SELECT SUM(MAX(0, s.end_ts - s.start_ts)) FROM usage_segments s WHERE s.app_id = a.id AND s.device_id = ?1), 0) AS total_seconds
                     FROM apps a
                     JOIN categories c ON c.id = a.category_id
                     WHERE a.platform = 'android'
                       AND (
                         EXISTS(SELECT 1 FROM usage_segments s WHERE s.app_id = a.id AND s.device_id = ?1)
                         OR EXISTS(SELECT 1 FROM media_plays m WHERE m.app_id = a.id AND m.device_id = ?1)
                         OR EXISTS(SELECT 1 FROM audio_segments au WHERE au.app_id = a.id AND au.device_id = ?1)
                       ){}
                     ORDER BY total_seconds DESC, a.last_seen_at DESC",
                    ignored_clause
                ),
                Some(dev_id.to_string()),
            ),
        };

        self.with_read_conn(|conn| {
            let mut stmt = conn
                .prepare(&sql)
                .map_err(|e| format!("Prepare list_apps failed: {}", e))?;
            let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<AppInfo> {
                let display_name: String = row.get(3)?;
                let custom_alias: Option<String> = row.get(4)?;
                let effective_name = custom_alias
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&display_name)
                    .to_string();
                Ok(AppInfo {
                    id: row.get(0)?,
                    app_key: row.get(1)?,
                    exe_name: row.get(2)?,
                    display_name,
                    custom_alias,
                    effective_name,
                    exe_path: row.get(5)?,
                    icon_base64: row.get(6)?,
                    category_id: row.get(7)?,
                    category_name: row.get(8)?,
                    category_color: row.get(9)?,
                    is_ignored: row.get::<_, i64>(10)? != 0,
                    platform: row.get(11)?,
                    first_seen_at: row.get(12)?,
                    last_seen_at: row.get(13)?,
                    total_seconds: row.get(14)?,
                })
            };

            let mut list = Vec::new();
            if let Some(dev_id) = bind_device {
                let rows = stmt
                    .query_map(params![dev_id], map_row)
                    .map_err(|e| format!("Query apps failed: {}", e))?;
                for item in rows {
                    list.push(item.map_err(|e| format!("Row read failed: {}", e))?);
                }
            } else {
                let rows = stmt
                    .query_map([], map_row)
                    .map_err(|e| format!("Query apps failed: {}", e))?;
                for item in rows {
                    list.push(item.map_err(|e| format!("Row read failed: {}", e))?);
                }
            }
            Ok(list)
        })
    }

    pub fn assign_app_category(&self, app_ids: &[i64], category_id: i64) -> Result<(), String> {
        if app_ids.is_empty() {
            return Ok(());
        }
        let mut inner = self.inner.lock();
        let cat_platform: Option<String> = inner
            .conn
            .query_row(
                "SELECT platform FROM categories WHERE id = ?1",
                params![category_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Check category failed: {}", e))?;
        let Some(cat_platform) = cat_platform else {
            return Err("目标分类不存在".to_string());
        };

        let tx = inner
            .conn
            .transaction()
            .map_err(|e| format!("Begin tx failed: {}", e))?;
        for &app_id in app_ids {
            let app_platform: Option<String> = tx
                .query_row(
                    "SELECT platform FROM apps WHERE id = ?1",
                    params![app_id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| format!("Check app platform failed: {}", e))?;
            let Some(app_platform) = app_platform else {
                return Err(format!("应用不存在 (id={})", app_id));
            };
            if app_platform != cat_platform {
                return Err(format!(
                    "不能跨平台分配分类：应用平台 ({}) 与分类平台 ({}) 不一致",
                    app_platform, cat_platform
                ));
            }
            tx.execute(
                "UPDATE apps SET category_id = ?1 WHERE id = ?2",
                params![category_id, app_id],
            )
            .map_err(|e| format!("Update app category failed: {}", e))?;
        }
        tx.commit().map_err(|e| format!("Commit tx failed: {}", e))?;
        Ok(())
    }

    pub fn set_app_alias(&self, app_id: i64, alias: Option<&str>) -> Result<(), String> {
        let cleaned = alias.map(str::trim).filter(|s| !s.is_empty());
        let inner = self.inner.lock();
        inner
            .conn
            .execute(
                "UPDATE apps SET custom_alias = ?1 WHERE id = ?2",
                params![cleaned, app_id],
            )
            .map_err(|e| format!("Update alias failed: {}", e))?;
        Ok(())
    }

    pub fn set_app_ignored(&self, app_id: i64, ignored: bool) -> Result<(), String> {
        let inner = self.inner.lock();
        inner
            .conn
            .execute(
                "UPDATE apps SET is_ignored = ?1 WHERE id = ?2",
                params![if ignored { 1 } else { 0 }, app_id],
            )
            .map_err(|e| format!("Update ignored failed: {}", e))?;
        Ok(())
    }

    /// Add an executable name manually to ignore list (creates app record if absent).
    pub fn add_ignored_app_by_key(&self, exe_or_key: &str) -> Result<i64, String> {
        let raw = exe_or_key.trim();
        if raw.is_empty() {
            return Err("应用进程名不能为空".to_string());
        }
        let normalized_key = if raw.to_lowercase().starts_with("uwp:") {
            raw.to_lowercase()
        } else {
            let lower = raw.to_lowercase();
            if lower.ends_with(".exe") {
                lower
            } else {
                format!("{}.exe", lower)
            }
        };
        let display_name = normalized_key
            .trim_end_matches(".exe")
            .to_string();
        let now = Utc::now().timestamp();
        let (app_id, _) = self.upsert_app(
            &normalized_key,
            &normalized_key,
            &display_name,
            None,
            None,
            now,
        )?;
        self.set_app_ignored(app_id, true)?;
        Ok(app_id)
    }

    pub fn find_app_summary_by_key(
        &self,
        app_key: &str,
    ) -> Result<Option<(i64, String, i64)>, String> {
        self.with_read_conn(|conn| {
            let row: Option<(i64, String, Option<String>, i64)> = conn
                .query_row(
                    "SELECT id, display_name, custom_alias, category_id FROM apps WHERE app_key = ?1",
                    params![app_key],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()
                .map_err(|e| format!("Query app summary failed: {}", e))?;

            Ok(row.map(|(id, display_name, custom_alias, category_id)| {
                let effective = custom_alias
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&display_name)
                    .to_string();
                (id, effective, category_id)
            }))
        })
    }

    /// Create or reuse a custom/manual app or exe-backed app for manual time entry.
    pub fn create_custom_app(
        &self,
        name: &str,
        category_id: i64,
        exe_path: Option<&str>,
        exe_name: Option<&str>,
        icon_base64: Option<&str>,
    ) -> Result<AppInfo, String> {
        let trimmed_name = name.trim();
        if trimmed_name.is_empty() {
            return Err("项目名称不能为空".to_string());
        }

        let inner = self.inner.lock();
        let cat_platform: Option<String> = inner
            .conn
            .query_row(
                "SELECT platform FROM categories WHERE id = ?1",
                params![category_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("Check category failed: {}", e))?;
        match cat_platform.as_deref() {
            None => return Err("所选分类不存在".to_string()),
            Some("windows") => {}
            Some(other) => {
                return Err(format!(
                    "本地自定义项目只能关联 PC (windows) 分类，不能关联 {} 分类",
                    other
                ));
            }
        }

        let now = Utc::now().timestamp();
        let cleaned_exe_path = exe_path.map(str::trim).filter(|s| !s.is_empty());
        let cleaned_exe_name = exe_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .or_else(|| {
                cleaned_exe_path.and_then(|p| {
                    Path::new(p)
                        .file_name()
                        .and_then(|f| f.to_str())
                        .map(str::trim)
                        .filter(|f| !f.is_empty())
                        .map(|f| f.to_string())
                })
            });

        let app_id = if let Some(resolved_exe_name) = cleaned_exe_name {
            let app_key = resolved_exe_name.to_lowercase();
            let existing: Option<(i64, String, Option<String>, String)> = inner
                .conn
                .query_row(
                    "SELECT id, display_name, icon_base64, platform FROM apps WHERE app_key = ?1",
                    params![app_key],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()
                .map_err(|e| format!("Query app by key failed: {}", e))?;

            if let Some((id, existing_display, existing_icon, existing_platform)) = existing {
                if existing_platform != "windows" {
                    return Err(format!(
                        "目标应用属于 {} 平台，不能作为本地 PC 项目更新",
                        existing_platform
                    ));
                }
                let next_icon = if existing_icon.is_none() {
                    icon_base64
                } else {
                    None
                };
                let next_alias: Option<&str> = if trimmed_name != existing_display {
                    Some(trimmed_name)
                } else {
                    None
                };
                inner
                    .conn
                    .execute(
                        "UPDATE apps
                         SET is_ignored = 0,
                             category_id = ?1,
                             exe_path = COALESCE(?2, exe_path),
                             icon_base64 = COALESCE(?3, icon_base64),
                             custom_alias = COALESCE(?4, custom_alias),
                             last_seen_at = MAX(last_seen_at, ?5)
                         WHERE id = ?6",
                        params![
                            category_id,
                            cleaned_exe_path,
                            next_icon,
                            next_alias,
                            now,
                            id
                        ],
                    )
                    .map_err(|e| format!("Update existing app failed: {}", e))?;
                id
            } else {
                inner
                    .conn
                    .execute(
                        "INSERT INTO apps (app_key, exe_name, display_name, exe_path, icon_base64, category_id, is_ignored, first_seen_at, last_seen_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?7)",
                        params![
                            app_key,
                            resolved_exe_name,
                            trimmed_name,
                            cleaned_exe_path,
                            icon_base64,
                            category_id,
                            now
                        ],
                    )
                    .map_err(|e| format!("Create exe-backed app failed: {}", e))?;
                inner.conn.last_insert_rowid()
            }
        } else {
            let dup: Option<i64> = inner
                .conn
                .query_row(
                    "SELECT id FROM apps
                     WHERE app_key LIKE 'manual:%'
                       AND LOWER(COALESCE(NULLIF(TRIM(custom_alias), ''), display_name)) = LOWER(?1)
                     LIMIT 1",
                    params![trimmed_name],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| format!("Check duplicate custom app failed: {}", e))?;
            if dup.is_some() {
                return Err("已存在同名自定义项目，请直接在列表中搜索选择".to_string());
            }
            let seq = MANUAL_APP_SEQ.fetch_add(1, Ordering::Relaxed);
            let app_key = format!("manual:{}_{}", Utc::now().timestamp_millis(), seq);
            inner
                .conn
                .execute(
                    "INSERT INTO apps (app_key, exe_name, display_name, exe_path, icon_base64, category_id, is_ignored, first_seen_at, last_seen_at)
                     VALUES (?1, '自定义项目', ?2, NULL, NULL, ?3, 0, ?4, ?4)",
                    params![app_key, trimmed_name, category_id, now],
                )
                .map_err(|e| format!("Create custom app failed: {}", e))?;
            inner.conn.last_insert_rowid()
        };

        get_app_info_by_id(&inner.conn, app_id)
    }

    // ==================== Statistics & Timeline ====================

    /// Natural-boundary clipped statistics for [start_ts, end_ts).
    pub fn get_home_stats(&self, start_ts: i64, end_ts: i64) -> Result<HomeStats, String> {
        self.get_home_stats_for_device(start_ts, end_ts, None)
    }

    pub fn get_home_stats_for_device(
        &self,
        start_ts: i64,
        end_ts: i64,
        device_id: Option<&str>,
    ) -> Result<HomeStats, String> {
        if end_ts <= start_ts {
            return Ok(HomeStats {
                start_ts,
                end_ts,
                total_seconds: 0,
                by_category: Vec::new(),
                by_app: Vec::new(),
                by_device: Vec::new(),
            });
        }

        let norm_device = normalize_device_filter(device_id);
        self.with_read_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT a.id, a.app_key, a.exe_name, a.display_name, a.custom_alias, a.icon_base64,
                            c.id, c.name, c.color,
                            SUM(MIN(s.end_ts, ?2) - MAX(s.start_ts, ?1)) AS dur
                     FROM usage_segments s
                     JOIN apps a ON a.id = s.app_id
                     JOIN categories c ON c.id = a.category_id
                     WHERE a.is_ignored = 0
                       AND s.end_ts > ?1
                       AND s.start_ts < ?2
                       AND (?3 IS NULL OR s.device_id = ?3)
                     GROUP BY a.id
                     HAVING dur > 0
                     ORDER BY dur DESC",
                )
                .map_err(|e| format!("Prepare get_home_stats failed: {}", e))?;

            struct RawAppRow {
                app_id: i64,
                app_key: String,
                exe_name: String,
                display_name: String,
                custom_alias: Option<String>,
                icon_base64: Option<String>,
                category_id: i64,
                category_name: String,
                category_color: String,
                duration: i64,
            }

            let rows = stmt
                .query_map(params![start_ts, end_ts, norm_device], |row| {
                    Ok(RawAppRow {
                        app_id: row.get(0)?,
                        app_key: row.get(1)?,
                        exe_name: row.get(2)?,
                        display_name: row.get(3)?,
                        custom_alias: row.get(4)?,
                        icon_base64: row.get(5)?,
                        category_id: row.get(6)?,
                        category_name: row.get(7)?,
                        category_color: row.get(8)?,
                        duration: row.get(9)?,
                    })
                })
                .map_err(|e| format!("Query get_home_stats failed: {}", e))?;

            let mut raw_apps = Vec::new();
            let mut total_seconds: i64 = 0;
            let mut cat_map_by_id: HashMap<i64, (String, String, i64)> = HashMap::new();
            let mut cat_map_by_name: HashMap<String, (i64, String, String, i64, Vec<i64>)> =
                HashMap::new();

            for r in rows {
                let item = r.map_err(|e| format!("Read stat row failed: {}", e))?;
                total_seconds += item.duration;
                if norm_device.is_none() {
                    let merge_key = item.category_name.trim().to_lowercase();
                    cat_map_by_name
                        .entry(merge_key)
                        .and_modify(|e| {
                            e.3 += item.duration;
                            if !e.4.contains(&item.category_id) {
                                e.4.push(item.category_id);
                            }
                            if item.category_id < e.0 {
                                e.0 = item.category_id;
                                e.1 = item.category_name.clone();
                                e.2 = item.category_color.clone();
                            }
                        })
                        .or_insert_with(|| {
                            (
                                item.category_id,
                                item.category_name.clone(),
                                item.category_color.clone(),
                                item.duration,
                                vec![item.category_id],
                            )
                        });
                } else {
                    cat_map_by_id
                        .entry(item.category_id)
                        .and_modify(|e| e.2 += item.duration)
                        .or_insert_with(|| {
                            (
                                item.category_name.clone(),
                                item.category_color.clone(),
                                item.duration,
                            )
                        });
                }
                raw_apps.push(item);
            }

            let by_app = raw_apps
                .into_iter()
                .map(|r| {
                    let name = r
                        .custom_alias
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&r.display_name)
                        .to_string();
                    let pct = if total_seconds > 0 {
                        (r.duration as f64 / total_seconds as f64) * 100.0
                    } else {
                        0.0
                    };
                    AppStat {
                        app_id: r.app_id,
                        app_key: r.app_key,
                        name,
                        display_name: r.display_name,
                        custom_alias: r.custom_alias,
                        exe_name: r.exe_name,
                        icon_base64: r.icon_base64,
                        category_id: r.category_id,
                        category_name: r.category_name,
                        category_color: r.category_color,
                        duration_seconds: r.duration,
                        percentage: pct,
                    }
                })
                .collect();

            let mut by_category: Vec<CategoryStat> = if norm_device.is_none() {
                cat_map_by_name
                    .into_values()
                    .map(|(cat_id, name, color, dur, mut merged_ids)| {
                        merged_ids.sort_unstable();
                        let pct = if total_seconds > 0 {
                            (dur as f64 / total_seconds as f64) * 100.0
                        } else {
                            0.0
                        };
                        CategoryStat {
                            category_id: cat_id,
                            name,
                            color,
                            duration_seconds: dur,
                            percentage: pct,
                            merged_category_ids: merged_ids,
                        }
                    })
                    .collect()
            } else {
                cat_map_by_id
                    .into_iter()
                    .map(|(cat_id, (name, color, dur))| {
                        let pct = if total_seconds > 0 {
                            (dur as f64 / total_seconds as f64) * 100.0
                        } else {
                            0.0
                        };
                        CategoryStat {
                            category_id: cat_id,
                            name,
                            color,
                            duration_seconds: dur,
                            percentage: pct,
                            merged_category_ids: vec![cat_id],
                        }
                    })
                    .collect()
            };
            by_category.sort_by(|a, b| b.duration_seconds.cmp(&a.duration_seconds));

            let mut dev_stmt = conn
                .prepare(
                    "SELECT s.device_id,
                            COALESCE(d.name, CASE WHEN s.device_id = 'local' THEN ?4 ELSE s.device_id END) AS device_name,
                            COALESCE(d.platform, CASE WHEN s.device_id = 'local' THEN 'windows' ELSE 'android' END) AS platform,
                            SUM(MIN(s.end_ts, ?2) - MAX(s.start_ts, ?1)) AS dur
                     FROM usage_segments s
                     JOIN apps a ON a.id = s.app_id
                     LEFT JOIN devices d ON d.id = s.device_id
                     WHERE a.is_ignored = 0
                       AND s.end_ts > ?1
                       AND s.start_ts < ?2
                       AND (?3 IS NULL OR s.device_id = ?3)
                     GROUP BY s.device_id
                     HAVING dur > 0
                     ORDER BY dur DESC",
                )
                .map_err(|e| format!("Prepare get_home_stats by_device failed: {}", e))?;

            let dev_rows = dev_stmt
                .query_map(
                    params![start_ts, end_ts, norm_device, LOCAL_DEVICE_NAME],
                    |row| {
                        let dev_id: String = row.get(0)?;
                        let dev_name: String = row.get(1)?;
                        let platform: String = row.get(2)?;
                        let dur: i64 = row.get(3)?;
                        let pct = if total_seconds > 0 {
                            (dur as f64 / total_seconds as f64) * 100.0
                        } else {
                            0.0
                        };
                        Ok(DeviceDurationStat {
                            device_id: dev_id,
                            device_name: dev_name,
                            platform,
                            duration_seconds: dur,
                            percentage: pct,
                        })
                    },
                )
                .map_err(|e| format!("Query get_home_stats by_device failed: {}", e))?;

            let mut by_device = Vec::new();
            for r in dev_rows {
                by_device.push(r.map_err(|e| format!("Read device stat row failed: {}", e))?);
            }

            Ok(HomeStats {
                start_ts,
                end_ts,
                total_seconds,
                by_category,
                by_app,
                by_device,
            })
        })
    }

    /// Return clipped timeline segments for natural day [day_start_ts, day_end_ts).
    pub fn get_timeline_segments(
        &self,
        day_start_ts: i64,
        day_end_ts: i64,
    ) -> Result<Vec<TimelineSegment>, String> {
        self.get_timeline_segments_for_device(day_start_ts, day_end_ts, None)
    }

    pub fn get_timeline_segments_for_device(
        &self,
        day_start_ts: i64,
        day_end_ts: i64,
        device_id: Option<&str>,
    ) -> Result<Vec<TimelineSegment>, String> {
        if day_end_ts <= day_start_ts {
            return Ok(Vec::new());
        }
        let norm_device = normalize_device_filter(device_id);
        self.with_read_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT s.id, a.id, a.app_key, a.exe_name, a.display_name, a.custom_alias,
                            a.icon_base64, c.id, c.name, c.color,
                            MAX(s.start_ts, ?1) AS c_start,
                            MIN(s.end_ts, ?2) AS c_end,
                            s.start_ts,
                            s.end_ts,
                            s.is_manual,
                            s.note,
                            s.device_id,
                            COALESCE(d.name, CASE WHEN s.device_id = 'local' THEN ?4 ELSE s.device_id END) AS device_name,
                            COALESCE(d.platform, CASE WHEN s.device_id = 'local' THEN 'windows' ELSE 'android' END) AS platform
                     FROM usage_segments s
                     JOIN apps a ON a.id = s.app_id
                     JOIN categories c ON c.id = a.category_id
                     LEFT JOIN devices d ON d.id = s.device_id
                     WHERE a.is_ignored = 0
                       AND s.end_ts > ?1
                       AND s.start_ts < ?2
                       AND (?3 IS NULL OR s.device_id = ?3)
                     ORDER BY c_start ASC, s.id ASC",
                )
                .map_err(|e| format!("Prepare get_timeline_segments failed: {}", e))?;

            let rows = stmt
                .query_map(
                    params![day_start_ts, day_end_ts, norm_device, LOCAL_DEVICE_NAME],
                    |row| {
                        let display_name: String = row.get(4)?;
                        let custom_alias: Option<String> = row.get(5)?;
                        let app_name = custom_alias
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&display_name)
                            .to_string();
                        let c_start: i64 = row.get(10)?;
                        let c_end: i64 = row.get(11)?;
                        Ok(TimelineSegment {
                            id: row.get(0)?,
                            app_id: row.get(1)?,
                            app_key: row.get(2)?,
                            exe_name: row.get(3)?,
                            app_name,
                            icon_base64: row.get(6)?,
                            category_id: row.get(7)?,
                            category_name: row.get(8)?,
                            category_color: row.get(9)?,
                            start_ts: c_start,
                            end_ts: c_end,
                            raw_start_ts: row.get(12)?,
                            raw_end_ts: row.get(13)?,
                            duration_seconds: (c_end - c_start).max(0),
                            is_manual: row.get::<_, i64>(14)? != 0,
                            note: row.get(15)?,
                            device_id: row.get(16)?,
                            device_name: row.get(17)?,
                            platform: row.get(18)?,
                        })
                    },
                )
                .map_err(|e| format!("Query timeline failed: {}", e))?;

            let mut list = Vec::new();
            for r in rows {
                let seg = r.map_err(|e| format!("Read timeline row failed: {}", e))?;
                if seg.duration_seconds > 0 {
                    list.push(seg);
                }
            }
            Ok(list)
        })
    }

    /// Lightweight segment query for plugins (excludes iconBase64 and ignored apps).
    pub fn query_segments_lightweight(
        &self,
        start_ts: Option<i64>,
        end_ts: Option<i64>,
        app_ids: Option<&[i64]>,
    ) -> Result<Vec<PluginSegment>, String> {
        self.query_segments_for_device(start_ts, end_ts, app_ids, None)
    }

    pub fn query_segments_for_device(
        &self,
        start_ts: Option<i64>,
        end_ts: Option<i64>,
        app_ids: Option<&[i64]>,
        device_id: Option<&str>,
    ) -> Result<Vec<PluginSegment>, String> {
        if let (Some(s), Some(e)) = (start_ts, end_ts) {
            if e <= s {
                return Ok(Vec::new());
            }
        }

        let app_filter: Option<HashSet<i64>> = match app_ids {
            Some(ids) if ids.is_empty() => return Ok(Vec::new()),
            Some(ids) => Some(ids.iter().copied().collect()),
            None => None,
        };
        let norm_device = normalize_device_filter(device_id);

        self.with_read_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT s.id, s.app_id, s.start_ts, s.end_ts, s.is_manual, s.device_id
                     FROM usage_segments s
                     JOIN apps a ON a.id = s.app_id
                     WHERE a.is_ignored = 0
                       AND (?1 IS NULL OR s.end_ts > ?1)
                       AND (?2 IS NULL OR s.start_ts < ?2)
                       AND (?3 IS NULL OR s.device_id = ?3)
                     ORDER BY s.start_ts ASC, s.id ASC",
                )
                .map_err(|e| format!("Prepare query_segments_lightweight failed: {}", e))?;

            let rows = stmt
                .query_map(params![start_ts, end_ts, norm_device], |row| {
                    let id: i64 = row.get(0)?;
                    let app_id: i64 = row.get(1)?;
                    let raw_start: i64 = row.get(2)?;
                    let raw_end: i64 = row.get(3)?;
                    let is_manual = row.get::<_, i64>(4)? != 0;
                    let row_device_id: String = row.get(5)?;
                    Ok((id, app_id, raw_start, raw_end, is_manual, row_device_id))
                })
                .map_err(|e| format!("Query lightweight segments failed: {}", e))?;

            let mut list = Vec::new();
            for r in rows {
                let (id, app_id, raw_start, raw_end, is_manual, row_device_id) =
                    r.map_err(|e| format!("Read lightweight segment row failed: {}", e))?;
                if let Some(ref allowed) = app_filter {
                    if !allowed.contains(&app_id) {
                        continue;
                    }
                }
                let clipped_start = start_ts.map_or(raw_start, |s| raw_start.max(s));
                let clipped_end = end_ts.map_or(raw_end, |e| raw_end.min(e));
                let duration_seconds = clipped_end - clipped_start;
                if duration_seconds <= 0 {
                    continue;
                }
                list.push(PluginSegment {
                    id,
                    app_id,
                    start_ts: clipped_start,
                    end_ts: clipped_end,
                    duration_seconds,
                    is_manual,
                    device_id: row_device_id,
                });
            }
            Ok(list)
        })
    }

    // ==================== Delete / Trim Time Range ====================

    pub fn preview_delete_range(
        &self,
        del_start: i64,
        del_end: i64,
        app_ids: Option<&[i64]>,
    ) -> Result<DeleteRangePreview, String> {
        self.preview_delete_range_for_device(del_start, del_end, app_ids, None)
    }

    pub fn preview_delete_range_for_device(
        &self,
        del_start: i64,
        del_end: i64,
        app_ids: Option<&[i64]>,
        device_id: Option<&str>,
    ) -> Result<DeleteRangePreview, String> {
        if del_end <= del_start {
            return Err("结束时间必须晚于开始时间".to_string());
        }
        let rows = self.with_read_conn(|conn| {
            fetch_overlapping_segments(conn, del_start, del_end, app_ids, device_id)
        })?;

        let mut deleted_segments = 0i64;
        let mut trimmed_segments = 0i64;
        let mut split_segments = 0i64;
        let mut total_removed_seconds = 0i64;

        for (_id, _app_id, s, e, _is_manual, _note, _device_id) in &rows {
            if *s >= del_start && *e <= del_end {
                deleted_segments += 1;
                total_removed_seconds += e - s;
            } else if *s < del_start && *e > del_end {
                split_segments += 1;
                total_removed_seconds += del_end - del_start;
            } else if *s < del_start && *e > del_start && *e <= del_end {
                trimmed_segments += 1;
                total_removed_seconds += e - del_start;
            } else if *s >= del_start && *s < del_end && *e > del_end {
                trimmed_segments += 1;
                total_removed_seconds += del_end - s;
            }
        }

        Ok(DeleteRangePreview {
            affected_segments: rows.len() as i64,
            deleted_segments,
            trimmed_segments,
            split_segments,
            total_removed_seconds,
        })
    }

    /// Physically delete/trim/split all segments intersecting [del_start, del_end).
    pub fn execute_delete_range(
        &self,
        del_start: i64,
        del_end: i64,
        app_ids: Option<&[i64]>,
    ) -> Result<DeleteRangePreview, String> {
        self.execute_delete_range_for_device(del_start, del_end, app_ids, None)
    }

    pub fn execute_delete_range_for_device(
        &self,
        del_start: i64,
        del_end: i64,
        app_ids: Option<&[i64]>,
        device_id: Option<&str>,
    ) -> Result<DeleteRangePreview, String> {
        if del_end <= del_start {
            return Err("结束时间必须晚于开始时间".to_string());
        }
        let mut inner = self.inner.lock();
        let rows =
            fetch_overlapping_segments(&inner.conn, del_start, del_end, app_ids, device_id)?;

        let tx = inner
            .conn
            .transaction()
            .map_err(|e| format!("Begin delete tx failed: {}", e))?;

        let (deleted_segments, trimmed_segments, split_segments, total_removed_seconds) =
            overwrite_overlapping_segments(&tx, del_start, del_end, &rows)?;

        tx.commit()
            .map_err(|e| format!("Commit delete tx failed: {}", e))?;
        let _ = inner.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");

        Ok(DeleteRangePreview {
            affected_segments: rows.len() as i64,
            deleted_segments,
            trimmed_segments,
            split_segments,
            total_removed_seconds,
        })
    }

    // ==================== Reassign Segments ====================

    /// Reassign a single usage segment to another application.
    pub fn reassign_segment(
        &self,
        segment_id: i64,
        target_app_id: i64,
    ) -> Result<ReassignResult, String> {
        let mut inner = self.inner.lock();
        let target_platform: Option<String> = inner
            .conn
            .query_row(
                "SELECT platform FROM apps WHERE id = ?1",
                params![target_app_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Check target app failed: {}", e))?;
        let Some(target_platform) = target_platform else {
            return Err("目标应用不存在".to_string());
        };

        let seg: Option<(i64, String, i64, i64)> = inner
            .conn
            .query_row(
                "SELECT s.app_id, a.platform, s.start_ts, s.end_ts
                 FROM usage_segments s
                 JOIN apps a ON a.id = s.app_id
                 WHERE s.id = ?1",
                params![segment_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(|e| format!("Query segment failed: {}", e))?;
        let Some((current_app_id, source_platform, start_ts, end_ts)) = seg else {
            return Err("记录片段不存在".to_string());
        };
        if source_platform != target_platform {
            return Err(format!(
                "不能跨平台修改片段归属：源应用平台 ({}) 与目标应用平台 ({}) 不一致",
                source_platform, target_platform
            ));
        }

        if current_app_id == target_app_id {
            return Ok(ReassignResult {
                affected_segments: 0,
                total_reassigned_seconds: 0,
            });
        }

        let tx = inner
            .conn
            .transaction()
            .map_err(|e| format!("Begin reassign tx failed: {}", e))?;
        tx.execute(
            "UPDATE usage_segments SET app_id = ?1 WHERE id = ?2",
            params![target_app_id, segment_id],
        )
        .map_err(|e| format!("Reassign segment failed: {}", e))?;
        tx.execute(
            "UPDATE apps SET last_seen_at = MAX(last_seen_at, ?1) WHERE id = ?2",
            params![end_ts, target_app_id],
        )
        .map_err(|e| format!("Update target app last_seen_at failed: {}", e))?;
        tx.commit()
            .map_err(|e| format!("Commit reassign tx failed: {}", e))?;
        let _ = inner.conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");

        Ok(ReassignResult {
            affected_segments: 1,
            total_reassigned_seconds: (end_ts - start_ts).max(0),
        })
    }

    /// Reassign all segments (or overlapping portions) within [range_start, range_end) to another application.
    pub fn reassign_range(
        &self,
        range_start: i64,
        range_end: i64,
        target_app_id: i64,
        source_app_ids: Option<&[i64]>,
    ) -> Result<ReassignResult, String> {
        self.reassign_range_for_device(range_start, range_end, target_app_id, source_app_ids, None)
    }

    pub fn reassign_range_for_device(
        &self,
        range_start: i64,
        range_end: i64,
        target_app_id: i64,
        source_app_ids: Option<&[i64]>,
        device_id: Option<&str>,
    ) -> Result<ReassignResult, String> {
        if range_end <= range_start {
            return Err("结束时间必须晚于开始时间".to_string());
        }
        let mut inner = self.inner.lock();
        let target_platform: Option<String> = inner
            .conn
            .query_row(
                "SELECT platform FROM apps WHERE id = ?1",
                params![target_app_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Check target app failed: {}", e))?;
        let Some(target_platform) = target_platform else {
            return Err("目标应用不存在".to_string());
        };

        let rows = fetch_overlapping_segments(
            &inner.conn,
            range_start,
            range_end,
            source_app_ids,
            device_id,
        )?;
        let mut checked_app_ids: HashSet<i64> = HashSet::new();
        for (_, app_id, _, _, _, _, _) in &rows {
            if *app_id == target_app_id || !checked_app_ids.insert(*app_id) {
                continue;
            }
            let src_platform: Option<String> = inner
                .conn
                .query_row(
                    "SELECT platform FROM apps WHERE id = ?1",
                    params![app_id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| format!("Check source app platform failed: {}", e))?;
            if let Some(src_platform) = src_platform {
                if src_platform != target_platform {
                    return Err(format!(
                        "不能跨平台批量修改片段归属：源应用平台 ({}) 与目标应用平台 ({}) 不一致",
                        src_platform, target_platform
                    ));
                }
            }
        }
        let mut affected_segments = 0i64;
        let mut total_reassigned_seconds = 0i64;
        let mut max_end_ts = 0i64;

        let tx = inner
            .conn
            .transaction()
            .map_err(|e| format!("Begin reassign range tx failed: {}", e))?;

        for (id, app_id, s, e, is_manual, note, device_id) in &rows {
            if *app_id == target_app_id {
                continue;
            }
            if *s >= range_start && *e <= range_end {
                tx.execute(
                    "UPDATE usage_segments SET app_id = ?1 WHERE id = ?2",
                    params![target_app_id, id],
                )
                .map_err(|err| format!("Reassign full segment failed: {}", err))?;
                affected_segments += 1;
                total_reassigned_seconds += e - s;
                max_end_ts = max_end_ts.max(*e);
            } else if *s < range_start && *e > range_end {
                // Split [s, e] into [s, range_start] (old), [range_start, range_end] (target), [range_end, e] (old)
                tx.execute(
                    "UPDATE usage_segments SET end_ts = ?1 WHERE id = ?2",
                    params![range_start, id],
                )
                .map_err(|err| format!("Split-left update failed: {}", err))?;
                tx.execute(
                    "INSERT INTO usage_segments (app_id, start_ts, end_ts, is_manual, note, device_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![target_app_id, range_start, range_end, is_manual, note, device_id],
                )
                .map_err(|err| format!("Split-middle insert failed: {}", err))?;
                tx.execute(
                    "INSERT INTO usage_segments (app_id, start_ts, end_ts, is_manual, note, device_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![app_id, range_end, e, is_manual, note, device_id],
                )
                .map_err(|err| format!("Split-right insert failed: {}", err))?;
                affected_segments += 1;
                total_reassigned_seconds += range_end - range_start;
                max_end_ts = max_end_ts.max(range_end);
            } else if *s < range_start && *e > range_start && *e <= range_end {
                // Trim original to [s, range_start], insert [range_start, e] for target
                tx.execute(
                    "UPDATE usage_segments SET end_ts = ?1 WHERE id = ?2",
                    params![range_start, id],
                )
                .map_err(|err| format!("Reassign right-overlap trim failed: {}", err))?;
                tx.execute(
                    "INSERT INTO usage_segments (app_id, start_ts, end_ts, is_manual, note, device_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![target_app_id, range_start, e, is_manual, note, device_id],
                )
                .map_err(|err| format!("Reassign right-overlap insert failed: {}", err))?;
                affected_segments += 1;
                total_reassigned_seconds += e - range_start;
                max_end_ts = max_end_ts.max(*e);
            } else if *s >= range_start && *s < range_end && *e > range_end {
                // Trim original to [range_end, e], insert [s, range_end] for target
                tx.execute(
                    "UPDATE usage_segments SET start_ts = ?1 WHERE id = ?2",
                    params![range_end, id],
                )
                .map_err(|err| format!("Reassign left-overlap trim failed: {}", err))?;
                tx.execute(
                    "INSERT INTO usage_segments (app_id, start_ts, end_ts, is_manual, note, device_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![target_app_id, s, range_end, is_manual, note, device_id],
                )
                .map_err(|err| format!("Reassign left-overlap insert failed: {}", err))?;
                affected_segments += 1;
                total_reassigned_seconds += range_end - s;
                max_end_ts = max_end_ts.max(range_end);
            }
        }

        if affected_segments > 0 {
            tx.execute(
                "UPDATE apps SET last_seen_at = MAX(last_seen_at, ?1) WHERE id = ?2",
                params![max_end_ts, target_app_id],
            )
            .map_err(|e| format!("Update target app last_seen_at failed: {}", e))?;
        }

        tx.commit()
            .map_err(|e| format!("Commit reassign range tx failed: {}", e))?;
        let _ = inner.conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");

        Ok(ReassignResult {
            affected_segments,
            total_reassigned_seconds,
        })
    }

    // ==================== Manual Segments ====================

    pub fn preview_manual_segment(
        &self,
        start_ts: i64,
        end_ts: i64,
        exclude_segment_id: Option<i64>,
    ) -> Result<ManualSegmentPreview, String> {
        validate_manual_range(start_ts, end_ts)?;
        let rows = self.with_read_conn(|conn| {
            fetch_visible_overlapping_segments(conn, start_ts, end_ts, exclude_segment_id)
        })?;
        let (_gaps, preview) = compute_gaps_and_stats(start_ts, end_ts, &rows);
        Ok(preview)
    }

    pub fn add_manual_segment(
        &self,
        app_id: i64,
        start_ts: i64,
        end_ts: i64,
        note: Option<&str>,
        conflict_mode: ConflictMode,
    ) -> Result<ManualSegmentResult, String> {
        validate_manual_range(start_ts, end_ts)?;
        let cleaned_note = clean_note(note);
        let mut inner = self.inner.lock();
        ensure_active_app_exists(&inner.conn, app_id)?;

        let rows = fetch_visible_overlapping_segments(&inner.conn, start_ts, end_ts, None)?;
        let tx = inner
            .conn
            .transaction()
            .map_err(|e| format!("Begin add_manual_segment tx failed: {}", e))?;

        let (inserted_segments, inserted_seconds, deleted_segments, trimmed_segments, split_segments) =
            match conflict_mode {
                ConflictMode::FillGaps => {
                    let (gaps, _preview) = compute_gaps_and_stats(start_ts, end_ts, &rows);
                    if gaps.is_empty() {
                        return Err(
                            "该时间段已被已有记录占满，没有空白时段可填充，请调整时间或切换为「覆盖已有记录」"
                                .to_string(),
                        );
                    }
                    let mut count = 0i64;
                    let mut total = 0i64;
                    for (gs, ge) in gaps {
                        tx.execute(
                            "INSERT INTO usage_segments (app_id, start_ts, end_ts, is_manual, note)
                             VALUES (?1, ?2, ?3, 1, ?4)",
                            params![app_id, gs, ge, cleaned_note],
                        )
                        .map_err(|e| format!("Insert manual gap segment failed: {}", e))?;
                        count += 1;
                        total += ge - gs;
                    }
                    (count, total, 0, 0, 0)
                }
                ConflictMode::Overwrite => {
                    let (deleted, trimmed, split, _) =
                        overwrite_overlapping_segments(&tx, start_ts, end_ts, &rows)?;
                    tx.execute(
                        "INSERT INTO usage_segments (app_id, start_ts, end_ts, is_manual, note)
                         VALUES (?1, ?2, ?3, 1, ?4)",
                        params![app_id, start_ts, end_ts, cleaned_note],
                    )
                    .map_err(|e| format!("Insert manual segment failed: {}", e))?;
                    (1, end_ts - start_ts, deleted, trimmed, split)
                }
            };

        tx.execute(
            "UPDATE apps
             SET first_seen_at = MIN(first_seen_at, ?1),
                 last_seen_at = MAX(last_seen_at, ?2)
             WHERE id = ?3",
            params![start_ts, end_ts, app_id],
        )
        .map_err(|e| format!("Update app seen range failed: {}", e))?;

        tx.commit()
            .map_err(|e| format!("Commit add_manual_segment tx failed: {}", e))?;
        let _ = inner.conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");

        Ok(ManualSegmentResult {
            inserted_segments,
            inserted_seconds,
            deleted_segments,
            trimmed_segments,
            split_segments,
        })
    }

    pub fn update_manual_segment(
        &self,
        segment_id: i64,
        app_id: i64,
        start_ts: i64,
        end_ts: i64,
        note: Option<&str>,
        conflict_mode: ConflictMode,
    ) -> Result<ManualSegmentResult, String> {
        validate_manual_range(start_ts, end_ts)?;
        let cleaned_note = clean_note(note);
        let mut inner = self.inner.lock();
        ensure_active_app_exists(&inner.conn, app_id)?;

        let is_manual: Option<i64> = inner
            .conn
            .query_row(
                "SELECT is_manual FROM usage_segments WHERE id = ?1",
                params![segment_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("Query segment failed: {}", e))?;
        match is_manual {
            None => return Err("记录片段不存在".to_string()),
            Some(0) => return Err("仅手动添加的记录支持编辑起止时间".to_string()),
            Some(_) => {}
        }

        let rows =
            fetch_visible_overlapping_segments(&inner.conn, start_ts, end_ts, Some(segment_id))?;
        let tx = inner
            .conn
            .transaction()
            .map_err(|e| format!("Begin update_manual_segment tx failed: {}", e))?;

        let (inserted_segments, inserted_seconds, deleted_segments, trimmed_segments, split_segments) =
            match conflict_mode {
                ConflictMode::FillGaps => {
                    let (gaps, _preview) = compute_gaps_and_stats(start_ts, end_ts, &rows);
                    if gaps.is_empty() {
                        return Err(
                            "该时间段已被已有记录占满，没有空白时段可填充，请调整时间或切换为「覆盖已有记录」"
                                .to_string(),
                        );
                    }
                    let (first_s, first_e) = gaps[0];
                    tx.execute(
                        "UPDATE usage_segments
                         SET app_id = ?1, start_ts = ?2, end_ts = ?3, note = ?4
                         WHERE id = ?5",
                        params![app_id, first_s, first_e, cleaned_note, segment_id],
                    )
                    .map_err(|e| format!("Update manual segment failed: {}", e))?;

                    let mut count = 1i64;
                    let mut total = first_e - first_s;
                    for &(gs, ge) in &gaps[1..] {
                        tx.execute(
                            "INSERT INTO usage_segments (app_id, start_ts, end_ts, is_manual, note)
                             VALUES (?1, ?2, ?3, 1, ?4)",
                            params![app_id, gs, ge, cleaned_note],
                        )
                        .map_err(|e| format!("Insert extra manual gap segment failed: {}", e))?;
                        count += 1;
                        total += ge - gs;
                    }
                    (count, total, 0, 0, 0)
                }
                ConflictMode::Overwrite => {
                    let (deleted, trimmed, split, _) =
                        overwrite_overlapping_segments(&tx, start_ts, end_ts, &rows)?;
                    tx.execute(
                        "UPDATE usage_segments
                         SET app_id = ?1, start_ts = ?2, end_ts = ?3, note = ?4
                         WHERE id = ?5",
                        params![app_id, start_ts, end_ts, cleaned_note, segment_id],
                    )
                    .map_err(|e| format!("Update manual segment failed: {}", e))?;
                    (1, end_ts - start_ts, deleted, trimmed, split)
                }
            };

        tx.execute(
            "UPDATE apps
             SET first_seen_at = MIN(first_seen_at, ?1),
                 last_seen_at = MAX(last_seen_at, ?2)
             WHERE id = ?3",
            params![start_ts, end_ts, app_id],
        )
        .map_err(|e| format!("Update app seen range failed: {}", e))?;

        tx.commit()
            .map_err(|e| format!("Commit update_manual_segment tx failed: {}", e))?;
        let _ = inner.conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");

        Ok(ManualSegmentResult {
            inserted_segments,
            inserted_seconds,
            deleted_segments,
            trimmed_segments,
            split_segments,
        })
    }

    pub fn update_segment_note(&self, segment_id: i64, note: Option<&str>) -> Result<(), String> {
        let cleaned_note = clean_note(note);
        let inner = self.inner.lock();
        let changed = inner
            .conn
            .execute(
                "UPDATE usage_segments SET note = ?1 WHERE id = ?2",
                params![cleaned_note, segment_id],
            )
            .map_err(|e| format!("Update segment note failed: {}", e))?;
        if changed == 0 {
            return Err("记录片段不存在".to_string());
        }
        let _ = inner.conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
        Ok(())
    }

    pub fn delete_single_segment(&self, segment_id: i64) -> Result<i64, String> {
        let mut inner = self.inner.lock();
        let tx = inner
            .conn
            .transaction()
            .map_err(|e| format!("Begin delete single segment tx failed: {}", e))?;
        let seg: Option<(i64, i64)> = tx
            .query_row(
                "SELECT start_ts, end_ts FROM usage_segments WHERE id = ?1",
                params![segment_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| format!("Query segment failed: {}", e))?;
        let Some((s, e)) = seg else {
            return Err("记录片段不存在".to_string());
        };
        record_deleted_remote_tombstone(&tx, segment_id)?;
        tx.execute("DELETE FROM usage_segments WHERE id = ?1", params![segment_id])
            .map_err(|err| format!("Delete segment failed: {}", err))?;
        tx.commit()
            .map_err(|err| format!("Commit delete single segment tx failed: {}", err))?;
        let _ = inner.conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
        Ok((e - s).max(0))
    }

    // ==================== Export & Migration ====================

    pub fn export_sqlite_backup(&self, dest_path: &Path) -> Result<(), String> {
        let dst = {
            let inner = self.inner.lock();
            ensure_not_live_db_path(&inner.data_dir, dest_path)?;
            if let Some(parent) = dest_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create destination directory: {}", e))?;
            }
            let mut dst = Connection::open(dest_path)
                .map_err(|e| format!("Failed to open backup destination {:?}: {}", dest_path, e))?;
            {
                let backup = Backup::new(&inner.conn, &mut dst)
                    .map_err(|e| format!("Failed to initialize SQLite backup: {}", e))?;
                backup
                    .run_to_completion(100, Duration::from_millis(10), None)
                    .map_err(|e| format!("SQLite backup failed: {}", e))?;
            }
            dst
        };
        let check: String = dst
            .query_row("PRAGMA integrity_check;", [], |row| row.get(0))
            .map_err(|e| format!("Backup integrity check failed: {}", e))?;
        if check != "ok" {
            return Err(format!("备份文件完整性校验失败: {}", check));
        }
        Ok(())
    }

    pub fn export_csv(
        &self,
        dest_path: &Path,
        start_ts: Option<i64>,
        end_ts: Option<i64>,
    ) -> Result<usize, String> {
        let data_dir = self.data_dir();
        ensure_not_live_db_path(&data_dir, dest_path)?;
        if let Some(parent) = dest_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create CSV directory: {}", e))?;
        }

        let mut sql = format!(
            "SELECT s.start_ts, s.end_ts, a.display_name, a.custom_alias, a.exe_name, c.name,
                    s.is_manual, s.note,
                    COALESCE(d.name, CASE WHEN s.device_id = 'local' THEN '{}' ELSE s.device_id END) AS device_name
             FROM usage_segments s
             JOIN apps a ON a.id = s.app_id
             JOIN categories c ON c.id = a.category_id
             LEFT JOIN devices d ON d.id = s.device_id
             WHERE a.is_ignored = 0",
            LOCAL_DEVICE_NAME
        );
        if let Some(st) = start_ts {
            sql.push_str(&format!(" AND s.end_ts > {}", st));
        }
        if let Some(et) = end_ts {
            sql.push_str(&format!(" AND s.start_ts < {}", et));
        }
        sql.push_str(" ORDER BY s.start_ts ASC");

        self.with_read_conn(|conn| {
            let mut stmt = conn
                .prepare(&sql)
                .map_err(|e| format!("Prepare export_csv failed: {}", e))?;

            let mut file = fs::File::create(dest_path)
                .map_err(|e| format!("Create CSV file failed: {}", e))?;
            // Write UTF-8 BOM for Microsoft Excel compatibility
            use std::io::Write;
            file.write_all(&[0xEF, 0xBB, 0xBF])
                .map_err(|e| format!("Write UTF-8 BOM failed: {}", e))?;

            let mut wtr = csv::Writer::from_writer(file);
            wtr.write_record([
                "开始时间",
                "结束时间",
                "时长(秒)",
                "应用名称",
                "可执行文件",
                "分类",
                "来源",
                "设备",
                "备注",
            ])
            .map_err(|e| format!("Write CSV header failed: {}", e))?;

            let mut count = 0usize;
            let mut rows = stmt
                .query([])
                .map_err(|e| format!("Query CSV rows failed: {}", e))?;
            while let Some(row) = rows
                .next()
                .map_err(|e| format!("Read CSV row failed: {}", e))?
            {
                let raw_start: i64 = row.get(0).map_err(|e| e.to_string())?;
                let raw_end: i64 = row.get(1).map_err(|e| e.to_string())?;
                let s = start_ts.map_or(raw_start, |st| raw_start.max(st));
                let e = end_ts.map_or(raw_end, |et| raw_end.min(et));
                if e <= s {
                    continue;
                }
                let display_name: String = row.get(2).map_err(|e| e.to_string())?;
                let alias: Option<String> = row.get(3).map_err(|e| e.to_string())?;
                let exe_name: String = row.get(4).map_err(|e| e.to_string())?;
                let category_name: String = row.get(5).map_err(|e| e.to_string())?;
                let is_manual: i64 = row.get(6).map_err(|e| e.to_string())?;
                let note: Option<String> = row.get(7).map_err(|e| e.to_string())?;
                let device_name: String = row.get(8).map_err(|e| e.to_string())?;
                let app_name = alias
                    .as_deref()
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .unwrap_or(&display_name);
                let source_label = if is_manual != 0 { "手动" } else { "自动" };

                let start_str = format_local_ts(s);
                let end_str = format_local_ts(e);
                wtr.write_record([
                    start_str.as_str(),
                    end_str.as_str(),
                    &(e - s).to_string(),
                    app_name,
                    exe_name.as_str(),
                    category_name.as_str(),
                    source_label,
                    device_name.as_str(),
                    note.as_deref().unwrap_or(""),
                ])
                .map_err(|err| format!("Write CSV record failed: {}", err))?;
                count += 1;
            }
            wtr.flush().map_err(|e| format!("Flush CSV failed: {}", e))?;
            Ok(count)
        })
    }

    pub fn preview_patina_import(
        &self,
        source_path: &Path,
        import_categories: bool,
        skip_overlapping: bool,
    ) -> Result<PatinaImportPreview, String> {
        let inner = self.inner.lock();
        patina_import::preview_patina_import(
            &inner.conn,
            inner.uncategorized_id,
            source_path,
            import_categories,
            skip_overlapping,
        )
    }

    pub fn execute_patina_import(
        &self,
        source_path: &Path,
        import_categories: bool,
        skip_overlapping: bool,
    ) -> Result<PatinaImportResult, String> {
        let inner = self.inner.lock();
        patina_import::execute_patina_import(
            &inner.conn,
            inner.uncategorized_id,
            source_path,
            import_categories,
            skip_overlapping,
        )
    }

    pub fn check_target_data_dir(&self, target_dir: &Path) -> Result<TargetDirCheck, String> {
        let current = self.data_dir();
        let is_same = normalize_path_cmp(&current) == normalize_path_cmp(target_dir);
        let has_existing_db = target_dir.join(DB_FILENAME).exists();
        Ok(TargetDirCheck {
            target_dir: target_dir.to_string_lossy().to_string(),
            is_same_as_current: is_same,
            has_existing_db,
        })
    }

    /// Safely migrate or switch database directory.
    /// Caller should pause/flush tracker before calling this.
    pub fn migrate_data_dir(&self, target_dir: PathBuf, mode: MigrateMode) -> Result<String, String> {
        self.migrate_data_dir_with_bootstrap_dir(target_dir, mode, None)
    }

    pub fn migrate_data_dir_with_bootstrap_dir(
        &self,
        target_dir: PathBuf,
        mode: MigrateMode,
        bootstrap_default_dir: Option<&Path>,
    ) -> Result<String, String> {
        let initial_dir = self.data_dir();
        let cur_norm = normalize_path_cmp(&initial_dir);
        let dst_norm = normalize_path_cmp(&target_dir);
        if cur_norm == dst_norm {
            return Ok(initial_dir.to_string_lossy().to_string());
        }
        if dst_norm.starts_with(&format!("{}\\", cur_norm))
            || dst_norm.starts_with(&format!("{}/", cur_norm))
        {
            return Err("目标目录不能位于当前数据目录内部".to_string());
        }

        let target_db_path = target_dir.join(DB_FILENAME);
        let is_load_existing = matches!(mode, MigrateMode::LoadExisting);

        // Pre-validate existing target database outside the main writer lock
        let prechecked_conn = if is_load_existing {
            if !target_db_path.exists() {
                return Err("目标目录不存在 timetrace.db 文件".to_string());
            }
            let conn = open_connection(&target_db_path)?;
            let check: String = conn
                .query_row("PRAGMA integrity_check;", [], |row| row.get(0))
                .map_err(|e| format!("目标数据库完整性校验失败: {}", e))?;
            if check != "ok" {
                return Err(format!("目标数据库已损坏或格式无效: {}", check));
            }
            Some(conn)
        } else {
            None
        };

        let mut inner = self.inner.lock();
        let cur_norm = normalize_path_cmp(&inner.data_dir);
        if cur_norm == dst_norm {
            return Ok(inner.data_dir.to_string_lossy().to_string());
        }

        fs::create_dir_all(&target_dir)
            .map_err(|e| format!("无法创建目标目录 {:?}: {}", target_dir, e))?;

        // Flush WAL before migration
        let _ = inner.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");

        match mode {
            MigrateMode::Move => {
                if target_db_path.exists() {
                    return Err("目标目录已存在数据库文件，请选择加载已有数据或覆盖".to_string());
                }
                backup_conn_to_path(&inner.conn, &target_db_path)?;
                copy_dir_recursive_if_exists(
                    &inner.data_dir.join(crate::media_covers::MEDIA_COVERS_DIR_NAME),
                    &target_dir.join(crate::media_covers::MEDIA_COVERS_DIR_NAME),
                    false,
                )?;
                copy_dir_recursive_if_exists(
                    &inner.data_dir.join(BACKUPS_DIR_NAME),
                    &target_dir.join(BACKUPS_DIR_NAME),
                    false,
                )?;
                copy_dir_recursive_if_exists(
                    &inner.data_dir.join(crate::plugins::PLUGINS_DIR_NAME),
                    &target_dir.join(crate::plugins::PLUGINS_DIR_NAME),
                    false,
                )?;
                copy_dir_recursive_if_exists(
                    &inner.data_dir.join(crate::plugins::PLUGIN_DATA_DIR_NAME),
                    &target_dir.join(crate::plugins::PLUGIN_DATA_DIR_NAME),
                    false,
                )?;
            }
            MigrateMode::Overwrite => {
                // Remove stale WAL/SHM files in target if present
                let _ = fs::remove_file(target_dir.join("timetrace.db-wal"));
                let _ = fs::remove_file(target_dir.join("timetrace.db-shm"));
                backup_conn_to_path(&inner.conn, &target_db_path)?;
                copy_dir_recursive_if_exists(
                    &inner.data_dir.join(crate::media_covers::MEDIA_COVERS_DIR_NAME),
                    &target_dir.join(crate::media_covers::MEDIA_COVERS_DIR_NAME),
                    true,
                )?;
                copy_dir_recursive_if_exists(
                    &inner.data_dir.join(BACKUPS_DIR_NAME),
                    &target_dir.join(BACKUPS_DIR_NAME),
                    true,
                )?;
                copy_dir_recursive_if_exists(
                    &inner.data_dir.join(crate::plugins::PLUGINS_DIR_NAME),
                    &target_dir.join(crate::plugins::PLUGINS_DIR_NAME),
                    true,
                )?;
                copy_dir_recursive_if_exists(
                    &inner.data_dir.join(crate::plugins::PLUGIN_DATA_DIR_NAME),
                    &target_dir.join(crate::plugins::PLUGIN_DATA_DIR_NAME),
                    true,
                )?;
            }
            MigrateMode::LoadExisting => {
                // Already verified above outside the writer lock
            }
        }

        // Open and verify target database integrity
        let new_conn = if let Some(conn) = prechecked_conn {
            conn
        } else {
            let conn = open_connection(&target_db_path)?;
            let check: String = conn
                .query_row("PRAGMA integrity_check;", [], |row| row.get(0))
                .map_err(|e| format!("目标数据库完整性校验失败: {}", e))?;
            if check != "ok" {
                return Err(format!("目标数据库已损坏或格式无效: {}", check));
            }
            conn
        };
        if is_load_existing {
            maybe_backup_before_schema_init(&new_conn, &target_dir, env!("CARGO_PKG_VERSION"));
        }
        let (new_uncat_id, new_android_uncat_id) = init_schema(&new_conn)?;
        upsert_setting_conn(&new_conn, "last_app_version", env!("CARGO_PKG_VERSION"))?;

        // Persist bootstrap pointer before switching in-memory handle
        if let Some(boot_dir) = bootstrap_default_dir {
            bootstrap::save_data_dir_in(boot_dir, &target_dir)?;
        } else {
            bootstrap::save_data_dir(&target_dir)?;
        }

        // Reset read_conn and update data_dir under strict lock order (inner -> read_conn -> data_dir)
        *self.read_conn.lock() = None;
        *self.data_dir.write() = target_dir.clone();

        inner.conn = new_conn;
        inner.data_dir = target_dir.clone();
        inner.uncategorized_id = new_uncat_id;
        inner.android_uncategorized_id = new_android_uncat_id;

        Ok(target_dir.to_string_lossy().to_string())
    }

    // ==================== Multi-Device & Sync ====================

    pub fn get_lan_sync_auto_start(&self) -> Result<bool, String> {
        Ok(self
            .get_setting("lan_sync_auto_start")?
            .map(|v| v == "true")
            .unwrap_or(false))
    }

    pub fn set_lan_sync_auto_start(&self, enabled: bool) -> Result<(), String> {
        self.set_setting("lan_sync_auto_start", if enabled { "true" } else { "false" })
    }

    pub fn get_or_create_sync_token(&self) -> Result<String, String> {
        if let Some(existing) = self.get_setting("sync_token")? {
            let trimmed = existing.trim().to_string();
            if trimmed.len() >= 16 {
                return Ok(trimmed);
            }
        }
        let token = generate_sync_token()?;
        self.set_setting("sync_token", &token)?;
        Ok(token)
    }

    pub fn reset_sync_token(&self) -> Result<String, String> {
        let token = generate_sync_token()?;
        self.set_setting("sync_token", &token)?;
        Ok(token)
    }

    pub fn list_devices(&self) -> Result<Vec<DeviceInfo>, String> {
        self.with_read_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT d.id, d.name, d.platform, d.model, d.last_sync_ts, d.created_at,
                            COALESCE((
                                SELECT SUM(MAX(0, s.end_ts - s.start_ts))
                                FROM usage_segments s
                                JOIN apps a ON a.id = s.app_id
                                WHERE s.device_id = d.id AND a.is_ignored = 0
                            ), 0) AS total_seconds
                     FROM devices d
                     ORDER BY CASE WHEN d.id = 'local' THEN 0 ELSE 1 END,
                              COALESCE(d.last_sync_ts, d.created_at) DESC,
                              d.name ASC",
                )
                .map_err(|e| format!("Prepare list_devices failed: {}", e))?;

            let rows = stmt
                .query_map([], |row| {
                    Ok(DeviceInfo {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        platform: row.get(2)?,
                        model: row.get(3)?,
                        last_sync_ts: row.get(4)?,
                        created_at: row.get(5)?,
                        total_seconds: row.get(6)?,
                    })
                })
                .map_err(|e| format!("Query devices failed: {}", e))?;

            let mut list = Vec::new();
            for r in rows {
                list.push(r.map_err(|e| format!("Read device row failed: {}", e))?);
            }
            Ok(list)
        })
    }

    pub fn rename_device(&self, device_id: &str, name: &str) -> Result<(), String> {
        let trimmed_id = device_id.trim();
        let trimmed_name = name.trim();
        if trimmed_id.is_empty() {
            return Err("设备 ID 不能为空".to_string());
        }
        if trimmed_name.is_empty() {
            return Err("设备名称不能为空".to_string());
        }
        let inner = self.inner.lock();
        let changed = inner
            .conn
            .execute(
                "UPDATE devices SET name = ?1 WHERE id = ?2",
                params![trimmed_name, trimmed_id],
            )
            .map_err(|e| format!("Rename device failed: {}", e))?;
        if changed == 0 {
            return Err("设备不存在".to_string());
        }
        Ok(())
    }

    pub fn delete_device_data(&self, device_id: &str) -> Result<(), String> {
        let trimmed = device_id.trim();
        if trimmed.is_empty() {
            return Err("设备 ID 不能为空".to_string());
        }
        if trimmed == LOCAL_DEVICE_ID {
            return Err("不可删除本机电脑设备".to_string());
        }

        let (remaining_hashes, unlinked_hashes, data_dir) = {
            let mut inner = self.inner.lock();
            let exists: Option<i64> = inner
                .conn
                .query_row(
                    "SELECT 1 FROM devices WHERE id = ?1",
                    params![trimmed],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| format!("Check device failed: {}", e))?;
            if exists.is_none() {
                return Err("设备不存在".to_string());
            }

            let tx = inner
                .conn
                .transaction()
                .map_err(|e| format!("Begin delete device tx failed: {}", e))?;
            let mut unlinked = HashSet::new();
            {
                let mut stmt = tx
                    .prepare(
                        "SELECT DISTINCT cover_hash FROM media_plays WHERE device_id = ?1 AND cover_hash IS NOT NULL",
                    )
                    .map_err(|e| format!("Prepare device covers failed: {}", e))?;
                let rows = stmt
                    .query_map(params![trimmed], |row| row.get::<_, String>(0))
                    .map_err(|e| format!("Query device covers failed: {}", e))?;
                for r in rows {
                    let h = r.map_err(|e| format!("Read device cover hash failed: {}", e))?;
                    let clean = h.trim().to_lowercase();
                    if !clean.is_empty() {
                        unlinked.insert(clean);
                    }
                }
            }
            tx.execute(
                "DELETE FROM usage_segments WHERE device_id = ?1",
                params![trimmed],
            )
            .map_err(|e| format!("Delete device usage_segments failed: {}", e))?;
            tx.execute(
                "DELETE FROM deleted_remote_segments WHERE device_id = ?1",
                params![trimmed],
            )
            .map_err(|e| format!("Delete device tombstones failed: {}", e))?;
            tx.execute(
                "DELETE FROM audio_segments WHERE device_id = ?1",
                params![trimmed],
            )
            .map_err(|e| format!("Delete device audio_segments failed: {}", e))?;
            tx.execute(
                "DELETE FROM media_plays WHERE device_id = ?1",
                params![trimmed],
            )
            .map_err(|e| format!("Delete device media_plays failed: {}", e))?;
            tx.execute("DELETE FROM devices WHERE id = ?1", params![trimmed])
                .map_err(|e| format!("Delete device row failed: {}", e))?;

            let mut remaining = HashSet::new();
            {
                let mut stmt = tx
                    .prepare(
                        "SELECT DISTINCT cover_hash FROM media_plays WHERE cover_hash IS NOT NULL",
                    )
                    .map_err(|e| format!("Prepare remaining covers failed: {}", e))?;
                let rows = stmt
                    .query_map([], |row| row.get::<_, String>(0))
                    .map_err(|e| format!("Query remaining covers failed: {}", e))?;
                for r in rows {
                    remaining.insert(r.map_err(|e| format!("Read cover hash failed: {}", e))?);
                }
            }

            tx.commit()
                .map_err(|e| format!("Commit delete device tx failed: {}", e))?;
            let _ = inner.conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
            (remaining, unlinked, inner.data_dir.clone())
        };

        let _ = crate::media_covers::delete_orphan_covers_with_grace(
            &data_dir,
            &remaining_hashes,
            &unlinked_hashes,
            crate::media_covers::ORPHAN_GRACE_SECS,
        );
        Ok(())
    }

    pub fn check_missing_covers(&self, hashes: &[String]) -> Vec<String> {
        let data_dir = self.data_dir();
        let covers_dir = crate::media_covers::media_covers_dir(&data_dir);
        let mut seen = HashSet::new();
        let mut missing = Vec::new();
        for raw in hashes {
            let trimmed = raw.trim().to_lowercase();
            if !crate::media_covers::validate_cover_key(&trimmed) {
                continue;
            }
            if !seen.insert(trimmed.clone()) {
                continue;
            }
            if !covers_dir.join(&trimmed).is_file() {
                missing.push(trimmed);
            }
        }
        missing
    }

    pub fn import_device_sync_payload(
        &self,
        payload: &SyncPayload,
    ) -> Result<SyncImportResult, String> {
        let (result, _superseded) = self.import_device_sync_payload_inner(payload, true)?;
        Ok(result)
    }

    /// Import a sync payload and return superseded cover hashes so callers (e.g. LAN HTTP server)
    /// can schedule cover deduplication asynchronously without blocking the response.
    pub fn import_device_sync_payload_deferred_dedup(
        &self,
        payload: &SyncPayload,
    ) -> Result<(SyncImportResult, HashSet<String>), String> {
        self.import_device_sync_payload_inner(payload, false)
    }

    fn import_device_sync_payload_inner(
        &self,
        payload: &SyncPayload,
        run_sync_dedup: bool,
    ) -> Result<(SyncImportResult, HashSet<String>), String> {
        if payload.protocol_version != 1 {
            return Err(format!(
                "不支持的同步协议版本: {}（当前仅支持 v1）",
                payload.protocol_version
            ));
        }
        let device_id = payload.device.id.trim().to_string();
        if device_id.is_empty() {
            return Err("同步设备 ID 不能为空".to_string());
        }
        if device_id == LOCAL_DEVICE_ID || device_id == "all" {
            return Err("非法同步设备 ID（不能使用保留值 local 或 all）".to_string());
        }
        let platform = payload.device.platform.trim().to_lowercase();
        if platform != "android" && platform != "windows" {
            return Err(format!("不支持的设备平台: {}", payload.device.platform));
        }
        let fallback_device_name = if payload.device.name.trim().is_empty() {
            device_id.clone()
        } else {
            payload.device.name.trim().to_string()
        };
        let model = payload.device.model.trim().to_string();
        let now_ts = Utc::now().timestamp();

        // 1. Persist uploaded covers outside the DB mutex using content-hash deduplication.
        let data_dir = self.data_dir();
        let covers_dir = crate::media_covers::media_covers_dir(&data_dir);
        let mut cover_map: HashMap<String, String> = HashMap::new();
        let mut saved_covers = 0usize;
        for (client_key, b64_or_data_url) in &payload.covers {
            let clean_client_key = client_key.trim().to_lowercase();
            let raw_b64 = b64_or_data_url
                .trim()
                .split_once(";base64,")
                .map(|(_, rest)| rest)
                .unwrap_or(b64_or_data_url.trim());
            let Ok(raw_bytes) = base64::engine::general_purpose::STANDARD.decode(raw_b64) else {
                continue;
            };
            if let Ok(Some(canonical_key)) =
                crate::media_covers::save_cover_bytes(&data_dir, &raw_bytes)
            {
                if !clean_client_key.is_empty() {
                    cover_map.insert(clean_client_key, canonical_key.clone());
                }
                cover_map.insert(canonical_key.clone(), canonical_key);
                saved_covers += 1;
            }
        }

        // 2. Atomically upsert device, apps, usage segments, media plays, and derived audio segments.
        let mut inner = self.inner.lock();
        let uncat_id = if platform == "android" {
            inner.android_uncategorized_id
        } else {
            inner.uncategorized_id
        };
        let tx = inner
            .conn
            .transaction()
            .map_err(|e| format!("Begin sync import tx failed: {}", e))?;

        let existing_device_name: Option<String> = tx
            .query_row(
                "SELECT name FROM devices WHERE id = ?1",
                params![device_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Query existing device failed: {}", e))?;

        let effective_device_name = match existing_device_name {
            Some(ref existing) if !existing.trim().is_empty() => existing.trim().to_string(),
            _ => fallback_device_name.clone(),
        };

        tx.execute(
            "INSERT INTO devices (id, name, platform, model, last_sync_ts, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT(id) DO UPDATE SET
                 platform = excluded.platform,
                 model = CASE WHEN excluded.model != '' THEN excluded.model ELSE devices.model END,
                 last_sync_ts = excluded.last_sync_ts",
            params![device_id, effective_device_name, platform, model, now_ts],
        )
        .map_err(|e| format!("Upsert device failed: {}", e))?;

        let mut app_id_map: HashMap<String, i64> = HashMap::new();
        let mut upserted_apps = 0usize;

        let upsert_sync_app = |tx: &Transaction<'_>,
                               raw_key: &str,
                               raw_pkg: &str,
                               raw_display: &str,
                               icon_b64: Option<&str>,
                               platform: &str,
                               uncat_id: i64,
                               now_ts: i64|
         -> Result<(String, i64), String> {
            let norm_key = normalize_sync_app_key(raw_key, raw_pkg, platform);
            let exe_name = if !raw_pkg.trim().is_empty() {
                raw_pkg.trim().to_string()
            } else {
                norm_key
                    .strip_prefix("android:")
                    .unwrap_or(&norm_key)
                    .to_string()
            };
            let display_name = if !raw_display.trim().is_empty() {
                raw_display.trim().to_string()
            } else {
                exe_name.clone()
            };
            let clean_icon = icon_b64
                .map(str::trim)
                .filter(|s| !s.is_empty());

            let existing: Option<(i64, Option<String>, String)> = tx
                .query_row(
                    "SELECT id, icon_base64, display_name FROM apps WHERE app_key = ?1",
                    params![norm_key],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()
                .map_err(|e| format!("Query sync app failed: {}", e))?;

            if let Some((id, existing_icon, existing_display)) = existing {
                let next_icon = if existing_icon.is_none() {
                    clean_icon
                } else {
                    None
                };
                let next_display = if existing_display.trim().is_empty() && !display_name.is_empty()
                {
                    display_name
                } else {
                    existing_display
                };
                // Never overwrite user's category_id, custom_alias, or is_ignored.
                tx.execute(
                    "UPDATE apps
                     SET display_name = ?1,
                         icon_base64 = COALESCE(icon_base64, ?2),
                         last_seen_at = MAX(last_seen_at, ?3)
                     WHERE id = ?4",
                    params![next_display, next_icon, now_ts, id],
                )
                .map_err(|e| format!("Update sync app failed: {}", e))?;
                return Ok((norm_key, id));
            }

            tx.execute(
                "INSERT INTO apps (app_key, exe_name, display_name, exe_path, icon_base64, category_id, is_ignored, platform, first_seen_at, last_seen_at)
                 VALUES (?1, ?2, ?3, NULL, ?4, ?5, 0, ?6, ?7, ?7)",
                params![norm_key, exe_name, display_name, clean_icon, uncat_id, platform, now_ts],
            )
            .map_err(|e| format!("Insert sync app failed: {}", e))?;
            Ok((norm_key, tx.last_insert_rowid()))
        };

        for app_item in &payload.apps {
            let key_probe = if !app_item.app_key.trim().is_empty() {
                app_item.app_key.trim()
            } else {
                app_item.package_name.trim()
            };
            if key_probe.is_empty() {
                continue;
            }
            let (norm_key, aid) = upsert_sync_app(
                &tx,
                &app_item.app_key,
                &app_item.package_name,
                &app_item.display_name,
                app_item.icon_base64.as_deref(),
                &platform,
                uncat_id,
                now_ts,
            )?;
            app_id_map.insert(norm_key, aid);
            upserted_apps += 1;
        }

        let mut inserted_usage_segments = 0usize;
        let mut skipped_duplicate_usage_segments = 0usize;
        for seg in &payload.usage_segments {
            let uid = seg.remote_uid.trim();
            if uid.is_empty() || seg.end_ts <= seg.start_ts || seg.end_ts - seg.start_ts < 1 {
                continue;
            }
            let norm_key = normalize_sync_app_key(&seg.app_key, "", &platform);
            if norm_key.is_empty() {
                continue;
            }
            let aid = if let Some(&cached) = app_id_map.get(&norm_key) {
                cached
            } else {
                let (k, id) = upsert_sync_app(
                    &tx, &norm_key, "", "", None, &platform, uncat_id, now_ts,
                )?;
                app_id_map.insert(k, id);
                upserted_apps += 1;
                id
            };

            let is_deleted: bool = tx
                .query_row(
                    "SELECT 1 FROM deleted_remote_segments WHERE device_id = ?1 AND remote_uid = ?2",
                    params![device_id, uid],
                    |_| Ok(true),
                )
                .optional()
                .map_err(|e| format!("Check remote segment tombstone failed: {}", e))?
                .unwrap_or(false);
            if is_deleted {
                skipped_duplicate_usage_segments += 1;
                continue;
            }

            let changed = tx
                .execute(
                    "INSERT OR IGNORE INTO usage_segments (app_id, start_ts, end_ts, is_manual, note, device_id, remote_uid)
                     VALUES (?1, ?2, ?3, 0, NULL, ?4, ?5)",
                    params![aid, seg.start_ts, seg.end_ts, device_id, uid],
                )
                .map_err(|e| format!("Insert synced usage_segment failed: {}", e))?;
            if changed > 0 {
                inserted_usage_segments += 1;
                tx.execute(
                    "UPDATE apps
                     SET first_seen_at = MIN(first_seen_at, ?1),
                         last_seen_at = MAX(last_seen_at, ?2)
                     WHERE id = ?3",
                    params![seg.start_ts, seg.end_ts, aid],
                )
                .map_err(|e| format!("Update app seen range failed: {}", e))?;
            } else {
                skipped_duplicate_usage_segments += 1;
            }
        }

        let mut inserted_media_plays = 0usize;
        let mut skipped_duplicate_media_plays = 0usize;
        let mut inserted_audio_segments = 0usize;
        let mut superseded_covers: HashSet<String> = HashSet::new();
        for play in &payload.media_plays {
            let uid = play.remote_uid.trim();
            let title = play.title.trim();
            if uid.is_empty()
                || title.is_empty()
                || play.end_ts <= play.start_ts
                || play.end_ts - play.start_ts < 10
            {
                continue;
            }
            let key_source = if !play.app_key.trim().is_empty() {
                play.app_key.trim()
            } else {
                play.source_app_id.trim()
            };
            let app_id: Option<i64> = if key_source.is_empty() {
                None
            } else {
                let norm_key = normalize_sync_app_key(key_source, "", &platform);
                if let Some(&cached) = app_id_map.get(&norm_key) {
                    Some(cached)
                } else {
                    let (k, id) = upsert_sync_app(
                        &tx, &norm_key, "", "", None, &platform, uncat_id, now_ts,
                    )?;
                    app_id_map.insert(k, id);
                    upserted_apps += 1;
                    Some(id)
                }
            };

            let existing_canonical = find_existing_cover_for_track(
                &tx,
                &covers_dir,
                title,
                play.artist.trim(),
                play.album.trim(),
            );
            let resolved_cover: Option<String> = if let Some(ref canonical) = existing_canonical {
                if let Some(raw) = play.cover_hash.as_deref() {
                    let clean = raw.trim().to_lowercase();
                    if let Some(mapped) = cover_map.get(&clean) {
                        if mapped != canonical {
                            superseded_covers.insert(mapped.clone());
                        }
                    } else if clean != *canonical && crate::media_covers::validate_cover_key(&clean) {
                        superseded_covers.insert(clean);
                    }
                }
                Some(canonical.clone())
            } else {
                play.cover_hash.as_deref().and_then(|raw| {
                    let clean = raw.trim().to_lowercase();
                    if clean.is_empty() {
                        return None;
                    }
                    if let Some(mapped) = cover_map.get(&clean) {
                        return Some(mapped.clone());
                    }
                    if crate::media_covers::validate_cover_key(&clean)
                        && covers_dir.join(&clean).is_file()
                    {
                        return Some(clean);
                    }
                    None
                })
            };

            let source_app_id = if !play.source_app_id.trim().is_empty() {
                play.source_app_id.trim().to_string()
            } else {
                play.app_key.trim().to_string()
            };

            let changed = tx
                .execute(
                    "INSERT OR IGNORE INTO media_plays (app_id, source_app_id, title, artist, album, cover_hash, start_ts, end_ts, device_id, remote_uid)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        app_id,
                        source_app_id,
                        title,
                        play.artist.trim(),
                        play.album.trim(),
                        resolved_cover,
                        play.start_ts,
                        play.end_ts,
                        device_id,
                        uid
                    ],
                )
                .map_err(|e| format!("Insert synced media_play failed: {}", e))?;

            if changed > 0 {
                inserted_media_plays += 1;
            } else {
                skipped_duplicate_media_plays += 1;
            }

            if play.also_record_audio_segment.unwrap_or(true) {
                if let Some(aid) = app_id {
                    let audio_uid = format!("ma:{}", uid);
                    let a_changed = tx
                        .execute(
                            "INSERT OR IGNORE INTO audio_segments (app_id, start_ts, end_ts, device_id, remote_uid)
                             VALUES (?1, ?2, ?3, ?4, ?5)",
                            params![aid, play.start_ts, play.end_ts, device_id, audio_uid],
                        )
                        .map_err(|e| format!("Insert derived audio_segment failed: {}", e))?;
                    if a_changed > 0 {
                        inserted_audio_segments += 1;
                    }
                }
            }
        }

        tx.commit()
            .map_err(|e| format!("Commit sync import tx failed: {}", e))?;
        let _ = inner.conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE);");
        drop(inner);

        // Automatically unify duplicate covers only when new covers arrived or were superseded.
        if run_sync_dedup && (saved_covers > 0 || !superseded_covers.is_empty()) {
            let _ = self.deduplicate_media_covers_internal(&[], &superseded_covers);
        }

        Ok((
            SyncImportResult {
                device_id,
                device_name: effective_device_name,
                upserted_apps,
                inserted_usage_segments,
                skipped_duplicate_usage_segments,
                inserted_media_plays,
                skipped_duplicate_media_plays,
                inserted_audio_segments,
                saved_covers,
                synced_at_ts: now_ts,
            },
            superseded_covers,
        ))
    }

    pub fn import_offline_sync_file(&self, file_path: &Path) -> Result<SyncImportResult, String> {
        let meta = fs::metadata(file_path)
            .map_err(|e| format!("无法读取同步文件 {:?}: {}", file_path, e))?;
        if meta.len() > 32 * 1024 * 1024 {
            return Err("同步文件超过 32 MB 大小上限".to_string());
        }
        let raw = fs::read_to_string(file_path)
            .map_err(|e| format!("读取同步文件内容失败: {}", e))?;
        let payload: SyncPayload =
            serde_json::from_str(&raw).map_err(|e| format!("同步文件 JSON 解析失败: {}", e))?;
        self.import_device_sync_payload(&payload)
    }

    pub fn find_app_id_by_key(&self, app_key: &str) -> Result<Option<i64>, String> {
        let key = app_key.trim();
        if key.is_empty() {
            return Ok(None);
        }
        self.with_read_conn(|conn| {
            conn.query_row(
                "SELECT id FROM apps WHERE app_key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("Query app id by key failed: {}", e))
        })
    }

    pub fn get_sync_categories_snapshot(&self) -> Result<SyncCategoriesSnapshot, String> {
        self.with_read_conn(|conn| {
            let mut cat_stmt = conn
                .prepare(
                    "SELECT id, name, color, is_system, sort_order
                     FROM categories
                     WHERE platform = 'android'
                     ORDER BY is_system ASC, sort_order ASC, id ASC",
                )
                .map_err(|e| format!("Prepare sync categories query failed: {}", e))?;
            let categories = cat_stmt
                .query_map([], |row| {
                    Ok(SyncCategoryItem {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        color: row.get(2)?,
                        is_system: row.get::<_, i64>(3)? != 0,
                        sort_order: row.get(4)?,
                    })
                })
                .map_err(|e| format!("Query sync categories failed: {}", e))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("Collect sync categories failed: {}", e))?;
            drop(cat_stmt);

            let mut app_stmt = conn
                .prepare(
                    "SELECT a.app_key, a.category_id, c.name
                     FROM apps a
                     JOIN categories c ON c.id = a.category_id
                     WHERE a.platform = 'android'
                     ORDER BY a.app_key ASC",
                )
                .map_err(|e| format!("Prepare sync app categories query failed: {}", e))?;
            let app_categories = app_stmt
                .query_map([], |row| {
                    Ok(SyncAppCategoryBinding {
                        app_key: row.get(0)?,
                        category_id: row.get(1)?,
                        category_name: row.get(2)?,
                    })
                })
                .map_err(|e| format!("Query sync app categories failed: {}", e))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("Collect sync app categories failed: {}", e))?;
            drop(app_stmt);

            Ok(SyncCategoriesSnapshot {
                categories,
                app_categories,
            })
        })
    }

    /// Unify duplicate album/track covers (e.g. PC SMTC `.png` vs Android `.jpg`) onto a single
    /// canonical cover file and delete unreferenced duplicate files from `media_covers/`.
    /// Returns `(updated_rows, deleted_files, reclaimed_bytes)`.
    pub fn deduplicate_media_covers(
        &self,
        active_cover_hash: Option<&str>,
    ) -> Result<(usize, usize, u64), String> {
        let protected: Vec<String> = active_cover_hash
            .into_iter()
            .map(|s| s.to_string())
            .collect();
        self.deduplicate_media_covers_with_protected(&protected)
    }

    pub fn deduplicate_media_covers_with_protected(
        &self,
        protected_covers: &[String],
    ) -> Result<(usize, usize, u64), String> {
        let empty = HashSet::new();
        self.deduplicate_media_covers_internal(protected_covers, &empty)
    }

    pub fn deduplicate_media_covers_with_unlinked(
        &self,
        protected_covers: &[String],
        extra_unlinked: &HashSet<String>,
    ) -> Result<(usize, usize, u64), String> {
        self.deduplicate_media_covers_internal(protected_covers, extra_unlinked)
    }

    fn deduplicate_media_covers_internal(
        &self,
        protected_covers: &[String],
        extra_unlinked: &HashSet<String>,
    ) -> Result<(usize, usize, u64), String> {
        let data_dir = self.data_dir();
        let covers_dir = crate::media_covers::media_covers_dir(&data_dir);

        let (updated_rows, referenced, unlinked_hashes): (usize, HashSet<String>, HashSet<String>) = {
            let mut inner = self.inner.lock();
            let tx = inner
                .conn
                .transaction()
                .map_err(|e| format!("Begin cover dedup tx failed: {}", e))?;
            let mut updated = 0usize;
            let mut unlinked: HashSet<String> = extra_unlinked
                .iter()
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty())
                .collect();

            // Phase A: Deduplicate by (LOWER(TRIM(album)), LOWER(TRIM(artist)))
            let album_groups: Vec<(String, String)> = {
                let mut stmt = tx
                    .prepare(
                        "SELECT LOWER(TRIM(album)), LOWER(TRIM(artist))
                         FROM media_plays
                         WHERE cover_hash IS NOT NULL
                           AND TRIM(album) != ''
                           AND TRIM(artist) != ''
                         GROUP BY LOWER(TRIM(album)), LOWER(TRIM(artist))
                         HAVING COUNT(DISTINCT cover_hash) > 1",
                    )
                    .map_err(|e| format!("Prepare album cover dedup failed: {}", e))?;
                let rows = stmt
                    .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
                    .map_err(|e| format!("Query album cover dedup failed: {}", e))?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| format!("Collect album cover dedup failed: {}", e))?;
                rows
            };

            for (album_key, artist_key) in album_groups {
                let hashes: Vec<String> = {
                    let mut stmt = tx
                        .prepare(
                            "SELECT DISTINCT cover_hash
                             FROM media_plays
                             WHERE cover_hash IS NOT NULL
                               AND LOWER(TRIM(album)) = ?1
                               AND LOWER(TRIM(artist)) = ?2",
                        )
                        .map_err(|e| format!("Prepare album hashes failed: {}", e))?;
                    let rows = stmt
                        .query_map(params![album_key, artist_key], |row| row.get::<_, String>(0))
                        .map_err(|e| format!("Query album hashes failed: {}", e))?
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|e| format!("Collect album hashes failed: {}", e))?;
                    rows
                };
                if let Some(canonical) = pick_canonical_cover(&covers_dir, &hashes) {
                    for h in &hashes {
                        let clean = h.trim().to_lowercase();
                        if clean != canonical && !clean.is_empty() {
                            unlinked.insert(clean);
                        }
                    }
                    let changed = tx
                        .execute(
                            "UPDATE media_plays
                             SET cover_hash = ?1
                             WHERE cover_hash IS NOT NULL
                               AND cover_hash != ?1
                               AND LOWER(TRIM(album)) = ?2
                               AND LOWER(TRIM(artist)) = ?3",
                            params![canonical, album_key, artist_key],
                        )
                        .map_err(|e| format!("Update album canonical cover failed: {}", e))?;
                    updated += changed;
                }
            }

            // Phase B: Deduplicate by (LOWER(TRIM(title)), LOWER(TRIM(artist)))
            let title_groups: Vec<(String, String)> = {
                let mut stmt = tx
                    .prepare(
                        "SELECT LOWER(TRIM(title)), LOWER(TRIM(artist))
                         FROM media_plays
                         WHERE cover_hash IS NOT NULL
                           AND TRIM(title) != ''
                           AND TRIM(artist) != ''
                         GROUP BY LOWER(TRIM(title)), LOWER(TRIM(artist))
                         HAVING COUNT(DISTINCT cover_hash) > 1",
                    )
                    .map_err(|e| format!("Prepare title cover dedup failed: {}", e))?;
                let rows = stmt
                    .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
                    .map_err(|e| format!("Query title cover dedup failed: {}", e))?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| format!("Collect title cover dedup failed: {}", e))?;
                rows
            };

            for (title_key, artist_key) in title_groups {
                let hashes: Vec<String> = {
                    let mut stmt = tx
                        .prepare(
                            "SELECT DISTINCT cover_hash
                             FROM media_plays
                             WHERE cover_hash IS NOT NULL
                               AND LOWER(TRIM(title)) = ?1
                               AND LOWER(TRIM(artist)) = ?2",
                        )
                        .map_err(|e| format!("Prepare title hashes failed: {}", e))?;
                    let rows = stmt
                        .query_map(params![title_key, artist_key], |row| row.get::<_, String>(0))
                        .map_err(|e| format!("Query title hashes failed: {}", e))?
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|e| format!("Collect title hashes failed: {}", e))?;
                    rows
                };
                if let Some(canonical) = pick_canonical_cover(&covers_dir, &hashes) {
                    for h in &hashes {
                        let clean = h.trim().to_lowercase();
                        if clean != canonical && !clean.is_empty() {
                            unlinked.insert(clean);
                        }
                    }
                    let changed = tx
                        .execute(
                            "UPDATE media_plays
                             SET cover_hash = ?1
                             WHERE cover_hash IS NOT NULL
                               AND cover_hash != ?1
                               AND LOWER(TRIM(title)) = ?2
                               AND LOWER(TRIM(artist)) = ?3",
                            params![canonical, title_key, artist_key],
                        )
                        .map_err(|e| format!("Update title canonical cover failed: {}", e))?;
                    updated += changed;
                }
            }

            let mut refs: HashSet<String> = HashSet::new();
            {
                let mut stmt = tx
                    .prepare("SELECT DISTINCT cover_hash FROM media_plays WHERE cover_hash IS NOT NULL")
                    .map_err(|e| format!("Prepare referenced covers query failed: {}", e))?;
                let rows = stmt
                    .query_map([], |row| row.get::<_, String>(0))
                    .map_err(|e| format!("Query referenced covers failed: {}", e))?;
                for r in rows.flatten() {
                    let clean = r.trim().to_lowercase();
                    if crate::media_covers::validate_cover_key(&clean) {
                        refs.insert(clean);
                    }
                }
            }
            for active in protected_covers {
                let clean = active.trim().to_lowercase();
                if crate::media_covers::validate_cover_key(&clean) {
                    refs.insert(clean);
                }
            }

            tx.commit()
                .map_err(|e| format!("Commit cover dedup tx failed: {}", e))?;
            (updated, refs, unlinked)
        };

        let (deleted_files, reclaimed_bytes) =
            crate::media_covers::delete_orphan_covers_with_grace(
                &data_dir,
                &referenced,
                &unlinked_hashes,
                crate::media_covers::ORPHAN_GRACE_SECS,
            );
        Ok((updated_rows, deleted_files, reclaimed_bytes))
    }
}

fn pick_canonical_cover(covers_dir: &Path, hashes: &[String]) -> Option<String> {
    let mut candidates: Vec<(bool, u8, u64, String)> = Vec::new();
    for raw in hashes {
        let key = raw.trim().to_lowercase();
        if !crate::media_covers::validate_cover_key(&key) {
            continue;
        }
        let path = covers_dir.join(&key);
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let len = meta.len();
        if !meta.is_file() || len == 0 {
            continue;
        }
        // Prefer real thumbnails (>= 2 KiB), then compressed formats (.jpg/.webp), then smaller size.
        let is_tiny = len < 2048;
        let ext_rank = if key.ends_with(".jpg") || key.ends_with(".webp") {
            0u8
        } else {
            1u8
        };
        candidates.push((is_tiny, ext_rank, len, key));
    }
    candidates.sort();
    candidates.into_iter().next().map(|(_, _, _, key)| key)
}

fn find_existing_cover_for_track(
    conn: &Connection,
    covers_dir: &Path,
    title: &str,
    artist: &str,
    album: &str,
) -> Option<String> {
    let a = artist.trim();
    let al = album.trim();
    let t = title.trim();

    if !al.is_empty() && !a.is_empty() {
        if let Ok(mut stmt) = conn.prepare(
            "SELECT DISTINCT cover_hash
             FROM media_plays
             WHERE cover_hash IS NOT NULL
               AND LOWER(TRIM(album)) = LOWER(?1)
               AND LOWER(TRIM(artist)) = LOWER(?2)",
        ) {
            if let Ok(rows) = stmt.query_map(params![al, a], |row| row.get::<_, String>(0)) {
                let list: Vec<String> = rows.flatten().collect();
                if let Some(best) = pick_canonical_cover(covers_dir, &list) {
                    return Some(best);
                }
            }
        }
    }

    if !t.is_empty() && !a.is_empty() {
        if let Ok(mut stmt) = conn.prepare(
            "SELECT DISTINCT cover_hash
             FROM media_plays
             WHERE cover_hash IS NOT NULL
               AND LOWER(TRIM(title)) = LOWER(?1)
               AND LOWER(TRIM(artist)) = LOWER(?2)",
        ) {
            if let Ok(rows) = stmt.query_map(params![t, a], |row| row.get::<_, String>(0)) {
                let list: Vec<String> = rows.flatten().collect();
                if let Some(best) = pick_canonical_cover(covers_dir, &list) {
                    return Some(best);
                }
            }
        }
    }

    None
}

fn open_connection(path: &Path) -> Result<Connection, String> {
    let conn = Connection::open(path)
        .map_err(|e| format!("Failed to open SQLite database {:?}: {}", path, e))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;",
    )
    .map_err(|e| format!("Failed to configure SQLite PRAGMAs: {}", e))?;
    Ok(conn)
}

fn open_read_connection(path: &Path) -> Result<Connection, String> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("Failed to open read-only SQLite database {:?}: {}", path, e))?;
    conn.execute_batch(
        "PRAGMA query_only = ON;
         PRAGMA busy_timeout = 5000;",
    )
    .map_err(|e| format!("Failed to configure read-only SQLite PRAGMAs: {}", e))?;
    Ok(conn)
}

fn init_schema(conn: &Connection) -> Result<(i64, i64), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS categories (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            color TEXT NOT NULL,
            is_system INTEGER NOT NULL DEFAULT 0,
            sort_order INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            platform TEXT NOT NULL DEFAULT 'windows',
            UNIQUE(platform, name)
        );

        CREATE TABLE IF NOT EXISTS apps (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            app_key TEXT NOT NULL UNIQUE,
            exe_name TEXT NOT NULL,
            display_name TEXT NOT NULL,
            custom_alias TEXT,
            exe_path TEXT,
            icon_base64 TEXT,
            category_id INTEGER NOT NULL REFERENCES categories(id),
            is_ignored INTEGER NOT NULL DEFAULT 0,
            first_seen_at INTEGER NOT NULL,
            last_seen_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS usage_segments (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            app_id INTEGER NOT NULL REFERENCES apps(id) ON DELETE CASCADE,
            start_ts INTEGER NOT NULL,
            end_ts INTEGER NOT NULL,
            is_manual INTEGER NOT NULL DEFAULT 0,
            note TEXT
        );

        CREATE INDEX IF NOT EXISTS idx_segments_time ON usage_segments(start_ts, end_ts);
        CREATE INDEX IF NOT EXISTS idx_segments_app_time ON usage_segments(app_id, start_ts, end_ts);

        CREATE TABLE IF NOT EXISTS audio_segments (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            app_id INTEGER NOT NULL REFERENCES apps(id) ON DELETE CASCADE,
            start_ts INTEGER NOT NULL,
            end_ts INTEGER NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_audio_segments_time ON audio_segments(start_ts, end_ts);
        CREATE INDEX IF NOT EXISTS idx_audio_segments_app_time ON audio_segments(app_id, start_ts, end_ts);

        CREATE TABLE IF NOT EXISTS media_plays (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            app_id INTEGER REFERENCES apps(id) ON DELETE SET NULL,
            source_app_id TEXT NOT NULL,
            title TEXT NOT NULL,
            artist TEXT NOT NULL DEFAULT '',
            album TEXT NOT NULL DEFAULT '',
            cover_hash TEXT,
            start_ts INTEGER NOT NULL,
            end_ts INTEGER NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_media_plays_time ON media_plays(start_ts, end_ts);
        CREATE INDEX IF NOT EXISTS idx_media_plays_app_time ON media_plays(app_id, start_ts, end_ts);
        CREATE INDEX IF NOT EXISTS idx_media_plays_album_artist_norm
            ON media_plays(LOWER(TRIM(album)), LOWER(TRIM(artist)))
            WHERE cover_hash IS NOT NULL;
        CREATE INDEX IF NOT EXISTS idx_media_plays_title_artist_norm
            ON media_plays(LOWER(TRIM(title)), LOWER(TRIM(artist)))
            WHERE cover_hash IS NOT NULL;
        CREATE INDEX IF NOT EXISTS idx_media_plays_cover_hash
            ON media_plays(cover_hash)
            WHERE cover_hash IS NOT NULL;

        CREATE TABLE IF NOT EXISTS settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS devices (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            platform TEXT NOT NULL,
            model TEXT NOT NULL DEFAULT '',
            last_sync_ts INTEGER,
            created_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS deleted_remote_segments (
            device_id TEXT NOT NULL,
            remote_uid TEXT NOT NULL,
            deleted_at INTEGER NOT NULL,
            PRIMARY KEY (device_id, remote_uid)
        );",
    )
    .map_err(|e| format!("Failed to initialize database schema: {}", e))?;

    ensure_usage_segments_columns(conn)?;
    ensure_multi_device_columns(conn)?;
    ensure_categories_platform_isolation(conn)?;

    let now = Utc::now().timestamp();
    conn.execute(
        "INSERT OR IGNORE INTO devices (id, name, platform, model, last_sync_ts, created_at)
         VALUES (?1, ?2, 'windows', '', NULL, ?3)",
        params![LOCAL_DEVICE_ID, LOCAL_DEVICE_NAME, now],
    )
    .map_err(|e| format!("Seed local device failed: {}", e))?;
    let win_cat_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM categories WHERE platform = 'windows'",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);

    if win_cat_count == 0 {
        let defaults = [
            ("工作/开发", "#3B82F6", 0, 1),
            ("学习", "#10B981", 0, 2),
            ("娱乐", "#F59E0B", 0, 3),
            ("社交", "#EC4899", 0, 4),
            ("工具", "#8B5CF6", 0, 5),
            (UNCATEGORIZED_NAME, UNCATEGORIZED_COLOR, 1, 999),
        ];
        for (name, color, is_system, order) in defaults {
            conn.execute(
                "INSERT OR IGNORE INTO categories (name, color, is_system, sort_order, created_at, platform)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'windows')",
                params![name, color, is_system, order, now],
            )
            .map_err(|e| format!("Seed default category failed: {}", e))?;
        }
    }

    // Ensure Windows system uncategorized category exists
    let uncat_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM categories WHERE platform = 'windows' AND is_system = 1 LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| format!("Query system category failed: {}", e))?;

    let uncat_id = match uncat_id {
        Some(id) => id,
        None => {
            conn.execute(
                "INSERT INTO categories (name, color, is_system, sort_order, created_at, platform)
                 VALUES (?1, ?2, 1, 999, ?3, 'windows')",
                params![UNCATEGORIZED_NAME, UNCATEGORIZED_COLOR, now],
            )
            .map_err(|e| format!("Create system category failed: {}", e))?;
            conn.last_insert_rowid()
        }
    };

    // Ensure Android system uncategorized category exists
    let android_uncat_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM categories WHERE platform = 'android' AND is_system = 1 LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| format!("Query android system category failed: {}", e))?;

    let android_uncat_id = match android_uncat_id {
        Some(id) => id,
        None => {
            conn.execute(
                "INSERT INTO categories (name, color, is_system, sort_order, created_at, platform)
                 VALUES (?1, ?2, 1, 999, ?3, 'android')",
                params![UNCATEGORIZED_NAME, UNCATEGORIZED_COLOR, now],
            )
            .map_err(|e| format!("Create android system category failed: {}", e))?;
            conn.last_insert_rowid()
        }
    };

    // Seed clean mobile starter categories only when none exist yet
    let android_custom_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM categories WHERE platform = 'android' AND is_system = 0",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);
    if android_custom_count == 0 {
        let mobile_defaults = [
            ("音乐", "#EC4899", 1),
            ("社交", "#10B981", 2),
            ("娱乐", "#F59E0B", 3),
            ("游戏", "#6366F1", 4),
            ("工具", "#06B6D4", 5),
        ];
        for (name, color, order) in mobile_defaults {
            conn.execute(
                "INSERT OR IGNORE INTO categories (name, color, is_system, sort_order, created_at, platform)
                 VALUES (?1, ?2, 0, ?3, ?4, 'android')",
                params![name, color, order, now],
            )
            .map_err(|e| format!("Seed mobile category failed: {}", e))?;
        }
    }

    // Re-point any existing Android apps that still reference a Windows category
    migrate_android_apps_to_android_categories(conn, android_uncat_id, now)?;

    // Seed default settings
    let default_settings = [
        ("idle_threshold_minutes", "5"),
        ("show_tray_icon", "true"),
        ("theme", "system"),
        ("media_prune_enabled", "true"),
        ("media_prune_days", "30"),
        ("auto_backup_enabled", "true"),
        ("auto_backup_interval_days", "1"),
        ("auto_backup_retention_days", "14"),
        ("pre_upgrade_backup_enabled", "true"),
    ];
    for (k, v) in default_settings {
        conn.execute(
            "INSERT OR IGNORE INTO settings (key, value) VALUES (?1, ?2)",
            params![k, v],
        )
        .map_err(|e| format!("Seed setting failed: {}", e))?;
    }

    Ok((uncat_id, android_uncat_id))
}

fn ensure_categories_platform_isolation(conn: &Connection) -> Result<(), String> {
    let mut stmt = conn
        .prepare("PRAGMA table_info(categories)")
        .map_err(|e| format!("Inspect categories columns failed: {}", e))?;
    let cols = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|e| format!("Read categories columns failed: {}", e))?;
    let mut has_platform = false;
    for col in cols {
        if col.map_err(|e| e.to_string())? == "platform" {
            has_platform = true;
            break;
        }
    }
    drop(stmt);

    if !has_platform {
        conn.execute_batch("PRAGMA foreign_keys = OFF;")
            .map_err(|e| format!("Disable foreign_keys failed: {}", e))?;
        let migrate_res = conn.execute_batch(
            "BEGIN;
             CREATE TABLE categories_new (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 name TEXT NOT NULL,
                 color TEXT NOT NULL,
                 is_system INTEGER NOT NULL DEFAULT 0,
                 sort_order INTEGER NOT NULL DEFAULT 0,
                 created_at INTEGER NOT NULL,
                 platform TEXT NOT NULL DEFAULT 'windows',
                 UNIQUE(platform, name)
             );
             INSERT INTO categories_new (id, name, color, is_system, sort_order, created_at, platform)
             SELECT id, name, color, is_system, sort_order, created_at, 'windows' FROM categories;
             DROP TABLE categories;
             ALTER TABLE categories_new RENAME TO categories;
             COMMIT;",
        );
        if migrate_res.is_err() && !conn.is_autocommit() {
            let _ = conn.execute_batch("ROLLBACK;");
        }
        let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
        migrate_res.map_err(|e| format!("Migrate categories platform isolation failed: {}", e))?;
    }
    Ok(())
}

fn migrate_android_apps_to_android_categories(
    conn: &Connection,
    android_uncat_id: i64,
    now_ts: i64,
) -> Result<(), String> {
    let mismatched: Vec<(i64, String, String, i64)> = {
        let mut stmt = conn
            .prepare(
                "SELECT a.id, c.name, c.color, c.is_system
                 FROM apps a
                 JOIN categories c ON c.id = a.category_id
                 WHERE a.platform = 'android' AND c.platform != 'android'",
            )
            .map_err(|e| format!("Query mismatched android app categories failed: {}", e))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })
            .map_err(|e| format!("Read mismatched android app categories failed: {}", e))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("Collect mismatched android app categories failed: {}", e))?;
        rows
    };

    for (app_id, cat_name, cat_color, is_system) in mismatched {
        let target_cat_id = if is_system != 0 {
            android_uncat_id
        } else {
            let existing: Option<i64> = conn
                .query_row(
                    "SELECT id FROM categories WHERE platform = 'android' AND name = ?1",
                    params![cat_name],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| format!("Lookup android category failed: {}", e))?;
            if let Some(id) = existing {
                id
            } else {
                let max_order: i64 = conn
                    .query_row(
                        "SELECT COALESCE(MAX(sort_order), 0) FROM categories WHERE platform = 'android' AND is_system = 0",
                        [],
                        |row| row.get(0),
                    )
                    .unwrap_or(0);
                conn.execute(
                    "INSERT INTO categories (name, color, is_system, sort_order, created_at, platform)
                     VALUES (?1, ?2, 0, ?3, ?4, 'android')",
                    params![cat_name, cat_color, max_order + 1, now_ts],
                )
                .map_err(|e| format!("Create mirrored android category failed: {}", e))?;
                conn.last_insert_rowid()
            }
        };
        conn.execute(
            "UPDATE apps SET category_id = ?1 WHERE id = ?2",
            params![target_cat_id, app_id],
        )
        .map_err(|e| format!("Repoint android app category failed: {}", e))?;
    }
    Ok(())
}

fn ensure_usage_segments_columns(conn: &Connection) -> Result<(), String> {
    let mut stmt = conn
        .prepare("PRAGMA table_info(usage_segments)")
        .map_err(|e| format!("Inspect usage_segments columns failed: {}", e))?;
    let cols = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|e| format!("Read usage_segments columns failed: {}", e))?;
    let mut has_is_manual = false;
    let mut has_note = false;
    for col in cols {
        let name = col.map_err(|e| format!("Read column name failed: {}", e))?;
        if name == "is_manual" {
            has_is_manual = true;
        } else if name == "note" {
            has_note = true;
        }
    }
    if !has_is_manual {
        conn.execute(
            "ALTER TABLE usage_segments ADD COLUMN is_manual INTEGER NOT NULL DEFAULT 0",
            [],
        )
        .map_err(|e| format!("Migrate usage_segments.is_manual failed: {}", e))?;
    }
    if !has_note {
        conn.execute("ALTER TABLE usage_segments ADD COLUMN note TEXT", [])
            .map_err(|e| format!("Migrate usage_segments.note failed: {}", e))?;
    }
    Ok(())
}

fn table_has_column(conn: &Connection, table: &str, column: &str) -> Result<bool, String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({})", table))
        .map_err(|e| format!("Inspect {} columns failed: {}", table, e))?;
    let cols = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|e| format!("Read {} columns failed: {}", table, e))?;
    for col in cols {
        if col.map_err(|e| format!("Read column name failed: {}", e))? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

fn ensure_multi_device_columns(conn: &Connection) -> Result<(), String> {
    if !table_has_column(conn, "apps", "platform")? {
        conn.execute(
            "ALTER TABLE apps ADD COLUMN platform TEXT NOT NULL DEFAULT 'windows'",
            [],
        )
        .map_err(|e| format!("Migrate apps.platform failed: {}", e))?;
    }

    for table in ["usage_segments", "audio_segments", "media_plays"] {
        if !table_has_column(conn, table, "device_id")? {
            conn.execute(
                &format!(
                    "ALTER TABLE {} ADD COLUMN device_id TEXT NOT NULL DEFAULT 'local'",
                    table
                ),
                [],
            )
            .map_err(|e| format!("Migrate {}.device_id failed: {}", table, e))?;
        }
        if !table_has_column(conn, table, "remote_uid")? {
            conn.execute(
                &format!("ALTER TABLE {} ADD COLUMN remote_uid TEXT", table),
                [],
            )
            .map_err(|e| format!("Migrate {}.remote_uid failed: {}", table, e))?;
        }
    }

    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_segments_device_time ON usage_segments(device_id, start_ts, end_ts);
         CREATE UNIQUE INDEX IF NOT EXISTS idx_segments_device_uid ON usage_segments(device_id, remote_uid) WHERE remote_uid IS NOT NULL;
         CREATE INDEX IF NOT EXISTS idx_audio_device_time ON audio_segments(device_id, start_ts, end_ts);
         CREATE UNIQUE INDEX IF NOT EXISTS idx_audio_device_uid ON audio_segments(device_id, remote_uid) WHERE remote_uid IS NOT NULL;
         CREATE INDEX IF NOT EXISTS idx_media_device_time ON media_plays(device_id, start_ts, end_ts);
         CREATE UNIQUE INDEX IF NOT EXISTS idx_media_device_uid ON media_plays(device_id, remote_uid) WHERE remote_uid IS NOT NULL;",
    )
    .map_err(|e| format!("Create multi-device indexes failed: {}", e))?;

    Ok(())
}

fn normalize_device_filter(device_id: Option<&str>) -> Option<String> {
    device_id
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
        .map(|s| s.to_string())
}

fn normalize_sync_app_key(raw_key: &str, raw_pkg: &str, platform: &str) -> String {
    let base = if !raw_key.trim().is_empty() {
        raw_key.trim().to_lowercase()
    } else {
        raw_pkg.trim().to_lowercase()
    };
    if base.is_empty() {
        return String::new();
    }
    if platform == "android" && !base.starts_with("android:") {
        format!("android:{}", base)
    } else {
        base
    }
}

fn generate_sync_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    #[cfg(windows)]
    {
        use windows::Win32::Security::Cryptography::{
            BCryptGenRandom, BCRYPT_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        };
        let status = unsafe {
            BCryptGenRandom(
                BCRYPT_ALG_HANDLE::default(),
                &mut bytes,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        status
            .ok()
            .map_err(|e| format!("生成安全随机密钥失败: {}", e))?;
    }
    #[cfg(not(windows))]
    {
        use std::io::Read;
        let mut f = fs::File::open("/dev/urandom")
            .map_err(|e| format!("无法打开 /dev/urandom: {}", e))?;
        f.read_exact(&mut bytes)
            .map_err(|e| format!("读取安全随机字节失败: {}", e))?;
    }
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{:02x}", b));
    }
    Ok(out)
}

fn get_app_info_by_id(conn: &Connection, app_id: i64) -> Result<AppInfo, String> {
    conn.query_row(
        "SELECT a.id, a.app_key, a.exe_name, a.display_name, a.custom_alias, a.exe_path,
                a.icon_base64, a.category_id, c.name, c.color, a.is_ignored, a.platform,
                a.first_seen_at, a.last_seen_at,
                COALESCE((SELECT SUM(MAX(0, s.end_ts - s.start_ts)) FROM usage_segments s WHERE s.app_id = a.id), 0) AS total_seconds
         FROM apps a
         JOIN categories c ON c.id = a.category_id
         WHERE a.id = ?1",
        params![app_id],
        |row| {
            let display_name: String = row.get(3)?;
            let custom_alias: Option<String> = row.get(4)?;
            let effective_name = custom_alias
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&display_name)
                .to_string();
            Ok(AppInfo {
                id: row.get(0)?,
                app_key: row.get(1)?,
                exe_name: row.get(2)?,
                display_name,
                custom_alias,
                effective_name,
                exe_path: row.get(5)?,
                icon_base64: row.get(6)?,
                category_id: row.get(7)?,
                category_name: row.get(8)?,
                category_color: row.get(9)?,
                is_ignored: row.get::<_, i64>(10)? != 0,
                platform: row.get(11)?,
                first_seen_at: row.get(12)?,
                last_seen_at: row.get(13)?,
                total_seconds: row.get(14)?,
            })
        },
    )
    .map_err(|e| format!("Load app info failed: {}", e))
}

fn validate_manual_range(start_ts: i64, end_ts: i64) -> Result<(), String> {
    if end_ts <= start_ts {
        return Err("结束时间必须晚于开始时间".to_string());
    }
    if end_ts > Utc::now().timestamp() {
        return Err("结束时间不能晚于当前时刻".to_string());
    }
    Ok(())
}

fn clean_note(note: Option<&str>) -> Option<&str> {
    note.map(str::trim).filter(|s| !s.is_empty())
}

fn ensure_active_app_exists(conn: &Connection, app_id: i64) -> Result<(), String> {
    let row: Option<(i64, String)> = conn
        .query_row(
            "SELECT is_ignored, platform FROM apps WHERE id = ?1",
            params![app_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| format!("Check app failed: {}", e))?;
    match row {
        None => Err("目标应用或项目不存在".to_string()),
        Some((_, platform)) if platform != "windows" => {
            Err(format!("仅允许为本机 PC (windows) 应用手动补录，当前应用平台为 {}", platform))
        }
        Some((v, _)) if v != 0 => Err("该应用已被加入忽略列表，请先取消忽略后再补录".to_string()),
        Some(_) => Ok(()),
    }
}

type SegmentMetaRow = (i64, i64, i64, i64, i64, Option<String>, String);

fn fetch_overlapping_segments(
    conn: &Connection,
    del_start: i64,
    del_end: i64,
    app_ids: Option<&[i64]>,
    device_id: Option<&str>,
) -> Result<Vec<SegmentMetaRow>, String> {
    let norm_device = normalize_device_filter(device_id);
    let mut sql = String::from(
        "SELECT id, app_id, start_ts, end_ts, is_manual, note, device_id FROM usage_segments
         WHERE end_ts > ?1 AND start_ts < ?2
           AND (?3 IS NULL OR device_id = ?3)",
    );
    if let Some(ids) = app_ids {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let id_list = ids
            .iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join(",");
        sql.push_str(&format!(" AND app_id IN ({})", id_list));
    }
    sql.push_str(" ORDER BY start_ts ASC, end_ts ASC");

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("Prepare overlapping segments failed: {}", e))?;
    let rows = stmt
        .query_map(params![del_start, del_end, norm_device], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
            ))
        })
        .map_err(|e| format!("Query overlapping segments failed: {}", e))?;

    let mut result = Vec::new();
    for r in rows {
        result.push(r.map_err(|e| format!("Read overlap row failed: {}", e))?);
    }
    Ok(result)
}

fn fetch_visible_overlapping_segments(
    conn: &Connection,
    start_ts: i64,
    end_ts: i64,
    exclude_segment_id: Option<i64>,
) -> Result<Vec<SegmentMetaRow>, String> {
    let mut sql = String::from(
        "SELECT s.id, s.app_id, s.start_ts, s.end_ts, s.is_manual, s.note, s.device_id
         FROM usage_segments s
         JOIN apps a ON a.id = s.app_id
         WHERE a.is_ignored = 0
           AND s.device_id = 'local'
           AND s.end_ts > ?1
           AND s.start_ts < ?2",
    );
    if let Some(ex_id) = exclude_segment_id {
        sql.push_str(&format!(" AND s.id != {}", ex_id));
    }
    sql.push_str(" ORDER BY s.start_ts ASC, s.end_ts ASC");

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| format!("Prepare visible overlapping segments failed: {}", e))?;
    let rows = stmt
        .query_map(params![start_ts, end_ts], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
            ))
        })
        .map_err(|e| format!("Query visible overlapping segments failed: {}", e))?;

    let mut result = Vec::new();
    for r in rows {
        result.push(r.map_err(|e| format!("Read visible overlap row failed: {}", e))?);
    }
    Ok(result)
}

fn compute_gaps_and_stats(
    start_ts: i64,
    end_ts: i64,
    rows: &[SegmentMetaRow],
) -> (Vec<(i64, i64)>, ManualSegmentPreview) {
    let requested_seconds = (end_ts - start_ts).max(0);
    let mut deleted_segments = 0i64;
    let mut trimmed_segments = 0i64;
    let mut split_segments = 0i64;
    let mut clipped: Vec<(i64, i64)> = Vec::with_capacity(rows.len());

    for (_id, _app_id, s, e, _is_manual, _note, _device_id) in rows {
        if *s >= start_ts && *e <= end_ts {
            deleted_segments += 1;
        } else if *s < start_ts && *e > end_ts {
            split_segments += 1;
        } else if (*s < start_ts && *e > start_ts && *e <= end_ts)
            || (*s >= start_ts && *s < end_ts && *e > end_ts)
        {
            trimmed_segments += 1;
        }
        let cs = (*s).max(start_ts);
        let ce = (*e).min(end_ts);
        if ce > cs {
            clipped.push((cs, ce));
        }
    }

    clipped.sort_by_key(|&(cs, ce)| (cs, ce));
    let mut merged: Vec<(i64, i64)> = Vec::new();
    for (cs, ce) in clipped {
        if let Some(last) = merged.last_mut() {
            if cs <= last.1 {
                last.1 = last.1.max(ce);
                continue;
            }
        }
        merged.push((cs, ce));
    }

    let overlapping_seconds: i64 = merged.iter().map(|(s, e)| e - s).sum();
    let mut gaps: Vec<(i64, i64)> = Vec::new();
    let mut cursor = start_ts;
    for (os, oe) in merged {
        if os > cursor {
            gaps.push((cursor, os));
        }
        cursor = cursor.max(oe);
    }
    if cursor < end_ts {
        gaps.push((cursor, end_ts));
    }
    let fillable_seconds: i64 = gaps.iter().map(|(s, e)| e - s).sum();

    let preview = ManualSegmentPreview {
        requested_seconds,
        overlapping_segments: rows.len() as i64,
        overlapping_seconds,
        gap_count: gaps.len() as i64,
        fillable_seconds,
        deleted_segments,
        trimmed_segments,
        split_segments,
    };
    (gaps, preview)
}

fn record_deleted_remote_tombstone(tx: &Transaction<'_>, segment_id: i64) -> Result<(), String> {
    let row: Option<(String, Option<String>)> = tx
        .query_row(
            "SELECT device_id, remote_uid FROM usage_segments WHERE id = ?1",
            params![segment_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| format!("Lookup segment remote_uid failed: {}", e))?;
    if let Some((device_id, Some(remote_uid))) = row {
        if device_id != LOCAL_DEVICE_ID && !remote_uid.trim().is_empty() {
            tx.execute(
                "INSERT OR IGNORE INTO deleted_remote_segments (device_id, remote_uid, deleted_at)
                 VALUES (?1, ?2, ?3)",
                params![device_id, remote_uid, Utc::now().timestamp()],
            )
            .map_err(|e| format!("Insert remote segment tombstone failed: {}", e))?;
        }
    }
    Ok(())
}

fn ensure_not_live_db_path(data_dir: &Path, dest_path: &Path) -> Result<(), String> {
    let canon_dir = fs::canonicalize(data_dir).unwrap_or_else(|_| data_dir.to_path_buf());
    let dest_abs = if dest_path.is_absolute() {
        if let Some(parent) = dest_path.parent() {
            let p = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
            match dest_path.file_name() {
                Some(name) => p.join(name),
                None => dest_path.to_path_buf(),
            }
        } else {
            dest_path.to_path_buf()
        }
    } else {
        dest_path.to_path_buf()
    };
    let dest_norm = normalize_path_cmp(&dest_abs);
    for forbidden in [DB_FILENAME, "timetrace.db-wal", "timetrace.db-shm"] {
        let live_norm = normalize_path_cmp(&canon_dir.join(forbidden));
        if dest_norm == live_norm {
            return Err("导出目标路径不能覆盖正在使用的实时数据库文件".to_string());
        }
    }
    Ok(())
}

fn overwrite_overlapping_segments(
    tx: &Transaction<'_>,
    range_start: i64,
    range_end: i64,
    rows: &[SegmentMetaRow],
) -> Result<(i64, i64, i64, i64), String> {
    let mut deleted_segments = 0i64;
    let mut trimmed_segments = 0i64;
    let mut split_segments = 0i64;
    let mut total_removed_seconds = 0i64;

    for (id, app_id, s, e, is_manual, note, device_id) in rows {
        record_deleted_remote_tombstone(tx, *id)?;
        if *s >= range_start && *e <= range_end {
            tx.execute("DELETE FROM usage_segments WHERE id = ?1", params![id])
                .map_err(|err| format!("Delete segment failed: {}", err))?;
            deleted_segments += 1;
            total_removed_seconds += e - s;
        } else if *s < range_start && *e > range_end {
            tx.execute(
                "UPDATE usage_segments SET end_ts = ?1 WHERE id = ?2",
                params![range_start, id],
            )
            .map_err(|err| format!("Split update failed: {}", err))?;
            tx.execute(
                "INSERT INTO usage_segments (app_id, start_ts, end_ts, is_manual, note, device_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![app_id, range_end, e, is_manual, note, device_id],
            )
            .map_err(|err| format!("Split insert failed: {}", err))?;
            split_segments += 1;
            total_removed_seconds += range_end - range_start;
        } else if *s < range_start && *e > range_start && *e <= range_end {
            tx.execute(
                "UPDATE usage_segments SET end_ts = ?1 WHERE id = ?2",
                params![range_start, id],
            )
            .map_err(|err| format!("Trim right failed: {}", err))?;
            trimmed_segments += 1;
            total_removed_seconds += e - range_start;
        } else if *s >= range_start && *s < range_end && *e > range_end {
            tx.execute(
                "UPDATE usage_segments SET start_ts = ?1 WHERE id = ?2",
                params![range_end, id],
            )
            .map_err(|err| format!("Trim left failed: {}", err))?;
            trimmed_segments += 1;
            total_removed_seconds += range_end - s;
        }
    }

    Ok((
        deleted_segments,
        trimmed_segments,
        split_segments,
        total_removed_seconds,
    ))
}

fn backup_conn_to_path(src: &Connection, dest_path: &Path) -> Result<(), String> {
    let mut dst = Connection::open(dest_path)
        .map_err(|e| format!("无法打开目标数据库 {:?}: {}", dest_path, e))?;
    let backup = Backup::new(src, &mut dst)
        .map_err(|e| format!("初始化数据库复制失败: {}", e))?;
    backup
        .run_to_completion(100, Duration::from_millis(10), None)
        .map_err(|e| format!("复制数据库失败: {}", e))?;
    Ok(())
}

fn upsert_setting_conn(conn: &Connection, key: &str, value: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )
    .map_err(|e| format!("Set setting {} failed: {}", key, e))?;
    Ok(())
}

fn get_setting_conn(conn: &Connection, key: &str) -> Result<Option<String>, String> {
    conn.query_row(
        "SELECT value FROM settings WHERE key = ?1",
        params![key],
        |row| row.get(0),
    )
    .optional()
    .map_err(|e| format!("Get setting {} failed: {}", key, e))
}

fn sanitize_version_token(ver: &str) -> String {
    let cleaned: String = ver
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    if cleaned.is_empty() {
        "unknown".to_string()
    } else {
        cleaned
    }
}

fn local_date_from_ts(ts: i64) -> NaiveDate {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|dt| dt.date_naive())
        .unwrap_or_else(|| {
            Utc.timestamp_opt(ts, 0)
                .single()
                .map(|dt| dt.date_naive())
                .unwrap_or_else(|| Utc::now().date_naive())
        })
}

fn local_ymd_from_ts(ts: i64) -> String {
    local_date_from_ts(ts).format("%Y-%m-%d").to_string()
}

fn format_compact_local_ts(ts: i64) -> String {
    let formatted = Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|dt| dt.format("%Y%m%d-%H%M%S").to_string());
    if let Some(s) = formatted {
        return s;
    }
    Utc.timestamp_opt(ts, 0)
        .single()
        .map(|dt| dt.format("%Y%m%d-%H%M%S").to_string())
        .unwrap_or_else(|| ts.to_string())
}

fn parse_compact_local_ts(s: &str) -> Option<i64> {
    if s.len() != 15 {
        return None;
    }
    let naive = NaiveDateTime::parse_from_str(s, "%Y%m%d-%H%M%S").ok()?;
    Local
        .from_local_datetime(&naive)
        .single()
        .or_else(|| Local.from_local_datetime(&naive).earliest())
        .map(|dt| dt.timestamp())
}

fn format_upgrade_version_tag(from: &str, to: &str) -> String {
    if from == "legacy" {
        format!("旧版本 → v{}", to)
    } else {
        format!("v{} → v{}", from, to)
    }
}

fn resolve_unique_backup_path(backups_dir: &Path, base_stem: &str) -> (String, PathBuf) {
    let candidate = format!("{}.db", base_stem);
    let path = backups_dir.join(&candidate);
    if !path.exists() {
        return (candidate, path);
    }
    for idx in 1..1000 {
        let name = format!("{}-{}.db", base_stem, idx);
        let p = backups_dir.join(&name);
        if !p.exists() {
            return (name, p);
        }
    }
    let name = format!("{}-{}.db", base_stem, Utc::now().timestamp_millis());
    let p = backups_dir.join(&name);
    (name, p)
}

struct PendingBackupFile {
    file_name: String,
    final_path: PathBuf,
    tmp_path: PathBuf,
    tmp_wal: PathBuf,
    tmp_shm: PathBuf,
    kind: BackupKind,
    now_ts: i64,
    version_tag: Option<String>,
}

fn copy_backup_to_tmp(
    src: &Connection,
    data_dir: &Path,
    kind: BackupKind,
    version_pair: Option<(&str, &str)>,
    now_ts: i64,
) -> Result<PendingBackupFile, String> {
    let backups_dir = data_dir.join(BACKUPS_DIR_NAME);
    fs::create_dir_all(&backups_dir)
        .map_err(|e| format!("无法创建备份目录 {:?}: {}", backups_dir, e))?;

    let ts_str = format_compact_local_ts(now_ts);
    let (base_stem, version_tag) = match kind {
        BackupKind::Scheduled => (format!("timetrace-auto-{}", ts_str), None),
        BackupKind::Manual => (format!("timetrace-manual-{}", ts_str), None),
        BackupKind::PreRestore => (format!("timetrace-pre-restore-{}", ts_str), None),
        BackupKind::PreUpgrade => {
            let (from_raw, to_raw) = version_pair.unwrap_or(("legacy", env!("CARGO_PKG_VERSION")));
            let from_clean = sanitize_version_token(from_raw);
            let to_clean = sanitize_version_token(to_raw);
            (
                format!("timetrace-pre-upgrade-v{}-to-v{}-{}", from_clean, to_clean, ts_str),
                Some(format_upgrade_version_tag(&from_clean, &to_clean)),
            )
        }
    };

    let (file_name, final_path) = resolve_unique_backup_path(&backups_dir, &base_stem);
    let tmp_path = backups_dir.join(format!("{}.tmp", file_name));
    let tmp_wal = backups_dir.join(format!("{}.tmp-wal", file_name));
    let tmp_shm = backups_dir.join(format!("{}.tmp-shm", file_name));

    let _ = fs::remove_file(&tmp_path);
    let _ = fs::remove_file(&tmp_wal);
    let _ = fs::remove_file(&tmp_shm);

    let copy_res = (|| -> Result<(), String> {
        let mut dst = Connection::open(&tmp_path)
            .map_err(|e| format!("无法打开临时备份文件 {:?}: {}", tmp_path, e))?;
        let backup = Backup::new(src, &mut dst)
            .map_err(|e| format!("初始化 SQLite 备份失败: {}", e))?;
        backup
            .run_to_completion(100, Duration::from_millis(10), None)
            .map_err(|e| format!("写入 SQLite 备份失败: {}", e))?;
        Ok(())
    })();

    if let Err(err) = copy_res {
        let _ = fs::remove_file(&tmp_path);
        let _ = fs::remove_file(&tmp_wal);
        let _ = fs::remove_file(&tmp_shm);
        return Err(err);
    }

    Ok(PendingBackupFile {
        file_name,
        final_path,
        tmp_path,
        tmp_wal,
        tmp_shm,
        kind,
        now_ts,
        version_tag,
    })
}

fn verify_and_finalize_backup(pending: PendingBackupFile) -> Result<BackupFileInfo, String> {
    let check_res = (|| -> Result<(), String> {
        let dst = Connection::open(&pending.tmp_path)
            .map_err(|e| format!("无法打开临时备份文件 {:?}: {}", pending.tmp_path, e))?;
        let check: String = dst
            .query_row("PRAGMA integrity_check;", [], |row| row.get(0))
            .map_err(|e| format!("备份完整性校验失败: {}", e))?;
        if check != "ok" {
            return Err(format!("备份文件完整性校验失败: {}", check));
        }
        Ok(())
    })();

    let _ = fs::remove_file(&pending.tmp_wal);
    let _ = fs::remove_file(&pending.tmp_shm);

    if let Err(err) = check_res {
        let _ = fs::remove_file(&pending.tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&pending.tmp_path, &pending.final_path) {
        let _ = fs::remove_file(&pending.tmp_path);
        return Err(format!("保存备份文件失败: {}", err));
    }

    let size_bytes = fs::metadata(&pending.final_path).map(|m| m.len()).unwrap_or(0);
    Ok(BackupFileInfo {
        file_name: pending.file_name,
        file_path: pending.final_path.to_string_lossy().to_string(),
        kind: pending.kind,
        created_ts: pending.now_ts,
        size_bytes,
        version_tag: pending.version_tag,
    })
}

fn create_backup_from_conn(
    src: &Connection,
    data_dir: &Path,
    kind: BackupKind,
    version_pair: Option<(&str, &str)>,
    now_ts: i64,
) -> Result<BackupFileInfo, String> {
    let pending = copy_backup_to_tmp(src, data_dir, kind, version_pair, now_ts)?;
    verify_and_finalize_backup(pending)
}

fn maybe_backup_before_schema_init(conn: &Connection, data_dir: &Path, current_version: &str) {
    let has_settings: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'settings'",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);
    if has_settings == 0 {
        return;
    }

    let enabled = get_setting_conn(conn, "pre_upgrade_backup_enabled")
        .ok()
        .flatten()
        .map(|v| v != "false")
        .unwrap_or(true);
    if !enabled {
        return;
    }

    let last_version = get_setting_conn(conn, "last_app_version").ok().flatten();
    if last_version.as_deref() == Some(current_version) {
        return;
    }

    let from_ver = last_version.as_deref().unwrap_or("legacy");
    match create_backup_from_conn(
        conn,
        data_dir,
        BackupKind::PreUpgrade,
        Some((from_ver, current_version)),
        Utc::now().timestamp(),
    ) {
        Ok(_) => {
            prune_backups_by_kind_count(
                &data_dir.join(BACKUPS_DIR_NAME),
                BackupKind::PreUpgrade,
                PRE_UPGRADE_MAX_KEEP,
            );
        }
        Err(err) => {
            log::warn!("Pre-upgrade backup failed: {}", err);
        }
    }
}

fn strip_collision_suffix(stem: &str) -> &str {
    if stem.len() >= 15 && parse_compact_local_ts(&stem[stem.len() - 15..]).is_some() {
        return stem;
    }
    if let Some((prefix, suffix)) = stem.rsplit_once('-') {
        if !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()) {
            return prefix;
        }
    }
    stem
}

fn parse_backup_filename(
    file_name: &str,
    file_path: &Path,
    fallback_ts: i64,
    size_bytes: u64,
) -> BackupFileInfo {
    let stem = file_name
        .strip_suffix(".db")
        .or_else(|| file_name.strip_suffix(".DB"))
        .unwrap_or(file_name);

    let (kind, created_ts, version_tag) = if let Some(rest) = stem.strip_prefix("timetrace-auto-") {
        let base = strip_collision_suffix(rest);
        let ts = parse_compact_local_ts(base).unwrap_or(fallback_ts);
        (BackupKind::Scheduled, ts, None)
    } else if let Some(rest) = stem.strip_prefix("timetrace-manual-") {
        let base = strip_collision_suffix(rest);
        let ts = parse_compact_local_ts(base).unwrap_or(fallback_ts);
        (BackupKind::Manual, ts, None)
    } else if let Some(rest) = stem.strip_prefix("timetrace-pre-restore-") {
        let base = strip_collision_suffix(rest);
        let ts = parse_compact_local_ts(base).unwrap_or(fallback_ts);
        (BackupKind::PreRestore, ts, None)
    } else if let Some(rest) = stem.strip_prefix("timetrace-pre-upgrade-") {
        let base = strip_collision_suffix(rest);
        if base.len() >= 16 && base.as_bytes()[base.len() - 16] == b'-' {
            let ts_part = &base[base.len() - 15..];
            let ver_part = &base[..base.len() - 16];
            let ts = parse_compact_local_ts(ts_part).unwrap_or(fallback_ts);
            let tag = ver_part.strip_prefix('v').and_then(|s| {
                s.split_once("-to-v").map(|(from, to)| {
                    format_upgrade_version_tag(from, to)
                })
            });
            (BackupKind::PreUpgrade, ts, tag)
        } else {
            (BackupKind::PreUpgrade, fallback_ts, None)
        }
    } else {
        (BackupKind::Manual, fallback_ts, None)
    };

    BackupFileInfo {
        file_name: file_name.to_string(),
        file_path: file_path.to_string_lossy().to_string(),
        kind,
        created_ts,
        size_bytes,
        version_tag,
    }
}

fn list_backups_in_dir(backups_dir: &Path) -> Result<Vec<BackupFileInfo>, String> {
    if !backups_dir.is_dir() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(backups_dir)
        .map_err(|e| format!("无法读取备份目录 {:?}: {}", backups_dir, e))?;
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name_os) = path.file_name() else {
            continue;
        };
        let file_name = name_os.to_string_lossy().to_string();
        let lower = file_name.to_lowercase();
        if !lower.ends_with(".db") || lower.ends_with(".tmp") {
            continue;
        }
        let meta = match fs::metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        let fallback_ts = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        items.push(parse_backup_filename(
            &file_name,
            &path,
            fallback_ts,
            meta.len(),
        ));
    }
    items.sort_by(|a, b| {
        b.created_ts
            .cmp(&a.created_ts)
            .then_with(|| b.file_name.cmp(&a.file_name))
    });
    Ok(items)
}

fn prune_scheduled_backups(backups_dir: &Path, now_ts: i64, retention_days: u32) {
    let Ok(items) = list_backups_in_dir(backups_dir) else {
        return;
    };
    let max_age_secs = (retention_days as i64) * 86_400;
    let scheduled: Vec<BackupFileInfo> = items
        .into_iter()
        .filter(|b| b.kind == BackupKind::Scheduled)
        .collect();
    // Always keep index 0 (newest scheduled backup)
    for item in scheduled.into_iter().skip(1) {
        if now_ts - item.created_ts > max_age_secs {
            let _ = fs::remove_file(&item.file_path);
        }
    }
}

fn prune_backups_by_kind_count(backups_dir: &Path, kind: BackupKind, max_keep: usize) {
    let Ok(items) = list_backups_in_dir(backups_dir) else {
        return;
    };
    let matching: Vec<BackupFileInfo> = items.into_iter().filter(|b| b.kind == kind).collect();
    for item in matching.into_iter().skip(max_keep) {
        let _ = fs::remove_file(&item.file_path);
    }
}

fn validate_backup_file_name(file_name: &str) -> Result<(), String> {
    if file_name.is_empty() {
        return Err("备份文件名不能为空".to_string());
    }
    let lower = file_name.to_lowercase();
    if !lower.ends_with(".db") {
        return Err("仅支持 .db 格式的备份文件".to_string());
    }
    if file_name.contains(['/', '\\', ':']) {
        return Err("非法的备份文件名".to_string());
    }
    let mut components = Path::new(file_name).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err("非法的备份文件名".to_string()),
    }
}

fn format_local_ts(ts: i64) -> String {
    match Local.timestamp_opt(ts, 0).single() {
        Some(dt) => dt.format("%Y-%m-%d %H:%M:%S").to_string(),
        None => ts.to_string(),
    }
}

fn normalize_path_cmp(p: &Path) -> String {
    p.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_lowercase()
}

fn copy_dir_recursive_if_exists(src: &Path, dst: &Path, overwrite: bool) -> Result<(), String> {
    if !src.exists() {
        return Ok(());
    }
    if !src.is_dir() {
        return Err(format!("源路径不是目录: {:?}", src));
    }
    fs::create_dir_all(dst).map_err(|e| format!("创建目标目录 {:?} 失败: {}", dst, e))?;
    let entries = fs::read_dir(src).map_err(|e| format!("读取目录 {:?} 失败: {}", src, e))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("遍历目录 {:?} 失败: {}", src, e))?;
        let file_type = entry
            .file_type()
            .map_err(|e| format!("读取文件类型 {:?} 失败: {}", entry.path(), e))?;
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive_if_exists(&path, &target, overwrite)?;
        } else if file_type.is_file() && (overwrite || !target.exists()) {
            fs::copy(&path, &target)
                .map_err(|e| format!("复制文件 {:?} -> {:?} 失败: {}", path, target, e))?;
        }
    }
    Ok(())
}

fn query_eligible_single_play_ids(conn: &Connection, cutoff_ts: i64) -> Result<Vec<i64>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT m.id
             FROM media_plays m
             JOIN (
                 SELECT LOWER(TRIM(title)) AS t,
                        LOWER(TRIM(artist)) AS ar,
                        LOWER(TRIM(album)) AS al
                 FROM media_plays
                 GROUP BY LOWER(TRIM(title)), LOWER(TRIM(artist)), LOWER(TRIM(album))
                 HAVING COUNT(*) = 1 AND MAX(end_ts) < ?1
             ) g
               ON LOWER(TRIM(m.title)) = g.t
              AND LOWER(TRIM(m.artist)) = g.ar
              AND LOWER(TRIM(m.album)) = g.al",
        )
        .map_err(|e| format!("Prepare eligible single-play query failed: {}", e))?;
    let rows = stmt
        .query_map(params![cutoff_ts], |row| row.get::<_, i64>(0))
        .map_err(|e| format!("Query eligible single-play ids failed: {}", e))?;
    let mut ids = Vec::new();
    for r in rows {
        ids.push(r.map_err(|e| format!("Read eligible id failed: {}", e))?);
    }
    Ok(ids)
}

