use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use base64::Engine;
use rayon::prelude::*;
use serde::Deserialize;

use crate::models::UwpApp;
use crate::scanner::fast_directory_size;

const CREATE_NO_WINDOW: u32 = 0x08000000;

#[link(name = "shlwapi")]
extern "system" {
    fn SHLoadIndirectString(
        psz_source: *const u16,
        psz_out_buf: *mut u16,
        cch_out_buf: u32,
        ppv_reserved: *mut core::ffi::c_void,
    ) -> i32;
}

fn to_wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn resolve_indirect_string(indirect: &str) -> Option<String> {
    let src = to_wide(indirect);
    let mut buf = [0u16; 512];
    let hr = unsafe {
        SHLoadIndirectString(
            src.as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            std::ptr::null_mut(),
        )
    };
    if hr == 0 {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let resolved = String::from_utf16_lossy(&buf[..end]).trim().to_string();
        if !resolved.is_empty() && !resolved.starts_with("@{") && !resolved.starts_with("ms-resource:") {
            return Some(resolved);
        }
    }
    None
}

fn resolve_uwp_localized_name(
    pkg_full_name: &str,
    pkg_name: &str,
    raw_display_name: Option<&str>,
) -> Option<String> {
    let raw = raw_display_name?.trim();
    if raw.is_empty() {
        return None;
    }
    if !raw.starts_with("ms-resource:") {
        return Some(raw.to_string());
    }

    let key = raw.trim_start_matches("ms-resource:").trim_start_matches('/');
    let mut candidates = vec![format!("@{{{}?{}}}", pkg_full_name, raw)];
    if !key.contains('/') {
        candidates.push(format!(
            "@{{{}?ms-resource://{}/Resources/{}}}",
            pkg_full_name, pkg_name, key
        ));
        candidates.push(format!(
            "@{{{}?ms-resource://{}/{}}}",
            pkg_full_name, pkg_name, key
        ));
    } else {
        candidates.push(format!(
            "@{{{}?ms-resource://{}/{}}}",
            pkg_full_name, pkg_name, key
        ));
    }

    for cand in candidates {
        if let Some(resolved) = resolve_indirect_string(&cand) {
            return Some(resolved);
        }
    }
    None
}

#[derive(Debug, Deserialize)]
struct RawAppx {
    #[serde(rename = "Name")]
    name: Option<String>,
    #[serde(rename = "PackageFullName")]
    package_full_name: Option<String>,
    #[serde(rename = "PackageFamilyName")]
    package_family_name: Option<String>,
    #[serde(rename = "Publisher")]
    publisher: Option<String>,
    #[serde(rename = "Version")]
    version: Option<String>,
    #[serde(rename = "InstallLocation")]
    install_location: Option<String>,
    #[serde(rename = "Architecture")]
    architecture: Option<String>,
}

pub fn scan_uwp_apps() -> Result<Vec<UwpApp>, String> {
    let ps_script = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$pkgs = Get-AppxPackage | Where-Object {
    -not $_.IsFramework -and
    -not $_.IsResourcePackage -and
    -not $_.NonRemovable -and
    $_.SignatureKind -ne 'System' -and
    -not [string]::IsNullOrWhiteSpace($_.InstallLocation)
} | Select-Object Name, PackageFullName, PackageFamilyName, Publisher, Version, InstallLocation, @{N='Architecture';E={$_.Architecture.ToString()}}
if ($null -eq $pkgs) { '[]' } else { @($pkgs) | ConvertTo-Json -Compress -Depth 2 }
"#;

    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", ps_script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("无法调用 PowerShell 扫描 UWP 应用: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("扫描 UWP 应用失败: {}", stderr.trim()));
    }

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if stdout.is_empty() || stdout == "[]" {
        return Ok(Vec::new());
    }

    // PowerShell ConvertTo-Json returns an object (not array) if only 1 item matched
    let raw_list: Vec<RawAppx> = if stdout.starts_with('[') {
        serde_json::from_str(&stdout).map_err(|e| format!("解析 UWP 应用列表失败: {}", e))?
    } else {
        let single: RawAppx =
            serde_json::from_str(&stdout).map_err(|e| format!("解析单个 UWP 应用失败: {}", e))?;
        vec![single]
    };

    let mut apps: Vec<UwpApp> = raw_list
        .into_par_iter()
        .filter_map(|raw| {
            let pkg_full = raw.package_full_name?.trim().to_string();
            let raw_name = raw.name.unwrap_or_default().trim().to_string();
            let install_loc = raw.install_location.unwrap_or_default().trim().to_string();
            if pkg_full.is_empty() || install_loc.is_empty() {
                return None;
            }
            let lower_raw = raw_name.to_ascii_lowercase();
            // Filter out background share-host / headless system helper packages
            if lower_raw.contains("sharehost")
                || lower_raw.contains("shellextension")
                || lower_raw.contains("runtimepackage")
                || lower_raw.contains("vclibs")
                || lower_raw.contains("xaml")
            {
                return None;
            }

            let manifest_info = parse_appx_manifest(Path::new(&install_loc));
            if !manifest_info.has_app_entry {
                return None;
            }
            let display_name = resolve_uwp_localized_name(
                &pkg_full,
                &raw_name,
                manifest_info.display_name.as_deref(),
            )
            .unwrap_or_else(|| prettify_package_name(&raw_name));
            let publisher = manifest_info
                .publisher_display_name
                .as_deref()
                .and_then(|p| resolve_uwp_localized_name(&pkg_full, &raw_name, Some(p)))
                .unwrap_or_else(|| clean_publisher_dn(&raw.publisher.unwrap_or_default()));

            let icon_data_url =
                load_uwp_logo_data_url(Path::new(&install_loc), manifest_info.logo_rel.as_deref());
            let size_bytes = fast_directory_size(Path::new(&install_loc), 25_000);

            Some(UwpApp {
                id: format!("uwp|{}", pkg_full),
                name: display_name,
                package_full_name: pkg_full,
                package_family_name: raw.package_family_name.unwrap_or_default(),
                publisher,
                version: raw.version.unwrap_or_default(),
                install_location: install_loc,
                icon_data_url,
                size_bytes,
                architecture: raw.architecture.unwrap_or_else(|| "Neutral".into()),
            })
        })
        .collect();

    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(apps)
}

