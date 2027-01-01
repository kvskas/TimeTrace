use crate::db::UNCATEGORIZED_NAME;
use crate::models::{PatinaImportPreview, PatinaImportResult};
use chrono::{DateTime, Local, NaiveDateTime, TimeZone, Utc};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const DEFAULT_IMPORT_CATEGORY_COLOR: &str = "#6366F1";

#[derive(Debug, Clone)]
struct ParsedSegment {
    app_key: String,
    start_ts: i64,
    end_ts: i64,
}

#[derive(Debug, Default)]
struct ParsedAppMeta {
    exe_name: String,
    name_counts: HashMap<String, usize>,
    category_counts: HashMap<String, (usize, String)>,
    min_ts: i64,
    max_ts: i64,
}

struct ParsedPatinaData {
    total_rows: usize,
    skipped_short_or_invalid: usize,
    anonymous_rows: usize,
    segments: Vec<ParsedSegment>,
    apps: HashMap<String, ParsedAppMeta>,
}

pub fn preview_patina_import(
    conn: &Connection,
    uncategorized_id: i64,
    source_path: &Path,
    import_categories: bool,
    skip_overlapping: bool,
) -> Result<PatinaImportPreview, String> {
    let parsed = read_patina_sqlite(source_path)?;
    let existing_intervals = load_merged_existing_intervals(conn)?;
    let existing_exact = load_existing_exact_segments(conn)?;
    let existing_apps = load_existing_app_keys(conn)?;
    let existing_categories = load_existing_categories_lower(conn)?;

    let mut overlapping_or_duplicate = 0usize;
    let mut importable_segments = 0usize;
    let mut total_duration_seconds = 0i64;
    let mut min_ts: Option<i64> = None;
    let mut max_ts: Option<i64> = None;

    for seg in &parsed.segments {
        let is_overlap = if skip_overlapping {
            overlaps_any(&existing_intervals, seg.start_ts, seg.end_ts)
        } else {
            existing_apps
                .get(&seg.app_key)
                .map(|&app_id| existing_exact.contains(&(app_id, seg.start_ts, seg.end_ts)))
                .unwrap_or(false)
        };

        if is_overlap {
            overlapping_or_duplicate += 1;
            continue;
        }

        importable_segments += 1;
        total_duration_seconds += seg.end_ts - seg.start_ts;
        min_ts = Some(min_ts.map_or(seg.start_ts, |v| v.min(seg.start_ts)));
        max_ts = Some(max_ts.map_or(seg.end_ts, |v| v.max(seg.end_ts)));
    }

    let unique_apps = parsed.apps.len();
    let new_apps = parsed
        .apps
        .keys()
        .filter(|k| !existing_apps.contains_key(*k))
        .count();

    let mut new_categories: Vec<String> = Vec::new();
    if import_categories {
        let mut seen_new_cat_lower: HashSet<String> = HashSet::new();
        for meta in parsed.apps.values() {
            if let Some((cat_name, _)) = pick_primary_category(meta) {
                let lower = cat_name.to_lowercase();
                if !existing_categories.contains_key(&lower)
                    && seen_new_cat_lower.insert(lower)
                {
                    new_categories.push(cat_name);
                }
            }
        }
        new_categories.sort();
    }

    let _ = uncategorized_id;

    Ok(PatinaImportPreview {
        source_path: source_path.to_string_lossy().to_string(),
        total_rows: parsed.total_rows,
        valid_segments: parsed.segments.len(),
        skipped_short_or_invalid: parsed.skipped_short_or_invalid,
        overlapping_or_duplicate,
        importable_segments,
        anonymous_rows: parsed.anonymous_rows,
        unique_apps,
        new_apps,
        new_categories,
        total_duration_seconds,
        min_ts,
        max_ts,
    })
}

