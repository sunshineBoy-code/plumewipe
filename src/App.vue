<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import logoUrl from "./assets/logo.png";
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  Boxes,
  CheckCircle2,
  CheckSquare,
  ChevronDown,
  ChevronRight,
  Clock,
  Copy,
  Cpu,
  Database,
  Download,
  ExternalLink,
  FileDown,
  FileText,
  Folder,
  FolderOpen,
  FolderPlus,
  HardDrive,
  History,
  Layers,
  Loader2,
  Minus,
  Monitor,
  Moon,
  OctagonX,
  Package,
  RefreshCw,
  Search,
  Server,
  Settings,
  ShieldAlert,
  ShieldCheck,
  ShoppingBag,
  Sparkles,
  Square,
  Sun,
  Trash2,
  Unlink,
  Upload,
  User,
  Users,
  X,
  Zap,
} from "lucide-vue-next";
import type {
  AppSizeUpdate,
  ArchFilter,
  CleanHistoryRecord,
  CleanReport,
  CleanTarget,
  DownloadProgress,
  InstalledApp,
  LockingProcess,
  ResidualItem,
  ScanProgress,
  SortField,
  SortOrder,
  ThemeMode,
  UninstallMonitorResult,
  UpdateInfo,
  UwpApp,
} from "./types";

const appWindow = getCurrentWindow();

// Theme: supports "system" | "light" | "dark", persisted in localStorage
const systemDark = ref(window.matchMedia("(prefers-color-scheme: dark)").matches);
const savedTheme = localStorage.getItem("pure_theme");
const themeMode = ref<ThemeMode>(
  savedTheme === "dark" || savedTheme === "light" || savedTheme === "system"
    ? savedTheme
    : "light"
);
const isDark = computed(() =>
  themeMode.value === "system" ? systemDark.value : themeMode.value === "dark"
);
function setThemeMode(mode: ThemeMode) {
  themeMode.value = mode;
  localStorage.setItem("pure_theme", mode);
}
function toggleTheme() {
  setThemeMode(isDark.value ? "light" : "dark");
}
const autoCheckUpdate = ref(localStorage.getItem("plumewipe_auto_update") !== "false");
function toggleAutoCheckUpdate() {
  autoCheckUpdate.value = !autoCheckUpdate.value;
  localStorage.setItem("plumewipe_auto_update", autoCheckUpdate.value ? "true" : "false");
}

const apps = ref<InstalledApp[]>([]);
const uwpApps = ref<UwpApp[]>([]);
const uwpLoading = ref(false);
const selectedUwpId = ref<string | null>(null);
const uwpConfirmApp = ref<UwpApp | null>(null);
const uwpUninstalling = ref(false);

const loading = ref(true);
const sizingInProgress = ref(false);
const scanDurationMs = ref(0);
const isElevated = ref(false);
const errorBanner = ref<string | null>(null);
const toastMsg = ref<string | null>(null);

const searchQuery = ref("");
const archFilter = ref<ArchFilter>("all");
const sortField = ref<SortField>("size_bytes");
const sortOrder = ref<SortOrder>("desc");
const selectedAppId = ref<string | null>(null);
const searchInputRef = ref<HTMLInputElement | null>(null);

// Live Pearcleaner-style footprint preview in right inspector
const previewResiduals = ref<ResidualItem[]>([]);
const previewLoading = ref(false);
const showAppMeta = ref(false);
let previewReqToken = 0;

const previewFileItems = computed(() =>
  previewResiduals.value.filter((i) => i.kind === "Directory" || i.kind === "File")
);
const previewServiceItems = computed(() =>
  previewResiduals.value.filter((i) => i.kind === "WindowsService")
);
const previewTaskItems = computed(() =>
  previewResiduals.value.filter((i) => i.kind === "ScheduledTask")
);
const previewRegItems = computed(() =>
  previewResiduals.value.filter((i) => i.kind === "RegistryKey" || i.kind === "RegistryValue")
);

// Portable (drag-and-drop / folder-picked) apps & drag overlay state
const portableApps = ref<InstalledApp[]>([]);
const isDraggingFile = ref(false);
const pickingPortable = ref(false);

// Silent uninstall options (single & bulk queue confirmation)
const preferQuietSingle = ref(false);
const bulkConfirmOpen = ref(false);
const bulkPreferQuiet = ref(true);

function installerLabel(t: string): string {
  switch (t) {
    case "MSI":
      return "MSI";
    case "InnoSetup":
      return "Inno Setup";
    case "NSIS":
      return "NSIS";
    case "Squirrel":
      return "Squirrel";
    case "InstallShield":
      return "InstallShield";
    case "Portable":
      return "绿色便携";
    default:
      return "自定义安装器";
  }
}

function installerBadgeClass(t: string): string {
  switch (t) {
    case "MSI":
      return isDark.value
        ? "bg-teal-500/15 text-teal-300 border-teal-500/30"
        : "bg-teal-50 text-teal-700 border-teal-200";
    case "InnoSetup":
      return isDark.value
        ? "bg-purple-500/15 text-purple-300 border-purple-500/30"
        : "bg-purple-50 text-purple-700 border-purple-200";
    case "NSIS":
      return isDark.value
        ? "bg-blue-500/15 text-blue-300 border-blue-500/30"
        : "bg-blue-50 text-blue-700 border-blue-200";
    case "Squirrel":
      return isDark.value
        ? "bg-indigo-500/15 text-indigo-300 border-indigo-500/30"
        : "bg-indigo-50 text-indigo-700 border-indigo-200";
    case "Portable":
      return isDark.value
        ? "bg-sky-500/15 text-sky-300 border-sky-500/30"
        : "bg-sky-50 text-sky-700 border-sky-200";
    default:
      return isDark.value
        ? "bg-amber-500/15 text-amber-300 border-amber-500/30"
        : "bg-amber-50 text-amber-700 border-amber-200";
  }
}

async function handleDroppedPaths(paths: string[]) {
  if (!paths || paths.length === 0) return;
  let added: InstalledApp | null = null;
  for (const p of paths) {
    try {
      const app = await invoke<InstalledApp>("inspect_portable_target", { path: p });
      const idx = portableApps.value.findIndex((x) => x.id === app.id);
      if (idx >= 0) {
        portableApps.value[idx] = app;
      } else {
        portableApps.value.unshift(app);
      }
      added = app;
    } catch (e) {
      showToast(String(e));
    }
  }
  if (added) {
    archFilter.value = "orphan";
    selectedAppId.value = added.id;
    showToast(`已识别绿色软件「${added.name}」，右侧可预览关联路径或强制清理`);
  }
}

async function handlePickPortableFolder() {
  if (pickingPortable.value) return;
  pickingPortable.value = true;
  try {
    const folder = await invoke<string | null>("pick_portable_folder");
    if (folder) {
      await handleDroppedPaths([folder]);
    }
  } catch (e) {
    showToast(String(e));
  } finally {
    pickingPortable.value = false;
  }
}

function removePortableFromList(id: string) {
  portableApps.value = portableApps.value.filter((p) => p.id !== id);
  if (selectedAppId.value === id) {
    selectedAppId.value = filteredApps.value[0]?.id ?? null;
  }
}

async function copyText(text: string, label = "内容") {
  if (!text) return;
  await navigator.clipboard.writeText(text);
  showToast(`已复制${label}到剪贴板`);
}

// Locking processes detected via Win32 Restart Manager
const lockingProcesses = ref<LockingProcess[]>([]);
const checkingLocks = ref(false);
const isForceMode = ref(false);

// Recycle Bin option for residual file cleanup (default OFF, persisted in localStorage)
const useRecycleBin = ref(localStorage.getItem("plumewipe_recycle_bin") === "true");
function toggleRecycleBin() {
  useRecycleBin.value = !useRecycleBin.value;
  localStorage.setItem("plumewipe_recycle_bin", useRecycleBin.value ? "true" : "false");
}

// Registry .reg backup option before deleting registry keys (default OFF, persisted in localStorage)
const backupRegistry = ref(localStorage.getItem("plumewipe_backup_registry") === "true");
function toggleBackupRegistry() {
  backupRegistry.value = !backupRegistry.value;
  localStorage.setItem("plumewipe_backup_registry", backupRegistry.value ? "true" : "false");
}

// Live residual & registry scan progress
const scanProgress = ref<ScanProgress>({
  percent: 0,
  stage: "正在准备扫描...",
  current_target: "",
  found_count: 0,
});

// Anti-jump batched size updates from Phase 2 background scanner
const pendingSizeUpdates = new Map<string, number>();
let sizeFlushTimer: ReturnType<typeof setTimeout> | null = null;
function flushPendingSizes() {
  if (sizeFlushTimer) {
    clearTimeout(sizeFlushTimer);
    sizeFlushTimer = null;
  }
  if (pendingSizeUpdates.size === 0) return;
  for (const [id, sizeBytes] of pendingSizeUpdates.entries()) {
    const target = apps.value.find((a) => a.id === id);
    if (target) target.size_bytes = sizeBytes;
  }
  pendingSizeUpdates.clear();
}

let unlistenSizeUpdated: UnlistenFn | null = null;
let unlistenSizesDone: UnlistenFn | null = null;
let unlistenDownloadProgress: UnlistenFn | null = null;
let unlistenScanProgress: UnlistenFn | null = null;
let unlistenDragDrop: UnlistenFn | null = null;

// Bulk multi-select uninstall state
const bulkMode = ref(false);
const bulkSelectedIds = ref<Set<string>>(new Set());
const bulkUwpIds = ref<Set<string>>(new Set());
const bulkAbortRequested = ref(false);
const bulkProgress = ref<{ active: boolean; currentIndex: number; total: number; currentName: string }>({
  active: false,
  currentIndex: 0,
  total: 0,
  currentName: "",
});

function formatPreviewReason(reason: string): string {
  const map: Record<string, string> = {
    原软件安装目录残留: "程序主安装目录",
    卸载列表注册表项残留: "注册表卸载入口",
    开机自启注册表残留: "开机自启动项",
    系统开机自启注册表残留: "系统开机自启动项",
    "Shell MuiCache 路径缓存残留": "系统执行缓存 (MuiCache)",
    兼容性助手执行记录残留: "兼容性执行记录",
  };
  if (map[reason]) return map[reason];
  return reason.replace(/残留$/, "");
}

// Broken uninstaller fallback banner inside confirm modal
const uninstallerMissingMsg = ref<string | null>(null);

// Settings & History Modal + Export Menu
const settingsModalOpen = ref(false);
const settingsTab = ref<"general" | "history">("general");
const cleanHistory = ref<CleanHistoryRecord[]>([]);
const exportMenuOpen = ref(false);
const downloadProgress = ref<DownloadProgress | null>(null);

// Context Menu state
const ctxMenu = ref<{
  visible: boolean;
  x: number;
  y: number;
  app: InstalledApp | null;
}>({
  visible: false,
  x: 0,
  y: 0,
  app: null,
});

// Uninstall & Residual Workflow Modal state
type ModalStage =
  | "closed"
  | "confirm"
  | "monitoring"
  | "scanning"
  | "results"
  | "cleaning"
  | "report";
const modalStage = ref<ModalStage>("closed");
const activeApp = ref<InstalledApp | null>(null);
const residuals = ref<ResidualItem[]>([]);
const selectedResidualIds = ref<Set<string>>(new Set());
const cleanReport = ref<CleanReport | null>(null);
const monitorInfo = ref<string>("");

// Update checker state
const appVersion = ref("0.1.0");
const updateModalOpen = ref(false);
const checkingUpdate = ref(false);
const downloadingUpdate = ref(false);
const updateInfo = ref<UpdateInfo | null>(null);
const updateError = ref<string | null>(null);

async function checkForUpdates(silent = false) {
  if (!silent) {
    updateModalOpen.value = true;
  }
  checkingUpdate.value = true;
  updateError.value = null;
  try {
    const info = await invoke<UpdateInfo>("check_for_updates");
    updateInfo.value = info;
    appVersion.value = info.current_version;
  } catch (e) {
    updateError.value = String(e);
  } finally {
    checkingUpdate.value = false;
  }
}

async function handleDownloadUpdate() {
  const info = updateInfo.value;
  if (!info || !info.download_url) return;
  downloadingUpdate.value = true;
  updateError.value = null;
  downloadProgress.value = { downloaded_bytes: 0, total_bytes: 0, percent: 0 };
  try {
    await invoke<string>("download_and_launch_update", {
      downloadUrl: info.download_url,
      assetName: info.asset_name || `Plumewipe_${info.latest_version}_x64-setup.exe`,
    });
    showToast("新版本安装向导已启动，主程序即将退出以完成更新");
  } catch (e) {
    const msg = String(e);
    if (!msg.includes("已取消")) {
      updateError.value = msg;
    } else {
      showToast(msg);
    }
  } finally {
    downloadingUpdate.value = false;
    downloadProgress.value = null;
  }
}

async function handleCancelDownload() {
  try {
    await invoke("cancel_update_download");
  } catch {
    // ignore
  }
}

async function openSettingsModal(tab: "general" | "history" = "general") {
  settingsTab.value = tab;
  settingsModalOpen.value = true;
  try {
    cleanHistory.value = await invoke<CleanHistoryRecord[]>("get_clean_history");
  } catch {
    cleanHistory.value = [];
  }
}

async function handleClearHistory() {
  try {
    await invoke("clear_clean_history");
    cleanHistory.value = [];
    showToast("已清空清理历史记录");
  } catch (e) {
    showToast(String(e));
  }
}

async function handleOpenBackupsRoot() {
  try {
    await invoke("open_backups_root");
  } catch (e) {
    showToast(String(e));
  }
}

async function handleClearSizeCache() {
  try {
    await invoke("clear_size_cache");
    showToast("已清空体积缓存，正在重新核算...");
    await loadApps();
  } catch (e) {
    showToast(String(e));
  }
}

async function handleExportList(format: "html" | "md" | "csv") {
  exportMenuOpen.value = false;
  try {
    const savedPath = await invoke<string>("export_app_list", {
      format,
      apps: apps.value,
      uwpApps: uwpApps.value,
    });
    showToast(`软件清单已导出至桌面：${savedPath.split("\\").pop()}`);
    await invoke("open_folder", { path: savedPath });
  } catch (e) {
    showToast(String(e));
  }
}

function toggleBulkMode() {
  bulkMode.value = !bulkMode.value;
  if (!bulkMode.value) {
    bulkSelectedIds.value = new Set();
    bulkUwpIds.value = new Set();
  }
}

