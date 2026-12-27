<div align="center">
  <img src="src/assets/logo.png" width="96" height="96" alt="Plumewipe Logo" />
  <h1>净卸 · Plumewipe</h1>
  <p><strong>轻量、极速、macOS 质感的 Windows 软件卸载与深度残留清理工具</strong></p>
  <p>
    <a href="https://github.com/sunshineBoy-code/plumewipe/releases/latest">
      <img src="https://img.shields.io/github/v/release/sunshineBoy-code/plumewipe?style=flat-square&color=2563EB" alt="Latest Release" />
    </a>
    <a href="LICENSE">
      <img src="https://img.shields.io/badge/license-MIT-10B981?style=flat-square" alt="MIT License" />
    </a>
    <img src="https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0EA5E9?style=flat-square" alt="Windows 10/11" />
    <img src="https://img.shields.io/badge/stack-Rust%20%2B%20Tauri%20v2%20%2B%20Vue%203-F97316?style=flat-square" alt="Tech Stack" />
  </p>
  <p>单文件便携版仅 ~3.8 MB，中文安装向导仅 ~1.6 MB，无需额外运行时依赖，开箱即用。</p>
</div>

---

## 界面预览

| 浅色云母模式 | 深空灰暗色模式 |
| :---: | :---: |
| ![浅色云母模式](docs/preview-light.png) | ![深空灰暗色模式](docs/preview-dark.png) |

---

## 核心特性

- **两阶段秒开与体积缓存**：阶段 1 约 **40ms** 秒开渲染全部软件列表，结合本地目录修改时间缓存（`size_cache.json`）实现二次启动 0ms 显示精准体积；阶段 2 后台多线程流式核算变化目录的真实大小（支持 20 万文件上限，精准识别热更新膨胀的大型游戏），合并节流更新防止列表跳动。
- **macOS 三栏交互体验**：
  - 一体化无边框窗口，支持 **浅色云母 / 深空灰 / 跟随 Windows 系统** 三种外观模式。
  - **左侧导航栏**：全部应用、大型应用（`> 500 MB`）、64 位、32 位、当前用户、**商店应用（UWP）** 分类筛选与磁盘占用总览。
  - **右侧实时透视面板**：选中任意软件即可实时查看它在 `AppData`、`ProgramData`、快捷方式与注册表中的分布路径。
- **进程树级标准卸载 + 损坏自动引导**：
  - 卸载确认前自动预检该软件是否正在运行，支持一键结束进程；自动将 MSI 的 `/I{GUID}` 转换为直接卸载 `/X{GUID}`。
  - 通过 **Win32 Job Object** 追踪整个卸载进程树（解决 NSIS / Inno Setup 派生临时子进程问题）；若官方卸载程序丢失或损坏，自动引导一键切换为 **强制卸载**。
- **强制卸载与文件占用解除**：
  - 集成 **Win32 Restart Manager API** 检测占用文件的运行进程并支持单个/一键结束；
  - 仍被系统锁死的文件自动调用 `MoveFileExW` 登记为 **下次重启时自动删除**。
- **Windows 商店 (UWP) 应用管理**：扫描本地可卸载 UWP 应用包，通过 `SHLoadIndirectString` 原生还原中文名称，提取包图标与体积并支持一键卸载。
- **批量多选卸载与装机清单导出**：
  - 支持开启“批量”模式勾选多款软件排队静默/标准卸载并统一汇总清理残留；
  - 支持一键导出本机装机清单至桌面（`.html` 精美网页 / `.md` Markdown / `.csv` Excel 表格）。
- **多层安全防误删与清理历史**：
  - 内置系统目录与共享厂商白名单，按 **高置信度** 与 **建议确认** 分级勾选；
  - 文件清理支持可选 **“移入 Windows 回收站”** 开关；注册表清理前始终自动导出 `.reg` 备份；
  - 独立设置与历史中心集中查看每次清理记录并一键定位 `.reg` 备份目录。
- **内置检测更新**：启动静默检测 GitHub Releases 新版本，规整中文更新日志展示，支持实时进度条下载、取消与自动退出覆盖升级。

---

## 下载安装

前往 [Releases](https://github.com/sunshineBoy-code/plumewipe/releases/latest) 下载最新版本：

- `Plumewipe_x.y.z_x64-setup.exe`：简体中文安装向导（推荐，仅 ~1.6 MB，支持自动更新）
- `Plumewipe.exe`：单文件绿色便携版，免安装直接运行
- `SHA256SUMS.txt`：发布产物 SHA-256 完整性校验值

---

## 技术栈

| 层级 | 技术选型 |
| :--- | :--- |
| 桌面框架 | [Tauri v2](https://v2.tauri.app/)（复用 Windows 系统自带 Edge WebView2） |
| 后端核心 | **Rust**（`winreg`、`windows-sys`、`rayon`、`jwalk`、`png`、`base64`） |
| 前端界面 | **Vue 3** + **TypeScript** + **Vite 6** + **Tailwind CSS v4** + `lucide-vue-next` |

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

# 2. 启动开发模式（Debug 模式不强制弹 UAC，界面左下角可一键提权）
pnpm tauri dev

# 3. 运行 Rust 后端实机单元测试
cargo test --manifest-path src-tauri/Cargo.toml -- --nocapture

# 4. 构建中文 NSIS 安装包与便携版
pnpm tauri build
```

---

## 开源协议与免责声明

本项目基于 [MIT License](LICENSE) 开源。本工具涉及 Windows 文件系统与注册表清理，尽管已内置关键路径白名单、分级置信度勾选、移入回收站选项与注册表 `.reg` 自动备份机制，在清理“建议确认”类别的残留项前仍建议人工核对路径。
