use crate::models::{BuiltinPluginTemplate, PluginBundle, PluginInfo};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const PLUGINS_DIR_NAME: &str = "plugins";
pub const PLUGIN_DATA_DIR_NAME: &str = "plugin_data";
const BUILTIN_HASHES_FILE: &str = ".builtin-hashes.json";
const MAX_STORAGE_BYTES: usize = 2 * 1024 * 1024; // 2 MB

#[derive(Debug, Serialize, Deserialize)]
struct BuiltinHashesMarker {
    version: String,
    hashes: HashMap<String, String>,
}

const ALLOWED_PERMISSIONS: &[&str] = &[
    "categories:read",
    "apps:read",
    "stats:read",
    "segments:read",
    "audio:read",
    "media:read",
    "media:write",
    "storage",
    "network",
];

const ALLOWED_LIBS: &[&str] = &["echarts"];

const GAME_STATS_MANIFEST: &str = include_str!("../plugin_templates/game-stats/manifest.json");
const GAME_STATS_INDEX_HTML: &str = include_str!("../plugin_templates/game-stats/index.html");
const GAME_STATS_STYLE_CSS: &str = include_str!("../plugin_templates/game-stats/style.css");
const GAME_STATS_MAIN_JS: &str = include_str!("../plugin_templates/game-stats/main.js");

const MUSIC_STATS_MANIFEST: &str = include_str!("../plugin_templates/music-stats/manifest.json");
const MUSIC_STATS_INDEX_HTML: &str = include_str!("../plugin_templates/music-stats/index.html");
const MUSIC_STATS_STYLE_CSS: &str = include_str!("../plugin_templates/music-stats/style.css");
const MUSIC_STATS_MAIN_JS: &str = include_str!("../plugin_templates/music-stats/main.js");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawManifest {
    id: String,
    name: String,
    #[serde(default = "default_version")]
    version: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    author: String,
    #[serde(default = "default_icon")]
    icon: String,
    #[serde(default = "default_entry")]
    entry: String,
    #[serde(default)]
    permissions: Vec<String>,
    #[serde(default)]
    libs: Vec<String>,
}

fn default_version() -> String {
    "1.0.0".to_string()
}

fn default_icon() -> String {
    "puzzle".to_string()
}

fn default_entry() -> String {
    "index.html".to_string()
}

pub fn plugins_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(PLUGINS_DIR_NAME)
}

pub fn plugin_data_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(PLUGIN_DATA_DIR_NAME)
}

pub fn validate_plugin_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 64 {
        return Err("插件 ID 长度必须在 1~64 个字符之间".to_string());
    }
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return Err("插件 ID 不能为空".to_string());
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return Err("插件 ID 必须以小写字母或数字开头".to_string());
    }
    if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') {
        return Err("插件 ID 仅支持小写字母、数字、连字符(-)与下划线(_)".to_string());
    }
    Ok(())
}

fn parse_and_validate_manifest(
    dir: &Path,
    expected_dir_id: &str,
) -> Result<RawManifest, String> {
    let manifest_path = dir.join("manifest.json");
    if !manifest_path.exists() {
        return Err("缺少 manifest.json 文件".to_string());
    }
    let raw_text = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("读取 manifest.json 失败: {}", e))?;
    let mut manifest: RawManifest =
        serde_json::from_str(&raw_text).map_err(|e| format!("manifest.json 解析失败: {}", e))?;

    validate_plugin_id(&manifest.id)?;
    if manifest.id != expected_dir_id {
        return Err(format!(
            "manifest.json 中的 id ({}) 与目录名 ({}) 不一致",
            manifest.id, expected_dir_id
        ));
    }
    if manifest.name.trim().is_empty() {
        return Err("manifest.json 中缺少有效的 name".to_string());
    }
    manifest.name = manifest.name.trim().to_string();
    manifest.entry = manifest.entry.trim().to_string();
    if manifest.entry.is_empty() {
        manifest.entry = default_entry();
    }

    // Filter to known allowlists (preserving order, deduplicated)
    let mut perms = Vec::new();
    for p in manifest.permissions {
        let p_trimmed = p.trim();
        if ALLOWED_PERMISSIONS.contains(&p_trimmed) && !perms.iter().any(|x: &String| x == p_trimmed)
        {
            perms.push(p_trimmed.to_string());
        }
    }
    manifest.permissions = perms;

    let mut libs = Vec::new();
    for l in manifest.libs {
        let l_trimmed = l.trim();
        if ALLOWED_LIBS.contains(&l_trimmed) && !libs.iter().any(|x: &String| x == l_trimmed) {
            libs.push(l_trimmed.to_string());
        }
    }
    manifest.libs = libs;

    Ok(manifest)
}

