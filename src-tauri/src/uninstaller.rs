use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JobObjectBasicAccountingInformation, QueryInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, PROCESS_INFORMATION,
    STARTUPINFOW, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use winreg::enums::*;
use winreg::RegKey;

use crate::icon::expand_env_vars;
use crate::models::{InstalledApp, UninstallMonitorResult};

const ERROR_ELEVATION_REQUIRED: u32 = 740;

fn to_wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elevation as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

pub fn restart_as_admin() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {}", e))?;
    let exe_str = exe.to_string_lossy().to_string();
    let verb = to_wide("runas");
    let file = to_wide(&exe_str);

    let res = unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };

    if (res as isize) <= 32 {
        return Err("用户取消了管理员权限提权请求或启动失败".into());
    }

    std::process::exit(0);
}

pub fn open_install_folder(path: &str) -> Result<(), String> {
    let expanded = expand_env_vars(path.trim().trim_matches('"'));
    if expanded.is_empty() {
        return Err("该程序未记录安装目录".into());
    }

    let p = Path::new(&expanded);
    if !p.exists() {
        return Err(format!("路径不存在: {}", expanded));
    }

    let explorer = to_wide("explorer.exe");
    let params = if p.is_file() {
        to_wide(&format!("/select,\"{}\"", expanded))
    } else {
        to_wide(&format!("\"{}\"", expanded))
    };
    let verb = to_wide("open");

    let res = unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            explorer.as_ptr(),
            params.as_ptr(),
            null(),
            SW_SHOWNORMAL,
        )
    };

    if (res as isize) <= 32 {
        return Err("无法打开资源管理器".into());
    }
    Ok(())
}

