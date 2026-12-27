use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::models::{InstalledApp, UwpApp};

fn format_size(bytes: u64) -> String {
    if bytes == 0 {
        return "-".into();
    }
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

fn csv_escape(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn export_app_list(
    format: &str,
    apps: &[InstalledApp],
    uwp_apps: &[UwpApp],
) -> Result<String, String> {
    let desktop = std::env::var("USERPROFILE")
        .map(|u| PathBuf::from(u).join("Desktop"))
        .unwrap_or_else(|_| std::env::temp_dir());
    let _ = std::fs::create_dir_all(&desktop);

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let (ext, content) = match format.to_ascii_lowercase().as_str() {
        "csv" => {
            // Prepend UTF-8 BOM so Microsoft Excel displays Chinese characters cleanly
            let mut out = String::from("\u{FEFF}类型,软件名称,版本,发行商,架构,占用大小,安装日期,安装路径\r\n");
            for a in apps {
                out.push_str(&format!(
                    "桌面应用,{},{},{},{},{},{},{}\r\n",
                    csv_escape(&a.name),
                    csv_escape(&a.version),
                    csv_escape(&a.publisher),
                    csv_escape(&a.arch),
                    csv_escape(&format_size(a.size_bytes)),
                    csv_escape(&a.install_date),
                    csv_escape(&a.install_location),
                ));
            }
            for u in uwp_apps {
                out.push_str(&format!(
                    "商店应用,{},{},{},{},{},,{}\r\n",
                    csv_escape(&u.name),
                    csv_escape(&u.version),
                    csv_escape(&u.publisher),
                    csv_escape(&u.architecture),
                    csv_escape(&format_size(u.size_bytes)),
                    csv_escape(&u.install_location),
                ));
            }
            ("csv", out)
        }
        "md" | "markdown" => {
            let total_bytes: u64 = apps.iter().map(|a| a.size_bytes).sum();
            let mut out = format!(
                "# 装机软件清单（净卸 · Plumewipe 导出）\n\n> 桌面应用：**{} 款**（总计 **{}**） · 商店 UWP 应用：**{} 款**\n\n## 桌面应用\n\n| 软件名称 | 版本 | 发行商 | 架构 | 占用大小 | 安装日期 |\n| :--- | :--- | :--- | :---: | ---: | :---: |\n",
                apps.len(),
                format_size(total_bytes),
                uwp_apps.len()
            );
            for a in apps {
                out.push_str(&format!(
                    "| {} | {} | {} | {} | {} | {} |\n",
                    a.name.replace('|', "\\|"),
                    a.version.replace('|', "\\|"),
                    a.publisher.replace('|', "\\|"),
                    a.arch,
                    format_size(a.size_bytes),
                    if a.install_date.is_empty() { "-" } else { &a.install_date }
                ));
            }
            if !uwp_apps.is_empty() {
                out.push_str("\n## Windows 商店应用 (UWP)\n\n| 应用名称 | 版本 | 发行商 | 占用大小 |\n| :--- | :--- | :--- | ---: |\n");
                for u in uwp_apps {
                    out.push_str(&format!(
                        "| {} | {} | {} | {} |\n",
                        u.name.replace('|', "\\|"),
                        u.version.replace('|', "\\|"),
                        u.publisher.replace('|', "\\|"),
                        format_size(u.size_bytes),
                    ));
                }
            }
            ("md", out)
        }
        _ => {
            let total_bytes: u64 = apps.iter().map(|a| a.size_bytes).sum();
            let mut rows = String::new();
            for a in apps {
                rows.push_str(&format!(
                    "<tr><td><strong>{}</strong><div class=\"sub\">{}</div></td><td>{}</td><td>{}</td><td><span class=\"tag\">{}</span></td><td class=\"num\">{}</td><td class=\"num\">{}</td></tr>\n",
                    html_escape(&a.name),
                    html_escape(&a.install_location),
                    html_escape(&a.version),
                    html_escape(&a.publisher),
                    html_escape(&a.arch),
                    html_escape(&format_size(a.size_bytes)),
                    html_escape(if a.install_date.is_empty() { "—" } else { &a.install_date }),
                ));
            }
            for u in uwp_apps {
                rows.push_str(&format!(
                    "<tr><td><strong>{}</strong><div class=\"sub\">{}</div></td><td>{}</td><td>{}</td><td><span class=\"tag uwp\">UWP</span></td><td class=\"num\">{}</td><td class=\"num\">—</td></tr>\n",
                    html_escape(&u.name),
                    html_escape(&u.package_full_name),
                    html_escape(&u.version),
                    html_escape(&u.publisher),
                    html_escape(&format_size(u.size_bytes)),
                ));
            }
            let html = format!(
                r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<title>装机软件清单 - 净卸 · Plumewipe</title>
<style>
  body {{ font-family: -apple-system, BlinkMacSystemFont, "Segoe UI Variable", "Microsoft YaHei UI", sans-serif; background: #f5f5f7; color: #18181b; margin: 0; padding: 32px; }}
  .wrap {{ max-width: 1080px; margin: 0 auto; background: #fff; border-radius: 16px; border: 1px solid #e4e4e7; padding: 28px; box-shadow: 0 2px 10px rgba(0,0,0,0.03); }}
  h1 {{ margin: 0 0 6px; font-size: 20px; }}
  .meta {{ color: #71717a; font-size: 13px; margin-bottom: 20px; }}
  table {{ width: 100%; border-collapse: collapse; font-size: 13px; }}
  th {{ text-align: left; color: #71717a; font-weight: 600; border-bottom: 1px solid #e4e4e7; padding: 10px 8px; }}
  td {{ border-bottom: 1px solid #f4f4f5; padding: 10px 8px; vertical-align: top; }}
  .sub {{ font-size: 11px; color: #a1a1aa; font-family: Consolas, monospace; margin-top: 2px; word-break: break-all; }}
  .num {{ text-align: right; font-family: Consolas, monospace; white-space: nowrap; }}
  .tag {{ display: inline-block; padding: 2px 6px; border-radius: 6px; font-size: 11px; background: #f4f4f5; color: #52525b; }}
  .tag.uwp {{ background: #e0f2fe; color: #0369a1; }}
</style>
</head>
<body>
  <div class="wrap">
    <h1>装机软件清单（净卸 · Plumewipe）</h1>
    <div class="meta">桌面应用 {} 款（总占用 {}） · Windows 商店应用 {} 款</div>
    <table>
      <thead><tr><th>软件名称</th><th>版本</th><th>发行商</th><th>类型</th><th class="num">占用大小</th><th class="num">安装日期</th></tr></thead>
      <tbody>{}</tbody>
    </table>
  </div>
</body>
</html>"#,
                apps.len(),
                format_size(total_bytes),
                uwp_apps.len(),
                rows
            );
            ("html", html)
        }
    };

    let filename = format!("Plumewipe_软件清单_{}.{}", ts, ext);
    let out_path = desktop.join(filename);
    std::fs::write(&out_path, content).map_err(|e| format!("写入导出文件失败: {}", e))?;
    Ok(out_path.to_string_lossy().to_string())
}