function toggleBulkItem(id: string) {
  const next = new Set(bulkSelectedIds.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  bulkSelectedIds.value = next;
}

function toggleBulkUwpItem(id: string) {
  const next = new Set(bulkUwpIds.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  bulkUwpIds.value = next;
}

const bulkSelectedApps = computed(() =>
  apps.value.filter((a) => bulkSelectedIds.value.has(a.id))
);
const bulkSelectedBytes = computed(() =>
  bulkSelectedApps.value.reduce((acc, a) => acc + a.size_bytes, 0)
);
const bulkSelectedUwpApps = computed(() =>
  uwpApps.value.filter((u) => bulkUwpIds.value.has(u.id))
);

async function executeBulkUwpUninstall() {
  const targets = [...bulkSelectedUwpApps.value];
  if (targets.length === 0) return;

  bulkAbortRequested.value = false;
  bulkProgress.value = {
    active: true,
    currentIndex: 0,
    total: targets.length,
    currentName: targets[0].name,
  };

  let successCount = 0;
  for (let i = 0; i < targets.length; i++) {
    if (bulkAbortRequested.value) break;
    const uwp = targets[i];
    bulkProgress.value.currentIndex = i + 1;
    bulkProgress.value.currentName = uwp.name;
    try {
      await invoke("uninstall_uwp_app", { packageFullName: uwp.package_full_name });
      successCount++;
    } catch {
      // continue remaining UWP packages
    }
  }

  bulkProgress.value.active = false;
  bulkMode.value = false;
  bulkUwpIds.value = new Set();
  showToast(`已成功卸载 ${successCount} / ${targets.length} 款商店应用`);
  await loadUwpApps();
}

async function executeBulkUninstall() {
  const targets = [...bulkSelectedApps.value];
  if (targets.length === 0) return;

  bulkConfirmOpen.value = false;
  bulkAbortRequested.value = false;
  bulkProgress.value = {
    active: true,
    currentIndex: 0,
    total: targets.length,
    currentName: targets[0].name,
  };

  const aggregatedResiduals: ResidualItem[] = [];
  const seenPaths = new Set<string>();
  let completedCount = 0;

  for (let i = 0; i < targets.length; i++) {
    if (bulkAbortRequested.value) break;
    const app = targets[i];
    bulkProgress.value.currentIndex = i + 1;
    bulkProgress.value.currentName = app.name;
    try {
      await invoke<UninstallMonitorResult>("start_standard_uninstall", {
        app,
        preferQuiet: bulkPreferQuiet.value,
      });
    } catch {
      // Continue remaining apps even if one uninstaller fails or is missing
    }
    completedCount++;
    try {
      const found = await invoke<ResidualItem[]>("scan_residuals", { app });
      for (const item of found) {
        const key = `${item.kind}|${item.path.toLowerCase()}|${(item.value_name || "").toLowerCase()}`;
        if (!seenPaths.has(key)) {
          seenPaths.add(key);
          aggregatedResiduals.push({
            ...item,
            id: `bulk_${aggregatedResiduals.length + 1}`,
          });
        }
      }
    } catch {
      // ignore scan error
    }
    if (bulkAbortRequested.value) break;
  }

  bulkProgress.value.active = false;
  bulkMode.value = false;
  bulkSelectedIds.value = new Set();

  activeApp.value = {
    ...targets[0],
    name: bulkAbortRequested.value
      ? `批量卸载汇总 (已执行 ${completedCount}/${targets.length} 款)`
      : `批量卸载汇总 (${completedCount} 款应用)`,
    publisher: "Plumewipe 批量清理",
    version: "",
  };
  residuals.value = aggregatedResiduals;
  const preselected = new Set<string>();
  for (const item of aggregatedResiduals) {
    if (item.confidence === "High") preselected.add(item.id);
  }
  selectedResidualIds.value = preselected;
  monitorInfo.value = bulkAbortRequested.value
    ? `已中止后续队列，共完成 ${completedCount} 款应用的卸载与残留扫描`
    : `已完成 ${completedCount} 款应用的批量卸载`;
  modalStage.value = "results";
  refreshLockingProcesses(aggregatedResiduals);
  await loadApps();
}

async function handleAbortBulk() {
  bulkAbortRequested.value = true;
  await handleSkipWait();
}

interface ChangelogSection {
  heading: string;
  items: { title: string; text: string }[];
}

const parsedReleaseNotes = computed<ChangelogSection[]>(() => {
  const raw = updateInfo.value?.release_notes?.trim();
  if (!raw) return [];

  const headingMap: Record<string, string> = {
    "what's changed": "更新内容",
    "whats changed": "更新内容",
    "new features": "新增功能",
    features: "新增功能",
    "bug fixes": "问题修复",
    improvements: "体验优化",
    "new contributors": "新增贡献者",
  };

  const sections: ChangelogSection[] = [];
  let current: ChangelogSection = { heading: "更新说明", items: [] };

  for (const rawLine of raw.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line === "---") continue;
    // Skip GitHub auto-generated Full Changelog link line
    if (/^\*{0,2}full changelog\*{0,2}\s*:/i.test(line)) continue;

    // Heading line (`## ...` or `### ...`)
    const headingMatch = line.match(/^#{1,4}\s+(.+)$/);
    if (headingMatch) {
      if (current.items.length > 0) sections.push(current);
      const rawTitle = headingMatch[1].replace(/\*\*/g, "").trim();
      const mapped = headingMap[rawTitle.toLowerCase()] ?? rawTitle;
      current = { heading: mapped, items: [] };
      continue;
    }

    // Bullet item (`- ...` or `* ...`) or plain text
    let content = line.replace(/^[-*•]\s+/, "").trim();
    // Strip GitHub auto-notes trailing `by @user in https://github.com/...`
    content = content.replace(/\s+by\s+@[\w-]+\s+in\s+https?:\/\/\S+$/i, "").trim();
    // Strip conventional commit prefix like `feat(v0.2.0): `
    content = content.replace(/^(feat|fix|chore|refactor|perf|docs)(\([^)]+\))?:\s*/i, "");
    // Clean inline code backticks
    content = content.replace(/`([^`]+)`/g, "$1");

    // Extract optional bold title `**标题**：正文`
    const boldMatch = content.match(/^\*\*(.+?)\*\*\s*[:：\-—]?\s*(.*)$/);
    if (boldMatch) {
      current.items.push({
        title: boldMatch[1].trim(),
        text: boldMatch[2].replace(/\*\*/g, "").trim(),
      });
    } else {
      current.items.push({
        title: "",
        text: content.replace(/\*\*/g, "").trim(),
      });
    }
  }

  if (current.items.length > 0) sections.push(current);
  return sections;
});

async function handleOpenExternalUrl(url: string) {
  try {
    await invoke("open_external_url", { url });
  } catch (e) {
    showToast(String(e));
  }
}

let toastTimer: ReturnType<typeof setTimeout> | null = null;
function showToast(msg: string) {
  toastMsg.value = msg;
  if (toastTimer) clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    toastMsg.value = null;
  }, 2800);
}

// Window Controls
async function winMinimize() {
  await appWindow.minimize();
}
async function winToggleMaximize() {
  await appWindow.toggleMaximize();
}
async function winClose() {
  await appWindow.close();
}

const LARGE_THRESHOLD = 500 * 1024 * 1024; // 500 MB

const categoryCounts = computed(() => {
  const all = apps.value.length;
  let user = 0;
  let machine = 0;
  let large = 0;
  let broken = 0;
  for (const a of apps.value) {
    if (a.scope === "User") user++;
    else machine++;
    if (a.size_bytes >= LARGE_THRESHOLD) large++;
    if (a.is_broken) broken++;
  }
  return {
    all,
    user,
    machine,
    large,
    uwp: uwpApps.value.length,
    orphan: broken + portableApps.value.length,
  };
});

const filteredUwpApps = computed(() => {
  const q = searchQuery.value.trim().toLowerCase();
  const list = uwpApps.value.filter((u) => {
    if (!q) return true;
    return (
      u.name.toLowerCase().includes(q) ||
      u.publisher.toLowerCase().includes(q) ||
      u.package_full_name.toLowerCase().includes(q)
    );
  });
  const dir = sortOrder.value === "asc" ? 1 : -1;
  return [...list].sort((a, b) => {
    if (sortField.value === "size_bytes") return (a.size_bytes - b.size_bytes) * dir;
    return a.name.localeCompare(b.name, "zh-CN") * dir;
  });
});

const selectedUwpApp = computed(
  () =>
    filteredUwpApps.value.find((u) => u.id === selectedUwpId.value) ??
    uwpApps.value.find((u) => u.id === selectedUwpId.value) ??
    null
);

const filteredApps = computed(() => {
  const q = searchQuery.value.trim().toLowerCase();
  const filter = archFilter.value;

  const sourceList =
    filter === "orphan"
      ? [...portableApps.value, ...apps.value.filter((a) => a.is_broken)]
      : apps.value;

  const list = sourceList.filter((app) => {
    if (filter === "user" && app.scope !== "User") return false;
    if (filter === "machine" && app.scope !== "Machine") return false;
    if (filter === "large" && app.size_bytes < LARGE_THRESHOLD) return false;

    if (!q) return true;
    return (
      app.name.toLowerCase().includes(q) ||
      app.publisher.toLowerCase().includes(q) ||
      app.install_location.toLowerCase().includes(q) ||
      app.version.toLowerCase().includes(q)
    );
  });

  const field = sortField.value;
  const dir = sortOrder.value === "asc" ? 1 : -1;

  return [...list].sort((a, b) => {
    // Keep manually dragged portable apps pinned at top of orphan view
    if (filter === "orphan") {
      const aPort = a.installer_type === "Portable" ? 0 : 1;
      const bPort = b.installer_type === "Portable" ? 0 : 1;
      if (aPort !== bPort) return aPort - bPort;
    }
    if (field === "size_bytes") {
      return (a.size_bytes - b.size_bytes) * dir;
    }
    if (field === "install_date") {
      const da = a.install_date || "0000-00-00";
      const db = b.install_date || "0000-00-00";
      return da.localeCompare(db) * dir;
    }
    if (field === "publisher") {
      return a.publisher.localeCompare(b.publisher, "zh-CN") * dir;
    }
    return a.name.localeCompare(b.name, "zh-CN") * dir;
  });
});

const selectedApp = computed(
  () =>
    filteredApps.value.find((a) => a.id === selectedAppId.value) ??
    portableApps.value.find((a) => a.id === selectedAppId.value) ??
    apps.value.find((a) => a.id === selectedAppId.value) ??
    null
);

// Watch selectedApp to load live Pearcleaner-style footprint preview
watch(
  () => selectedApp.value?.id,
  async (newId) => {
    const token = ++previewReqToken;
    const app =
      portableApps.value.find((a) => a.id === newId) ??
      apps.value.find((a) => a.id === newId);
    if (!app) {
      previewResiduals.value = [];
      previewLoading.value = false;
      return;
    }
    previewLoading.value = true;
    try {
      const res = await invoke<ResidualItem[]>("scan_residuals", { app });
      if (token === previewReqToken) {
        previewResiduals.value = res;
      }
    } catch {
      if (token === previewReqToken) {
        previewResiduals.value = [];
      }
    } finally {
      if (token === previewReqToken) {
        previewLoading.value = false;
      }
    }
  },
  { immediate: true }
);

const totalSizeBytes = computed(() =>
  apps.value.reduce((acc, item) => acc + item.size_bytes, 0)
);

const residualStats = computed(() => {
  let fileCount = 0;
  let serviceCount = 0;
  let taskCount = 0;
  let regCount = 0;
  let selectedBytes = 0;
  for (const item of residuals.value) {
    if (item.kind === "Directory" || item.kind === "File") {
      fileCount++;
    } else if (item.kind === "WindowsService") {
      serviceCount++;
    } else if (item.kind === "ScheduledTask") {
      taskCount++;
    } else {
      regCount++;
    }
    if (selectedResidualIds.value.has(item.id)) {
      selectedBytes += item.size_bytes;
    }
  }
  return {
    fileCount,
    serviceCount,
    taskCount,
    regCount,
    selectedCount: selectedResidualIds.value.size,
    selectedBytes,
  };
});

/** Avoid showing duplicate version pill if app.name already includes version */
function shouldShowVersion(app: InstalledApp): boolean {
  if (!app.version) return false;
  return !app.name.toLowerCase().includes(app.version.toLowerCase());
}

function formatBytes(bytes: number): string {
  if (!bytes || bytes <= 0) return "未知";
  const kb = 1024;
  const mb = kb * 1024;
  const gb = mb * 1024;
  if (bytes >= gb) return `${(bytes / gb).toFixed(2)} GB`;
  if (bytes >= mb) return `${(bytes / mb).toFixed(1)} MB`;
  if (bytes >= kb) return `${Math.round(bytes / kb)} KB`;
  return `${bytes} B`;
}

function setSort(field: SortField) {
  if (sortField.value === field) {
    sortOrder.value = sortOrder.value === "asc" ? "desc" : "asc";
  } else {
    sortField.value = field;
    sortOrder.value = field === "size_bytes" || field === "install_date" ? "desc" : "asc";
  }
}

async function loadApps() {
  loading.value = true;
  sizingInProgress.value = true;
  errorBanner.value = null;
  const t0 = performance.now();
  try {
    isElevated.value = await invoke<boolean>("check_is_elevated");
    const result = await invoke<InstalledApp[]>("get_installed_apps");
    apps.value = result;
    scanDurationMs.value = Math.round(performance.now() - t0);
    if (!selectedAppId.value || !result.some((a) => a.id === selectedAppId.value)) {
      const first = filteredApps.value[0] ?? result[0];
      selectedAppId.value = first ? first.id : null;
    }
  } catch (e) {
    errorBanner.value = String(e);
    sizingInProgress.value = false;
  } finally {
    loading.value = false;
  }
}

async function loadUwpApps() {
  uwpLoading.value = true;
  try {
    const res = await invoke<UwpApp[]>("get_uwp_apps");
    uwpApps.value = res;
    if (!selectedUwpId.value || !res.some((u) => u.id === selectedUwpId.value)) {
      selectedUwpId.value = res[0]?.id ?? null;
    }
  } catch (e) {
    showToast(String(e));
  } finally {
    uwpLoading.value = false;
  }
}

async function executeUninstallUwp() {
  const target = uwpConfirmApp.value;
  if (!target) return;
  uwpUninstalling.value = true;
  try {
    await invoke("uninstall_uwp_app", { packageFullName: target.package_full_name });
    showToast(`已成功卸载商店应用：${target.name}`);
    uwpConfirmApp.value = null;
    await loadUwpApps();
  } catch (e) {
    showToast(String(e));
  } finally {
    uwpUninstalling.value = false;
  }
}

async function refreshCurrentView() {
  await loadApps();
  loadUwpApps();
}

async function handleElevate() {
  try {
    await invoke("elevate_and_restart");
  } catch (e) {
    showToast(String(e));
  }
}

function onRowContextMenu(e: MouseEvent, app: InstalledApp) {
  e.preventDefault();
  selectedAppId.value = app.id;
  const menuWidth = 224;
  const menuHeight = 225;
  const x = Math.min(e.clientX, window.innerWidth - menuWidth - 10);
  const y = Math.min(e.clientY, window.innerHeight - menuHeight - 10);
  ctxMenu.value = { visible: true, x, y, app };
}

function closeContextMenu() {
  if (ctxMenu.value.visible) ctxMenu.value.visible = false;
  if (exportMenuOpen.value) exportMenuOpen.value = false;
}

async function handleOpenFolder(path: string) {
  closeContextMenu();
  if (!path) {
    showToast("该应用未记录本地安装路径");
    return;
  }
  try {
    await invoke("open_folder", { path });
  } catch (e) {
    showToast(String(e));
  }
}

async function handleJumpRegistry(regPath: string) {
  closeContextMenu();
  try {
    await invoke("jump_to_registry", { fullRegistryPath: regPath });
    showToast("已在注册表编辑器中定位该项");
  } catch (e) {
    showToast(String(e));
  }
}

async function handleCopyUninstallCmd(app: InstalledApp) {
  closeContextMenu();
  const cmd = app.uninstall_string || app.quiet_uninstall_string;
  if (!cmd) {
    showToast("无卸载命令可复制");
    return;
  }
  await navigator.clipboard.writeText(cmd);
  showToast("卸载命令已复制到剪贴板");
}

function openUninstallConfirm(app: InstalledApp) {
  if (app.installer_type === "Portable") {
    openForceRemove(app);
    return;
  }
  closeContextMenu();
  selectedAppId.value = app.id;
  activeApp.value = app;
  isForceMode.value = false;
  preferQuietSingle.value = false;
  uninstallerMissingMsg.value = null;
  residuals.value = [];
  lockingProcesses.value = [];
  selectedResidualIds.value = new Set();
  cleanReport.value = null;
  monitorInfo.value = "";
  modalStage.value = "confirm";

  // 1. Preflight check whether the official uninstaller binary still exists
  invoke("preflight_check_uninstaller", { app }).catch((err) => {
    if (activeApp.value?.id === app.id && modalStage.value === "confirm") {
      uninstallerMissingMsg.value = String(err);
    }
  });

  // 2. Pre-check running processes across both InstallLocation and associated AppData paths
  const checkPaths = new Set<string>();
  if (app.install_location) checkPaths.add(app.install_location);
  for (const item of previewFileItems.value) {
    checkPaths.add(item.path);
  }
  const pathList = [...checkPaths];
  if (pathList.length > 0) {
    checkingLocks.value = true;
    invoke<LockingProcess[]>("find_locking_processes", { paths: pathList })
      .then((procs) => {
        if (activeApp.value?.id === app.id && modalStage.value === "confirm") {
          lockingProcesses.value = procs;
        }
      })
      .catch(() => {
        lockingProcesses.value = [];
      })
      .finally(() => {
        checkingLocks.value = false;
      });
  }
}

async function openForceRemove(app: InstalledApp) {
  closeContextMenu();
  selectedAppId.value = app.id;
  activeApp.value = app;
  isForceMode.value = true;
  uninstallerMissingMsg.value = null;
  cleanReport.value = null;
  monitorInfo.value = "强制卸载模式：跳过自带卸载程序，直接检测文件占用进程并彻底清除所有文件与注册表项";
  await runResidualScanOnly(app);
}

async function executeUninstallAndScan() {
  const app = activeApp.value;
  if (!app) return;

  uninstallerMissingMsg.value = null;
  modalStage.value = "monitoring";
  monitorInfo.value = "";
  try {
    const res = await invoke<UninstallMonitorResult>("start_standard_uninstall", {
      app,
      preferQuiet: preferQuietSingle.value,
    });
    monitorInfo.value = res.message;
    await runResidualScanOnly(app);
  } catch (e) {
    const errStr = String(e);
    modalStage.value = "confirm";
    if (errStr.startsWith("UNINSTALLER_MISSING:")) {
      uninstallerMissingMsg.value = errStr.replace("UNINSTALLER_MISSING:", "").trim();
    } else {
      showToast(errStr);
    }
  }
}

async function handleSkipWait() {
  try {
    await invoke("skip_uninstall_wait");
  } catch (e) {
    showToast(String(e));
  }
}

async function openResidualScanDirect(app: InstalledApp) {
  closeContextMenu();
  selectedAppId.value = app.id;
  activeApp.value = app;
  isForceMode.value = false;
  cleanReport.value = null;
  monitorInfo.value = "深度关联与残留扫描结果";
  await runResidualScanOnly(app);
}

async function refreshLockingProcesses(items: ResidualItem[]) {
  const fsPaths = items
    .filter((i) => i.kind === "Directory" || i.kind === "File")
    .map((i) => i.path);
  if (fsPaths.length === 0) {
    lockingProcesses.value = [];
    return;
  }
  checkingLocks.value = true;
  try {
    lockingProcesses.value = await invoke<LockingProcess[]>("find_locking_processes", {
      paths: fsPaths,
    });
  } catch {
    lockingProcesses.value = [];
  } finally {
    checkingLocks.value = false;
  }
}

async function handleKillLockingProcess(proc: LockingProcess) {
  try {
    await invoke("terminate_locking_process", {
      pid: proc.pid,
      serviceName: proc.service_name || null,
    });
    showToast(
      proc.service_name
        ? `已停止服务 ${proc.service_name} 并结束进程 (PID ${proc.pid})`
        : `已结束占用进程 (PID ${proc.pid})`
    );
    if (modalStage.value === "confirm" && activeApp.value) {
      const paths = new Set<string>();
      if (activeApp.value.install_location) paths.add(activeApp.value.install_location);
      previewFileItems.value.forEach((i) => paths.add(i.path));
      lockingProcesses.value = await invoke<LockingProcess[]>("find_locking_processes", {
        paths: [...paths],
      });
    } else {
      await refreshLockingProcesses(residuals.value);
    }
  } catch (e) {
    showToast(String(e));
  }
}

async function handleKillAllLockingProcesses() {
  for (const proc of [...lockingProcesses.value]) {
    try {
      await invoke("terminate_locking_process", {
        pid: proc.pid,
        serviceName: proc.service_name || null,
      });
    } catch {
      // continue killing remaining
    }
  }
  showToast("已尝试停止关联服务并结束所有占用进程");
  if (modalStage.value === "confirm" && activeApp.value) {
    const paths = new Set<string>();
    if (activeApp.value.install_location) paths.add(activeApp.value.install_location);
    previewFileItems.value.forEach((i) => paths.add(i.path));
    lockingProcesses.value = await invoke<LockingProcess[]>("find_locking_processes", {
      paths: [...paths],
    });
  } else {
    await refreshLockingProcesses(residuals.value);
  }
}

async function runResidualScanOnly(app: InstalledApp) {
  modalStage.value = "scanning";
  lockingProcesses.value = [];
  scanProgress.value = {
    percent: 0,
    stage: "正在初始化残留与注册表扫描...",
    current_target: "",
    found_count: 0,
  };
  try {
    const found = await invoke<ResidualItem[]>("scan_residuals", {
      app,
      emitProgress: true,
    });
    residuals.value = found;
    const preselected = new Set<string>();
    for (const item of found) {
      if (item.confidence === "High") {
        preselected.add(item.id);
      }
    }
    selectedResidualIds.value = preselected;
    modalStage.value = "results";
    // Detect locking processes via Win32 Restart Manager
    refreshLockingProcesses(found);
    loadApps();
  } catch (e) {
    modalStage.value = "closed";
    showToast(String(e));
  }
}

function toggleResidualItem(id: string) {
  const next = new Set(selectedResidualIds.value);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  selectedResidualIds.value = next;
}

function selectResidualsByRule(rule: "high" | "all" | "none") {
  const next = new Set<string>();
  if (rule === "all") {
    residuals.value.forEach((r) => next.add(r.id));
  } else if (rule === "high") {
    residuals.value.filter((r) => r.confidence === "High").forEach((r) => next.add(r.id));
  }
  selectedResidualIds.value = next;
}

async function executeCleanResiduals() {
  const app = activeApp.value;
  if (!app || selectedResidualIds.value.size === 0) return;

  const targets: CleanTarget[] = residuals.value
    .filter((r) => selectedResidualIds.value.has(r.id))
    .map((r) => ({
      kind: r.kind,
      path: r.path,
      value_name: r.value_name,
    }));

  modalStage.value = "cleaning";
  try {
    const report = await invoke<CleanReport>("clean_residuals", {
      appName: app.name,
      targets,
      scheduleRebootOnLock: true,
      useRecycleBin: useRecycleBin.value,
      backupRegistry: backupRegistry.value,
    });
    cleanReport.value = report;
    modalStage.value = "report";
    if (app.installer_type === "Portable" && report.deleted_count > 0) {
      portableApps.value = portableApps.value.filter((p) => p.id !== app.id);
    }
    await loadApps();
  } catch (e) {
    modalStage.value = "results";
    showToast(String(e));
  }
}

function closeModal() {
  if (modalStage.value === "monitoring" || modalStage.value === "cleaning") return;
  modalStage.value = "closed";
}

function handleGlobalKeydown(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") {
    e.preventDefault();
    searchInputRef.value?.focus();
    searchInputRef.value?.select();
  } else if (e.key === "F5") {
    e.preventDefault();
    if (!loading.value) loadApps();
  } else if (e.key === "Escape") {
    exportMenuOpen.value = false;
    if (ctxMenu.value.visible) closeContextMenu();
    else if (settingsModalOpen.value) settingsModalOpen.value = false;
    else if (updateModalOpen.value && !downloadingUpdate.value) updateModalOpen.value = false;
    else if (modalStage.value !== "closed") closeModal();
  } else if (
    modalStage.value === "closed" &&
    !settingsModalOpen.value &&
    !updateModalOpen.value &&
    !uwpConfirmApp.value &&
    !bulkProgress.value.active
  ) {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const delta = e.key === "ArrowDown" ? 1 : -1;
      if (archFilter.value === "uwp") {
        const list = filteredUwpApps.value;
        if (list.length === 0) return;
        const idx = list.findIndex((u) => u.id === selectedUwpId.value);
        const nextIdx = Math.max(0, Math.min(list.length - 1, idx + delta));
        selectedUwpId.value = list[nextIdx].id;
        document
          .querySelector(`[data-app-row="${CSS.escape(list[nextIdx].id)}"]`)
          ?.scrollIntoView({ block: "nearest" });
      } else {
        const list = filteredApps.value;
        if (list.length === 0) return;
        const idx = list.findIndex((a) => a.id === selectedAppId.value);
        const nextIdx = Math.max(0, Math.min(list.length - 1, idx + delta));
        selectedAppId.value = list[nextIdx].id;
        document
          .querySelector(`[data-app-row="${CSS.escape(list[nextIdx].id)}"]`)
          ?.scrollIntoView({ block: "nearest" });
      }
    } else if (e.key === "Enter" && !bulkMode.value) {
      const tag = (e.target as HTMLElement | null)?.tagName?.toLowerCase();
      if (tag === "input" || tag === "button" || tag === "textarea") return;
      if (archFilter.value === "uwp" && selectedUwpApp.value) {
        uwpConfirmApp.value = selectedUwpApp.value;
      } else if (selectedApp.value) {
        openUninstallConfirm(selectedApp.value);
      }
    }
  }
}

const mediaQuery = window.matchMedia("(prefers-color-scheme: dark)");
function onSystemThemeChange(e: MediaQueryListEvent) {
  systemDark.value = e.matches;
}

onMounted(async () => {
  mediaQuery.addEventListener("change", onSystemThemeChange);
  unlistenSizeUpdated = await listen<AppSizeUpdate>("app-size-updated", (event) => {
    const { id, size_bytes } = event.payload;
    pendingSizeUpdates.set(id, size_bytes);
    if (!sizeFlushTimer) {
      sizeFlushTimer = setTimeout(flushPendingSizes, 500);
    }
  });
  unlistenSizesDone = await listen("app-sizes-done", () => {
    flushPendingSizes();
    sizingInProgress.value = false;
  });
  unlistenDownloadProgress = await listen<DownloadProgress>("update-download-progress", (event) => {
    downloadProgress.value = event.payload;
  });
  unlistenScanProgress = await listen<ScanProgress>("residual-scan-progress", (event) => {
    scanProgress.value = event.payload;
  });
  unlistenDragDrop = await appWindow.onDragDropEvent((event) => {
    if (event.payload.type === "over" || event.payload.type === "enter") {
      isDraggingFile.value = true;
    } else if (event.payload.type === "drop") {
      isDraggingFile.value = false;
      handleDroppedPaths(event.payload.paths);
    } else {
      isDraggingFile.value = false;
    }
  });

  loadApps();
  loadUwpApps();
  try {
    appVersion.value = await invoke<string>("get_app_version");
  } catch {
    // ignore
  }
  if (autoCheckUpdate.value) {
    checkForUpdates(true);
  }
  window.addEventListener("click", closeContextMenu);
  window.addEventListener("keydown", handleGlobalKeydown);
});

onBeforeUnmount(() => {
  mediaQuery.removeEventListener("change", onSystemThemeChange);
  if (unlistenSizeUpdated) unlistenSizeUpdated();
  if (unlistenSizesDone) unlistenSizesDone();
  if (unlistenDownloadProgress) unlistenDownloadProgress();
  if (unlistenScanProgress) unlistenScanProgress();
  if (unlistenDragDrop) unlistenDragDrop();
  window.removeEventListener("click", closeContextMenu);
  window.removeEventListener("keydown", handleGlobalKeydown);
});
</script>

<template>
  <div
    class="flex h-screen w-screen overflow-hidden text-[13px] transition-colors duration-200 border"
    :class="
      isDark
        ? 'bg-[#18181B] text-zinc-100 border-zinc-800'
        : 'bg-[#F5F5F7] text-zinc-900 border-zinc-300/80'
    "
  >
    <!-- ==================== LEFT SIDEBAR (macOS Finder / CleanMyMac Style) ==================== -->
    <aside
      class="w-[216px] shrink-0 flex flex-col justify-between border-r transition-colors"
      :class="
        isDark
          ? 'bg-[#141417] border-zinc-800/80'
          : 'bg-[#ECEEF2]/85 backdrop-blur-xl border-zinc-200/90'
      "
    >
      <div>
        <!-- Top Brand + Drag Region -->
        <div
          data-tauri-drag-region
          class="h-13 px-4 flex items-center gap-2.5 select-none"
        >
          <img
            data-tauri-drag-region
            :src="logoUrl"
            alt="Plumewipe"
            class="w-7.5 h-7.5 rounded-[8px] shadow-xs shrink-0 pointer-events-none"
          />
          <div data-tauri-drag-region class="leading-tight">
            <div data-tauri-drag-region class="font-semibold text-[14px] tracking-tight">
              净卸
            </div>
            <div
              data-tauri-drag-region
              class="text-[10.5px] tracking-wide"
              :class="isDark ? 'text-zinc-500' : 'text-zinc-400'"
            >
              Plumewipe
            </div>
          </div>
        </div>

        <!-- Sidebar Navigation -->
        <div class="px-3 pt-2 space-y-1">
          <div
            class="px-2.5 pb-1 text-[11px] font-medium tracking-wide"
            :class="isDark ? 'text-zinc-500' : 'text-zinc-400'"
          >
            软件视图
          </div>

          <button
            v-for="nav in [
              { key: 'all', label: '全部应用', count: categoryCounts.all, icon: Boxes },
              { key: 'user', label: '当前用户', count: categoryCounts.user, icon: User },
              { key: 'machine', label: '所有用户', count: categoryCounts.machine, icon: Users },
              { key: 'large', label: '大型应用', count: categoryCounts.large, icon: HardDrive },
              { key: 'uwp', label: '商店应用', count: categoryCounts.uwp, icon: ShoppingBag },
              { key: 'orphan', label: '孤立与绿色', count: categoryCounts.orphan, icon: Unlink },
            ] as const"
            :key="nav.key"
            @click="archFilter = nav.key"
            class="w-full flex items-center justify-between px-2.5 py-2 rounded-xl text-[13px] font-medium transition-all cursor-pointer"
            :class="
              archFilter === nav.key
                ? isDark
                  ? 'bg-blue-500/20 text-blue-400'
                  : 'bg-white text-blue-600 shadow-[0_1px_3px_rgba(0,0,0,0.06)]'
                : isDark
                  ? 'text-zinc-400 hover:bg-zinc-800/60 hover:text-zinc-200'
                  : 'text-zinc-600 hover:bg-white/60 hover:text-zinc-900'
            "
          >
            <div class="flex items-center gap-2.5">
              <component
                :is="nav.icon"
                class="w-4 h-4 shrink-0"
                :class="
                  archFilter === nav.key
                    ? isDark
                      ? 'text-blue-400'
                      : 'text-blue-500'
                    : isDark
                      ? 'text-zinc-500'
                      : 'text-zinc-400'
                "
              />
              <span>{{ nav.label }}</span>
            </div>
            <span
              class="text-[11px] px-1.5 py-0.5 rounded-md font-mono"
              :class="
                archFilter === nav.key
                  ? isDark
                    ? 'bg-blue-500/20 text-blue-300'
                    : 'bg-blue-50 text-blue-600'
                  : isDark
                    ? 'text-zinc-500'
                    : 'text-zinc-400'
              "
            >
              {{ nav.count }}
            </span>
          </button>
        </div>
      </div>

      <!-- Bottom Storage Summary & Admin Card -->
      <div class="p-3 space-y-2.5">
        <div
          class="rounded-2xl p-3.5 border transition-colors"
          :class="
            isDark
              ? 'bg-[#1D1D21] border-zinc-800/90'
              : 'bg-white/90 border-zinc-200/80 shadow-[0_1px_2px_rgba(0,0,0,0.03)]'
          "
        >
          <div class="flex items-center justify-between text-xs mb-1">
            <span :class="isDark ? 'text-zinc-400' : 'text-zinc-500'">已安装总占用</span>
            <span
              v-if="sizingInProgress"
              class="text-[10.5px] text-blue-500 flex items-center gap-1"
            >
              <Loader2 class="w-2.5 h-2.5 animate-spin" />
              <span>核算中</span>
            </span>
            <span
              v-else-if="scanDurationMs > 0"
              class="text-[10.5px]"
              :class="isDark ? 'text-zinc-500' : 'text-zinc-400'"
            >
              {{ scanDurationMs }} ms
            </span>
          </div>
          <div class="text-lg font-bold tracking-tight tabular-nums">
            {{ formatBytes(totalSizeBytes) }}
          </div>
          <div
            class="text-[11px] mt-0.5"
            :class="isDark ? 'text-zinc-500' : 'text-zinc-400'"
          >
            共检测到 {{ apps.length }} 款桌面程序
          </div>

          <div class="mt-3 pt-2.5 border-t" :class="isDark ? 'border-zinc-800' : 'border-zinc-100'">
            <div
              v-if="isElevated"
              class="flex items-center gap-1.5 text-[11.5px] font-medium"
              :class="isDark ? 'text-emerald-400' : 'text-emerald-600'"
            >
              <ShieldCheck class="w-3.5 h-3.5 shrink-0" />
              <span>管理员模式已就绪</span>
            </div>
            <button
              v-else
              @click="handleElevate"
              class="w-full flex items-center justify-center gap-1.5 py-1.5 px-2.5 rounded-lg text-xs font-medium bg-amber-500/15 text-amber-600 dark:text-amber-400 hover:bg-amber-500/25 transition cursor-pointer whitespace-nowrap"
            >
              <ShieldAlert class="w-3.5 h-3.5 shrink-0" />
              <span>点击以管理员身份提权</span>
            </button>
          </div>
        </div>

        <!-- Version & Update Checker Bar -->
        <div class="flex items-center justify-between px-1.5 text-[11px]">
          <span class="font-mono" :class="isDark ? 'text-zinc-500' : 'text-zinc-400'">
            v{{ appVersion }}
          </span>
          <button
            @click="checkForUpdates(false)"
            class="flex items-center gap-1 font-medium transition cursor-pointer"
            :class="
              updateInfo?.has_update
                ? 'text-blue-500 hover:text-blue-400'
                : isDark
                  ? 'text-zinc-400 hover:text-zinc-200'
                  : 'text-zinc-500 hover:text-zinc-800'
            "
          >
            <span
              v-if="updateInfo?.has_update"
              class="w-1.5 h-1.5 rounded-full bg-blue-500 animate-pulse"
            />
            <Download v-else class="w-3 h-3" />
            <span>
              {{ updateInfo?.has_update ? `新版本 v${updateInfo.latest_version}` : "检查更新" }}
            </span>
          </button>
        </div>
      </div>
    </aside>

    <!-- ==================== RIGHT MAIN AREA (Header + Split App List & Inspector) ==================== -->
    <div class="flex-1 flex flex-col min-w-0">
      <!-- Unified Frameless Top Bar -->
      <header
        data-tauri-drag-region
        class="relative z-30 h-13 px-4 flex items-center justify-between gap-3 border-b shrink-0 transition-colors"
        :class="
          isDark
            ? 'bg-[#1C1C20] border-zinc-800/80'
            : 'bg-white/85 backdrop-blur-md border-zinc-200/80'
        "
      >
        <!-- macOS Spotlight-style Search Pill -->
        <div class="relative w-72 xl:w-84">
          <Search
            class="w-3.5 h-3.5 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none"
            :class="isDark ? 'text-zinc-500' : 'text-zinc-400'"
          />
          <input
            ref="searchInputRef"
            v-model="searchQuery"
            type="text"
            placeholder="搜索应用、厂商或路径 (Ctrl+F)"
            class="w-full pl-8.5 pr-7 py-1.5 rounded-xl text-[12.5px] border transition focus:outline-none focus:ring-2 focus:ring-blue-500/30"
            :class="
              isDark
                ? 'bg-zinc-900/90 border-zinc-700/80 text-zinc-100 placeholder-zinc-500 focus:border-blue-500'
                : 'bg-zinc-100/90 border-zinc-200/90 text-zinc-900 placeholder-zinc-400 focus:bg-white focus:border-blue-500'
            "
          />
          <button
            v-if="searchQuery"
            @click="searchQuery = ''"
            class="absolute right-2 top-1/2 -translate-y-1/2 p-0.5 rounded-full hover:bg-zinc-500/20"
          >
            <X class="w-3 h-3" />
          </button>
        </div>

        <!-- Segmented Sort Pills -->
        <div
          class="flex items-center p-0.5 rounded-xl border"
          :class="
            isDark
              ? 'bg-zinc-900/90 border-zinc-800'
              : 'bg-zinc-100 border-zinc-200/70'
          "
        >
          <button
            v-for="s in [
              { key: 'size_bytes', label: '按大小' },
              { key: 'name', label: '按名称' },
              { key: 'install_date', label: '按日期' },
            ] as const"
            :key="s.key"
            @click="setSort(s.key)"
            class="flex items-center gap-1 px-2.5 py-1 rounded-[9px] text-xs font-medium transition cursor-pointer whitespace-nowrap"
            :class="
              sortField === s.key
                ? isDark
                  ? 'bg-zinc-800 text-zinc-100 shadow-xs'
                  : 'bg-white text-zinc-900 shadow-xs'
                : isDark
                  ? 'text-zinc-400 hover:text-zinc-200'
                  : 'text-zinc-500 hover:text-zinc-800'
            "
          >
            <span>{{ s.label }}</span>
            <template v-if="sortField === s.key">
              <ArrowUp v-if="sortOrder === 'asc'" class="w-3 h-3 text-blue-500" />
              <ArrowDown v-else class="w-3 h-3 text-blue-500" />
            </template>
          </button>
        </div>

        <div data-tauri-drag-region class="flex-1 h-full" />

        <!-- Toolbar Utilities + Window Buttons -->
        <div class="flex items-center gap-1">
          <button
            @click="toggleBulkMode"
            class="px-2 py-1 rounded-lg text-xs font-medium flex items-center gap-1 transition cursor-pointer whitespace-nowrap"
            :class="
              bulkMode
                ? 'bg-blue-600 text-white shadow-xs'
                : isDark
                  ? 'text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800'
                  : 'text-zinc-600 hover:text-zinc-900 hover:bg-zinc-100'
            "
            title="开启批量多选卸载模式"
          >
            <CheckSquare class="w-3.5 h-3.5" />
            <span>{{ bulkMode ? "退出批量" : "批量" }}</span>
          </button>

          <!-- Export Dropdown -->
          <div class="relative" @click.stop>
            <button
              @click="exportMenuOpen = !exportMenuOpen"
              class="p-1.5 rounded-lg transition cursor-pointer"
              :class="
                isDark
                  ? 'text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800'
                  : 'text-zinc-500 hover:text-zinc-900 hover:bg-zinc-100'
              "
              title="导出装机软件清单 (HTML / Markdown / CSV)"
            >
              <FileDown class="w-4 h-4" />
            </button>
            <div
              v-if="exportMenuOpen"
              class="absolute right-0 mt-1.5 w-44 rounded-xl border shadow-xl py-1 text-xs z-50 backdrop-blur-xl"
              :class="
                isDark
                  ? 'bg-zinc-900/95 border-zinc-700 text-zinc-100'
                  : 'bg-white/95 border-zinc-200 text-zinc-800'
              "
            >
              <div
                class="px-3 py-1 text-[10.5px] font-medium"
                :class="isDark ? 'text-zinc-500' : 'text-zinc-400'"
              >
                导出装机软件清单至桌面
              </div>
              <button
                @click="handleExportList('html')"
                class="w-full px-3 py-1.5 text-left hover:bg-blue-500 hover:text-white transition cursor-pointer"
              >
                网页表格 (.html)
              </button>
              <button
                @click="handleExportList('md')"
                class="w-full px-3 py-1.5 text-left hover:bg-blue-500 hover:text-white transition cursor-pointer"
              >
                Markdown 清单 (.md)
              </button>
              <button
                @click="handleExportList('csv')"
                class="w-full px-3 py-1.5 text-left hover:bg-blue-500 hover:text-white transition cursor-pointer"
              >
                Excel 表格 (.csv)
              </button>
            </div>
          </div>

          <button
            @click="refreshCurrentView"
            :disabled="loading || uwpLoading"
            class="p-1.5 rounded-lg transition cursor-pointer"
            :class="
              isDark
                ? 'text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800'
                : 'text-zinc-500 hover:text-zinc-900 hover:bg-zinc-100'
            "
            title="刷新列表 (F5)"
          >
            <RefreshCw class="w-4 h-4" :class="{ 'animate-spin text-blue-500': loading || uwpLoading }" />
          </button>

          <button
            @click="openSettingsModal('general')"
            class="p-1.5 rounded-lg transition cursor-pointer"
            :class="
              isDark
                ? 'text-zinc-400 hover:text-zinc-100 hover:bg-zinc-800'
                : 'text-zinc-500 hover:text-zinc-900 hover:bg-zinc-100'
            "
            title="设置与清理历史记录"
          >
            <Settings class="w-4 h-4" />
          </button>

          <button
            @click="toggleTheme"
            class="p-1.5 rounded-lg transition cursor-pointer"
            :class="
              isDark
                ? 'text-zinc-400 hover:text-amber-300 hover:bg-zinc-800'
                : 'text-zinc-500 hover:text-zinc-900 hover:bg-zinc-100'
            "
            :title="isDark ? '切换至清爽浅色模式' : '切换至深空灰暗色模式'"
          >
            <Sun v-if="isDark" class="w-4 h-4" />
            <Moon v-else class="w-4 h-4" />
          </button>

          <div class="h-4 w-px mx-1" :class="isDark ? 'bg-zinc-800' : 'bg-zinc-200'" />

          <!-- Sleek Window Controls -->
          <button
            @click="winMinimize"
            class="w-7 h-7 rounded-lg flex items-center justify-center transition cursor-pointer"
            :class="isDark ? 'text-zinc-400 hover:bg-zinc-800' : 'text-zinc-500 hover:bg-zinc-100'"
            title="最小化"
          >
            <Minus class="w-3.5 h-3.5" />
          </button>
          <button
            @click="winToggleMaximize"
            class="w-7 h-7 rounded-lg flex items-center justify-center transition cursor-pointer"
            :class="isDark ? 'text-zinc-400 hover:bg-zinc-800' : 'text-zinc-500 hover:bg-zinc-100'"
            title="最大化 / 还原"
          >
            <Square class="w-3 h-3" />
          </button>
          <button
            @click="winClose"
            class="w-7 h-7 rounded-lg flex items-center justify-center transition cursor-pointer hover:bg-red-500 hover:text-white"
            :class="isDark ? 'text-zinc-400' : 'text-zinc-500'"
            title="关闭"
          >
            <X class="w-3.5 h-3.5" />
          </button>
        </div>
      </header>

      <!-- Error Banner -->
      <div
        v-if="errorBanner"
        class="px-4 py-2 bg-red-500/10 border-b border-red-500/20 text-red-600 dark:text-red-400 flex items-center justify-between text-xs"
      >
        <span>扫描出错：{{ errorBanner }}</span>
        <button @click="errorBanner = null"><X class="w-3.5 h-3.5" /></button>
      </div>

      <!-- ==================== SPLIT CONTENT: APP LIST + INSPECTOR ==================== -->
      <!-- UWP / Windows Store Apps View -->
      <div v-if="archFilter === 'uwp'" class="flex-1 flex min-h-0">
        <section
          class="flex-1 overflow-y-auto px-3 py-2.5 transition-colors relative"
          :class="isDark ? 'bg-[#1C1C20]' : 'bg-white'"
        >
          <div
            v-if="uwpLoading && uwpApps.length === 0"
            class="h-full flex flex-col items-center justify-center gap-3 opacity-70"
          >
            <Loader2 class="w-7 h-7 text-blue-500 animate-spin" />
            <span class="text-xs">正在扫描 Windows Store / UWP 应用...</span>
          </div>

          <div
            v-else-if="filteredUwpApps.length === 0"
            class="h-full flex flex-col items-center justify-center gap-2 opacity-50"
          >
            <ShoppingBag class="w-9 h-9" />
            <span class="text-xs">没有找到可卸载的商店应用</span>
          </div>

          <div v-else class="space-y-1">
            <div
              v-for="uwp in filteredUwpApps"
              :key="uwp.id"
              :data-app-row="uwp.id"
              @click="bulkMode ? toggleBulkUwpItem(uwp.id) : (selectedUwpId = uwp.id)"
              @dblclick="!bulkMode && (uwpConfirmApp = uwp)"
              class="group flex items-center justify-between gap-3 px-3 py-2.5 rounded-xl transition-all cursor-pointer"
              :class="
                (bulkMode ? bulkUwpIds.has(uwp.id) : selectedUwpId === uwp.id)
                  ? isDark
                    ? 'bg-blue-500/20 ring-1 ring-blue-400/35'
                    : 'bg-blue-50/95 ring-1 ring-blue-500/25'
                  : isDark
                    ? 'hover:bg-zinc-800/60'
                    : 'hover:bg-zinc-100/80'
              "
            >
              <div class="flex items-center gap-3 min-w-0 flex-1">
                <input
                  v-if="bulkMode"
                  type="checkbox"
                  :checked="bulkUwpIds.has(uwp.id)"
                  @click.stop="toggleBulkUwpItem(uwp.id)"
                  class="rounded accent-blue-600 shrink-0"
                />
                <div
                  class="w-10 h-10 rounded-[11px] flex items-center justify-center shrink-0 border overflow-hidden"
                  :class="
                    isDark
                      ? 'bg-zinc-800/90 border-zinc-700/70'
                      : 'bg-slate-200/80 border-slate-300/70 shadow-[0_1px_3px_rgba(0,0,0,0.05)]'
                  "
                >
                  <img
                    v-if="uwp.icon_data_url"
                    :src="uwp.icon_data_url"
                    :alt="uwp.name"
                    class="w-6 h-6 object-contain"
                  />
                  <ShoppingBag v-else class="w-5 h-5 text-blue-500" />
                </div>
                <div class="min-w-0 flex-1">
                  <div class="flex items-center gap-1.5 min-w-0">
                    <span class="font-medium text-[13.5px] truncate">{{ uwp.name }}</span>
                    <span
                      class="text-[10px] px-1.5 py-0.2 rounded-md font-medium shrink-0"
                      :class="
                        isDark
                          ? 'bg-sky-500/15 text-sky-300'
                          : 'bg-sky-50 text-sky-700 border border-sky-200/70'
                      "
                    >
                      UWP
                    </span>
                  </div>
                  <div
                    class="flex items-center gap-1.5 text-[11.5px] truncate mt-0.5"
                    :class="isDark ? 'text-zinc-400' : 'text-zinc-500'"
                  >
                    <span class="truncate">{{ uwp.publisher || "Microsoft Store" }}</span>
                    <span class="opacity-40">·</span>
                    <span class="font-mono text-[11px] shrink-0">v{{ uwp.version }}</span>
                  </div>
                </div>
              </div>

              <span
                v-if="uwp.size_bytes > 0"
                class="px-2.5 py-1 rounded-lg font-mono text-xs font-medium tabular-nums whitespace-nowrap"
                :class="isDark ? 'text-zinc-400' : 'text-zinc-500'"
              >
                {{ formatBytes(uwp.size_bytes) }}
              </span>
            </div>
          </div>

          <!-- Floating Bulk UWP Uninstall Action Bar -->
          <div
            v-if="bulkMode && bulkSelectedUwpApps.length > 0"
            class="sticky bottom-3 mt-3 mx-1 px-4 py-2.5 rounded-2xl border shadow-xl backdrop-blur-xl flex items-center justify-between gap-3"
            :class="
              isDark
                ? 'bg-zinc-900/95 border-zinc-700 text-zinc-100'
                : 'bg-white/95 border-zinc-200 text-zinc-900'
            "
          >
            <div class="text-xs">
              已选 <strong class="text-blue-500">{{ bulkSelectedUwpApps.length }}</strong> 款商店应用
            </div>
            <div class="flex items-center gap-2">
              <button
                @click="bulkUwpIds = new Set()"
                class="px-2.5 py-1 rounded-lg text-xs opacity-70 hover:opacity-100 cursor-pointer"
              >
                清空
              </button>
              <button
                @click="executeBulkUwpUninstall"
                class="flex items-center gap-1.5 px-3.5 py-1.5 rounded-xl bg-[#FF3B30] hover:bg-[#E6352B] text-white text-xs font-medium cursor-pointer whitespace-nowrap"
              >
                <Trash2 class="w-3.5 h-3.5" />
                <span>批量卸载商店应用</span>
              </button>
            </div>
          </div>
        </section>

        <aside
          class="w-[340px] xl:w-[370px] shrink-0 border-l flex flex-col overflow-hidden transition-colors"
          :class="
            isDark
              ? 'bg-[#161619] border-zinc-800/80'
              : 'bg-[#F8F9FA] border-zinc-200/90'
          "
        >
          <div
            v-if="!selectedUwpApp"
            class="h-full flex flex-col items-center justify-center p-8 text-center opacity-50 gap-2"
          >
            <ShoppingBag class="w-8 h-8" />
            <div class="text-xs">选择一款商店应用查看详情并卸载</div>
          </div>

          <div v-else class="p-5 space-y-4">
            <div class="flex items-start gap-3.5">
              <div
                class="w-14 h-14 rounded-[15px] flex items-center justify-center shrink-0 border"
                :class="
                  isDark
                    ? 'bg-zinc-800/90 border-zinc-700'
                    : 'bg-slate-200/80 border-slate-300/70 shadow-sm'
                "
              >
                <img
                  v-if="selectedUwpApp.icon_data_url"
                  :src="selectedUwpApp.icon_data_url"
                  class="w-9 h-9 object-contain"
                />
                <ShoppingBag v-else class="w-7 h-7 text-blue-500" />
              </div>
              <div class="min-w-0 flex-1 pt-0.5">
                <h2 class="font-semibold text-[15px] leading-snug break-words">
                  {{ selectedUwpApp.name }}
                </h2>
                <p
                  class="text-xs mt-0.5 truncate"
                  :class="isDark ? 'text-zinc-400' : 'text-zinc-500'"
                >
                  {{ selectedUwpApp.publisher || "Microsoft Store" }}
                </p>
              </div>
            </div>

            <div
              class="grid grid-cols-3 gap-2 p-2.5 rounded-xl border text-center"
              :class="
                isDark
                  ? 'bg-[#1F1F23] border-zinc-800'
                  : 'bg-white border-zinc-200/70 shadow-[0_1px_2px_rgba(0,0,0,0.02)]'
              "
            >
              <div>
                <div class="text-[10.5px]" :class="isDark ? 'text-zinc-500' : 'text-zinc-400'">
                  占用空间
                </div>
                <div class="font-semibold text-xs mt-0.5 tabular-nums">
                  {{ formatBytes(selectedUwpApp.size_bytes) }}
                </div>
              </div>
              <div class="border-x" :class="isDark ? 'border-zinc-800' : 'border-zinc-100'">
                <div class="text-[10.5px]" :class="isDark ? 'text-zinc-500' : 'text-zinc-400'">
                  架构
                </div>
                <div class="font-semibold text-xs mt-0.5">{{ selectedUwpApp.architecture }}</div>
              </div>
              <div>
                <div class="text-[10.5px]" :class="isDark ? 'text-zinc-500' : 'text-zinc-400'">
                  版本
                </div>
                <div class="font-semibold text-xs mt-0.5 font-mono truncate px-1">
                  {{ selectedUwpApp.version }}
                </div>
              </div>
            </div>

            <div class="space-y-2">
              <button
                @click="uwpConfirmApp = selectedUwpApp"
                class="w-full py-2.5 px-4 rounded-xl bg-[#FF3B30] hover:bg-[#E6352B] text-white font-medium text-[13px] shadow-sm shadow-red-500/20 flex items-center justify-center gap-2 transition cursor-pointer whitespace-nowrap"
              >
                <Trash2 class="w-4 h-4 shrink-0" />
                <span>一键卸载商店应用</span>
              </button>

              <button
                @click="handleOpenFolder(selectedUwpApp.install_location)"
                class="w-full py-2 px-3 rounded-xl border text-xs font-medium flex items-center justify-center gap-1.5 transition cursor-pointer"
                :class="
                  isDark
                    ? 'bg-zinc-800/80 border-zinc-700/80 text-zinc-200 hover:bg-zinc-800'
                    : 'bg-white border-zinc-200/90 text-zinc-700 hover:bg-zinc-50'
                "
              >
                <FolderOpen class="w-3.5 h-3.5 text-amber-500" />
                <span>打开应用包目录</span>
              </button>
            </div>

            <div
              class="rounded-xl border p-3 space-y-2 text-[11px]"
              :class="isDark ? 'bg-[#1D1D21] border-zinc-800' : 'bg-white border-zinc-200/70'"
            >
              <div>
                <div :class="isDark ? 'text-zinc-500' : 'text-zinc-400'">PackageFullName</div>
                <div class="font-mono break-all mt-0.5 opacity-85">
                  {{ selectedUwpApp.package_full_name }}
                </div>
              </div>
              <div class="pt-1.5 border-t" :class="isDark ? 'border-zinc-800' : 'border-zinc-100'">
                <div :class="isDark ? 'text-zinc-500' : 'text-zinc-400'">安装位置</div>
                <div class="font-mono break-all mt-0.5 opacity-85">
                  {{ selectedUwpApp.install_location }}
                </div>
              </div>
            </div>
          </div>
        </aside>
      </div>

      <!-- Classic Win32 Desktop Apps & Orphan/Portable Split View -->
      <div v-else class="flex-1 flex min-h-0">
        <!-- CENTER: Clean macOS App List -->
        <section
          class="flex-1 overflow-y-auto px-3 py-2.5 transition-colors relative"
          :class="isDark ? 'bg-[#1C1C20]' : 'bg-white'"
        >
          <!-- Drag & Drop Zone for Portable / Green Software (shown in 'orphan' view) -->
          <div
            v-if="archFilter === 'orphan'"
            class="mb-3 rounded-2xl border-2 border-dashed p-5 text-center transition-all"
            :class="
              isDraggingFile
                ? isDark
                  ? 'border-blue-400 bg-blue-500/15'
                  : 'border-blue-500 bg-blue-50'
                : isDark
                  ? 'border-zinc-700/90 bg-zinc-900/50 hover:border-blue-500/50'
                  : 'border-blue-200 bg-blue-50/45 hover:border-blue-400/70'
            "
          >
            <div class="flex flex-col items-center gap-2">
              <div
                class="w-10 h-10 rounded-xl flex items-center justify-center"
                :class="isDark ? 'bg-blue-500/15 text-blue-400' : 'bg-blue-100/80 text-blue-600'"
              >
                <FolderPlus class="w-5 h-5" />
              </div>
              <div class="text-[13px] font-semibold">
                将绿色便携软件文件夹、主程序 (.exe) 或快捷方式拖入此处
              </div>
              <div class="text-[11.5px] opacity-65 max-w-md">
                无需注册表卸载入口 · 自动反向追踪 AppData 配置、注册表键值、桌面快捷方式、后台服务与计划任务
              </div>
              <button
                @click="handlePickPortableFolder"
                :disabled="pickingPortable"
                class="mt-1 px-3.5 py-1.5 rounded-xl border text-xs font-medium inline-flex items-center gap-1.5 transition cursor-pointer disabled:opacity-50"
                :class="
                  isDark
                    ? 'bg-zinc-800 border-zinc-700 text-zinc-200 hover:bg-zinc-700'
                    : 'bg-white border-zinc-200/90 text-zinc-700 hover:bg-zinc-50 shadow-xs'
                "
              >
                <FolderOpen class="w-3.5 h-3.5 text-blue-500" />
                <span>{{ pickingPortable ? "正在打开选择器..." : "浏览选择文件夹..." }}</span>
              </button>
            </div>
          </div>

          <div
            v-if="loading && apps.length === 0"
            class="h-full flex flex-col items-center justify-center gap-3 opacity-70"
          >
            <Loader2 class="w-7 h-7 text-blue-500 animate-spin" />
            <span class="text-xs">正在扫描已安装应用...</span>
          </div>

          <div
            v-else-if="filteredApps.length === 0"
            class="py-16 flex flex-col items-center justify-center gap-2 opacity-50"
          >
            <Unlink v-if="archFilter === 'orphan'" class="w-9 h-9" />
            <Package v-else class="w-9 h-9" />
            <span class="text-xs">
              {{
                archFilter === "orphan"
                  ? "未检测到损坏或孤立程序项，可直接拖入绿色便携软件进行强制清理"
                  : "没有找到匹配的应用"
              }}
            </span>
          </div>

          <div v-else class="space-y-1">
            <div
              v-for="app in filteredApps"
              :key="app.id"
              :data-app-row="app.id"
              @click="bulkMode ? toggleBulkItem(app.id) : (selectedAppId = app.id)"
              @dblclick="!bulkMode && openUninstallConfirm(app)"
              @contextmenu="onRowContextMenu($event, app)"
              class="group flex items-center justify-between gap-3 px-3 py-2.5 rounded-xl transition-all cursor-pointer"
              :class="
                (bulkMode ? bulkSelectedIds.has(app.id) : selectedAppId === app.id)
                  ? isDark
                    ? 'bg-blue-500/20 ring-1 ring-blue-400/35'
                    : 'bg-blue-50/95 ring-1 ring-blue-500/25'
                  : isDark
                    ? 'hover:bg-zinc-800/60'
                    : 'hover:bg-zinc-100/80'
              "
            >
              <!-- Left: Optional Bulk Checkbox + Squircle App Icon + Title & Subtitle -->
              <div class="flex items-center gap-3 min-w-0 flex-1">
                <input
                  v-if="bulkMode"
                  type="checkbox"
                  :checked="bulkSelectedIds.has(app.id)"
                  @click.stop="toggleBulkItem(app.id)"
                  class="rounded accent-blue-600 shrink-0"
                />
                <div
                  class="w-10 h-10 rounded-[11px] flex items-center justify-center shrink-0 border transition-colors"
                  :class="
                    isDark
                      ? 'bg-zinc-800/90 border-zinc-700/70'
                      : 'bg-white border-zinc-200/80 shadow-[0_1px_3px_rgba(0,0,0,0.05)]'
                  "
                >
                  <img
                    v-if="app.icon_data_url"
                    :src="app.icon_data_url"
                    :alt="app.name"
                    class="w-6 h-6 object-contain"
                  />
                  <Package
                    v-else
                    class="w-5 h-5"
                    :class="isDark ? 'text-zinc-500' : 'text-zinc-400'"
                  />
                </div>

                <div class="min-w-0 flex-1">
                  <div class="flex items-center gap-1.5 min-w-0">
                    <span class="font-medium text-[13.5px] truncate" :title="app.name">
                      {{ app.name }}
                    </span>
                    <span
                      v-if="shouldShowVersion(app)"
                      class="text-[11px] px-1.5 py-0.2 rounded-md shrink-0 max-w-[100px] truncate"
                      :class="
                        isDark
                          ? 'bg-zinc-800 text-zinc-400'
                          : 'bg-zinc-100 text-zinc-500'
                      "
                    >
                      {{ app.version }}
                    </span>
                    <span
                      v-if="app.installer_type === 'Portable'"
                      class="text-[10px] px-1.5 py-0.2 rounded-md font-medium shrink-0 whitespace-nowrap border"
                      :class="
                        isDark
                          ? 'bg-sky-500/15 text-sky-300 border-sky-500/30'
                          : 'bg-sky-50 text-sky-700 border-sky-200/70'
                      "
                    >
                      绿色便携
                    </span>
                    <span
                      v-else-if="app.is_broken"
                      class="text-[10px] px-1.5 py-0.2 rounded-md font-medium shrink-0 whitespace-nowrap border"
                      :class="
                        isDark
                          ? 'bg-red-500/15 text-red-300 border-red-500/30'
                          : 'bg-red-50 text-red-700 border-red-200/70'
                      "
                      :title="app.broken_reason"
                    >
                      {{ app.broken_reason || "卸载程序丢失" }}
                    </span>
                    <span
                      v-else-if="app.arch === 'x86'"
                      class="text-[10px] px-1.5 py-0.2 rounded-md font-medium shrink-0 whitespace-nowrap"
                      :class="
                        isDark
                          ? 'bg-amber-500/15 text-amber-300'
                          : 'bg-amber-50 text-amber-700 border border-amber-200/70'
                      "
                    >
                      32位
                    </span>
                  </div>

                  <div
                    class="flex items-center gap-1.5 text-[11.5px] truncate mt-0.5"
                    :class="isDark ? 'text-zinc-400' : 'text-zinc-500'"
                  >
                    <span class="truncate">{{ app.publisher || "未知发行商" }}</span>
                    <template v-if="app.install_date">
                      <span class="opacity-40">·</span>
                      <span class="font-mono text-[11px] shrink-0">{{ app.install_date }}</span>
                    </template>
                  </div>
                </div>
              </div>

              <!-- Right: Quick Remove for Portable/Orphan + Clean Size Pill -->
              <div class="flex items-center gap-2 shrink-0">
                <button
                  v-if="archFilter === 'orphan' && !bulkMode"
                  @click.stop="openForceRemove(app)"
                  class="px-2.5 py-1 rounded-lg text-[11px] font-medium border transition cursor-pointer whitespace-nowrap"
                  :class="
                    isDark
                      ? 'bg-amber-500/15 border-amber-500/30 text-amber-300 hover:bg-amber-500/25'
                      : 'bg-amber-50 border-amber-200 text-amber-700 hover:bg-amber-100'
                  "
                >
                  强制清理
                </button>
                <button
                  v-if="app.installer_type === 'Portable' && !bulkMode"
                  @click.stop="removePortableFromList(app.id)"
                  class="p-1 rounded-lg opacity-45 hover:opacity-100 transition cursor-pointer"
                  title="从列表移除（不删除磁盘文件）"
                >
                  <X class="w-3.5 h-3.5" />
                </button>
                <span
                  v-if="app.size_bytes > 0"
                  class="px-2.5 py-1 rounded-lg font-mono text-xs font-medium tabular-nums whitespace-nowrap"
                  :class="
                    app.size_bytes >= 1024 * 1024 * 1024
                      ? isDark
                        ? 'bg-orange-500/15 text-orange-300'
                        : 'bg-orange-50 text-orange-700 border border-orange-200/60'
                      : app.size_bytes >= 200 * 1024 * 1024
                        ? isDark
                          ? 'bg-blue-500/15 text-blue-300'
                          : 'bg-blue-50/80 text-blue-700'
                        : isDark
                          ? 'text-zinc-400'
                          : 'text-zinc-500'
                  "
                >
                  {{ formatBytes(app.size_bytes) }}
                </span>
              </div>
            </div>
          </div>

          <!-- Floating Bulk Uninstall Action Bar -->
          <div
            v-if="bulkMode && bulkSelectedApps.length > 0"
            class="sticky bottom-3 mt-3 mx-1 px-4 py-2.5 rounded-2xl border shadow-xl backdrop-blur-xl flex items-center justify-between gap-3"
            :class="
              isDark
                ? 'bg-zinc-900/95 border-zinc-700 text-zinc-100'
                : 'bg-white/95 border-zinc-200 text-zinc-900'
            "
          >
            <div class="text-xs">
              已选 <strong class="text-blue-500">{{ bulkSelectedApps.length }}</strong> 款应用
              <span class="opacity-60 ml-1">（预计释放 {{ formatBytes(bulkSelectedBytes) }}）</span>
            </div>
            <div class="flex items-center gap-2">
              <button
                @click="bulkSelectedIds = new Set()"
                class="px-2.5 py-1 rounded-lg text-xs opacity-70 hover:opacity-100 cursor-pointer"
              >
                清空
              </button>
              <button
                @click="bulkConfirmOpen = true"
                class="flex items-center gap-1.5 px-3.5 py-1.5 rounded-xl bg-[#FF3B30] hover:bg-[#E6352B] text-white text-xs font-medium cursor-pointer whitespace-nowrap"
              >
                <Trash2 class="w-3.5 h-3.5" />
                <span>查看静默队列并卸载</span>
              </button>
            </div>
          </div>
        </section>

        <!-- RIGHT: Pearcleaner-Style Detail & Live Footprint Inspector -->
        <aside
          class="w-[340px] xl:w-[370px] shrink-0 border-l flex flex-col overflow-hidden transition-colors"
          :class="
            isDark
              ? 'bg-[#161619] border-zinc-800/80'
              : 'bg-[#F8F9FA] border-zinc-200/90'
          "
        >
          <div
            v-if="!selectedApp"
            class="h-full flex flex-col items-center justify-center p-8 text-center opacity-50 gap-2"
          >
            <Sparkles class="w-8 h-8" />
            <div class="text-xs">在左侧选择一款应用查看详情与文件分布</div>
          </div>

          <template v-else>
            <!-- Hero App Card -->
            <div class="p-5 pb-4">
              <div class="flex items-start gap-3.5">
                <div
                  class="w-14 h-14 rounded-[15px] flex items-center justify-center shrink-0 border"
                  :class="
                    isDark
                      ? 'bg-zinc-800/90 border-zinc-700'
                      : 'bg-white border-zinc-200/90 shadow-sm'
                  "
                >
                  <img
                    v-if="selectedApp.icon_data_url"
                    :src="selectedApp.icon_data_url"
                    :alt="selectedApp.name"
                    class="w-9 h-9 object-contain"
                  />
                  <Package v-else class="w-7 h-7 text-zinc-400" />
                </div>

                <div class="min-w-0 flex-1 pt-0.5">
                  <h2 class="font-semibold text-[15px] leading-snug break-words">
                    {{ selectedApp.name }}
                  </h2>
                  <p
                    class="text-xs mt-0.5 truncate"
                    :class="isDark ? 'text-zinc-400' : 'text-zinc-500'"
                  >
                    {{ selectedApp.publisher || "未知发行商" }}
                  </p>
                </div>
              </div>

              <!-- Key Metadata Grid -->
              <div
                class="grid grid-cols-3 gap-2 mt-4 p-2.5 rounded-xl border text-center"
                :class="
                  isDark
                    ? 'bg-[#1F1F23] border-zinc-800'
                    : 'bg-white border-zinc-200/70 shadow-[0_1px_2px_rgba(0,0,0,0.02)]'
                "
              >
                <div>
                  <div class="text-[10.5px]" :class="isDark ? 'text-zinc-500' : 'text-zinc-400'">
                    占用空间
                  </div>
                  <div class="font-semibold text-xs mt-0.5 tabular-nums">
                    {{ formatBytes(selectedApp.size_bytes) }}
                  </div>
                </div>
                <div class="border-x" :class="isDark ? 'border-zinc-800' : 'border-zinc-100'">
                  <div class="text-[10.5px]" :class="isDark ? 'text-zinc-500' : 'text-zinc-400'">
                    架构 / 范围
                  </div>
                  <div class="font-semibold text-xs mt-0.5">
                    {{ selectedApp.arch === "x64" ? "64 位" : "32 位" }} ·
                    {{ selectedApp.scope === "User" ? "用户" : "系统" }}
                  </div>
                </div>
                <div>
                  <div class="text-[10.5px]" :class="isDark ? 'text-zinc-500' : 'text-zinc-400'">
                    安装日期
                  </div>
                  <div class="font-semibold text-xs mt-0.5 font-mono">
                    {{ selectedApp.install_date || "—" }}
                  </div>
                </div>
              </div>

              <!-- Primary & Secondary Actions -->
              <div class="mt-3.5 space-y-2">
                <div v-if="selectedApp.installer_type === 'Portable'" class="flex items-center gap-2">
                  <button
                    @click="openForceRemove(selectedApp)"
                    class="flex-1 py-2.5 px-3 rounded-xl bg-[#FF3B30] hover:bg-[#E6352B] active:scale-[0.99] text-white font-medium text-[13px] shadow-sm shadow-red-500/20 flex items-center justify-center gap-1.5 transition cursor-pointer whitespace-nowrap"
                  >
                    <Zap class="w-4 h-4 shrink-0" />
                    <span>强制清理绿色软件与残留</span>
                  </button>
                </div>
                <div v-else class="flex items-center gap-2">
                  <button
                    @click="openUninstallConfirm(selectedApp)"
                    class="flex-1 py-2.5 px-3 rounded-xl bg-[#FF3B30] hover:bg-[#E6352B] active:scale-[0.99] text-white font-medium text-[13px] shadow-sm shadow-red-500/20 flex items-center justify-center gap-1.5 transition cursor-pointer whitespace-nowrap"
                  >
                    <Trash2 class="w-4 h-4 shrink-0" />
                    <span>卸载应用</span>
                  </button>
                  <button
                    @click="openForceRemove(selectedApp)"
                    class="py-2.5 px-3 rounded-xl border font-medium text-xs flex items-center justify-center gap-1 transition cursor-pointer whitespace-nowrap"
                    :class="
                      isDark
                        ? 'bg-amber-500/15 border-amber-500/35 text-amber-300 hover:bg-amber-500/25'
                        : 'bg-amber-50 border-amber-200 text-amber-700 hover:bg-amber-100'
                    "
                    title="强制卸载：跳过自带卸载器，检测并结束占用进程后彻底清除"
                  >
                    <Zap class="w-3.5 h-3.5 shrink-0" />
                    <span>强制卸载</span>
                  </button>
                </div>

                <div class="grid grid-cols-3 gap-1.5">
                  <button
                    @click="handleOpenFolder(selectedApp.install_location)"
                    :disabled="!selectedApp.install_location"
                    :title="
                      selectedApp.install_location
                        ? `打开安装目录：${selectedApp.install_location}`
                        : '该软件未在注册表中记录安装目录'
                    "
                    class="py-1.5 px-2 rounded-lg border text-xs font-medium flex items-center justify-center gap-1.5 transition cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed whitespace-nowrap"
                    :class="
                      isDark
                        ? 'bg-zinc-800/80 border-zinc-700/80 text-zinc-200 hover:bg-zinc-800'
                        : 'bg-white border-zinc-200/90 text-zinc-700 hover:bg-zinc-50'
                    "
                  >
                    <FolderOpen class="w-3.5 h-3.5 text-amber-500 shrink-0" />
                    <span>安装目录</span>
                  </button>
                  <button
                    @click="handleJumpRegistry(selectedApp.full_registry_path)"
                    :disabled="!selectedApp.full_registry_path"
                    :title="
                      selectedApp.full_registry_path
                        ? `在 Regedit 中打开：${selectedApp.full_registry_path}`
                        : '绿色软件无标准注册表卸载入口'
                    "
                    class="py-1.5 px-2 rounded-lg border text-xs font-medium flex items-center justify-center gap-1.5 transition cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed whitespace-nowrap"
                    :class="
                      isDark
                        ? 'bg-zinc-800/80 border-zinc-700/80 text-zinc-200 hover:bg-zinc-800'
                        : 'bg-white border-zinc-200/90 text-zinc-700 hover:bg-zinc-50'
                    "
                  >
                    <Database class="w-3.5 h-3.5 text-emerald-500 shrink-0" />
                    <span>注册表</span>
                  </button>
                  <button
                    @click="openResidualScanDirect(selectedApp)"
                    class="py-1.5 px-2 rounded-lg border text-xs font-medium flex items-center justify-center gap-1.5 transition cursor-pointer whitespace-nowrap"
                    :class="
                      isDark
                        ? 'bg-zinc-800/80 border-zinc-700/80 text-zinc-200 hover:bg-zinc-800'
                        : 'bg-white border-zinc-200/90 text-zinc-700 hover:bg-zinc-50'
                    "
                  >
                    <Sparkles class="w-3.5 h-3.5 text-blue-500 shrink-0" />
                    <span>仅扫残留</span>
                  </button>
                </div>

                <!-- Collapsible Detailed Metadata -->
                <div
                  class="rounded-xl border text-[11px] overflow-hidden"
                  :class="isDark ? 'bg-[#1D1D21] border-zinc-800' : 'bg-white border-zinc-200/70'"
                >
                  <button
                    @click="showAppMeta = !showAppMeta"
                    class="w-full px-3 py-2 flex items-center justify-between cursor-pointer transition"
                    :class="isDark ? 'hover:bg-zinc-800/50 text-zinc-300' : 'hover:bg-zinc-50 text-zinc-600'"
                  >
                    <span class="font-medium">详细元信息（版本 / 路径 / 卸载命令）</span>
                    <ChevronDown v-if="showAppMeta" class="w-3.5 h-3.5 opacity-60" />
                    <ChevronRight v-else class="w-3.5 h-3.5 opacity-60" />
                  </button>
                  <div
                    v-if="showAppMeta"
                    class="px-3 pb-2.5 pt-1.5 border-t space-y-2"
                    :class="isDark ? 'border-zinc-800' : 'border-zinc-100'"
                  >
                    <div class="flex items-center justify-between gap-2">
                      <span :class="isDark ? 'text-zinc-500' : 'text-zinc-400'">安装包类型</span>
                      <div class="flex items-center gap-1.5">
                        <span
                          class="text-[10px] px-1.5 py-0.2 rounded-md border font-medium"
                          :class="installerBadgeClass(selectedApp.installer_type)"
                        >
                          {{ installerLabel(selectedApp.installer_type) }}
                        </span>
                        <span
                          v-if="selectedApp.silent_args_hint"
                          class="font-mono text-[10px] opacity-75"
                        >
                          {{ selectedApp.silent_args_hint }}
                        </span>
                      </div>
                    </div>
                    <div class="flex items-center justify-between gap-2">
                      <span :class="isDark ? 'text-zinc-500' : 'text-zinc-400'">版本号</span>
                      <span class="font-mono truncate">
                        {{ selectedApp.version || "未记录" }}
                      </span>
                    </div>
                    <div v-if="selectedApp.install_location" class="space-y-0.5">
                      <div class="flex items-center justify-between">
                        <span :class="isDark ? 'text-zinc-500' : 'text-zinc-400'">安装路径</span>
                        <button
                          @click="copyText(selectedApp.install_location, '安装路径')"
                          class="text-blue-500 hover:underline cursor-pointer"
                        >
                          复制
                        </button>
                      </div>
                      <div class="font-mono text-[10.5px] break-all opacity-80">
                        {{ selectedApp.install_location }}
                      </div>
                    </div>
                    <div class="space-y-0.5">
                      <div class="flex items-center justify-between">
                        <span :class="isDark ? 'text-zinc-500' : 'text-zinc-400'">卸载命令</span>
                        <button
                          @click="
                            copyText(
                              selectedApp.uninstall_string || selectedApp.quiet_uninstall_string,
                              '卸载命令'
                            )
                          "
                          class="text-blue-500 hover:underline cursor-pointer"
                        >
                          复制
                        </button>
                      </div>
                      <div class="font-mono text-[10.5px] break-all opacity-80">
                        {{ selectedApp.uninstall_string || selectedApp.quiet_uninstall_string || "—" }}
                      </div>
                    </div>
                  </div>
                </div>
              </div>
            </div>

            <!-- Pearcleaner Live Footprint List (Associated Directories & Registry Keys) -->
            <div
              class="flex-1 flex flex-col min-h-0 border-t px-4 pt-3 pb-3"
              :class="isDark ? 'border-zinc-800/80' : 'border-zinc-200/80'"
            >
              <div class="flex items-center justify-between mb-2">
                <span
                  class="text-[11.5px] font-semibold"
                  :class="isDark ? 'text-zinc-300' : 'text-zinc-700'"
                >
                  系统关联文件与注册表分布
                </span>
                <span
                  class="text-[11px] px-1.5 py-0.2 rounded-md font-mono"
                  :class="
                    isDark ? 'bg-zinc-800 text-zinc-400' : 'bg-zinc-200/70 text-zinc-600'
                  "
                >
                  {{ previewLoading ? "..." : `${previewResiduals.length} 项` }}
                </span>
              </div>

              <div
                v-if="previewLoading"
                class="flex-1 flex items-center justify-center gap-2 text-xs opacity-60"
              >
                <Loader2 class="w-4 h-4 animate-spin text-blue-500" />
                <span>正在透视关联路径...</span>
              </div>

              <div
                v-else-if="previewResiduals.length === 0"
                class="flex-1 flex items-center justify-center text-xs opacity-50"
              >
                未发现额外分散目录
              </div>

              <div v-else class="flex-1 overflow-y-auto space-y-2.5 pr-1">
                <!-- Disk Files & Directories Group -->
                <div v-if="previewFileItems.length > 0" class="space-y-1.5">
                  <div
                    class="text-[10.5px] font-medium px-0.5 flex items-center justify-between"
                    :class="isDark ? 'text-zinc-500' : 'text-zinc-400'"
                  >
                    <span>磁盘文件与目录</span>
                    <span class="font-mono">{{ previewFileItems.length }}</span>
                  </div>
                  <div
                    v-for="item in previewFileItems"
                    :key="item.id"
                    @click="handleOpenFolder(item.path)"
                    class="group p-2 rounded-xl border transition cursor-pointer flex items-start gap-2"
                    :class="
                      isDark
                        ? 'bg-[#1D1D21] border-zinc-800/90 hover:border-zinc-700'
                        : 'bg-white border-zinc-200/70 hover:border-blue-300 shadow-[0_1px_2px_rgba(0,0,0,0.02)]'
                    "
                    :title="`${item.path}（点击打开目录）`"
                  >
                    <div class="mt-0.5 shrink-0">
                      <Folder v-if="item.kind === 'Directory'" class="w-3.5 h-3.5 text-amber-500" />
                      <FileText v-else class="w-3.5 h-3.5 text-blue-500" />
                    </div>
                    <div class="min-w-0 flex-1">
                      <div class="flex items-center justify-between gap-1.5">
                        <span
                          class="text-[11px] font-medium truncate"
                          :class="isDark ? 'text-zinc-300' : 'text-zinc-700'"
                        >
                          {{ formatPreviewReason(item.reason) }}
                        </span>
                        <span
                          v-if="item.size_bytes > 0"
                          class="text-[10.5px] font-mono shrink-0"
                          :class="isDark ? 'text-zinc-400' : 'text-zinc-500'"
                        >
                          {{ formatBytes(item.size_bytes) }}
                        </span>
                      </div>
                      <div
                        class="text-[10.5px] font-mono truncate mt-0.5"
                        :class="isDark ? 'text-zinc-500' : 'text-zinc-400'"
                      >
                        {{ item.path }}
                      </div>
                    </div>
                    <button
                      @click.stop="copyText(item.path, '路径')"
                      class="opacity-0 group-hover:opacity-100 p-1 rounded hover:bg-zinc-500/15 shrink-0 cursor-pointer transition"
                      title="复制路径"
                    >
                      <Copy class="w-3 h-3 opacity-70" />
                    </button>
                  </div>
                </div>

                <!-- Windows Services Group -->
                <div v-if="previewServiceItems.length > 0" class="space-y-1.5">
                  <div
                    class="text-[10.5px] font-medium px-0.5 flex items-center justify-between"
                    :class="isDark ? 'text-zinc-500' : 'text-zinc-400'"
                  >
                    <span>Windows 后台服务</span>
                    <span class="font-mono">{{ previewServiceItems.length }}</span>
                  </div>
                  <div
                    v-for="item in previewServiceItems"
                    :key="item.id"
                    @click="handleJumpRegistry(item.path)"
                    class="group p-2 rounded-xl border transition cursor-pointer flex items-start gap-2"
                    :class="
                      isDark
                        ? 'bg-[#1D1D21] border-zinc-800/90 hover:border-purple-500/40'
                        : 'bg-white border-zinc-200/70 hover:border-purple-300 shadow-[0_1px_2px_rgba(0,0,0,0.02)]'
                    "
                    :title="`${item.path}（点击在注册表中查看服务）`"
                  >
                    <div class="mt-0.5 shrink-0">
                      <Server class="w-3.5 h-3.5 text-purple-500" />
                    </div>
                    <div class="min-w-0 flex-1">
                      <div class="text-[11px] font-medium truncate" :class="isDark ? 'text-zinc-300' : 'text-zinc-700'">
                        {{ item.value_name || formatPreviewReason(item.reason) }}
                      </div>
                      <div class="text-[10.5px] truncate mt-0.5" :class="isDark ? 'text-zinc-500' : 'text-zinc-400'">
                        {{ formatPreviewReason(item.reason) }}
                      </div>
                    </div>
                  </div>
                </div>

                <!-- Scheduled Tasks Group -->
                <div v-if="previewTaskItems.length > 0" class="space-y-1.5">
                  <div
                    class="text-[10.5px] font-medium px-0.5 flex items-center justify-between"
                    :class="isDark ? 'text-zinc-500' : 'text-zinc-400'"
                  >
                    <span>系统计划任务</span>
                    <span class="font-mono">{{ previewTaskItems.length }}</span>
                  </div>
                  <div
                    v-for="item in previewTaskItems"
                    :key="item.id"
                    @click="item.value_name && handleOpenFolder(item.value_name)"
                    class="group p-2 rounded-xl border transition cursor-pointer flex items-start gap-2"
                    :class="
                      isDark
                        ? 'bg-[#1D1D21] border-zinc-800/90 hover:border-sky-500/40'
                        : 'bg-white border-zinc-200/70 hover:border-sky-300 shadow-[0_1px_2px_rgba(0,0,0,0.02)]'
                    "
                    :title="`${item.path}（点击定位任务定义文件）`"
                  >
                    <div class="mt-0.5 shrink-0">
                      <Clock class="w-3.5 h-3.5 text-sky-500" />
                    </div>
                    <div class="min-w-0 flex-1">
                      <div class="text-[11px] font-mono truncate" :class="isDark ? 'text-zinc-300' : 'text-zinc-700'">
                        {{ item.path }}
                      </div>
                      <div class="text-[10.5px] truncate mt-0.5" :class="isDark ? 'text-zinc-500' : 'text-zinc-400'">
                        {{ formatPreviewReason(item.reason) }}
                      </div>
                    </div>
                  </div>
                </div>

                <!-- Registry Entries Group -->
                <div v-if="previewRegItems.length > 0" class="space-y-1.5">
                  <div
                    class="text-[10.5px] font-medium px-0.5 flex items-center justify-between"
                    :class="isDark ? 'text-zinc-500' : 'text-zinc-400'"
                  >
                    <span>注册表项与键值</span>
                    <span class="font-mono">{{ previewRegItems.length }}</span>
                  </div>
                  <div
                    v-for="item in previewRegItems"
                    :key="item.id"
                    @click="handleJumpRegistry(item.path)"
                    class="group p-2 rounded-xl border transition cursor-pointer flex items-start gap-2"
                    :class="
                      isDark
                        ? 'bg-[#1D1D21] border-zinc-800/90 hover:border-zinc-700'
                        : 'bg-white border-zinc-200/70 hover:border-blue-300 shadow-[0_1px_2px_rgba(0,0,0,0.02)]'
                    "
                    :title="`${item.path}（点击在注册表编辑器中定位）`"
                  >
                    <div class="mt-0.5 shrink-0">
                      <Database class="w-3.5 h-3.5 text-emerald-500" />
                    </div>
                    <div class="min-w-0 flex-1">
                      <div
                        class="text-[11px] font-medium truncate"
                        :class="isDark ? 'text-zinc-300' : 'text-zinc-700'"
                      >
                        {{ formatPreviewReason(item.reason) }}
                      </div>
                      <div
                        class="text-[10.5px] font-mono truncate mt-0.5"
                        :class="isDark ? 'text-zinc-500' : 'text-zinc-400'"
                      >
                        {{ item.path }}
                      </div>
                    </div>
                    <button
                      @click.stop="copyText(item.path, '注册表路径')"
                      class="opacity-0 group-hover:opacity-100 p-1 rounded hover:bg-zinc-500/15 shrink-0 cursor-pointer transition"
                      title="复制注册表路径"
                    >
                      <Copy class="w-3 h-3 opacity-70" />
                    </button>
                  </div>
                </div>
              </div>
            </div>
          </template>
        </aside>
      </div>
    </div>

    <!-- ==================== macOS Frosted Context Menu ==================== -->
    <div
      v-if="ctxMenu.visible && ctxMenu.app"
      @click.stop
      class="fixed z-50 w-56 rounded-2xl backdrop-blur-xl border shadow-xl py-1.5 text-xs"
      :class="
        isDark
          ? 'bg-zinc-900/95 border-zinc-700/80 text-zinc-100'
          : 'bg-white/95 border-zinc-200/90 text-zinc-800'
      "
      :style="{ left: `${ctxMenu.x}px`, top: `${ctxMenu.y}px` }"
    >
      <div
        class="px-3.5 py-1.5 border-b font-medium truncate"
        :class="isDark ? 'border-zinc-800 text-zinc-300' : 'border-zinc-100 text-zinc-600'"
      >
        {{ ctxMenu.app.name }}
      </div>
      <div class="p-1 space-y-0.5">
        <button
          @click="openUninstallConfirm(ctxMenu.app)"
          class="w-full px-2.5 py-1.5 rounded-lg text-left flex items-center gap-2.5 text-red-500 hover:bg-red-500 hover:text-white transition cursor-pointer"
        >
          <Trash2 class="w-3.5 h-3.5" />
          <span>卸载并清理残留</span>
        </button>
        <button
          @click="openForceRemove(ctxMenu.app)"
          class="w-full px-2.5 py-1.5 rounded-lg text-left flex items-center gap-2.5 text-amber-500 hover:bg-amber-500 hover:text-white transition cursor-pointer"
        >
          <Zap class="w-3.5 h-3.5" />
          <span>强制卸载 (含进程解锁)</span>
        </button>
        <button
          @click="openResidualScanDirect(ctxMenu.app)"
          class="w-full px-2.5 py-1.5 rounded-lg text-left flex items-center gap-2.5 transition cursor-pointer"
          :class="isDark ? 'hover:bg-zinc-800' : 'hover:bg-zinc-100'"
        >
          <Sparkles class="w-3.5 h-3.5 text-blue-500" />
          <span>仅深度扫描残留项</span>
        </button>
        <div class="my-1 border-t" :class="isDark ? 'border-zinc-800' : 'border-zinc-100'" />
        <button
          @click="handleOpenFolder(ctxMenu.app.install_location)"
          :disabled="!ctxMenu.app.install_location"
          class="w-full px-2.5 py-1.5 rounded-lg text-left flex items-center gap-2.5 disabled:opacity-40 transition cursor-pointer"
          :class="isDark ? 'hover:bg-zinc-800' : 'hover:bg-zinc-100'"
        >
          <FolderOpen class="w-3.5 h-3.5 text-amber-500" />
          <span>打开安装文件夹</span>
        </button>
        <button
          @click="handleJumpRegistry(ctxMenu.app.full_registry_path)"
          class="w-full px-2.5 py-1.5 rounded-lg text-left flex items-center gap-2.5 transition cursor-pointer"
          :class="isDark ? 'hover:bg-zinc-800' : 'hover:bg-zinc-100'"
        >
          <Database class="w-3.5 h-3.5 text-emerald-500" />
          <span>在注册表中定位 (Regedit)</span>
        </button>
        <button
          @click="handleCopyUninstallCmd(ctxMenu.app)"
          class="w-full px-2.5 py-1.5 rounded-lg text-left flex items-center gap-2.5 transition cursor-pointer"
          :class="isDark ? 'hover:bg-zinc-800' : 'hover:bg-zinc-100'"
        >
          <Copy class="w-3.5 h-3.5 opacity-60" />
          <span>复制卸载命令行</span>
        </button>
      </div>
    </div>

    <!-- ==================== macOS Sheet Modal (Uninstall & Residual Clean) ==================== -->
    <div
      v-if="modalStage !== 'closed' && activeApp"
      class="fixed inset-0 z-40 bg-black/45 backdrop-blur-xs flex items-center justify-center p-6"
    >
      <div
        class="w-full max-w-2xl rounded-2xl border shadow-2xl flex flex-col max-h-[84vh] overflow-hidden"
        :class="
          isDark
            ? 'bg-[#1E1E22] border-zinc-700/80 text-zinc-100'
            : 'bg-white border-zinc-200 text-zinc-900'
        "
      >
        <!-- Modal Header -->
        <div
          class="flex items-center justify-between px-5 py-4 border-b"
          :class="isDark ? 'border-zinc-800' : 'border-zinc-100'"
        >
          <div class="flex items-center gap-3 min-w-0">
            <div
              class="w-10 h-10 rounded-xl border flex items-center justify-center shrink-0"
              :class="isDark ? 'bg-zinc-800 border-zinc-700' : 'bg-zinc-50 border-zinc-200'"
            >
              <img
                v-if="activeApp.icon_data_url"
                :src="activeApp.icon_data_url"
                class="w-6 h-6 object-contain"
              />
              <Package v-else class="w-5 h-5 text-zinc-400" />
            </div>
            <div class="min-w-0">
              <h2 class="text-sm font-semibold truncate">{{ activeApp.name }}</h2>
              <p class="text-xs truncate" :class="isDark ? 'text-zinc-400' : 'text-zinc-500'">
                {{ activeApp.publisher || "未知发行商" }}
                <span v-if="activeApp.version"> · v{{ activeApp.version }}</span>
              </p>
            </div>
          </div>

          <button
            v-if="modalStage !== 'monitoring' && modalStage !== 'cleaning'"
            @click="closeModal"
            class="p-1.5 rounded-lg transition cursor-pointer"
            :class="isDark ? 'hover:bg-zinc-800 text-zinc-400' : 'hover:bg-zinc-100 text-zinc-500'"
          >
            <X class="w-4 h-4" />
          </button>
        </div>

        <!-- Stage: Confirm -->
        <div v-if="modalStage === 'confirm'" class="p-5 space-y-4">
          <!-- Missing / Broken Uninstaller Auto-Fallback Banner -->
          <div
            v-if="uninstallerMissingMsg"
            class="rounded-xl border p-3.5 bg-red-500/10 border-red-500/30 text-xs space-y-2.5"
          >
            <div class="flex items-start gap-2 text-red-600 dark:text-red-300 font-medium">
              <AlertTriangle class="w-4 h-4 shrink-0 mt-0.5" />
              <div>
                <div>官方卸载程序已丢失或损坏，无法正常启动</div>
                <div class="font-mono text-[11px] opacity-80 mt-0.5 break-all">
                  {{ uninstallerMissingMsg }}
                </div>
              </div>
            </div>
            <div class="flex items-center justify-between pt-1">
              <span class="opacity-75">建议直接切换为「强制卸载」，扫描并彻底清除所有文件与注册表项：</span>
              <button
                @click="openForceRemove(activeApp)"
                class="px-3 py-1.5 rounded-lg bg-amber-600 hover:bg-amber-500 text-white font-medium flex items-center gap-1 cursor-pointer whitespace-nowrap"
              >
                <Zap class="w-3.5 h-3.5" />
                <span>立即强制卸载</span>
              </button>
            </div>
          </div>

          <!-- Pre-uninstall Running Process Detection -->
          <div
            v-if="checkingLocks || lockingProcesses.length > 0"
            class="rounded-xl border p-3 text-xs"
            :class="
              isDark
                ? 'bg-amber-500/10 border-amber-500/30 text-amber-200'
                : 'bg-amber-50 border-amber-200 text-amber-900'
            "
          >
            <div v-if="checkingLocks" class="flex items-center gap-2">
              <Loader2 class="w-3.5 h-3.5 animate-spin text-amber-500" />
              <span>正在检测该软件是否有运行中的进程...</span>
            </div>
            <div v-else class="space-y-2">
              <div class="flex items-center justify-between gap-2">
                <div class="flex items-center gap-1.5 font-medium">
                  <AlertTriangle class="w-4 h-4 text-amber-500 shrink-0" />
                  <span>检测到该软件正在运行（{{ lockingProcesses.length }} 个进程），建议先关闭再卸载：</span>
                </div>
                <button
                  @click="handleKillAllLockingProcesses"
                  class="px-2.5 py-1 rounded-lg bg-amber-600 hover:bg-amber-500 text-white text-[11px] font-medium cursor-pointer whitespace-nowrap"
                >
                  一键关闭进程
                </button>
              </div>
              <div class="flex flex-wrap gap-1.5">
                <div
                  v-for="proc in lockingProcesses"
                  :key="proc.pid"
                  class="flex items-center gap-1.5 px-2 py-0.5 rounded-lg border text-[11px]"
                  :class="isDark ? 'bg-zinc-900/80 border-amber-500/30' : 'bg-white border-amber-300/80'"
                >
                  <span class="font-medium">{{ proc.app_name }}</span>
                  <span
                    v-if="proc.service_name"
                    class="px-1 rounded text-[10px] bg-blue-500/15 text-blue-500"
                  >
                    服务: {{ proc.service_name }}
                  </span>
                  <span class="font-mono opacity-60">PID {{ proc.pid }}</span>
                  <button
                    @click="handleKillLockingProcess(proc)"
                    class="text-red-500 hover:text-red-400 cursor-pointer"
                    title="停止服务/结束该进程"
                  >
                    <OctagonX class="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>
            </div>
          </div>

          <div
            class="rounded-xl border p-3.5 space-y-2 text-xs"
            :class="isDark ? 'bg-zinc-900/70 border-zinc-800' : 'bg-zinc-50 border-zinc-200/70'"
          >
            <div class="flex justify-between items-center">
              <span :class="isDark ? 'text-zinc-400' : 'text-zinc-500'">安装包类型</span>
              <div class="flex items-center gap-1.5">
                <span
                  class="text-[10.5px] px-1.5 py-0.2 rounded-md border font-medium"
                  :class="installerBadgeClass(activeApp.installer_type)"
                >
                  {{ installerLabel(activeApp.installer_type) }}
                </span>
                <span
                  v-if="activeApp.silent_args_hint"
                  class="font-mono text-[11px] px-1.5 py-0.2 rounded-md"
                  :class="isDark ? 'bg-zinc-800 text-zinc-300' : 'bg-zinc-200/70 text-zinc-700'"
                >
                  {{ activeApp.silent_args_hint }}
                </span>
              </div>
            </div>
            <div class="flex justify-between">
              <span :class="isDark ? 'text-zinc-400' : 'text-zinc-500'">占用空间</span>
              <span class="font-mono font-medium">{{ formatBytes(activeApp.size_bytes) }}</span>
            </div>
            <div v-if="activeApp.install_location" class="flex justify-between gap-4">
              <span class="shrink-0" :class="isDark ? 'text-zinc-400' : 'text-zinc-500'">
                安装路径
              </span>
              <span class="font-mono truncate">{{ activeApp.install_location }}</span>
            </div>
            <div
              class="space-y-1 pt-2 border-t"
              :class="isDark ? 'border-zinc-800' : 'border-zinc-200/70'"
            >
              <div :class="isDark ? 'text-zinc-400' : 'text-zinc-500'">卸载指令</div>
              <div
                class="font-mono text-[11px] p-2 rounded-lg border break-all"
                :class="
                  isDark
                    ? 'bg-zinc-950 border-zinc-800 text-blue-300'
                    : 'bg-white border-zinc-200 text-blue-600'
                "
              >
                {{ activeApp.uninstall_string || activeApp.quiet_uninstall_string }}
              </div>
            </div>
          </div>

          <!-- Optional Unattended Silent Uninstall Toggle -->
          <label
            v-if="activeApp.can_silent_uninstall"
            class="flex items-center justify-between gap-3 rounded-xl border px-3.5 py-2.5 text-xs cursor-pointer select-none"
            :class="
              isDark
                ? 'bg-blue-500/10 border-blue-500/25 text-blue-200'
                : 'bg-blue-50/70 border-blue-200/80 text-blue-900'
            "
          >
            <div>
              <div class="font-medium">尝试无人值守静默卸载（自动补全静默参数）</div>
              <div class="text-[11px] opacity-75 mt-0.5">
                已识别为 {{ installerLabel(activeApp.installer_type) }}，开启后将自动附加
                <code class="font-mono">{{ activeApp.silent_args_hint }}</code> 减少弹窗点击
              </div>
            </div>
            <input
              type="checkbox"
              v-model="preferQuietSingle"
              class="w-4 h-4 accent-blue-600 shrink-0 cursor-pointer"
            />
          </label>

          <p class="text-xs leading-relaxed" :class="isDark ? 'text-zinc-400' : 'text-zinc-500'">
            即将调用官方卸载程序并通过
            <strong :class="isDark ? 'text-zinc-200' : 'text-zinc-800'">Win32 Job Object</strong>
            全程监控卸载子进程树；待卸载程序完全退出后，自动为您清扫残余文件夹与注册表配置。
          </p>

          <div class="flex items-center justify-end gap-2.5 pt-1">
            <button
              @click="closeModal"
              class="px-4 py-2 rounded-xl border text-xs font-medium transition cursor-pointer"
              :class="
                isDark
                  ? 'border-zinc-700 hover:bg-zinc-800 text-zinc-300'
                  : 'border-zinc-200 hover:bg-zinc-100 text-zinc-700'
              "
            >
              取消
            </button>
            <button
              @click="openResidualScanDirect(activeApp)"
              class="px-4 py-2 rounded-xl border text-xs font-medium transition cursor-pointer"
              :class="
                isDark
                  ? 'border-blue-500/40 bg-blue-500/10 text-blue-300 hover:bg-blue-500/20'
                  : 'border-blue-200 bg-blue-50 text-blue-600 hover:bg-blue-100'
              "
            >
              仅扫描残留
            </button>
            <button
              @click="executeUninstallAndScan"
              class="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-[#FF3B30] hover:bg-[#E6352B] text-white text-xs font-medium shadow-sm transition cursor-pointer"
            >
              <Trash2 class="w-3.5 h-3.5" />
              <span>开始卸载</span>
            </button>
          </div>
        </div>

        <!-- Stage: Monitoring -->
        <div v-else-if="modalStage === 'monitoring'" class="p-9 text-center space-y-4">
          <Loader2 class="w-9 h-9 text-blue-500 animate-spin mx-auto" />
          <div class="space-y-1">
            <h3 class="text-sm font-semibold">正在等待软件卸载向导完成...</h3>
            <p class="text-xs max-w-md mx-auto" :class="isDark ? 'text-zinc-400' : 'text-zinc-500'">
              请在弹出的卸载窗口中完成操作，所有派生的卸载进程退出后将自动开始深度残留检测。
            </p>
          </div>
          <div class="pt-2">
            <button
              @click="handleSkipWait"
              class="px-4 py-1.5 rounded-xl border text-xs transition cursor-pointer"
              :class="
                isDark
                  ? 'border-zinc-700 bg-zinc-800 hover:bg-zinc-700'
                  : 'border-zinc-200 bg-zinc-100 hover:bg-zinc-200'
              "
            >
              卸载窗口已关闭？跳过等待立即扫描
            </button>
          </div>
        </div>

        <!-- Stage: Scanning -->
        <div
          v-else-if="modalStage === 'scanning'"
          class="p-8 space-y-4"
        >
          <div class="flex items-center justify-center gap-2.5">
            <Loader2 class="w-5 h-5 text-blue-500 animate-spin shrink-0" />
            <div class="text-sm font-semibold">正在深度扫描磁盘目录与注册表残留</div>
          </div>

          <div class="max-w-md mx-auto space-y-2">
            <div class="flex items-center justify-between text-xs">
              <span class="font-medium truncate pr-2" :class="isDark ? 'text-zinc-300' : 'text-zinc-700'">
                {{ scanProgress.stage }}
              </span>
              <div class="flex items-center gap-2 shrink-0 font-mono">
                <span
                  v-if="scanProgress.found_count > 0"
                  class="text-[11px] px-1.5 py-0.2 rounded-md"
                  :class="isDark ? 'bg-blue-500/15 text-blue-300' : 'bg-blue-50 text-blue-600'"
                >
                  已发现 {{ scanProgress.found_count }} 项
                </span>
                <span class="text-blue-500 font-semibold tabular-nums">
                  {{ scanProgress.percent }}%
                </span>
              </div>
            </div>

            <div
              class="w-full h-2 rounded-full overflow-hidden"
              :class="isDark ? 'bg-zinc-800' : 'bg-zinc-200'"
            >
              <div
                class="h-full bg-blue-500 rounded-full transition-all duration-150"
                :style="{ width: `${Math.max(4, scanProgress.percent)}%` }"
              />
            </div>

            <div
              class="text-[11px] font-mono truncate h-4 text-center"
              :class="isDark ? 'text-zinc-500' : 'text-zinc-400'"
              :title="scanProgress.current_target"
            >
              {{ scanProgress.current_target || "正在扫描系统路径..." }}
            </div>
          </div>
        </div>

        <!-- Stage: Cleaning -->
        <div
          v-else-if="modalStage === 'cleaning'"
          class="p-10 text-center space-y-3"
        >
          <Loader2 class="w-8 h-8 text-blue-500 animate-spin mx-auto" />
          <div class="text-sm font-medium">
            {{
              backupRegistry
                ? "正在备份注册表并清理所选残留..."
                : "正在清理所选残留文件与注册表项..."
            }}
          </div>
        </div>

        <!-- Stage: Residual Results -->
        <div v-else-if="modalStage === 'results'" class="flex flex-col min-h-0 flex-1">
          <div v-if="residuals.length === 0" class="p-10 text-center space-y-3">
            <CheckCircle2 class="w-11 h-11 text-emerald-500 mx-auto" />
            <div class="text-sm font-semibold">非常干净！没有检测到任何残留文件或注册表项</div>
            <p class="text-xs" :class="isDark ? 'text-zinc-400' : 'text-zinc-500'">
              {{ monitorInfo || "该应用未在系统中留下多余垃圾数据。" }}
            </p>
            <div class="pt-3">
              <button
                @click="closeModal"
                class="px-6 py-2 rounded-xl bg-blue-600 hover:bg-blue-500 text-white text-xs font-medium cursor-pointer"
              >
                完成
              </button>
            </div>
          </div>

          <template v-else>
            <!-- Prominent Force Removal Mode Banner -->
            <div
              v-if="isForceMode"
              class="px-5 py-2.5 border-b text-xs flex items-center gap-2 font-medium"
              :class="
                isDark
                  ? 'bg-red-500/15 border-red-500/30 text-red-300'
                  : 'bg-red-50 border-red-200 text-red-700'
              "
            >
              <Zap class="w-4 h-4 shrink-0" />
              <span>强制卸载模式：将跳过官方卸载程序，直接彻底清除下方勾选的软件目录与注册表项，请核对后再清理。</span>
            </div>

            <!-- Locking Processes Warning Panel (Win32 Restart Manager) -->
            <div
              v-if="checkingLocks || lockingProcesses.length > 0"
              class="px-5 py-2.5 border-b text-xs"
              :class="
                isDark
                  ? 'bg-amber-500/10 border-amber-500/25 text-amber-200'
                  : 'bg-amber-50 border-amber-200 text-amber-900'
              "
            >
              <div v-if="checkingLocks" class="flex items-center gap-2">
                <Loader2 class="w-3.5 h-3.5 animate-spin text-amber-500" />
                <span>正在检测是否有后台进程占用目标文件...</span>
              </div>
              <div v-else class="space-y-2">
                <div class="flex items-center justify-between gap-2">
                  <div class="flex items-center gap-1.5 font-medium">
                    <AlertTriangle class="w-4 h-4 text-amber-500 shrink-0" />
                    <span>检测到 {{ lockingProcesses.length }} 个正在占用文件的进程，建议先结束再清理：</span>
                  </div>
                  <button
                    @click="handleKillAllLockingProcesses"
                    class="px-2.5 py-1 rounded-lg bg-amber-600 hover:bg-amber-500 text-white text-[11px] font-medium cursor-pointer whitespace-nowrap"
                  >
                    一键结束全部
                  </button>
                </div>
                <div class="flex flex-wrap gap-1.5">
                  <div
                    v-for="proc in lockingProcesses"
                    :key="proc.pid"
                    class="flex items-center gap-1.5 px-2 py-1 rounded-lg border text-[11px]"
                    :class="
                      isDark
                        ? 'bg-zinc-900/80 border-amber-500/30'
                        : 'bg-white border-amber-300/80'
                    "
                  >
                    <span class="font-medium">{{ proc.app_name }}</span>
                    <span
                      v-if="proc.service_name"
                      class="px-1 rounded text-[10px] bg-blue-500/15 text-blue-500"
                    >
                      服务: {{ proc.service_name }}
                    </span>
                    <span class="font-mono opacity-60">PID {{ proc.pid }}</span>
                    <button
                      @click="handleKillLockingProcess(proc)"
                      class="ml-0.5 text-red-500 hover:text-red-400 cursor-pointer"
                      title="停止服务并结束该进程"
                    >
                      <OctagonX class="w-3.5 h-3.5" />
                    </button>
                  </div>
                </div>
              </div>
            </div>

            <div
              class="px-5 py-2.5 border-b flex items-center justify-between text-xs"
              :class="
                isDark
                  ? 'bg-zinc-900/60 border-zinc-800'
                  : 'bg-zinc-50 border-zinc-200/80'
              "
            >
              <div>
                共检出 <strong class="text-blue-500">{{ residuals.length }}</strong> 项关联残留（文件
                {{ residualStats.fileCount }}
                <template v-if="residualStats.serviceCount > 0">
                  · 服务 <strong class="text-purple-500">{{ residualStats.serviceCount }}</strong>
                </template>
                <template v-if="residualStats.taskCount > 0">
                  · 计划任务 <strong class="text-sky-500">{{ residualStats.taskCount }}</strong>
                </template>
                · 注册表 {{ residualStats.regCount }}）
              </div>
              <div class="flex items-center gap-2.5">
                <button
                  @click="selectResidualsByRule('high')"
                  class="text-blue-500 hover:underline cursor-pointer font-medium"
                >
                  仅选高置信度
                </button>
                <button
                  @click="selectResidualsByRule('all')"
                  class="opacity-70 hover:opacity-100 cursor-pointer"
                >
                  全选
                </button>
                <button
                  @click="selectResidualsByRule('none')"
                  class="opacity-70 hover:opacity-100 cursor-pointer"
                >
                  全不选
                </button>
              </div>
            </div>

            <div class="flex-1 overflow-y-auto p-2.5 space-y-1">
              <label
                v-for="item in residuals"
                :key="item.id"
                class="flex items-start gap-3 px-3 py-2.5 rounded-xl cursor-pointer transition"
                :class="isDark ? 'hover:bg-zinc-800/60' : 'hover:bg-zinc-100/80'"
              >
                <input
                  type="checkbox"
                  :checked="selectedResidualIds.has(item.id)"
                  @change="toggleResidualItem(item.id)"
                  class="mt-1 rounded accent-blue-600"
                />
                <div class="mt-0.5 shrink-0">
                  <Folder v-if="item.kind === 'Directory'" class="w-4 h-4 text-amber-500" />
                  <FileText v-else-if="item.kind === 'File'" class="w-4 h-4 text-blue-500" />
                  <Server v-else-if="item.kind === 'WindowsService'" class="w-4 h-4 text-purple-500" />
                  <Clock v-else-if="item.kind === 'ScheduledTask'" class="w-4 h-4 text-sky-500" />
                  <Database v-else class="w-4 h-4 text-emerald-500" />
                </div>
                <div class="min-w-0 flex-1 space-y-0.5">
                  <div class="flex items-center gap-2">
                    <span
                      class="text-[10px] px-1.5 py-0.2 rounded-md font-medium shrink-0"
                      :class="
                        item.confidence === 'High'
                          ? isDark
                            ? 'bg-emerald-500/15 text-emerald-300'
                            : 'bg-emerald-50 text-emerald-700 border border-emerald-200'
                          : isDark
                            ? 'bg-amber-500/15 text-amber-300'
                            : 'bg-amber-50 text-amber-700 border border-amber-200'
                      "
                    >
                      {{ item.confidence === "High" ? "高置信度" : "建议确认" }}
                    </span>
                    <span class="text-xs" :class="isDark ? 'text-zinc-400' : 'text-zinc-500'">
                      {{ item.reason }}
                    </span>
                    <span
                      v-if="item.size_bytes > 0"
                      class="text-xs font-mono font-medium ml-auto"
                    >
                      {{ formatBytes(item.size_bytes) }}
                    </span>
                  </div>
                  <div class="font-mono text-xs break-all opacity-90">
                    {{ item.path }}
                    <span v-if="item.kind === 'RegistryValue' && item.value_name" class="text-amber-500">
                      → [值: {{ item.value_name }}]
                    </span>
                    <span v-else-if="item.kind === 'WindowsService' && item.value_name" class="text-purple-500">
                      [服务名: {{ item.value_name }}]
                    </span>
                  </div>
                </div>
                <button
                  @click.prevent.stop="
                    item.kind === 'Directory' || item.kind === 'File'
                      ? handleOpenFolder(item.path)
                      : item.kind === 'ScheduledTask'
                        ? item.value_name && handleOpenFolder(item.value_name)
                        : handleJumpRegistry(item.path)
                  "
                  class="p-1 opacity-50 hover:opacity-100 shrink-0 cursor-pointer"
                  title="打开所在位置查看"
                >
                  <ExternalLink class="w-3.5 h-3.5" />
                </button>
              </label>
            </div>

            <div
              class="px-5 py-3.5 border-t flex items-center justify-between gap-4"
              :class="isDark ? 'border-zinc-800 bg-zinc-900/50' : 'border-zinc-100 bg-zinc-50/80'"
            >
              <div class="flex flex-col gap-1.5">
                <label class="flex items-center gap-2 text-xs cursor-pointer select-none">
                  <input
                    type="checkbox"
                    :checked="useRecycleBin"
                    @change="toggleRecycleBin"
                    class="rounded accent-blue-600"
                  />
                  <span :class="isDark ? 'text-zinc-200' : 'text-zinc-700'">
                    删除文件时移入回收站（便于误删恢复）
                  </span>
                </label>
                <label class="flex items-center gap-2 text-xs cursor-pointer select-none">
                  <input
                    type="checkbox"
                    :checked="backupRegistry"
                    @change="toggleBackupRegistry"
                    class="rounded accent-blue-600"
                  />
                  <span :class="isDark ? 'text-zinc-300' : 'text-zinc-600'">
                    清理注册表前导出 .reg 备份
                  </span>
                </label>
              </div>
              <div class="flex items-center gap-2 shrink-0">
                <button
                  @click="closeModal"
                  class="px-4 py-2 rounded-xl border text-xs font-medium cursor-pointer"
                  :class="
                    isDark
                      ? 'border-zinc-700 hover:bg-zinc-800'
                      : 'border-zinc-200 bg-white hover:bg-zinc-100'
                  "
                >
                  暂不清理
                </button>
                <button
                  @click="executeCleanResiduals"
                  :disabled="residualStats.selectedCount === 0"
                  class="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-[#FF3B30] hover:bg-[#E6352B] disabled:opacity-40 text-white text-xs font-medium cursor-pointer transition whitespace-nowrap"
                >
                  <Trash2 class="w-3.5 h-3.5" />
                  <span>
                    清理选中的 {{ residualStats.selectedCount }} 项
                    <template v-if="residualStats.selectedBytes > 0">
                      ({{ formatBytes(residualStats.selectedBytes) }})
                    </template>
                  </span>
                </button>
              </div>
            </div>
          </template>
        </div>

        <!-- Stage: Report -->
        <div v-else-if="modalStage === 'report' && cleanReport" class="p-6 space-y-4">
          <div class="flex items-center gap-3">
            <CheckCircle2 class="w-10 h-10 text-emerald-500 shrink-0" />
            <div>
              <h3 class="text-sm font-semibold">
                清理完成！已移除 {{ cleanReport.deleted_count }} 项残留数据
              </h3>
              <p class="text-xs" :class="isDark ? 'text-zinc-400' : 'text-zinc-500'">
                共释放磁盘空间 {{ formatBytes(cleanReport.freed_bytes) }}
              </p>
            </div>
          </div>

          <div
            v-if="cleanReport.backup_dir"
            class="rounded-xl border p-3 flex items-center justify-between gap-3 text-xs"
            :class="isDark ? 'bg-zinc-900 border-zinc-800' : 'bg-zinc-50 border-zinc-200'"
          >
            <div class="min-w-0">
              <div :class="isDark ? 'text-zinc-400' : 'text-zinc-500'">注册表自动备份目录 (.reg)</div>
              <div class="font-mono truncate mt-0.5">{{ cleanReport.backup_dir }}</div>
            </div>
            <button
              @click="handleOpenFolder(cleanReport.backup_dir)"
              class="px-3 py-1.5 rounded-lg bg-blue-600 hover:bg-blue-500 text-white shrink-0 cursor-pointer whitespace-nowrap"
            >
              查看备份
            </button>
          </div>

          <div
            v-if="cleanReport.scheduled_reboot_paths && cleanReport.scheduled_reboot_paths.length > 0"
            class="rounded-xl bg-blue-500/10 border border-blue-500/30 p-3 space-y-1 text-xs text-blue-600 dark:text-blue-300 max-h-36 overflow-y-auto"
          >
            <div class="flex items-center gap-1.5 font-medium">
              <Zap class="w-3.5 h-3.5" />
              <span>以下 {{ cleanReport.scheduled_reboot_paths.length }} 项被系统锁定，已登记在下次重启 Windows 时自动删除：</span>
            </div>
            <div
              v-for="(p, idx) in cleanReport.scheduled_reboot_paths"
              :key="idx"
              class="font-mono text-[11px]"
            >
              • {{ p }}
            </div>
          </div>

          <div
            v-if="cleanReport.errors.length > 0"
            class="rounded-xl bg-amber-500/10 border border-amber-500/30 p-3 space-y-1 text-xs text-amber-600 dark:text-amber-300 max-h-36 overflow-y-auto"
          >
            <div class="flex items-center gap-1.5 font-medium">
              <AlertTriangle class="w-3.5 h-3.5" />
              <span>部分项目未能删除（可能被后台进程占用）：</span>
            </div>
            <div v-for="(err, idx) in cleanReport.errors" :key="idx" class="font-mono text-[11px]">
              • {{ err }}
            </div>
          </div>

          <div class="flex justify-end pt-1">
            <button
              @click="closeModal"
              class="px-6 py-2 rounded-xl bg-blue-600 hover:bg-blue-500 text-white text-xs font-medium cursor-pointer"
            >
              完成
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- ==================== UWP Uninstall Confirm Modal ==================== -->
    <div
      v-if="uwpConfirmApp"
      class="fixed inset-0 z-50 bg-black/45 backdrop-blur-xs flex items-center justify-center p-6"
    >
      <div
        class="w-full max-w-md rounded-2xl border shadow-2xl overflow-hidden"
        :class="
          isDark
            ? 'bg-[#1E1E22] border-zinc-700/80 text-zinc-100'
            : 'bg-white border-zinc-200 text-zinc-900'
        "
      >
        <div
          class="flex items-center justify-between px-5 py-3.5 border-b"
          :class="isDark ? 'border-zinc-800' : 'border-zinc-100'"
        >
          <span class="text-sm font-semibold">卸载 Windows 商店应用</span>
          <button
            v-if="!uwpUninstalling"
            @click="uwpConfirmApp = null"
            class="p-1 rounded-lg cursor-pointer"
          >
            <X class="w-4 h-4" />
          </button>
        </div>
        <div class="p-5 space-y-4">
          <div class="flex items-center gap-3">
            <div
              class="w-11 h-11 rounded-xl border flex items-center justify-center shrink-0"
              :class="isDark ? 'bg-zinc-800 border-zinc-700' : 'bg-zinc-50 border-zinc-200'"
            >
              <img
                v-if="uwpConfirmApp.icon_data_url"
                :src="uwpConfirmApp.icon_data_url"
                class="w-7 h-7 object-contain"
              />
              <ShoppingBag v-else class="w-5 h-5 text-blue-500" />
            </div>
            <div class="min-w-0">
              <div class="font-semibold text-sm truncate">{{ uwpConfirmApp.name }}</div>
              <div class="text-xs font-mono opacity-60 truncate">
                {{ uwpConfirmApp.package_full_name }}
              </div>
            </div>
          </div>
          <p class="text-xs leading-relaxed" :class="isDark ? 'text-zinc-400' : 'text-zinc-500'">
            将调用 Windows 原生 <code class="font-mono">Remove-AppxPackage</code> 完整移除该 UWP 应用包及其本地应用数据。
          </p>
          <div class="flex justify-end gap-2">
            <button
              @click="uwpConfirmApp = null"
              :disabled="uwpUninstalling"
              class="px-4 py-1.5 rounded-xl border text-xs font-medium cursor-pointer disabled:opacity-40"
              :class="isDark ? 'border-zinc-700 hover:bg-zinc-800' : 'border-zinc-200 hover:bg-zinc-100'"
            >
              取消
            </button>
            <button
              @click="executeUninstallUwp"
              :disabled="uwpUninstalling"
              class="flex items-center gap-1.5 px-4 py-1.5 rounded-xl bg-[#FF3B30] hover:bg-[#E6352B] text-white text-xs font-medium cursor-pointer disabled:opacity-60"
            >
              <Loader2 v-if="uwpUninstalling" class="w-3.5 h-3.5 animate-spin" />
              <Trash2 v-else class="w-3.5 h-3.5" />
              <span>{{ uwpUninstalling ? "正在卸载..." : "确认卸载" }}</span>
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- ==================== Software Update Sheet Modal ==================== -->
    <div
      v-if="updateModalOpen"
      class="fixed inset-0 z-50 bg-black/45 backdrop-blur-xs flex items-center justify-center p-6"
    >
      <div
        class="w-full max-w-md rounded-2xl border shadow-2xl overflow-hidden"
        :class="
          isDark
            ? 'bg-[#1E1E22] border-zinc-700/80 text-zinc-100'
            : 'bg-white border-zinc-200 text-zinc-900'
        "
      >
        <div
          class="flex items-center justify-between px-5 py-3.5 border-b"
          :class="isDark ? 'border-zinc-800' : 'border-zinc-100'"
        >
          <div class="flex items-center gap-2.5">
            <img :src="logoUrl" alt="Plumewipe" class="w-6 h-6 rounded-md" />
            <span class="text-sm font-semibold">软件更新</span>
          </div>
          <button
            v-if="!downloadingUpdate"
            @click="updateModalOpen = false"
            class="p-1 rounded-lg transition cursor-pointer"
            :class="isDark ? 'hover:bg-zinc-800 text-zinc-400' : 'hover:bg-zinc-100 text-zinc-500'"
          >
            <X class="w-4 h-4" />
          </button>
        </div>

        <div class="p-5 space-y-4">
          <div v-if="checkingUpdate" class="py-8 text-center space-y-3">
            <Loader2 class="w-7 h-7 text-blue-500 animate-spin mx-auto" />
            <div class="text-xs opacity-70">正在连接 GitHub Releases 检查最新版本...</div>
          </div>

          <div v-else-if="updateError" class="space-y-3">
            <div
              class="rounded-xl p-3.5 border bg-amber-500/10 border-amber-500/30 text-amber-600 dark:text-amber-300 text-xs flex items-start gap-2.5"
            >
              <AlertTriangle class="w-4 h-4 shrink-0 mt-0.5" />
              <span>{{ updateError }}</span>
            </div>
            <div class="flex justify-end gap-2">
              <button
                @click="handleOpenExternalUrl('https://github.com/sunshineBoy-code/plumewipe/releases')"
                class="px-3.5 py-1.5 rounded-xl border text-xs font-medium cursor-pointer"
                :class="isDark ? 'border-zinc-700 hover:bg-zinc-800' : 'border-zinc-200 hover:bg-zinc-100'"
              >
                打开 GitHub Releases
              </button>
              <button
                @click="checkForUpdates(false)"
                class="px-4 py-1.5 rounded-xl bg-blue-600 hover:bg-blue-500 text-white text-xs font-medium cursor-pointer"
              >
                重试
              </button>
            </div>
          </div>

          <div v-else-if="updateInfo && !updateInfo.has_update" class="py-4 text-center space-y-3">
            <CheckCircle2 class="w-10 h-10 text-emerald-500 mx-auto" />
            <div>
              <div class="text-sm font-semibold">当前已是最新版本</div>
              <div class="text-xs mt-1 font-mono" :class="isDark ? 'text-zinc-400' : 'text-zinc-500'">
                净卸 · Plumewipe v{{ updateInfo.current_version }}
              </div>
            </div>
            <div class="flex justify-center gap-2 pt-2">
              <button
                @click="handleOpenExternalUrl(updateInfo.release_url)"
                class="px-3.5 py-1.5 rounded-xl border text-xs font-medium cursor-pointer"
                :class="isDark ? 'border-zinc-700 hover:bg-zinc-800' : 'border-zinc-200 hover:bg-zinc-100'"
              >
                查看发布页
              </button>
              <button
                @click="updateModalOpen = false"
                class="px-5 py-1.5 rounded-xl bg-blue-600 hover:bg-blue-500 text-white text-xs font-medium cursor-pointer"
              >
                好的
              </button>
            </div>
          </div>

          <div v-else-if="updateInfo && updateInfo.has_update" class="space-y-4">
            <div class="flex items-center justify-between">
              <div>
                <div class="text-sm font-semibold">发现新版本 {{ updateInfo.release_name }}</div>
                <div class="text-xs mt-0.5 font-mono" :class="isDark ? 'text-zinc-400' : 'text-zinc-500'">
                  v{{ updateInfo.current_version }} → v{{ updateInfo.latest_version }}
                  <span v-if="updateInfo.published_at"> · {{ updateInfo.published_at }}</span>
                </div>
              </div>
              <span
                class="px-2 py-0.5 rounded-md text-[11px] font-medium bg-blue-500/15 text-blue-500"
              >
                可用更新
              </span>
            </div>

            <div
              v-if="parsedReleaseNotes.length > 0"
              class="rounded-xl border p-3.5 space-y-3 text-xs max-h-52 overflow-y-auto"
              :class="isDark ? 'bg-zinc-900/70 border-zinc-800 text-zinc-300' : 'bg-zinc-50 border-zinc-200 text-zinc-700'"
            >
              <div v-for="(sec, sIdx) in parsedReleaseNotes" :key="sIdx" class="space-y-1.5">
                <div
                  class="text-[11.5px] font-semibold flex items-center gap-1.5"
                  :class="isDark ? 'text-zinc-200' : 'text-zinc-800'"
                >
                  <span class="w-1 h-3 rounded-full bg-blue-500 inline-block" />
                  <span>{{ sec.heading }}</span>
                </div>
                <ul class="space-y-1.5 pl-2.5">
                  <li
                    v-for="(it, iIdx) in sec.items"
                    :key="iIdx"
                    class="flex items-start gap-2 leading-relaxed"
                  >
                    <span class="w-1.5 h-1.5 rounded-full bg-blue-500/70 mt-1.5 shrink-0" />
                    <div class="min-w-0">
                      <strong
                        v-if="it.title"
                        :class="isDark ? 'text-zinc-100' : 'text-zinc-900'"
                      >
                        {{ it.title }}：
                      </strong>
                      <span>{{ it.text }}</span>
                    </div>
                  </li>
                </ul>
              </div>
            </div>

            <!-- Live Update Download Progress Bar -->
            <div v-if="downloadingUpdate && downloadProgress" class="space-y-1.5">
              <div class="flex items-center justify-between text-[11.5px] font-mono">
                <span class="text-blue-500 font-medium">
                  正在下载安装包 {{ downloadProgress.total_bytes > 0 ? `${downloadProgress.percent}%` : "..." }}
                </span>
                <span :class="isDark ? 'text-zinc-400' : 'text-zinc-500'">
                  {{ formatBytes(downloadProgress.downloaded_bytes) }}
                  <template v-if="downloadProgress.total_bytes > 0">
                    / {{ formatBytes(downloadProgress.total_bytes) }}
                  </template>
                </span>
              </div>
              <div
                class="w-full h-2 rounded-full overflow-hidden"
                :class="isDark ? 'bg-zinc-800' : 'bg-zinc-200'"
              >
                <div
                  class="h-full bg-blue-500 rounded-full transition-all duration-150"
                  :style="{
                    width:
                      downloadProgress.total_bytes > 0
                        ? `${Math.max(4, downloadProgress.percent)}%`
                        : '35%',
                  }"
                />
              </div>
            </div>

            <div class="flex items-center justify-end gap-2">
              <button
                v-if="downloadingUpdate"
                @click="handleCancelDownload"
                class="px-3.5 py-2 rounded-xl border text-xs font-medium cursor-pointer"
                :class="isDark ? 'border-zinc-700 hover:bg-zinc-800' : 'border-zinc-200 hover:bg-zinc-100'"
              >
                取消下载
              </button>
              <button
                v-else
                @click="handleOpenExternalUrl(updateInfo.release_url)"
                class="px-3.5 py-2 rounded-xl border text-xs font-medium cursor-pointer"
                :class="isDark ? 'border-zinc-700 hover:bg-zinc-800' : 'border-zinc-200 hover:bg-zinc-100'"
              >
                浏览器下载
              </button>
              <button
                v-if="updateInfo.download_url"
                @click="handleDownloadUpdate"
                :disabled="downloadingUpdate"
                class="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-blue-600 hover:bg-blue-500 text-white text-xs font-medium cursor-pointer disabled:opacity-60"
              >
                <Loader2 v-if="downloadingUpdate" class="w-3.5 h-3.5 animate-spin" />
                <Download v-else class="w-3.5 h-3.5" />
                <span>{{ downloadingUpdate ? "下载中..." : "立即下载并安装" }}</span>
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- ==================== Bulk Silent Queue Confirm Modal ==================== -->
    <div
      v-if="bulkConfirmOpen"
      class="fixed inset-0 z-50 bg-black/45 backdrop-blur-xs flex items-center justify-center p-6"
    >
      <div
        class="w-full max-w-2xl rounded-2xl border shadow-2xl overflow-hidden flex flex-col max-h-[82vh]"
        :class="
          isDark
            ? 'bg-[#1E1E22] border-zinc-700/80 text-zinc-100'
            : 'bg-white border-zinc-200 text-zinc-900'
        "
      >
        <div
          class="flex items-center justify-between px-5 py-3.5 border-b"
          :class="isDark ? 'border-zinc-800' : 'border-zinc-100'"
        >
          <div class="text-sm font-semibold">
            批量静默卸载队列 ({{ bulkSelectedApps.length }} 款应用)
          </div>
          <button
            @click="bulkConfirmOpen = false"
            class="p-1 rounded-lg cursor-pointer"
            :class="isDark ? 'hover:bg-zinc-800 text-zinc-400' : 'hover:bg-zinc-100 text-zinc-500'"
          >
            <X class="w-4 h-4" />
          </button>
        </div>

        <div class="p-4 space-y-3 overflow-y-auto flex-1">
          <label
            class="flex items-center justify-between gap-3 rounded-xl border px-3.5 py-2.5 text-xs cursor-pointer select-none"
            :class="
              isDark
                ? 'bg-blue-500/10 border-blue-500/25 text-blue-200'
                : 'bg-blue-50/75 border-blue-200/80 text-blue-900'
            "
          >
            <div>
              <div class="font-medium">启用无人值守静默卸载（自动识别安装包类型并补全参数）</div>
              <div class="text-[11px] opacity-75 mt-0.5">
                支持自动为 NSIS、Inno Setup、MSI、Squirrel 补全静默卸载开关，减少人工逐个点击
              </div>
            </div>
            <input
              type="checkbox"
              v-model="bulkPreferQuiet"
              class="w-4 h-4 accent-blue-600 shrink-0 cursor-pointer"
            />
          </label>

          <div class="space-y-1.5">
            <div
              v-for="app in bulkSelectedApps"
              :key="app.id"
              class="flex items-center justify-between gap-3 px-3 py-2.5 rounded-xl border text-xs"
              :class="isDark ? 'bg-zinc-900/60 border-zinc-800' : 'bg-zinc-50/80 border-zinc-200/80'"
            >
              <div class="flex items-center gap-2.5 min-w-0 flex-1">
                <div
                  class="w-8 h-8 rounded-lg border flex items-center justify-center shrink-0"
                  :class="isDark ? 'bg-zinc-800 border-zinc-700' : 'bg-white border-zinc-200'"
                >
                  <img v-if="app.icon_data_url" :src="app.icon_data_url" class="w-5 h-5 object-contain" />
                  <Package v-else class="w-4 h-4 opacity-50" />
                </div>
                <div class="min-w-0 flex-1">
                  <div class="font-medium truncate">{{ app.name }}</div>
                  <div class="flex items-center gap-1.5 mt-0.5">
                    <span
                      class="text-[10px] px-1.5 py-0.2 rounded-md border font-medium"
                      :class="installerBadgeClass(app.installer_type)"
                    >
                      {{ installerLabel(app.installer_type) }}
                    </span>
                    <span
                      v-if="app.silent_args_hint"
                      class="font-mono text-[10px] px-1.5 py-0.2 rounded-md"
                      :class="isDark ? 'bg-zinc-800 text-zinc-300' : 'bg-zinc-200/70 text-zinc-700'"
                    >
                      {{ app.silent_args_hint }}
                    </span>
                    <span v-else class="text-[10.5px] opacity-55">无内置静默参数</span>
                  </div>
                </div>
              </div>

              <div class="shrink-0 text-[11px] font-medium flex items-center gap-1.5">
                <template v-if="bulkPreferQuiet && app.can_silent_uninstall">
                  <span class="w-1.5 h-1.5 rounded-full bg-emerald-500" />
                  <span class="text-emerald-600 dark:text-emerald-400">可全自动静默</span>
                </template>
                <template v-else>
                  <span class="w-1.5 h-1.5 rounded-full bg-amber-500" />
                  <span class="text-amber-600 dark:text-amber-400">将弹出交互窗口</span>
                </template>
              </div>
            </div>
          </div>

          <div
            class="text-[11.5px] px-3 py-2 rounded-xl border"
            :class="isDark ? 'bg-zinc-900/50 border-zinc-800 text-zinc-400' : 'bg-zinc-50 border-zinc-200/70 text-zinc-500'"
          >
            队列全部卸载完成后，将自动汇总扫描 {{ bulkSelectedApps.length }} 款应用的文件、后台服务、计划任务与注册表残留。
          </div>
        </div>

        <div
          class="px-5 py-3.5 border-t flex items-center justify-end gap-2"
          :class="isDark ? 'border-zinc-800 bg-zinc-900/50' : 'border-zinc-100 bg-zinc-50/80'"
        >
          <button
            @click="bulkConfirmOpen = false"
            class="px-4 py-2 rounded-xl border text-xs font-medium cursor-pointer"
            :class="isDark ? 'border-zinc-700 hover:bg-zinc-800' : 'border-zinc-200 bg-white hover:bg-zinc-100'"
          >
            取消
          </button>
          <button
            @click="executeBulkUninstall"
            class="flex items-center gap-1.5 px-4 py-2 rounded-xl bg-[#FF3B30] hover:bg-[#E6352B] text-white text-xs font-medium cursor-pointer shadow-sm"
          >
            <Trash2 class="w-3.5 h-3.5" />
            <span>开始批量卸载 ({{ bulkSelectedApps.length }})</span>
          </button>
        </div>
      </div>
    </div>

    <!-- ==================== Global Drag-and-Drop Overlay for Portable Apps ==================== -->
    <div
      v-if="isDraggingFile"
      class="fixed inset-0 z-50 pointer-events-none bg-blue-500/15 backdrop-blur-[2px] border-4 border-dashed border-blue-500 flex items-center justify-center"
    >
      <div
        class="px-6 py-4 rounded-2xl shadow-2xl border flex items-center gap-3"
        :class="isDark ? 'bg-zinc-900/95 border-blue-500/40 text-zinc-100' : 'bg-white/95 border-blue-300 text-zinc-900'"
      >
        <Upload class="w-6 h-6 text-blue-500" />
        <div>
          <div class="text-sm font-semibold">松开以识别绿色便携软件</div>
          <div class="text-xs opacity-70">支持拖入软件安装目录、主程序 (.exe) 或快捷方式 (.lnk)</div>
        </div>
      </div>
    </div>

    <!-- ==================== Bulk Uninstall Progress Modal ==================== -->
    <div
      v-if="bulkProgress.active"
      class="fixed inset-0 z-50 bg-black/50 backdrop-blur-xs flex items-center justify-center p-6"
    >
      <div
        class="w-full max-w-md rounded-2xl border shadow-2xl p-6 text-center space-y-4"
        :class="
          isDark
            ? 'bg-[#1E1E22] border-zinc-700 text-zinc-100'
            : 'bg-white border-zinc-200 text-zinc-900'
        "
      >
        <Loader2 class="w-9 h-9 text-blue-500 animate-spin mx-auto" />
        <div class="space-y-1">
          <div class="text-sm font-semibold">
            正在批量卸载 ({{ bulkProgress.currentIndex }} / {{ bulkProgress.total }})
          </div>
          <div class="text-xs opacity-75 truncate">{{ bulkProgress.currentName }}</div>
        </div>
        <div class="flex items-center justify-center gap-2">
          <button
            @click="handleSkipWait"
            class="px-3.5 py-1.5 rounded-xl border text-xs cursor-pointer"
            :class="isDark ? 'border-zinc-700 hover:bg-zinc-800' : 'border-zinc-200 hover:bg-zinc-100'"
          >
            跳过当前等待
          </button>
          <button
            @click="handleAbortBulk"
            class="px-3.5 py-1.5 rounded-xl bg-red-500/15 hover:bg-red-500/25 text-red-500 border border-red-500/30 text-xs font-medium cursor-pointer"
          >
            终止后续卸载
          </button>
        </div>
      </div>
    </div>

    <!-- ==================== Settings & Clean History Modal ==================== -->
    <div
      v-if="settingsModalOpen"
      class="fixed inset-0 z-50 bg-black/45 backdrop-blur-xs flex items-center justify-center p-6"
    >
      <div
        class="w-full max-w-xl rounded-2xl border shadow-2xl overflow-hidden flex flex-col max-h-[82vh]"
        :class="
          isDark
            ? 'bg-[#1E1E22] border-zinc-700/80 text-zinc-100'
            : 'bg-white border-zinc-200 text-zinc-900'
        "
      >
        <div
          class="flex items-center justify-between px-5 py-3.5 border-b"
          :class="isDark ? 'border-zinc-800' : 'border-zinc-100'"
        >
          <div class="flex items-center gap-1 p-0.5 rounded-xl border" :class="isDark ? 'bg-zinc-900 border-zinc-800' : 'bg-zinc-100 border-zinc-200/70'">
            <button
              @click="settingsTab = 'general'"
              class="px-3 py-1 rounded-lg text-xs font-medium flex items-center gap-1.5 transition cursor-pointer"
              :class="
                settingsTab === 'general'
                  ? isDark ? 'bg-zinc-800 text-white' : 'bg-white text-zinc-900 shadow-xs'
                  : 'opacity-60 hover:opacity-100'
              "
            >
              <Settings class="w-3.5 h-3.5" />
              <span>常规设置</span>
            </button>
            <button
              @click="settingsTab = 'history'"
              class="px-3 py-1 rounded-lg text-xs font-medium flex items-center gap-1.5 transition cursor-pointer"
              :class="
                settingsTab === 'history'
                  ? isDark ? 'bg-zinc-800 text-white' : 'bg-white text-zinc-900 shadow-xs'
                  : 'opacity-60 hover:opacity-100'
              "
            >
              <History class="w-3.5 h-3.5" />
              <span>清理历史与备份 ({{ cleanHistory.length }})</span>
            </button>
          </div>
          <button
            @click="settingsModalOpen = false"
            class="p-1 rounded-lg cursor-pointer"
            :class="isDark ? 'hover:bg-zinc-800 text-zinc-400' : 'hover:bg-zinc-100 text-zinc-500'"
          >
            <X class="w-4 h-4" />
          </button>
        </div>

        <!-- Tab: General Settings -->
        <div v-if="settingsTab === 'general'" class="p-5 space-y-4 overflow-y-auto text-xs">
          <div class="flex items-center justify-between gap-4">
            <div>
              <div class="font-medium text-[13px]">外观主题</div>
              <div class="opacity-60 mt-0.5">支持浅色云母、深空灰或跟随 Windows 系统自动切换</div>
            </div>
            <div class="flex items-center p-0.5 rounded-xl border shrink-0" :class="isDark ? 'bg-zinc-900 border-zinc-800' : 'bg-zinc-100 border-zinc-200'">
              <button
                v-for="m in [
                  { key: 'system', label: '跟随系统', icon: Monitor },
                  { key: 'light', label: '浅色', icon: Sun },
                  { key: 'dark', label: '深空灰', icon: Moon },
                ] as const"
                :key="m.key"
                @click="setThemeMode(m.key)"
                class="px-2.5 py-1 rounded-lg flex items-center gap-1 transition cursor-pointer"
                :class="
                  themeMode === m.key
                    ? isDark ? 'bg-zinc-800 text-white' : 'bg-white text-zinc-900 shadow-xs'
                    : 'opacity-60 hover:opacity-100'
                "
              >
                <component :is="m.icon" class="w-3 h-3" />
                <span>{{ m.label }}</span>
              </button>
            </div>
          </div>

          <div class="border-t pt-4 flex items-center justify-between gap-4" :class="isDark ? 'border-zinc-800' : 'border-zinc-100'">
            <div>
              <div class="font-medium text-[13px]">清理残留文件时默认移入回收站</div>
              <div class="opacity-60 mt-0.5">开启后误删残留文件可从 Windows 回收站找回；关闭则直接彻底删除</div>
            </div>
            <input
              type="checkbox"
              :checked="useRecycleBin"
              @change="toggleRecycleBin"
              class="w-4 h-4 accent-blue-600 cursor-pointer"
            />
          </div>

          <div class="border-t pt-4 flex items-center justify-between gap-4" :class="isDark ? 'border-zinc-800' : 'border-zinc-100'">
            <div>
              <div class="font-medium text-[13px]">清理注册表前默认导出 .reg 备份</div>
              <div class="opacity-60 mt-0.5">默认关闭；开启后删除注册表残留前会自动导出 .reg 文件到备份目录</div>
            </div>
            <input
              type="checkbox"
              :checked="backupRegistry"
              @change="toggleBackupRegistry"
              class="w-4 h-4 accent-blue-600 cursor-pointer"
            />
          </div>

          <div class="border-t pt-4 flex items-center justify-between gap-4" :class="isDark ? 'border-zinc-800' : 'border-zinc-100'">
            <div>
              <div class="font-medium text-[13px]">启动时自动检查新版本</div>
              <div class="opacity-60 mt-0.5">在后台静默检查 GitHub Releases 并在左下角提醒</div>
            </div>
            <input
              type="checkbox"
              :checked="autoCheckUpdate"
              @change="toggleAutoCheckUpdate"
              class="w-4 h-4 accent-blue-600 cursor-pointer"
            />
          </div>

          <div class="border-t pt-4 flex items-center justify-between gap-3" :class="isDark ? 'border-zinc-800' : 'border-zinc-100'">
            <div>
              <div class="font-medium text-[13px]">缓存与备份维护</div>
              <div class="opacity-60 mt-0.5">管理本地磁盘体积缓存与自动导出的 .reg 注册表备份目录</div>
            </div>
            <div class="flex items-center gap-2 shrink-0">
              <button
                @click="handleClearSizeCache"
                class="px-3 py-1.5 rounded-xl border font-medium cursor-pointer"
                :class="isDark ? 'border-zinc-700 hover:bg-zinc-800' : 'border-zinc-200 hover:bg-zinc-100'"
              >
                清空体积缓存
              </button>
              <button
                @click="handleOpenBackupsRoot"
                class="px-3 py-1.5 rounded-xl bg-blue-600 hover:bg-blue-500 text-white font-medium cursor-pointer"
              >
                打开备份目录
              </button>
            </div>
          </div>
        </div>

        <!-- Tab: Clean History & Backups -->
        <div v-else class="flex-1 flex flex-col min-h-0">
          <div v-if="cleanHistory.length === 0" class="py-12 text-center text-xs opacity-50 space-y-2">
            <History class="w-8 h-8 mx-auto" />
            <div>暂无清理记录，完成卸载残留清理后将自动记录在此</div>
          </div>
          <div v-else class="flex-1 overflow-y-auto p-4 space-y-2">
            <div
              v-for="rec in cleanHistory"
              :key="rec.id"
              class="p-3 rounded-xl border flex items-center justify-between gap-3 text-xs"
              :class="isDark ? 'bg-zinc-900/60 border-zinc-800' : 'bg-zinc-50 border-zinc-200/80'"
            >
              <div class="min-w-0">
                <div class="font-medium truncate">{{ rec.app_name }}</div>
                <div class="text-[11px] opacity-65 mt-0.5">
                  {{ rec.timestamp }} · 清理 {{ rec.deleted_count }} 项 · 释放 {{ formatBytes(rec.freed_bytes) }}
                  <span v-if="rec.used_recycle_bin"> · 已移入回收站</span>
                </div>
              </div>
              <button
                v-if="rec.backup_dir"
                @click="handleOpenFolder(rec.backup_dir)"
                class="px-2.5 py-1 rounded-lg border text-[11px] shrink-0 cursor-pointer"
                :class="isDark ? 'border-zinc-700 hover:bg-zinc-800' : 'border-zinc-200 bg-white hover:bg-zinc-100'"
              >
                查看 .reg 备份
              </button>
            </div>
          </div>
          <div
            class="px-5 py-3 border-t flex items-center justify-between text-xs"
            :class="isDark ? 'border-zinc-800' : 'border-zinc-100'"
          >
            <button
              @click="handleOpenBackupsRoot"
              class="text-blue-500 hover:underline cursor-pointer"
            >
              打开全部注册表备份目录
            </button>
            <button
              v-if="cleanHistory.length > 0"
              @click="handleClearHistory"
              class="text-red-500 hover:underline cursor-pointer"
            >
              清空记录
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- Floating Apple-style Pill Toast -->
    <div
      v-if="toastMsg"
      class="fixed bottom-6 left-1/2 -translate-x-1/2 z-50 px-4 py-2 rounded-full shadow-lg border text-xs font-medium backdrop-blur-md"
      :class="
        isDark
          ? 'bg-zinc-800/95 border-zinc-700 text-zinc-100'
          : 'bg-zinc-900/90 border-zinc-800 text-white'
      "
    >
      {{ toastMsg }}
    </div>
  </div>
</template>