pub fn open_registry_key(full_registry_path: &str) -> Result<(), String> {
    if full_registry_path.trim().is_empty() {
        return Err("注册表路径为空".into());
    }

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (regedit_key, _) = hkcu
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Applets\Regedit")
        .map_err(|e| format!("无法写入 Regedit 配置: {}", e))?;

    // Preserve localized "Computer" / "计算机" root prefix if already stored by Regedit
    let existing_last: String = regedit_key.get_value("LastKey").unwrap_or_default();
    let root_prefix = existing_last
        .split('\\')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("计算机");

    let target_last_key = format!(r"{}\{}", root_prefix, full_registry_path.trim_matches('\\'));
    regedit_key
        .set_value("LastKey", &target_last_key)
        .map_err(|e| format!("设置 LastKey 失败: {}", e))?;

    let verb = to_wide("open");
    let file = to_wide("regedit.exe");
    let params = to_wide("-m");

    let res = unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            null(),
            SW_SHOWNORMAL,
        )
    };

    if (res as isize) <= 32 {
        // Retry with runas if regedit requires UAC elevation
        let runas = to_wide("runas");
        let res2 = unsafe {
            ShellExecuteW(
                null_mut(),
                runas.as_ptr(),
                file.as_ptr(),
                params.as_ptr(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        if (res2 as isize) <= 32 {
            return Err("启动注册表编辑器失败".into());
        }
    }

    Ok(())
}

/// Converts `MsiExec.exe /I{GUID}` to `MsiExec.exe /X{GUID}` (Geek Uninstaller pro behavior)
pub fn normalize_uninstall_command(raw: &str, is_msi: bool) -> String {
    let mut cmd = expand_env_vars(raw.trim());
    if is_msi || cmd.to_ascii_lowercase().contains("msiexec") {
        // Replace `/I{` or `/I ` or `/i{` or `/i ` with `/X`
        for pat in [" /I{", " /i{", "\t/I{", "\t/i{"] {
            if let Some(pos) = cmd.find(pat) {
                cmd.replace_range(pos..pos + 3, " /X");
            }
        }
        for pat in [" /I ", " /i "] {
            if let Some(pos) = cmd.find(pat) {
                cmd.replace_range(pos..pos + 4, " /X ");
            }
        }
    }
    cmd
}

/// Splits a raw Windows command line into `(exe_path, args)` handling unquoted paths with spaces
pub fn split_exe_and_args(cmd: &str) -> (String, String) {
    let trimmed = cmd.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        if let Some(end_q) = rest.find('"') {
            let exe = rest[..end_q].trim().to_string();
            let args = rest[end_q + 1..].trim().to_string();
            return (exe, args);
        }
    }

    let lower = trimmed.to_ascii_lowercase();
    if let Some(pos) = lower.find(".exe") {
        let split_at = pos + 4;
        let exe = trimmed[..split_at].trim().to_string();
        let args = trimmed[split_at..].trim().to_string();
        return (exe, args);
    }

    if let Some(space_idx) = trimmed.find(char::is_whitespace) {
        (
            trimmed[..space_idx].to_string(),
            trimmed[space_idx..].trim().to_string(),
        )
    } else {
        (trimmed.to_string(), String::new())
    }
}

/// Inspects the first 128 KB and last 128 KB of an uninstaller binary for NSIS / Inno Setup markers.
fn peek_exe_installer_signature(exe_path: &str) -> Option<&'static str> {
    use std::io::{Read, Seek, SeekFrom};

    let p = Path::new(exe_path);
    let mut file = std::fs::File::open(p).ok()?;
    let len = file.metadata().ok()?.len();
    if len == 0 || len > 32 * 1024 * 1024 {
        return None;
    }

    const CHUNK: usize = 128 * 1024;
    let mut buf = Vec::with_capacity(CHUNK * 2);

    let head_len = (len as usize).min(CHUNK);
    let mut head = vec![0u8; head_len];
    if file.read_exact(&mut head).is_ok() {
        buf.extend_from_slice(&head);
    }

    if len as usize > CHUNK {
        let tail_start = len.saturating_sub(CHUNK as u64);
        if file.seek(SeekFrom::Start(tail_start)).is_ok() {
            let mut tail = Vec::with_capacity(CHUNK);
            if file.read_to_end(&mut tail).is_ok() {
                buf.extend_from_slice(&tail);
            }
        }
    }

    let contains_bytes = |haystack: &[u8], needle: &[u8]| -> bool {
        haystack.windows(needle.len()).any(|w| w == needle)
    };

    if contains_bytes(&buf, b"Inno Setup") || contains_bytes(&buf, b"InnoSetupLdrWindow") {
        return Some("InnoSetup");
    }
    if contains_bytes(&buf, b"NullsoftInst")
        || contains_bytes(&buf, b"Nullsoft.NSIS")
        || contains_bytes(&buf, b"NSIS Error")
    {
        return Some("NSIS");
    }

    None
}

/// Detects installer technology, recommended silent arguments, and whether unattended silent uninstall is supported.
pub fn detect_installer_profile(
    uninstall_str: &str,
    quiet_str: &str,
    is_msi: bool,
    has_inno_reg: bool,
) -> (String, String, bool) {
    let raw_cmd = if !uninstall_str.is_empty() {
        uninstall_str
    } else {
        quiet_str
    };
    let expanded = expand_env_vars(raw_cmd.trim());
    let lower = expanded.to_ascii_lowercase();
    let (exe_part, _) = split_exe_and_args(&expanded);
    let exe_lower = exe_part.to_ascii_lowercase();

    let installer_type = if is_msi || lower.contains("msiexec") {
        "MSI".to_string()
    } else if has_inno_reg
        || exe_lower.ends_with("\\unins000.exe")
        || exe_lower.ends_with("\\unins001.exe")
        || exe_lower.ends_with("\\unins002.exe")
        || exe_lower == "unins000.exe"
    {
        "InnoSetup".to_string()
    } else if exe_lower.ends_with("\\update.exe") && lower.contains("--uninstall") {
        "Squirrel".to_string()
    } else if lower.contains("installshield")
        || lower.contains("isuninst")
        || lower.contains("installshield installation information")
    {
        "InstallShield".to_string()
    } else if !is_system_command_exe(&exe_part)
        && (exe_part.contains('\\') || exe_part.contains('/'))
        && Path::new(&exe_part).is_file()
    {
        match peek_exe_installer_signature(&exe_part) {
            Some(sig) => sig.to_string(),
            None => {
                if exe_lower.contains("nsis") {
                    "NSIS".to_string()
                } else {
                    "Custom".to_string()
                }
            }
        }
    } else {
        "Custom".to_string()
    };

    let has_quiet_reg = !quiet_str.trim().is_empty();
    let (silent_hint, can_silent) = match installer_type.as_str() {
        "MSI" => ("/qn /norestart".to_string(), true),
        "InnoSetup" => ("/VERYSILENT /NORESTART".to_string(), true),
        "NSIS" => ("/S".to_string(), true),
        "Squirrel" => ("--uninstall -s".to_string(), true),
        "InstallShield" => {
            if has_quiet_reg {
                ("自带静默参数".to_string(), true)
            } else {
                (String::new(), false)
            }
        }
        _ => {
            if has_quiet_reg {
                ("自带静默参数".to_string(), true)
            } else {
                (String::new(), false)
            }
        }
    };

    (installer_type, silent_hint, can_silent)
}

