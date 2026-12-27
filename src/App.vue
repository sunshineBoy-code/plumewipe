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
  Copy,
  Cpu,
  Database,
  Download,
  ExternalLink,
  FileText,
  Folder,
  FolderOpen,
  HardDrive,
  Layers,
  Loader2,
  Minus,
  Moon,
  OctagonX,
  Package,
  RefreshCw,
  Search,
  ShieldAlert,
  ShieldCheck,
  ShoppingBag,
  Sparkles,
  Square,
  Sun,
  Trash2,
  User,
  X,
  Zap,
} from "lucide-vue-next";
import type {
  AppSizeUpdate,
  ArchFilter,
  CleanReport,
  CleanTarget,
  InstalledApp,
  LockingProcess,
  ResidualItem,
  SortField,
  SortOrder,
  UninstallMonitorResult,
  UpdateInfo,
  UwpApp,
} from "./types";

const appWindow = getCurrentWindow();

// Theme: default to crisp macOS Light theme, persisted in localStorage
const isDark = ref(localStorage.getItem("pure_theme") === "dark");
function toggleTheme() {
  isDark.value = !isDark.value;
  localStorage.setItem("pure_theme", isDark.value ? "dark" : "light");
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
let previewReqToken = 0;

// Locking processes detected via Win32 Restart Manager
const lockingProcesses = ref<LockingProcess[]>([]);
const checkingLocks = ref(false);
const isForceMode = ref(false);

// Recycle Bin option for residual file cleanup (default OFF, persisted in localStorage)
const useRecycleBin = ref(localStorage.getItem("wispdrop_recycle_bin") === "true");
function toggleRecycleBin() {
  useRecycleBin.value = !useRecycleBin.value;
  localStorage.setItem("wispdrop_recycle_bin", useRecycleBin.value ? "true" : "false");
}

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
  try {
    await invoke<string>("download_and_launch_update", {
      downloadUrl: info.download_url,
      assetName: info.asset_name || `Wispdrop_${info.latest_version}_x64-setup.exe`,
    });
    showToast("新版本安装向导已启动，请按提示完成更新");
  } catch (e) {
    updateError.value = String(e);
  } finally {
    downloadingUpdate.value = false;
  }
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
  let large = 0;
  let x64 = 0;
  let x86 = 0;
  let user = 0;
  for (const a of apps.value) {
    if (a.size_bytes >= LARGE_THRESHOLD) large++;
    if (a.arch === "x64") x64++;
    if (a.arch === "x86") x86++;
    if (a.scope === "User") user++;
  }
  return { all, large, x64, x86, user, uwp: uwpApps.value.length };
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

  const list = apps.value.filter((app) => {
    if (filter === "large" && app.size_bytes < LARGE_THRESHOLD) return false;
    if (filter === "x64" && app.arch !== "x64") return false;
    if (filter === "x86" && app.arch !== "x86") return false;
    if (filter === "user" && app.scope !== "User") return false;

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
    apps.value.find((a) => a.id === selectedAppId.value) ??
    null
);

// Watch selectedApp to load live Pearcleaner-style footprint preview
watch(
  () => selectedApp.value?.id,
  async (newId) => {
    const token = ++previewReqToken;
    const app = apps.value.find((a) => a.id === newId);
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
  let regCount = 0;
  let selectedBytes = 0;
  for (const item of residuals.value) {
    if (item.kind === "Directory" || item.kind === "File") {
      fileCount++;
    } else {
      regCount++;
    }
    if (selectedResidualIds.value.has(item.id)) {
      selectedBytes += item.size_bytes;
    }
  }
  return {
    fileCount,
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
  closeContextMenu();
  selectedAppId.value = app.id;
  activeApp.value = app;
  isForceMode.value = false;
  residuals.value = [];
  lockingProcesses.value = [];
  selectedResidualIds.value = new Set();
  cleanReport.value = null;
  monitorInfo.value = "";
  modalStage.value = "confirm";
  // Pre-check whether the app is currently running before launching its uninstaller
  if (app.install_location) {
    checkingLocks.value = true;
    invoke<LockingProcess[]>("find_locking_processes", {
      paths: [app.install_location],
    })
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
  cleanReport.value = null;
  monitorInfo.value = "强制卸载模式：跳过自带卸载程序，直接检测文件占用进程并彻底清除所有文件与注册表项";
  await runResidualScanOnly(app);
}

async function executeUninstallAndScan() {
  const app = activeApp.value;
  if (!app) return;

  modalStage.value = "monitoring";
  monitorInfo.value = "";
  try {
    const res = await invoke<UninstallMonitorResult>("start_standard_uninstall", { app });
    monitorInfo.value = res.message;
    await runResidualScanOnly(app);
  } catch (e) {
    modalStage.value = "confirm";
    showToast(String(e));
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

async function handleKillLockingProcess(pid: number) {
  try {
    await invoke("terminate_locking_process", { pid });
    showToast(`已结束占用进程 (PID ${pid})`);
    if (modalStage.value === "confirm" && activeApp.value?.install_location) {
      lockingProcesses.value = await invoke<LockingProcess[]>("find_locking_processes", {
        paths: [activeApp.value.install_location],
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
      await invoke("terminate_locking_process", { pid: proc.pid });
    } catch {
      // continue killing remaining
    }
  }
  showToast("已尝试结束所有占用进程");
  if (modalStage.value === "confirm" && activeApp.value?.install_location) {
    lockingProcesses.value = await invoke<LockingProcess[]>("find_locking_processes", {
      paths: [activeApp.value.install_location],
    });
  } else {
    await refreshLockingProcesses(residuals.value);
  }
}

async function runResidualScanOnly(app: InstalledApp) {
  modalStage.value = "scanning";
  lockingProcesses.value = [];
  try {
    const found = await invoke<ResidualItem[]>("scan_residuals", { app });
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
    });
    cleanReport.value = report;
    modalStage.value = "report";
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
    if (ctxMenu.value.visible) closeContextMenu();
    else if (updateModalOpen.value && !downloadingUpdate.value) updateModalOpen.value = false;
    else if (modalStage.value !== "closed") closeModal();
  }
}

onMounted(async () => {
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

  loadApps();
  loadUwpApps();
  try {
    appVersion.value = await invoke<string>("get_app_version");
  } catch {
    // ignore
  }
  checkForUpdates(true);
  window.addEventListener("click", closeContextMenu);
  window.addEventListener("keydown", handleGlobalKeydown);
});

onBeforeUnmount(() => {
  if (unlistenSizeUpdated) unlistenSizeUpdated();
  if (unlistenSizesDone) unlistenSizesDone();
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
            alt="Wispdrop"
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
              Wispdrop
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
              { key: 'large', label: '大型应用', count: categoryCounts.large, icon: HardDrive },
              { key: 'x64', label: '64 位架构', count: categoryCounts.x64, icon: Cpu },
              { key: 'x86', label: '32 位架构', count: categoryCounts.x86, icon: Layers },
              { key: 'user', label: '当前用户', count: categoryCounts.user, icon: User },
              { key: 'uwp', label: '商店应用', count: categoryCounts.uwp, icon: ShoppingBag },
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
        class="h-13 px-4 flex items-center justify-between gap-3 border-b shrink-0 transition-colors"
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
        <div class="flex items-center gap-1.5">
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
          class="flex-1 overflow-y-auto px-3 py-2.5 transition-colors"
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
              @click="selectedUwpId = uwp.id"
              @dblclick="uwpConfirmApp = uwp"
              class="group flex items-center justify-between gap-3 px-3 py-2.5 rounded-xl transition-all cursor-pointer"
              :class="
                selectedUwpId === uwp.id
                  ? isDark
                    ? 'bg-blue-500/20 ring-1 ring-blue-400/35'
                    : 'bg-blue-50/95 ring-1 ring-blue-500/25'
                  : isDark
                    ? 'hover:bg-zinc-800/60'
                    : 'hover:bg-zinc-100/80'
              "
            >
              <div class="flex items-center gap-3 min-w-0 flex-1">
                <div
                  class="w-10 h-10 rounded-[11px] flex items-center justify-center shrink-0 border overflow-hidden"
                  :class="
                    isDark
                      ? 'bg-zinc-800/90 border-zinc-700/70'
                      : 'bg-white border-zinc-200/80 shadow-[0_1px_3px_rgba(0,0,0,0.05)]'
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
                    : 'bg-white border-zinc-200/90 shadow-sm'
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

      <!-- Classic Win32 Desktop Apps Split View -->
      <div v-else class="flex-1 flex min-h-0">
        <!-- CENTER: Clean macOS App List -->
        <section
          class="flex-1 overflow-y-auto px-3 py-2.5 transition-colors"
          :class="isDark ? 'bg-[#1C1C20]' : 'bg-white'"
        >
          <div
            v-if="loading && apps.length === 0"
            class="h-full flex flex-col items-center justify-center gap-3 opacity-70"
          >
            <Loader2 class="w-7 h-7 text-blue-500 animate-spin" />
            <span class="text-xs">正在扫描已安装应用...</span>
          </div>

          <div
            v-else-if="filteredApps.length === 0"
            class="h-full flex flex-col items-center justify-center gap-2 opacity-50"
          >
            <Package class="w-9 h-9" />
            <span class="text-xs">没有找到匹配的应用</span>
          </div>

          <div v-else class="space-y-1">
            <div
              v-for="app in filteredApps"
              :key="app.id"
              @click="selectedAppId = app.id"
              @dblclick="openUninstallConfirm(app)"
              @contextmenu="onRowContextMenu($event, app)"
              class="group flex items-center justify-between gap-3 px-3 py-2.5 rounded-xl transition-all cursor-pointer"
              :class="
                selectedAppId === app.id
                  ? isDark
                    ? 'bg-blue-500/20 ring-1 ring-blue-400/35'
                    : 'bg-blue-50/95 ring-1 ring-blue-500/25'
                  : isDark
                    ? 'hover:bg-zinc-800/60'
                    : 'hover:bg-zinc-100/80'
              "
            >
              <!-- Left: Squircle App Icon + Title & Subtitle -->
              <div class="flex items-center gap-3 min-w-0 flex-1">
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
                      v-if="app.arch === 'x86'"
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

              <!-- Right: Clean Size Pill (no cluttered vertical buttons!) -->
              <div class="flex items-center gap-2 shrink-0">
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
                <div class="flex items-center gap-2">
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
                    class="py-1.5 px-2 rounded-lg border text-xs font-medium flex items-center justify-center gap-1.5 transition cursor-pointer disabled:opacity-40 whitespace-nowrap"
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
                    class="py-1.5 px-2 rounded-lg border text-xs font-medium flex items-center justify-center gap-1.5 transition cursor-pointer whitespace-nowrap"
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

              <div v-else class="flex-1 overflow-y-auto space-y-1.5 pr-1">
                <div
                  v-for="item in previewResiduals"
                  :key="item.id"
                  @click="
                    item.kind === 'Directory' || item.kind === 'File'
                      ? handleOpenFolder(item.path)
                      : handleJumpRegistry(item.path)
                  "
                  class="group p-2 rounded-xl border transition cursor-pointer flex items-start gap-2.5"
                  :class="
                    isDark
                      ? 'bg-[#1D1D21] border-zinc-800/90 hover:border-zinc-700'
                      : 'bg-white border-zinc-200/70 hover:border-blue-300 shadow-[0_1px_2px_rgba(0,0,0,0.02)]'
                  "
                  title="点击直接打开所在位置"
                >
                  <div class="mt-0.5 shrink-0">
                    <Folder v-if="item.kind === 'Directory'" class="w-3.5 h-3.5 text-amber-500" />
                    <FileText v-else-if="item.kind === 'File'" class="w-3.5 h-3.5 text-blue-500" />
                    <Database v-else class="w-3.5 h-3.5 text-emerald-500" />
                  </div>
                  <div class="min-w-0 flex-1">
                    <div class="flex items-center justify-between gap-2">
                      <span
                        class="text-[11px] font-medium truncate"
                        :class="isDark ? 'text-zinc-300' : 'text-zinc-700'"
                      >
                        {{ item.reason }}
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
                  <span class="font-mono opacity-60">PID {{ proc.pid }}</span>
                  <button
                    @click="handleKillLockingProcess(proc.pid)"
                    class="text-red-500 hover:text-red-400 cursor-pointer"
                    title="结束该进程"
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

        <!-- Stage: Scanning / Cleaning -->
        <div
          v-else-if="modalStage === 'scanning' || modalStage === 'cleaning'"
          class="p-10 text-center space-y-3"
        >
          <Loader2 class="w-8 h-8 text-blue-500 animate-spin mx-auto" />
          <div class="text-sm font-medium">
            {{
              modalStage === "scanning"
                ? "正在深度扫描磁盘目录与注册表残留..."
                : "正在自动备份注册表并清理所选残留..."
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
                    <span class="font-mono opacity-60">PID {{ proc.pid }}</span>
                    <button
                      @click="handleKillLockingProcess(proc.pid)"
                      class="ml-0.5 text-red-500 hover:text-red-400 cursor-pointer"
                      title="立即结束该进程"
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
                {{ residualStats.fileCount }} 项，注册表 {{ residualStats.regCount }} 项）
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
                    <span v-if="item.value_name" class="text-amber-500">
                      → [值: {{ item.value_name }}]
                    </span>
                  </div>
                </div>
                <button
                  @click.prevent.stop="
                    item.kind === 'Directory' || item.kind === 'File'
                      ? handleOpenFolder(item.path)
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
              <div class="flex flex-col gap-1">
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
                <div
                  class="text-[11px] flex items-center gap-1.5"
                  :class="isDark ? 'text-zinc-500' : 'text-zinc-400'"
                >
                  <ShieldCheck class="w-3.5 h-3.5 text-emerald-500 shrink-0" />
                  <span>注册表清理前始终自动导出 .reg 备份</span>
                </div>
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
            <img :src="logoUrl" alt="Wispdrop" class="w-6 h-6 rounded-md" />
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
                @click="handleOpenExternalUrl('https://github.com/sunshineBoy-code/wispdrop/releases')"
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
                净卸 · Wispdrop v{{ updateInfo.current_version }}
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

            <div class="flex items-center justify-end gap-2">
              <button
                @click="handleOpenExternalUrl(updateInfo.release_url)"
                :disabled="downloadingUpdate"
                class="px-3.5 py-2 rounded-xl border text-xs font-medium cursor-pointer disabled:opacity-40"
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
                <span>{{ downloadingUpdate ? "正在下载安装包..." : "立即下载并安装" }}</span>
              </button>
            </div>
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
