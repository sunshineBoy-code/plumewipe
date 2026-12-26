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
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ResidualKind {
    Directory,
    File,
    RegistryKey,
    RegistryValue,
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
    pub errors: Vec<String>,
}
