use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CREATE_NO_WINDOW: u32 = 0x08000000;
const REPO_OWNER: &str = "sunshineBoy-code";
const REPO_NAME: &str = "plumewipe";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_name: String,
    pub release_notes: String,
    pub release_url: String,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub published_at: String,
}

fn to_wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn get_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

pub fn check_for_updates() -> Result<UpdateInfo, String> {
    let current = get_app_version();
    let api_url = format!(
        "https://api.github.com/repos/{}/{}/releases/latest",
        REPO_OWNER, REPO_NAME
    );
    let fallback_release_url = format!(
        "https://github.com/{}/{}/releases",
        REPO_OWNER, REPO_NAME
    );

    let output = Command::new("curl.exe")
        .args([
            "-sSL",
            "--max-time",
            "12",
            "-w",
            "\n%{http_code}",
            "-H",
            &format!("User-Agent: Plumewipe/{}", current),
            "-H",
            "Accept: application/vnd.github+json",
            &api_url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("无法调用网络模块检查更新: {}", e))?;

    if !output.status.success() {
        return Err("连接 GitHub 更新服务器超时或失败，请检查网络连接".into());
    }

    let raw = String::from_utf8_lossy(&output.stdout);
    let trimmed = raw.trim_end();
    let (body, status_str) = trimmed
        .rsplit_once('\n')
        .unwrap_or(("", trimmed));
    let http_code: u16 = status_str.trim().parse().unwrap_or(0);

    if http_code == 404 {
        return Ok(UpdateInfo {
            current_version: current.clone(),
            latest_version: current,
            has_update: false,
            release_name: "当前已是最新版本".into(),
            release_notes: "GitHub 仓库暂未发布新版本 Release。".into(),
            release_url: fallback_release_url,
            download_url: None,
            asset_name: None,
            published_at: String::new(),
        });
    }

    if http_code != 200 {
        return Err(format!("GitHub API 返回异常状态码: HTTP {}", http_code));
    }

    let json: Value = serde_json::from_str(body)
        .map_err(|e| format!("解析更新元数据失败: {}", e))?;

    let tag = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or(&current);
    let latest_clean = tag.trim_start_matches(['v', 'V']).trim().to_string();
    let release_name = json
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(tag)
        .to_string();
    let release_notes = json
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let release_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or(&fallback_release_url)
        .to_string();
    let published_at = json
        .get("published_at")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .chars()
        .take(10)
        .collect::<String>();

    // Prefer NSIS installer (`*-setup.exe`), fallback to any `.exe`
    let mut download_url: Option<String> = None;
    let mut asset_name: Option<String> = None;

    if let Some(assets) = json.get("assets").and_then(|a| a.as_array()) {
        for pass in [0u8, 1u8] {
            for asset in assets {
                let name = asset.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let url = asset
                    .get("browser_download_url")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if url.is_empty() {
                    continue;
                }
                let lower = name.to_ascii_lowercase();
                let matched = if pass == 0 {
                    lower.ends_with("-setup.exe") || lower.ends_with(".msi")
                } else {
                    lower.ends_with(".exe")
                };
                if matched {
                    download_url = Some(url.to_string());
                    asset_name = Some(name.to_string());
                    break;
                }
            }
            if download_url.is_some() {
                break;
            }
        }
    }

    let has_update = compare_semver(&latest_clean, &current) > 0;

    Ok(UpdateInfo {
        current_version: current,
        latest_version: latest_clean,
        has_update,
        release_name,
        release_notes,
        release_url,
        download_url,
        asset_name,
        published_at,
    })
}

fn fetch_remote_content_length(url: &str) -> u64 {
    let Ok(out) = Command::new("curl.exe")
        .args(["-sSIL", "--max-time", "8", url])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return 0;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut len = 0u64;
    for line in text.lines() {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                if let Ok(parsed) = v.trim().parse::<u64>() {
                    if parsed > 0 {
                        len = parsed;
                    }
                }
            }
        }
    }
    len
}

