#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod exporter;
mod force_remove;
mod history;
mod icon;
mod models;
mod residuals;
mod scanner;
mod size_cache;
mod uninstaller;
mod updater;
mod uwp;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use models::{
    AppSizeUpdate, CleanReport, CleanTarget, InstalledApp, LockingProcess, ResidualItem,
    UninstallMonitorResult, UwpApp,
};
use rayon::prelude::*;
use tauri::{AppHandle, Emitter, State};

struct AppState {
    skip_uninstall_wait: Arc<AtomicBool>,
    cancel_update_download: Arc<AtomicBool>,
    scan_generation: Arc<AtomicU64>,
}

#[tauri::command]
fn check_is_elevated() -> bool {
    uninstaller::is_elevated()
}

#[tauri::command]
fn elevate_and_restart() -> Result<(), String> {
    uninstaller::restart_as_admin()
}

#[tauri::command]
async fn get_installed_apps(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<InstalledApp>, String> {
    let gen = state.scan_generation.fetch_add(1, Ordering::SeqCst) + 1;
    let gen_counter = state.scan_generation.clone();

    let mut apps = tauri::async_runtime::spawn_blocking(scanner::scan_installed_apps_fast)
        .await
        .map_err(|e| format!("扫描线程异常: {}", e))?;

    // Hydrate from persistent disk size cache when directory mtime is unchanged (0ms accurate sizes!)
    let existing_cache = size_cache::load_size_cache();
    let mut uncached_targets: Vec<(String, String, u64, u64)> = Vec::new();

    for app in &mut apps {
        if app.install_location.is_empty() {
            continue;
        }
        let mtime = size_cache::dir_mtime_secs(&app.install_location);
        if let Some(cached) = existing_cache.get(&app.id) {
            if cached.mtime_secs == mtime && mtime > 0 && cached.size_bytes > 0 {
                app.size_bytes = cached.size_bytes.max(app.size_bytes);
                continue;
            }
        }
        uncached_targets.push((
            app.id.clone(),
            app.install_location.clone(),
            app.size_bytes,
            mtime,
        ));
    }

    // Phase 2: asynchronously compute real disk sizes ONLY for uncached/changed directories
    tauri::async_runtime::spawn_blocking(move || {
        let updated_cache: Arc<Mutex<HashMap<String, size_cache::CachedSizeEntry>>> =
            Arc::new(Mutex::new(existing_cache));
        let dirty = Arc::new(AtomicBool::new(false));

        uncached_targets
            .into_par_iter()
            .for_each(|(id, loc, initial_size, mtime)| {
                if gen_counter.load(Ordering::Relaxed) != gen {
                    return;
                }
                let real_size = scanner::compute_real_app_size(&loc, initial_size);
                if gen_counter.load(Ordering::Relaxed) != gen {
                    return;
                }
                if mtime > 0 && real_size > 0 {
                    if let Ok(mut guard) = updated_cache.lock() {
                        guard.insert(
                            id.clone(),
                            size_cache::CachedSizeEntry {
                                mtime_secs: mtime,
                                size_bytes: real_size,
                            },
                        );
                        dirty.store(true, Ordering::Relaxed);
                    }
                }
                if real_size != initial_size && real_size > 0 {
                    let _ = app_handle.emit(
                        "app-size-updated",
                        AppSizeUpdate {
                            id,
                            size_bytes: real_size,
                        },
                    );
                }
            });

        if dirty.load(Ordering::Relaxed) {
            if let Ok(guard) = updated_cache.lock() {
                size_cache::save_size_cache(&guard);
            }
        }
        if gen_counter.load(Ordering::Relaxed) == gen {
            let _ = app_handle.emit("app-sizes-done", gen);
        }
    });

    Ok(apps)
}

#[tauri::command]
fn open_folder(path: String) -> Result<(), String> {
    uninstaller::open_install_folder(&path)
}

#[tauri::command]
fn jump_to_registry(full_registry_path: String) -> Result<(), String> {
    uninstaller::open_registry_key(&full_registry_path)
}

#[tauri::command]
fn preflight_check_uninstaller(app: InstalledApp) -> Result<(), String> {
    uninstaller::preflight_check_uninstaller(&app)
}

#[tauri::command]
async fn start_standard_uninstall(
    app: InstalledApp,
    prefer_quiet: Option<bool>,
    state: State<'_, AppState>,
) -> Result<UninstallMonitorResult, String> {
    let skip_flag = state.skip_uninstall_wait.clone();
    let quiet = prefer_quiet.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        if quiet {
            uninstaller::run_quiet_or_standard_uninstall(&app, &skip_flag)
        } else {
            uninstaller::run_standard_uninstall(&app, &skip_flag)
        }
    })
    .await
    .map_err(|e| format!("卸载监控任务异常: {}", e))?
}

#[tauri::command]
fn skip_uninstall_wait(state: State<'_, AppState>) {
    state.skip_uninstall_wait.store(true, Ordering::SeqCst);
}

