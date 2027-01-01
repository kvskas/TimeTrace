use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapConfig {
    pub data_dir: String,
}

/// Fixed bootstrap directory: %APPDATA%\TimeTrace
pub fn default_app_data_dir() -> Result<PathBuf, String> {
    if let Ok(appdata) = std::env::var("APPDATA") {
        let p = PathBuf::from(appdata).join("TimeTrace");
        return Ok(p);
    }
    directories::BaseDirs::new()
        .map(|d| d.data_dir().join("TimeTrace"))
        .ok_or_else(|| "Unable to determine APPDATA directory".to_string())
}

#[allow(dead_code)]
pub fn bootstrap_file_path() -> Result<PathBuf, String> {
    Ok(default_app_data_dir()?.join("bootstrap.json"))
}

/// Load or initialize bootstrap configuration, returning the active data directory.
pub fn resolve_data_dir() -> Result<PathBuf, String> {
    let default_dir = default_app_data_dir()?;
    resolve_data_dir_with_default(&default_dir)
}

pub fn resolve_data_dir_with_default(default_dir: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(default_dir)
        .map_err(|e| format!("Failed to create default app dir {:?}: {}", default_dir, e))?;

    let cfg_path = default_dir.join("bootstrap.json");
    if cfg_path.exists() {
        let raw = fs::read_to_string(&cfg_path)
            .map_err(|e| format!("读取 bootstrap.json 失败: {}；已保留原配置未被覆盖", e))?;
        let cfg: BootstrapConfig = serde_json::from_str(&raw)
            .map_err(|e| format!("解析 bootstrap.json 失败: {}；已保留原配置未被覆盖", e))?;
        let trimmed = cfg.data_dir.trim();
        if trimmed.is_empty() {
            return Err("bootstrap.json 中的 data_dir 为空；已保留原配置未被覆盖".to_string());
        }
        let target = PathBuf::from(trimmed);
        if let Err(e) = fs::create_dir_all(&target) {
            return Err(format!(
                "自定义数据目录不可用: {:?} ({})；已保留 bootstrap.json 配置未被覆盖",
                target, e
            ));
        }
        return Ok(target);
    }

    save_data_dir_in(default_dir, default_dir)?;
    Ok(default_dir.to_path_buf())
}

pub fn save_data_dir(dir: &Path) -> Result<(), String> {
    let default_dir = default_app_data_dir()?;
    save_data_dir_in(&default_dir, dir)
}

pub fn save_data_dir_in(default_dir: &Path, dir: &Path) -> Result<(), String> {
    fs::create_dir_all(default_dir)
        .map_err(|e| format!("Failed to create bootstrap dir: {}", e))?;
    let cfg_path = default_dir.join("bootstrap.json");
    let cfg = BootstrapConfig {
        data_dir: dir.to_string_lossy().to_string(),
    };
    let json = serde_json::to_string_pretty(&cfg)
        .map_err(|e| format!("Failed to serialize bootstrap config: {}", e))?;
    fs::write(&cfg_path, json)
        .map_err(|e| format!("Failed to write bootstrap config: {}", e))?;
    Ok(())
}