pub fn uninstall_uwp_app(package_full_name: &str) -> Result<(), String> {
    let trimmed = package_full_name.trim();
    if trimmed.is_empty()
        || !trimmed
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '~'))
    {
        return Err("非法的 UWP 包名称".into());
    }

    let script = format!(
        "Remove-AppxPackage -Package '{}' -ErrorAction Stop",
        trimmed
    );
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("启动 UWP 卸载命令失败: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("卸载商店应用失败: {}", stderr.trim()));
    }
    Ok(())
}

struct ManifestMeta {
    display_name: Option<String>,
    publisher_display_name: Option<String>,
    logo_rel: Option<String>,
    has_app_entry: bool,
}

fn parse_appx_manifest(install_dir: &Path) -> ManifestMeta {
    let manifest_path = install_dir.join("AppxManifest.xml");
    let Ok(xml) = std::fs::read_to_string(&manifest_path) else {
        return ManifestMeta {
            display_name: None,
            publisher_display_name: None,
            logo_rel: None,
            has_app_entry: false,
        };
    };

    let has_app_entry = xml.contains("<Application ") || xml.contains("<Application>");

    let extract_tag = |tag: &str| -> Option<String> {
        let open = format!("<{}>", tag);
        let close = format!("</{}>", tag);
        let start = xml.find(&open)? + open.len();
        let end = xml[start..].find(&close)? + start;
        let val = xml[start..end].trim().to_string();
        if val.is_empty() {
            None
        } else {
            Some(val)
        }
    };

    ManifestMeta {
        display_name: extract_tag("DisplayName"),
        publisher_display_name: extract_tag("PublisherDisplayName"),
        logo_rel: extract_tag("Logo"),
        has_app_entry,
    }
}

fn load_uwp_logo_data_url(install_dir: &Path, logo_rel: Option<&str>) -> Option<String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(rel) = logo_rel {
        let base = install_dir.join(rel);
        candidates.push(base.clone());
        if let (Some(parent), Some(stem), Some(ext)) = (
            base.parent(),
            base.file_stem().and_then(|s| s.to_str()),
            base.extension().and_then(|e| e.to_str()),
        ) {
            for suffix in [
                ".scale-100",
                ".scale-125",
                ".scale-150",
                ".scale-200",
                ".targetsize-48",
                ".targetsize-48_altform-unplated",
            ] {
                candidates.push(parent.join(format!("{}{}.{}", stem, suffix, ext)));
            }
        }
    }

    // Fallback: search Assets folder for a reasonable Logo PNG
    let assets_dir = install_dir.join("Assets");
    if assets_dir.is_dir() {
        if let Ok(entries) = std::fs::read_dir(&assets_dir) {
            for entry in entries.flatten().take(40) {
                let p = entry.path();
                let name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if name.ends_with(".png")
                    && (name.contains("square44x44logo")
                        || name.contains("storelogo")
                        || name.contains("logo"))
                    && !name.contains("contrast-black")
                {
                    candidates.push(p);
                }
            }
        }
    }

    for path in candidates {
        if path.is_file() {
            if let Ok(bytes) = std::fs::read(&path) {
                if bytes.len() > 100 && bytes.len() < 512 * 1024 {
                    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                    return Some(format!("data:image/png;base64,{}", b64));
                }
            }
        }
    }
    None
}

fn prettify_package_name(raw: &str) -> String {
    let stripped = raw
        .strip_prefix("Microsoft.")
        .or_else(|| raw.strip_prefix("MicrosoftWindows."))
        .unwrap_or(raw);
    stripped.replace('.', " ").trim().to_string()
}

fn clean_publisher_dn(dn: &str) -> String {
    for part in dn.split(',') {
        let p = part.trim();
        if let Some(val) = p.strip_prefix("O=").or_else(|| p.strip_prefix("CN=")) {
            let cleaned = val.trim().trim_matches('"');
            if !cleaned.is_empty() && !cleaned.contains('-') {
                return cleaned.to_string();
            }
        }
    }
    dn.trim().to_string()
}