pub fn execute_patina_import(
    conn: &Connection,
    uncategorized_id: i64,
    source_path: &Path,
    import_categories: bool,
    skip_overlapping: bool,
) -> Result<PatinaImportResult, String> {
    let parsed = read_patina_sqlite(source_path)?;
    let existing_intervals = load_merged_existing_intervals(conn)?;
    let existing_exact = load_existing_exact_segments(conn)?;
    let existing_apps = load_existing_app_keys(conn)?;

    let mut segments_to_insert: Vec<&ParsedSegment> = Vec::new();
    let mut skipped_overlapping_or_duplicate = 0usize;

    for seg in &parsed.segments {
        let is_overlap = if skip_overlapping {
            overlaps_any(&existing_intervals, seg.start_ts, seg.end_ts)
        } else {
            existing_apps
                .get(&seg.app_key)
                .map(|&app_id| existing_exact.contains(&(app_id, seg.start_ts, seg.end_ts)))
                .unwrap_or(false)
        };

        if is_overlap {
            skipped_overlapping_or_duplicate += 1;
        } else {
            segments_to_insert.push(seg);
        }
    }

    if segments_to_insert.is_empty() {
        return Ok(PatinaImportResult {
            imported_segments: 0,
            skipped_short_or_invalid: parsed.skipped_short_or_invalid,
            skipped_overlapping_or_duplicate,
            created_apps: 0,
            created_categories: 0,
            imported_duration_seconds: 0,
        });
    }

    let mut used_app_keys: HashSet<&str> = HashSet::new();
    for seg in &segments_to_insert {
        used_app_keys.insert(seg.app_key.as_str());
    }

    let now = Utc::now().timestamp();
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| format!("开启导入事务失败: {}", e))?;

    let mut category_map = load_existing_categories_lower(&tx)?;
    let mut next_sort_order: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(sort_order), 0) FROM categories WHERE platform = 'windows' AND is_system = 0",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);
    let mut created_categories = 0usize;

    // 1. Ensure categories exist if import_categories is enabled
    if import_categories {
        let mut needed_cats: Vec<(String, String)> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for key in &used_app_keys {
            if let Some(meta) = parsed.apps.get(*key) {
                if let Some((cat_name, cat_color)) = pick_primary_category(meta) {
                    let lower = cat_name.to_lowercase();
                    if !category_map.contains_key(&lower) && seen.insert(lower) {
                        needed_cats.push((cat_name, cat_color));
                    }
                }
            }
        }
        needed_cats.sort_by(|a, b| a.0.cmp(&b.0));

        for (cat_name, cat_color) in needed_cats {
            next_sort_order += 1;
            tx.execute(
                "INSERT INTO categories (name, color, is_system, sort_order, created_at, platform)
                 VALUES (?1, ?2, 0, ?3, ?4, 'windows')",
                params![cat_name, cat_color, next_sort_order, now],
            )
            .map_err(|e| format!("创建分类 {} 失败: {}", cat_name, e))?;
            let id = tx.last_insert_rowid();
            category_map.insert(cat_name.to_lowercase(), id);
            created_categories += 1;
        }
    }

    // 2. Ensure apps exist and optionally assign Patina category for new or uncategorized apps
    let mut app_id_map: HashMap<String, i64> = HashMap::new();
    let mut created_apps = 0usize;

    for key in &used_app_keys {
        let meta = match parsed.apps.get(*key) {
            Some(m) => m,
            None => continue,
        };
        let display_name = pick_display_name(meta);
        let desired_cat_id = if import_categories {
            pick_primary_category(meta)
                .and_then(|(cat_name, _)| category_map.get(&cat_name.to_lowercase()).copied())
                .unwrap_or(uncategorized_id)
        } else {
            uncategorized_id
        };

        let existing: Option<(i64, i64, i64, i64)> = tx
            .query_row(
                "SELECT id, category_id, first_seen_at, last_seen_at FROM apps WHERE app_key = ?1",
                params![key],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(|e| format!("查询应用 {} 失败: {}", key, e))?;

        if let Some((app_id, cur_cat_id, first_seen, last_seen)) = existing {
            let new_first = first_seen.min(meta.min_ts);
            let new_last = last_seen.max(meta.max_ts);
            let new_cat = if import_categories
                && cur_cat_id == uncategorized_id
                && desired_cat_id != uncategorized_id
            {
                desired_cat_id
            } else {
                cur_cat_id
            };
            tx.execute(
                "UPDATE apps SET category_id = ?1, first_seen_at = ?2, last_seen_at = ?3 WHERE id = ?4",
                params![new_cat, new_first, new_last, app_id],
            )
            .map_err(|e| format!("更新应用 {} 失败: {}", key, e))?;
            app_id_map.insert((*key).to_string(), app_id);
        } else {
            tx.execute(
                "INSERT INTO apps (app_key, exe_name, display_name, exe_path, icon_base64, category_id, is_ignored, first_seen_at, last_seen_at)
                 VALUES (?1, ?2, ?3, NULL, NULL, ?4, 0, ?5, ?6)",
                params![key, meta.exe_name, display_name, desired_cat_id, meta.min_ts, meta.max_ts],
            )
            .map_err(|e| format!("创建应用 {} 失败: {}", key, e))?;
            let app_id = tx.last_insert_rowid();
            app_id_map.insert((*key).to_string(), app_id);
            created_apps += 1;
        }
    }

    // 3. Batch insert usage_segments
    let mut imported_segments = 0usize;
    let mut imported_duration_seconds = 0i64;
    {
        let mut stmt = tx
            .prepare("INSERT INTO usage_segments (app_id, start_ts, end_ts) VALUES (?1, ?2, ?3)")
            .map_err(|e| format!("准备插入语句失败: {}", e))?;

        for seg in &segments_to_insert {
            if let Some(&app_id) = app_id_map.get(&seg.app_key) {
                stmt.execute(params![app_id, seg.start_ts, seg.end_ts])
                    .map_err(|e| format!("写入使用片段失败: {}", e))?;
                imported_segments += 1;
                imported_duration_seconds += seg.end_ts - seg.start_ts;
            }
        }
    }

    tx.commit()
        .map_err(|e| format!("提交导入事务失败: {}", e))?;

    Ok(PatinaImportResult {
        imported_segments,
        skipped_short_or_invalid: parsed.skipped_short_or_invalid,
        skipped_overlapping_or_duplicate,
        created_apps,
        created_categories,
        imported_duration_seconds,
    })
}

