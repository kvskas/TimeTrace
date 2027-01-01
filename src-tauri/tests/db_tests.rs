use chrono::Utc;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use timetrace_lib::db::{Database, DB_FILENAME, UNCATEGORIZED_NAME};
use timetrace_lib::models::ConflictMode;

fn temp_db_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("timetrace_test_{}_{}", name, nanos))
}

#[test]
fn test_midnight_clipping_and_category_retroactive() {
    let dir = temp_db_dir("clip");
    let db = Database::open(dir.clone()).unwrap();

    let (app_id, ignored) = db
        .upsert_app("code.exe", "code.exe", "VS Code", None, None, 1000)
        .unwrap();
    assert!(!ignored);

    db.insert_segment(app_id, 85800, 87000).unwrap();

    let day1 = db.get_home_stats(0, 86400).unwrap();
    assert_eq!(day1.total_seconds, 600);
    assert_eq!(day1.by_category.len(), 1);
    assert_eq!(day1.by_category[0].name, UNCATEGORIZED_NAME);

    let day2 = db.get_home_stats(86400, 172800).unwrap();
    assert_eq!(day2.total_seconds, 600);

    let cats = db.list_categories().unwrap();
    let dev_cat = cats.iter().find(|c| c.name == "工作/开发").unwrap();
    db.assign_app_category(&[app_id], dev_cat.id).unwrap();

    let day1_after = db.get_home_stats(0, 86400).unwrap();
    assert_eq!(day1_after.by_category[0].name, "工作/开发");
    assert!((day1_after.by_category[0].percentage - 100.0).abs() < 1e-6);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_delete_range_split_and_trim() {
    let dir = temp_db_dir("delete");
    let db = Database::open(dir.clone()).unwrap();

    let (app_id, _) = db
        .upsert_app("chrome.exe", "chrome.exe", "Chrome", None, None, 100)
        .unwrap();

    db.insert_segment(app_id, 1000, 4600).unwrap();

    let preview = db.preview_delete_range(2200, 3400, None).unwrap();
    assert_eq!(preview.split_segments, 1);
    assert_eq!(preview.total_removed_seconds, 1200);

    let res = db.execute_delete_range(2200, 3400, None).unwrap();
    assert_eq!(res.split_segments, 1);
    assert_eq!(res.total_removed_seconds, 1200);

    let segs = db.get_timeline_segments(0, 10000).unwrap();
    assert_eq!(segs.len(), 2);
    assert_eq!((segs[0].start_ts, segs[0].end_ts), (1000, 2200));
    assert_eq!((segs[1].start_ts, segs[1].end_ts), (3400, 4600));

    db.execute_delete_range(3000, 4000, Some(&[app_id])).unwrap();
    let segs2 = db.get_timeline_segments(0, 10000).unwrap();
    assert_eq!(segs2.len(), 2);
    assert_eq!((segs2[1].start_ts, segs2[1].end_ts), (4000, 4600));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_patina_import_sanitization_and_idempotency() {
    let dir = temp_db_dir("patina");
    let db = Database::open(dir.clone()).unwrap();

    let (code_id, _) = db
        .upsert_app("code.exe", "Code.exe", "VS Code", None, None, 1_700_000_000)
        .unwrap();
    let cats = db.list_categories().unwrap();
    let dev_cat = cats.iter().find(|c| c.name == "工作/开发").unwrap();
    db.assign_app_category(&[code_id], dev_cat.id).unwrap();

    let patina_path = dir.join("patina_sample.sqlite");
    {
        let conn = rusqlite::Connection::open(&patina_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE sessions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                record_type TEXT NOT NULL,
                category TEXT NOT NULL,
                start_time TEXT NOT NULL,
                end_time TEXT,
                duration_ms INTEGER,
                app_name TEXT NOT NULL,
                exe_name TEXT NOT NULL,
                category_id TEXT NOT NULL,
                category_color TEXT NOT NULL
            );
            CREATE TABLE anonymous_activity (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                record_type TEXT
            );
            INSERT INTO anonymous_activity (record_type) VALUES ('anonymous'), ('anonymous');",
        )
        .unwrap();

        let dirty_name = format!("bg3.exe{}${}Compa", '\0', '\x04');
        conn.execute(
            "INSERT INTO sessions (record_type, category, start_time, end_time, duration_ms, app_name, exe_name, category_id, category_color)
             VALUES ('session', '游戏', '2026-07-05 20:00:00', '2026-07-05 20:10:00', 600000, ?1, 'bg3.exe', 'custom:game', '#0DBF63')",
            rusqlite::params![dirty_name],
        )
        .unwrap();

        conn.execute(
            "INSERT INTO sessions (record_type, category, start_time, end_time, duration_ms, app_name, exe_name, category_id, category_color)
             VALUES ('session', 'vs code', '2026-07-05 20:10:00', '2026-07-05 20:20:00', 600000, 'Visual Studio Code', 'Code.exe', 'custom:vsc', '#6471E3')",
            [],
        )
        .unwrap();

        conn.execute(
            "INSERT INTO sessions (record_type, category, start_time, end_time, duration_ms, app_name, exe_name, category_id, category_color)
             VALUES ('session', '未分类', '2026-07-05 20:25:00', '2026-07-05 20:25:00', 0, 'Vivaldi', 'vivaldi.exe', 'other', '#8F98A8')",
            [],
        )
        .unwrap();
    }

    let preview = db
        .preview_patina_import(&patina_path, true, true)
        .unwrap();
    assert_eq!(preview.total_rows, 3);
    assert_eq!(preview.valid_segments, 2);
    assert_eq!(preview.skipped_short_or_invalid, 1);
    assert_eq!(preview.importable_segments, 2);
    assert_eq!(preview.anonymous_rows, 2);
    assert_eq!(preview.total_duration_seconds, 1200);
    assert_eq!(preview.unique_apps, 2);
    assert_eq!(preview.new_apps, 1);

    let res = db
        .execute_patina_import(&patina_path, true, true)
        .unwrap();
    assert_eq!(res.imported_segments, 2);
    assert_eq!(res.created_apps, 1);
    assert_eq!(res.imported_duration_seconds, 1200);

    let apps = db.list_apps(true).unwrap();
    let bg3 = apps.iter().find(|a| a.app_key == "bg3.exe").unwrap();
    assert_eq!(bg3.display_name, "bg3.exe");
    assert_eq!(bg3.category_name, "游戏");

    let code = apps.iter().find(|a| a.app_key == "code.exe").unwrap();
    assert_eq!(code.category_name, "工作/开发");

    let res2 = db
        .execute_patina_import(&patina_path, true, true)
        .unwrap();
    assert_eq!(res2.imported_segments, 0);
    assert_eq!(res2.skipped_overlapping_or_duplicate, 2);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_patina_import_real_export_if_present() {
    let Ok(env_path) = std::env::var("TIMETRACE_PATINA_TEST_DB") else {
        return;
    };
    let real_path = PathBuf::from(env_path);
    if !real_path.exists() {
        return;
    }

    let dir = temp_db_dir("patina_real");
    let db = Database::open(dir.clone()).unwrap();

    let t0 = std::time::Instant::now();
    let preview = db.preview_patina_import(&real_path, true, true).unwrap();
    let preview_ms = t0.elapsed().as_millis();
    assert!(preview.total_rows > 0);
    assert!(preview.importable_segments > 0);

    let t1 = std::time::Instant::now();
    let res = db.execute_patina_import(&real_path, true, true).unwrap();
    let import_ms = t1.elapsed().as_millis();
    assert_eq!(res.imported_segments, preview.importable_segments);
    assert_eq!(res.imported_duration_seconds, preview.total_duration_seconds);

    let res2 = db.execute_patina_import(&real_path, true, true).unwrap();
    assert_eq!(res2.imported_segments, 0);
    assert_eq!(res2.skipped_overlapping_or_duplicate, res.imported_segments);

    let stats = db
        .get_home_stats(preview.min_ts.unwrap(), preview.max_ts.unwrap() + 1)
        .unwrap();
    assert!(stats.total_seconds > 0);
    assert!(!stats.by_category.is_empty());

    println!(
        "Real Patina import OK: preview={}ms, import={}ms, segments={}, apps={}, cats={}, duration={}s",
        preview_ms,
        import_ms,
        res.imported_segments,
        res.created_apps,
        res.created_categories,
        res.imported_duration_seconds
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_reassign_segment_and_range() {
    let dir = temp_db_dir("reassign");
    let db = Database::open(dir.clone()).unwrap();

    let (obs_id, _) = db
        .upsert_app("obsidian.exe", "Obsidian.exe", "Obsidian", None, None, 100)
        .unwrap();
    let (re4_id, _) = db
        .upsert_app("re4.exe", "re4.exe", "Resident Evil 4", None, None, 100)
        .unwrap();
    let (vivaldi_id, _) = db
        .upsert_app("vivaldi.exe", "vivaldi.exe", "Vivaldi", None, None, 100)
        .unwrap();

    // Insert 4 segments:
    // seg1: [1000, 2000) obsidian
    // seg2: [2500, 6500) obsidian (will be straddled by [3000, 5000))
    // seg3: [7000, 8000) vivaldi  (right-overlap with [7500, 9000))
    // seg4: [8200, 9500) vivaldi  (left-overlap with [7500, 9000))
    let seg1_id = db.insert_segment(obs_id, 1000, 2000).unwrap();
    let _seg2_id = db.insert_segment(obs_id, 2500, 6500).unwrap();
    let _seg3_id = db.insert_segment(vivaldi_id, 7000, 8000).unwrap();
    let _seg4_id = db.insert_segment(vivaldi_id, 8200, 9500).unwrap();

    // 1. Single segment reassign
    let same = db.reassign_segment(seg1_id, obs_id).unwrap();
    assert_eq!(same.affected_segments, 0);
    assert_eq!(same.total_reassigned_seconds, 0);

    let single = db.reassign_segment(seg1_id, re4_id).unwrap();
    assert_eq!(single.affected_segments, 1);
    assert_eq!(single.total_reassigned_seconds, 1000);

    // 2. Range reassign splitting straddled seg2: [3000, 5000) -> re4
    let r1 = db.reassign_range(3000, 5000, re4_id, None).unwrap();
    assert_eq!(r1.affected_segments, 1);
    assert_eq!(r1.total_reassigned_seconds, 2000);

    // 3. Range reassign overlapping seg3 (right) and seg4 (left): [7500, 9000) -> re4
    let r2 = db.reassign_range(7500, 9000, re4_id, None).unwrap();
    assert_eq!(r2.affected_segments, 2);
    assert_eq!(r2.total_reassigned_seconds, 500 + 800);

    let segs = db.get_timeline_segments(0, 10000).unwrap();
    assert_eq!(segs.len(), 8);
    assert_eq!((segs[0].app_id, segs[0].start_ts, segs[0].end_ts), (re4_id, 1000, 2000));
    assert_eq!((segs[1].app_id, segs[1].start_ts, segs[1].end_ts), (obs_id, 2500, 3000));
    assert_eq!((segs[2].app_id, segs[2].start_ts, segs[2].end_ts), (re4_id, 3000, 5000));
    assert_eq!((segs[3].app_id, segs[3].start_ts, segs[3].end_ts), (obs_id, 5000, 6500));
    assert_eq!((segs[4].app_id, segs[4].start_ts, segs[4].end_ts), (vivaldi_id, 7000, 7500));
    assert_eq!((segs[5].app_id, segs[5].start_ts, segs[5].end_ts), (re4_id, 7500, 8000));
    assert_eq!((segs[6].app_id, segs[6].start_ts, segs[6].end_ts), (re4_id, 8200, 9000));
    assert_eq!((segs[7].app_id, segs[7].start_ts, segs[7].end_ts), (vivaldi_id, 9000, 9500));

    let stats = db.get_home_stats(0, 10000).unwrap();
    assert_eq!(stats.total_seconds, 1000 + 4000 + 1000 + 1300);
    let re4_stat = stats.by_app.iter().find(|a| a.app_id == re4_id).unwrap();
    assert_eq!(re4_stat.duration_seconds, 1000 + 2000 + 500 + 800);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_legacy_schema_migration_adds_manual_and_note_columns() {
    let dir = temp_db_dir("migrate_cols");
    fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join(DB_FILENAME);
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE categories (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL UNIQUE,
                color TEXT NOT NULL,
                is_system INTEGER NOT NULL DEFAULT 0,
                sort_order INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE apps (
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
            CREATE TABLE usage_segments (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                app_id INTEGER NOT NULL REFERENCES apps(id) ON DELETE CASCADE,
                start_ts INTEGER NOT NULL,
                end_ts INTEGER NOT NULL
            );
            CREATE TABLE settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            INSERT INTO categories (id, name, color, is_system, sort_order, created_at)
            VALUES (1, '未分类', '#94A3B8', 1, 999, 100);
            INSERT INTO apps (id, app_key, exe_name, display_name, category_id, is_ignored, first_seen_at, last_seen_at)
            VALUES (1, 'code.exe', 'code.exe', 'VS Code', 1, 0, 100, 200);
            INSERT INTO usage_segments (app_id, start_ts, end_ts) VALUES (1, 100, 200);",
        )
        .unwrap();
    }

    let db = Database::open(dir.clone()).unwrap();
    let segs = db.get_timeline_segments(0, 1000).unwrap();
    assert_eq!(segs.len(), 1);
    assert!(!segs[0].is_manual);
    assert_eq!(segs[0].note, None);
    assert_eq!(segs[0].raw_start_ts, 100);
    assert_eq!(segs[0].raw_end_ts, 200);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_custom_app_creation_and_reuse() {
    let dir = temp_db_dir("custom_app");
    let db = Database::open(dir.clone()).unwrap();
    let cats = db.list_categories().unwrap();
    let study_cat = cats.iter().find(|c| c.name == "学习").unwrap();
    let dev_cat = cats.iter().find(|c| c.name == "工作/开发").unwrap();

    // Pure custom project
    let book = db
        .create_custom_app("离线阅读", study_cat.id, None, None, None)
        .unwrap();
    assert!(book.app_key.starts_with("manual:"));
    assert_eq!(book.exe_name, "自定义项目");
    assert_eq!(book.effective_name, "离线阅读");
    assert_eq!(book.category_id, study_cat.id);

    // Duplicate custom name rejected (case-insensitive)
    let dup = db.create_custom_app("离线阅读", study_cat.id, None, None, None);
    assert!(dup.is_err());

    // Exe-backed custom app
    let figma = db
        .create_custom_app(
            "Figma Desktop",
            dev_cat.id,
            Some("C:\\Program Files\\Figma\\Figma.exe"),
            Some("Figma.exe"),
            Some("data:image/png;base64,AAA"),
        )
        .unwrap();
    assert_eq!(figma.app_key, "figma.exe");
    assert_eq!(figma.exe_name, "Figma.exe");
    assert_eq!(figma.icon_base64.as_deref(), Some("data:image/png;base64,AAA"));

    // Subsequent creation/upsert with same app_key reuses existing app id
    let (upserted_id, ignored) = db
        .upsert_app("figma.exe", "Figma.exe", "Figma", None, None, 5000)
        .unwrap();
    assert!(!ignored);
    assert_eq!(upserted_id, figma.id);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_manual_segment_fill_gaps_overwrite_edit_delete_and_csv() {
    let dir = temp_db_dir("manual_crud");
    let db = Database::open(dir.clone()).unwrap();
    let cats = db.list_categories().unwrap();
    let study_cat = cats.iter().find(|c| c.name == "学习").unwrap();

    let (code_id, _) = db
        .upsert_app("code.exe", "code.exe", "VS Code", None, None, 1000)
        .unwrap();
    let reading = db
        .create_custom_app("纸质书阅读", study_cat.id, None, None, None)
        .unwrap();

    // Existing auto segment [2000, 4000) with note
    let auto_id = db.insert_segment(code_id, 2000, 4000).unwrap();
    db.update_segment_note(auto_id, Some("写后端代码")).unwrap();

    // Future end timestamp must be rejected
    let now = Utc::now().timestamp();
    let future_res = db.add_manual_segment(
        reading.id,
        now + 100,
        now + 500,
        None,
        ConflictMode::FillGaps,
    );
    assert!(future_res.is_err());

    // Preview [1000, 5000) overlapping [2000, 4000)
    let preview = db.preview_manual_segment(1000, 5000, None).unwrap();
    assert_eq!(preview.requested_seconds, 4000);
    assert_eq!(preview.overlapping_segments, 1);
    assert_eq!(preview.overlapping_seconds, 2000);
    assert_eq!(preview.gap_count, 2);
    assert_eq!(preview.fillable_seconds, 2000);
    assert_eq!(preview.deleted_segments, 1);

    // FillGaps on [1000, 5000) -> inserts [1000, 2000) and [4000, 5000)
    let add_fill = db
        .add_manual_segment(
            reading.id,
            1000,
            5000,
            Some("早晚阅读"),
            ConflictMode::FillGaps,
        )
        .unwrap();
    assert_eq!(add_fill.inserted_segments, 2);
    assert_eq!(add_fill.inserted_seconds, 2000);

    // Completely covered range [2000, 4000) under FillGaps must error
    let full_err = db.add_manual_segment(
        reading.id,
        2000,
        4000,
        None,
        ConflictMode::FillGaps,
    );
    assert!(full_err.is_err());

    // Overwrite on [2500, 3500) -> splits auto_id into [2000, 2500) and [3500, 4000) preserving note
    let add_over = db
        .add_manual_segment(
            reading.id,
            2500,
            3500,
            Some("午休看书"),
            ConflictMode::Overwrite,
        )
        .unwrap();
    assert_eq!(add_over.inserted_segments, 1);
    assert_eq!(add_over.split_segments, 1);

    let segs = db.get_timeline_segments(0, 10000).unwrap();
    assert_eq!(segs.len(), 5);
    assert_eq!((segs[0].start_ts, segs[0].end_ts, segs[0].is_manual), (1000, 2000, true));
    assert_eq!(
        (segs[1].start_ts, segs[1].end_ts, segs[1].is_manual, segs[1].note.as_deref()),
        (2000, 2500, false, Some("写后端代码"))
    );
    assert_eq!(
        (segs[2].start_ts, segs[2].end_ts, segs[2].is_manual, segs[2].note.as_deref()),
        (2500, 3500, true, Some("午休看书"))
    );
    assert_eq!(
        (segs[3].start_ts, segs[3].end_ts, segs[3].is_manual, segs[3].note.as_deref()),
        (3500, 4000, false, Some("写后端代码"))
    );
    assert_eq!((segs[4].start_ts, segs[4].end_ts, segs[4].is_manual), (4000, 5000, true));

    // Cannot edit auto segment via update_manual_segment
    assert!(db
        .update_manual_segment(segs[1].id, reading.id, 2000, 2400, None, ConflictMode::FillGaps)
        .is_err());

    // Edit manual segment segs[2] to [2400, 3600) with FillGaps (self excluded, trims against [2000, 2500) & [3500, 4000) -> gap is [2500, 3500))
    let edit_fill = db
        .update_manual_segment(
            segs[2].id,
            reading.id,
            2400,
            3600,
            Some("改备注"),
            ConflictMode::FillGaps,
        )
        .unwrap();
    assert_eq!(edit_fill.inserted_seconds, 1000);

    // Edit manual segment segs[2] with Overwrite to [2400, 3600)
    let edit_over = db
        .update_manual_segment(
            segs[2].id,
            reading.id,
            2400,
            3600,
            Some("覆盖更新"),
            ConflictMode::Overwrite,
        )
        .unwrap();
    assert_eq!(edit_over.trimmed_segments, 2);

    // Delete single segment
    let removed = db.delete_single_segment(segs[4].id).unwrap();
    assert_eq!(removed, 1000);

    // Cross-midnight rawStartTs/rawEndTs preservation check
    let cross_res = db
        .add_manual_segment(
            reading.id,
            85800,
            87000,
            Some("跨午夜阅读"),
            ConflictMode::Overwrite,
        )
        .unwrap();
    assert_eq!(cross_res.inserted_seconds, 1200);
    let day1 = db.get_timeline_segments(0, 86400).unwrap();
    let cross_day1 = day1.last().unwrap();
    assert_eq!((cross_day1.start_ts, cross_day1.end_ts), (85800, 86400));
    assert_eq!((cross_day1.raw_start_ts, cross_day1.raw_end_ts), (85800, 87000));

    // CSV export includes 来源, 设备 and 备注
    let csv_path = dir.join("export.csv");
    let exported = db.export_csv(&csv_path, Some(0), Some(90000)).unwrap();
    assert!(exported >= 4);
    let csv_text = fs::read_to_string(&csv_path).unwrap();
    assert!(csv_text.contains("来源,设备,备注"));
    assert!(csv_text.contains("手动,本机电脑,覆盖更新"));
    assert!(csv_text.contains("自动,本机电脑,写后端代码"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_query_segments_lightweight_filtering_and_clipping() {
    let dir = temp_db_dir("plugin_segs");
    let db = Database::open(dir.clone()).unwrap();

    let (game_a, _) = db
        .upsert_app("eldenring.exe", "eldenring.exe", "Elden Ring", None, None, 1000)
        .unwrap();
    let (game_b, _) = db
        .upsert_app("hades.exe", "hades.exe", "Hades", None, None, 1000)
        .unwrap();
    let (ignored_app, _) = db
        .upsert_app("helper.exe", "helper.exe", "Helper", None, None, 1000)
        .unwrap();
    db.set_app_ignored(ignored_app, true).unwrap();

    db.insert_segment(game_a, 1000, 3000).unwrap();
    db.insert_segment(game_b, 2000, 4000).unwrap();
    db.insert_segment(ignored_app, 1500, 2500).unwrap();
    db.add_manual_segment(game_a, 5000, 6000, Some("manual"), ConflictMode::FillGaps)
        .unwrap();

    // Unfiltered excludes ignored_app
    let all = db.query_segments_lightweight(None, None, None).unwrap();
    assert_eq!(all.len(), 3);
    assert!(all.iter().all(|s| s.app_id != ignored_app));
    assert!(all.iter().any(|s| s.is_manual && s.duration_seconds == 1000));

    // Empty app_ids returns empty
    let empty = db
        .query_segments_lightweight(None, None, Some(&[]))
        .unwrap();
    assert!(empty.is_empty());

    // Time clipping + app_ids filter
    let clipped = db
        .query_segments_lightweight(Some(1500), Some(5500), Some(&[game_a]))
        .unwrap();
    assert_eq!(clipped.len(), 2);
    assert_eq!((clipped[0].start_ts, clipped[0].end_ts), (1500, 3000));
    assert_eq!(clipped[0].duration_seconds, 1500);
    assert_eq!((clipped[1].start_ts, clipped[1].end_ts), (5000, 5500));
    assert_eq!(clipped[1].duration_seconds, 500);
    assert!(clipped[1].is_manual);

    // Inverted range returns empty
    let inverted = db
        .query_segments_lightweight(Some(5000), Some(2000), None)
        .unwrap();
    assert!(inverted.is_empty());

    // Enabled plugin persistence roundtrip
    assert!(db.get_enabled_plugins().unwrap().is_empty());
    let enabled = db.set_plugin_enabled("game-stats", true).unwrap();
    assert_eq!(enabled, vec!["game-stats".to_string()]);
    assert!(db.get_enabled_plugins().unwrap().contains("game-stats"));
    let disabled = db.set_plugin_enabled("game-stats", false).unwrap();
    assert!(disabled.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_plugin_template_bundle_storage_and_security() {
    use timetrace_lib::plugins;

    let dir = temp_db_dir("plugin_host");
    fs::create_dir_all(&dir).unwrap();

    // Initially no templates installed and no plugins
    let tpls = plugins::list_builtin_templates(&dir);
    assert_eq!(tpls.len(), 2);
    assert_eq!(tpls[0].id, "game-stats");
    assert!(!tpls[0].installed);
    assert_eq!(tpls[1].id, "music-stats");
    assert!(!tpls[1].installed);
    let enabled = std::collections::HashSet::new();
    assert!(plugins::list_plugins(&dir, &enabled).unwrap().is_empty());

    // Install builtin template
    let info = plugins::install_builtin_template(&dir, "game-stats", false).unwrap();
    assert_eq!(info.id, "game-stats");
    assert!(!info.has_network_permission);
    assert!(info.libs.contains(&"echarts".to_string()));
    assert!(plugins::list_builtin_templates(&dir)[0].installed);

    // Refuse silent overwrite when overwrite = false
    assert!(plugins::install_builtin_template(&dir, "game-stats", false).is_err());

    // Modify file and ensure overwrite = true restores template
    let custom_marker = dir.join("plugins").join("game-stats").join("style.css");
    fs::write(&custom_marker, "/* user edit */").unwrap();
    assert!(plugins::install_builtin_template(&dir, "game-stats", true).is_ok());
    let restored_css = fs::read_to_string(&custom_marker).unwrap();
    assert!(!restored_css.contains("user edit"));

    // Bundle inlines style.css and main.js
    let bundle = plugins::load_plugin_bundle(&dir, "game-stats").unwrap();
    assert!(bundle.html.contains("<style>"));
    assert!(bundle.html.contains("<script>"));
    assert!(!bundle.html.contains("./style.css"));
    assert!(!bundle.html.contains("./main.js"));
    assert!(!bundle.has_network_permission);

    // Network permission detection + malformed manifest surfacing
    let net_dir = dir.join("plugins").join("net-demo");
    fs::create_dir_all(&net_dir).unwrap();
    fs::write(
        net_dir.join("manifest.json"),
        r#"{"id":"net-demo","name":"Net Demo","permissions":["network"]}"#,
    )
    .unwrap();
    fs::write(net_dir.join("index.html"), "<html><head></head><body>hi</body></html>").unwrap();

    let bad_dir = dir.join("plugins").join("broken-demo");
    fs::create_dir_all(&bad_dir).unwrap();
    fs::write(bad_dir.join("manifest.json"), "{not json").unwrap();

    let mut enabled_set = std::collections::HashSet::new();
    enabled_set.insert("game-stats".to_string());
    let list = plugins::list_plugins(&dir, &enabled_set).unwrap();
    assert_eq!(list.len(), 3);
    let net_info = list.iter().find(|p| p.id == "net-demo").unwrap();
    assert!(net_info.has_network_permission);
    assert!(net_info.load_error.is_none());
    let bad_info = list.iter().find(|p| p.id == "broken-demo").unwrap();
    assert!(bad_info.load_error.is_some());
    assert!(!bad_info.enabled);

    // Path traversal rejection in asset inlining
    let secret = dir.join("secret.js");
    fs::write(&secret, "alert('nope')").unwrap();
    let trav_dir = dir.join("plugins").join("trav-demo");
    fs::create_dir_all(&trav_dir).unwrap();
    fs::write(
        trav_dir.join("manifest.json"),
        r#"{"id":"trav-demo","name":"Trav Demo"}"#,
    )
    .unwrap();
    fs::write(
        trav_dir.join("index.html"),
        r#"<html><head></head><body><script src="../../secret.js"></script></body></html>"#,
    )
    .unwrap();
    assert!(plugins::load_plugin_bundle(&dir, "trav-demo").is_err());

    // Plugin storage roundtrip and invalid id rejection
    assert_eq!(
        plugins::get_plugin_storage(&dir, "game-stats").unwrap(),
        serde_json::Value::Null
    );
    let sample = serde_json::json!({"mergeGapMinutes": 15, "tags": ["RPG"]});
    plugins::set_plugin_storage(&dir, "game-stats", &sample).unwrap();
    assert_eq!(
        plugins::get_plugin_storage(&dir, "game-stats").unwrap(),
        sample
    );
    assert!(plugins::validate_plugin_id("../evil").is_err());
    assert!(plugins::validate_plugin_id("BadCase").is_err());
    assert!(plugins::get_plugin_storage(&dir, "../evil").is_err());
    assert!(plugins::set_plugin_storage(&dir, "BadCase", &sample).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_audio_segments_crud_clipping_and_ignored() {
    let dir = temp_db_dir("audio_segments");
    let db = Database::open(dir.clone()).unwrap();

    let (music_id, _) = db
        .upsert_app("cloudmusic.exe", "cloudmusic.exe", "网易云音乐", None, None, 1000)
        .unwrap();
    let (other_id, _) = db
        .upsert_app("game.exe", "game.exe", "游戏", None, None, 1000)
        .unwrap();

    let s1 = db.insert_audio_segment(music_id, 900, 1200).unwrap();
    db.update_audio_segment_end(s1, 1300).unwrap();
    let s2 = db.insert_audio_segment(other_id, 1100, 1400).unwrap();

    // Clip to [1000, 1250)
    let clipped = db
        .query_audio_segments_lightweight(Some(1000), Some(1250), None)
        .unwrap();
    assert_eq!(clipped.len(), 2);
    assert_eq!(clipped[0].app_id, music_id);
    assert_eq!(clipped[0].start_ts, 1000);
    assert_eq!(clipped[0].end_ts, 1250);
    assert_eq!(clipped[0].duration_seconds, 250);
    assert_eq!(clipped[1].app_id, other_id);
    assert_eq!(clipped[1].duration_seconds, 150);

    // Filter by app_ids
    let only_music = db
        .query_audio_segments_lightweight(None, None, Some(&[music_id]))
        .unwrap();
    assert_eq!(only_music.len(), 1);
    assert_eq!(only_music[0].duration_seconds, 400);

    // Empty app_ids returns empty
    assert!(db
        .query_audio_segments_lightweight(None, None, Some(&[]))
        .unwrap()
        .is_empty());

    // Ignoring an app hides its audio segments
    db.set_app_ignored(other_id, true).unwrap();
    let visible = db.query_audio_segments_lightweight(None, None, None).unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].app_id, music_id);

    // Delete works
    db.delete_audio_segment(s1).unwrap();
    assert!(db
        .query_audio_segments_lightweight(None, None, None)
        .unwrap()
        .is_empty());
    db.delete_audio_segment(s2).unwrap();

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_media_plays_and_tracked_keys() {
    let dir = temp_db_dir("media_plays");
    let db = Database::open(dir.clone()).unwrap();

    let (music_id, _) = db
        .upsert_app("spotify.exe", "spotify.exe", "Spotify", None, None, 1000)
        .unwrap();
    let (ignored_id, _) = db
        .upsert_app("oldplayer.exe", "oldplayer.exe", "Old", None, None, 1000)
        .unwrap();

    let saved = db
        .set_media_tracked_app_keys(&[
            "  Spotify.EXE ".to_string(),
            "cloudmusic.exe".to_string(),
            "spotify.exe".to_string(),
            "".to_string(),
        ])
        .unwrap();
    assert_eq!(saved, vec!["cloudmusic.exe", "spotify.exe"]);
    let loaded = db.get_media_tracked_app_keys().unwrap();
    assert!(loaded.contains("spotify.exe"));
    assert!(loaded.contains("cloudmusic.exe"));
    assert_eq!(loaded.len(), 2);

    let p1 = db
        .insert_media_play(
            Some(music_id),
            "Spotify.exe",
            "Track A",
            "Artist A",
            "Album A",
            None,
            1000,
            1060,
        )
        .unwrap();
    // Late cover_hash fill
    let cover = "0123456789abcdef0123456789abcdef.png";
    db.update_media_play_end(p1, 1180, Some(cover)).unwrap();
    // Subsequent update with None keeps existing cover_hash
    db.update_media_play_end(p1, 1200, None).unwrap();

    db.insert_media_play(
        Some(ignored_id),
        "oldplayer.exe",
        "Hidden Track",
        "Artist B",
        "Album B",
        None,
        1000,
        1200,
    )
    .unwrap();
    db.set_app_ignored(ignored_id, true).unwrap();

    let plays = db.query_media_plays(Some(1050), Some(1150), None).unwrap();
    assert_eq!(plays.len(), 1);
    assert_eq!(plays[0].title, "Track A");
    assert_eq!(plays[0].cover_hash.as_deref(), Some(cover));
    assert_eq!(plays[0].duration_seconds, 100);

    // Filter by app_ids
    assert_eq!(
        db.query_media_plays(None, None, Some(&[music_id]))
            .unwrap()
            .len(),
        1
    );
    assert!(db
        .query_media_plays(None, None, Some(&[ignored_id]))
            .unwrap()
            .is_empty());

    let (found_id, found_name, is_ignored) = db.find_app_by_key("SPOTIFY.EXE").unwrap().unwrap();
    assert_eq!(found_id, music_id);
    assert_eq!(found_name, "Spotify");
    assert!(!is_ignored);

    db.delete_media_play(p1).unwrap();
    assert!(db.query_media_plays(None, None, None).unwrap().is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_media_covers_storage_and_validation() {
    use timetrace_lib::media_covers;

    let dir = temp_db_dir("media_covers");
    let png_bytes: Vec<u8> = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];
    let jpg_bytes: Vec<u8> = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F'];

    assert_eq!(
        media_covers::detect_image_format(&png_bytes),
        Some(("png", "image/png"))
    );
    assert_eq!(
        media_covers::detect_image_format(&jpg_bytes),
        Some(("jpg", "image/jpeg"))
    );
    assert_eq!(media_covers::detect_image_format(b"not-an-image"), None);

    let key1 = media_covers::save_cover_bytes(&dir, &png_bytes)
        .unwrap()
        .unwrap();
    let key2 = media_covers::save_cover_bytes(&dir, &png_bytes)
        .unwrap()
        .unwrap();
    assert_eq!(key1, key2);
    assert!(media_covers::validate_cover_key(&key1));

    let jpg_key = media_covers::save_cover_bytes(&dir, &jpg_bytes)
        .unwrap()
        .unwrap();
    assert!(jpg_key.ends_with(".jpg"));
    assert_eq!(
        media_covers::save_cover_bytes(&dir, b"bad").unwrap(),
        None
    );

    // Path traversal keys must be rejected
    assert!(!media_covers::validate_cover_key("../secret.png"));
    assert!(!media_covers::validate_cover_key("ABCD.png"));
    assert!(!media_covers::validate_cover_key("0123456789abcdef0123456789abcdef.svg"));

    let map = media_covers::load_covers_as_data_urls(
        &dir,
        &[key1.clone(), jpg_key.clone(), "../evil.png".to_string(), key1.clone()],
    );
    assert_eq!(map.len(), 2);
    assert!(map[&key1].starts_with("data:image/png;base64,"));
    assert!(map[&jpg_key].starts_with("data:image/jpeg;base64,"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_smtc_source_matching() {
    use std::collections::HashSet;
    use timetrace_lib::tracker::media::match_smtc_source_to_allowed;

    let empty = HashSet::new();
    assert_eq!(
        match_smtc_source_to_allowed("Spotify.exe", &empty, &["spotify.exe".to_string()]),
        None
    );

    let mut allowed = HashSet::new();
    allowed.insert("spotify.exe".to_string());
    allowed.insert("cloudmusic.exe".to_string());
    allowed.insert("uwp:appleinc.applemusicwin_nzyj5cx40ttqa".to_string());

    // Exact UWP family match
    assert_eq!(
        match_smtc_source_to_allowed(
            "AppleInc.AppleMusicWin_nzyj5cx40ttqa!App",
            &allowed,
            &[]
        ),
        Some("uwp:appleinc.applemusicwin_nzyj5cx40ttqa".to_string())
    );

    // Win32 exe path match
    assert_eq!(
        match_smtc_source_to_allowed(
            r"C:\Program Files\Netease\CloudMusic\cloudmusic.exe",
            &allowed,
            &[]
        ),
        Some("cloudmusic.exe".to_string())
    );

    // Alias / Electron AUMID match
    assert_eq!(
        match_smtc_source_to_allowed("com.netease.cloudmusic", &allowed, &[]),
        Some("cloudmusic.exe".to_string())
    );

    // Known browser must NOT fall back to single active music player
    assert_eq!(
        match_smtc_source_to_allowed("Chrome", &allowed, &["spotify.exe".to_string()]),
        None
    );
    assert_eq!(
        match_smtc_source_to_allowed("msedge.exe", &allowed, &["spotify.exe".to_string()]),
        None
    );

    // Unknown desktop AUMID must NOT fall back to single active audio app (Rule 5 removed)
    assert_eq!(
        match_smtc_source_to_allowed(
            "SomeGenericDesktopPlayer",
            &allowed,
            &["spotify.exe".to_string()]
        ),
        None
    );
    // Ambiguous (2 allowed players outputting audio) -> None
    assert_eq!(
        match_smtc_source_to_allowed(
            "SomeGenericDesktopPlayer",
            &allowed,
            &["spotify.exe".to_string(), "cloudmusic.exe".to_string()]
        ),
        None
    );
}

#[test]
fn test_music_stats_plugin_template_and_capabilities() {
    use std::collections::HashSet;
    use timetrace_lib::plugins;

    let dir = temp_db_dir("music_plugin");
    let templates = plugins::list_builtin_templates(&dir);
    assert!(templates.iter().any(|t| t.id == "music-stats" && !t.installed));

    let installed = plugins::install_builtin_template(&dir, "music-stats", false).unwrap();
    assert_eq!(installed.id, "music-stats");
    assert!(installed.permissions.contains(&"audio:read".to_string()));
    assert!(installed.permissions.contains(&"media:read".to_string()));
    assert!(!installed.has_network_permission);

    let bundle = plugins::load_plugin_bundle(&dir, "music-stats").unwrap();
    assert!(bundle.html.contains("音乐时间统计"));
    assert!(bundle.permissions.contains(&"audio:read".to_string()));
    assert!(bundle.permissions.contains(&"media:read".to_string()));

    let mut enabled = HashSet::new();
    assert_eq!(
        plugins::compute_enabled_plugin_capabilities(&dir, &enabled),
        (false, false)
    );
    enabled.insert("music-stats".to_string());
    assert_eq!(
        plugins::compute_enabled_plugin_capabilities(&dir, &enabled),
        (true, true)
    );

    // Simulate an older v1.0.0 installed music-stats plugin with user settings in plugin_data
    let plugin_dir = dir.join("plugins").join("music-stats");
    let old_manifest = r#"{
  "id": "music-stats",
  "name": "音乐时间统计",
  "version": "1.0.0",
  "description": "old",
  "author": "TimeTrace",
  "icon": "music",
  "entry": "index.html",
  "permissions": ["categories:read","apps:read","segments:read","audio:read","media:read","storage"],
  "libs": ["echarts"]
}"#;
    fs::write(plugin_dir.join("manifest.json"), old_manifest).unwrap();
    fs::write(plugin_dir.join("main.js"), "// old main.js").unwrap();
    let user_cfg = serde_json::json!({ "mergeGapMinutes": 15, "includedAppIds": [425] });
    plugins::set_plugin_storage(&dir, "music-stats", &user_cfg).unwrap();

    let upgraded = plugins::sync_outdated_builtin_plugins(&dir);
    assert_eq!(upgraded, vec!["music-stats".to_string()]);
    let updated_main = fs::read_to_string(plugin_dir.join("main.js")).unwrap();
    assert!(updated_main.contains("KNOWN_MUSIC_ANDROID_KEYS"));
    assert!(updated_main.contains("activityMatchMode"));
    let updated_manifest = fs::read_to_string(plugin_dir.join("manifest.json")).unwrap();
    assert!(updated_manifest.contains("\"version\": \"1.3.2\""));
    assert!(updated_manifest.contains("\"media:write\""));
    // User plugin_data must remain untouched
    assert_eq!(
        plugins::get_plugin_storage(&dir, "music-stats").unwrap(),
        user_cfg
    );
    // Calling again is a no-op
    assert!(plugins::sync_outdated_builtin_plugins(&dir).is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_media_cleanup_single_play_and_orphan_cover_gc() {
    use timetrace_lib::media_covers;

    let dir = temp_db_dir("media_cleanup");
    let db = Database::open(dir.clone()).unwrap();

    // Default settings: enabled = true, retention_days = 30
    let defaults = db.get_media_retention_settings().unwrap();
    assert!(defaults.enabled);
    assert_eq!(defaults.retention_days, 30);

    // Clamping bounds
    let low = db.set_media_retention_settings(true, 0).unwrap();
    assert_eq!(low.retention_days, 1);
    let high = db.set_media_retention_settings(false, 9999).unwrap();
    assert!(!high.enabled);
    assert_eq!(high.retention_days, 3650);
    db.set_media_retention_settings(true, 30).unwrap();

    let (music_id, _) = db
        .upsert_app("spotify.exe", "spotify.exe", "Spotify", None, None, 1000)
        .unwrap();
    // Audio segment must remain completely untouched
    db.insert_audio_segment(music_id, 1000, 5000).unwrap();

    let now_ts: i64 = 100 * 86_400;
    let old_ts = now_ts - 40 * 86_400;
    let recent_ts = now_ts - 2 * 86_400;

    // Distinct valid image bytes for 4 covers
    let c_unique_old = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 1, 1];
    let c_shared = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 2, 2, 2];
    let c_repeat = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 3, 3, 3];
    let c_active = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 4, 4, 4];

    let k_unique_old = media_covers::save_cover_bytes(&dir, &c_unique_old).unwrap().unwrap();
    let k_shared = media_covers::save_cover_bytes(&dir, &c_shared).unwrap().unwrap();
    let k_repeat = media_covers::save_cover_bytes(&dir, &c_repeat).unwrap().unwrap();
    let k_active = media_covers::save_cover_bytes(&dir, &c_active).unwrap().unwrap();

    // 1. Expired single-play with unique cover -> MUST be deleted + cover GC'd
    db.insert_media_play(
        Some(music_id),
        "Spotify.exe",
        "One Hit Old",
        "Artist 1",
        "Album 1",
        Some(&k_unique_old),
        old_ts - 120,
        old_ts,
    )
    .unwrap();

    // 2. Expired single-play sharing cover with a recent track -> row deleted, shared cover KEPT
    db.insert_media_play(
        Some(music_id),
        "Spotify.exe",
        "Old Shared Track",
        "Artist 2",
        "Shared Album",
        Some(&k_shared),
        old_ts - 120,
        old_ts,
    )
    .unwrap();
    db.insert_media_play(
        Some(music_id),
        "Spotify.exe",
        "Recent Shared Track",
        "Artist 2",
        "Shared Album",
        Some(&k_shared),
        recent_ts - 120,
        recent_ts,
    )
    .unwrap();

    // 3. Played once 40d ago AND once 2d ago (case/whitespace variant) -> TOTAL = 2, MUST NOT delete
    db.insert_media_play(
        Some(music_id),
        "Spotify.exe",
        "Favorite Song",
        "Fav Artist",
        "Fav Album",
        Some(&k_repeat),
        old_ts - 120,
        old_ts,
    )
    .unwrap();
    db.insert_media_play(
        Some(music_id),
        "Spotify.exe",
        "  favorite song ",
        "fav artist",
        "FAV ALBUM",
        Some(&k_repeat),
        recent_ts - 120,
        recent_ts,
    )
    .unwrap();

    // Disabled scheduled run does nothing
    db.set_media_retention_settings(false, 30).unwrap();
    assert!(db
        .maybe_run_scheduled_media_cleanup(now_ts, Some(&k_active))
        .unwrap()
        .is_none());
    db.set_media_retention_settings(true, 30).unwrap();

    // Preview matches: 2 eligible plays ("One Hit Old" + "Old Shared Track"), 1 orphan cover (k_unique_old; k_active preserved!)
    let preview = db
        .preview_media_cleanup(now_ts, 30, Some(&k_active))
        .unwrap();
    assert_eq!(preview.eligible_plays, 2);
    assert_eq!(preview.orphan_covers, 1);
    assert_eq!(preview.reclaimable_bytes, c_unique_old.len() as u64);

    // Scheduled run executes
    let res = db
        .maybe_run_scheduled_media_cleanup(now_ts, Some(&k_active))
        .unwrap()
        .unwrap();
    assert_eq!(res.deleted_plays, 2);
    assert_eq!(res.deleted_covers, 1);
    assert_eq!(res.reclaimed_bytes, c_unique_old.len() as u64);

    // Second scheduled run within 24h is throttled
    assert!(db
        .maybe_run_scheduled_media_cleanup(now_ts + 3600, Some(&k_active))
        .unwrap()
        .is_none());

    // Verify DB contents and files
    let remaining_plays = db.query_media_plays(None, None, None).unwrap();
    assert_eq!(remaining_plays.len(), 3);
    assert!(remaining_plays.iter().all(|p| p.title != "One Hit Old"));
    assert!(remaining_plays.iter().all(|p| p.title != "Old Shared Track"));

    let covers_dir = media_covers::media_covers_dir(&dir);
    assert!(!covers_dir.join(&k_unique_old).exists());
    assert!(covers_dir.join(&k_shared).exists());
    assert!(covers_dir.join(&k_repeat).exists());
    assert!(covers_dir.join(&k_active).exists());

    // Audio segments untouched
    let audio = db
        .query_audio_segments_lightweight(None, None, None)
        .unwrap();
    assert_eq!(audio.len(), 1);
    assert_eq!(audio[0].duration_seconds, 4000);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_scheduled_backup_interval_and_retention() {
    use chrono::TimeZone;
    use timetrace_lib::models::BackupKind;

    let dir = temp_db_dir("backup_sched");
    let db = Database::open_with_version(dir.clone(), "0.1.8").unwrap();

    // Verify default backup settings
    let defaults = db.get_backup_settings().unwrap();
    assert!(defaults.auto_backup_enabled);
    assert_eq!(defaults.interval_days, 1);
    assert_eq!(defaults.retention_days, 14);
    assert!(defaults.pre_upgrade_backup_enabled);
    assert!(defaults.last_auto_backup_ts.is_none());

    // Configure every 3 days, retain 7 days
    let updated = db.update_backup_settings(true, 3, 7, true).unwrap();
    assert_eq!(updated.interval_days, 3);
    assert_eq!(updated.retention_days, 7);

    let (app_id, _) = db
        .upsert_app("code.exe", "Code.exe", "VS Code", None, None, 1_700_000_000)
        .unwrap();
    db.insert_segment(app_id, 1_700_000_000, 1_700_000_600).unwrap();

    let day0 = chrono::Local
        .with_ymd_and_hms(2026, 12, 1, 10, 0, 0)
        .single()
        .unwrap()
        .timestamp();
    let day1 = chrono::Local
        .with_ymd_and_hms(2026, 12, 2, 22, 0, 0)
        .single()
        .unwrap()
        .timestamp();
    let day3 = chrono::Local
        .with_ymd_and_hms(2026, 12, 4, 9, 0, 0)
        .single()
        .unwrap()
        .timestamp();
    let day12 = chrono::Local
        .with_ymd_and_hms(2026, 12, 13, 12, 0, 0)
        .single()
        .unwrap()
        .timestamp();

    // First run always backs up
    let b0 = db.maybe_run_scheduled_backup(day0).unwrap().unwrap();
    assert_eq!(b0.kind, BackupKind::Scheduled);
    // Same day deduplication
    assert!(db.maybe_run_scheduled_backup(day0 + 3600).unwrap().is_none());
    // Within 3-day interval -> skipped
    assert!(db.maybe_run_scheduled_backup(day1).unwrap().is_none());
    // Day 3 -> due
    let b3 = db.maybe_run_scheduled_backup(day3).unwrap().unwrap();
    assert_eq!(b3.kind, BackupKind::Scheduled);

    // Create a manual backup on day 0 -> must NEVER be pruned by retention
    let manual = db.create_manual_backup(day0 + 120).unwrap();
    assert_eq!(manual.kind, BackupKind::Manual);

    // Day 12 -> due, and day0 + day3 scheduled backups are > 7 days old -> pruned while keeping newest
    let b12 = db.maybe_run_scheduled_backup(day12).unwrap().unwrap();
    let list = db.list_backups().unwrap();
    let scheduled_names: Vec<_> = list
        .iter()
        .filter(|b| b.kind == BackupKind::Scheduled)
        .map(|b| b.file_name.clone())
        .collect();
    assert_eq!(scheduled_names, vec![b12.file_name.clone()]);
    assert!(list.iter().any(|b| b.file_name == manual.file_name));

    // Even if retention window is tiny and backup is super old, newest scheduled backup is kept
    db.update_backup_settings(true, 1, 1, true).unwrap();
    let day30 = chrono::Local
        .with_ymd_and_hms(2026, 12, 31, 12, 0, 0)
        .single()
        .unwrap()
        .timestamp();
    let b30 = db.maybe_run_scheduled_backup(day30).unwrap().unwrap();
    let list_after = db.list_backups().unwrap();
    let scheduled_after: Vec<_> = list_after
        .iter()
        .filter(|b| b.kind == BackupKind::Scheduled)
        .collect();
    assert_eq!(scheduled_after.len(), 1);
    assert_eq!(scheduled_after[0].file_name, b30.file_name);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_pre_upgrade_backup_before_schema_migration() {
    use timetrace_lib::models::BackupKind;

    let dir = temp_db_dir("backup_upgrade");
    fs::create_dir_all(&dir).unwrap();

    // Seed a legacy DB without last_app_version
    {
        let conn = rusqlite::Connection::open(dir.join(DB_FILENAME)).unwrap();
        conn.execute_batch(
            "CREATE TABLE categories (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE, color TEXT NOT NULL, is_system INTEGER NOT NULL DEFAULT 0, sort_order INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL);
             CREATE TABLE apps (id INTEGER PRIMARY KEY AUTOINCREMENT, app_key TEXT NOT NULL UNIQUE, exe_name TEXT NOT NULL, display_name TEXT NOT NULL, custom_alias TEXT, exe_path TEXT, icon_base64 TEXT, category_id INTEGER NOT NULL, is_ignored INTEGER NOT NULL DEFAULT 0, first_seen_at INTEGER NOT NULL, last_seen_at INTEGER NOT NULL);
             CREATE TABLE usage_segments (id INTEGER PRIMARY KEY AUTOINCREMENT, app_id INTEGER NOT NULL, start_ts INTEGER NOT NULL, end_ts INTEGER NOT NULL);
             CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO categories (name, color, is_system, sort_order, created_at) VALUES ('未分类', '#94A3B8', 1, 999, 100);
             INSERT INTO apps (app_key, exe_name, display_name, category_id, first_seen_at, last_seen_at) VALUES ('legacy.exe', 'legacy.exe', 'Legacy App', 1, 100, 200);
             INSERT INTO usage_segments (app_id, start_ts, end_ts) VALUES (1, 100, 500);",
        )
        .unwrap();
    }

    // Open with 0.1.7 -> creates legacy -> v0.1.7 pre-upgrade backup before adding is_manual/note columns
    let db1 = Database::open_with_version(dir.clone(), "0.1.7").unwrap();
    let backups1 = db1.list_backups().unwrap();
    let pre1: Vec<_> = backups1
        .iter()
        .filter(|b| b.kind == BackupKind::PreUpgrade)
        .collect();
    assert_eq!(pre1.len(), 1);
    assert_eq!(pre1[0].version_tag.as_deref(), Some("旧版本 → v0.1.7"));

    // Verify pre-upgrade snapshot is valid and reflects pre-migration state
    {
        let conn = rusqlite::Connection::open(&pre1[0].file_path).unwrap();
        let check: String = conn
            .query_row("PRAGMA integrity_check;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(check, "ok");
        let seg_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM usage_segments", [], |r| r.get(0))
            .unwrap();
        assert_eq!(seg_count, 1);
    }
    drop(db1);

    // Re-open with same version 0.1.7 -> must NOT create duplicate pre-upgrade backup
    let db2 = Database::open_with_version(dir.clone(), "0.1.7").unwrap();
    let pre2: Vec<_> = db2
        .list_backups()
        .unwrap()
        .into_iter()
        .filter(|b| b.kind == BackupKind::PreUpgrade)
        .collect();
    assert_eq!(pre2.len(), 1);
    drop(db2);

    // Upgrade to 0.1.8 -> creates v0.1.7 -> v0.1.8 pre-upgrade backup
    let db3 = Database::open_with_version(dir.clone(), "0.1.8").unwrap();
    let pre3: Vec<_> = db3
        .list_backups()
        .unwrap()
        .into_iter()
        .filter(|b| b.kind == BackupKind::PreUpgrade)
        .collect();
    assert_eq!(pre3.len(), 2);
    assert!(pre3
        .iter()
        .any(|b| b.version_tag.as_deref() == Some("v0.1.7 → v0.1.8")));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_manual_backup_delete_and_restore_with_safety_snapshot() {
    use timetrace_lib::models::BackupKind;

    let dir = temp_db_dir("backup_restore");
    let db = Database::open_with_version(dir.clone(), "0.1.8").unwrap();

    // Path traversal & invalid filename guards
    assert!(db.delete_backup("../timetrace.db").is_err());
    assert!(db.delete_backup("sub/a.db").is_err());
    assert!(db.delete_backup("notes.txt").is_err());
    assert!(db.restore_from_backup("..\\timetrace.db").is_err());

    // Initial state: 1 app, 1000s segment
    let (app_id, _) = db
        .upsert_app("alpha.exe", "alpha.exe", "Alpha", None, None, 1000)
        .unwrap();
    db.insert_segment(app_id, 1000, 2000).unwrap();

    let snap1 = db.create_manual_backup(2100).unwrap();
    assert_eq!(snap1.kind, BackupKind::Manual);
    assert!(snap1.size_bytes > 0);

    // Mutate DB: add another segment (total 1500s)
    db.insert_segment(app_id, 3000, 3500).unwrap();
    assert_eq!(db.get_home_stats(0, 10000).unwrap().total_seconds, 1500);

    // Restore snap1 -> live DB reverts to 1000s, safety PreRestore snapshot holds 1500s
    let res = db.restore_from_backup(&snap1.file_name).unwrap();
    assert_eq!(res.restored_file_name, snap1.file_name);
    assert_eq!(db.get_home_stats(0, 10000).unwrap().total_seconds, 1000);

    let list = db.list_backups().unwrap();
    assert!(list
        .iter()
        .any(|b| b.file_name == res.safety_backup_file_name && b.kind == BackupKind::PreRestore));

    // Restore the safety snapshot -> back to 1500s
    let res2 = db.restore_from_backup(&res.safety_backup_file_name).unwrap();
    assert_eq!(res2.restored_file_name, res.safety_backup_file_name);
    assert_eq!(db.get_home_stats(0, 10000).unwrap().total_seconds, 1500);

    // Delete snap1
    db.delete_backup(&snap1.file_name).unwrap();
    assert!(!db
        .list_backups()
        .unwrap()
        .iter()
        .any(|b| b.file_name == snap1.file_name));

    let _ = fs::remove_dir_all(&dir);
}

fn minimal_valid_png_bytes() -> Vec<u8> {
    use base64::Engine;
    // 1x1 red PNG
    base64::engine::general_purpose::STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")
        .unwrap()
}

fn sample_xiaomi_sync_payload(cover_key: &str, cover_b64: &str) -> timetrace_lib::models::SyncPayload {
    use std::collections::HashMap;
    use timetrace_lib::models::{
        SyncAppItem, SyncDeviceMeta, SyncMediaPlayItem, SyncPayload, SyncUsageSegmentItem,
    };

    let mut covers = HashMap::new();
    if !cover_key.is_empty() && !cover_b64.is_empty() {
        covers.insert(cover_key.to_string(), cover_b64.to_string());
    }

    SyncPayload {
        protocol_version: 1,
        device: SyncDeviceMeta {
            id: "android-xiaomi-1".to_string(),
            name: "Xiaomi 14".to_string(),
            platform: "android".to_string(),
            model: "23127PN0CC".to_string(),
        },
        apps: vec![
            SyncAppItem {
                app_key: "android:com.tencent.qqmusic".to_string(),
                package_name: "com.tencent.qqmusic".to_string(),
                display_name: "QQ音乐".to_string(),
                icon_base64: None,
            },
            SyncAppItem {
                app_key: "android:com.apple.android.music".to_string(),
                package_name: "com.apple.android.music".to_string(),
                display_name: "Apple Music".to_string(),
                icon_base64: None,
            },
            SyncAppItem {
                app_key: "android:com.spotify.music".to_string(),
                package_name: "com.spotify.music".to_string(),
                display_name: "Spotify".to_string(),
                icon_base64: None,
            },
        ],
        usage_segments: vec![
            SyncUsageSegmentItem {
                remote_uid: "u-qq-1".to_string(),
                app_key: "com.tencent.qqmusic".to_string(),
                start_ts: 1000,
                end_ts: 1600,
            },
            SyncUsageSegmentItem {
                remote_uid: "u-am-1".to_string(),
                app_key: "android:com.apple.android.music".to_string(),
                start_ts: 2000,
                end_ts: 2300,
            },
        ],
        media_plays: vec![
            SyncMediaPlayItem {
                remote_uid: "m-qq-1".to_string(),
                app_key: "android:com.tencent.qqmusic".to_string(),
                source_app_id: "com.tencent.qqmusic".to_string(),
                title: "晴天".to_string(),
                artist: "周杰伦".to_string(),
                album: "叶惠美".to_string(),
                cover_hash: Some(cover_key.to_string()),
                start_ts: 1010,
                end_ts: 1280,
                also_record_audio_segment: Some(true),
            },
            SyncMediaPlayItem {
                remote_uid: "m-short".to_string(),
                app_key: "android:com.spotify.music".to_string(),
                source_app_id: "com.spotify.music".to_string(),
                title: "Too Short".to_string(),
                artist: "Skip".to_string(),
                album: "".to_string(),
                cover_hash: None,
                start_ts: 1500,
                end_ts: 1505, // < 10s, should be ignored
                also_record_audio_segment: Some(true),
            },
        ],
        covers,
    }
}

#[test]
fn test_multi_device_migration_and_default_local_device() {
    let dir = temp_db_dir("multi_device_migrate");
    fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join(DB_FILENAME);

    // Seed an old-schema DB without devices table, apps.platform, device_id, or remote_uid.
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE categories (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL UNIQUE,
                color TEXT NOT NULL,
                is_system INTEGER NOT NULL DEFAULT 0,
                sort_order INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE apps (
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
            CREATE TABLE usage_segments (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                app_id INTEGER NOT NULL REFERENCES apps(id) ON DELETE CASCADE,
                start_ts INTEGER NOT NULL,
                end_ts INTEGER NOT NULL
            );
            CREATE TABLE audio_segments (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                app_id INTEGER NOT NULL REFERENCES apps(id) ON DELETE CASCADE,
                start_ts INTEGER NOT NULL,
                end_ts INTEGER NOT NULL
            );
            CREATE TABLE media_plays (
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
            CREATE TABLE settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            INSERT INTO categories (id, name, color, is_system, sort_order, created_at) VALUES (1, '未分类', '#94A3B8', 1, 999, 100);
            INSERT INTO apps (id, app_key, exe_name, display_name, category_id, is_ignored, first_seen_at, last_seen_at)
                VALUES (1, 'code.exe', 'code.exe', 'VS Code', 1, 0, 100, 500);
            INSERT INTO usage_segments (app_id, start_ts, end_ts) VALUES (1, 100, 500);",
        )
        .unwrap();
    }

    // Reopen twice to verify idempotent migration
    let db = Database::open(dir.clone()).unwrap();
    let devices = db.list_devices().unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].id, "local");
    assert_eq!(devices[0].platform, "windows");
    assert_eq!(devices[0].total_seconds, 400);

    let apps = db.list_apps(true).unwrap();
    assert_eq!(apps[0].platform, "windows");

    drop(db);
    let db2 = Database::open(dir.clone()).unwrap();
    let segs = db2.get_timeline_segments(0, 1000).unwrap();
    assert_eq!(segs.len(), 1);
    assert_eq!(segs[0].device_id, "local");
    assert_eq!(segs[0].platform, "windows");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_device_sync_import_idempotency_and_category_preservation() {
    use base64::Engine;
    use timetrace_lib::media_covers;

    let dir = temp_db_dir("sync_idempotent");
    let db = Database::open(dir.clone()).unwrap();

    let png_bytes = minimal_valid_png_bytes();
    let hash = format!("{}.png", media_covers::compute_content_hash_hex(&png_bytes));
    let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
    let payload = sample_xiaomi_sync_payload(&hash, &b64);

    assert_eq!(db.check_missing_covers(&[hash.clone()]), vec![hash.clone()]);

    let res1 = db.import_device_sync_payload(&payload).unwrap();
    assert_eq!(res1.inserted_usage_segments, 2);
    assert_eq!(res1.skipped_duplicate_usage_segments, 0);
    assert_eq!(res1.inserted_media_plays, 1);
    assert_eq!(res1.inserted_audio_segments, 1);
    assert_eq!(res1.saved_covers, 1);
    assert!(db.check_missing_covers(&[hash.clone()]).is_empty());

    // User categorizes and renames QQ Music on PC
    let apps = db.list_apps(true).unwrap();
    let qq = apps
        .iter()
        .find(|a| a.app_key == "android:com.tencent.qqmusic")
        .unwrap();
    let ent_cat = db
        .list_categories_for_device(Some("android-xiaomi-1"))
        .unwrap()
        .into_iter()
        .find(|c| c.name == "娱乐")
        .unwrap();
    db.assign_app_category(&[qq.id], ent_cat.id).unwrap();
    db.set_app_alias(qq.id, Some("手机QQ音乐")).unwrap();

    // Re-import exact same payload -> strictly idempotent, user edits preserved
    let res2 = db.import_device_sync_payload(&payload).unwrap();
    assert_eq!(res2.inserted_usage_segments, 0);
    assert_eq!(res2.skipped_duplicate_usage_segments, 2);
    assert_eq!(res2.inserted_media_plays, 0);
    assert_eq!(res2.skipped_duplicate_media_plays, 1);
    assert_eq!(res2.inserted_audio_segments, 0);

    let qq_after = db
        .list_apps(true)
        .unwrap()
        .into_iter()
        .find(|a| a.app_key == "android:com.tencent.qqmusic")
        .unwrap();
    assert_eq!(qq_after.category_id, ent_cat.id);
    assert_eq!(qq_after.custom_alias.as_deref(), Some("手机QQ音乐"));

    // Delete device clears synced segments/media/covers
    db.delete_device_data("android-xiaomi-1").unwrap();
    assert_eq!(db.list_devices().unwrap().len(), 1);
    assert!(db.query_media_plays(None, None, None).unwrap().is_empty());
    assert!(db.query_audio_segments_lightweight(None, None, None).unwrap().is_empty());
    assert_eq!(db.check_missing_covers(&[hash.clone()]), vec![hash]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_multi_device_stats_sum_and_device_filtering() {
    let dir = temp_db_dir("multi_stats");
    let db = Database::open(dir.clone()).unwrap();

    let (pc_app, _) = db
        .upsert_app("code.exe", "code.exe", "VS Code", None, None, 1000)
        .unwrap();
    // Overlapping PC segment [1000, 1600] (600s)
    db.insert_segment(pc_app, 1000, 1600).unwrap();

    // Android segments: [1000, 1600] (600s) + [2000, 2300] (300s) = 900s
    let payload = sample_xiaomi_sync_payload("", "");
    db.import_device_sync_payload(&payload).unwrap();

    // All devices: direct sum = 600 + 900 = 1500s
    let all = db.get_home_stats_for_device(0, 5000, None).unwrap();
    assert_eq!(all.total_seconds, 1500);
    assert_eq!(all.by_device.len(), 2);
    assert_eq!(all.by_device[0].device_id, "android-xiaomi-1");
    assert_eq!(all.by_device[0].duration_seconds, 900);
    assert_eq!(all.by_device[1].device_id, "local");
    assert_eq!(all.by_device[1].duration_seconds, 600);

    let pc_only = db.get_home_stats_for_device(0, 5000, Some("local")).unwrap();
    assert_eq!(pc_only.total_seconds, 600);

    let phone_only = db
        .get_home_stats_for_device(0, 5000, Some("android-xiaomi-1"))
        .unwrap();
    assert_eq!(phone_only.total_seconds, 900);

    let phone_media = db
        .query_media_plays_for_device(None, None, None, Some("android-xiaomi-1"))
        .unwrap();
    assert_eq!(phone_media.len(), 1);
    let pc_media = db
        .query_media_plays_for_device(None, None, None, Some("local"))
        .unwrap();
    assert!(pc_media.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_manual_segment_isolation_from_android_segments() {
    let dir = temp_db_dir("manual_isolate");
    let db = Database::open(dir.clone()).unwrap();

    let payload = sample_xiaomi_sync_payload("", "");
    db.import_device_sync_payload(&payload).unwrap();

    let (pc_app, _) = db
        .upsert_app("notepad.exe", "notepad.exe", "Notepad", None, None, 1000)
        .unwrap();

    // Overwrite manual segment on PC covering exact Android segment range [1000, 1600]
    let res = db
        .add_manual_segment(pc_app, 1000, 1600, Some("PC笔记"), ConflictMode::Overwrite)
        .unwrap();
    assert_eq!(res.inserted_segments, 1);
    assert_eq!(res.deleted_segments, 0);

    // Android segment [1000, 1600] must remain completely untouched
    let phone_segs = db
        .get_timeline_segments_for_device(0, 5000, Some("android-xiaomi-1"))
        .unwrap();
    assert_eq!(phone_segs.len(), 2);
    assert_eq!((phone_segs[0].start_ts, phone_segs[0].end_ts), (1000, 1600));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_lan_sync_http_endpoints() {
    use base64::Engine;
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::Arc;
    use timetrace_lib::media_covers;
    use timetrace_lib::sync_server::LanSyncController;

    fn http_call(
        port: u16,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: &str,
    ) -> (u16, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let auth = token
            .map(|t| format!("Authorization: Bearer {}\r\n", t))
            .unwrap_or_default();
        let req = format!(
            "{} {} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            method,
            path,
            port,
            auth,
            body.as_bytes().len(),
            body
        );
        stream.write_all(req.as_bytes()).unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).unwrap();
        let status = resp
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse::<u16>()
            .unwrap();
        let resp_body = resp.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
        (status, resp_body.to_string())
    }

    let dir = temp_db_dir("lan_http");
    let db = Arc::new(Database::open(dir.clone()).unwrap());
    let server = LanSyncController::new(Arc::clone(&db));
    let port = server.start_bound_for_test("127.0.0.1:0").unwrap();
    let token = db.get_or_create_sync_token().unwrap();

    // Missing token -> 401
    let (code_unauth, _) = http_call(port, "GET", "/api/v1/ping", None, "");
    assert_eq!(code_unauth, 401);

    // Valid token ping -> 200
    let (code_ping, body_ping) = http_call(port, "GET", "/api/v1/ping", Some(&token), "");
    assert_eq!(code_ping, 200);
    assert!(body_ping.contains("\"protocolVersion\":1"));

    // Cover check -> reports missing
    let png_bytes = minimal_valid_png_bytes();
    let hash = format!("{}.png", media_covers::compute_content_hash_hex(&png_bytes));
    let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
    let check_body = serde_json::json!({ "hashes": [hash] }).to_string();
    let (code_check, body_check) =
        http_call(port, "POST", "/api/v1/sync/covers/check", Some(&token), &check_body);
    assert_eq!(code_check, 200);
    assert!(body_check.contains(&hash));

    // Push sync payload -> 200
    let payload_json = serde_json::to_string(&sample_xiaomi_sync_payload(&hash, &b64)).unwrap();
    let (code_push, body_push) =
        http_call(port, "POST", "/api/v1/sync/push", Some(&token), &payload_json);
    assert_eq!(code_push, 200);
    assert!(body_push.contains("\"insertedUsageSegments\":2"));
    assert!(body_push.contains("\"insertedMediaPlays\":1"));

    // Cover check after push -> empty missing
    let (code_check2, body_check2) =
        http_call(port, "POST", "/api/v1/sync/covers/check", Some(&token), &check_body);
    assert_eq!(code_check2, 200);
    assert!(body_check2.contains("\"missing\":[]"));

    // Split-packet write regression test (headers and body sent separately)
    let mut split_stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let split_headers = format!(
        "POST /api/v1/sync/covers/check HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        port,
        token,
        check_body.as_bytes().len()
    );
    split_stream.write_all(split_headers.as_bytes()).unwrap();
    split_stream.flush().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    split_stream.write_all(check_body.as_bytes()).unwrap();
    split_stream.flush().unwrap();
    let mut split_resp = String::new();
    split_stream.read_to_string(&mut split_resp).unwrap();
    let split_status = split_resp
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse::<u16>()
        .unwrap();
    assert_eq!(split_status, 200, "split-packet response: {}", split_resp);
    assert!(split_resp.contains("\"missing\":[]"));

    // Real-time phone now-playing push & clear
    let np_body = serde_json::json!({
        "deviceId": "android-xiaomi-1",
        "deviceName": "Xiaomi 14",
        "packageName": "com.tencent.qqmusic",
        "appName": "QQ音乐",
        "title": "晴天",
        "artist": "周杰伦",
        "album": "叶惠美",
        "isPlaying": true,
        "coverBase64": b64,
        "startedAtTs": 1700000000
    })
    .to_string();
    let (code_np, _) = http_call(port, "POST", "/api/v1/now-playing", Some(&token), &np_body);
    assert_eq!(code_np, 200);
    let np_active = server.current_remote_now_playing(None).unwrap();
    assert_eq!(np_active.title, "晴天");
    assert_eq!(np_active.device_id.as_deref(), Some("android-xiaomi-1"));
    assert!(np_active.cover_data_url.is_some());
    assert!(server.current_remote_now_playing(Some("other-device")).is_none());

    let np_other_stop = serde_json::json!({
        "deviceId": "android-other-2",
        "packageName": "com.spotify.music",
        "isPlaying": false
    })
    .to_string();
    let (code_other_stop, _) =
        http_call(port, "POST", "/api/v1/now-playing", Some(&token), &np_other_stop);
    assert_eq!(code_other_stop, 200);
    // Device B sending isPlaying=false MUST NOT clear Device A's active now-playing
    assert_eq!(
        server.current_remote_now_playing(None).unwrap().device_id.as_deref(),
        Some("android-xiaomi-1")
    );

    let np_stop = serde_json::json!({
        "deviceId": "android-xiaomi-1",
        "packageName": "com.tencent.qqmusic",
        "isPlaying": false
    })
    .to_string();
    let (code_np_stop, _) = http_call(port, "POST", "/api/v1/now-playing", Some(&token), &np_stop);
    assert_eq!(code_np_stop, 200);
    assert!(server.current_remote_now_playing(None).is_none());

    // Mobile category snapshot fetch & push
    let (code_cat_get, body_cat_get) =
        http_call(port, "GET", "/api/v1/sync/categories", Some(&token), "");
    assert_eq!(code_cat_get, 200);
    assert!(body_cat_get.contains("\"categories\""));
    assert!(body_cat_get.contains("android:com.tencent.qqmusic"));

    let cat_push = serde_json::json!({
        "createCategories": [{ "name": "通勤听歌", "color": "#EC4899" }],
        "assignments": [{
            "appKey": "android:com.tencent.qqmusic",
            "categoryName": "通勤听歌",
            "categoryColor": "#EC4899"
        }]
    })
    .to_string();
    let (code_cat_push, _) =
        http_call(port, "POST", "/api/v1/sync/categories/push", Some(&token), &cat_push);
    assert_eq!(code_cat_push, 405);
    let qq_app = db
        .list_apps(true)
        .unwrap()
        .into_iter()
        .find(|a| a.app_key == "android:com.tencent.qqmusic")
        .unwrap();
    assert_ne!(qq_app.category_name, "通勤听歌");

    // Unauthorized request declaring 16 MB Content-Length MUST return 401 immediately without reading body
    {
        use std::io::{Read, Write};
        use std::net::TcpStream;
        use std::time::Duration;
        let mut s = TcpStream::connect(format!("127.0.0.1:{}", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        s.write_all(
            b"POST /api/v1/sync/push HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 16777216\r\n\r\n",
        )
        .unwrap();
        s.flush().unwrap();
        let mut resp = String::new();
        let _ = s.read_to_string(&mut resp);
        assert!(
            resp.starts_with("HTTP/1.1 401"),
            "expected immediate 401, got: {}",
            resp
        );
    }

    server.shutdown();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_cross_device_cover_deduplication() {
    use base64::Engine;
    use timetrace_lib::media_covers;
    use timetrace_lib::models::{
        SyncAppItem, SyncDeviceMeta, SyncMediaPlayItem, SyncPayload,
    };

    let dir = temp_db_dir("cover_dedup");
    let db = Database::open(dir.clone()).unwrap();
    let covers_dir = media_covers::media_covers_dir(&dir);

    // PC saves a PNG cover (>= 2 KiB dummy padded valid PNG header)
    let mut png_bytes = minimal_valid_png_bytes();
    png_bytes.resize(3000, 0x01);
    let png_key = media_covers::save_cover_bytes(&dir, &png_bytes)
        .unwrap()
        .unwrap();
    assert!(png_key.ends_with(".png"));

    let (pc_app, _) = db
        .upsert_app("qqmusic.exe", "QQMusic.exe", "QQMusic", None, None, 1000)
        .unwrap();
    db.insert_media_play(
        Some(pc_app),
        "qqmusic.exe",
        "晴天",
        "周杰伦",
        "叶惠美",
        Some(&png_key),
        1000,
        1200,
    )
    .unwrap();

    // Android syncs exact same album/song with a different JPG cover
    let mut jpg_bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F'];
    jpg_bytes.resize(2500, 0x42);
    let jpg_key = format!("{}.jpg", media_covers::compute_content_hash_hex(&jpg_bytes));
    let jpg_b64 = base64::engine::general_purpose::STANDARD.encode(&jpg_bytes);

    let mut covers = std::collections::HashMap::new();
    covers.insert(jpg_key.clone(), jpg_b64);

    let payload = SyncPayload {
        protocol_version: 1,
        device: SyncDeviceMeta {
            id: "android-dedup-1".to_string(),
            name: "Xiaomi 14".to_string(),
            platform: "android".to_string(),
            model: "23127PN0CC".to_string(),
        },
        apps: vec![SyncAppItem {
            app_key: "android:com.tencent.qqmusic".to_string(),
            package_name: "com.tencent.qqmusic".to_string(),
            display_name: "QQ音乐".to_string(),
            icon_base64: None,
        }],
        usage_segments: vec![],
        media_plays: vec![SyncMediaPlayItem {
            remote_uid: "m-dedup-1".to_string(),
            app_key: "android:com.tencent.qqmusic".to_string(),
            source_app_id: "com.tencent.qqmusic".to_string(),
            title: "晴天".to_string(),
            artist: "周杰伦".to_string(),
            album: "叶惠美".to_string(),
            cover_hash: Some(jpg_key.clone()),
            start_ts: 2000,
            end_ts: 2200,
            also_record_audio_segment: Some(true),
        }],
        covers,
    };

    db.import_device_sync_payload(&payload).unwrap();

    // Both PC and Android rows must now point to the single canonical cover hash
    let plays = db.query_media_plays(None, None, None).unwrap();
    assert_eq!(plays.len(), 2);
    assert_eq!(plays[0].cover_hash, plays[1].cover_hash);
    assert!(plays[0].cover_hash.is_some());

    // Only 1 physical cover file should remain on disk
    let remaining: Vec<_> = fs::read_dir(&covers_dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(remaining.len(), 1, "expected 1 cover file, got {:?}", remaining);

    // Device-scoped list_apps_for_device isolation
    let pc_apps = db.list_apps_for_device(true, Some("local")).unwrap();
    assert_eq!(pc_apps.len(), 1);
    assert_eq!(pc_apps[0].app_key, "qqmusic.exe");
    let phone_apps = db.list_apps_for_device(true, Some("android-dedup-1")).unwrap();
    assert_eq!(phone_apps.len(), 1);
    assert_eq!(phone_apps[0].app_key, "android:com.tencent.qqmusic");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_per_platform_isolated_categories_and_home_merge() {
    use timetrace_lib::models::{
        SyncAppItem, SyncDeviceMeta, SyncPayload, SyncUsageSegmentItem,
    };

    let dir = temp_db_dir("platform_cats");
    let db = Database::open(dir.clone()).unwrap();

    let (pc_app, _) = db
        .upsert_app("qqmusic.exe", "QQMusic.exe", "QQMusic", None, None, 1000)
        .unwrap();
    db.insert_segment(pc_app, 1000, 1600).unwrap();

    let payload = SyncPayload {
        protocol_version: 1,
        device: SyncDeviceMeta {
            id: "android-iso-1".to_string(),
            name: "Xiaomi 14".to_string(),
            platform: "android".to_string(),
            model: "23127PN0CC".to_string(),
        },
        apps: vec![SyncAppItem {
            app_key: "android:com.tencent.qqmusic".to_string(),
            package_name: "com.tencent.qqmusic".to_string(),
            display_name: "QQ音乐".to_string(),
            icon_base64: None,
        }],
        usage_segments: vec![SyncUsageSegmentItem {
            remote_uid: "u-iso-1".to_string(),
            app_key: "android:com.tencent.qqmusic".to_string(),
            start_ts: 1000,
            end_ts: 1300,
        }],
        media_plays: vec![],
        covers: std::collections::HashMap::new(),
    };
    db.import_device_sync_payload(&payload).unwrap();

    let pc_music = db
        .create_category_for_platform("音乐", "#EC4899", "windows")
        .unwrap();
    assert_eq!(pc_music.platform, "windows");

    // Android already has seeded starter "音乐"
    let android_cats = db.list_categories_for_device(Some("android-iso-1")).unwrap();
    assert!(android_cats.iter().all(|c| c.platform == "android"));
    let android_music = android_cats
        .iter()
        .find(|c| c.name == "音乐")
        .unwrap()
        .clone();
    assert_ne!(pc_music.id, android_music.id);

    let phone_app_id = db.find_app_id_by_key("android:com.tencent.qqmusic").unwrap().unwrap();
    db.assign_app_category(&[pc_app], pc_music.id).unwrap();
    db.assign_app_category(&[phone_app_id], android_music.id).unwrap();

    // Sync snapshot returns ONLY android categories
    let snap = db.get_sync_categories_snapshot().unwrap();
    let win_only_names: Vec<_> = db
        .list_categories_for_device(Some("local"))
        .unwrap()
        .into_iter()
        .filter(|c| c.name == "工作/开发")
        .collect();
    assert_eq!(win_only_names.len(), 1);
    assert!(!snap.categories.iter().any(|c| c.name == "工作/开发"));

    // Home stats in "all" mode merge same-named "音乐" across PC + phone (600 + 300 = 900)
    let all_stats = db.get_home_stats_for_device(0, 5000, None).unwrap();
    let music_slices: Vec<_> = all_stats
        .by_category
        .iter()
        .filter(|c| c.name == "音乐")
        .collect();
    assert_eq!(music_slices.len(), 1);
    assert_eq!(music_slices[0].duration_seconds, 900);
    assert!(music_slices[0].merged_category_ids.contains(&pc_music.id));
    assert!(music_slices[0].merged_category_ids.contains(&android_music.id));

    // Deleting Android "音乐" must NOT affect Windows "音乐" or PC app
    db.delete_category(android_music.id).unwrap();
    let pc_app_after = db
        .list_apps_for_device(true, Some("local"))
        .unwrap()
        .into_iter()
        .find(|a| a.id == pc_app)
        .unwrap();
    assert_eq!(pc_app_after.category_id, pc_music.id);
    assert_eq!(pc_app_after.category_name, "音乐");
    let phone_app_after = db
        .list_apps_for_device(true, Some("android-iso-1"))
        .unwrap()
        .into_iter()
        .find(|a| a.id == phone_app_id)
        .unwrap();
    assert_eq!(phone_app_after.category_name, "未分类");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_lan_sync_auto_start_setting_and_udp_discovery() {
    use std::net::UdpSocket;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;
    use timetrace_lib::sync_server::{
        spawn_discovery_responder, DISCOVERY_PROBE_MAGIC, DISCOVERY_REPLY_MAGIC,
    };

    let dir = temp_db_dir("udp_discovery");
    let db = Database::open(dir.clone()).unwrap();

    assert!(!db.get_lan_sync_auto_start().unwrap());
    db.set_lan_sync_auto_start(true).unwrap();
    assert!(db.get_lan_sync_auto_start().unwrap());
    db.set_lan_sync_auto_start(false).unwrap();
    assert!(!db.get_lan_sync_auto_start().unwrap());

    let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
    let udp_port = sock.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let handle = spawn_discovery_responder(sock, 47832, Arc::clone(&stop)).unwrap();

    let client = UdpSocket::bind("127.0.0.1:0").unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    client
        .send_to(DISCOVERY_PROBE_MAGIC.as_bytes(), ("127.0.0.1", udp_port))
        .unwrap();

    let mut buf = [0u8; 1024];
    let (n, _) = client.recv_from(&mut buf).unwrap();
    let reply = std::str::from_utf8(&buf[..n]).unwrap();
    assert!(reply.contains(DISCOVERY_REPLY_MAGIC));
    assert!(reply.contains("\"protocolVersion\":1"));
    assert!(reply.contains("\"port\":47832"));
    assert!(!reply.contains("token"));

    stop.store(true, Ordering::Relaxed);
    let _ = handle.join();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_device_scoped_delete_and_reassign_range_and_csv_device_column() {
    let dir = temp_db_dir("device_scoped_ops");
    let db = Database::open(dir.clone()).unwrap();

    let (pc_app1, _) = db
        .upsert_app("code.exe", "code.exe", "VS Code", None, None, 1000)
        .unwrap();
    let (pc_app2, _) = db
        .upsert_app("chrome.exe", "chrome.exe", "Chrome", None, None, 1000)
        .unwrap();
    db.insert_segment(pc_app1, 1000, 2000).unwrap();

    let payload = sample_xiaomi_sync_payload("", "");
    db.import_device_sync_payload(&payload).unwrap();

    // Reassign only local PC segments in [1000, 2000]
    let reassign_res = db
        .reassign_range_for_device(1000, 2000, pc_app2, None, Some("local"))
        .unwrap();
    assert_eq!(reassign_res.affected_segments, 1);

    let phone_segs_after_reassign = db
        .get_timeline_segments_for_device(0, 5000, Some("android-xiaomi-1"))
        .unwrap();
    assert_eq!(phone_segs_after_reassign.len(), 2);
    assert_eq!(phone_segs_after_reassign[0].app_key, "android:com.tencent.qqmusic");

    // Delete only local PC segments in [1000, 2000]
    let del_res = db
        .execute_delete_range_for_device(1000, 2000, None, Some("local"))
        .unwrap();
    assert_eq!(del_res.deleted_segments, 1);

    let pc_after_del = db
        .get_timeline_segments_for_device(0, 5000, Some("local"))
        .unwrap();
    assert!(pc_after_del.is_empty());

    let phone_after_del = db
        .get_timeline_segments_for_device(0, 5000, Some("android-xiaomi-1"))
        .unwrap();
    assert_eq!(phone_after_del.len(), 2);

    // Export CSV and verify 设备 column contains Xiaomi 14
    let csv_path = dir.join("export.csv");
    let count = db.export_csv(&csv_path, None, None).unwrap();
    assert_eq!(count, 2);
    let csv_text = fs::read_to_string(&csv_path).unwrap();
    assert!(csv_text.contains("设备"));
    assert!(csv_text.contains("Xiaomi 14"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_p0_security_and_migration_regressions() {
    use std::net::IpAddr;
    use timetrace_lib::bootstrap;
    use timetrace_lib::models::{ConflictMode, MigrateMode};
    use timetrace_lib::plugins;
    use timetrace_lib::sync_server;

    // P0-3: peer IP allowlist
    let allowed = [
        "127.0.0.1",
        "10.0.0.5",
        "172.16.0.1",
        "172.31.255.254",
        "192.168.31.10",
        "169.254.1.2",
        "::1",
        "fd00::1",
        "fe80::1",
        "::ffff:192.168.1.5",
    ];
    for s in allowed {
        let ip: IpAddr = s.parse().unwrap();
        assert!(sync_server::is_allowed_sync_peer_ip(ip), "should allow {}", s);
    }
    let denied = [
        "8.8.8.8",
        "1.1.1.1",
        "172.32.0.1",
        "2001:4860:4860::8888",
        "::ffff:8.8.8.8",
    ];
    for s in denied {
        let ip: IpAddr = s.parse().unwrap();
        assert!(!sync_server::is_allowed_sync_peer_ip(ip), "should deny {}", s);
    }

    // P0-2: bootstrap.json preserved when custom data_dir is unavailable
    let boot_dir = temp_db_dir("p0_bootstrap_preserve");
    fs::create_dir_all(&boot_dir).unwrap();
    let blocker_file = boot_dir.join("not_a_dir");
    fs::write(&blocker_file, "x").unwrap();
    let impossible_dir = blocker_file.join("child");
    let cfg_path = boot_dir.join("bootstrap.json");
    let original_cfg = serde_json::json!({ "data_dir": impossible_dir.to_string_lossy() }).to_string();
    fs::write(&cfg_path, &original_cfg).unwrap();
    assert!(bootstrap::resolve_data_dir_with_default(&boot_dir).is_err());
    assert_eq!(fs::read_to_string(&cfg_path).unwrap(), original_cfg);
    let _ = fs::remove_dir_all(&boot_dir);

    // P0-2: migrate_data_dir recursively copies plugins, plugin_data, media_covers, backups
    let src_dir = temp_db_dir("p0_migrate_src");
    let dst_dir = temp_db_dir("p0_migrate_dst");
    let _ = fs::remove_dir_all(&dst_dir);
    let db = Database::open(src_dir.clone()).unwrap();
    fs::create_dir_all(src_dir.join("plugins/sample/sub")).unwrap();
    fs::write(src_dir.join("plugins/sample/sub/a.js"), "console.log(1);").unwrap();
    fs::create_dir_all(src_dir.join("plugin_data")).unwrap();
    fs::write(src_dir.join("plugin_data/sample.json"), "{\"ok\":true}").unwrap();
    fs::create_dir_all(src_dir.join("media_covers")).unwrap();
    fs::write(src_dir.join("media_covers/c.bin"), "cover").unwrap();
    fs::create_dir_all(src_dir.join("backups")).unwrap();
    fs::write(src_dir.join("backups/b.db"), "backup").unwrap();

    // Reject migrating into a subdirectory of current data_dir
    let mig_boot_dir = temp_db_dir("p0_migrate_boot");
    assert!(db
        .migrate_data_dir_with_bootstrap_dir(
            src_dir.join("nested"),
            MigrateMode::Move,
            Some(&mig_boot_dir),
        )
        .is_err());

    db.migrate_data_dir_with_bootstrap_dir(
        dst_dir.clone(),
        MigrateMode::Move,
        Some(&mig_boot_dir),
    )
    .unwrap();
    let _ = fs::remove_dir_all(&mig_boot_dir);
    assert!(dst_dir.join("plugins/sample/sub/a.js").is_file());
    assert!(dst_dir.join("plugin_data/sample.json").is_file());
    assert!(dst_dir.join("media_covers/c.bin").is_file());
    assert!(dst_dir.join("backups/b.db").is_file());

    // P0-4: CSPRNG 64-char hex sync tokens are distinct on reset
    let t1 = db.get_or_create_sync_token().unwrap();
    assert_eq!(t1.len(), 64);
    assert!(t1.chars().all(|c| c.is_ascii_hexdigit()));
    let t2 = db.reset_sync_token().unwrap();
    assert_eq!(t2.len(), 64);
    assert_ne!(t1, t2);

    // P0-5: DB-layer platform isolation guards
    let (pc_app, _) = db.upsert_app("code.exe", "code.exe", "VS Code", None, None, 1000).unwrap();
    db.insert_segment(pc_app, 1000, 1500).unwrap();
    let payload = sample_xiaomi_sync_payload("", "");
    db.import_device_sync_payload(&payload).unwrap();
    let android_app = db.find_app_id_by_key("android:com.tencent.qqmusic").unwrap().unwrap();
    let android_cat = db.list_categories_for_device(Some("android-xiaomi-1")).unwrap()[0].id;
    let pc_cat = db.list_categories_for_device(Some("local")).unwrap()[0].id;

    assert!(db.assign_app_category(&[pc_app], android_cat).is_err());
    assert!(db.assign_app_category(&[android_app], pc_cat).is_err());
    assert!(db.create_custom_app("跨端非法", android_cat, None, None, None).is_err());
    assert!(db.add_manual_segment(android_app, 2000, 2500, None, ConflictMode::FillGaps).is_err());
    let pc_segs = db.get_timeline_segments_for_device(0, 5000, Some("local")).unwrap();
    assert!(db.reassign_segment(pc_segs[0].id, android_app).is_err());
    assert!(db.reassign_range_for_device(1000, 1500, android_app, None, Some("local")).is_err());

    // P0-10 & P0-11: plugin external resource stripping & builtin version auto-upgrade
    let plug_dir = temp_db_dir("p0_plugins_sec");
    let no_net = plug_dir.join("plugins/no-net");
    fs::create_dir_all(&no_net).unwrap();
    fs::write(
        no_net.join("manifest.json"),
        r#"{"id":"no-net","name":"NoNet","version":"1.0.0","entry":"index.html","permissions":[]}"#,
    )
    .unwrap();
    fs::write(
        no_net.join("index.html"),
        r#"<html><head><link rel="stylesheet" href="https://evil.example/a.css"><script src="https://evil.example/a.js"></script></head><body>ok</body></html>"#,
    )
    .unwrap();
    let bundle_no_net = plugins::load_plugin_bundle(&plug_dir, "no-net").unwrap();
    assert!(!bundle_no_net.html.contains("evil.example"));

    let with_net = plug_dir.join("plugins/with-net");
    fs::create_dir_all(&with_net).unwrap();
    fs::write(
        with_net.join("manifest.json"),
        r#"{"id":"with-net","name":"WithNet","version":"1.0.0","entry":"index.html","permissions":["network"]}"#,
    )
    .unwrap();
    fs::write(
        with_net.join("index.html"),
        r#"<html><head><link rel="stylesheet" href="https://ok.example/a.css"><script src="https://ok.example/a.js"></script></head><body>ok</body></html>"#,
    )
    .unwrap();
    let bundle_with_net = plugins::load_plugin_bundle(&plug_dir, "with-net").unwrap();
    assert!(bundle_with_net.html.contains("ok.example/a.css"));
    assert!(bundle_with_net.html.contains("ok.example/a.js"));

    // Built-in music-stats auto-upgrades 1.2.0 -> 1.3.2 with media:write while keeping plugin_data
    let ms_dir = plug_dir.join("plugins/music-stats");
    fs::create_dir_all(&ms_dir).unwrap();
    fs::write(
        ms_dir.join("manifest.json"),
        r#"{"id":"music-stats","name":"音乐时间统计","version":"1.2.0","entry":"index.html","permissions":["media:read"]}"#,
    )
    .unwrap();
    fs::create_dir_all(plug_dir.join("plugin_data")).unwrap();
    fs::write(plug_dir.join("plugin_data/music-stats.json"), r#"{"keep":true}"#).unwrap();

    let upgraded = plugins::sync_outdated_builtin_plugins(&plug_dir);
    assert!(upgraded.contains(&"music-stats".to_string()));
    let ms_manifest = fs::read_to_string(ms_dir.join("manifest.json")).unwrap();
    assert!(ms_manifest.contains("\"1.3.2\""));
    assert!(ms_manifest.contains("\"media:write\""));
    assert_eq!(
        fs::read_to_string(plug_dir.join("plugin_data/music-stats.json")).unwrap(),
        r#"{"keep":true}"#
    );

    // P1-F7: user-modified built-in plugin with matching baseline marker must NOT be auto-overwritten
    let mod_dir = temp_db_dir("p1_plugin_protect");
    plugins::install_builtin_template(&mod_dir, "game-stats", true).unwrap();
    let gs_dir = mod_dir.join("plugins/game-stats");
    let gs_old_manifest = fs::read_to_string(gs_dir.join("manifest.json"))
        .unwrap()
        .replace("\"1.1.1\"", "\"1.0.0\"");
    fs::write(gs_dir.join("manifest.json"), &gs_old_manifest).unwrap();
    let gs_marker = fs::read_to_string(gs_dir.join(".builtin-hashes.json"))
        .unwrap()
        .replace("\"1.1.1\"", "\"1.0.0\"");
    fs::write(gs_dir.join(".builtin-hashes.json"), &gs_marker).unwrap();
    fs::write(gs_dir.join("main.js"), "// user custom edit").unwrap();
    assert!(plugins::sync_outdated_builtin_plugins(&mod_dir).is_empty());
    assert_eq!(
        fs::read_to_string(gs_dir.join("main.js")).unwrap(),
        "// user custom edit"
    );
    let _ = fs::remove_dir_all(&mod_dir);

    // P1-R7: deleted remote segment tombstone prevents resurrection on re-sync
    let tomb_dir = temp_db_dir("p1_tombstone");
    let tomb_db = Database::open(tomb_dir.clone()).unwrap();
    let tomb_payload = sample_xiaomi_sync_payload("", "");
    let r_first = tomb_db.import_device_sync_payload(&tomb_payload).unwrap();
    assert_eq!(r_first.inserted_usage_segments, 2);
    let remote_segs = tomb_db
        .get_timeline_segments_for_device(0, 5000, Some("android-xiaomi-1"))
        .unwrap();
    tomb_db.delete_single_segment(remote_segs[0].id).unwrap();
    let r_resync = tomb_db.import_device_sync_payload(&tomb_payload).unwrap();
    assert_eq!(r_resync.inserted_usage_segments, 0);
    assert_eq!(
        tomb_db
            .get_timeline_segments_for_device(0, 5000, Some("android-xiaomi-1"))
            .unwrap()
            .len(),
        1
    );

    // P1-R5: export_sqlite_backup and export_csv reject overwriting live DB
    assert!(tomb_db
        .export_sqlite_backup(&tomb_dir.join("timetrace.db"))
        .is_err());
    assert!(tomb_db.export_csv(&tomb_dir.join("timetrace.db"), None, None).is_err());

    // P1-A5: corrupted >128 KiB PNG is rejected by save_cover_bytes
    let mut bad_png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    bad_png.resize(140 * 1024, 0xAA);
    assert_eq!(
        timetrace_lib::media_covers::save_cover_bytes(&tomb_dir, &bad_png).unwrap(),
        None
    );
    let _ = fs::remove_dir_all(&tomb_dir);

    let _ = fs::remove_dir_all(&src_dir);
    let _ = fs::remove_dir_all(&dst_dir);
    let _ = fs::remove_dir_all(&plug_dir);
}

#[test]
fn test_p2_wal_read_write_separation_and_indexes() {
    use rusqlite::Connection;
    use std::sync::Arc;
    use std::thread;
    use timetrace_lib::models::MigrateMode;

    let dir = temp_db_dir("p2_wal_sep");
    let mig_dir = temp_db_dir("p2_wal_sep_mig");
    let _ = fs::remove_dir_all(&mig_dir);
    let db = Arc::new(Database::open(dir.clone()).unwrap());

    // Verify normalized partial indexes on media_plays exist
    let conn = Connection::open(dir.join("timetrace.db")).unwrap();
    for idx_name in [
        "idx_media_plays_album_artist_norm",
        "idx_media_plays_title_artist_norm",
        "idx_media_plays_cover_hash",
    ] {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = ?1",
                [idx_name],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "missing index {}", idx_name);
    }
    drop(conn);

    // Concurrent writes and reads across threads using separate write/read connections
    let (app_id, _) = db
        .upsert_app("walapp.exe", "walapp.exe", "WalApp", None, None, 1000)
        .unwrap();
    let writer_db = Arc::clone(&db);
    let writer = thread::spawn(move || {
        for i in 0..40i64 {
            writer_db
                .insert_segment(app_id, 1000 + i * 10, 1005 + i * 10)
                .unwrap();
        }
    });
    let reader_db = Arc::clone(&db);
    let reader = thread::spawn(move || {
        for _ in 0..40 {
            let _ = reader_db.get_home_stats(0, 10_000).unwrap();
            let _ = reader_db.list_apps(true).unwrap();
            let _ = reader_db.list_categories().unwrap();
        }
    });
    writer.join().unwrap();
    reader.join().unwrap();
    assert_eq!(db.get_home_stats(0, 10_000).unwrap().total_seconds, 200);

    // Backup export, restore, and migrate must cleanly reset read_conn
    let backup_path = dir.join("manual_export.db");
    db.export_sqlite_backup(&backup_path).unwrap();
    let snap = db.create_manual_backup(2000).unwrap();
    db.insert_segment(app_id, 5000, 5100).unwrap();
    assert_eq!(db.get_home_stats(0, 10_000).unwrap().total_seconds, 300);

    db.restore_from_backup(&snap.file_name).unwrap();
    assert_eq!(db.get_home_stats(0, 10_000).unwrap().total_seconds, 200);

    let boot_dir = temp_db_dir("p2_wal_sep_boot");
    db.migrate_data_dir_with_bootstrap_dir(mig_dir.clone(), MigrateMode::Move, Some(&boot_dir))
        .unwrap();
    assert_eq!(db.get_home_stats(0, 10_000).unwrap().total_seconds, 200);
    assert_eq!(db.data_dir(), mig_dir);

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&mig_dir);
    let _ = fs::remove_dir_all(&boot_dir);
}

#[test]
fn test_p2_multi_device_now_playing_slots() {
    use base64::Engine;
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::Arc;
    use timetrace_lib::sync_server::LanSyncController;

    fn http_call(
        port: u16,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: &str,
    ) -> (u16, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let auth = token
            .map(|t| format!("Authorization: Bearer {}\r\n", t))
            .unwrap_or_default();
        let req = format!(
            "{} {} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            method,
            path,
            port,
            auth,
            body.as_bytes().len(),
            body
        );
        stream.write_all(req.as_bytes()).unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).unwrap();
        let status = resp
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse::<u16>()
            .unwrap();
        let resp_body = resp.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
        (status, resp_body.to_string())
    }

    let dir = temp_db_dir("p2_np_slots");
    let db = Arc::new(Database::open(dir.clone()).unwrap());
    let token = db.get_or_create_sync_token().unwrap();
    let server = LanSyncController::new(Arc::clone(&db));
    let port = server.start_bound_for_test("127.0.0.1:0").unwrap();

    // Two distinct valid minimal PNGs (1x1 red / 1x1 blue)
    let png_a: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8,
        0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let png_b: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x60,
        0x60, 0xF8, 0xFF, 0x00, 0x03, 0x01, 0x01, 0xFF, 0x6D, 0x29, 0x9E, 0x94, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let b64_a = base64::engine::general_purpose::STANDARD.encode(&png_a);
    let b64_b = base64::engine::general_purpose::STANDARD.encode(&png_b);

    let body_a = serde_json::json!({
        "deviceId": "phone-a",
        "deviceName": "Phone A",
        "packageName": "com.tencent.qqmusic",
        "appName": "QQ音乐",
        "title": "Song A",
        "artist": "Artist A",
        "album": "Album A",
        "isPlaying": true,
        "coverBase64": b64_a,
        "startedAtTs": 1700000001
    })
    .to_string();
    let body_b = serde_json::json!({
        "deviceId": "phone-b",
        "deviceName": "Phone B",
        "packageName": "com.spotify.music",
        "appName": "Spotify",
        "title": "Song B",
        "artist": "Artist B",
        "album": "Album B",
        "isPlaying": true,
        "coverBase64": b64_b,
        "startedAtTs": 1700000002
    })
    .to_string();

    let (code_a, _) = http_call(port, "POST", "/api/v1/now-playing", Some(&token), &body_a);
    let (code_b, _) = http_call(port, "POST", "/api/v1/now-playing", Some(&token), &body_b);
    assert_eq!(code_a, 200);
    assert_eq!(code_b, 200);

    // Both devices must coexist in their own slots
    assert_eq!(
        server.current_remote_now_playing(Some("phone-a")).unwrap().title,
        "Song A"
    );
    assert_eq!(
        server.current_remote_now_playing(Some("phone-b")).unwrap().title,
        "Song B"
    );
    assert_eq!(server.active_cover_hashes().len(), 2);

    // Stopping device B leaves device A active as the fallback "latest" now-playing
    let stop_b = serde_json::json!({
        "deviceId": "phone-b",
        "packageName": "com.spotify.music",
        "isPlaying": false
    })
    .to_string();
    let (code_stop, _) = http_call(port, "POST", "/api/v1/now-playing", Some(&token), &stop_b);
    assert_eq!(code_stop, 200);
    assert!(server.current_remote_now_playing(Some("phone-b")).is_none());
    assert_eq!(
        server.current_remote_now_playing(None).unwrap().device_id.as_deref(),
        Some("phone-a")
    );
    assert_eq!(server.active_cover_hashes().len(), 1);

    server.shutdown();
    let _ = fs::remove_dir_all(&dir);
}
