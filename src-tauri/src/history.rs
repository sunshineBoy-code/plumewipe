use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanHistoryRecord {
    pub id: String,
    pub timestamp: String,
    pub app_name: String,
    pub deleted_count: usize,
    pub freed_bytes: u64,
    pub used_recycle_bin: bool,
    pub backup_dir: Option<String>,
}

pub fn backups_root_dir() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let dir = PathBuf::from(local).join("Wispdrop").join("Backups");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir)
}

fn history_file_path() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    Some(
        PathBuf::from(local)
            .join("Wispdrop")
            .join("clean_history.json"),
    )
}

pub fn load_clean_history() -> Vec<CleanHistoryRecord> {
    let Some(path) = history_file_path() else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn append_clean_history(
    app_name: &str,
    deleted_count: usize,
    freed_bytes: u64,
    used_recycle_bin: bool,
    backup_dir: Option<String>,
) {
    if deleted_count == 0 && freed_bytes == 0 {
        return;
    }
    let Some(path) = history_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let record = CleanHistoryRecord {
        id: format!("hist_{}", now_secs),
        timestamp: format_local_timestamp(now_secs),
        app_name: app_name.to_string(),
        deleted_count,
        freed_bytes,
        used_recycle_bin,
        backup_dir,
    };

    let mut list = load_clean_history();
    list.insert(0, record);
    list.truncate(100);
    if let Ok(json) = serde_json::to_string_pretty(&list) {
        let _ = std::fs::write(path, json);
    }
}

pub fn clear_clean_history() -> Result<(), String> {
    if let Some(path) = history_file_path() {
        if path.exists() {
            std::fs::remove_file(path).map_err(|e| format!("清空历史记录失败: {}", e))?;
        }
    }
    Ok(())
}

fn format_local_timestamp(unix_secs: u64) -> String {
    // UTC+8 approximation for readable local timestamp
    let local_secs = unix_secs + 8 * 3600;
    let days = (local_secs / 86400) as i64;
    let rem = local_secs % 86400;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let (y, m, d) = civil_from_days(days);
    format!("{:04}-{:02}-{:02} {:02}:{:02}", y, m, d, hh, mm)
}

fn civil_from_days(z_in: i64) -> (i64, u32, u32) {
    let z = z_in + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m, d)
}
