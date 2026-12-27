use std::collections::HashSet;
use std::path::{Path, PathBuf};

use jwalk::WalkDir;
use rayon::prelude::*;
use winreg::enums::*;
use winreg::{RegKey, HKEY};

use crate::icon::{expand_env_vars, extract_app_icon_data_url, strip_exe_args};
use crate::models::InstalledApp;

const UNINSTALL_SUBKEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

struct RawAppEntry {
    id: String,
    name: String,
    version: String,
    publisher: String,
    install_date: String,
    install_location: String,
    uninstall_string: String,
    quiet_uninstall_string: String,
    display_icon: String,
    estimated_size_bytes: u64,
    arch: String,
    scope: String,
    registry_hive: String,
    registry_subkey: String,
    full_registry_path: String,
    is_msi: bool,
}

/// Phase 1 fast scan: reads 32/64-bit registry views + extracts icons without blocking on deep disk walks.
pub fn scan_installed_apps_fast() -> Vec<InstalledApp> {
    let views: [(&str, HKEY, u32, &str, &str); 4] = [
        ("HKLM", HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_64KEY, "x64", "Machine"),
        ("HKLM", HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_32KEY, "x86", "Machine"),
        ("HKCU", HKEY_CURRENT_USER, KEY_READ | KEY_WOW64_64KEY, "x64", "User"),
        ("HKCU", HKEY_CURRENT_USER, KEY_READ | KEY_WOW64_32KEY, "x86", "User"),
    ];

    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut raw_entries: Vec<RawAppEntry> = Vec::new();

    for (hive_name, hkey, flags, arch, scope) in views {
        let root = RegKey::predef(hkey);
        let Ok(uninstall_key) = root.open_subkey_with_flags(UNINSTALL_SUBKEY, flags) else {
            continue;
        };

        for subkey_res in uninstall_key.enum_keys() {
            let Ok(key_name) = subkey_res else { continue };
            let Ok(app_key) = uninstall_key.open_subkey_with_flags(&key_name, flags) else {
                continue;
            };

            let system_component: u32 = app_key.get_value("SystemComponent").unwrap_or(0);
            if system_component == 1 {
                continue;
            }

            let parent_key = clean_reg_str(&app_key.get_value::<String, _>("ParentKeyName").unwrap_or_default());
            let release_type = clean_reg_str(&app_key.get_value::<String, _>("ReleaseType").unwrap_or_default());
            if !parent_key.is_empty()
                || release_type.eq_ignore_ascii_case("Security Update")
                || release_type.eq_ignore_ascii_case("Update")
                || release_type.eq_ignore_ascii_case("Hotfix")
            {
                continue;
            }

            let name = clean_reg_str(&app_key.get_value::<String, _>("DisplayName").unwrap_or_default());
            if name.is_empty() {
                continue;
            }

            let uninstall_string = clean_reg_str(&app_key.get_value::<String, _>("UninstallString").unwrap_or_default());
            let quiet_uninstall_string = clean_reg_str(&app_key.get_value::<String, _>("QuietUninstallString").unwrap_or_default());

            if uninstall_string.is_empty() && quiet_uninstall_string.is_empty() {
                continue;
            }

            // Deduplicate HKCU 64/32 bit mirror keys
            let dedup_token = format!("{}|{}", hive_name, key_name.to_ascii_lowercase());
            if hive_name == "HKCU" && !seen_keys.insert(dedup_token) {
                continue;
            } else if hive_name == "HKLM" {
                let hklm_token = format!("HKLM|{}|{}", arch, key_name.to_ascii_lowercase());
                if !seen_keys.insert(hklm_token) {
                    continue;
                }
            }

            let version = clean_reg_str(&app_key.get_value::<String, _>("DisplayVersion").unwrap_or_default());
            let publisher = clean_reg_str(&app_key.get_value::<String, _>("Publisher").unwrap_or_default());
            let raw_date = clean_reg_str(&app_key.get_value::<String, _>("InstallDate").unwrap_or_default());

            let raw_location = clean_reg_str(&app_key.get_value::<String, _>("InstallLocation").unwrap_or_default())
                .trim_matches('"')
                .to_string();
            let display_icon = clean_reg_str(&app_key.get_value::<String, _>("DisplayIcon").unwrap_or_default());

            let install_location =
                resolve_install_location(&raw_location, &display_icon, &uninstall_string);
            let mut install_date = normalize_install_date(&raw_date);
            if install_date.is_empty() {
                install_date = infer_install_date_from_fs(&install_location, &uninstall_string, &display_icon);
            }

            let estimated_kb: u32 = app_key.get_value("EstimatedSize").unwrap_or(0);
            let estimated_size_bytes = (estimated_kb as u64) * 1024;

            let windows_installer: u32 = app_key.get_value("WindowsInstaller").unwrap_or(0);
            let is_msi = windows_installer == 1
                || uninstall_string.to_ascii_lowercase().contains("msiexec");

            let registry_subkey = if arch == "x86" && hive_name == "HKLM" {
                format!(
                    r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\{}",
                    key_name
                )
            } else {
                format!(r"{}\{}", UNINSTALL_SUBKEY, key_name)
            };

            let full_hive = if hive_name == "HKLM" {
                "HKEY_LOCAL_MACHINE"
            } else {
                "HKEY_CURRENT_USER"
            };
            let full_registry_path = format!(r"{}\{}", full_hive, registry_subkey);
            let id = format!("{}|{}|{}", hive_name, arch, key_name);

            raw_entries.push(RawAppEntry {
                id,
                name,
                version,
                publisher,
                install_date,
                install_location,
                uninstall_string,
                quiet_uninstall_string,
                display_icon,
                estimated_size_bytes,
                arch: arch.to_string(),
                scope: scope.to_string(),
                registry_hive: hive_name.to_string(),
                registry_subkey,
                full_registry_path,
                is_msi,
            });
        }
    }

    let mut apps: Vec<InstalledApp> = raw_entries
        .into_par_iter()
        .map(|entry| {
            let icon_data_url = extract_app_icon_data_url(
                &entry.display_icon,
                &entry.install_location,
                &entry.uninstall_string,
            );

            InstalledApp {
                id: entry.id,
                name: entry.name,
                version: entry.version,
                publisher: entry.publisher,
                install_date: entry.install_date,
                install_location: entry.install_location,
                uninstall_string: entry.uninstall_string,
                quiet_uninstall_string: entry.quiet_uninstall_string,
                display_icon: entry.display_icon,
                icon_data_url,
                size_bytes: entry.estimated_size_bytes,
                arch: entry.arch,
                scope: entry.scope,
                registry_hive: entry.registry_hive,
                registry_subkey: entry.registry_subkey,
                full_registry_path: entry.full_registry_path,
                is_msi: entry.is_msi,
            }
        })
        .collect();

    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps
}