/// Checks whether an app's uninstaller binary or install directory is missing/broken (orphaned entry).
pub fn check_uninstaller_broken(
    uninstall_str: &str,
    quiet_str: &str,
    raw_install_loc: &str,
    resolved_install_loc: &str,
    is_msi: bool,
) -> (bool, String) {
    let raw_cmd = if !uninstall_str.is_empty() {
        uninstall_str
    } else {
        quiet_str
    };
    let normalized = normalize_uninstall_command(raw_cmd, is_msi);
    let (exe_part, _) = split_exe_and_args(&normalized);

    let uninstaller_missing = !exe_part.is_empty()
        && !is_system_command_exe(&exe_part)
        && (exe_part.contains('\\') || exe_part.contains('/'))
        && !Path::new(&exe_part).exists();

    let raw_loc_expanded = expand_env_vars(raw_install_loc.trim().trim_matches('"'));
    let raw_loc_missing = !raw_loc_expanded.is_empty()
        && raw_loc_expanded.len() >= 4
        && (raw_loc_expanded.contains('\\') || raw_loc_expanded.contains('/'))
        && !Path::new(&raw_loc_expanded).exists();

    if uninstaller_missing && (raw_loc_missing || resolved_install_loc.is_empty()) {
        (true, "安装目录与卸载程序均已丢失".to_string())
    } else if uninstaller_missing {
        (true, "官方卸载程序文件已丢失".to_string())
    } else if raw_loc_missing && resolved_install_loc.is_empty() && !is_msi {
        (true, "注册的安装目录已不存在".to_string())
    } else {
        (false, String::new())
    }
}

/// Builds the final uninstall command line, automatically appending silent flags when `prefer_quiet` is true.
pub fn build_effective_uninstall_command(app: &InstalledApp, prefer_quiet: bool) -> Result<String, String> {
    let raw_cmd = if prefer_quiet && !app.quiet_uninstall_string.is_empty() {
        &app.quiet_uninstall_string
    } else if !app.uninstall_string.is_empty() {
        &app.uninstall_string
    } else {
        &app.quiet_uninstall_string
    };
    if raw_cmd.trim().is_empty() {
        return Err("UNINSTALLER_MISSING:该程序未注册可用的卸载命令 (UninstallString)".into());
    }

    let mut cmd = normalize_uninstall_command(raw_cmd, app.is_msi);
    if prefer_quiet && app.quiet_uninstall_string.is_empty() {
        let lower = cmd.to_ascii_lowercase();
        match app.installer_type.as_str() {
            "MSI" => {
                if !lower.contains("/q") {
                    cmd.push_str(" /qn /norestart");
                }
            }
            "InnoSetup" => {
                if !lower.contains("/verysilent") && !lower.contains("/silent") {
                    cmd.push_str(" /VERYSILENT /NORESTART /SUPPRESSMSGBOXES");
                }
            }
            "NSIS" => {
                if !cmd.contains(" /S") && !cmd.ends_with("/S") {
                    cmd.push_str(" /S");
                }
            }
            "Squirrel" => {
                if !lower.contains(" -s") && !lower.ends_with("-s") {
                    cmd.push_str(" -s");
                }
            }
            _ => {}
        }
    }

    Ok(cmd)
}

