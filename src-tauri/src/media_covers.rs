use base64::Engine;
use image::GenericImageView;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

pub const MEDIA_COVERS_DIR_NAME: &str = "media_covers";
pub const ORPHAN_GRACE_SECS: u64 = 600;
const MAX_RAW_COVER_BYTES: usize = 4 * 1024 * 1024;
const MAX_STORED_COVER_BYTES: usize = 1024 * 1024;
const PNG_RESIZE_TRIGGER_BYTES: usize = 128 * 1024;
const MAX_PNG_DIM: u32 = 300;
const MAX_COVERS_PER_BATCH: usize = 200;

pub fn media_covers_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(MEDIA_COVERS_DIR_NAME)
}

/// Detect image format `(extension, mime_type)` strictly via magic bytes.
pub fn detect_image_format(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        return Some(("png", "image/png"));
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some(("jpg", "image/jpeg"));
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("webp", "image/webp"));
    }
    if bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        return Some(("gif", "image/gif"));
    }
    if bytes.len() >= 2 && &bytes[..2] == b"BM" {
        return Some(("bmp", "image/bmp"));
    }
    None
}

/// Strictly validate cover keys (`<32 lowercase hex>.<ext>`) to prevent path traversal.
pub fn validate_cover_key(key: &str) -> bool {
    let Some((stem, ext)) = key.split_once('.') else {
        return false;
    };
    if ext.contains('.') || stem.len() != 32 {
        return false;
    }
    if !matches!(ext, "jpg" | "png" | "webp" | "gif" | "bmp") {
        return false;
    }
    stem.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Compute a deterministic 128-bit lowercase hex content hash (dual seeded FNV-1a-64).
pub fn compute_content_hash_hex(bytes: &[u8]) -> String {
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x84222325cbf29ce4;
    for (i, &b) in bytes.iter().enumerate() {
        h1 ^= b as u64;
        h1 = h1.wrapping_mul(0x00000100000001b3);
        h2 ^= b as u64 ^ (i as u64 & 0xff);
        h2 = h2.wrapping_mul(0x00000100000001b3);
    }
    format!("{:016x}{:016x}", h1, h2)
}

fn prepare_cover_bytes(raw_bytes: &[u8]) -> Option<(&'static str, &'static str, Vec<u8>)> {
    if raw_bytes.is_empty() || raw_bytes.len() > MAX_RAW_COVER_BYTES {
        return None;
    }
    let (ext, mime) = detect_image_format(raw_bytes)?;

    // Only PNG decoding/resizing is compiled into the offline `image` crate.
    if ext == "png" && raw_bytes.len() > PNG_RESIZE_TRIGGER_BYTES {
        let img = image::load_from_memory_with_format(raw_bytes, image::ImageFormat::Png).ok()?;
        let (w, h) = img.dimensions();
        if w > MAX_PNG_DIM || h > MAX_PNG_DIM {
            let resized = img.thumbnail(MAX_PNG_DIM, MAX_PNG_DIM);
            let mut buf = Cursor::new(Vec::new());
            resized.write_to(&mut buf, image::ImageFormat::Png).ok()?;
            let out = buf.into_inner();
            if out.len() <= MAX_STORED_COVER_BYTES {
                return Some((ext, mime, out));
            }
            return None;
        }
    }

    if raw_bytes.len() > MAX_STORED_COVER_BYTES {
        return None;
    }
    Some((ext, mime, raw_bytes.to_vec()))
}

/// Convert raw cover image bytes into a `data:<mime>;base64,...` URI for immediate display.
pub fn bytes_to_data_url(raw_bytes: &[u8]) -> Option<String> {
    let (_ext, mime, bytes) = prepare_cover_bytes(raw_bytes)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    Some(format!("data:{};base64,{}", mime, b64))
}

/// Persist cover bytes deduplicated by content hash into `data_dir/media_covers/`.
/// Returns `Ok(Some("<hash>.<ext>"))` on success, `Ok(None)` if unsupported or oversized.
pub fn save_cover_bytes(data_dir: &Path, raw_bytes: &[u8]) -> Result<Option<String>, String> {
    let Some((ext, _mime, final_bytes)) = prepare_cover_bytes(raw_bytes) else {
        return Ok(None);
    };
    let hash = compute_content_hash_hex(&final_bytes);
    let key = format!("{}.{}", hash, ext);

    let dir = media_covers_dir(data_dir);
    fs::create_dir_all(&dir).map_err(|e| format!("创建封面目录失败: {}", e))?;

    let path = dir.join(&key);
    if !path.exists() {
        fs::write(&path, &final_bytes).map_err(|e| format!("写入专辑封面失败: {}", e))?;
    }
    Ok(Some(key))
}

/// Read a single stored cover key as a `data:<mime>;base64,...` URI.
pub fn load_cover_data_url(data_dir: &Path, key: &str) -> Option<String> {
    if !validate_cover_key(key) {
        return None;
    }
    let path = media_covers_dir(data_dir).join(key);
    let bytes = fs::read(&path).ok()?;
    let (_ext, mime) = detect_image_format(&bytes)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    Some(format!("data:{};base64,{}", mime, b64))
}

/// Batch load up to 200 deduplicated cover keys as `key -> data:<mime>;base64,...`.
pub fn load_covers_as_data_urls(data_dir: &Path, keys: &[String]) -> HashMap<String, String> {
    let mut result = HashMap::new();
    let mut seen = HashSet::new();
    for key in keys {
        if seen.len() >= MAX_COVERS_PER_BATCH {
            break;
        }
        let trimmed = key.trim();
        if !validate_cover_key(trimmed) || !seen.insert(trimmed.to_string()) {
            continue;
        }
        if let Some(data_url) = load_cover_data_url(data_dir, trimmed) {
            result.insert(trimmed.to_string(), data_url);
        }
    }
    result
}

/// List cover files in `data_dir/media_covers/` whose validated filename is not in `referenced_hashes`.
pub fn find_orphan_covers(
    data_dir: &Path,
    referenced_hashes: &HashSet<String>,
) -> Vec<(PathBuf, u64)> {
    let empty = HashSet::new();
    find_orphan_covers_with_grace(data_dir, referenced_hashes, &empty, 0)
}

/// List orphan covers respecting a modification-time grace period unless explicitly unlinked.
pub fn find_orphan_covers_with_grace(
    data_dir: &Path,
    referenced_hashes: &HashSet<String>,
    explicitly_unlinked: &HashSet<String>,
    grace_secs: u64,
) -> Vec<(PathBuf, u64)> {
    let dir = media_covers_dir(data_dir);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let now = std::time::SystemTime::now();
    let grace = std::time::Duration::from_secs(grace_secs);
    let mut orphans = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(|s| s.to_string()) else {
            continue;
        };
        if !validate_cover_key(&name) {
            continue;
        }
        if referenced_hashes.contains(&name) {
            continue;
        }
        let meta = entry.metadata().ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let eligible = explicitly_unlinked.contains(&name)
            || grace_secs == 0
            || meta
                .and_then(|m| m.modified().ok())
                .and_then(|mtime| now.duration_since(mtime).ok())
                .map(|age| age >= grace)
                .unwrap_or(false);
        if eligible {
            orphans.push((path, size));
        }
    }
    orphans
}

/// Physically delete orphan cover files not present in `referenced_hashes`.
/// Returns `(deleted_count, reclaimed_bytes)`.
pub fn delete_orphan_covers(
    data_dir: &Path,
    referenced_hashes: &HashSet<String>,
) -> (usize, u64) {
    let empty = HashSet::new();
    delete_orphan_covers_with_grace(data_dir, referenced_hashes, &empty, 0)
}

/// Delete orphan covers respecting a modification-time grace period unless explicitly unlinked.
pub fn delete_orphan_covers_with_grace(
    data_dir: &Path,
    referenced_hashes: &HashSet<String>,
    explicitly_unlinked: &HashSet<String>,
    grace_secs: u64,
) -> (usize, u64) {
    let orphans =
        find_orphan_covers_with_grace(data_dir, referenced_hashes, explicitly_unlinked, grace_secs);
    let mut deleted = 0usize;
    let mut reclaimed = 0u64;
    for (path, size) in orphans {
        if fs::remove_file(&path).is_ok() {
            deleted += 1;
            reclaimed += size;
        }
    }
    (deleted, reclaimed)
}