#[tauri::command]
async fn scan_residuals(
    app: InstalledApp,
    emit_progress: Option<bool>,
    app_handle: AppHandle,
) -> Result<Vec<ResidualItem>, String> {
    let should_emit = emit_progress.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        if should_emit {
            residuals::scan_app_residuals_with_progress(&app, |progress| {
                let _ = app_handle.emit("residual-scan-progress", progress);
            })
        } else {
            residuals::scan_app_residuals(&app)
        }
    })
    .await
    .map_err(|e| format!("残留扫描任务异常: {}", e))
}

#[tauri::command]
async fn find_locking_processes(paths: Vec<String>) -> Result<Vec<LockingProcess>, String> {
    tauri::async_runtime::spawn_blocking(move || force_remove::find_locking_processes(&paths))
        .await
        .map_err(|e| format!("占用进程检测异常: {}", e))
}

#[tauri::command]
fn terminate_locking_process(pid: u32, service_name: Option<String>) -> Result<(), String> {
    force_remove::terminate_locking_process(pid, service_name.as_deref())
}

#[tauri::command]
async fn clean_residuals(
    app_name: String,
    targets: Vec<CleanTarget>,
    schedule_reboot_on_lock: Option<bool>,
    use_recycle_bin: Option<bool>,
    backup_registry: Option<bool>,
) -> Result<CleanReport, String> {
    let allow_reboot_del = schedule_reboot_on_lock.unwrap_or(true);
    let recycle = use_recycle_bin.unwrap_or(false);
    let backup = backup_registry.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        residuals::clean_selected_residuals(&app_name, &targets, allow_reboot_del, recycle, backup)
    })
    .await
    .map_err(|e| format!("清理任务异常: {}", e))
}

#[tauri::command]
async fn get_uwp_apps() -> Result<Vec<UwpApp>, String> {
    tauri::async_runtime::spawn_blocking(uwp::scan_uwp_apps)
        .await
        .map_err(|e| format!("扫描商店应用异常: {}", e))?
}

#[tauri::command]
async fn uninstall_uwp_app(package_full_name: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || uwp::uninstall_uwp_app(&package_full_name))
        .await
        .map_err(|e| format!("卸载商店应用异常: {}", e))?
}

#[tauri::command]
fn get_app_version() -> String {
    updater::get_app_version()
}

#[tauri::command]
async fn check_for_updates() -> Result<updater::UpdateInfo, String> {
    tauri::async_runtime::spawn_blocking(updater::check_for_updates)
        .await
        .map_err(|e| format!("检查更新任务异常: {}", e))?
}

#[tauri::command]
async fn download_and_launch_update(
    download_url: String,
    asset_name: String,
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let cancel_flag = state.cancel_update_download.clone();
    tauri::async_runtime::spawn_blocking(move || {
        updater::download_and_launch_update(&download_url, &asset_name, &app_handle, &cancel_flag)
    })
    .await
    .map_err(|e| format!("下载更新任务异常: {}", e))?
}

#[tauri::command]
fn cancel_update_download(state: State<'_, AppState>) {
    state.cancel_update_download.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn get_clean_history() -> Vec<history::CleanHistoryRecord> {
    history::load_clean_history()
}

#[tauri::command]
fn clear_clean_history() -> Result<(), String> {
    history::clear_clean_history()
}

#[tauri::command]
fn open_backups_root() -> Result<(), String> {
    let dir = history::backups_root_dir().ok_or_else(|| "无法获取备份目录路径".to_string())?;
    uninstaller::open_install_folder(&dir.to_string_lossy())
}

#[tauri::command]
fn clear_size_cache() -> Result<(), String> {
    size_cache::clear_size_cache()
}

#[tauri::command]
async fn export_app_list(
    format: String,
    apps: Vec<InstalledApp>,
    uwp_apps: Vec<UwpApp>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        exporter::export_app_list(&format, &apps, &uwp_apps)
    })
    .await
    .map_err(|e| format!("导出清单异常: {}", e))?
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    updater::open_external_url(&url)
}

#[tauri::command]
async fn inspect_portable_target(path: String) -> Result<InstalledApp, String> {
    tauri::async_runtime::spawn_blocking(move || scanner::inspect_portable_target(&path))
        .await
        .map_err(|e| format!("解析绿色软件路径异常: {}", e))?
}

#[tauri::command]
async fn pick_portable_folder() -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(scanner::pick_portable_folder)
        .await
        .map_err(|e| format!("打开文件夹选择器异常: {}", e))?
}

fn acquire_single_instance_or_focus() -> bool {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    let to_wide = |s: &str| -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    };

    let mutex_name = to_wide("Local\\Plumewipe_SingleInstance_Mutex");
    unsafe {
        let handle = CreateMutexW(null(), 1, mutex_name.as_ptr());
        if !handle.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            let title = to_wide("净卸 · Plumewipe");
            let hwnd = FindWindowW(null(), title.as_ptr());
            if !hwnd.is_null() {
                ShowWindow(hwnd, SW_RESTORE);
                SetForegroundWindow(hwnd);
            }
            return false;
        }
        // Intentionally leak mutex handle for the lifetime of the process
        let _ = handle;
    }
    true
}

