use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use timetrace_lib::db::{Database, UNCATEGORIZED_NAME};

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