pub fn preflight_check_uninstaller(app: &InstalledApp) -> Result<(), String> {
    let raw_cmd = if !app.uninstall_string.is_empty() {
        &app.uninstall_string
    } else {
        &app.quiet_uninstall_string
    };
    if raw_cmd.trim().is_empty() {
        return Err("该程序未注册可用的卸载命令 (UninstallString)".into());
    }
    let normalized_cmd = normalize_uninstall_command(raw_cmd, app.is_msi);
    let (exe_part, _) = split_exe_and_args(&normalized_cmd);
    if !is_system_command_exe(&exe_part)
        && (exe_part.contains('\\') || exe_part.contains('/'))
        && !Path::new(&exe_part).exists()
    {
        return Err(format!("未找到官方卸载程序文件：{}", exe_part));
    }
    Ok(())
}

pub fn run_standard_uninstall(
    app: &InstalledApp,
    skip_flag: &AtomicBool,
) -> Result<UninstallMonitorResult, String> {
    run_uninstall_internal(app, skip_flag, false)
}

pub fn run_quiet_or_standard_uninstall(
    app: &InstalledApp,
    skip_flag: &AtomicBool,
) -> Result<UninstallMonitorResult, String> {
    run_uninstall_internal(app, skip_flag, true)
}

fn is_system_command_exe(exe_part: &str) -> bool {
    let lower = exe_part.to_ascii_lowercase();
    lower == "msiexec"
        || lower == "msiexec.exe"
        || lower.ends_with("\\msiexec.exe")
        || lower == "rundll32"
        || lower == "rundll32.exe"
        || lower.ends_with("\\rundll32.exe")
        || lower == "cmd"
        || lower == "cmd.exe"
        || lower == "powershell"
        || lower == "powershell.exe"
}