pub fn list_plugins(
    data_dir: &Path,
    enabled_ids: &HashSet<String>,
) -> Result<Vec<PluginInfo>, String> {
    let root = plugins_dir(data_dir);
    if !root.exists() {
        return Ok(Vec::new());
    }

    let entries = fs::read_dir(&root).map_err(|e| format!("读取 plugins 目录失败: {}", e))?;
    let mut list = Vec::new();

    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().to_string();
        if dir_name.starts_with('.') {
            continue;
        }
        let dir_path_str = path.to_string_lossy().to_string();

        if let Err(err) = validate_plugin_id(&dir_name) {
            list.push(PluginInfo {
                id: dir_name.clone(),
                name: dir_name,
                version: "-".to_string(),
                description: String::new(),
                author: String::new(),
                icon: "puzzle".to_string(),
                entry: "index.html".to_string(),
                permissions: Vec::new(),
                libs: Vec::new(),
                has_network_permission: false,
                enabled: false,
                dir_path: dir_path_str,
                load_error: Some(err),
            });
            continue;
        }

        match parse_and_validate_manifest(&path, &dir_name) {
            Ok(m) => {
                let has_net = m.permissions.iter().any(|p| p == "network");
                let enabled = enabled_ids.contains(&m.id);
                list.push(PluginInfo {
                    id: m.id,
                    name: m.name,
                    version: m.version,
                    description: m.description,
                    author: m.author,
                    icon: m.icon,
                    entry: m.entry,
                    permissions: m.permissions,
                    libs: m.libs,
                    has_network_permission: has_net,
                    enabled,
                    dir_path: dir_path_str,
                    load_error: None,
                });
            }
            Err(err) => {
                list.push(PluginInfo {
                    id: dir_name.clone(),
                    name: dir_name,
                    version: "-".to_string(),
                    description: String::new(),
                    author: String::new(),
                    icon: "puzzle".to_string(),
                    entry: "index.html".to_string(),
                    permissions: Vec::new(),
                    libs: Vec::new(),
                    has_network_permission: false,
                    enabled: false,
                    dir_path: dir_path_str,
                    load_error: Some(err),
                });
            }
        }
    }

    list.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(list)
}

pub fn load_plugin_bundle(data_dir: &Path, plugin_id: &str) -> Result<PluginBundle, String> {
    validate_plugin_id(plugin_id)?;
    let plugin_dir = plugins_dir(data_dir).join(plugin_id);
    if !plugin_dir.is_dir() {
        return Err(format!("插件目录不存在: {}", plugin_id));
    }

    let manifest = parse_and_validate_manifest(&plugin_dir, plugin_id)?;
    let canonical_root =
        fs::canonicalize(&plugin_dir).map_err(|e| format!("解析插件目录路径失败: {}", e))?;

    let entry_path = resolve_safe_local_path(&canonical_root, &canonical_root, &manifest.entry)
        .map_err(|e| format!("入口文件无效 ({}): {}", manifest.entry, e))?;

    let entry_parent = entry_path
        .parent()
        .ok_or_else(|| "无法解析入口文件所在目录".to_string())?
        .to_path_buf();

    let raw_html = fs::read_to_string(&entry_path)
        .map_err(|e| format!("读取入口文件 {} 失败: {}", manifest.entry, e))?;

    let has_network_permission = manifest.permissions.iter().any(|p| p == "network");

    let html_with_css =
        inline_local_stylesheets(&raw_html, &canonical_root, &entry_parent, has_network_permission)?;
    let html_inlined =
        inline_local_scripts(&html_with_css, &canonical_root, &entry_parent, has_network_permission)?;

    Ok(PluginBundle {
        id: manifest.id,
        html: html_inlined,
        permissions: manifest.permissions,
        libs: manifest.libs,
        has_network_permission,
    })
}

fn is_external_http_url(href: &str) -> bool {
    let lower = href.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("//")
}