/// Phase 2 background size resolver: computes accurate real disk size (up to 200,000 files).
pub fn compute_real_app_size(install_location: &str, estimated_size_bytes: u64) -> u64 {
    if install_location.is_empty() {
        return estimated_size_bytes;
    }
    let dir_size = fast_directory_size(Path::new(install_location), 200_000);
    dir_size.max(estimated_size_bytes)
}

fn clean_reg_str(raw: &str) -> String {
    raw.split('\0')
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

fn normalize_install_date(raw: &str) -> String {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() == 8 {
        let y = &digits[0..4];
        let m = &digits[4..6];
        let d = &digits[6..8];
        if let (Ok(yv), Ok(mv), Ok(dv)) = (y.parse::<u32>(), m.parse::<u32>(), d.parse::<u32>()) {
            if (1995..=2100).contains(&yv) && (1..=12).contains(&mv) && (1..=31).contains(&dv) {
                return format!("{}-{}-{}", y, m, d);
            }
        }
    }
    String::new()
}

fn infer_install_date_from_fs(install_loc: &str, uninstall_str: &str, display_icon: &str) -> String {
    let mut candidates: Vec<String> = Vec::new();
    if !install_loc.is_empty() {
        candidates.push(install_loc.to_string());
    }
    for src in [uninstall_str, display_icon] {
        if !src.is_empty() {
            let exe = expand_env_vars(&strip_exe_args(src));
            let clean = exe.split(',').next().unwrap_or("").trim().to_string();
            if !clean.is_empty() && !clean.to_ascii_lowercase().contains("msiexec") {
                candidates.push(clean);
            }
        }
    }

    for c in candidates {
        let p = Path::new(&c);
        if let Ok(meta) = p.metadata() {
            if let Ok(time) = meta.created().or_else(|_| meta.modified()) {
                if let Ok(dur) = time.duration_since(std::time::UNIX_EPOCH) {
                    // Add +8h local offset approximation for display date
                    let secs = dur.as_secs() + 8 * 3600;
                    let days = (secs / 86400) as i64;
                    let (y, m, d) = civil_from_days(days);
                    if (2000..=2100).contains(&y) {
                        return format!("{:04}-{:02}-{:02}", y, m, d);
                    }
                }
            }
        }
    }
    String::new()
}

/// Howard Hinnant's civil_from_days algorithm (days since 1970-01-01 -> YYYY-MM-DD)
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

fn resolve_install_location(raw_loc: &str, display_icon: &str, uninstall_str: &str) -> String {
    if !raw_loc.is_empty() {
        let expanded = expand_env_vars(raw_loc);
        let cleaned = trim_trailing_slashes(&expanded);
        if is_safe_specific_directory(&cleaned) && Path::new(&cleaned).is_dir() {
            return cleaned;
        }
    }

    // Try inferring from UninstallString (if not inside Windows/Installer or System32)
    for source in [uninstall_str, display_icon] {
        if source.is_empty() {
            continue;
        }
        let exe_path = expand_env_vars(&strip_exe_args(source));
        let exe_part = exe_path.split(',').next().unwrap_or("").trim();
        if exe_part.is_empty() {
            continue;
        }
        if let Some(parent) = Path::new(exe_part).parent() {
            let parent_str = trim_trailing_slashes(&parent.to_string_lossy());
            if is_safe_specific_directory(&parent_str) && parent.is_dir() {
                return parent_str;
            }
        }
    }

    String::new()
}

pub fn trim_trailing_slashes(p: &str) -> String {
    let trimmed = p.trim().trim_matches('"');
    if trimmed.len() <= 3 && trimmed.ends_with('\\') {
        return trimmed.to_string();
    }
    trimmed.trim_end_matches(['\\', '/']).to_string()
}

/// Ensures a directory is an actual specific app folder and NOT a system/shared root!
pub fn is_safe_specific_directory(dir: &str) -> bool {
    if dir.len() < 4 {
        return false;
    }
    let norm = trim_trailing_slashes(dir).to_ascii_lowercase().replace('/', "\\");

    // Never treat drive roots or system directories as an app's InstallLocation
    if norm.len() <= 3 || norm.starts_with("c:\\windows") {
        return false;
    }

    let forbidden_exact = build_protected_roots();
    if forbidden_exact.contains(&norm) {
        return false;
    }

    // Also block Package Cache / Installer cache folders as primary install locations
    if norm.contains("\\package cache") || norm.contains("\\windows\\installer") {
        return false;
    }

    // Require depth >= 2 segments after drive (e.g. C:\Program Files\7-Zip -> 3 parts; C:\Tools\MyApp -> 3 parts)
    let segments: Vec<&str> = norm.split('\\').filter(|s| !s.is_empty()).collect();
    if segments.len() < 2 {
        return false;
    }
    // If under Program Files / AppData / ProgramData, require at least 1 subfolder inside it
    let first_two = if segments.len() >= 2 {
        format!("{}\\{}", segments[0], segments[1])
    } else {
        String::new()
    };
    if matches!(
        first_two.as_str(),
        "c:\\program files" | "c:\\program files (x86)" | "c:\\programdata" | "c:\\users"
    ) && segments.len() < 3
    {
        return false;
    }

    true
}

pub fn build_protected_roots() -> HashSet<String> {
    let mut set = HashSet::new();
    let static_roots = [
        r"c:\",
        r"c:\windows",
        r"c:\windows\system32",
        r"c:\windows\syswow64",
        r"c:\program files",
        r"c:\program files (x86)",
        r"c:\program files\common files",
        r"c:\program files (x86)\common files",
        r"c:\programdata",
        r"c:\programdata\microsoft",
        r"c:\programdata\package cache",
        r"c:\users",
        r"c:\users\public",
    ];
    for r in static_roots {
        set.insert(r.trim_end_matches('\\').to_string());
    }

    for env_key in [
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
        "SystemRoot",
        "TEMP",
        "TMP",
    ] {
        if let Ok(val) = std::env::var(env_key) {
            let clean = trim_trailing_slashes(&val).to_ascii_lowercase();
            if !clean.is_empty() {
                set.insert(clean.clone());
                set.insert(format!(r"{}\microsoft", clean));
                set.insert(format!(r"{}\programs", clean));
                set.insert(format!(r"{}\temp", clean));
                set.insert(format!(r"{}\packages", clean));
            }
        }
    }

    if let Ok(up) = std::env::var("USERPROFILE") {
        let up = trim_trailing_slashes(&up).to_ascii_lowercase();
        for sub in ["desktop", "documents", "downloads", "pictures", "music", "videos"] {
            set.insert(format!(r"{}\{}", up, sub));
        }
    }

    set
}

pub fn fast_directory_size(path: &Path, max_entries: usize) -> u64 {
    if !path.exists() {
        return 0;
    }
    if path.is_file() {
        return path.metadata().map(|m| m.len()).unwrap_or(0);
    }

    let mut total: u64 = 0;
    for (count, entry) in WalkDir::new(PathBuf::from(path))
        .skip_hidden(false)
        .parallelism(jwalk::Parallelism::Serial)
        .into_iter()
        .flatten()
        .enumerate()
    {
        if count >= max_entries {
            break;
        }
        if entry.file_type().is_file() {
            if let Ok(meta) = entry.metadata() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}
