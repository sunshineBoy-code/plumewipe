use std::collections::HashSet;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::time::Duration;

use jwalk::WalkDir;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_MORE_DATA};
use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};
use windows_sys::Win32::System::RestartManager::{
    RmEndSession, RmGetList, RmRegisterResources, RmStartSession, RM_PROCESS_INFO,
};
use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};

use crate::models::LockingProcess;

const CREATE_NO_WINDOW: u32 = 0x08000000;

fn to_wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn wide_slice_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

/// Uses Windows Restart Manager API (`RmStartSession` -> `RmRegisterResources` -> `RmGetList`)
/// to detect all processes currently locking executables/DLLs inside the given target paths.
pub fn find_locking_processes(paths: &[String]) -> Vec<LockingProcess> {
    let mut candidate_files: Vec<PathBuf> = Vec::new();
    const MAX_FILES: usize = 96;

    for raw in paths {
        if candidate_files.len() >= MAX_FILES {
            break;
        }
        let p = Path::new(raw);
        if !p.exists() {
            continue;
        }
        if p.is_file() {
            candidate_files.push(p.to_path_buf());
            continue;
        }
        if p.is_dir() {
            for entry in WalkDir::new(p)
                .max_depth(4)
                .skip_hidden(false)
                .into_iter()
                .flatten()
            {
                if candidate_files.len() >= MAX_FILES {
                    break;
                }
                if !entry.file_type().is_file() {
                    continue;
                }
                let fp = entry.path();
                let ext = fp
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if matches!(
                    ext.as_str(),
                    "exe" | "dll" | "node" | "pyd" | "ocx" | "ax" | "cpl" | "db" | "sqlite" | "ldb" | "log"
                ) {
                    candidate_files.push(fp);
                }
            }
        }
    }

    if candidate_files.is_empty() {
        return Vec::new();
    }

    let wide_paths: Vec<Vec<u16>> = candidate_files
        .iter()
        .map(|p| to_wide(&p.to_string_lossy()))
        .collect();
    let ptrs: Vec<*const u16> = wide_paths.iter().map(|v| v.as_ptr()).collect();

    unsafe {
        let mut session: u32 = 0;
        let mut session_key = [0u16; 64];
        if RmStartSession(&mut session, 0, session_key.as_mut_ptr()) != 0 {
            return Vec::new();
        }

        let reg_res = RmRegisterResources(
            session,
            ptrs.len() as u32,
            ptrs.as_ptr(),
            0,
            null(),
            0,
            null(),
        );

        let mut results: Vec<LockingProcess> = Vec::new();
        if reg_res == 0 {
            let mut needed: u32 = 0;
            let mut count: u32 = 0;
            let mut reboot_reasons: u32 = 0;

            let first = RmGetList(
                session,
                &mut needed,
                &mut count,
                null_mut(),
                &mut reboot_reasons,
            );

            if first == ERROR_MORE_DATA && needed > 0 {
                let mut infos: Vec<RM_PROCESS_INFO> = vec![std::mem::zeroed(); needed as usize];
                count = needed;
                let second = RmGetList(
                    session,
                    &mut needed,
                    &mut count,
                    infos.as_mut_ptr(),
                    &mut reboot_reasons,
                );

                if second == 0 {
                    let my_pid = std::process::id();
                    let mut seen_pids: HashSet<u32> = HashSet::new();
                    for info in infos.iter().take(count as usize) {
                        let pid = info.Process.dwProcessId;
                        if pid == 0 || pid == my_pid || !seen_pids.insert(pid) {
                            continue;
                        }
                        let app_name = wide_slice_to_string(&info.strAppName);
                        let service_name = wide_slice_to_string(&info.strServiceShortName);
                        let app_type = match info.ApplicationType {
                            1 => "桌面窗口进程",
                            2 => "后台进程",
                            3 => "Windows 服务",
                            4 => "资源管理器",
                            5 => "控制台程序",
                            1000 => "系统关键进程",
                            _ => "运行中进程",
                        }
                        .to_string();

                        results.push(LockingProcess {
                            pid,
                            app_name: if app_name.is_empty() {
                                format!("PID {}", pid)
                            } else {
                                app_name
                            },
                            service_name,
                            app_type,
                        });
                    }
                }
            }
        }

        RmEndSession(session);
        results
    }
}

/// Stops a Windows service (if provided) and terminates the locking process by PID.
pub fn terminate_locking_process(pid: u32, service_name: Option<&str>) -> Result<(), String> {
    if pid <= 4 || pid == std::process::id() {
        return Err("安全拦截：不允许结束系统核心进程或当前程序".into());
    }

    if let Some(svc) = service_name {
        let clean = svc.trim();
        if !clean.is_empty()
            && clean
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ' '))
        {
            let _ = Command::new("sc.exe")
                .args(["stop", clean])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            std::thread::sleep(Duration::from_millis(450));
        }
    }

    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if handle.is_null() {
            // If a service stop already terminated the process, treat as success
            if service_name.is_some_and(|s| !s.trim().is_empty()) {
                return Ok(());
            }
            return Err(format!("无法打开进程 {}（可能权限不足或进程已退出）", pid));
        }
        let ok = TerminateProcess(handle, 1);
        CloseHandle(handle);
        if ok == 0 {
            return Err(format!("结束进程 {} 失败", pid));
        }
    }
    Ok(())
}

/// Marks a locked file or directory for automatic deletion on the next Windows reboot.
pub fn schedule_delete_on_reboot(path: &Path) -> bool {
    if path.is_dir() {
        // Schedule inner files first so directory can be removed on reboot
        if let Ok(entries) = std::fs::read_dir(path) {
            for entry in entries.flatten() {
                schedule_delete_on_reboot(&entry.path());
            }
        }
    }
    let wide = to_wide(&path.to_string_lossy());
    unsafe { MoveFileExW(wide.as_ptr(), null(), MOVEFILE_DELAY_UNTIL_REBOOT) != 0 }
}
