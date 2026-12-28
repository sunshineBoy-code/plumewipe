use std::cell::Cell;
use std::collections::HashSet;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows_sys::Win32::UI::Shell::{
    SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
    SHFILEOPSTRUCTW,
};
use winreg::enums::*;
use winreg::{RegKey, HKEY};

use crate::force_remove;
use crate::icon::expand_env_vars;
use crate::models::{
    CleanReport, CleanTarget, InstalledApp, ResidualConfidence, ResidualItem, ResidualKind,
    ScanProgress,
};
use crate::scanner::{
    build_protected_roots, fast_directory_size, is_safe_specific_directory, trim_trailing_slashes,
};

const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Common vendor/system folder names that must NEVER be flagged alone without an app subfolder
const PROTECTED_SHARED_NAMES: &[&str] = &[
    "microsoft",
    "windows",
    "windows nt",
    "windows defender",
    "windows powershell",
    "windowsapps",
    "common files",
    "internet explorer",
    "msbuild",
    "reference assemblies",
    "dotnet",
    "package cache",
    "packages",
    "programs",
    "temp",
    "cache",
    "caches",
    "logs",
    "config",
    "default",
    "public",
    "all users",
    "desktop",
    "documents",
    "downloads",
    "google",
    "apple",
    "adobe",
    "autodesk",
    "jetbrains",
    "nvidia",
    "nvidia corporation",
    "intel",
    "amd",
    "realtek",
    "steam",
    "valve",
    "mozilla",
];

struct MatchProfile {
    exact_names: Vec<String>,
    compact_names: Vec<String>,
    publisher_clean: Option<String>,
    install_location_lower: Option<String>,
}

pub fn scan_app_residuals(app: &InstalledApp) -> Vec<ResidualItem> {
    scan_app_residuals_with_progress(app, |_| {})
}