fn is_external_or_data_url(href: &str) -> bool {
    let lower = href.trim().to_ascii_lowercase();
    is_external_http_url(&lower) || lower.starts_with("data:") || lower.starts_with("blob:")
}

fn strip_query_and_hash(url: &str) -> &str {
    let mut end = url.len();
    if let Some(i) = url.find('?') {
        end = end.min(i);
    }
    if let Some(i) = url.find('#') {
        end = end.min(i);
    }
    &url[..end]
}

fn resolve_safe_local_path(
    canonical_root: &Path,
    base_dir: &Path,
    relative_ref: &str,
) -> Result<PathBuf, String> {
    let cleaned = strip_query_and_hash(relative_ref.trim());
    if cleaned.is_empty() {
        return Err("路径为空".to_string());
    }
    let rel_path = Path::new(cleaned);
    if rel_path.is_absolute() {
        return Err("禁止引用绝对路径文件".to_string());
    }
    let joined = base_dir.join(rel_path);
    let canonical = fs::canonicalize(&joined)
        .map_err(|e| format!("无法访问本地资源 {}: {}", cleaned, e))?;
    if !canonical.starts_with(canonical_root) {
        return Err(format!("禁止越界访问插件目录以外的文件: {}", cleaned));
    }
    if !canonical.is_file() {
        return Err(format!("目标不是文件: {}", cleaned));
    }
    Ok(canonical)
}

fn escape_closing_tag_ci(content: &str, tag_name: &str) -> String {
    let needle = format!("</{}", tag_name.to_ascii_lowercase());
    let replacement = format!("<\\/{}", tag_name.to_ascii_lowercase());
    let lower = content.to_ascii_lowercase();
    let mut out = String::with_capacity(content.len());
    let mut last = 0usize;
    let needle_len = needle.len();

    while let Some(pos) = lower[last..].find(&needle) {
        let abs = last + pos;
        out.push_str(&content[last..abs]);
        out.push_str(&replacement);
        last = abs + needle_len;
    }
    out.push_str(&content[last..]);
    out
}

fn extract_attr_value(tag: &str, attr_name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let target = attr_name.to_ascii_lowercase();
    let mut search_from = 0usize;

    while let Some(rel_idx) = lower[search_from..].find(&target) {
        let idx = search_from + rel_idx;
        let prev_ok = if idx == 0 {
            true
        } else {
            let b = lower.as_bytes()[idx - 1];
            b.is_ascii_whitespace()
        };
        let after_name = idx + target.len();
        if prev_ok && after_name < tag.len() {
            let rest = &tag[after_name..];
            let trimmed = rest.trim_start();
            if let Some(after_eq) = trimmed.strip_prefix('=') {
                let val_start = after_eq.trim_start();
                if let Some(stripped) = val_start.strip_prefix('"') {
                    if let Some(end_q) = stripped.find('"') {
                        return Some(stripped[..end_q].to_string());
                    }
                } else if let Some(stripped) = val_start.strip_prefix('\'') {
                    if let Some(end_q) = stripped.find('\'') {
                        return Some(stripped[..end_q].to_string());
                    }
                } else {
                    let end = val_start
                        .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
                        .unwrap_or(val_start.len());
                    return Some(val_start[..end].to_string());
                }
            }
        }
        search_from = after_name;
    }
    None
}

