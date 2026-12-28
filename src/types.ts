export interface InstalledApp {
  id: string;
  name: string;
  version: string;
  publisher: string;
  install_date: string;
  install_location: string;
  uninstall_string: string;
  quiet_uninstall_string: string;
  display_icon: string;
  icon_data_url: string | null;
  size_bytes: number;
  arch: "x64" | "x86";
  scope: "Machine" | "User";
  registry_hive: "HKLM" | "HKCU";
  registry_subkey: string;
  full_registry_path: string;
  is_msi: boolean;
  installer_type: string;
  silent_args_hint: string;
  can_silent_uninstall: boolean;
  is_broken: boolean;
  broken_reason: string;
}

export interface UwpApp {
  id: string;
  name: string;
  package_full_name: string;
  package_family_name: string;
  publisher: string;
  version: string;
  install_location: string;
  icon_data_url: string | null;
  size_bytes: number;
  architecture: string;
}

export interface AppSizeUpdate {
  id: string;
  size_bytes: number;
}

export interface LockingProcess {
  pid: number;
  app_name: string;
  service_name: string;
  app_type: string;
}

export type ResidualKind =
  | "Directory"
  | "File"
  | "RegistryKey"
  | "RegistryValue"
  | "WindowsService"
  | "ScheduledTask";
export type ResidualConfidence = "High" | "Medium";

export interface ResidualItem {
  id: string;
  kind: ResidualKind;
  path: string;
  value_name: string | null;
  size_bytes: number;
  confidence: ResidualConfidence;
  reason: string;
}

export interface UninstallMonitorResult {
  launched: boolean;
  exit_code: number | null;
  skipped_wait: boolean;
  message: string;
}

export interface CleanTarget {
  kind: ResidualKind;
  path: string;
  value_name: string | null;
}

export interface CleanReport {
  deleted_count: number;
  freed_bytes: number;
  backup_dir: string | null;
  scheduled_reboot_paths: string[];
  errors: string[];
}

export type SortField = "name" | "size_bytes" | "install_date" | "publisher";
export type SortOrder = "asc" | "desc";
export type ArchFilter = "all" | "user" | "machine" | "large" | "uwp" | "orphan";

export interface UpdateInfo {
  current_version: string;
  latest_version: string;
  has_update: boolean;
  release_name: string;
  release_notes: string;
  release_url: string;
  download_url: string | null;
  asset_name: string | null;
  published_at: string;
}

export interface DownloadProgress {
  downloaded_bytes: number;
  total_bytes: number;
  percent: number;
}

export interface ScanProgress {
  percent: number;
  stage: string;
  current_target: string;
  found_count: number;
}

export interface CleanHistoryRecord {
  id: string;
  timestamp: string;
  app_name: string;
  deleted_count: number;
  freed_bytes: number;
  used_recycle_bin: boolean;
  backup_dir: string | null;
}

export type ThemeMode = "system" | "light" | "dark";
