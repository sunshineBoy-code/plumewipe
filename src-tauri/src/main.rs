#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod force_remove;
mod icon;
mod models;
mod residuals;
mod scanner;
mod uninstaller;
mod updater;
mod uwp;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use models::{
    AppSizeUpdate, CleanReport, CleanTarget, InstalledApp, LockingProcess, ResidualItem,
    UninstallMonitorResult, UwpApp,
};
use rayon::prelude::*;
use tauri::{AppHandle, Emitter, State};

struct AppState {
    skip_uninstall_wait: Arc<AtomicBool>,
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

    let apps = tauri::async_runtime::spawn_blocking(scanner::scan_installed_apps_fast)
        .await
        .map_err(|e| format!("扫描线程异常: {}", e))?;

    // Phase 2: asynchronously compute accurate disk sizes in background and stream updates to UI
    let targets: Vec<(String, String, u64)> = apps
        .iter()
        .filter(|a| !a.install_location.is_empty())
        .map(|a| (a.id.clone(), a.install_location.clone(), a.size_bytes))
        .collect();

    tauri::async_runtime::spawn_blocking(move || {
        targets.into_par_iter().for_each(|(id, loc, initial_size)| {
            if gen_counter.load(Ordering::Relaxed) != gen {
                return;
            }
            let real_size = scanner::compute_real_app_size(&loc, initial_size);
            if gen_counter.load(Ordering::Relaxed) != gen {
                return;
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
async fn start_standard_uninstall(
    app: InstalledApp,
    state: State<'_, AppState>,
) -> Result<UninstallMonitorResult, String> {
    let skip_flag = state.skip_uninstall_wait.clone();
    tauri::async_runtime::spawn_blocking(move || {
        uninstaller::run_standard_uninstall(&app, &skip_flag)
    })
    .await
    .map_err(|e| format!("卸载监控任务异常: {}", e))?
}

#[tauri::command]
fn skip_uninstall_wait(state: State<'_, AppState>) {
    state.skip_uninstall_wait.store(true, Ordering::SeqCst);
}

#[tauri::command]
async fn scan_residuals(app: InstalledApp) -> Result<Vec<ResidualItem>, String> {
    tauri::async_runtime::spawn_blocking(move || residuals::scan_app_residuals(&app))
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
fn terminate_locking_process(pid: u32) -> Result<(), String> {
    force_remove::terminate_locking_process(pid)
}

#[tauri::command]
async fn clean_residuals(
    app_name: String,
    targets: Vec<CleanTarget>,
    schedule_reboot_on_lock: Option<bool>,
) -> Result<CleanReport, String> {
    let allow_reboot_del = schedule_reboot_on_lock.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        residuals::clean_selected_residuals(&app_name, &targets, allow_reboot_del)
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
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        updater::download_and_launch_update(&download_url, &asset_name)
    })
    .await
    .map_err(|e| format!("下载更新任务异常: {}", e))?
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    updater::open_external_url(&url)
}

fn main() {
    tauri::Builder::default()
        .manage(AppState {
            skip_uninstall_wait: Arc::new(AtomicBool::new(false)),
            scan_generation: Arc::new(AtomicU64::new(0)),
        })
        .invoke_handler(tauri::generate_handler![
            check_is_elevated,
            elevate_and_restart,
            get_installed_apps,
            open_folder,
            jump_to_registry,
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
            open_external_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Wispdrop");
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
    }
}