fn read_patina_sqlite(source_path: &Path) -> Result<ParsedPatinaData, String> {
    if !source_path.exists() {
        return Err(format!("找不到文件: {}", source_path.display()));
    }

    let src_conn = Connection::open_with_flags(
        source_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("无法打开 Patina SQLite 文件: {}", e))?;

    let has_sessions: bool = src_conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'sessions'",
            [],
            |_| Ok(true),
        )
        .optional()
        .map_err(|e| format!("读取 Patina 数据库结构失败: {}", e))?
        .unwrap_or(false);

    if !has_sessions {
        return Err("所选文件不是有效的 Patina 导出数据库（缺少 sessions 表）".to_string());
    }

    let anonymous_rows: usize = src_conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'anonymous_activity'",
            [],
            |_| Ok(true),
        )
        .optional()
        .unwrap_or(None)
        .and_then(|_| {
            src_conn
                .query_row("SELECT COUNT(*) FROM anonymous_activity", [], |row| {
                    row.get::<_, i64>(0)
                })
                .ok()
        })
        .unwrap_or(0)
        .max(0) as usize;

    // Inspect available columns in sessions table for forward compatibility
    let mut col_names: HashSet<String> = HashSet::new();
    {
        let mut col_stmt = src_conn
            .prepare("PRAGMA table_info(sessions)")
            .map_err(|e| format!("读取 sessions 表字段失败: {}", e))?;
        let mut rows = col_stmt
            .query([])
            .map_err(|e| format!("查询 sessions 表字段失败: {}", e))?;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let name: String = row.get(1).map_err(|e| e.to_string())?;
            col_names.insert(name.to_lowercase());
        }
    }

    for required in ["start_time", "exe_name"] {
        if !col_names.contains(required) {
            return Err(format!(
                "Patina sessions 表缺少必要字段: {}",
                required
            ));
        }
    }

    let sel_end = if col_names.contains("end_time") { "end_time" } else { "NULL" };
    let sel_dur = if col_names.contains("duration_ms") { "duration_ms" } else { "NULL" };
    let sel_app = if col_names.contains("app_name") { "app_name" } else { "NULL" };
    let sel_cat = if col_names.contains("category") { "category" } else { "NULL" };
    let sel_cat_id = if col_names.contains("category_id") { "category_id" } else { "NULL" };
    let sel_cat_color = if col_names.contains("category_color") { "category_color" } else { "NULL" };

    let sql = format!(
        "SELECT start_time, {}, {}, {}, exe_name, {}, {}, {} FROM sessions",
        sel_end, sel_dur, sel_app, sel_cat, sel_cat_id, sel_cat_color
    );

    let mut stmt = src_conn
        .prepare(&sql)
        .map_err(|e| format!("准备读取 sessions 查询失败: {}", e))?;
    let mut rows = stmt
        .query([])
        .map_err(|e| format!("读取 sessions 数据失败: {}", e))?;

    let mut total_rows = 0usize;
    let mut skipped_short_or_invalid = 0usize;
    let mut raw_segments: Vec<ParsedSegment> = Vec::new();
    let mut apps: HashMap<String, ParsedAppMeta> = HashMap::new();

    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        total_rows += 1;

        let start_str: Option<String> = row.get(0).unwrap_or(None);
        let end_str: Option<String> = row.get(1).unwrap_or(None);
        let duration_ms: Option<i64> = row.get(2).unwrap_or(None);
        let app_name_raw: Option<String> = row.get(3).unwrap_or(None);
        let exe_name_raw: Option<String> = row.get(4).unwrap_or(None);
        let category_raw: Option<String> = row.get(5).unwrap_or(None);
        let category_id_raw: Option<String> = row.get(6).unwrap_or(None);
        let category_color_raw: Option<String> = row.get(7).unwrap_or(None);

        let exe_clean = normalize_exe_name(exe_name_raw.as_deref().unwrap_or(""));
        if exe_clean.is_empty() {
            skipped_short_or_invalid += 1;
            continue;
        }

        let start_ts = match start_str.as_deref().and_then(parse_patina_timestamp) {
            Some(ts) => ts,
            None => {
                skipped_short_or_invalid += 1;
                continue;
            }
        };

        let mut end_ts = end_str.as_deref().and_then(parse_patina_timestamp);
        if end_ts.is_none() {
            if let Some(ms) = duration_ms {
                if ms >= 1000 {
                    end_ts = Some(start_ts + ms / 1000);
                }
            }
        }
        let end_ts = match end_ts {
            Some(ts) if ts > start_ts => ts,
            _ => {
                skipped_short_or_invalid += 1;
                continue;
            }
        };

        let app_key = exe_clean.to_lowercase();
        raw_segments.push(ParsedSegment {
            app_key: app_key.clone(),
            start_ts,
            end_ts,
        });

        let meta = apps.entry(app_key).or_insert_with(|| ParsedAppMeta {
            exe_name: exe_clean.clone(),
            name_counts: HashMap::new(),
            category_counts: HashMap::new(),
            min_ts: start_ts,
            max_ts: end_ts,
        });
        meta.min_ts = meta.min_ts.min(start_ts);
        meta.max_ts = meta.max_ts.max(end_ts);

        if let Some(clean_name) = sanitize_app_name(app_name_raw.as_deref().unwrap_or("")) {
            *meta.name_counts.entry(clean_name).or_insert(0) += 1;
        }

        if let Some(cat_name) = normalize_category_name(
            category_raw.as_deref().unwrap_or(""),
            category_id_raw.as_deref().unwrap_or(""),
        ) {
            let color = normalize_hex_color(category_color_raw.as_deref().unwrap_or(""));
            let entry = meta
                .category_counts
                .entry(cat_name)
                .or_insert_with(|| (0, color));
            entry.0 += 1;
        }
    }

    // Sort and deduplicate identical segments inside source export
    raw_segments.sort_by(|a, b| {
        a.start_ts
            .cmp(&b.start_ts)
            .then_with(|| a.end_ts.cmp(&b.end_ts))
            .then_with(|| a.app_key.cmp(&b.app_key))
    });
    raw_segments.dedup_by(|a, b| {
        a.start_ts == b.start_ts && a.end_ts == b.end_ts && a.app_key == b.app_key
    });

    Ok(ParsedPatinaData {
        total_rows,
        skipped_short_or_invalid,
        anonymous_rows,
        segments: raw_segments,
        apps,
    })
}