fn run_uninstall_internal(
    app: &InstalledApp,
    skip_flag: &AtomicBool,
    prefer_quiet: bool,
) -> Result<UninstallMonitorResult, String> {
    skip_flag.store(false, Ordering::SeqCst);

    let normalized_cmd = build_effective_uninstall_command(app, prefer_quiet)?;
    let (exe_part, args_part) = split_exe_and_args(&normalized_cmd);

    // Check if the uninstaller binary actually exists on disk (if it has a path separator)
    if !is_system_command_exe(&exe_part)
        && (exe_part.contains('\\') || exe_part.contains('/'))
        && !Path::new(&exe_part).exists()
    {
        return Err(format!(
            "UNINSTALLER_MISSING:未找到官方卸载程序文件：{}",
            exe_part
        ));
    }

    // Reconstruct a safely quoted command line for CreateProcessW
    let full_cmdline = if exe_part.contains(' ') && !normalized_cmd.trim_start().starts_with('"') {
        if args_part.is_empty() {
            format!("\"{}\"", exe_part)
        } else {
            format!("\"{}\" {}", exe_part, args_part)
        }
    } else {
        normalized_cmd.clone()
    };

    let working_dir = if !app.install_location.is_empty() && Path::new(&app.install_location).is_dir()
    {
        Some(app.install_location.clone())
    } else {
        Path::new(&exe_part)
            .parent()
            .filter(|p| p.is_dir())
            .map(|p| p.to_string_lossy().to_string())
    };

    unsafe {
        // Create a Job Object to track the entire uninstaller process tree (NSIS/Inno temp child processes)
        let job = CreateJobObjectW(null(), null());

        let mut cmd_wide = to_wide(&full_cmdline);
        let dir_wide = working_dir.as_deref().map(to_wide);
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();

        let created = CreateProcessW(
            null(),
            cmd_wide.as_mut_ptr(),
            null(),
            null(),
            0,
            0,
            null(),
            dir_wide.as_ref().map_or(null(), |v| v.as_ptr()),
            &si,
            &mut pi,
        );

        let proc_handle: HANDLE;
        let mut used_job = false;

        if created != 0 {
            if !job.is_null() && AssignProcessToJobObject(job, pi.hProcess) != 0 {
                used_job = true;
            }
            CloseHandle(pi.hThread);
            proc_handle = pi.hProcess;
        } else {
            let err = GetLastError();
            if err == ERROR_ELEVATION_REQUIRED {
                // Fallback to ShellExecuteExW with "runas" UAC elevation
                let verb = to_wide("runas");
                let file = to_wide(&exe_part);
                let params = to_wide(&args_part);
                let mut sei: SHELLEXECUTEINFOW = std::mem::zeroed();
                sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
                sei.fMask = SEE_MASK_NOCLOSEPROCESS;
                sei.lpVerb = verb.as_ptr();
                sei.lpFile = file.as_ptr();
                sei.lpParameters = if args_part.is_empty() {
                    null()
                } else {
                    params.as_ptr()
                };
                sei.lpDirectory = dir_wide.as_ref().map_or(null(), |v| v.as_ptr());
                sei.nShow = SW_SHOWNORMAL;

                if ShellExecuteExW(&mut sei) == 0 {
                    if !job.is_null() {
                        CloseHandle(job);
                    }
                    return Err("卸载程序需要管理员权限，且提权启动被取消或失败".into());
                }
                proc_handle = sei.hProcess;
                if !proc_handle.is_null() && !job.is_null() {
                    if AssignProcessToJobObject(job, proc_handle) != 0 {
                        used_job = true;
                    }
                }
            } else {
                if !job.is_null() {
                    CloseHandle(job);
                }
                if err == 2 || err == 3 {
                    return Err(format!(
                        "UNINSTALLER_MISSING:官方卸载程序路径不存在或已损坏：{}",
                        exe_part
                    ));
                }
                return Err(format!(
                    "启动卸载程序失败 (Win32 错误码 {}): {}",
                    err, full_cmdline
                ));
            }
        }

        // Wait for entire job tree (or main process) to finish, polling every 250ms
        let mut skipped = false;
        loop {
            if skip_flag.load(Ordering::Relaxed) {
                skipped = true;
                break;
            }

            if used_job && !job.is_null() {
                let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = std::mem::zeroed();
                let ok = QueryInformationJobObject(
                    job,
                    JobObjectBasicAccountingInformation,
                    &mut info as *mut _ as *mut _,
                    std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                    null_mut(),
                );
                if ok != 0 && info.ActiveProcesses == 0 {
                    break;
                }
            } else if !proc_handle.is_null() {
                let wait_res = WaitForSingleObject(proc_handle, 0);
                if wait_res == WAIT_OBJECT_0 {
                    break;
                }
            } else {
                break;
            }

            std::thread::sleep(Duration::from_millis(250));
        }

        let mut exit_code: u32 = 0;
        let has_exit_code = if !proc_handle.is_null() && !skipped {
            GetExitCodeProcess(proc_handle, &mut exit_code) != 0
        } else {
            false
        };

        if !proc_handle.is_null() {
            CloseHandle(proc_handle);
        }
        if !job.is_null() {
            CloseHandle(job);
        }

        Ok(UninstallMonitorResult {
            launched: true,
            exit_code: if has_exit_code { Some(exit_code) } else { None },
            skipped_wait: skipped,
            message: if skipped {
                "已跳过等待，立即开始深度残留扫描".into()
            } else {
                "卸载程序进程树已退出，开始深度残留扫描".into()
            },
        })
    }
}