fn inline_local_stylesheets(
    html: &str,
    canonical_root: &Path,
    base_dir: &Path,
    has_network_permission: bool,
) -> Result<String, String> {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0usize;

    while let Some(rel_start) = lower[cursor..].find("<link") {
        let start = cursor + rel_start;
        // Verify tag boundary
        let after_kw = start + 5;
        let boundary_ok = lower
            .as_bytes()
            .get(after_kw)
            .map(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
            .unwrap_or(false);
        if !boundary_ok {
            out.push_str(&html[cursor..after_kw]);
            cursor = after_kw;
            continue;
        }
        let Some(rel_end) = html[start..].find('>') else {
            break;
        };
        let end = start + rel_end + 1;
        let tag = &html[start..end];

        out.push_str(&html[cursor..start]);

        let rel_attr = extract_attr_value(tag, "rel")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let is_stylesheet = rel_attr
            .split_whitespace()
            .any(|part| part == "stylesheet");

        if let Some(href) = extract_attr_value(tag, "href") {
            if !has_network_permission && is_external_http_url(&href) {
                cursor = end;
                continue;
            }
            if is_stylesheet && !is_external_or_data_url(&href) {
                let css_path = resolve_safe_local_path(canonical_root, base_dir, &href)?;
                let css_text = fs::read_to_string(&css_path)
                    .map_err(|e| format!("读取样式文件 {} 失败: {}", href, e))?;
                let escaped = escape_closing_tag_ci(&css_text, "style");
                out.push_str("<style>\n");
                out.push_str(&escaped);
                out.push_str("\n</style>");
                cursor = end;
                continue;
            }
        }

        out.push_str(tag);
        cursor = end;
    }

    out.push_str(&html[cursor..]);
    Ok(out)
}

fn find_matching_script_close(lower: &str, open_end: usize) -> Option<usize> {
    let next_close = lower[open_end..].find("</script").map(|i| open_end + i);
    let next_open = lower[open_end..].find("<script").map(|i| open_end + i);
    match (next_close, next_open) {
        (Some(close_start), Some(open_start)) if open_start < close_start => None,
        (Some(close_start), _) => lower[close_start..]
            .find('>')
            .map(|i| close_start + i + 1),
        _ => None,
    }
}

fn inline_local_scripts(
    html: &str,
    canonical_root: &Path,
    base_dir: &Path,
    has_network_permission: bool,
) -> Result<String, String> {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0usize;

    while let Some(rel_start) = lower[cursor..].find("<script") {
        let start = cursor + rel_start;
        let after_kw = start + 7;
        let boundary_ok = lower
            .as_bytes()
            .get(after_kw)
            .map(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
            .unwrap_or(false);
        if !boundary_ok {
            out.push_str(&html[cursor..after_kw]);
            cursor = after_kw;
            continue;
        }
        let Some(rel_open_end) = html[start..].find('>') else {
            break;
        };
        let open_end = start + rel_open_end + 1;
        let open_tag = &html[start..open_end];

        out.push_str(&html[cursor..start]);

        if let Some(src) = extract_attr_value(open_tag, "src") {
            let close_end = find_matching_script_close(&lower, open_end).unwrap_or(open_end);
            if is_external_or_data_url(&src) {
                if !has_network_permission {
                    cursor = close_end;
                    continue;
                }
            } else {
                let js_path = resolve_safe_local_path(canonical_root, base_dir, &src)?;
                let js_text = fs::read_to_string(&js_path)
                    .map_err(|e| format!("读取脚本文件 {} 失败: {}", src, e))?;
                let escaped = escape_closing_tag_ci(&js_text, "script");

                out.push_str("<script>\n");
                out.push_str(&escaped);
                out.push_str("\n</script>");
                cursor = close_end;
                continue;
            }
        }

        out.push_str(open_tag);
        cursor = open_end;
    }

    out.push_str(&html[cursor..]);
    Ok(out)
}

pub fn get_plugin_storage(data_dir: &Path, plugin_id: &str) -> Result<serde_json::Value, String> {
    validate_plugin_id(plugin_id)?;
    let file_path = plugin_data_dir(data_dir).join(format!("{}.json", plugin_id));
    if !file_path.exists() {
        return Ok(serde_json::Value::Null);
    }
    let raw = fs::read_to_string(&file_path)
        .map_err(|e| format!("读取插件配置失败 ({}): {}", plugin_id, e))?;
    let val: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| format!("解析插件配置 JSON 失败 ({}): {}", plugin_id, e))?;
    Ok(val)
}

pub fn set_plugin_storage(
    data_dir: &Path,
    plugin_id: &str,
    data: &serde_json::Value,
) -> Result<(), String> {
    validate_plugin_id(plugin_id)?;
    let serialized = serde_json::to_string_pretty(data)
        .map_err(|e| format!("序列化插件配置失败 ({}): {}", plugin_id, e))?;
    if serialized.len() > MAX_STORAGE_BYTES {
        return Err(format!(
            "插件配置体积超过上限（最大 {} MB）",
            MAX_STORAGE_BYTES / 1024 / 1024
        ));
    }
    let dir = plugin_data_dir(data_dir);
    fs::create_dir_all(&dir).map_err(|e| format!("创建 plugin_data 目录失败: {}", e))?;
    let file_path = dir.join(format!("{}.json", plugin_id));
    let tmp_path = dir.join(format!("{}.json.tmp", plugin_id));
    fs::write(&tmp_path, serialized)
        .map_err(|e| format!("写入临时插件配置失败 ({}): {}", plugin_id, e))?;
    if let Err(err) = atomic_replace_file(&tmp_path, &file_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("提交插件配置失败 ({}): {}", plugin_id, err));
    }
    Ok(())
}