fn load_merged_existing_intervals(conn: &Connection) -> Result<Vec<(i64, i64)>, String> {
    let mut stmt = conn
        .prepare("SELECT start_ts, end_ts FROM usage_segments ORDER BY start_ts ASC, end_ts ASC")
        .map_err(|e| format!("读取现有时间片段失败: {}", e))?;
    let mut rows = stmt
        .query([])
        .map_err(|e| format!("查询现有时间片段失败: {}", e))?;

    let mut merged: Vec<(i64, i64)> = Vec::new();
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let s: i64 = row.get(0).map_err(|e| e.to_string())?;
        let e: i64 = row.get(1).map_err(|e| e.to_string())?;
        if e <= s {
            continue;
        }
        if let Some(last) = merged.last_mut() {
            if s <= last.1 {
                if e > last.1 {
                    last.1 = e;
                }
                continue;
            }
        }
        merged.push((s, e));
    }
    Ok(merged)
}

fn overlaps_any(merged: &[(i64, i64)], start_ts: i64, end_ts: i64) -> bool {
    if merged.is_empty() {
        return false;
    }
    // Find first interval whose end_ts > start_ts
    let idx = merged.partition_point(|&(_, e)| e <= start_ts);
    if idx < merged.len() {
        let (s, e) = merged[idx];
        return s < end_ts && e > start_ts;
    }
    false
}

