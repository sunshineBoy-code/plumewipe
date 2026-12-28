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
    raw_install_location: String,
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
    has_inno_reg: bool,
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
            let has_inno_reg = app_key
                .get_value::<String, _>("Inno Setup: Setup Version")
                .is_ok();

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
                raw_install_location: raw_location,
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
                has_inno_reg,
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
            let (installer_type, silent_args_hint, can_silent_uninstall) =
                crate::uninstaller::detect_installer_profile(
                    &entry.uninstall_string,
                    &entry.quiet_uninstall_string,
                    entry.is_msi,
                    entry.has_inno_reg,
                );
            let (is_broken, broken_reason) = crate::uninstaller::check_uninstaller_broken(
                &entry.uninstall_string,
                &entry.quiet_uninstall_string,
                &entry.raw_install_location,
                &entry.install_location,
                entry.is_msi,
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
                installer_type,
                silent_args_hint,
                can_silent_uninstall,
                is_broken,
                broken_reason,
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
                    if let Some((y, m, d, _, _)) = crate::history::unix_secs_to_local_parts(dur.as_secs()) {
                        if (2000..=2100).contains(&y) {
                            return format!("{:04}-{:02}-{:02}", y, m, d);
                        }
                    }
                }
            }
        }
    }
    String::new()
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

/// Resolves a `.lnk` shortcut target path via PowerShell WScript.Shell (fallback-safe).
fn resolve_lnk_target(lnk_path: &Path) -> Option<String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let escaped = lnk_path.to_string_lossy().replace('\'', "''");
    let script = format!(
        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; (New-Object -ComObject WScript.Shell).CreateShortcut('{}').TargetPath",
        escaped
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let target = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !target.is_empty() && Path::new(&target).exists() {
        Some(target)
    } else {
        None
    }
}

/// Inspects a dragged/picked portable software directory, `.exe`, or `.lnk` and builds a virtual `InstalledApp`.
pub fn inspect_portable_target(raw_path: &str) -> Result<InstalledApp, String> {
    let cleaned_input = trim_trailing_slashes(&expand_env_vars(raw_path));
    if cleaned_input.is_empty() {
        return Err("路径为空".into());
    }
    let mut target_path = PathBuf::from(&cleaned_input);
    if !target_path.exists() {
        return Err(format!("目标路径不存在：{}", cleaned_input));
    }

    let mut primary_exe = String::new();
    let mut fallback_name = String::new();

    // If a `.lnk` shortcut was dropped, resolve its real target executable/folder
    if target_path.is_file() {
        let ext = target_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "lnk" {
            if let Some(stem) = target_path.file_stem().and_then(|s| s.to_str()) {
                fallback_name = stem.trim().to_string();
            }
            if let Some(resolved) = resolve_lnk_target(&target_path) {
                target_path = PathBuf::from(resolved);
            } else {
                return Err("无法解析该快捷方式指向的程序路径".into());
            }
        }
    }

    let target_dir: PathBuf = if target_path.is_file() {
        primary_exe = target_path.to_string_lossy().to_string();
        if fallback_name.is_empty() {
            fallback_name = target_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("绿色软件")
                .trim()
                .to_string();
        }
        target_path
            .parent()
            .map(|p| p.to_path_buf())
            .ok_or_else(|| "无法定位该程序所在目录".to_string())?
    } else {
        target_path.clone()
    };

    let dir_str = trim_trailing_slashes(&target_dir.to_string_lossy());
    if !is_safe_specific_directory(&dir_str) {
        return Err(format!(
            "安全拦截：不允许直接清理系统目录或根目录（{}），请拖入具体的绿色软件文件夹",
            dir_str
        ));
    }

    // Find the main executable inside the directory for icon extraction if not already known
    if primary_exe.is_empty() {
        let mut best_exe: Option<(PathBuf, u64)> = None;
        if let Ok(entries) = std::fs::read_dir(&target_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if ext != "exe" {
                    continue;
                }
                let fname = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if fname.contains("unins") || fname.contains("crash") || fname.contains("update") {
                    continue;
                }
                let sz = p.metadata().map(|m| m.len()).unwrap_or(0);
                if best_exe.as_ref().map_or(true, |(_, bsz)| sz > *bsz) {
                    best_exe = Some((p, sz));
                }
            }
        }
        if let Some((exe_p, _)) = best_exe {
            primary_exe = exe_p.to_string_lossy().to_string();
        }
    }

    let app_name = target_dir
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if fallback_name.is_empty() {
                "绿色便携软件".to_string()
            } else {
                fallback_name
            }
        });

    let size_bytes = fast_directory_size(&target_dir, 100_000);
    let icon_data_url = extract_app_icon_data_url(&primary_exe, &dir_str, "");
    let install_date = infer_install_date_from_fs(&dir_str, "", &primary_exe);

    Ok(InstalledApp {
        id: format!("portable|{}", dir_str.to_ascii_lowercase()),
        name: app_name,
        version: String::new(),
        publisher: "绿色便携软件（手动拖入）".to_string(),
        install_date,
        install_location: dir_str.clone(),
        uninstall_string: String::new(),
        quiet_uninstall_string: String::new(),
        display_icon: primary_exe,
        icon_data_url,
        size_bytes,
        arch: "x64".to_string(),
        scope: "User".to_string(),
        registry_hive: String::new(),
        registry_subkey: String::new(),
        full_registry_path: String::new(),
        is_msi: false,
        installer_type: "Portable".to_string(),
        silent_args_hint: String::new(),
        can_silent_uninstall: false,
        is_broken: false,
        broken_reason: String::new(),
    })
}

/// Opens a native Windows folder picker dialog so the user can select a portable software directory.
pub fn pick_portable_folder() -> Result<Option<String>, String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let script = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Windows.Forms
$dlg = New-Object System.Windows.Forms.FolderBrowserDialog
$dlg.Description = '选择要强制清理的绿色便携软件文件夹'
$dlg.ShowNewFolderButton = $false
if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
    Write-Output $dlg.SelectedPath
}
"#;
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-STA", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("无法打开文件夹选择器：{}", e))?;

    let selected = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if selected.is_empty() {
        Ok(None)
    } else {
        Ok(Some(selected))
    }
}