fn main() {
    if !acquire_single_instance_or_focus() {
        return;
    }

    tauri::Builder::default()
        .manage(AppState {
            skip_uninstall_wait: Arc::new(AtomicBool::new(false)),
            cancel_update_download: Arc::new(AtomicBool::new(false)),
            scan_generation: Arc::new(AtomicU64::new(0)),
        })
        .invoke_handler(tauri::generate_handler![
            check_is_elevated,
            elevate_and_restart,
            get_installed_apps,
            open_folder,
            jump_to_registry,
            preflight_check_uninstaller,
            start_standard_uninstall,
            skip_uninstall_wait,
            scan_residuals,
            find_locking_processes,
            terminate_locking_process,
            clean_residuals,
            get_uwp_apps,
            uninstall_uwp_app,
            get_app_version,
            check_for_updates,
            download_and_launch_update,
            cancel_update_download,
            get_clean_history,
            clear_clean_history,
            open_backups_root,
            clear_size_cache,
            export_app_list,
            open_external_url,
            inspect_portable_target,
            pick_portable_folder,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Plumewipe");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn test_real_machine_scan_and_safety_guards() {
        assert!(!scanner::is_safe_specific_directory(r"C:\"));
        assert!(!scanner::is_safe_specific_directory(r"C:\Windows"));
        assert!(!scanner::is_safe_specific_directory(r"C:\Windows\System32"));
        assert!(!scanner::is_safe_specific_directory(r"C:\Program Files"));
        assert!(!scanner::is_safe_specific_directory(r"C:\Program Files (x86)"));
        assert!(!scanner::is_safe_specific_directory(r"C:\ProgramData"));
        assert!(scanner::is_safe_specific_directory(r"C:\Program Files\7-Zip"));

        let converted = uninstaller::normalize_uninstall_command(
            "MsiExec.exe /I{23170F69-40C1-2702-2409-000001000000}",
            true,
        );
        assert_eq!(
            converted,
            "MsiExec.exe /X{23170F69-40C1-2702-2409-000001000000}"
        );

        let t0 = Instant::now();
        let apps = scanner::scan_installed_apps_fast();
        let elapsed = t0.elapsed();
        println!(
            "Phase 1 fast scan: {} apps in {:?}",
            apps.len(),
            elapsed
        );
        assert!(!apps.is_empty());

        let uwp_list = uwp::scan_uwp_apps().unwrap_or_default();
        println!("Scanned {} UWP Store apps", uwp_list.len());
        for u in uwp_list.iter().take(8) {
            println!("  UWP: {} ({})", u.name, u.publisher);
        }
    }

    #[test]
    fn test_installer_detection_and_silent_args() {
        let (t_msi, h_msi, can_msi) = uninstaller::detect_installer_profile(
            "MsiExec.exe /I{12345678-1234-1234-1234-1234567890AB}",
            "",
            true,
            false,
        );
        assert_eq!(t_msi, "MSI");
        assert_eq!(h_msi, "/qn /norestart");
        assert!(can_msi);

        let (t_inno, h_inno, can_inno) = uninstaller::detect_installer_profile(
            r#""C:\Program Files\Demo\unins000.exe""#,
            "",
            false,
            true,
        );
        assert_eq!(t_inno, "InnoSetup");
        assert_eq!(h_inno, "/VERYSILENT /NORESTART");
        assert!(can_inno);

        let (t_sq, h_sq, can_sq) = uninstaller::detect_installer_profile(
            r#""C:\Users\Demo\AppData\Local\App\Update.exe" --uninstall"#,
            "",
            false,
            false,
        );
        assert_eq!(t_sq, "Squirrel");
        assert_eq!(h_sq, "--uninstall -s");
        assert!(can_sq);

        let dummy_inno = InstalledApp {
            id: "test".into(),
            name: "Demo".into(),
            version: "1.0".into(),
            publisher: "Demo".into(),
            install_date: String::new(),
            install_location: String::new(),
            uninstall_string: r#""C:\Program Files\Demo\unins000.exe""#.into(),
            quiet_uninstall_string: String::new(),
            display_icon: String::new(),
            icon_data_url: None,
            size_bytes: 0,
            arch: "x64".into(),
            scope: "Machine".into(),
            registry_hive: "HKLM".into(),
            registry_subkey: String::new(),
            full_registry_path: String::new(),
            is_msi: false,
            installer_type: "InnoSetup".into(),
            silent_args_hint: "/VERYSILENT /NORESTART".into(),
            can_silent_uninstall: true,
            is_broken: false,
            broken_reason: String::new(),
        };
        let eff = uninstaller::build_effective_uninstall_command(&dummy_inno, true).unwrap();
        assert!(eff.contains("/VERYSILENT /NORESTART"));

        // Safety guard: portable target must reject system roots
        assert!(scanner::inspect_portable_target(r"C:\Windows").is_err());
        assert!(scanner::inspect_portable_target(r"C:\Program Files").is_err());
    }
}