fn load_existing_exact_segments(conn: &Connection) -> Result<HashSet<(i64, i64, i64)>, String> {
    let mut stmt = conn
        .prepare("SELECT app_id, start_ts, end_ts FROM usage_segments")
        .map_err(|e| format!("读取现有片段集合失败: {}", e))?;
    let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
    let mut set = HashSet::new();
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let app_id: i64 = row.get(0).map_err(|e| e.to_string())?;
        let s: i64 = row.get(1).map_err(|e| e.to_string())?;
        let e: i64 = row.get(2).map_err(|e| e.to_string())?;
        set.insert((app_id, s, e));
    }
    Ok(set)
}

fn load_existing_app_keys(conn: &Connection) -> Result<HashMap<String, i64>, String> {
    let mut stmt = conn
        .prepare("SELECT app_key, id FROM apps")
        .map_err(|e| format!("读取现有应用失败: {}", e))?;
    let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
    let mut map = HashMap::new();
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let key: String = row.get(0).map_err(|e| e.to_string())?;
        let id: i64 = row.get(1).map_err(|e| e.to_string())?;
        map.insert(key, id);
    }
    Ok(map)
}

fn load_existing_categories_lower(conn: &Connection) -> Result<HashMap<String, i64>, String> {
    let mut stmt = conn
        .prepare("SELECT name, id FROM categories WHERE platform = 'windows'")
        .map_err(|e| format!("读取现有分类失败: {}", e))?;
    let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
    let mut map = HashMap::new();
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let name: String = row.get(0).map_err(|e| e.to_string())?;
        let id: i64 = row.get(1).map_err(|e| e.to_string())?;
        map.insert(name.trim().to_lowercase(), id);
    }
    Ok(map)
}

fn parse_patina_timestamp(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp());
    }
    for fmt in [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
    ] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(trimmed, fmt) {
            if let Some(local_dt) = Local.from_local_datetime(&ndt).earliest() {
                return Some(local_dt.timestamp());
            }
            return Some(ndt.and_utc().timestamp());
        }
    }
    None
}

fn normalize_exe_name(raw: &str) -> String {
    let before_nul = raw.split('\0').next().unwrap_or(raw);
    let cleaned: String = before_nul.chars().filter(|c| !c.is_control()).collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // Keep only basename if a path was stored
    let base = trimmed
        .rsplit(|c| c == '\\' || c == '/')
        .next()
        .unwrap_or(trimmed)
        .trim();
    base.to_string()
}

fn sanitize_app_name(raw: &str) -> Option<String> {
    // Truncate at first NUL byte (Patina occasionally contains corrupted PE version strings)
    let before_nul = raw.split('\0').next().unwrap_or(raw);
    let cleaned: String = before_nul
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn pick_display_name(meta: &ParsedAppMeta) -> String {
    let best = meta
        .name_counts
        .iter()
        .max_by(|(name_a, cnt_a), (name_b, cnt_b)| {
            cnt_a
                .cmp(cnt_b)
                .then_with(|| name_a.len().cmp(&name_b.len()))
        })
        .map(|(name, _)| name.clone());

    if let Some(name) = best {
        if !name.is_empty() {
            return name;
        }
    }
    Path::new(&meta.exe_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&meta.exe_name)
        .to_string()
}

fn normalize_category_name(raw_name: &str, raw_id: &str) -> Option<String> {
    if raw_id.trim().eq_ignore_ascii_case("other") {
        return None;
    }
    let cleaned = raw_name.trim();
    if cleaned.is_empty() || cleaned == UNCATEGORIZED_NAME {
        return None;
    }
    Some(cleaned.to_string())
}

fn normalize_hex_color(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() == 7
        && trimmed.starts_with('#')
        && trimmed[1..].chars().all(|c| c.is_ascii_hexdigit())
    {
        trimmed.to_uppercase()
    } else {
        DEFAULT_IMPORT_CATEGORY_COLOR.to_string()
    }
}

fn pick_primary_category(meta: &ParsedAppMeta) -> Option<(String, String)> {
    meta.category_counts
        .iter()
        .max_by(|(name_a, (cnt_a, _)), (name_b, (cnt_b, _))| {
            cnt_a.cmp(cnt_b).then_with(|| name_b.cmp(name_a))
        })
        .map(|(name, (_, color))| (name.clone(), color.clone()))
}
