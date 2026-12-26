#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod icon;
mod models;
mod residuals;
mod scanner;
mod uninstaller;
mod updater;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use models::{
    CleanReport, CleanTarget, InstalledApp, ResidualItem, UninstallMonitorResult,
};
use tauri::State;

struct AppState {
    skip_uninstall_wait: Arc<AtomicBool>,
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
async fn get_installed_apps() -> Result<Vec<InstalledApp>, String> {
    tauri::async_runtime::spawn_blocking(scanner::scan_installed_apps)
        .await
        .map_err(|e| format!("扫描线程异常: {}", e))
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
async fn clean_residuals(
    app_name: String,
    targets: Vec<CleanTarget>,
) -> Result<CleanReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        residuals::clean_selected_residuals(&app_name, &targets)
    })
    .await
    .map_err(|e| format!("清理任务异常: {}", e))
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
            clean_residuals,
            get_app_version,
            check_for_updates,
            download_and_launch_update,
            open_external_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Pure Uninstaller");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn test_real_machine_scan_and_safety_guards() {
        // 1. Verify safety guards reject critical system/shared directories
        assert!(!scanner::is_safe_specific_directory(r"C:\"));
        assert!(!scanner::is_safe_specific_directory(r"C:\Windows"));
        assert!(!scanner::is_safe_specific_directory(r"C:\Windows\System32"));
        assert!(!scanner::is_safe_specific_directory(r"C:\Program Files"));
        assert!(!scanner::is_safe_specific_directory(r"C:\Program Files (x86)"));
        assert!(!scanner::is_safe_specific_directory(r"C:\ProgramData"));
        assert!(scanner::is_safe_specific_directory(r"C:\Program Files\7-Zip"));

        // 2. Verify MSI /I -> /X conversion
        let converted = uninstaller::normalize_uninstall_command(
            "MsiExec.exe /I{23170F69-40C1-2702-2409-000001000000}",
            true,
        );
        assert_eq!(
            converted,
            "MsiExec.exe /X{23170F69-40C1-2702-2409-000001000000}"
        );

        // 3. Benchmark real machine installed apps scan
        let t0 = Instant::now();
        let apps = scanner::scan_installed_apps();
        let elapsed = t0.elapsed();
        let with_icons = apps.iter().filter(|a| a.icon_data_url.is_some()).count();
        let with_size = apps.iter().filter(|a| a.size_bytes > 0).count();

        println!(
            "Scanned {} installed apps in {:?} (icons: {}, sizes: {})",
            apps.len(),
            elapsed,
            with_icons,
            with_size
        );
        assert!(!apps.is_empty(), "Expected at least 1 installed app on host");

        // 4. Test non-destructive residual scan on first app
        let sample = &apps[0];
        let res = residuals::scan_app_residuals(sample);
        println!(
            "Sample residual scan for '{}' found {} items",
            sample.name,
            res.len()
        );
    }
}
