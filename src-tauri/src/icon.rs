use std::collections::HashMap;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::{Mutex, OnceLock};

use base64::Engine;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
    GetObjectW, ReleaseDC,
};
use windows_sys::Win32::UI::Shell::{
    ExtractIconExW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

static ICON_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn to_wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Parses a Windows DisplayIcon value like `"C:\Path\app.exe",0` or `C:\Path\app.exe,-101`
pub fn parse_icon_spec(raw: &str) -> Option<(String, i32)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Check trailing `,index`
    if let Some(comma_idx) = trimmed.rfind(',') {
        let after = trimmed[comma_idx + 1..].trim().trim_matches('"');
        if let Ok(idx) = after.parse::<i32>() {
            let file_part = trimmed[..comma_idx].trim().trim_matches('"').to_string();
            if !file_part.is_empty() {
                return Some((expand_env_vars(&file_part), idx));
            }
        }
    }

    let cleaned = strip_exe_args(trimmed);
    if cleaned.is_empty() {
        None
    } else {
        Some((expand_env_vars(&cleaned), 0))
    }
}

pub fn expand_env_vars(input: &str) -> String {
    let mut result = input.to_string();
    let vars = [
        ("%SystemRoot%", std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into())),
        ("%windir%", std::env::var("windir").unwrap_or_else(|_| "C:\\Windows".into())),
        ("%ProgramFiles%", std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".into())),
        (
            "%ProgramFiles(x86)%",
            std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| "C:\\Program Files (x86)".into()),
        ),
        ("%LOCALAPPDATA%", std::env::var("LOCALAPPDATA").unwrap_or_default()),
        ("%APPDATA%", std::env::var("APPDATA").unwrap_or_default()),
        ("%USERPROFILE%", std::env::var("USERPROFILE").unwrap_or_default()),
        ("%PUBLIC%", std::env::var("PUBLIC").unwrap_or_else(|_| "C:\\Users\\Public".into())),
    ];
    for (key, val) in vars {
        if !val.is_empty() && result.to_ascii_lowercase().contains(&key.to_ascii_lowercase()) {
            // Case-insensitive replace
            let lower = result.to_ascii_lowercase();
            let key_lower = key.to_ascii_lowercase();
            if let Some(pos) = lower.find(&key_lower) {
                result.replace_range(pos..pos + key.len(), &val);
            }
        }
    }
    result
}

pub fn strip_exe_args(cmd: &str) -> String {
    let s = cmd.trim();
    if let Some(rest) = s.strip_prefix('"') {
        if let Some(end_q) = rest.find('"') {
            return rest[..end_q].trim().to_string();
        }
    }
    let lower = s.to_ascii_lowercase();
    for ext in [".exe", ".ico", ".dll"] {
        if let Some(pos) = lower.find(ext) {
            return s[..pos + ext.len()].trim().trim_matches('"').to_string();
        }
    }
    s.trim_matches('"').to_string()
}