pub fn download_and_launch_update(
    download_url: &str,
    asset_name: &str,
    app_handle: &AppHandle,
    cancel_flag: &AtomicBool,
) -> Result<String, String> {
    if !download_url.starts_with("https://") {
        return Err("无效的更新下载地址".into());
    }
    cancel_flag.store(false, Ordering::SeqCst);

    let safe_name: String = asset_name
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '.' || *c == '-' || *c == '_')
        .collect();
    let filename = if safe_name.ends_with(".exe") || safe_name.ends_with(".msi") {
        safe_name
    } else {
        "Plumewipe-Update-Setup.exe".to_string()
    };

    let dest: PathBuf = std::env::temp_dir().join(&filename);
    let dest_str = dest.to_string_lossy().to_string();
    let _ = std::fs::remove_file(&dest);

    let total_bytes = fetch_remote_content_length(download_url);
    let _ = app_handle.emit(
        "update-download-progress",
        DownloadProgress {
            downloaded_bytes: 0,
            total_bytes,
            percent: 0,
        },
    );

    let mut child = Command::new("curl.exe")
        .args([
            "-fSL",
            "--max-time",
            "300",
            "-o",
            &dest_str,
            download_url,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("启动下载进程失败: {}", e))?;

    loop {
        if cancel_flag.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&dest);
            return Err("已取消下载更新".into());
        }

        let current_bytes = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
        let pct = if total_bytes > 0 {
            ((current_bytes.saturating_mul(100)) / total_bytes).min(99) as u8
        } else {
            0
        };
        let _ = app_handle.emit(
            "update-download-progress",
            DownloadProgress {
                downloaded_bytes: current_bytes,
                total_bytes,
                percent: pct,
            },
        );

        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() || !dest.exists() {
                    let _ = std::fs::remove_file(&dest);
                    return Err("下载新版本安装包失败，建议点击“浏览器下载”手动获取".into());
                }
                let final_bytes = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(total_bytes);
                let _ = app_handle.emit(
                    "update-download-progress",
                    DownloadProgress {
                        downloaded_bytes: final_bytes,
                        total_bytes: final_bytes.max(total_bytes),
                        percent: 100,
                    },
                );
                break;
            }
            Ok(None) => {
                std::thread::sleep(Duration::from_millis(150));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(format!("监控下载进程失败: {}", e));
            }
        }
    }

    // Verify downloaded binary integrity (size >= 200KB + valid PE "MZ" or MSI OLE header)
    let file_bytes = std::fs::read(&dest).map_err(|e| format!("无法读取已下载的安装包: {}", e))?;
    let valid_magic = file_bytes.len() >= 200 * 1024
        && (file_bytes.starts_with(b"MZ")
            || file_bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]));
    if !valid_magic {
        let _ = std::fs::remove_file(&dest);
        return Err(
            "下载的安装包不完整或校验异常（可能被网络代理拦截），请点击“浏览器下载”手动获取"
                .into(),
        );
    }

    let verb = to_wide("open");
    let file = to_wide(&dest_str);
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
        return Err(format!(
            "安装包已下载至 {}，但自动启动失败，请手动双击运行",
            dest_str
        ));
    }

    // Exit current instance shortly after installer launches so NSIS can cleanly overwrite Plumewipe.exe
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(700));
        std::process::exit(0);
    });

    Ok(dest_str)
}

pub fn open_external_url(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("仅允许打开 HTTP/HTTPS 链接".into());
    }
    let verb = to_wide("open");
    let target = to_wide(url);
    let res = unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if (res as isize) <= 32 {
        return Err("无法调用默认浏览器打开链接".into());
    }
    Ok(())
}

pub fn compare_semver(a: &str, b: &str) -> i8 {
    let parse = |s: &str| -> Vec<u64> {
        s.trim_start_matches(['v', 'V'])
            .split(['.', '-', '+'])
            .take(3)
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let va = parse(a);
    let vb = parse(b);
    for i in 0..3 {
        let pa = *va.get(i).unwrap_or(&0);
        let pb = *vb.get(i).unwrap_or(&0);
        if pa > pb {
            return 1;
        }
        if pa < pb {
            return -1;
        }
    }
    0
}
