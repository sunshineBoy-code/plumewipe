use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledApp {
    pub id: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub install_date: String,
    pub install_location: String,
    pub uninstall_string: String,
    pub quiet_uninstall_string: String,
    pub display_icon: String,
    pub icon_data_url: Option<String>,
    pub size_bytes: u64,
    pub arch: String,        // "x64" | "x86"
    pub scope: String,       // "Machine" | "User"
    pub registry_hive: String, // "HKLM" | "HKCU"
    pub registry_subkey: String,
    pub full_registry_path: String,
    pub is_msi: bool,
    #[serde(default)]
    pub installer_type: String, // "MSI" | "InnoSetup" | "NSIS" | "Squirrel" | "InstallShield" | "Portable" | "Custom"
    #[serde(default)]
    pub silent_args_hint: String,
    #[serde(default)]
    pub can_silent_uninstall: bool,
    #[serde(default)]
    pub is_broken: bool,
    #[serde(default)]
    pub broken_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ResidualKind {
    Directory,
    File,
    RegistryKey,
    RegistryValue,
    WindowsService,
    ScheduledTask,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ResidualConfidence {
    High,
    Medium,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResidualItem {
    pub id: String,
    pub kind: ResidualKind,
    pub path: String,
    pub value_name: Option<String>,
    pub size_bytes: u64,
    pub confidence: ResidualConfidence,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UninstallMonitorResult {
    pub launched: bool,
    pub exit_code: Option<u32>,
    pub skipped_wait: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanTarget {
    pub kind: ResidualKind,
    pub path: String,
    pub value_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanReport {
    pub deleted_count: usize,
    pub freed_bytes: u64,
    pub backup_dir: Option<String>,
    pub scheduled_reboot_paths: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSizeUpdate {
    pub id: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanProgress {
    pub percent: u8,
    pub stage: String,
    pub current_target: String,
    pub found_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockingProcess {
    pub pid: u32,
    pub app_name: String,
    pub service_name: String,
    pub app_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UwpApp {
    pub id: String,
    pub name: String,
    pub package_full_name: String,
    pub package_family_name: String,
    pub publisher: String,
    pub version: String,
    pub install_location: String,
    pub icon_data_url: Option<String>,
    pub size_bytes: u64,
    pub architecture: String,
}