fn atomic_replace_file(src: &Path, dst: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        let src_w: Vec<u16> = src.as_os_str().encode_wide().chain(Some(0)).collect();
        let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            MoveFileExW(
                PCWSTR(src_w.as_ptr()),
                PCWSTR(dst_w.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
            .map_err(|e| e.to_string())
        }
    }
    #[cfg(not(windows))]
    {
        fs::rename(src, dst).map_err(|e| e.to_string())
    }
}

pub fn ensure_plugin_enabled_with_permission(
    data_dir: &Path,
    enabled_ids: &HashSet<String>,
    plugin_id: &str,
    required_perm: Option<&str>,
) -> Result<(), String> {
    validate_plugin_id(plugin_id)?;
    if !enabled_ids.contains(plugin_id) {
        return Err(format!("插件未启用: {}", plugin_id));
    }
    if let Some(perm) = required_perm {
        let plugin_dir = plugins_dir(data_dir).join(plugin_id);
        let manifest = parse_and_validate_manifest(&plugin_dir, plugin_id)?;
        if !manifest.permissions.iter().any(|p| p == perm) {
            return Err(format!("插件 {} 未声明所需权限 \"{}\"", plugin_id, perm));
        }
    }
    Ok(())
}

pub fn ensure_any_enabled_plugin_has_permission(
    data_dir: &Path,
    enabled_ids: &HashSet<String>,
    required_perm: &str,
) -> Result<(), String> {
    let list = list_plugins(data_dir, enabled_ids)?;
    let allowed = list.iter().any(|p| {
        p.enabled && p.load_error.is_none() && p.permissions.iter().any(|perm| perm == required_perm)
    });
    if allowed {
        Ok(())
    } else {
        Err(format!("当前没有已启用且声明 \"{}\" 权限的插件", required_perm))
    }
}

/// Compute `(audio_tracking_enabled, media_tracking_enabled)` from currently enabled valid plugins.
pub fn compute_enabled_plugin_capabilities(
    data_dir: &Path,
    enabled_ids: &HashSet<String>,
) -> (bool, bool) {
    let Ok(list) = list_plugins(data_dir, enabled_ids) else {
        return (false, false);
    };
    let mut audio = false;
    let mut media = false;
    for p in list {
        if !p.enabled || p.load_error.is_some() {
            continue;
        }
        if p.permissions.iter().any(|perm| perm == "audio:read") {
            audio = true;
        }
        if p.permissions.iter().any(|perm| perm == "media:read") {
            media = true;
        }
    }
    (audio, media)
}

fn bundled_template_manifest(template_id: &str) -> Option<RawManifest> {
    let raw = match template_id {
        "game-stats" => GAME_STATS_MANIFEST,
        "music-stats" => MUSIC_STATS_MANIFEST,
        _ => return None,
    };
    serde_json::from_str::<RawManifest>(raw).ok()
}

pub fn list_builtin_templates(data_dir: &Path) -> Vec<BuiltinPluginTemplate> {
    ["game-stats", "music-stats"]
        .into_iter()
        .filter_map(|template_id| {
            let m = bundled_template_manifest(template_id)?;
            let installed = plugins_dir(data_dir).join(template_id).is_dir();
            Some(BuiltinPluginTemplate {
                id: m.id,
                name: m.name,
                version: m.version,
                description: m.description,
                icon: m.icon,
                installed,
            })
        })
        .collect()
}

