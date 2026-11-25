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
    fs::create_dir_all(&default_dir)
        .map_err(|e| format!("Failed to create default app dir {:?}: {}", default_dir, e))?;

    let cfg_path = default_dir.join("bootstrap.json");
    if cfg_path.exists() {
        let raw = fs::read_to_string(&cfg_path)
            .map_err(|e| format!("Failed to read bootstrap config: {}", e))?;
        if let Ok(cfg) = serde_json::from_str::<BootstrapConfig>(&raw) {
            let trimmed = cfg.data_dir.trim();
            if !trimmed.is_empty() {
                let target = PathBuf::from(trimmed);
                if fs::create_dir_all(&target).is_ok() {
                    return Ok(target);
                }
            }
        }
    }

    save_data_dir(&default_dir)?;
    Ok(default_dir)
}

pub fn save_data_dir(dir: &Path) -> Result<(), String> {
    let default_dir = default_app_data_dir()?;
    fs::create_dir_all(&default_dir)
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
