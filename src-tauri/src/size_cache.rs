use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedSizeEntry {
    pub mtime_secs: u64,
    pub size_bytes: u64,
}

fn cache_file_path() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    Some(
        PathBuf::from(local)
            .join("Plumewipe")
            .join("size_cache.json"),
    )
}

pub fn dir_mtime_secs(path: &str) -> u64 {
    if path.is_empty() {
        return 0;
    }
    Path::new(path)
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn load_size_cache() -> HashMap<String, CachedSizeEntry> {
    let Some(path) = cache_file_path() else {
        return HashMap::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn save_size_cache(map: &HashMap<String, CachedSizeEntry>) {
    let Some(path) = cache_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(map) {
        let _ = std::fs::write(path, json);
    }
}

pub fn clear_size_cache() -> Result<(), String> {
    if let Some(path) = cache_file_path() {
        if path.exists() {
            std::fs::remove_file(path).map_err(|e| format!("清除体积缓存失败: {}", e))?;
        }
    }
    Ok(())
}