pub fn install_builtin_template(
    data_dir: &Path,
    template_id: &str,
    overwrite: bool,
) -> Result<PluginInfo, String> {
    let files: [(&str, &str); 4] = match template_id {
        "game-stats" => [
            ("manifest.json", GAME_STATS_MANIFEST),
            ("index.html", GAME_STATS_INDEX_HTML),
            ("style.css", GAME_STATS_STYLE_CSS),
            ("main.js", GAME_STATS_MAIN_JS),
        ],
        "music-stats" => [
            ("manifest.json", MUSIC_STATS_MANIFEST),
            ("index.html", MUSIC_STATS_INDEX_HTML),
            ("style.css", MUSIC_STATS_STYLE_CSS),
            ("main.js", MUSIC_STATS_MAIN_JS),
        ],
        _ => return Err(format!("未知的官方示例模板: {}", template_id)),
    };
    let target_dir = plugins_dir(data_dir).join(template_id);
    if target_dir.exists() && !overwrite {
        return Err("插件目录已存在，如需覆盖请使用「重置官方模板」".to_string());
    }
    fs::create_dir_all(&target_dir)
        .map_err(|e| format!("创建插件目录 {:?} 失败: {}", target_dir, e))?;

    let mut hashes = HashMap::new();
    for (filename, content) in files {
        fs::write(target_dir.join(filename), content)
            .map_err(|e| format!("写入模板文件 {} 失败: {}", filename, e))?;
        hashes.insert(
            filename.to_string(),
            crate::media_covers::compute_content_hash_hex(content.as_bytes()),
        );
    }

    let manifest = parse_and_validate_manifest(&target_dir, template_id)?;
    let marker = BuiltinHashesMarker {
        version: manifest.version.clone(),
        hashes,
    };
    if let Ok(marker_json) = serde_json::to_string_pretty(&marker) {
        let _ = fs::write(target_dir.join(BUILTIN_HASHES_FILE), marker_json);
    }
    let has_network_permission = manifest.permissions.iter().any(|p| p == "network");
    Ok(PluginInfo {
        id: manifest.id,
        name: manifest.name,
        version: manifest.version,
        description: manifest.description,
        author: manifest.author,
        icon: manifest.icon,
        entry: manifest.entry,
        permissions: manifest.permissions,
        libs: manifest.libs,
        has_network_permission,
        enabled: true,
        dir_path: target_dir.to_string_lossy().to_string(),
        load_error: None,
    })
}

fn parse_semver_tuple(raw: &str) -> Option<(u32, u32, u32)> {
    let mut parts = raw.trim().split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts
        .next()
        .unwrap_or("0")
        .split(['-', '+'])
        .next()?
        .parse::<u32>()
        .ok()?;
    Some((major, minor, patch))
}

/// Automatically upgrade already-installed built-in plugins whose on-disk manifest version
/// is older than (or missing/unparseable compared to) the bundled template version.
/// Never touches `plugin_data/<id>.json` user settings.
pub fn sync_outdated_builtin_plugins(data_dir: &Path) -> Vec<String> {
    let mut upgraded = Vec::new();

    for template_id in ["game-stats", "music-stats"] {
        let target_dir = plugins_dir(data_dir).join(template_id);
        if !target_dir.is_dir() {
            continue;
        }
        let Some(bundled_manifest) = bundled_template_manifest(template_id) else {
            continue;
        };
        let Some(bundled_ver) = parse_semver_tuple(&bundled_manifest.version) else {
            continue;
        };
        let installed_manifest = parse_and_validate_manifest(&target_dir, template_id).ok();
        let installed_ver = installed_manifest
            .as_ref()
            .and_then(|m| parse_semver_tuple(&m.version));
        let needs_upgrade = match installed_ver {
            Some(v) => v < bundled_ver,
            None => true,
        };
        if !needs_upgrade {
            continue;
        }
        // Protect user's local edits when a matching baseline hash marker exists and files diverged.
        if let Some(ref im) = installed_manifest {
            if let Ok(raw_marker) = fs::read_to_string(target_dir.join(BUILTIN_HASHES_FILE)) {
                if let Ok(marker) = serde_json::from_str::<BuiltinHashesMarker>(&raw_marker) {
                    if marker.version.trim() == im.version.trim() {
                        let modified_by_user = marker.hashes.iter().any(|(file_name, expected_hash)| {
                            let Ok(bytes) = fs::read(target_dir.join(file_name)) else {
                                return true;
                            };
                            crate::media_covers::compute_content_hash_hex(&bytes) != *expected_hash
                        });
                        if modified_by_user {
                            continue;
                        }
                    }
                }
            }
        }
        if install_builtin_template(data_dir, template_id, true).is_ok() {
            upgraded.push(template_id.to_string());
        }
    }

    upgraded
}
