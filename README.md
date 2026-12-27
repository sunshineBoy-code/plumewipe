<div align="center">
  <img src="src/assets/logo.png" width="96" height="96" alt="Wispdrop Logo" />
  <h1>净卸 · Wispdrop</h1>
  <p><strong>轻量、极速、macOS 质感的 Windows 软件卸载与深度残留清理工具</strong></p>
  <p>基于 <strong>Rust + Tauri v2 + Vue 3 + TypeScript</strong> 构建，单文件便携版仅 ~3.6 MB，无需安装，零外部运行时依赖。</p>
</div>

---

## 核心特性

- **两阶段秒开加载**：阶段 1 通过 Rust 并发读取 32/64 位（`WOW6432Node`）注册表与原生 Win32 图标，**200ms 级秒开渲染完整列表**；阶段 2 后台多线程流式核算每个软件的真实磁盘目录占用（支持 20 万文件上限，精准识别热更新膨胀的大型游戏）并实时刷新界面。
- **强制卸载与占用进程解除**：针对自带卸载器损坏或文件被后台进程锁死的软件，集成 **Win32 Restart Manager API** 检测正在占用文件的运行进程并支持一键结束；仍被系统锁死的文件自动调用 `MoveFileExW` 登记为**下次重启时自动删除**。
- **Windows Store / UWP 应用管理**：内置独立“商店应用”视图，支持扫描本地可卸载的微软商店 / UWP 应用包、提取包图标与占用体积，并支持一键移除。
- **macOS 风格三栏交互（Pearcleaner / CleanMyMac 灵感）**：
  - **一体化无边框窗口** + **清爽浅色云母 / 深空灰暗色**双主题一键切换。
  - **左侧导航栏**：按全部应用、大型应用（`> 500 MB`）、64 位、32 位、用户级分类筛选，附带磁盘总占用概览与管理员权限状态。
  - **右侧实时透视面板**：选中任意软件即可预览它在磁盘目录（`AppData`、`ProgramData`、快捷方式等）与注册表中的关联分布。
- **进程树级标准卸载监控（Win32 Job Object）**：
  - 自动将 MSI 的 `MsiExec.exe /I{GUID}` 转换为直接卸载模式 `/X{GUID}`。
  - 通过 **Win32 Job Object** 追踪整个卸载进程树（解决 NSIS / Inno Setup 派生临时目录子进程并提前退出父进程的问题），待全部卸载子进程退出后自动触发残留扫描。
- **深度残留清理与安全防护**：
  - 自动剥离版本号与架构标签，匹配残留安装目录、`AppData`（`Roaming` / `Local` / `Programs`）、`ProgramData`、开始菜单/桌面快捷方式、`Software` 注册表分支、开机启动项 `Run` 及 `MuiCache`。
  - **系统与共享厂商白名单**：严格拦截系统关键目录与共享厂商父目录，按 **高置信度（默认勾选）** 与 **建议确认（默认不勾选）** 分级展示。
  - **自动 `.reg` 注册表备份**：清理任何注册表残留前，自动导出 `.reg` 备份至 `%LOCALAPPDATA%\Wispdrop\Backups\`，随时可双击还原。
- **检测更新**：启动时后台静默检查 [GitHub Releases](https://github.com/sunshineBoy-code/wispdrop/releases) 最新版本，左下角提示新版本；支持一键下载 NSIS 安装包并自动启动升级向导。
- **实用快捷工具**：支持 `Ctrl+F` 即时搜索、`F5` 刷新、右键菜单一键跳转 `Regedit` 注册表条目、打开安装目录与复制卸载命令。

---

## 技术栈

| 层级 | 技术选型 |
| :--- | :--- |
| 桌面框架 | [Tauri v2](https://v2.tauri.app/)（复用 Windows 系统自带 Edge WebView2） |
| 后端核心 | **Rust**（`winreg`、`windows-sys`、`rayon`、`jwalk`、`png`、`base64`） |
| 前端界面 | **Vue 3** + **TypeScript** + **Vite 6** + **Tailwind CSS v4** + `lucide-vue-next` |

---

## 项目结构

```text
├── index.html
├── package.json
├── src/                        # Vue 3 前端源码
│   ├── App.vue                 # 主界面（无边框顶栏、三栏式布局、卸载与残留清理弹窗）
│   ├── types.ts                # 前后端 IPC 数据类型定义
│   ├── style.css               # Tailwind CSS v4 与滚动条样式
│   └── assets/logo.png         # 应用高清透明图标
└── src-tauri/                  # Rust / Tauri v2 后端源码
    ├── Cargo.toml
    ├── build.rs                # Release 模式自动嵌入 UAC 管理员权限清单
    ├── tauri.conf.json         # Tauri v2 窗口与打包配置
    ├── capabilities/           # Tauri v2 窗口权限声明
    ├── icons/                  # 多尺寸 Windows .ico 与 .png 图标
    └── src/
        ├── main.rs             # Tauri 命令入口与实机冒烟测试
        ├── models.rs           # 公共数据结构
        ├── scanner.rs          # 32/64 位注册表并发扫描、目录体积计算与日期补全
        ├── icon.rs             # Win32 ExtractIconExW / SHGetFileInfoW 图标提取与缓存
        ├── uninstaller.rs      # Job Object 卸载进程树监控、UAC 提权、Regedit 跳转
        └── residuals.rs        # 深度残留匹配算法、白名单护栏与自动 .reg 备份清理
```

---

## 下载安装

前往 [Releases](https://github.com/sunshineBoy-code/wispdrop/releases) 下载：

- `Wispdrop_x.y.z_x64-setup.exe`：简体中文安装向导（推荐，支持自动更新）
- `Wispdrop.exe`：单文件便携版，免安装直接运行

---

## 本地开发与构建

### 环境要求

- **Node.js** `>= 20` 与 **pnpm** `>= 9`
- **Rust** 工具链（`stable-x86_64-pc-windows-msvc`）
- **MSVC C++ 编译工具**与 **Windows 10/11 SDK**

### 常用命令

```powershell
# 1. 安装前端依赖
pnpm install

# 2. 启动开发模式（支持热重载；Debug 模式不强制弹 UAC，可在界面左侧一键提权）
pnpm tauri dev

# 3. 运行 Rust 后端实机单元测试（校验注册表扫描与防误删白名单）
cargo test --manifest-path src-tauri/Cargo.toml -- --nocapture

# 4. 构建单文件便携版 .exe（产物位于 src-tauri/target/release/wispdrop.exe）
pnpm tauri build --no-bundle

# 5. 构建中文 NSIS 安装包（产物位于 src-tauri/target/release/bundle/nsis/）
pnpm tauri build
```

---

## 后续规划（Roadmap）

- [x] 两阶段渐进加载（秒开列表 + 后台流式精准核算体积）
- [x] 强制卸载模式（集成 Win32 Restart Manager 文件占用进程检测解除 + 重启后自动删除）
- [x] Windows Store / UWP 应用扫描与一键卸载
- [x] GitHub Actions 云端自动构建发版（推送 `v*` 标签自动生成安装包并发布 Release）
- [x] 基于 GitHub Releases 的检测更新与一键升级（拉起安装向导后自动退出避免覆盖占用）
- [ ] 多选批量卸载与已安装软件列表导出（HTML / CSV / JSON）

---

## 免责声明

本工具涉及 Windows 文件系统与注册表清理。尽管已内置关键路径白名单、分级置信度勾选与注册表 `.reg` 自动备份机制，在清理“建议确认”类别的残留项前仍建议人工核对路径。
