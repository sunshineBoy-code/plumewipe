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
    let dir = PathBuf::from(local).join("Plumewipe").join("Backups");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir)
}

fn history_file_path() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    Some(
        PathBuf::from(local)
            .join("Plumewipe")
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

#[repr(C)]
#[derive(Default)]
struct FileTime {
    dw_low_date_time: u32,
    dw_high_date_time: u32,
}

#[repr(C)]
#[derive(Default)]
struct SystemTimeWin {
    w_year: u16,
    w_month: u16,
    w_day_of_week: u16,
    w_day: u16,
    w_hour: u16,
    w_minute: u16,
    w_second: u16,
    w_milliseconds: u16,
}

#[link(name = "kernel32")]
extern "system" {
    fn FileTimeToLocalFileTime(lp_file_time: *const FileTime, lp_local_file_time: *mut FileTime) -> i32;
    fn FileTimeToSystemTime(lp_file_time: *const FileTime, lp_system_time: *mut SystemTimeWin) -> i32;
}

/// Converts Unix epoch seconds into accurate Windows local time `(year, month, day, hour, minute)`
pub fn unix_secs_to_local_parts(unix_secs: u64) -> Option<(u16, u16, u16, u16, u16)> {
    // Windows FILETIME epoch starts 1601-01-01 (11644473600 seconds before 1970-01-01), in 100ns ticks
    let ticks = unix_secs.checked_add(11_644_473_600)?.checked_mul(10_000_000)?;
    let utc_ft = FileTime {
        dw_low_date_time: (ticks & 0xFFFF_FFFF) as u32,
        dw_high_date_time: (ticks >> 32) as u32,
    };
    let mut local_ft = FileTime::default();
    let mut st = SystemTimeWin::default();
    unsafe {
        if FileTimeToLocalFileTime(&utc_ft, &mut local_ft) == 0 {
            return None;
        }
        if FileTimeToSystemTime(&local_ft, &mut st) == 0 {
            return None;
        }
    }
    Some((st.w_year, st.w_month, st.w_day, st.w_hour, st.w_minute))
}

fn format_local_timestamp(unix_secs: u64) -> String {
    if let Some((y, m, d, hh, mm)) = unix_secs_to_local_parts(unix_secs) {
        return format!("{:04}-{:02}-{:02} {:02}:{:02}", y, m, d, hh, mm);
    }
    String::new()
}