pub fn extract_app_icon_data_url(
    display_icon: &str,
    install_location: &str,
    uninstall_string: &str,
) -> Option<String> {
    let mut candidates: Vec<(String, i32)> = Vec::new();

    if let Some(spec) = parse_icon_spec(display_icon) {
        candidates.push(spec);
    }

    if !uninstall_string.is_empty() {
        let exe = expand_env_vars(&strip_exe_args(uninstall_string));
        if !exe.is_empty() && !exe.to_ascii_lowercase().ends_with("msiexec.exe") {
            candidates.push((exe, 0));
        }
    }

    if !install_location.is_empty() {
        let dir = Path::new(install_location);
        if dir.is_dir() {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten().take(25) {
                    let p = entry.path();
                    if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                        if ext.eq_ignore_ascii_case("exe") {
                            let fname = p
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("")
                                .to_ascii_lowercase();
                            if !fname.starts_with("unins") && !fname.contains("crash") {
                                candidates.push((p.to_string_lossy().to_string(), 0));
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    for (path, index) in candidates {
        if !Path::new(&path).exists() {
            continue;
        }
        let cache_key = format!("{}|{}", path.to_ascii_lowercase(), index);
        if let Ok(guard) = cache().lock() {
            if let Some(cached) = guard.get(&cache_key) {
                if cached.is_some() {
                    return cached.clone();
                }
                continue;
            }
        }

        let extracted = unsafe { extract_hicon_to_png_data_url(&path, index) };
        if let Ok(mut guard) = cache().lock() {
            guard.insert(cache_key, extracted.clone());
        }
        if extracted.is_some() {
            return extracted;
        }
    }

    None
}

unsafe fn extract_hicon_to_png_data_url(path: &str, index: i32) -> Option<String> {
    let wide = to_wide(path);
    let mut hicon: HICON = null_mut();

    let count = ExtractIconExW(wide.as_ptr(), index, &mut hicon, null_mut(), 1);
    if count == 0 || hicon.is_null() {
        let mut shfi: SHFILEINFOW = std::mem::zeroed();
        let res = SHGetFileInfoW(
            wide.as_ptr(),
            0,
            &mut shfi,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res != 0 && !shfi.hIcon.is_null() {
            hicon = shfi.hIcon;
        }
    }

    if hicon.is_null() {
        return None;
    }

    let png_url = hicon_to_png_base64(hicon);
    DestroyIcon(hicon);
    png_url
}

unsafe fn hicon_to_png_base64(hicon: HICON) -> Option<String> {
    let mut icon_info: ICONINFO = std::mem::zeroed();
    if GetIconInfo(hicon, &mut icon_info) == 0 {
        return None;
    }

    let hbm_color = icon_info.hbmColor;
    let hbm_mask = icon_info.hbmMask;

    let cleanup = || {
        if !hbm_color.is_null() {
            DeleteObject(hbm_color as _);
        }
        if !hbm_mask.is_null() {
            DeleteObject(hbm_mask as _);
        }
    };

    if hbm_color.is_null() {
        cleanup();
        return None;
    }

    let mut bmp: BITMAP = std::mem::zeroed();
    if GetObjectW(
        hbm_color as _,
        std::mem::size_of::<BITMAP>() as i32,
        &mut bmp as *mut _ as *mut _,
    ) == 0
    {
        cleanup();
        return None;
    }

    let width = bmp.bmWidth;
    let height = bmp.bmHeight.abs();
    if width <= 0 || height <= 0 || width > 256 || height > 256 {
        cleanup();
        return None;
    }

    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = width;
    bmi.bmiHeader.biHeight = -height; // top-down DIB
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;

    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let hdc = GetDC(null_mut());
    let lines = GetDIBits(
        hdc,
        hbm_color,
        0,
        height as u32,
        pixels.as_mut_ptr() as *mut _,
        &mut bmi,
        DIB_RGB_COLORS,
    );

    // Check if alpha channel is completely zero (legacy 24-bit icon without alpha)
    let has_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
    if !has_alpha && !hbm_mask.is_null() {
        let mut mask_pixels = vec![0u8; (width * height * 4) as usize];
        let mut mask_bmi = bmi;
        let mask_lines = GetDIBits(
            hdc,
            hbm_mask,
            0,
            height as u32,
            mask_pixels.as_mut_ptr() as *mut _,
            &mut mask_bmi,
            DIB_RGB_COLORS,
        );
        if mask_lines > 0 {
            for (color_px, mask_px) in pixels.chunks_exact_mut(4).zip(mask_pixels.chunks_exact(4)) {
                color_px[3] = if mask_px[0] == 0 { 255 } else { 0 };
            }
        } else {
            for color_px in pixels.chunks_exact_mut(4) {
                color_px[3] = 255;
            }
        }
    } else if !has_alpha {
        for color_px in pixels.chunks_exact_mut(4) {
            color_px[3] = 255;
        }
    }

    ReleaseDC(null_mut(), hdc);
    cleanup();

    if lines == 0 {
        return None;
    }

    // Convert BGRA -> RGBA
    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
    }

    let mut png_bytes = Vec::with_capacity(2048);
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&pixels).ok()?;
    }

    let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
    Some(format!("data:image/png;base64,{}", b64))
}