pub fn scan_app_residuals_with_progress<F>(
    app: &InstalledApp,
    mut on_progress: F,
) -> Vec<ResidualItem>
where
    F: FnMut(ScanProgress),
{
    let profile = build_match_profile(app);
    let protected_roots = build_protected_roots();
    let mut items: Vec<ResidualItem> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let found_count = Cell::new(0usize);

    let emit = |cb: &mut F, percent: u8, stage: &str, current_target: &str| {
        cb(ScanProgress {
            percent,
            stage: stage.to_string(),
            current_target: current_target.to_string(),
            found_count: found_count.get(),
        });
    };

    emit(&mut on_progress, 2, "正在检查原软件安装目录...", &app.install_location);

    let mut push_item = |kind: ResidualKind,
                         path: String,
                         value_name: Option<String>,
                         size_bytes: u64,
                         confidence: ResidualConfidence,
                         reason: &str| {
        let dedup_key = format!(
            "{:?}|{}|{}",
            kind,
            path.to_ascii_lowercase(),
            value_name
                .as_deref()
                .unwrap_or("")
                .to_ascii_lowercase()
        );
        if seen.insert(dedup_key.clone()) {
            let next_id = items.len() + 1;
            items.push(ResidualItem {
                id: format!("res_{}", next_id),
                kind,
                path,
                value_name,
                size_bytes,
                confidence,
                reason: reason.to_string(),
            });
            found_count.set(next_id);
        }
    };

    // 1. Original InstallLocation check
    if !app.install_location.is_empty() && is_safe_specific_directory(&app.install_location) {
        let loc_path = Path::new(&app.install_location);
        if loc_path.exists() {
            let size = fast_directory_size(loc_path, 25_000);
            push_item(
                ResidualKind::Directory,
                app.install_location.clone(),
                None,
                size,
                ResidualConfidence::High,
                "原软件安装目录残留",
            );
        }
    }

    // 2. Standard AppData / ProgramData / Program Files scan
    let mut search_roots: Vec<(PathBuf, &str)> = Vec::new();
    for (env_var, label) in [
        ("APPDATA", "AppData\\Roaming 配置目录"),
        ("LOCALAPPDATA", "AppData\\Local 数据缓存"),
        ("ProgramData", "ProgramData 公共数据目录"),
        ("ProgramFiles", "Program Files 目录"),
        ("ProgramFiles(x86)", "Program Files (x86) 目录"),
    ] {
        if let Ok(val) = std::env::var(env_var) {
            let p = PathBuf::from(&val);
            if p.is_dir() {
                search_roots.push((p.clone(), label));
                if env_var == "LOCALAPPDATA" {
                    let progs = p.join("Programs");
                    if progs.is_dir() {
                        search_roots.push((progs, "LocalAppData\\Programs 安装目录"));
                    }
                }
            }
        }
    }

    let root_total = search_roots.len().max(1);
    for (root_idx, (root_dir, label)) in search_roots.iter().enumerate() {
        let pct = 8 + ((root_idx * 27) / root_total) as u8;
        emit(
            &mut on_progress,
            pct,
            "正在扫描系统应用目录...",
            &root_dir.to_string_lossy(),
        );
        // 2a. Check direct children `<root>\<Child>`
        if let Ok(entries) = std::fs::read_dir(root_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let path_str = trim_trailing_slashes(&path.to_string_lossy());
                let path_lower = path_str.to_ascii_lowercase();
                if protected_roots.contains(&path_lower) {
                    continue;
                }

                let Some(name_os) = path.file_name() else { continue };
                let folder_name = name_os.to_string_lossy().to_string();
                let folder_lower = folder_name.to_ascii_lowercase();

                // If folder matches publisher, inspect `<root>\<Publisher>\<SubChild>` instead of deleting whole vendor folder!
                if let Some(pub_name) = &profile.publisher_clean {
                    if folder_lower == *pub_name || compact_alnum(&folder_lower) == compact_alnum(pub_name) {
                        if path.is_dir() {
                            if let Ok(sub_entries) = std::fs::read_dir(&path) {
                                for sub in sub_entries.flatten() {
                                    let sub_path = sub.path();
                                    let Some(sub_os) = sub_path.file_name() else { continue };
                                    let sub_name = sub_os.to_string_lossy().to_string();
                                    if let Some(conf) = match_name_confidence(&sub_name, &profile, true) {
                                        let sub_str = trim_trailing_slashes(&sub_path.to_string_lossy());
                                        if is_safe_specific_directory(&sub_str) {
                                            let kind = if sub_path.is_dir() {
                                                ResidualKind::Directory
                                            } else {
                                                ResidualKind::File
                                            };
                                            let sz = fast_directory_size(&sub_path, 15_000);
                                            push_item(
                                                kind,
                                                sub_str,
                                                None,
                                                sz,
                                                conf,
                                                &format!("{} (发行商子目录匹配)", label),
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        continue;
                    }
                }

                if is_protected_shared_name(&folder_lower) {
                    continue;
                }

                if let Some(conf) = match_name_confidence(&folder_name, &profile, false) {
                    if path.is_dir() && !is_safe_specific_directory(&path_str) {
                        continue;
                    }
                    let kind = if path.is_dir() {
                        ResidualKind::Directory
                    } else {
                        ResidualKind::File
                    };
                    let sz = fast_directory_size(&path, 15_000);
                    push_item(kind, path_str, None, sz, conf, label);
                }
            }
        }
    }

    // 3. Start Menu & Desktop shortcuts (including redirected OneDrive / custom Desktop folders)
    let shortcut_dirs = collect_shortcut_dirs();
    let sc_total = shortcut_dirs.len().max(1);

    for (sc_idx, (sc_dir, sc_label)) in shortcut_dirs.into_iter().enumerate() {
        let pct = 35 + ((sc_idx * 13) / sc_total) as u8;
        emit(
            &mut on_progress,
            pct,
            "正在扫描桌面与开始菜单快捷方式...",
            &sc_dir.to_string_lossy(),
        );
        let is_desktop = sc_label.contains("桌面");
        let Ok(entries) = std::fs::read_dir(&sc_dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let is_shortcut_file = ext == "lnk" || ext == "url";

            // On Desktop, NEVER touch normal user folders/files — only `.lnk` or `.url` shortcuts!
            if is_desktop && !is_shortcut_file {
                continue;
            }

            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            if stem.is_empty() {
                continue;
            }

            // Match by shortcut target path pointing inside app's InstallLocation (High confidence even if renamed!)
            let target_matched = is_shortcut_file
                && profile
                    .install_location_lower
                    .as_deref()
                    .map(|loc| shortcut_points_to_install_location(&path, loc))
                    .unwrap_or(false);

            let name_conf = if is_protected_shared_name(&stem.to_ascii_lowercase()) {
                None
            } else {
                match_name_confidence(&stem, &profile, false)
            };

            let final_conf = if target_matched {
                Some(ResidualConfidence::High)
            } else {
                name_conf
            };

            if let Some(conf) = final_conf {
                let kind = if path.is_dir() {
                    ResidualKind::Directory
                } else {
                    ResidualKind::File
                };
                let sz = fast_directory_size(&path, 500);
                push_item(
                    kind,
                    trim_trailing_slashes(&path.to_string_lossy()),
                    None,
                    sz,
                    conf,
                    sc_label,
                );
            } else if !is_desktop && path.is_dir() {
                // Depth-2 scan inside Start Menu vendor subfolders (e.g. Start Menu\Programs\<Vendor>\<App>.lnk)
                if let Ok(sub_entries) = std::fs::read_dir(&path) {
                    for sub in sub_entries.flatten() {
                        let sub_path = sub.path();
                        let sub_ext = sub_path
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        if sub_ext != "lnk" && sub_ext != "url" {
                            continue;
                        }
                        let sub_stem = sub_path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_string();
                        let sub_target_matched = profile
                            .install_location_lower
                            .as_deref()
                            .map(|loc| shortcut_points_to_install_location(&sub_path, loc))
                            .unwrap_or(false);
                        let sub_conf = if sub_target_matched {
                            Some(ResidualConfidence::High)
                        } else {
                            match_name_confidence(&sub_stem, &profile, true)
                        };
                        if let Some(conf) = sub_conf {
                            let sz = sub_path.metadata().map(|m| m.len()).unwrap_or(0);
                            push_item(
                                ResidualKind::File,
                                trim_trailing_slashes(&sub_path.to_string_lossy()),
                                None,
                                sz,
                                conf,
                                sc_label,
                            );
                        }
                    }
                }
            }
        }
    }

    // 4. Original Uninstall Registry Key (if uninstaller failed to remove its own registry entry)
    if !app.registry_subkey.is_empty() && !app.registry_hive.is_empty() {
        let (hkey, hive_full, reg_flag) = if app.registry_hive == "HKLM" {
            let flag = if app.arch == "x86" {
                KEY_READ | KEY_WOW64_32KEY
            } else {
                KEY_READ | KEY_WOW64_64KEY
            };
            (HKEY_LOCAL_MACHINE, "HKEY_LOCAL_MACHINE", flag)
        } else {
            (HKEY_CURRENT_USER, "HKEY_CURRENT_USER", KEY_READ)
        };
        emit(
            &mut on_progress,
            50,
            "正在检查卸载列表注册表项...",
            &format!(r"{}\{}", hive_full, app.registry_subkey),
        );
        // Note: for HKLM x86, registry_subkey already has `SOFTWARE\WOW6432Node\...`, so open with 64-bit view on explicit path
        if RegKey::predef(hkey)
            .open_subkey_with_flags(&app.registry_subkey, KEY_READ | KEY_WOW64_64KEY)
            .is_ok()
            || RegKey::predef(hkey)
                .open_subkey_with_flags(&app.registry_subkey, reg_flag)
                .is_ok()
        {
            push_item(
                ResidualKind::RegistryKey,
                format!(r"{}\{}", hive_full, app.registry_subkey),
                None,
                0,
                ResidualConfidence::High,
                "卸载列表注册表项残留",
            );
        }
    }

    // 5. Software Registry Keys (`HKCU\Software`, `HKLM\SOFTWARE`, `HKLM\SOFTWARE\WOW6432Node`)
    let reg_software_roots: [(HKEY, &str, &str); 3] = [
        (HKEY_CURRENT_USER, "HKEY_CURRENT_USER", r"Software"),
        (HKEY_LOCAL_MACHINE, "HKEY_LOCAL_MACHINE", r"SOFTWARE"),
        (
            HKEY_LOCAL_MACHINE,
            "HKEY_LOCAL_MACHINE",
            r"SOFTWARE\WOW6432Node",
        ),
    ];

    let reg_root_count = reg_software_roots.len();
    for (root_idx, (root_hkey, hive_label, soft_subkey)) in reg_software_roots.into_iter().enumerate()
    {
        let base_pct = 55 + (root_idx * 33) / reg_root_count;
        let span_pct = 33 / reg_root_count;
        let stage_label = format!(r"正在扫描注册表 {}\{}...", hive_label, soft_subkey);
        emit(
            &mut on_progress,
            base_pct as u8,
            &stage_label,
            &format!(r"{}\{}", hive_label, soft_subkey),
        );

        let root = RegKey::predef(root_hkey);
        let Ok(soft_key) = root.open_subkey_with_flags(soft_subkey, KEY_READ | KEY_WOW64_64KEY)
        else {
            continue;
        };

        let subkeys: Vec<String> = soft_key.enum_keys().flatten().collect();
        let total_keys = subkeys.len().max(1);
        let mut last_emit = Instant::now();

        for (k_idx, key_name) in subkeys.into_iter().enumerate() {
            if k_idx % 20 == 0 || last_emit.elapsed() >= Duration::from_millis(25) {
                let pct = base_pct + (k_idx * span_pct) / total_keys;
                emit(
                    &mut on_progress,
                    (pct.min(88)) as u8,
                    &stage_label,
                    &format!(r"{}\{}\{}", hive_label, soft_subkey, key_name),
                );
                last_emit = Instant::now();
            }

            let key_lower = key_name.to_ascii_lowercase();

            // Check `<Software>\<Publisher>\<AppName>`
            if let Some(pub_name) = &profile.publisher_clean {
                if key_lower == *pub_name || compact_alnum(&key_lower) == compact_alnum(pub_name) {
                    if let Ok(pub_key) =
                        soft_key.open_subkey_with_flags(&key_name, KEY_READ | KEY_WOW64_64KEY)
                    {
                        for sub_name in pub_key.enum_keys().flatten() {
                            if let Some(conf) = match_name_confidence(&sub_name, &profile, true) {
                                push_item(
                                    ResidualKind::RegistryKey,
                                    format!(
                                        r"{}\{}\{}\{}",
                                        hive_label, soft_subkey, key_name, sub_name
                                    ),
                                    None,
                                    0,
                                    conf,
                                    "软件配置注册表项 (发行商子项)",
                                );
                            }
                        }
                    }
                    continue;
                }
            }

            if is_protected_shared_name(&key_lower) || key_lower == "classes" || key_lower == "policies" || key_lower == "wow6432node" {
                continue;
            }

            if let Some(conf) = match_name_confidence(&key_name, &profile, false) {
                push_item(
                    ResidualKind::RegistryKey,
                    format!(r"{}\{}\{}", hive_label, soft_subkey, key_name),
                    None,
                    0,
                    conf,
                    "软件配置注册表项",
                );
            }
        }
    }

    // 6. Registry Values pointing directly into InstallLocation (Run startup, MuiCache, Compatibility Store)
    if let Some(loc_lower) = &profile.install_location_lower {
        let loc_with_slash = format!(r"{}\", loc_lower);
        let value_locations: [(HKEY, &str, &str, &str); 4] = [
            (
                HKEY_CURRENT_USER,
                "HKEY_CURRENT_USER",
                r"Software\Microsoft\Windows\CurrentVersion\Run",
                "开机自启注册表残留",
            ),
            (
                HKEY_LOCAL_MACHINE,
                "HKEY_LOCAL_MACHINE",
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
                "系统开机自启注册表残留",
            ),
            (
                HKEY_CURRENT_USER,
                "HKEY_CURRENT_USER",
                r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache",
                "Shell MuiCache 路径缓存残留",
            ),
            (
                HKEY_CURRENT_USER,
                "HKEY_CURRENT_USER",
                r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store",
                "兼容性助手执行记录残留",
            ),
        ];

        let val_total = value_locations.len();
        for (v_idx, (vhkey, vhive, vsub, reason)) in value_locations.into_iter().enumerate() {
            let pct = 88 + ((v_idx * 10) / val_total) as u8;
            emit(
                &mut on_progress,
                pct,
                "正在检查自启动与系统缓存注册表值...",
                &format!(r"{}\{}", vhive, vsub),
            );
            if let Ok(k) =
                RegKey::predef(vhkey).open_subkey_with_flags(vsub, KEY_READ | KEY_WOW64_64KEY)
            {
                for (val_name, reg_val) in k.enum_values().flatten() {
                    let val_name_lower = val_name.to_ascii_lowercase();
                    let val_str = String::from_utf8_lossy(&reg_val.bytes).to_ascii_lowercase();
                    if val_name_lower.starts_with(&loc_with_slash)
                        || val_str.contains(&loc_with_slash)
                    {
                        push_item(
                            ResidualKind::RegistryValue,
                            format!(r"{}\{}", vhive, vsub),
                            Some(val_name),
                            0,
                            ResidualConfidence::High,
                            reason,
                        );
                    }
                }
            }
        }
    }

    // 7. Windows Background Services (`HKLM\SYSTEM\CurrentControlSet\Services`)
    emit(
        &mut on_progress,
        92,
        "正在扫描 Windows 后台服务残留...",
        r"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Services",
    );
    if let Ok(services_key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(
        r"SYSTEM\CurrentControlSet\Services",
        KEY_READ | KEY_WOW64_64KEY,
    ) {
        let loc_with_slash = profile
            .install_location_lower
            .as_deref()
            .map(|l| format!(r"{}\", l));

        for svc_name in services_key.enum_keys().flatten() {
            let Ok(svc_key) = services_key.open_subkey_with_flags(&svc_name, KEY_READ | KEY_WOW64_64KEY) else {
                continue;
            };
            // Skip kernel/filesystem drivers (Type 1 = KernelDriver, 2 = FileSystemDriver)
            let svc_type: u32 = svc_key.get_value("Type").unwrap_or(0);
            if svc_type == 1 || svc_type == 2 {
                continue;
            }
            let raw_img: String = svc_key.get_value("ImagePath").unwrap_or_default();
            if raw_img.trim().is_empty() {
                continue;
            }
            let img_expanded = expand_env_vars(&raw_img).to_ascii_lowercase();
            let is_system_binary = img_expanded.contains(r"\windows\system32\")
                || img_expanded.contains(r"\windows\syswow64\")
                || img_expanded.starts_with(r"system32\")
                || img_expanded.starts_with(r"\systemroot\")
                || img_expanded.contains("svchost.exe");

            let matched_by_loc = loc_with_slash
                .as_deref()
                .is_some_and(|loc| img_expanded.contains(loc));

            let matched_conf = if matched_by_loc {
                Some(ResidualConfidence::High)
            } else if !is_system_binary {
                let display_name: String = svc_key.get_value("DisplayName").unwrap_or_default();
                let name_hit = match_name_confidence(&svc_name, &profile, false)
                    == Some(ResidualConfidence::High);
                let disp_hit = !display_name.is_empty()
                    && !display_name.starts_with('@')
                    && match_name_confidence(&display_name, &profile, false)
                        == Some(ResidualConfidence::High);
                if name_hit || disp_hit {
                    Some(ResidualConfidence::Medium)
                } else {
                    None
                }
            } else {
                None
            };

            if let Some(conf) = matched_conf {
                let start_mode: u32 = svc_key.get_value("Start").unwrap_or(3);
                let start_label = match start_mode {
                    2 => "自动启动",
                    3 => "手动启动",
                    4 => "已禁用",
                    _ => "后台服务",
                };
                push_item(
                    ResidualKind::WindowsService,
                    format!(r"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Services\{}", svc_name),
                    Some(svc_name),
                    0,
                    conf,
                    &format!("Windows 后台服务残留 ({})", start_label),
                );
            }
        }
    }

    // 8. Windows Scheduled Tasks (`C:\Windows\System32\Tasks`)
    emit(
        &mut on_progress,
        96,
        "正在扫描系统计划任务残留...",
        r"C:\Windows\System32\Tasks",
    );
    let tasks_root = std::env::var("SystemRoot")
        .map(|sr| PathBuf::from(sr).join("System32").join("Tasks"))
        .unwrap_or_else(|_| PathBuf::from(r"C:\Windows\System32\Tasks"));
    if tasks_root.is_dir() {
        let loc_with_slash = profile
            .install_location_lower
            .as_deref()
            .map(|l| format!(r"{}\", l));
        scan_scheduled_tasks_dir(
            &tasks_root,
            &tasks_root,
            &profile,
            loc_with_slash.as_deref(),
            &mut push_item,
        );
    }

    // Sort: High confidence first, then Directories/Files, then Services/Tasks, then Registry
    items.sort_by(|a, b| {
        let conf_ord = (a.confidence == ResidualConfidence::Medium)
            .cmp(&(b.confidence == ResidualConfidence::Medium));
        conf_ord.then_with(|| a.path.cmp(&b.path))
    });

    emit(&mut on_progress, 100, "残留扫描完成", "");

    items
}

fn read_task_xml_text(path: &Path) -> Option<String> {
    let meta = path.metadata().ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > 128 * 1024 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let mut u16s = Vec::with_capacity((bytes.len() - 2) / 2);
        for chunk in bytes[2..].chunks_exact(2) {
            u16s.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        Some(String::from_utf16_lossy(&u16s))
    } else {
        Some(String::from_utf8_lossy(&bytes).to_string())
    }
}

fn scan_scheduled_tasks_dir<F>(
    root: &Path,
    dir: &Path,
    profile: &MatchProfile,
    loc_with_slash: Option<&str>,
    push_item: &mut F,
) where
    F: FnMut(ResidualKind, String, Option<String>, u64, ResidualConfidence, &str),
{
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let rel_str = rel.to_string_lossy().replace('/', "\\");
        let rel_lower = rel_str.to_ascii_lowercase();

        // Never scan built-in Microsoft Windows/Office system task folders
        if rel_lower == "microsoft\\windows"
            || rel_lower.starts_with("microsoft\\windows\\")
            || rel_lower == "microsoft\\office"
            || rel_lower.starts_with("microsoft\\office\\")
        {
            continue;
        }

        if path.is_dir() {
            scan_scheduled_tasks_dir(root, &path, profile, loc_with_slash, push_item);
            continue;
        }

        let task_name_full = format!(r"\{}", rel_str);
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");

        let mut matched_conf: Option<ResidualConfidence> = None;

        // 1. Check XML command content against app's InstallLocation (High confidence)
        if let Some(loc) = loc_with_slash {
            if let Some(xml) = read_task_xml_text(&path) {
                if xml.to_ascii_lowercase().contains(loc) {
                    matched_conf = Some(ResidualConfidence::High);
                }
            }
        }

        // 2. Fallback: match task name or parent folder name outside `\Microsoft\`
        if matched_conf.is_none() && !rel_lower.starts_with("microsoft\\") {
            let parent_name = rel
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("");
            let file_hit = match_name_confidence(file_name, profile, false)
                == Some(ResidualConfidence::High);
            let folder_hit = !parent_name.is_empty()
                && match_name_confidence(parent_name, profile, false)
                    == Some(ResidualConfidence::High);
            if file_hit || folder_hit {
                matched_conf = Some(ResidualConfidence::Medium);
            }
        }

        if let Some(conf) = matched_conf {
            push_item(
                ResidualKind::ScheduledTask,
                task_name_full,
                Some(path.to_string_lossy().to_string()),
                0,
                conf,
                "系统计划任务残留",
            );
        }
    }
}

fn collect_shortcut_dirs() -> Vec<(PathBuf, &'static str)> {
    let mut dirs: Vec<(PathBuf, &'static str)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let mut add_dir = |p: PathBuf, label: &'static str| {
        if !p.is_dir() {
            return;
        }
        let key = trim_trailing_slashes(&p.to_string_lossy()).to_ascii_lowercase();
        if !key.is_empty() && seen.insert(key) {
            dirs.push((p, label));
        }
    };

    if let Ok(appdata) = std::env::var("APPDATA") {
        add_dir(
            PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"),
            "当前用户开始菜单快捷方式",
        );
    }
    if let Ok(progdata) = std::env::var("ProgramData") {
        add_dir(
            PathBuf::from(progdata).join(r"Microsoft\Windows\Start Menu\Programs"),
            "系统公共开始菜单快捷方式",
        );
    }

    // Real Desktop folder from Windows User Shell Folders (handles OneDrive / custom Desktop redirects)
    if let Ok(usf) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
        KEY_READ,
    ) {
        if let Ok(raw_desktop) = usf.get_value::<String, _>("Desktop") {
            let expanded = expand_env_vars(&raw_desktop);
            if !expanded.trim().is_empty() {
                add_dir(PathBuf::from(expanded), "桌面快捷方式");
            }
        }
    }
    if let Ok(userprofile) = std::env::var("USERPROFILE") {
        add_dir(PathBuf::from(&userprofile).join("Desktop"), "桌面快捷方式");
        add_dir(
            PathBuf::from(userprofile).join("OneDrive").join("Desktop"),
            "桌面快捷方式",
        );
    }

    // Common / Public Desktop folder
    if let Ok(usf_lm) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
        KEY_READ | KEY_WOW64_64KEY,
    ) {
        if let Ok(raw_common) = usf_lm.get_value::<String, _>("Common Desktop") {
            let expanded = expand_env_vars(&raw_common);
            if !expanded.trim().is_empty() {
                add_dir(PathBuf::from(expanded), "公共桌面快捷方式");
            }
        }
    }
    if let Ok(public_dir) = std::env::var("PUBLIC") {
        add_dir(PathBuf::from(public_dir).join("Desktop"), "公共桌面快捷方式");
    }
    add_dir(PathBuf::from(r"C:\Users\Public\Desktop"), "公共桌面快捷方式");

    dirs
}

/// Checks whether a `.lnk` or `.url` shortcut file references a target inside `install_location_lower`
fn shortcut_points_to_install_location(path: &Path, install_location_lower: &str) -> bool {
    if install_location_lower.len() < 4 {
        return false;
    }
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if !meta.is_file() || meta.len() == 0 || meta.len() > 64 * 1024 {
        return false;
    }
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };

    let loc_with_slash = format!(r"{}\", install_location_lower);

    // 1. Check ASCII / UTF-8 text (covers `.url` files and ANSI path fields inside `.lnk`)
    let ascii_lower = String::from_utf8_lossy(&bytes).to_ascii_lowercase();
    if ascii_lower.contains(&loc_with_slash) {
        return true;
    }

    // 2. Check UTF-16LE embedded strings inside `.lnk` binary format (covers Unicode & Chinese paths)
    if bytes.len() >= 4 {
        let mut u16_buf: Vec<u16> = Vec::with_capacity(bytes.len() / 2);
        for chunk in bytes.chunks_exact(2) {
            u16_buf.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        let utf16_lower = String::from_utf16_lossy(&u16_buf).to_ascii_lowercase();
        if utf16_lower.contains(&loc_with_slash) {
            return true;
        }
    }

    false
}

pub fn clean_selected_residuals(
    app_name: &str,
    targets: &[CleanTarget],
    schedule_reboot_on_lock: bool,
    use_recycle_bin: bool,
    backup_registry: bool,
) -> CleanReport {
    let protected_roots = build_protected_roots();
    let mut deleted_count = 0usize;
    let mut freed_bytes = 0u64;
    let mut scheduled_reboot_paths: Vec<String> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    // Prepare backup directory in %LOCALAPPDATA%\Plumewipe\Backups\<timestamp> ONLY when enabled
    let has_registry_targets = targets.iter().any(|t| {
        matches!(
            t.kind,
            ResidualKind::RegistryKey | ResidualKind::RegistryValue | ResidualKind::WindowsService
        )
    });

    let backup_dir_path: Option<PathBuf> = if backup_registry && has_registry_targets {
        std::env::var("LOCALAPPDATA").ok().and_then(|local| {
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let safe_app: String = app_name
                .chars()
                .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
                .take(32)
                .collect();
            let dir = PathBuf::from(local)
                .join("Plumewipe")
                .join("Backups")
                .join(format!("{}_{}", safe_app, ts));
            std::fs::create_dir_all(&dir).ok().map(|_| dir)
        })
    } else {
        None
    };

    for (idx, target) in targets.iter().enumerate() {
        match target.kind {
            ResidualKind::Directory => {
                let clean_path = trim_trailing_slashes(&target.path);
                let lower = clean_path.to_ascii_lowercase();
                if protected_roots.contains(&lower) || !is_safe_specific_directory(&clean_path) {
                    errors.push(format!("安全拦截：拒绝删除受保护目录 {}", clean_path));
                    continue;
                }
                let p = Path::new(&clean_path);
                if !p.exists() {
                    continue;
                }
                let sz = fast_directory_size(p, 25_000);
                clear_readonly_recursive(p);
                let del_res = if use_recycle_bin {
                    move_to_recycle_bin(p)
                } else {
                    std::fs::remove_dir_all(p).map_err(|e| friendly_io_err(&e))
                };
                match del_res {
                    Ok(_) => {
                        deleted_count += 1;
                        freed_bytes = freed_bytes.saturating_add(sz);
                        try_remove_empty_parent_dir(p, &protected_roots);
                    }
                    Err(e) => {
                        if schedule_reboot_on_lock && force_remove::schedule_delete_on_reboot(p) {
                            scheduled_reboot_paths.push(clean_path);
                        } else {
                            errors.push(format!("删除目录失败 {} ({})", clean_path, e));
                        }
                    }
                }
            }
            ResidualKind::File => {
                let clean_path = trim_trailing_slashes(&target.path);
                let p = Path::new(&clean_path);
                if !p.exists() {
                    continue;
                }
                let sz = p.metadata().map(|m| m.len()).unwrap_or(0);
                if let Ok(meta) = p.metadata() {
                    let mut perms = meta.permissions();
                    if perms.readonly() {
                        perms.set_readonly(false);
                        let _ = std::fs::set_permissions(p, perms);
                    }
                }
                let del_res = if use_recycle_bin {
                    move_to_recycle_bin(p)
                } else {
                    std::fs::remove_file(p).map_err(|e| friendly_io_err(&e))
                };
                match del_res {
                    Ok(_) => {
                        deleted_count += 1;
                        freed_bytes = freed_bytes.saturating_add(sz);
                    }
                    Err(e) => {
                        if schedule_reboot_on_lock && force_remove::schedule_delete_on_reboot(p) {
                            scheduled_reboot_paths.push(clean_path);
                        } else {
                            errors.push(format!("删除文件失败 {} ({})", clean_path, e));
                        }
                    }
                }
            }
            ResidualKind::RegistryKey => {
                if let Some(bdir) = &backup_dir_path {
                    let reg_file = bdir.join(format!("backup_{}.reg", idx + 1));
                    let _ = export_registry_backup(&target.path, &reg_file);
                }

                match delete_registry_key_full(&target.path) {
                    Ok(_) => deleted_count += 1,
                    Err(e) => errors.push(format!("删除注册表项失败 {} ({})", target.path, e)),
                }
            }
            ResidualKind::RegistryValue => {
                let Some(val_name) = &target.value_name else {
                    continue;
                };
                if let Some(bdir) = &backup_dir_path {
                    let reg_file = bdir.join(format!("backup_val_{}.reg", idx + 1));
                    let _ = export_registry_backup(&target.path, &reg_file);
                }
                match delete_registry_value_full(&target.path, val_name) {
                    Ok(_) => deleted_count += 1,
                    Err(e) => errors.push(format!(
                        "删除注册表值失败 {}\\{} ({})",
                        target.path, val_name, e
                    )),
                }
            }
            ResidualKind::WindowsService => {
                let svc_name = target
                    .value_name
                    .as_deref()
                    .or_else(|| target.path.rsplit('\\').next())
                    .unwrap_or("")
                    .trim();
                if svc_name.is_empty()
                    || !svc_name
                        .chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ' '))
                {
                    errors.push(format!("安全拦截：无效的 Windows 服务名 {}", target.path));
                    continue;
                }
                if let Some(bdir) = &backup_dir_path {
                    let reg_file = bdir.join(format!("backup_svc_{}.reg", idx + 1));
                    let _ = export_registry_backup(&target.path, &reg_file);
                }
                match stop_and_delete_windows_service(svc_name) {
                    Ok(_) => deleted_count += 1,
                    Err(e) => errors.push(format!("删除 Windows 服务失败 {} ({})", svc_name, e)),
                }
            }
            ResidualKind::ScheduledTask => {
                let task_name = target.path.trim();
                if task_name.is_empty()
                    || task_name.to_ascii_lowercase().starts_with(r"\microsoft\windows\")
                {
                    errors.push(format!("安全拦截：拒绝删除系统内置计划任务 {}", task_name));
                    continue;
                }
                match delete_scheduled_task(task_name) {
                    Ok(_) => deleted_count += 1,
                    Err(e) => errors.push(format!("删除计划任务失败 {} ({})", task_name, e)),
                }
            }
        }
    }

    let backup_str = backup_dir_path.map(|p| p.to_string_lossy().to_string());
    crate::history::append_clean_history(
        app_name,
        deleted_count,
        freed_bytes,
        use_recycle_bin,
        backup_str.clone(),
    );

    CleanReport {
        deleted_count,
        freed_bytes,
        backup_dir: backup_str,
        scheduled_reboot_paths,
        errors,
    }
}

fn friendly_io_err(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(5) => "权限不足，请确认以管理员身份运行".into(),
        Some(32) | Some(33) => "文件正被其他进程占用".into(),
        Some(2) | Some(3) => "目标路径不存在".into(),
        Some(145) => "目录非空（内部仍有文件被占用）".into(),
        _ => e.to_string(),
    }
}

fn try_remove_empty_parent_dir(deleted_path: &Path, protected_roots: &HashSet<String>) {
    let Some(parent) = deleted_path.parent() else {
        return;
    };
    let parent_str = trim_trailing_slashes(&parent.to_string_lossy());
    let parent_lower = parent_str.to_ascii_lowercase();
    if protected_roots.contains(&parent_lower) || !is_safe_specific_directory(&parent_str) {
        return;
    }
    if let Ok(mut rd) = std::fs::read_dir(parent) {
        if rd.next().is_none() {
            let _ = std::fs::remove_dir(parent);
        }
    }
}

fn move_to_recycle_bin(path: &Path) -> Result<(), String> {
    // SHFileOperationW requires a double-null-terminated UTF-16 string
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    wide.push(0);
    wide.push(0);

    let mut op = SHFILEOPSTRUCTW {
        hwnd: null_mut(),
        wFunc: FO_DELETE,
        pFrom: wide.as_ptr(),
        pTo: null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: null_mut(),
        lpszProgressTitle: null(),
    };

    let code = unsafe { SHFileOperationW(&mut op) };
    if code == 0 && op.fAnyOperationsAborted == 0 {
        Ok(())
    } else {
        Err(format!("移入回收站失败 (错误码 {})", code))
    }
}

fn export_registry_backup(full_key: &str, out_file: &Path) -> Result<(), ()> {
    let short_key = full_key
        .replacen("HKEY_LOCAL_MACHINE\\", "HKLM\\", 1)
        .replacen("HKEY_CURRENT_USER\\", "HKCU\\", 1);
    let _ = Command::new("reg.exe")
        .args([
            "export",
            &short_key,
            &out_file.to_string_lossy(),
            "/y",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    Ok(())
}

fn stop_and_delete_windows_service(svc_name: &str) -> Result<(), String> {
    let _ = Command::new("sc.exe")
        .args(["stop", svc_name])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    std::thread::sleep(Duration::from_millis(350));

    let out = Command::new("sc.exe")
        .args(["delete", svc_name])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("无法调用 sc.exe: {}", e))?;

    if out.status.success() {
        return Ok(());
    }
    let code = out.status.code().unwrap_or(-1);
    // 1060 = service does not exist (already removed)
    if code == 1060 {
        return Ok(());
    }
    if code == 5 {
        return Err("权限不足，请以管理员身份运行".into());
    }
    Err(format!("sc.exe 返回错误码 {}", code))
}

fn delete_scheduled_task(task_name: &str) -> Result<(), String> {
    let out = Command::new("schtasks.exe")
        .args(["/Delete", "/TN", task_name, "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("无法调用 schtasks.exe: {}", e))?;

    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let msg = if !stderr.is_empty() { stderr } else { stdout };
    if msg.to_ascii_lowercase().contains("cannot find") || msg.contains("找不到") {
        return Ok(());
    }
    Err(if msg.is_empty() {
        "权限不足或任务受系统保护，请以管理员身份运行".into()
    } else {
        msg
    })
}

fn split_hive_and_subkey(full_path: &str) -> Result<(HKEY, &str), String> {
    let trimmed = full_path.trim_matches('\\');
    let Some((hive_str, subkey)) = trimmed.split_once('\\') else {
        return Err("无效的注册表路径".into());
    };
    if subkey.is_empty() || !subkey.contains('\\') && subkey.eq_ignore_ascii_case("software") {
        return Err("安全拦截：禁止删除顶级注册表分支".into());
    }
    let hkey = match hive_str.to_ascii_uppercase().as_str() {
        "HKEY_LOCAL_MACHINE" | "HKLM" => HKEY_LOCAL_MACHINE,
        "HKEY_CURRENT_USER" | "HKCU" => HKEY_CURRENT_USER,
        _ => return Err(format!("不支持的注册表根键: {}", hive_str)),
    };
    Ok((hkey, subkey))
}

fn delete_registry_key_full(full_path: &str) -> Result<(), String> {
    let (hkey, subkey) = split_hive_and_subkey(full_path)?;
    let root = RegKey::predef(hkey);
    root.delete_subkey_all(subkey)
        .map_err(|e| friendly_io_err(&e))
}

fn delete_registry_value_full(full_key_path: &str, value_name: &str) -> Result<(), String> {
    let (hkey, subkey) = split_hive_and_subkey(full_key_path)?;
    let root = RegKey::predef(hkey);
    let key = root
        .open_subkey_with_flags(subkey, KEY_SET_VALUE | KEY_WOW64_64KEY)
        .map_err(|e| friendly_io_err(&e))?;
    key.delete_value(value_name)
        .map_err(|e| friendly_io_err(&e))
}

fn clear_readonly_recursive(path: &Path) {
    if let Ok(meta) = path.metadata() {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(path, perms);
        }
        if meta.is_dir() {
            if let Ok(entries) = std::fs::read_dir(path) {
                for entry in entries.flatten() {
                    clear_readonly_recursive(&entry.path());
                }
            }
        }
    }
}

fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
}

fn is_valid_token_len(s: &str, under_publisher: bool) -> bool {
    let count = s.chars().count();
    if under_publisher || has_cjk(s) {
        count >= 2
    } else {
        count >= 3
    }
}

fn build_match_profile(app: &InstalledApp) -> MatchProfile {
    let mut exact_names: Vec<String> = Vec::new();
    let mut compact_names: Vec<String> = Vec::new();

    let cleaned_title = strip_version_and_arch(&app.name);
    if is_valid_token_len(&cleaned_title, true) && !is_protected_shared_name(&cleaned_title) {
        exact_names.push(cleaned_title.clone());
        let c = compact_alnum(&cleaned_title);
        if c.chars().count() >= 4 || (has_cjk(&c) && c.chars().count() >= 2) {
            compact_names.push(c);
        }
    }

    let raw_lower = app.name.trim().to_ascii_lowercase();
    if is_valid_token_len(&raw_lower, true)
        && !exact_names.contains(&raw_lower)
        && !is_protected_shared_name(&raw_lower)
    {
        exact_names.push(raw_lower);
    }

    let install_location_lower = if !app.install_location.is_empty()
        && is_safe_specific_directory(&app.install_location)
    {
        let clean_loc = trim_trailing_slashes(&app.install_location);
        if let Some(leaf) = Path::new(&clean_loc).file_name().and_then(|n| n.to_str()) {
            let leaf_clean = strip_version_and_arch(leaf);
            if is_valid_token_len(&leaf_clean, true)
                && !is_protected_shared_name(&leaf_clean)
                && !matches!(
                    leaf_clean.as_str(),
                    "app" | "bin" | "client" | "current" | "release" | "program"
                )
            {
                if !exact_names.contains(&leaf_clean) {
                    exact_names.push(leaf_clean.clone());
                }
                let c = compact_alnum(&leaf_clean);
                if (c.chars().count() >= 4 || (has_cjk(&c) && c.chars().count() >= 2))
                    && !compact_names.contains(&c)
                {
                    compact_names.push(c);
                }
            }
        }
        Some(clean_loc.to_ascii_lowercase())
    } else {
        None
    };

    let publisher_clean = clean_publisher_name(&app.publisher);

    MatchProfile {
        exact_names,
        compact_names,
        publisher_clean,
        install_location_lower,
    }
}

fn match_name_confidence(
    candidate: &str,
    profile: &MatchProfile,
    under_publisher: bool,
) -> Option<ResidualConfidence> {
    let cand_lower = candidate.trim().to_ascii_lowercase();
    if !is_valid_token_len(&cand_lower, under_publisher) || is_protected_shared_name(&cand_lower) {
        return None;
    }

    let cand_stripped = strip_version_and_arch(&cand_lower);
    for exact in &profile.exact_names {
        if !is_valid_token_len(exact, under_publisher) {
            continue;
        }
        if cand_lower == *exact || (!cand_stripped.is_empty() && cand_stripped == *exact) {
            return Some(ResidualConfidence::High);
        }
    }

    let cand_compact = compact_alnum(&cand_lower);
    let min_compact = if has_cjk(&cand_compact) { 2 } else { 4 };
    if cand_compact.chars().count() >= min_compact {
        for comp in &profile.compact_names {
            if cand_compact == *comp {
                return Some(ResidualConfidence::High);
            }
            // Prefix/contains match only if token is reasonably distinctive (>= 6 chars)
            if comp.chars().count() >= 6
                && (cand_compact.starts_with(comp) || comp.starts_with(&cand_compact))
                && cand_compact.chars().count() >= 5
            {
                return Some(ResidualConfidence::Medium);
            }
        }
    }

    None
}

fn strip_version_and_arch(name: &str) -> String {
    let mut s = name.trim().to_ascii_lowercase();
    for tag in [
        "(64-bit)",
        "(32-bit)",
        "(x64)",
        "(x86)",
        "64-bit",
        "32-bit",
        " x64",
        " x86",
    ] {
        s = s.replace(tag, " ");
    }

    // Remove trailing version tokens like `v2.4.1`, `24.09`, `1.0.0.2`
    let tokens: Vec<&str> = s.split_whitespace().collect();
    let mut kept: Vec<&str> = Vec::new();
    for (idx, tok) in tokens.iter().enumerate() {
        let stripped = tok.trim_matches(|c: char| c == '(' || c == ')' || c == '-' || c == ',');
        if stripped.is_empty() {
            continue;
        }
        let without_v = stripped.strip_prefix('v').unwrap_or(stripped);
        let looks_like_ver = idx > 0
            && without_v
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.' || c == '_' || c == '-');
        if looks_like_ver && without_v.chars().any(|c| c.is_ascii_digit()) {
            break;
        }
        kept.push(stripped);
    }

    kept.join(" ").trim().to_string()
}

fn clean_publisher_name(raw: &str) -> Option<String> {
    let mut s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    for suffix in [
        ", inc.",
        " inc.",
        " inc",
        ", llc",
        " llc",
        ", ltd.",
        " co., ltd.",
        " co.,ltd.",
        " ltd.",
        " ltd",
        " corporation",
        " corp.",
        " corp",
        " gmbh",
        " software",
        " technologies",
    ] {
        if s.ends_with(suffix) {
            let new_len = s.len() - suffix.len();
            s.truncate(new_len);
            s = s.trim().trim_end_matches(',').trim().to_string();
        }
    }
    if s.chars().count() < 2 || s == "microsoft" {
        None
    } else {
        Some(s)
    }
}

fn compact_alnum(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn is_protected_shared_name(lower_name: &str) -> bool {
    PROTECTED_SHARED_NAMES
        .iter()
        .any(|p| p.eq_ignore_ascii_case(lower_name))
}
