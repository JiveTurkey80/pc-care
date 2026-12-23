const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

document.addEventListener("contextmenu", (e) => {
  e.preventDefault();
});

document.addEventListener("keydown", (e) => {
  const key = e.key.toLowerCase();
  if ((e.ctrlKey || e.metaKey) && (key === "f" || key === "g")) {
    e.preventDefault();
  }
  if (key === "f3") {
    e.preventDefault();
  }
});

const state = {
  health: null,
  updates: [],
  cleanupCategories: [],
  selectedCleanupIds: new Set(),
  startupItems: [],
  startupFilter: "all",
  startupQuery: "",
  startupSource: "all",
  schedule: null,
  scheduleLogFilter: "all",
  hubUpdates: 0,
  hubNewStartup: 0,
  runningApps: [],
  watchedModalOpen: false,
  taskModalOpen: false,
  scheduledTasks: [],
  updatesFilter: "available",
  updatesQuery: "",
  selectedUpdateIds: new Set(),
  updatePins: [],
  updateHistory: [],
  lastUpdatesCheck: 0,
  updatesRunning: false,
  updatePumping: false,
  updateStopRequested: false,
  updateQueue: [],
  updateQueueDone: 0,
  updateRowStatus: {},
  diskHealth: [],
  security: null,
  securityLoadedAt: 0,
  activityLogs: null,
};

const startupIconCache = {};

function applySystemTheme(theme) {
  if (!theme) return;
  const root = document.documentElement;
  root.dataset.theme = theme.dark ? "dark" : "light";
  root.style.colorScheme = theme.dark ? "dark" : "light";
  const pairs = {
    accent: "--accent",
    accent_text: "--accent-text",
    bg: "--bg",
    surface: "--surface",
    surface_hover: "--surface-hover",
    inset: "--inset",
    text: "--text",
    muted: "--muted",
    border: "--border",
    border_strong: "--border-strong",
    success: "--success",
    warn: "--warn",
    danger: "--danger",
    clean_user_temp: "--clean-user-temp",
    clean_recycle: "--clean-recycle",
    clean_shader: "--clean-shader",
    clean_windows_temp: "--clean-windows-temp",
    clean_windows_update: "--clean-windows-update",
    clean_dev: "--clean-dev",
    highlight: "--accent",
    highlight_text: "--accent-text",
  };
  Object.entries(pairs).forEach(([key, cssVar]) => {
    if (theme[key]) root.style.setProperty(cssVar, theme[key]);
  });
}

async function loadSystemTheme() {
  try {
    applySystemTheme(await invoke("get_system_theme"));
  } catch (_) {
    document.documentElement.style.colorScheme = "light dark";
  }
}

function formatBytes(bytes) {
  if (!bytes || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const i = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const val = bytes / Math.pow(1024, i);
  return `${val >= 100 ? val.toFixed(0) : val >= 10 ? val.toFixed(1) : val.toFixed(2)} ${units[i]}`;
}

function formatUptime(sec) {
  const days = Math.floor(sec / 86400);
  const hrs = Math.floor((sec % 86400) / 3600);
  const mins = Math.floor((sec % 3600) / 60);
  if (days > 0) return `${days}d ${hrs}h ${mins}m`;
  if (hrs > 0) return `${hrs}h ${mins}m`;
  return `${mins}m`;
}

function escapeHtml(str) {
  return String(str ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function spinnerHtml() {
  return `<span class="spinner" role="status" aria-label="Loading"></span>`;
}

const UI_ICONS = {
  grid: "grid_view",
  download: "download",
  trash: "delete",
  shield: "shield",
  clock: "schedule",
  disk: "hard_drive",
  wrench: "build",
  info: "info",
  about: "info",
  refresh: "refresh",
  play: "play_arrow",
  check: "check",
  close: "close",
  search: "search",
  stop: "stop",
  folder: "folder",
  copy: "content_copy",
  pin: "push_pin",
  ban: "block",
  history: "history",
  plus: "add",
  minus: "remove",
  gear: "settings",
  edit: "edit",
  save: "save",
  export: "upload",
  import: "download",
  restore: "restore",
  restart: "restart_alt",
  warning: "warning",
  memory: "memory",
  calendar: "calendar_month",
  plug: "power",
  monitor: "desktop_windows",
  file: "description",
  recycle: "recycling",
  bell: "notifications",
  tray: "dock_to_bottom",
  broom: "cleaning_services",
  eye: "visibility",
  list: "list",
  gpu: "sports_esports",
  windows: "window",
  code: "code",
  user: "person",
  more: "more_horiz",
  public: "public",
};

function uiIcon(name) {
  const glyph = UI_ICONS[name] || name;
  return `<span class="material-symbols-outlined ui-icon" aria-hidden="true">${glyph}</span>`;
}

function withIcon(name, text) {
  return `${uiIcon(name)}<span>${text}</span>`;
}

function phantomHtml(width = "100%", extra = "") {
  return `<span class="phantom ${extra}" style="width:${width}"></span>`;
}

function phantomRowsHtml(kind, count = 4) {
  return Array.from({ length: count }, (_, i) => {
    const wide = `${58 - (i % 3) * 8}%`;
    const mid = `${36 - (i % 2) * 6}%`;
    if (kind === "update") {
      return `
        <div class="update-row phantom-row">
          <span class="phantom phantom-check"></span>
          <div class="update-app">
            <span class="phantom phantom-icon"></span>
            <div class="row-main">
              ${phantomHtml(wide)}
              ${phantomHtml(mid, "phantom-sub")}
            </div>
          </div>
          ${phantomHtml("72%")}
          ${phantomHtml("48%")}
        </div>`;
    }
    if (kind === "startup") {
      return `
        <div class="startup-row phantom-row">
          <div class="startup-app">
            <span class="phantom phantom-icon"></span>
            <div class="row-main">
              ${phantomHtml(wide)}
              ${phantomHtml(mid, "phantom-sub")}
            </div>
          </div>
          ${phantomHtml("64%")}
          ${phantomHtml("28px", "phantom-toggle")}
          ${phantomHtml("56%")}
        </div>`;
    }
    if (kind === "drive") {
      return `
        <div class="drive-row phantom-row">
          <div class="drive-main">
            <span class="phantom phantom-icon"></span>
            <div class="drive-copy">
              <div class="drive-top">
                ${phantomHtml("34%")}
                ${phantomHtml("42%")}
              </div>
              <span class="phantom phantom-bar"></span>
            </div>
          </div>
        </div>`;
    }
    if (kind === "tools") {
      return `
        <div class="tools-row phantom-row">
          <span class="phantom phantom-icon"></span>
          <div class="row-main">
            ${phantomHtml(wide)}
            ${phantomHtml(mid, "phantom-sub")}
          </div>
          ${phantomHtml("64px")}
        </div>`;
    }
    if (kind === "watched" || kind === "suggestion") {
      return `
        <div class="${kind === "watched" ? "watched-row" : "watched-suggestion"} phantom-row">
          <span class="phantom phantom-icon"></span>
          ${phantomHtml(wide)}
          ${phantomHtml("72px")}
        </div>`;
    }
    return `
      <div class="compact-row phantom-row">
        <div class="row-main">
          ${phantomHtml(wide)}
          ${phantomHtml(mid, "phantom-sub")}
        </div>
        ${phantomHtml("64px")}
      </div>`;
  }).join("");
}

function loadingPanelHtml(kind, count = 4) {
  return `<div class="loading-panel">${spinnerHtml()}${phantomRowsHtml(kind, count)}</div>`;
}

let confirmResolver = null;
let confirmReady = false;

function askConfirm(message, options = {}) {
  const modal = document.getElementById("confirm-modal");
  const title = document.getElementById("confirm-modal-title");
  const body = document.getElementById("confirm-modal-message");
  const ok = document.getElementById("btn-confirm-ok");
  const cancel = document.getElementById("btn-confirm-cancel");
  if (!modal || !title || !body || !ok || !cancel) {
    return Promise.resolve(false);
  }
  title.innerHTML = withIcon("warning", escapeHtml(options.title || "Please confirm"));
  body.textContent = message;
  ok.innerHTML = withIcon(
    options.icon || (options.tone === "danger" ? "trash" : "check"),
    escapeHtml(options.confirmLabel || "Confirm")
  );
  cancel.innerHTML = withIcon("close", "Cancel");
  ok.className = `btn ${options.tone === "danger" ? "btn-danger" : options.tone === "warn" ? "btn-warn" : "btn-primary"}`;
  confirmReady = false;
  modal.classList.remove("hidden");
  cancel.focus();
  window.setTimeout(() => {
    confirmReady = true;
  }, 250);
  return new Promise((resolve) => {
    confirmResolver = resolve;
  });
}

function closeConfirm(result) {
  if (result && !confirmReady) return;
  const modal = document.getElementById("confirm-modal");
  if (modal) modal.classList.add("hidden");
  confirmReady = false;
  const resolve = confirmResolver;
  confirmResolver = null;
  if (resolve) resolve(Boolean(result));
}

function showToast(message, type = "info") {
  const container = document.getElementById("toast-container");
  const el = document.createElement("div");
  el.className = `toast ${type}`;
  el.textContent = message;
  container.appendChild(el);
  setTimeout(() => el.remove(), 4200);
}

// Navigation
document.querySelectorAll(".nav-item").forEach((btn) => {
  btn.addEventListener("click", () => {
    const tab = btn.dataset.tab;
    document.querySelectorAll(".nav-item").forEach((b) => b.classList.remove("active"));
    document.querySelectorAll(".tab-panel").forEach((p) => p.classList.remove("active"));
    btn.classList.add("active");
    document.getElementById(`tab-${tab}`).classList.add("active");

    if (tab === "overview" && !state.health && !healthLoading) loadHealth();
    if (tab === "cleaner" && state.cleanupCategories.length === 0) loadCleaner();
    if (tab === "startup" && state.startupItems.length === 0 && !startupLoading) loadStartup();
    if (tab === "schedule" && !state.schedule && !scheduleLoading) loadSchedule();
    if (tab === "schedule") loadActivity();
    if (tab === "updates" && !state.lastUpdatesCheck && !updatesScanning) scanUpdates();
    if (tab === "disk") initDiskTab();
    if (tab === "tools" && !toolsLoaded) loadToolsTab();
    if (tab === "settings") loadSettingsForm();
    if (tab === "about") loadAbout();
  });
});

const ABOUT_CLONE = {
  https: "https://github.com/JiveTurkey80/pc-care.git",
  ssh: "git@github.com:JiveTurkey80/pc-care.git",
};

let aboutLibKind = "rust";

async function aboutVersion() {
  try {
    return (await window.__TAURI__.app.getVersion()) || "1.2.0";
  } catch {
    return "1.2.0";
  }
}

function renderAboutContributors(people) {
  const list = document.getElementById("about-people");
  if (!list || !Array.isArray(people) || people.length === 0) return;
  const ordered = [...people].sort((a, b) => {
    const aOwner = String(a.login || "").toLowerCase() === "jiveturkey80";
    const bOwner = String(b.login || "").toLowerCase() === "jiveturkey80";
    if (aOwner === bOwner) return 0;
    return aOwner ? -1 : 1;
  });
  list.innerHTML = ordered
    .map((person) => {
      const name = person.name || person.login || "Contributor";
      const url = person.url || "";
      const avatar = person.avatar
        ? `<img class="about-person-avatar" src="${escapeHtml(person.avatar)}" alt="" width="28" height="28" />`
        : "";
      return `<li><button type="button" class="about-person-link" data-open-url="${escapeHtml(url)}" title="Open ${escapeHtml(name)}'s GitHub page.">${avatar}<span>${escapeHtml(name)}</span></button></li>`;
    })
    .join("");
}

async function loadAboutContributors() {
  try {
    const people = await invoke("github_contributors");
    renderAboutContributors(people);
  } catch {
    // Keep the bundled contributor list if GitHub cannot be reached.
  }
}

async function loadAbout() {
  const versionEl = document.getElementById("about-version");
  if (!versionEl) return;
  const version = await aboutVersion();
  versionEl.innerHTML = `<span>V${escapeHtml(version)}</span>`;
  versionEl.title = `This copy of PC Care is version ${version}.`;
  filterAboutLibraries();
  loadAboutContributors();
}

document.getElementById("btn-copy-system-info")?.addEventListener("click", async () => {
  try {
    await copyAboutSystemInfo();
    showToast("Copied system info", "success");
  } catch (err) {
    showToast(`Could not copy: ${err}`, "error");
  }
});

listen("app-update-progress", (event) => {
  const status = document.getElementById("about-release-status");
  const label = event.payload?.label;
  if (!status || !label) return;
  status.classList.remove("hidden");
  status.textContent = label;
});

document.getElementById("btn-about-check-updates")?.addEventListener("click", async () => {
  const btn = document.getElementById("btn-about-check-updates");
  const label = document.getElementById("about-check-updates-label");
  if (!btn || btn.disabled) return;
  const status = document.getElementById("about-release-status");
  btn.disabled = true;
  if (label) label.innerHTML = spinnerHtml();
  if (status) {
    status.classList.remove("hidden");
    status.textContent = "Checking GitHub for a newer PC Care";
  }
  try {
    const result = await invoke("check_app_release");
    if (result.update_available) {
      if (status) {
        status.classList.remove("hidden");
        status.textContent = `PC Care ${result.latest_version} is available. Downloading and installing it.`;
      }
      const install = await invoke("install_app_release");
      if (status) {
        status.classList.remove("hidden");
        status.textContent = install.message;
      }
      if (!install.started) btn.disabled = false;
    } else if (status) {
      status.classList.remove("hidden");
      status.textContent = `PC Care ${result.current_version} is up to date.`;
      btn.disabled = false;
    } else {
      btn.disabled = false;
    }
  } catch (err) {
    if (status) {
      status.classList.remove("hidden");
      status.textContent = String(err);
    } else {
      showToast(String(err), "error");
    }
    btn.disabled = false;
  } finally {
    if (label) label.textContent = "Check for Updates";
  }
});

function setAboutClone(kind) {
  const url = ABOUT_CLONE[kind] || ABOUT_CLONE.https;
  const urlEl = document.getElementById("about-clone-url");
  const copyBtn = document.getElementById("btn-copy-clone");
  if (urlEl) urlEl.textContent = url;
  if (copyBtn) copyBtn.dataset.copyText = url;
  document.querySelectorAll("#about-clone-modes [data-about-clone]").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.aboutClone === kind);
  });
}

function filterAboutLibraries() {
  sortAboutLibraries();
  document.querySelectorAll("#about-lib-table .about-table-row").forEach((row) => {
    row.classList.toggle("hidden", row.dataset.libKind !== aboutLibKind);
  });
}

let aboutLibOriginalOrder = null;

function aboutLibraryValue(row, key) {
  if (key === "name") return row.querySelector(".about-lib-name")?.textContent || "";
  if (key === "version") return row.children[1]?.textContent || "";
  if (key === "license") return row.querySelector(".about-lib-license")?.textContent || "";
  return "";
}

function sortAboutLibraries() {
  const body = document.querySelector("#about-lib-table .about-table-body");
  if (!body) return;
  if (!aboutLibOriginalOrder) aboutLibOriginalOrder = Array.from(body.querySelectorAll(".about-table-row"));
  const spec = tableSort.libraries;
  const rows = spec.key
    ? [...aboutLibOriginalOrder].sort((a, b) => compareTableValues(aboutLibraryValue(a, spec.key), aboutLibraryValue(b, spec.key), spec.dir))
    : [...aboutLibOriginalOrder];
  rows.forEach((row) => body.appendChild(row));
}

function renderAboutLibHead() {
  const head = document.querySelector("#about-lib-table .about-table-head");
  if (!head) return;
  head.innerHTML = `
    <span>${tableSortButton("libraries", "name", "Library", "Sort by library name.")}</span>
    <span>${tableSortButton("libraries", "version", "Version", "Sort by version.")}</span>
    <span>${tableSortButton("libraries", "license", "License", "Sort by license.")}</span>`;
}

async function copyAboutSystemInfo() {
  const version = await aboutVersion();
  let health = state.health;
  if (!health) {
    try {
      health = await invoke("get_health");
      state.health = health;
    } catch {
      health = null;
    }
  }
  const lines = [
    `PC Care ${version}`,
    health?.os_name ? `OS: ${health.os_name}` : "",
    health?.cpu_name ? `CPU: ${health.cpu_name}` : "",
    health ? `Administrator: ${health.is_admin ? "yes" : "no"}` : "",
    "Repository: https://github.com/JiveTurkey80/pc-care",
    "License: MIT",
  ].filter(Boolean);
  await navigator.clipboard.writeText(lines.join("\n"));
}

// ================= OVERVIEW / HEALTH =================
let healthLoading = false;

function setOverviewLoading(loading) {
  const refreshBtn = document.getElementById("btn-refresh-health");
  const refreshLabel = document.getElementById("refresh-health-label");
  if (refreshBtn) refreshBtn.disabled = loading;
  if (refreshLabel) refreshLabel.innerHTML = loading ? spinnerHtml() : "Refresh";
  if (!loading) return;

  document.getElementById("overview-subtitle").innerHTML = `<span class="loading-inline">${spinnerHtml()}${phantomHtml("180px")}</span>`;
  document.getElementById("stat-ram").innerHTML = phantomHtml("72px");
  document.getElementById("stat-ram-meta").innerHTML = phantomHtml("110px");
  document.getElementById("stat-uptime").innerHTML = phantomHtml("96px");
  document.getElementById("stat-os").innerHTML = phantomHtml("140px");
  document.getElementById("drives-list").innerHTML = loadingPanelHtml("drive", 2);
  document.getElementById("watched-list").innerHTML = loadingPanelHtml("watched", 2);
}

async function loadHealth() {
  if (healthLoading) return;
  healthLoading = true;
  setOverviewLoading(true);
  try {
    const h = await invoke("get_health");
    state.health = h;

    document.getElementById("overview-subtitle").textContent = h.cpu_name;
    document.getElementById("stat-ram").textContent = `${h.ram_used_percent.toFixed(0)}%`;
    const ramBar = document.getElementById("bar-ram");
    ramBar.style.width = `${Math.min(100, h.ram_used_percent)}%`;
    ramBar.classList.toggle("warn", h.ram_used_percent > 85);
    document.getElementById("stat-ram-meta").textContent =
      `${formatBytes(h.ram_used_bytes)} / ${formatBytes(h.ram_total_bytes)}`;

    document.getElementById("stat-uptime").textContent = formatUptime(h.uptime_seconds);
    document.getElementById("stat-os").textContent = h.os_name;

    document.getElementById("stat-freed").textContent = formatBytes(h.total_bytes_freed);
    document.getElementById("stat-last-clean").textContent = h.last_cleanup_at
      ? `Last cleanup: ${h.last_cleanup_at}`
      : "No cleanups run yet";


    const adminPill = document.getElementById("admin-status");
    if (h.is_admin) {
      adminPill.innerHTML = `<span>Running as Administrator</span>${uiIcon("shield")}`;
      adminPill.classList.add("pill-green");
      adminPill.classList.remove("pill-muted");
      adminPill.title = "PC Care is running as Administrator, so system folders and restore points are available.";
    } else {
      adminPill.innerHTML = `<span>Standard User Mode</span>${uiIcon("user")}`;
      adminPill.classList.add("pill-muted");
      adminPill.classList.remove("pill-green");
      adminPill.title = "PC Care is running without Administrator rights. Some cleaner, disk, and restore actions may be limited.";
    }

    renderDrives(h.drives);
    renderWatchedApps();
    updateOverviewHub();
    if (!state.schedule) loadSchedule();
    loadSecurity();
    renderSecurity();
    loadActivity();
  } catch (err) {
    showToast(`Health check failed: ${err}`, "error");
    if (state.health) {
      document.getElementById("overview-subtitle").textContent = state.health.cpu_name;
      renderDrives(state.health.drives);
      renderWatchedApps();
    }
  } finally {
    healthLoading = false;
    setOverviewLoading(false);
  }
}

function renderDrives(drives) {
  const drivesEl = document.getElementById("drives-list");
  if (!drives || drives.length === 0) {
    drivesEl.innerHTML = `<div class="empty-state">No drives detected.</div>`;
    return;
  }
  drivesEl.innerHTML = drives
    .map((d) => {
      if (d.disconnected) {
        return `
              <div class="drive-row">
                <div class="drive-main">
                  <span class="drive-icon" aria-hidden="true">${uiIcon("disk")}</span>
                  <div class="drive-copy">
                    <div class="drive-top">
                      <span class="drive-name">${escapeHtml(d.letter)} ${escapeHtml(d.label)}</span>
                      <span class="row-actions"><span class="pill pill-warn" title="This mapped network drive is not reachable right now.">Disconnected Network Drive</span>${d.remote_path ? `<button class="btn btn-subtle btn-sm" data-reconnect-letter="${escapeHtml(d.letter)}" data-reconnect-remote="${escapeHtml(d.remote_path)}" title="Try to reconnect ${escapeHtml(d.letter)} to ${escapeHtml(d.remote_path)}.">${uiIcon("refresh")}Reconnect</button>` : ""}</span>
                    </div>
                  </div>
                </div>
              </div>`;
      }
      const warnClass = d.used_percent > 88 ? "warn" : "";
      return `
            <div class="drive-row">
              <div class="drive-main">
                <span class="drive-icon" aria-hidden="true">${uiIcon("disk")}</span>
                <div class="drive-copy">
                  <div class="drive-top">
                    <span class="drive-name" title="${escapeHtml(d.letter)} ${escapeHtml(d.label)}">${escapeHtml(d.letter)} ${escapeHtml(d.label)}</span>
                    <span class="drive-meta" title="${formatBytes(Math.max(0, d.total_bytes - d.free_bytes))} used, ${formatBytes(d.free_bytes)} free of ${formatBytes(d.total_bytes)}.">${formatBytes(Math.max(0, d.total_bytes - d.free_bytes))} used · ${formatBytes(d.free_bytes)} free of ${formatBytes(d.total_bytes)}</span>
                  </div>
                  <div class="progress-track" title="${Math.round(d.used_percent)}% of this drive is used.">
                    <div class="progress-fill ${warnClass}" style="width:${Math.min(100, d.used_percent)}%"></div>
                  </div>
                </div>
                <button class="btn btn-secondary btn-sm" data-open-tab="cleaner" title="Open Cleaner to free space on this PC.">${uiIcon("broom")}Clean</button>
              </div>
            </div>`;
    })
    .join("");
}

function openTab(tab) {
  const btn = document.querySelector(`.nav-item[data-tab="${tab}"]`);
  if (btn) btn.click();
}

function updateOverviewHub() {
  const newCount = state.startupItems.length
    ? state.startupItems.filter((item) => item.is_new).length
    : state.hubNewStartup;
  const startupText = document.getElementById("hub-startup-text");
  const startupBadge = document.getElementById("hub-startup-badge");
  if (startupText) {
    startupText.textContent =
      newCount > 0
        ? `${newCount} new startup item${newCount === 1 ? "" : "s"} need review`
        : "No new startup items";
  }
  if (startupBadge) {
    startupBadge.textContent = `${newCount} NEW`;
    startupBadge.classList.toggle("hidden", newCount === 0);
  }

  const updatesText = document.getElementById("hub-updates-text");
  if (updatesText) {
    const count = state.updates.length
      ? state.updates.filter((u) => !u.excluded).length
      : state.hubUpdates;
    updatesText.textContent =
      count > 0 ? `${count} update${count === 1 ? "" : "s"} available` : "Check installed apps for updates";
  }

  const scheduleText = document.getElementById("hub-schedule-text");
  if (scheduleText) {
    if (!state.schedule) {
      scheduleText.innerHTML = `<span class="loading-inline">${spinnerHtml()}${phantomHtml("120px")}</span>`;
    } else if (state.schedule.enabled) {
      scheduleText.textContent = `Runs ${state.schedule.day_of_week || "Sunday"} at ${state.schedule.time || "10:00"}`;
    } else {
      scheduleText.textContent = "Weekly maintenance is off";
    }
  }

  renderHealthScore();
}

// ================= HEALTH SCORE =================
const HEALTH_SEVERITY_RANK = { critical: 0, warn: 1, info: 2 };

function healthChecks() {
  const checks = [];
  const h = state.health;
  if (!h) return checks;

  const drives = (h.drives || []).filter((d) => !d.disconnected && d.total_bytes > 0);
  const fullest = drives.reduce((worst, d) => (!worst || d.used_percent > worst.used_percent ? d : worst), null);
  if (fullest && fullest.used_percent >= 85) {
    const critical = fullest.used_percent >= 90;
    checks.push({
      severity: critical ? "critical" : "warn",
      penalty: critical ? 20 : 10,
      title: `${fullest.letter} is ${Math.round(fullest.used_percent)}% full`,
      detail: `${formatBytes(fullest.free_bytes)} free of ${formatBytes(fullest.total_bytes)}.`,
      action: { label: "Clean", tab: "cleaner" },
    });
  }

  if (state.diskHealth?.length) {
    const failing = state.diskHealth.filter((d) => d.health && d.health !== "Healthy");
    if (failing.length) {
      checks.push({
        severity: "critical",
        penalty: 25,
        title: `${failing[0].name} reports ${failing[0].health}`,
        detail: "Back up important files, then check the drive on the Disk tab.",
        action: { label: "Open Disk", tab: "disk" },
      });
    }
  }

  if (h.pending_reboot) {
    checks.push({
      severity: "warn",
      penalty: 10,
      title: "Restart needed",
      detail: (h.reboot_reasons || []).join(" · "),
      action: { label: "Restart", attention: "restart" },
    });
  }

  const pending = state.updates.length ? state.updates.filter((p) => !p.excluded).length : state.hubUpdates;
  if (pending > 0) {
    checks.push({
      severity: "warn",
      penalty: Math.min(12, 2 + pending),
      title: `${pending} app update${pending === 1 ? "" : "s"} ready`,
      detail: "Install them from App Updates.",
      action: { label: "Updates", tab: "updates" },
    });
  } else if (!state.lastUpdatesCheck) {
    checks.push({
      severity: "info",
      penalty: 0,
      title: "App updates not checked yet",
      detail: "Scan installed apps with Winget.",
      action: { label: "Check", tab: "updates" },
    });
  }

  const newStartup = state.startupItems.length
    ? state.startupItems.filter((item) => item.is_new).length
    : state.hubNewStartup;
  if (newStartup > 0) {
    checks.push({
      severity: "warn",
      penalty: Math.min(10, 5 * newStartup),
      title: `${newStartup} new startup item${newStartup === 1 ? "" : "s"}`,
      detail: "Review programs that start with Windows.",
      action: { label: "Review", tab: "startup" },
    });
  }

  if (h.ram_used_percent >= 90) {
    checks.push({
      severity: "warn",
      penalty: 5,
      title: `Memory is ${Math.round(h.ram_used_percent)}% used`,
      detail: "Closing apps you are not using will free memory.",
      action: null,
    });
  }

  const stopped = (h.watched_apps || []).filter((w) => w.auto_restart && !w.running);
  if (stopped.length) {
    checks.push({
      severity: "warn",
      penalty: 5,
      title: `${stopped.map((w) => w.name).join(", ")} not running`,
      detail: "Auto-restart is on, so PC Care will try to start it again.",
      action: null,
    });
  }

  if (!h.last_cleanup_at) {
    checks.push({
      severity: "info",
      penalty: 5,
      title: "No cleanup run yet",
      detail: "Clean temp files and caches to free space.",
      action: { label: "Clean", tab: "cleaner" },
    });
  } else {
    const lastClean = Date.parse(h.last_cleanup_at.replace(" ", "T"));
    if (!Number.isNaN(lastClean) && Date.now() - lastClean > 30 * 86400000) {
      checks.push({
        severity: "info",
        penalty: 5,
        title: "No cleanup in over 30 days",
        detail: `Last cleanup: ${h.last_cleanup_at}.`,
        action: { label: "Clean", tab: "cleaner" },
      });
    }
  }

  const sec = state.security;
  if (sec) {
    const d = sec.defender;
    if (d.available && !d.realtime_enabled) {
      checks.push({
        severity: "critical",
        penalty: 25,
        title: "Real-time protection is off",
        detail: "Microsoft Defender is not scanning files as they open.",
        action: { label: "Open Security", attention: "windows-security" },
      });
    }
    const age = daysSince(d.signature_updated);
    if (d.available && age !== null && age > 7) {
      checks.push({
        severity: "warn",
        penalty: 10,
        title: `Virus definitions are ${age} days old`,
        detail: "Windows normally updates these automatically.",
        action: { label: "Open Security", attention: "windows-security" },
      });
    }
    const offProfiles = sec.firewall.filter((p) => !p.enabled);
    if (offProfiles.length) {
      checks.push({
        severity: "warn",
        penalty: 15,
        title: `Firewall is off for ${offProfiles.map((p) => p.name).join(", ")}`,
        detail: "Turn it on in Windows Security.",
        action: { label: "Open Security", attention: "windows-security" },
      });
    }
    const systemDrive = (sec.bitlocker || []).find((v) => v.mount.toUpperCase().startsWith("C:"));
    if (sec.bitlocker_checked && systemDrive && !systemDrive.protected) {
      checks.push({
        severity: "info",
        penalty: 5,
        title: "C: is not encrypted",
        detail: "BitLocker protects your files if the PC is lost or stolen.",
        action: null,
      });
    }
  }

  if (state.schedule && !state.schedule.enabled) {
    checks.push({
      severity: "info",
      penalty: 5,
      title: "Weekly maintenance is off",
      detail: "Turn it on to clean and update automatically.",
      action: { label: "Schedule", tab: "schedule" },
    });
  }

  return checks.sort(
    (a, b) => HEALTH_SEVERITY_RANK[a.severity] - HEALTH_SEVERITY_RANK[b.severity] || b.penalty - a.penalty
  );
}

function renderHealthScore() {
  if (!state.health) return;
  const checks = healthChecks();
  const score = Math.max(0, 100 - checks.reduce((sum, c) => sum + c.penalty, 0));
  const tone = score >= 85 ? "success" : score >= 60 ? "warn" : "danger";
  const label = score >= 85 ? "Healthy" : score >= 60 ? "Needs attention" : "At risk";

  const ring = document.getElementById("health-ring");
  ring.style.setProperty("--score", score);
  ring.style.setProperty("--tone", `var(--${tone})`);
  document.getElementById("health-score").textContent = score;
  document.getElementById("health-label").textContent = label;
  document.getElementById("health-subtitle").textContent = checks.length
    ? `${checks.length} item${checks.length === 1 ? "" : "s"} to review, ordered by importance.`
    : "Drive space, updates, startup items, and restarts look good.";

  const list = document.getElementById("attention-list");
  if (!checks.length) {
    list.innerHTML = `<li class="attention-clear">${uiIcon("check")}<span>Nothing needs attention right now.</span></li>`;
    return;
  }
  list.innerHTML = checks
    .map((c) => {
      const target = c.action?.tab
        ? `data-open-tab="${c.action.tab}"`
        : `data-attention="${c.action?.attention || ""}"`;
      const action = c.action ? `<button class="btn btn-secondary btn-sm" ${target}>${escapeHtml(c.action.label)}</button>` : "";
      return `
        <li class="attention-item ${c.severity}">
          ${uiIcon(c.severity === "info" ? "info" : "warning")}
          <div class="attention-copy"><strong>${escapeHtml(c.title)}</strong><span>${escapeHtml(c.detail)}</span></div>
          ${action}
        </li>`;
    })
    .join("");
}

// ================= SECURITY =================
const SECURITY_CACHE_MS = 10 * 60 * 1000;
let securityLoading = false;

function daysSince(stamp) {
  if (!stamp) return null;
  const t = Date.parse(stamp.replace(" ", "T"));
  return Number.isNaN(t) ? null : Math.floor((Date.now() - t) / 86400000);
}

async function loadSecurity(force = false) {
  if (securityLoading) return;
  if (!force && state.security && Date.now() - state.securityLoadedAt < SECURITY_CACHE_MS) return;
  securityLoading = true;
  const recheck = document.getElementById("btn-security-recheck");
  if (recheck) recheck.disabled = true;
  try {
    state.security = await invoke("get_security_status");
    state.securityLoadedAt = Date.now();
    renderSecurity();
    updateOverviewHub();
  } catch (err) {
    if (!state.security) {
      document.getElementById("security-grid").innerHTML =
        `<div class="empty-state">Could not read security status: ${escapeHtml(err)}</div>`;
    } else {
      showToast(`Security check failed: ${err}`, "error");
    }
  } finally {
    securityLoading = false;
    if (recheck) recheck.disabled = false;
  }
}

function securityItemsFor(sec) {
  const d = sec.defender;
  const defenderAge = daysSince(d.signature_updated);
  let defender;
  if (!d.available) {
    defender = { icon: "shield", title: "Microsoft Defender", pill: ["Not active", "pill-muted"], detail: "Another antivirus may be handling protection." };
  } else if (!d.realtime_enabled) {
    defender = { icon: "shield", title: "Microsoft Defender", pill: ["Off", "pill-red"], detail: "Real-time protection is off." };
  } else if (defenderAge !== null && defenderAge > 7) {
    defender = { icon: "shield", title: "Microsoft Defender", pill: ["Update due", "pill-warn"], detail: `Definitions were updated ${defenderAge} days ago.` };
  } else {
    defender = {
      icon: "shield",
      title: "Microsoft Defender",
      pill: ["On", "pill-green"],
      detail: d.signature_updated ? `Definitions updated ${d.signature_updated}.` : "Real-time protection is on.",
    };
  }

  const offProfiles = sec.firewall.filter((p) => !p.enabled);
  let firewall;
  if (!sec.firewall.length) {
    firewall = { icon: "lan", title: "Firewall", pill: ["Unknown", "pill-muted"], detail: "Firewall status could not be read." };
  } else if (offProfiles.length) {
    firewall = { icon: "lan", title: "Firewall", pill: ["Off", "pill-red"], detail: `Off for ${offProfiles.map((p) => p.name).join(", ")}.` };
  } else {
    firewall = { icon: "lan", title: "Firewall", pill: ["On", "pill-green"], detail: "All network profiles are protected." };
  }

  const systemDrive = (sec.bitlocker || []).find((v) => v.mount.toUpperCase().startsWith("C:"));
  let bitlocker;
  if (!sec.bitlocker_available) {
    bitlocker = { icon: "lock", title: "BitLocker", pill: ["Unavailable", "pill-muted"], detail: "Not included in this Windows edition." };
  } else if (!sec.bitlocker_checked) {
    bitlocker = { icon: "lock", title: "BitLocker", pill: ["Needs Admin", "pill-muted"], detail: "Run PC Care as Administrator to check encryption." };
  } else if (!systemDrive) {
    bitlocker = { icon: "lock", title: "BitLocker", pill: ["Unknown", "pill-muted"], detail: "The system drive was not found." };
  } else if (systemDrive.protected) {
    const pct = systemDrive.percent < 100 ? ` (${Math.round(systemDrive.percent)}%)` : "";
    bitlocker = { icon: "lock", title: "BitLocker", pill: ["On", "pill-green"], detail: `C: is encrypted${pct}.` };
  } else {
    bitlocker = { icon: "lock", title: "BitLocker", pill: ["Off", "pill-warn"], detail: "C: is not encrypted." };
  }

  return [defender, firewall, bitlocker];
}

function renderSecurity() {
  const sec = state.security;
  if (!sec) return;
  document.getElementById("security-grid").innerHTML = securityItemsFor(sec)
    .map(
      (i) => `
        <div class="security-item">
          <div class="security-item-top">
            <h3>${uiIcon(i.icon)}${escapeHtml(i.title)}</h3>
            <span class="pill ${i.pill[1]}">${escapeHtml(i.pill[0])}</span>
          </div>
          <p>${escapeHtml(i.detail)}</p>
        </div>`
    )
    .join("");
  document.getElementById("security-updated").textContent = `Checked ${sec.checked_at}`;

  const scanBtn = document.getElementById("btn-defender-scan");
  const isAdmin = Boolean(state.health?.is_admin);
  scanBtn.disabled = !isAdmin || !sec.defender.available;
  scanBtn.title = !isAdmin
    ? "Run PC Care as Administrator to start a Defender scan."
    : !sec.defender.available
      ? "Microsoft Defender is not active."
      : "Start a quick Defender scan in the background.";
}

document.getElementById("btn-security-recheck").addEventListener("click", () => loadSecurity(true));

document.getElementById("btn-security-open").addEventListener("click", async () => {
  try {
    await invoke("open_windows_security");
  } catch (err) {
    showToast(String(err), "error");
  }
});

document.getElementById("btn-defender-scan").addEventListener("click", async () => {
  try {
    showToast(await invoke("start_quick_scan"), "success");
  } catch (err) {
    showToast(`Could not start scan: ${err}`, "error");
  }
});

function watchedKey(name) {
  return String(name || "")
    .trim()
    .replace(/\.exe$/i, "")
    .toLowerCase();
}

function cleanWatchedName(raw) {
  let value = String(raw || "").trim().replace(/^["']|["']$/g, "");
  const slash = Math.max(value.lastIndexOf("\\"), value.lastIndexOf("/"));
  if (slash >= 0) value = value.slice(slash + 1);
  return value.replace(/\.exe$/i, "").trim();
}

function watchedIconHtml(name, path) {
  const letter = escapeHtml((name || "?").trim().charAt(0).toUpperCase() || "?");
  return `
        <span class="startup-icon watched-icon">
          <span class="startup-icon-fallback">${letter}</span>
          <img data-watched-icon="${escapeHtml(name)}" data-watched-path="${escapeHtml(path || "")}" alt="" />
        </span>`;
}

function renderWatchedApps() {
  const watchedEl = document.getElementById("watched-list");
  const apps = state.health?.watched_apps || [];

  watchedEl.innerHTML = apps
    .map((w) => {
      return `
      <div class="watched-row">
        ${watchedIconHtml(w.name, w.path)}
        <span class="watched-name">${escapeHtml(w.name)}</span>
        <span class="row-actions">
          <span class="pill ${w.running ? "pill-green" : "pill-muted"}" title="${w.running ? `${escapeHtml(w.name)} is running.` : `${escapeHtml(w.name)} is not running right now.`}">${w.running ? "Running" : "Not Running"}</span>
          <span class="watched-auto" title="If this is on, PC Care starts the app again when it stops.">Auto-restart</span>
          <button type="button" class="startup-toggle${w.auto_restart ? " on" : ""}" role="switch" aria-checked="${w.auto_restart ? "true" : "false"}" title="${w.path_known ? (w.auto_restart ? `Auto-restart is on. PC Care will start ${escapeHtml(w.name)} again if it stops.` : `Turn on auto-restart so PC Care starts ${escapeHtml(w.name)} again if it stops.`) : "Open the app once while PC Care is running so its path can be learned, then auto-restart can be turned on."}" data-autorestart-toggle="${escapeHtml(w.name)}" data-enable="${w.auto_restart ? "false" : "true"}"><span class="startup-toggle-knob"></span></button>
          <button type="button" class="icon-btn watched-remove" data-watched-remove="${escapeHtml(w.name)}" title="Stop watching ${escapeHtml(w.name)}. PC Care will ask before removing it." aria-label="Stop watching ${escapeHtml(w.name)}">${uiIcon("close")}</button>
        </span>
      </div>`;
    })
    .join("");
  fillWatchedIcons();
  if (state.watchedModalOpen) renderWatchedSuggestions();
}

function watchedSuggestions() {
  const query = watchedKey(document.getElementById("watched-search")?.value || "");
  const watched = new Set((state.health?.watched_apps || []).map((w) => watchedKey(w.name)));
  return (state.runningApps || [])
    .filter((app) => !watched.has(watchedKey(app.name)))
    .filter((app) => !query || watchedKey(app.name).includes(query));
}

function renderWatchedSuggestions() {
  const box = document.getElementById("watched-suggestions");
  if (!box) return;
  const query = (document.getElementById("watched-search")?.value || "").trim();
  const matches = watchedSuggestions();
  const typedName = cleanWatchedName(query);
  const watched = new Set((state.health?.watched_apps || []).map((w) => watchedKey(w.name)));
  const typedAlreadyListed = matches.some((app) => watchedKey(app.name) === watchedKey(typedName));
  const typedRow =
    typedName && !typedAlreadyListed && !watched.has(watchedKey(typedName))
      ? `
      <div class="watched-suggestion">
        ${watchedIconHtml(typedName, "")}
        <span class="watched-name">${escapeHtml(typedName)}</span>
        <button type="button" class="btn btn-secondary btn-sm" data-watched-pick="${escapeHtml(typedName)}" title="Watch ${escapeHtml(typedName)} even if it is not in the running list.">${uiIcon("plus")}Add</button>
      </div>`
      : "";

  if (matches.length === 0 && !typedRow) {
    box.innerHTML = query
      ? `<div class="empty-state">No running app matches that name.</div>`
      : `<div class="empty-state">No other running apps to add.</div>`;
    return;
  }
  box.innerHTML =
    typedRow +
    matches
      .map(
        (app) => `
      <div class="watched-suggestion">
        ${watchedIconHtml(app.name, app.path)}
        <span class="watched-name">${escapeHtml(app.name)}</span>
        <button type="button" class="btn btn-secondary btn-sm" data-watched-pick="${escapeHtml(app.name)}" data-watched-pick-path="${escapeHtml(app.path || "")}" title="Add ${escapeHtml(app.name)} to the watched apps list.">${uiIcon("plus")}Add</button>
      </div>`
      )
      .join("");
  fillWatchedIcons();
}

async function saveWatchedNames(names) {
  await invoke("update_watched_apps", { apps: names });
}

async function addWatchedApp(rawName, path) {
  const name = cleanWatchedName(rawName);
  if (!name) {
    showToast("Type an app name to watch", "error");
    return;
  }
  const apps = state.health?.watched_apps || [];
  if (apps.some((w) => watchedKey(w.name) === watchedKey(name))) {
    showToast(`${name} is already watched`);
    return;
  }
  const runningApp = (state.runningApps || []).find((app) => watchedKey(app.name) === watchedKey(name));
  const resolvedPath = path || runningApp?.path || "";
  try {
    await saveWatchedNames(apps.map((w) => w.name).concat(name));
    if (!state.health) state.health = { watched_apps: [] };
    state.health.watched_apps = apps.concat({
      name,
      running: Boolean(runningApp),
      auto_restart: false,
      path_known: Boolean(resolvedPath),
      path: resolvedPath || null,
    });
    renderWatchedApps();
    showToast(`Watching ${name}`, "success");
    if (state.watchedModalOpen) document.getElementById("watched-search")?.focus();
  } catch (err) {
    showToast(`Failed to add: ${err}`, "error");
  }
}

async function removeWatchedApp(name) {
  if (!(await askConfirm(`PC Care will stop watching ${name}.`, {
    title: "Stop watching this app?",
    confirmLabel: "Remove",
    tone: "danger",
  }))) return;
  const apps = state.health?.watched_apps || [];
  const next = apps.filter((w) => watchedKey(w.name) !== watchedKey(name));
  try {
    await saveWatchedNames(next.map((w) => w.name));
    if (state.health) state.health.watched_apps = next;
    renderWatchedApps();
    showToast(`Stopped watching ${name}`, "success");
  } catch (err) {
    showToast(`Failed to remove: ${err}`, "error");
  }
}

async function openWatchedModal() {
  state.watchedModalOpen = true;
  document.getElementById("watched-modal").classList.remove("hidden");
  const box = document.getElementById("watched-suggestions");
  if (box) box.innerHTML = loadingPanelHtml("suggestion", 5);
  try {
    state.runningApps = await invoke("list_running_apps");
  } catch (err) {
    state.runningApps = [];
    showToast(`Could not list running apps: ${err}`, "error");
  }
  renderWatchedSuggestions();
  document.getElementById("watched-search")?.focus();
}

function closeWatchedModal() {
  state.watchedModalOpen = false;
  document.getElementById("watched-modal").classList.add("hidden");
  const search = document.getElementById("watched-search");
  if (search) {
    search.value = "";
    search.dispatchEvent(new Event("input", { bubbles: true }));
  }
}

async function fillWatchedIcons() {
  const images = Array.from(
    document.querySelectorAll("#watched-list [data-watched-icon], #watched-suggestions [data-watched-icon]")
  );
  for (const img of images) {
    const path = img.dataset.watchedPath || img.dataset.watchedIcon;
    if (!path) continue;
    const key = `watched::${path}`;
    if (startupIconCache[key]) {
      applyStartupIcon(img, startupIconCache[key]);
      continue;
    }
    try {
      const data = await invoke("startup_icon", {
        command: path,
        source: "HKCU Run",
        rawKey: img.dataset.watchedIcon,
      });
      if (data) {
        startupIconCache[key] = data;
        if (img.isConnected) applyStartupIcon(img, data);
      }
    } catch {
      // Keep the letter fallback if Windows cannot read an icon.
    }
  }
}

document.getElementById("btn-refresh-health").addEventListener("click", loadHealth);

async function restartPc() {
  const confirmed = await askConfirm("Save any open work first. The PC will restart only after you confirm.", {
    title: "Restart this PC?",
    confirmLabel: "Restart Now",
    tone: "warn",
  });
  if (confirmed !== true) return;
  try {
    await invoke("restart_windows");
  } catch (err) {
    showToast(`Restart failed: ${err}`, "error");
  }
}

document.getElementById("btn-add-watched-card").addEventListener("click", () => {
  openWatchedModal();
});

document.getElementById("btn-close-watched-modal").addEventListener("click", closeWatchedModal);
document.getElementById("watched-modal-backdrop").addEventListener("click", closeWatchedModal);

document.getElementById("watched-search").addEventListener("input", () => {
  if (state.watchedModalOpen) renderWatchedSuggestions();
});

document.getElementById("watched-search").addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    e.preventDefault();
    addWatchedApp(e.target.value);
  }
});

document.getElementById("btn-confirm-cancel").addEventListener("click", () => closeConfirm(false));
document.getElementById("confirm-modal-backdrop").addEventListener("click", () => closeConfirm(false));
document.getElementById("btn-confirm-ok").addEventListener("click", (e) => {
  e.preventDefault();
  e.stopPropagation();
  closeConfirm(true);
});

document.addEventListener("keydown", (e) => {
  if (!document.getElementById("confirm-modal").classList.contains("hidden")) {
    if (e.key === "Escape") {
      e.preventDefault();
      closeConfirm(false);
    }
    return;
  }
  if (e.key === "Escape" && state.watchedModalOpen) closeWatchedModal();
  if (e.key === "Escape" && state.taskModalOpen) closeTaskModal();
  if (e.key === "Escape") closeScheduleTimePicker();
});

// ================= APP UPDATES =================
function updateAppIconHtml(name, id) {
  const letter = escapeHtml((name || id || "?").trim().charAt(0).toUpperCase() || "?");
  return `
        <span class="startup-icon">
          <span class="startup-icon-fallback">${letter}</span>
          <img data-update-icon="${escapeHtml(id || name)}" data-update-name="${escapeHtml(name || "")}" alt="" />
        </span>`;
}

async function fillUpdateIcons() {
  const images = Array.from(document.querySelectorAll("#tab-updates [data-update-icon]"));
  for (const img of images) {
    const id = img.dataset.updateIcon;
    const name = img.dataset.updateName || id;
    const key = `update::${id}`;
    if (startupIconCache[key]) {
      applyStartupIcon(img, startupIconCache[key]);
      continue;
    }
    try {
      let data = null;
      try {
        data = await invoke("package_icon", { name, id });
      } catch {
        data = await invoke("startup_icon", {
          command: name,
          source: "HKCU Run",
          rawKey: id,
        });
      }
      if (data) {
        startupIconCache[key] = data;
        if (img.isConnected) applyStartupIcon(img, data);
      }
    } catch {
      // Keep the letter fallback if Windows cannot read an icon.
    }
  }
}

function versionParts(value) {
  return String(value || "")
    .split(/[^\d]+/)
    .filter(Boolean)
    .map((part) => Number(part));
}

function isMajorUpdate(current, available) {
  const from = versionParts(current);
  const to = versionParts(available);
  if (!from.length || !to.length) return false;
  if (to[0] > from[0]) return true;
  return to[0] === from[0] && (to[1] || 0) > (from[1] || 0);
}

function formatLastChecked() {
  if (!state.lastUpdatesCheck) return "Not yet";
  const sec = Math.max(0, Math.round((Date.now() - state.lastUpdatesCheck) / 1000));
  if (sec < 60) return "Just now";
  if (sec < 3600) return `${Math.floor(sec / 60)} min ago`;
  return `${Math.floor(sec / 3600)} h ago`;
}

function updateMatchesQuery(name, id, extra = "") {
  const q = state.updatesQuery.trim().toLowerCase();
  if (!q) return true;
  return `${name || ""} ${id || ""} ${extra || ""}`.toLowerCase().includes(q);
}

function pinnedIdSet() {
  return new Set(state.updatePins.map((pin) => String(pin.id || "").toLowerCase()));
}

function availableUpdates() {
  const pinned = pinnedIdSet();
  return state.updates.filter((pkg) => !pkg.excluded && !pinned.has(String(pkg.id || "").toLowerCase()));
}

function excludedUpdates() {
  const pinned = pinnedIdSet();
  return state.updates.filter((pkg) => pkg.excluded && !pinned.has(String(pkg.id || "").toLowerCase()));
}

function visibleAvailableUpdates() {
  return sortTableRows(
    availableUpdates().filter((pkg) => updateMatchesQuery(pkg.name, pkg.id)),
    "updates",
    {
      name: (pkg) => pkg.name || pkg.id,
      version: (pkg) => pkg.available_version || pkg.current_version || "",
    }
  );
}

function updateMenuHtml(id, items) {
  return `
    <div class="startup-menu-wrap">
      <button type="button" class="icon-btn" data-update-menu="1" title="More actions for this app, such as pin or exclude." aria-label="More actions">
        ${uiIcon("more")}
      </button>
      <div class="startup-menu">
        ${items
          .map(
            (item) =>
              `<button type="button" class="${item.danger ? "danger" : ""}" ${item.attrs} title="${escapeHtml(item.title || item.label)}">${uiIcon(item.icon || "list")}${escapeHtml(item.label)}</button>`
          )
          .join("")}
      </div>
    </div>`;
}

function updateStatusPill(id) {
  const status = state.updateRowStatus[id];
  if (!status) return "";
  const tone = status.status === "success"
    ? "pill-green"
    : status.status === "failed" || status.status === "stopped"
      ? "pill-red"
        : status.status === "restarting" || status.status === "verifying"
          ? "pill-warn"
          : status.status === "queued"
            ? "pill-muted"
            : "pill-blue";
  return `<span class="pill ${tone}" title="${escapeHtml(status.message)}">${escapeHtml(status.label)}</span>`;
}

function updateAppCell(name, id, extra = "") {
  return `
    <div class="update-app">
      ${updateAppIconHtml(name, id)}
      <div class="row-main">
        <div class="row-title">
          <span>${escapeHtml(name || id)}</span>
          ${extra}
          ${updateStatusPill(id)}
        </div>
        <div class="row-sub">${escapeHtml(id)}</div>
      </div>
    </div>`;
}

function updateNamesFor(ids) {
  const names = {};
  ids.forEach((id) => {
    const pkg = state.updates.find((item) => item.id === id);
    names[id] = pkg?.name || id;
  });
  return names;
}

function setUpdateRowStatus(id, status, message) {
  const label = status === "success"
    ? "Updated"
    : status === "failed"
      ? "Failed"
      : status === "stopped"
        ? "Stopped"
        : status === "queued"
          ? "Queued"
          : status === "restarting"
            ? "Restarting"
            : status === "downloading"
              ? "Downloading"
              : status === "installing"
                ? "Installing"
                : status === "verifying"
                  ? "Verifying"
                  : status === "looking"
                    ? "Looking up"
                    : "Updating";
  state.updateRowStatus[id] = { status, message, label };
  const row = document.querySelector(`.update-row[data-update-id="${CSS.escape(id)}"]`);
  const title = row?.querySelector(".row-title");
  if (!title) return;
  title.querySelectorAll(".pill").forEach((pill) => {
    if (["Updating", "Restarting", "Updated", "Failed", "Stopped", "Queued", "Downloading", "Installing", "Verifying", "Looking up"].includes(pill.textContent)) pill.remove();
  });
  title.insertAdjacentHTML("beforeend", updateStatusPill(id));
}

function updateVersionCell(pkg) {
  const major = isMajorUpdate(pkg.current_version, pkg.available_version);
  const label = `${pkg.current_version} → ${pkg.available_version}`;
  return `
    <div class="version-tag" title="Installed ${escapeHtml(pkg.current_version)}. Available ${escapeHtml(pkg.available_version)}.">
      <span class="version-from">${escapeHtml(pkg.current_version)}</span>
      <span class="version-arrow">&rarr;</span>
      <strong class="${major ? "major" : ""}">${escapeHtml(pkg.available_version)}</strong>
      ${major ? `<span class="pill pill-warn" title="This looks like a major version jump. Review it before updating.">Major</span>` : ""}
    </div>`;
}

function updateUpdatesChrome() {
  const activeCount = availableUpdates().length;
  const badge = document.getElementById("badge-updates");
  badge.textContent = activeCount;
  badge.classList.toggle("hidden", activeCount === 0);
  state.hubUpdates = activeCount;
  updateOverviewHub();

  const runBtn = document.getElementById("btn-run-updates");
  const runLabel = document.getElementById("run-updates-label");
  runBtn.disabled = activeCount === 0;
  if (runLabel) runLabel.textContent = activeCount > 0 ? `Update All (${activeCount})` : "Update All";

  const subtitle = document.getElementById("updates-subtitle");
  if (subtitle) {
    subtitle.textContent = `Powered by Windows Package Manager (winget) · Last checked: ${formatLastChecked()}`;
  }

  const counts = {
    available: availableUpdates().filter((pkg) => updateMatchesQuery(pkg.name, pkg.id)).length,
    pinned: state.updatePins.filter((pin) => updateMatchesQuery(pin.name, pin.id, pin.version)).length,
    excluded: excludedUpdates().filter((pkg) => updateMatchesQuery(pkg.name, pkg.id)).length,
  };
  document.querySelectorAll("#tab-updates .chip").forEach((chip) => {
    const key = chip.dataset.updatesFilter;
    chip.classList.toggle("active", key === state.updatesFilter);
    if (key === "available") chip.innerHTML = `${uiIcon("download")}<span>Available (${counts.available})</span>`;
    if (key === "pinned") chip.innerHTML = `${uiIcon("pin")}<span>Pinned (${counts.pinned})</span>`;
    if (key === "excluded") chip.innerHTML = `${uiIcon("ban")}<span>Excluded (${counts.excluded})</span>`;
  });

  const clearHistory = document.getElementById("btn-clear-history");
  if (clearHistory) clearHistory.classList.toggle("hidden", state.updatesFilter !== "history");

  const visibleIds = visibleAvailableUpdates().map((pkg) => pkg.id);
  state.selectedUpdateIds.forEach((id) => {
    if (!availableUpdates().some((pkg) => pkg.id === id)) state.selectedUpdateIds.delete(id);
  });
  const selectedVisible = visibleIds.filter((id) => state.selectedUpdateIds.has(id));
  const selectedCount = state.selectedUpdateIds.size;
  const showSelection = state.updatesFilter === "available" && selectedCount > 0;
  const bar = document.getElementById("updates-selection-bar");
  if (bar) bar.classList.toggle("hidden", !showSelection);
  const selectedLabel = document.getElementById("updates-selected-count");
  if (selectedLabel) selectedLabel.textContent = `${selectedCount} selected`;
  const selectedBtn = document.getElementById("btn-update-selected");
  if (selectedBtn) selectedBtn.innerHTML = `${uiIcon("download")}Update Selected (${selectedCount})`;

  const allVisibleSelected = visibleIds.length > 0 && selectedVisible.length === visibleIds.length;
  const someVisibleSelected = selectedVisible.length > 0 && !allVisibleSelected;
  ["updates-select-all", "updates-head-check"].forEach((id) => {
    const box = document.getElementById(id);
    if (!box) return;
    box.checked = allVisibleSelected;
    box.indeterminate = someVisibleSelected;
  });

  const head = document.getElementById("updates-table-head");
  if (head) {
    const showCheck = state.updatesFilter === "available";
    head.classList.toggle("no-check", !showCheck);
    const detailKey = state.updatesFilter === "history" ? "status" : "version";
    const detailLabel = state.updatesFilter === "history" ? "Status" : "Version";
    const detailTitle = state.updatesFilter === "history"
      ? "Sort by update result and time."
      : "Sort by version.";
    head.innerHTML = showCheck
      ? `<span title="Select or clear every visible update."><input type="checkbox" id="updates-head-check" aria-label="Select all visible updates" title="Select or clear every visible update." /></span>
         <span>${tableSortButton("updates", "name", `${uiIcon("list")}Application`, "Sort by application name.")}</span>
         <span>${tableSortButton("updates", detailKey, `${uiIcon("info")}${detailLabel}`, detailTitle)}</span>
         <span title="Update this app, or open more actions such as pin and exclude.">${uiIcon("wrench")}Actions</span>`
      : `<span>${tableSortButton("updates", "name", `${uiIcon("list")}Application`, "Sort by application name.")}</span>
         <span>${tableSortButton("updates", detailKey, `${uiIcon("info")}${detailLabel}`, detailTitle)}</span>
         <span title="Actions for this row, such as unpin, include, or retry.">${uiIcon("wrench")}Actions</span>`;
    const headCheck = document.getElementById("updates-head-check");
    if (headCheck) {
      headCheck.checked = allVisibleSelected;
      headCheck.indeterminate = someVisibleSelected;
    }
  }
}

function renderUpdates() {
  updateOverviewHub();
  const container = document.getElementById("updates-container");
  closeStartupMenus();
  updateUpdatesChrome();

  if (state.updatesFilter === "pinned") {
    const pins = sortTableRows(
      state.updatePins.filter((pin) => updateMatchesQuery(pin.name, pin.id, pin.version)),
      "updates",
      {
        name: (pin) => pin.name || pin.id,
        version: (pin) => pin.version || "",
      }
    );
    if (!pins.length) {
      container.innerHTML = `<div class="empty-state">${
        state.updatePins.length ? "No matching pinned apps." : "No pinned apps."
      }</div>`;
      return;
    }
    container.innerHTML = pins
      .map(
        (pin) => `
      <div class="update-row no-check">
        ${updateAppCell(pin.name || pin.id, pin.id)}
        <div class="version-tag">${escapeHtml(pin.version || "")}</div>
        <div class="update-actions">
          <button class="btn btn-secondary btn-sm" data-unpin="${escapeHtml(pin.id)}" title="Stop pinning ${escapeHtml(pin.name || pin.id)}. Future updates will show in Available again.">${uiIcon("pin")}Unpin</button>
        </div>
      </div>`
      )
      .join("");
    fillUpdateIcons();
    return;
  }

  if (state.updatesFilter === "excluded") {
    const rows = sortTableRows(
      excludedUpdates().filter((pkg) => updateMatchesQuery(pkg.name, pkg.id)),
      "updates",
      {
        name: (pkg) => pkg.name || pkg.id,
        version: (pkg) => pkg.available_version || pkg.current_version || "",
      }
    );
    if (!rows.length) {
      container.innerHTML = `<div class="empty-state">${
        excludedUpdates().length ? "No matching excluded apps." : "No excluded apps."
      }</div>`;
      return;
    }
    container.innerHTML = rows
      .map(
        (pkg) => `
      <div class="update-row no-check excluded">
        ${updateAppCell(pkg.name, pkg.id, `<span class="pill pill-muted" title="This app is skipped by Update All and weekly updates.">Excluded</span>`)}
        ${updateVersionCell(pkg)}
        <div class="update-actions">
          <button class="btn btn-secondary btn-sm" data-toggle-exclude="${escapeHtml(pkg.id)}" data-excluded="true" title="Include ${escapeHtml(pkg.name)} in future update scans and Update All.">${uiIcon("check")}Include</button>
          ${updateMenuHtml(pkg.id, [
            { label: "Pin", icon: "pin", title: "Keep this version and hide the update until you unpin it.", attrs: `data-pin="${escapeHtml(pkg.id)}"` },
            { label: "Include", icon: "check", title: "Include this app in future update scans and Update All.", attrs: `data-toggle-exclude="${escapeHtml(pkg.id)}" data-excluded="true"` },
          ])}
        </div>
      </div>`
      )
      .join("");
    fillUpdateIcons();
    return;
  }

  if (state.updatesFilter === "history") {
    const rows = sortTableRows(
      state.updateHistory
        .filter((entry) => updateMatchesQuery(entry.id, entry.id, `${entry.message} ${entry.time}`))
        .slice(0, 40),
      "updates",
      {
        name: (entry) => entry.id,
        status: (entry) => `${entry.status || ""} ${entry.time || ""}`,
      }
    );
    if (!rows.length) {
      container.innerHTML = `<div class="empty-state">${
        state.updateHistory.length ? "No matching history." : "No updates recorded yet."
      }</div>`;
      return;
    }
    container.innerHTML = rows
      .map(
        (entry) => `
      <div class="update-row no-check">
        ${updateAppCell(entry.id, entry.id, `
          <span class="pill ${entry.status === "success" ? "pill-green" : "pill-red"}" title="${entry.status === "success" ? "This update finished successfully." : "This update failed. You can retry it."}">${
            entry.status === "success" ? "Updated" : "Failed"
          }</span>
          ${entry.forced ? `<span class="pill pill-muted" title="This retry used Winget --force.">forced</span>` : ""}
        `)}
        <div class="version-tag" title="${escapeHtml(entry.message || entry.time)}">${escapeHtml(entry.time)}</div>
        <div class="update-actions">
          ${
            entry.status !== "success"
              ? `<button class="btn btn-secondary btn-sm" data-force-retry-hist="${escapeHtml(entry.id)}" title="Retry this failed update with Winget --force.">${uiIcon("refresh")}Retry</button>`
              : ""
          }
        </div>
      </div>`
      )
      .join("");
    fillUpdateIcons();
    return;
  }

  const rows = visibleAvailableUpdates();
  if (!rows.length) {
    container.innerHTML = `<div class="empty-state">${
      availableUpdates().length
        ? "No matching apps."
        : state.updates.length
          ? "No available updates in this view."
          : "All winget apps are up to date."
    }</div>`;
    return;
  }

  container.innerHTML = rows
    .map((pkg) => {
      const selected = state.selectedUpdateIds.has(pkg.id);
      return `
    <div class="update-row ${selected ? "selected" : ""}" data-update-id="${escapeHtml(pkg.id)}">
      <span><input type="checkbox" data-update-select="${escapeHtml(pkg.id)}" ${selected ? "checked" : ""} aria-label="Select ${escapeHtml(pkg.name)}" title="Select ${escapeHtml(pkg.name)} so you can update it with the other checked apps." /></span>
      ${updateAppCell(pkg.name, pkg.id)}
      ${updateVersionCell(pkg)}
      <div class="update-actions">
        ${updateQueueButton(pkg)}
        ${updateMenuHtml(pkg.id, [
          { label: "Pin", icon: "pin", title: "Keep this version and hide the update until you unpin it.", attrs: `data-pin="${escapeHtml(pkg.id)}"` },
          { label: "Exclude", icon: "ban", title: "Skip this app in Update All and weekly updates until you include it again.", attrs: `data-toggle-exclude="${escapeHtml(pkg.id)}" data-excluded="false"` },
        ])}
      </div>
    </div>`;
    })
    .join("");
  fillUpdateIcons();
}

let updatesScanning = false;
let cleanerLoading = false;
let startupLoading = false;
let scheduleLoading = false;
let scheduleSaving = false;
let scheduleSaveQueued = false;
let scheduleEpoch = 0;
let settingsSaving = false;
let diskHealthLoading = false;
let toolsLoaded = false;

async function scanUpdates(options = {}) {
  const fromPump = options && options.fromPump === true;
  if (updatesScanning || state.updatesRunning) return;
  if (state.updatePumping && !fromPump) return;
  updatesScanning = true;
  const btn = document.getElementById("btn-scan-updates");
  const container = document.getElementById("updates-container");
  btn.disabled = true;
  const scanLabel = document.getElementById("scan-updates-label");
  if (scanLabel) scanLabel.innerHTML = spinnerHtml();
  container.innerHTML = loadingPanelHtml("update", 6);
  try {
    state.updates = await invoke("scan_updates");
    state.lastUpdatesCheck = Date.now();
    state.selectedUpdateIds.clear();
    renderUpdates();
  } catch (err) {
    container.innerHTML = `<div class="empty-state">Error scanning winget: ${escapeHtml(err)}</div>`;
    showToast(`Winget scan failed: ${err}`, "error");
  } finally {
    btn.disabled = !!state.updatePumping;
    if (scanLabel) scanLabel.textContent = "Check for Updates";
    updatesScanning = false;
    loadPinsAndHistory();
  }
}

function renderUpdateErrors(failedList) {
  const box = document.getElementById("update-errors-box");
  const list = document.getElementById("update-errors-list");
  if (!failedList || failedList.length === 0) {
    box.classList.add("hidden");
    list.innerHTML = "";
    return;
  }

  box.classList.remove("hidden");
  list.innerHTML = failedList
    .map(
      ([id, msg]) => `
    <div class="error-row">
      <div class="row-main">
        <div class="row-title">${escapeHtml(id)}</div>
        <div class="error-msg">${escapeHtml(msg)}</div>
      </div>
      <button class="btn btn-subtle btn-sm" data-force-retry="${escapeHtml(id)}" title="Retry this failed update with Winget --force.">${uiIcon("refresh")}Retry with --force</button>
    </div>`
    )
    .join("");

  list.querySelectorAll("[data-force-retry]").forEach((btn) => {
    btn.addEventListener("click", () => enqueueUpdates([btn.dataset.forceRetry], true));
  });
}

document.getElementById("btn-dismiss-errors").addEventListener("click", () => {
  renderUpdateErrors([]);
});

function updateStatusBusy(status) {
  return ["running", "restarting", "looking", "downloading", "verifying", "installing"].includes(status);
}

function updateQueueButton(pkg) {
  const queued = state.updateQueue.some((item) => item.id === pkg.id);
  const status = state.updateRowStatus[pkg.id]?.status;
  const busy = updateStatusBusy(status) || status === "success";
  if (queued) {
    return `<button class="btn btn-ghost btn-sm" data-unqueue-update="${escapeHtml(pkg.id)}" title="Remove ${escapeHtml(pkg.name)} from the update queue.">${uiIcon("close")}Remove</button>`;
  }
  return `<button class="btn btn-secondary btn-sm" data-update-one="${escapeHtml(pkg.id)}" ${busy ? "disabled" : ""} title="Add ${escapeHtml(pkg.name)} to the update queue.">${uiIcon("download")}Update</button>`;
}

function refreshUpdateQueueCount() {
  const count = document.getElementById("update-progress-count");
  if (!count) return;
  const waiting = state.updateQueue.length;
  const running = state.updatesRunning ? 1 : 0;
  const total = state.updateQueueDone + running + waiting;
  const current = Math.min(total, state.updateQueueDone + running);
  count.textContent = total ? `${current} / ${total}` : "0 / 0";
}

function enqueueUpdates(ids, force = false) {
  if (state.updateStopRequested) return 0;
  let added = 0;
  ids.forEach((id) => {
    if (!id || state.updateQueue.some((item) => item.id === id)) return;
    const status = state.updateRowStatus[id]?.status;
    if (updateStatusBusy(status) || status === "success") return;
    const name = updateNamesFor([id])[id];
    state.updateQueue.push({ id, force: !!force });
    setUpdateRowStatus(id, "queued", `Queued ${name}`);
    added += 1;
  });
  if (!added && !state.updatePumping) return 0;
  refreshUpdateQueueCount();
  renderUpdates();
  pumpUpdateQueue();
  return added;
}

async function pumpUpdateQueue() {
  if (state.updatePumping) return;
  state.updatePumping = true;
  state.updateStopRequested = false;
  state.updateQueueDone = 0;
  while (state.updateQueue.length && !state.updateStopRequested) {
    const next = state.updateQueue.shift();
    refreshUpdateQueueCount();
    renderUpdates();
    await runWingetUpgrades([next.id], next.force, { queued: true });
    if (state.updateStopRequested) break;
    state.updateQueueDone += 1;
    refreshUpdateQueueCount();
  }
  const stopped = state.updateStopRequested;
  if (stopped) {
    state.updateQueue.forEach((item) => {
      setUpdateRowStatus(item.id, "stopped", "Left in the queue when updates were stopped.");
    });
    state.updateQueue = [];
  } else if (state.updateQueueDone > 0) {
    showToast(`Updates finished: ${state.updateQueueDone} app(s) processed.`, "success");
  }
  state.updateStopRequested = false;
  state.updateQueueDone = 0;
  document.getElementById("update-progress-box")?.classList.add("hidden");
  document.getElementById("btn-stop-updates")?.classList.add("hidden");
  document.getElementById("update-progress-bar")?.classList.remove("indeterminate");
  refreshUpdateQueueCount();
  await scanUpdates({ fromPump: true });
  state.updatePumping = false;
  if (state.updateQueue.length) {
    pumpUpdateQueue();
    return;
  }
  renderUpdates();
}

async function runWingetUpgrades(ids, force = false, options = {}) {
  if (!ids.length) return;
  if (!options.queued) {
    if (state.updatesRunning || state.updatePumping) return;
    const prompt = force
      ? `Force install ${ids.length} app update(s) now?`
      : `Install ${ids.length} app update(s) now?`;
    if (!(await askConfirm(prompt, {
      title: force ? "Force install updates?" : "Install updates?",
      confirmLabel: force ? "Force Install" : "Install",
    }))) return;
  }
  if (state.updatesRunning) return;
  const box = document.getElementById("update-progress-box");
  const text = document.getElementById("update-progress-text");
  const count = document.getElementById("update-progress-count");
  const bar = document.getElementById("update-progress-bar");
  const runBtn = document.getElementById("btn-run-updates");
  const scanBtn = document.getElementById("btn-scan-updates");
  const names = updateNamesFor(ids);
  const stopBtn = document.getElementById("btn-stop-updates");

  state.updatesRunning = true;
  ids.forEach((id) => setUpdateRowStatus(id, "running", `Waiting to update ${names[id]}`));
  renderUpdates();
  box.classList.remove("hidden");
  stopBtn?.classList.remove("hidden");
  if (stopBtn) stopBtn.disabled = false;
  scanBtn.disabled = true;
  text.textContent = force
    ? `Force updating ${names[ids[0]]}...`
    : `Updating ${names[ids[0]]}...`;
  const detail = document.getElementById("update-progress-detail");
  const steps = document.getElementById("update-progress-steps");
  if (detail) detail.textContent = "Starting Winget...";
  if (steps) steps.innerHTML = "";
  refreshUpdateQueueCount();
  bar.classList.add("indeterminate");
  bar.style.width = "35%";

  try {
    const summary = await invoke("run_updates", { ids, force, names });
    const ok = summary.succeeded.length;
    const fail = summary.failed.length;
    renderUpdateErrors(summary.failed);
    if (summary.stopped) {
      state.updateStopRequested = true;
      text.textContent = `Updates stopped. ${ok} succeeded${fail > 0 ? `, ${fail} failed` : ""}.`;
      showToast(text.textContent, "error");
    } else if (!options.queued) {
      text.textContent = `Updates finished: ${ok} succeeded${fail > 0 ? `, ${fail} failed` : ""}`;
      bar.style.width = "100%";
      showToast(text.textContent, fail > 0 ? "error" : "success");
    }
    state.updatesRunning = false;
    if (!options.queued) await scanUpdates();
  } catch (err) {
    ids.forEach((id) => setUpdateRowStatus(id, "failed", String(err)));
    showToast(`Update error: ${err}`, "error");
  } finally {
    state.updatesRunning = false;
    if (!state.updatePumping) {
      box.classList.add("hidden");
      stopBtn?.classList.add("hidden");
      bar.classList.remove("indeterminate");
    }
    scanBtn.disabled = !!state.updatePumping;
    updateUpdatesChrome();
  }
}

document.getElementById("btn-stop-updates")?.addEventListener("click", async () => {
  const stopBtn = document.getElementById("btn-stop-updates");
  const text = document.getElementById("update-progress-text");
  if (stopBtn) stopBtn.disabled = true;
  if (text) text.textContent = "Stopping the update...";
  state.updateStopRequested = true;
  try {
    await invoke("stop_updates");
  } catch (err) {
    showToast(String(err), "error");
  }
});

document.getElementById("btn-scan-updates").addEventListener("click", scanUpdates);
document.getElementById("btn-run-updates").addEventListener("click", async () => {
  const ids = availableUpdates()
    .map((u) => u.id)
    .filter((id) => {
      if (state.updateQueue.some((item) => item.id === id)) return false;
      const status = state.updateRowStatus[id]?.status;
      return !updateStatusBusy(status) && status !== "success";
    });
  if (!ids.length) return;
  if (!(await askConfirm(`Add ${ids.length} app update(s) to the queue?`, {
    title: "Queue updates?",
    confirmLabel: "Add to queue",
  }))) return;
  enqueueUpdates(ids);
});

document.querySelectorAll("#tab-updates .chip").forEach((chip) => {
  chip.addEventListener("click", () => {
    const next = chip.dataset.updatesFilter;
    if (next === "history" && tableSort.updates.key === "version") tableSort.updates.key = "status";
    if (next !== "history" && tableSort.updates.key === "status") tableSort.updates.key = "version";
    state.updatesFilter = next;
    renderUpdates();
  });
});

document.getElementById("updates-search").addEventListener("input", (e) => {
  state.updatesQuery = e.target.value;
  renderUpdates();
});

document.getElementById("btn-update-selected").addEventListener("click", async () => {
  const ids = [...state.selectedUpdateIds];
  if (!ids.length) return;
  if (!(await askConfirm(`Add ${ids.length} selected update(s) to the queue?`, {
    title: "Queue selected updates?",
    confirmLabel: "Add to queue",
  }))) return;
  enqueueUpdates(ids);
});

document.getElementById("btn-clear-selection").addEventListener("click", () => {
  state.selectedUpdateIds.clear();
  renderUpdates();
});

function setVisibleUpdateSelection(checked) {
  visibleAvailableUpdates().forEach((pkg) => {
    if (checked) state.selectedUpdateIds.add(pkg.id);
    else state.selectedUpdateIds.delete(pkg.id);
  });
  renderUpdates();
}

document.getElementById("tab-updates").addEventListener("change", (e) => {
  const target = e.target;
  if (!(target instanceof HTMLInputElement) || target.type !== "checkbox") return;
  if (target.id === "updates-select-all" || target.id === "updates-head-check") {
    setVisibleUpdateSelection(target.checked);
    return;
  }
  const id = target.dataset.updateSelect;
  if (!id) return;
  if (target.checked) state.selectedUpdateIds.add(id);
  else state.selectedUpdateIds.delete(id);
  renderUpdates();
});

listen("update-progress", (event) => {
  const p = event.payload;
  const name = p.name || p.id;
  const status = p.phase || p.status || "running";
  document.getElementById("update-progress-text").textContent = p.message || `${name}: updating`;
  const detail = document.getElementById("update-progress-detail");
  if (detail) detail.textContent = p.detail || "";
  const steps = document.getElementById("update-progress-steps");
  if (steps) {
    const items = Array.isArray(p.steps) ? p.steps : [];
    steps.innerHTML = items.map((step) => `<li>${escapeHtml(step)}</li>`).join("");
  }
  refreshUpdateQueueCount();
  const done = p.status === "success" || p.status === "failed" || p.status === "stopped";
  const download = Number.isFinite(p.percent) ? p.percent : null;
  const waiting = state.updateQueue.length;
  const running = state.updatesRunning ? 1 : 0;
  const total = Math.max(1, state.updateQueueDone + running + waiting);
  const base = state.updateQueueDone;
  const bar = document.getElementById("update-progress-bar");
  if (bar) {
    if (!done && download == null) {
      bar.classList.add("indeterminate");
      bar.style.width = "35%";
    } else {
      bar.classList.remove("indeterminate");
      const extra = download == null || done ? (done ? 1 : 0) : download / 100;
      const pct = Math.round(((base + extra) / total) * 100);
      bar.style.width = `${Math.max(0, Math.min(100, pct))}%`;
    }
  }
  if (p.id) {
    const rowMessage = p.detail ? `${p.message || `Updating ${name}`}. ${p.detail}` : (p.message || `Updating ${name}`);
    setUpdateRowStatus(p.id, done ? p.status : status, rowMessage);
  }
});

// ================= CLEANER =================
const CLEANER_CATALOG = [
  {
    id: "user_temp",
    name: "User Temp Files",
    description: "Temporary files created by apps in %TEMP%",
    default_selected: true,
  },
  {
    id: "recycle_bin",
    name: "Recycle Bin",
    description: "Files waiting in the Windows Recycle Bin",
    default_selected: true,
  },
  {
    id: "shader_cache",
    name: "GPU & DirectX Shader Caches",
    description: "Rebuilt automatically by games (DirectX, NVIDIA, AMD)",
    default_selected: true,
    pill: { text: "May cause brief game stutter", tone: "pill-warn" },
  },
  {
    id: "windows_temp",
    name: "Windows System Temp",
    description: "Temporary files in C:\\Windows\\Temp",
    default_selected: false,
    pill: { text: "Admin", tone: "pill-muted" },
  },
  {
    id: "windows_update",
    name: "Windows Update Download Cache",
    description: "Old installer files in SoftwareDistribution\\Download",
    default_selected: false,
  },
  {
    id: "dev_caches",
    name: "Developer Package Caches",
    description: "npm, pip, and Cargo registry download caches",
    default_selected: false,
  },
  {
    id: "delivery_optimization",
    name: "Delivery Optimization Cache",
    description: "Windows Update peer-download cache. Rebuilt as needed.",
    default_selected: false,
    pill: { text: "Admin", tone: "pill-muted" },
  },
  {
    id: "windows_old",
    name: "Previous Windows Install",
    description: "Windows.old from the last upgrade. You cannot roll back afterward.",
    default_selected: false,
    pill: { text: "Admin · no rollback", tone: "pill-warn" },
  },
];

const CLEANER_COLORS = {
  user_temp: "var(--clean-user-temp)",
  recycle_bin: "var(--clean-recycle)",
  shader_cache: "var(--clean-shader)",
  windows_temp: "var(--clean-windows-temp)",
  windows_update: "var(--clean-windows-update)",
  dev_caches: "var(--clean-dev)",
  delivery_optimization: "var(--clean-windows-update)",
  windows_old: "var(--clean-windows-temp)",
};

function cleanerCatalogItem(id) {
  return CLEANER_CATALOG.find((cat) => cat.id === id) || {};
}

function cleanerIsLoading() {
  return state.cleanupCategories.some((cat) => cat.loading);
}

function cleanerIconHtml(id) {
  const icons = {
    user_temp: "folder",
    recycle_bin: "recycle",
    shader_cache: "gpu",
    windows_temp: "monitor",
    windows_update: "windows",
    dev_caches: "code",
    delivery_optimization: "cloud_download",
    windows_old: "history",
  };
  return `<span class="clean-icon">${uiIcon(icons[id] || "monitor")}</span>`;
}

function cleanerRevealPath(cat) {
  return (cat.paths || []).find((path) => /^[a-zA-Z]:[\\/]/.test(path) || String(path).startsWith("\\\\")) || "";
}

function cleanerTotals() {
  let selectedBytes = 0;
  let selectedFiles = 0;
  let totalBytes = 0;
  for (const cat of state.cleanupCategories) {
    const bytes = Number(cat.bytes || 0);
    totalBytes += bytes;
    if (state.selectedCleanupIds.has(cat.id)) {
      selectedBytes += bytes;
      selectedFiles += Number(cat.file_count || 0);
    }
  }
  return { selectedBytes, selectedFiles, totalBytes };
}

function setCleanerSegWidth(el, value) {
  el.style.width = `${value}%`;
  el.dataset.width = String(value);
  el.classList.toggle("is-empty", value < 0.05);
}

function animateCleanerWidth(el, toPct) {
  if (!el) return;
  const target = Math.max(0, Math.min(100, Number(toPct) || 0));
  const from = Number.parseFloat(el.dataset.width || el.style.width || "0") || 0;
  if (Math.abs(from - target) < 0.05) {
    setCleanerSegWidth(el, target);
    return;
  }
  const token = String((Number(el.dataset.anim || 0) + 1));
  el.dataset.anim = token;
  el.classList.remove("is-empty");
  const start = performance.now();
  const duration = 280;
  const tick = (now) => {
    if (el.dataset.anim !== token) return;
    const t = Math.min(1, (now - start) / duration);
    const eased = 1 - (1 - t) * (1 - t);
    const value = from + (target - from) * eased;
    setCleanerSegWidth(el, t < 1 ? value : target);
    if (t < 1) requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}

function syncCleanerStack(stack, totalBytes, unselectedBytes) {
  if (!stack) return;
  const desired = state.cleanupCategories
    .filter((cat) => Number(cat.bytes || 0) > 0 && state.selectedCleanupIds.has(cat.id))
    .map((cat) => ({
      id: cat.id,
      pct: totalBytes > 0 ? (Number(cat.bytes) / totalBytes) * 100 : 0,
      color: CLEANER_COLORS[cat.id] || "var(--accent)",
    }));
  if (unselectedBytes > 0 && totalBytes > 0) {
    desired.push({
      id: "unselected",
      pct: (unselectedBytes / totalBytes) * 100,
      color: "var(--clean-unselected)",
    });
  }

  const existing = new Map(
    [...stack.querySelectorAll("[data-stack-id]")].map((el) => [el.dataset.stackId, el])
  );

  existing.forEach((el, id) => {
    if (desired.some((item) => item.id === id)) return;
    el.dataset.leaving = "1";
    animateCleanerWidth(el, 0);
    const started = performance.now();
    const finish = () => {
      if (el.dataset.leaving !== "1") return;
      if ((Number.parseFloat(el.dataset.width || "0") || 0) < 0.05 || performance.now() - started > 400) {
        el.remove();
        return;
      }
      requestAnimationFrame(finish);
    };
    requestAnimationFrame(finish);
  });

  desired.forEach((item) => {
    let el = existing.get(item.id);
    if (!el) {
      el = document.createElement("span");
      el.className = "cleaner-stack-seg";
      el.dataset.stackId = item.id;
      el.dataset.width = "0";
      el.style.width = "0%";
      el.classList.add("is-empty");
      stack.appendChild(el);
    } else if (el.querySelector(".cleaner-stack-fill")) {
      el.textContent = "";
    }
    delete el.dataset.leaving;
    el.style.backgroundColor = item.color;
    if (item.id === "unselected") {
      el.title = "Space found in categories that are not selected.";
    } else {
      const meta = cleanerCatalogItem(item.id);
      el.title = `${meta.name || item.id}: ${meta.description || "Selected cleaner category."}`;
    }
    animateCleanerWidth(el, item.pct);
  });

  const order = [];
  state.cleanupCategories.forEach((cat) => {
    if (Number(cat.bytes || 0) <= 0) return;
    const el = stack.querySelector(`[data-stack-id="${cat.id}"]`);
    if (!el) return;
    if (state.selectedCleanupIds.has(cat.id) || el.dataset.leaving === "1") order.push(el);
  });
  const unselected = stack.querySelector('[data-stack-id="unselected"]');
  if (unselected && (desired.some((item) => item.id === "unselected") || unselected.dataset.leaving === "1")) {
    order.push(unselected);
  }

  order.forEach((el) => stack.appendChild(el));
}

function updateCleanerSummary() {
  const runBtn = document.getElementById("btn-run-cleaner");
  const runLabel = document.getElementById("run-cleaner-label");
  const stack = document.getElementById("cleaner-stack");
  const legend = document.getElementById("cleaner-legend");
  if (cleanerIsLoading() || state.cleanupCategories.length === 0) {
    document.getElementById("cleaner-selected-size").innerHTML = `<span class="loading-inline">${spinnerHtml()}${phantomHtml("110px")}</span>`;
    document.getElementById("cleaner-selected-files").innerHTML = phantomHtml("220px");
    if (runLabel) runLabel.textContent = "Clean Selected";
    runBtn.disabled = true;
    if (stack) stack.innerHTML = "";
    if (legend) legend.innerHTML = `${phantomHtml("140px")}${phantomHtml("120px")}`;
    return;
  }

  const { selectedBytes, selectedFiles, totalBytes } = cleanerTotals();
  document.getElementById("cleaner-selected-size").textContent = formatBytes(selectedBytes);
  document.getElementById("cleaner-selected-files").textContent =
    `selected to clean (${selectedFiles.toLocaleString()} files) · ${formatBytes(totalBytes)} total found`;
  if (runLabel) runLabel.textContent = selectedBytes > 0 ? `Clean ${formatBytes(selectedBytes)}` : "Clean Selected";
  runBtn.disabled = state.selectedCleanupIds.size === 0 || selectedFiles === 0;

  const selected = state.cleanupCategories.filter((cat) => state.selectedCleanupIds.has(cat.id) && cat.bytes > 0);
  const unselectedBytes = Math.max(0, totalBytes - selectedBytes);
  syncCleanerStack(stack, totalBytes, unselectedBytes);
  if (legend) {
    const items = selected.map(
      (cat) =>
        `<span title="${escapeHtml(cat.description || cat.name)}"><span class="cleaner-dot" style="background:${CLEANER_COLORS[cat.id] || "var(--accent)"}"></span>${escapeHtml(cat.name)} (${formatBytes(cat.bytes)})</span>`
    );
    if (unselectedBytes > 0) {
      items.push(`<span title="Space found in categories that are not selected."><span class="cleaner-dot" style="background:var(--clean-unselected)"></span>Unselected (${formatBytes(unselectedBytes)})</span>`);
    }
    legend.innerHTML = items.join("") || `<span class="muted">Nothing selected</span>`;
  }
}

function renderCleaner() {
  const list = document.getElementById("cleaner-list");
  const rows = state.cleanupCategories.length ? state.cleanupCategories : CLEANER_CATALOG;
  const totalBytes = rows.reduce((sum, cat) => sum + Number(cat.bytes || 0), 0);
  list.innerHTML = rows
    .map((cat) => {
      const meta = cleanerCatalogItem(cat.id);
      const selected = state.selectedCleanupIds.has(cat.id) || (!state.cleanupCategories.length && cat.default_selected);
      const loading = cat.loading || cat.bytes == null;
      const size = loading ? phantomHtml("52px") : formatBytes(cat.bytes);
      const files = loading ? phantomHtml("64px") : `${Number(cat.file_count || 0).toLocaleString()} files`;
      const pct = !loading && totalBytes > 0 ? Math.max(2, Math.round((Number(cat.bytes || 0) / totalBytes) * 100)) : 0;
      const pill = meta.pill ? `<span class="pill ${meta.pill.tone}" title="${escapeHtml(meta.pill.text)}">${escapeHtml(meta.pill.text)}</span>` : "";
      const reveal = !loading ? cleanerRevealPath(cat) : "";
      return `
        <div class="card clean-card${selected ? " selected" : ""}" data-clean-card="${escapeHtml(cat.id)}" title="${escapeHtml(cat.description || cat.name)}">
          <div class="clean-card-main">
            <input type="checkbox" data-clean-id="${escapeHtml(cat.id)}" ${selected ? "checked" : ""} ${loading ? "disabled" : ""} title="${selected ? `Uncheck to skip ${escapeHtml(cat.name)}.` : `Check to include ${escapeHtml(cat.name)} in the next clean.`}" />
            ${cleanerIconHtml(cat.id)}
            <div class="clean-info">
              <div class="clean-top">
                <strong title="${escapeHtml(cat.name)}">${escapeHtml(cat.name)}</strong>
                <span class="clean-size" title="How much space this category is using.">${loading ? size : escapeHtml(size)}</span>
              </div>
              <div class="clean-desc" title="${escapeHtml(cat.description)}">${escapeHtml(cat.description)} · ${loading ? files : escapeHtml(files)}</div>
              <div class="clean-meta">
                <div>${pill}</div>
                ${
                  reveal
                    ? `<button type="button" class="icon-btn" data-reveal="${escapeHtml(reveal)}" title="Open this folder in File Explorer." aria-label="Open folder">${uiIcon("folder")}</button>`
                    : ""
                }
              </div>
            </div>
          </div>
          <div class="progress-track clean-bar" title="Share of the scanned cleaner space used by ${escapeHtml(cat.name)}."><div class="progress-fill" data-pct="${pct}" data-width="0" style="width:0%;--clean-bar:${CLEANER_COLORS[cat.id] || "var(--accent)"}"></div></div>
        </div>`;
    })
    .join("");

  list.querySelectorAll("[data-clean-id]").forEach((cb) => {
    cb.addEventListener("change", () => {
      if (cb.checked) state.selectedCleanupIds.add(cb.dataset.cleanId);
      else state.selectedCleanupIds.delete(cb.dataset.cleanId);
      refreshCleanerSelection();
    });
  });

  list.querySelectorAll("[data-clean-card]").forEach((card) => {
    const fill = card.querySelector(".clean-bar .progress-fill");
    const selected = state.selectedCleanupIds.has(card.dataset.cleanCard);
    const pct = Number(fill?.dataset.pct || 0);
    animateCleanerWidth(fill, selected ? pct : 0);
  });

  updateCleanerSummary();
}

function refreshCleanerSelection() {
  document.querySelectorAll("[data-clean-card]").forEach((card) => {
    const selected = state.selectedCleanupIds.has(card.dataset.cleanCard);
    card.classList.toggle("selected", selected);
    const box = card.querySelector("[data-clean-id]");
    if (box) box.checked = selected;
    const fill = card.querySelector(".clean-bar .progress-fill");
    const pct = Number(fill?.dataset.pct || 0);
    const target = selected ? pct : 0;
    const current = Number.parseFloat(fill?.dataset.width || fill?.style.width || "0") || 0;
    if (Math.abs(current - target) >= 0.05) animateCleanerWidth(fill, target);
  });
  updateCleanerSummary();
}

function setCleanerSelection(ids) {
  if (cleanerIsLoading()) return;
  state.selectedCleanupIds = new Set(ids);
  refreshCleanerSelection();
}

async function loadCleaner() {
  if (cleanerLoading) return;
  cleanerLoading = true;
  const btn = document.getElementById("btn-scan-cleaner");
  const scanLabel = document.getElementById("scan-cleaner-label");
  btn.disabled = true;
  if (scanLabel) scanLabel.innerHTML = spinnerHtml();
  if (state.selectedCleanupIds.size === 0) {
    CLEANER_CATALOG.filter((cat) => cat.default_selected).forEach((cat) => state.selectedCleanupIds.add(cat.id));
  }
  state.cleanupCategories = CLEANER_CATALOG.map((cat) => ({
    ...cat,
    bytes: null,
    file_count: null,
    paths: [],
    loading: true,
  }));
  renderCleaner();
  try {
    const cats = await invoke("scan_cleanup");
    state.cleanupCategories = cats.map((cat) => ({ ...cat, loading: false }));
    renderCleaner();
  } catch (err) {
    state.cleanupCategories = CLEANER_CATALOG.map((cat) => ({
      ...cat,
      bytes: 0,
      file_count: 0,
      paths: [],
      loading: false,
    }));
    renderCleaner();
    showToast(`Cleanup scan failed: ${err}`, "error");
  } finally {
    cleanerLoading = false;
    btn.disabled = false;
    if (scanLabel) scanLabel.textContent = "Rescan";
  }
}

document.getElementById("btn-scan-cleaner").addEventListener("click", loadCleaner);
document.getElementById("btn-cleaner-defaults").addEventListener("click", () => {
  setCleanerSelection(CLEANER_CATALOG.filter((cat) => cat.default_selected).map((cat) => cat.id));
});
document.getElementById("btn-cleaner-all").addEventListener("click", () => {
  setCleanerSelection(CLEANER_CATALOG.map((cat) => cat.id));
});
document.getElementById("btn-cleaner-clear").addEventListener("click", () => {
  setCleanerSelection([]);
});
document.getElementById("cleaner-list").addEventListener("click", (e) => {
  if (e.target.closest("input, button")) return;
  const card = e.target.closest("[data-clean-card]");
  if (!card || cleanerIsLoading()) return;
  const id = card.dataset.cleanCard;
  if (state.selectedCleanupIds.has(id)) state.selectedCleanupIds.delete(id);
  else state.selectedCleanupIds.add(id);
  refreshCleanerSelection();
});
document.getElementById("btn-run-cleaner").addEventListener("click", async () => {
  const btn = document.getElementById("btn-run-cleaner");
  const ids = Array.from(state.selectedCleanupIds);
  if (!ids.length) return;
  const rollbackWarning = ids.includes("windows_old")
    ? " Removing Windows.old means you cannot roll back to the previous Windows version."
    : "";
  if (!(await askConfirm(`This permanently deletes the selected temp files and caches. They will not go to the Recycle Bin.${rollbackWarning}`, {
    title: "Clean selected items?",
    confirmLabel: "Clean",
    tone: "danger",
  }))) {
    return;
  }
  btn.disabled = true;
  const runLabel = document.getElementById("run-cleaner-label");
  if (runLabel) runLabel.textContent = "Cleaning...";
  try {
    const res = await invoke("run_cleanup", { categoryIds: ids });
    const scheduled = Number(res.files_scheduled || 0);
    const skipped = Number(res.files_skipped || 0);
    let detail = `${res.files_deleted} files removed`;
    if (scheduled > 0) {
      detail += `, ${scheduled} in use and queued for the next restart`;
    }
    if (skipped > 0) {
      detail += `, ${skipped} locked/skipped`;
    }
    showToast(`Freed ${formatBytes(res.bytes_freed)} (${detail})`, "success");
    res.notes?.forEach((note) => showToast(note, "error"));
    await loadCleaner();
    loadHealth();
  } catch (err) {
    showToast(`Cleanup failed: ${err}`, "error");
  } finally {
    updateCleanerSummary();
  }
});

// ================= ACTIVITY TIMELINE =================
const LOG_KINDS = {
  maintenance: { label: "Maintenance", pill: "pill-blue" },
  cleanup: { label: "Cleanup", pill: "pill-muted" },
  updates: { label: "Updates", pill: "pill-green" },
  security: { label: "Security", pill: "pill-warn" },
  watchdog: { label: "Watchdog", pill: "pill-warn" },
  system: { label: "System", pill: "pill-muted" },
};

function logKindFor(message) {
  const lower = message.toLowerCase();
  if (lower.startsWith("watchdog:")) return "watchdog";
  if (
    lower.startsWith("=== ") ||
    lower.startsWith("scheduled maintenance") ||
    lower.startsWith("weekly scheduled") ||
    lower.startsWith("run maintenance")
  ) {
    return "maintenance";
  }
  if (lower.startsWith("winget")) return "updates";
  if (lower.includes("defender") || lower.includes("firewall") || lower.includes("bitlocker")) return "security";
  if (
    lower.startsWith("cleanup") ||
    lower.startsWith("sent to recycle bin") ||
    lower.startsWith("duplicate scan")
  ) {
    return "cleanup";
  }
  return "system";
}

function renderLogRow(entry) {
  const meta = LOG_KINDS[entry.kind] || LOG_KINDS.system;
  const when = formatLogWhen(entry.stamp);
  return `<div class="maint-log-row">
        <span class="pill ${meta.pill}" title="${escapeHtml(meta.label)} activity.">${meta.label}</span>
        <span class="maint-log-text" title="${escapeHtml(entry.message)}">${escapeHtml(entry.message)}</span>
        <span class="maint-log-time" title="${escapeHtml(when)}">${escapeHtml(when)}</span>
      </div>`;
}

async function loadActivity() {
  try {
    state.activityLogs = await invoke("get_activity_logs");
  } catch (err) {
    state.activityLogs = state.activityLogs || [];
  }
  renderRecentActivity();
  renderScheduleLog();
}

function renderRecentActivity() {
  const box = document.getElementById("recent-activity");
  if (!box) return;
  if (!state.activityLogs) {
    box.innerHTML = `<div class="maint-log-empty">${spinnerHtml()}</div>`;
    return;
  }
  const entries = [...state.activityLogs].reverse().slice(0, 6).map(parseLogLine);
  box.innerHTML = entries.length
    ? entries.map(renderLogRow).join("")
    : `<div class="maint-log-empty">No activity yet. Cleanups, updates, and scans will show up here.</div>`;
}

// ================= DUPLICATE FILES =================
const dupState = { groups: [], selected: new Set(), scanning: false, minMb: 10 };

function dupSelectedBytes() {
  let bytes = 0;
  for (const group of dupState.groups) {
    for (const file of group.files) {
      if (dupState.selected.has(file.path)) bytes += file.size;
    }
  }
  return bytes;
}

function dupTotalWasted() {
  return dupState.groups.reduce((sum, group) => sum + group.wasted, 0);
}

function updateDupActions() {
  const count = dupState.selected.size;
  document.getElementById("dup-selected-count").textContent = `${count} selected, ${formatBytes(dupSelectedBytes())}`;
  document.getElementById("btn-dup-recycle").disabled = count === 0;
  document.getElementById("btn-dup-clear").disabled = count === 0;
  document.getElementById("btn-dup-extras").disabled = dupState.groups.length === 0;
}

function renderDuplicates() {
  document.getElementById("dup-groups").innerHTML = dupState.groups
    .map(
      (group) => `
        <div class="dup-group">
          <div class="dup-group-head">
            <strong>${formatBytes(group.size)} × ${group.files.length} copies</strong>
            <span class="muted">${formatBytes(group.wasted)} reclaimable</span>
          </div>
          ${group.files
            .map(
              (file, index) => `
            <label class="dup-file">
              <input type="checkbox" data-dup-path="${escapeHtml(file.path)}" ${dupState.selected.has(file.path) ? "checked" : ""} />
              <span class="dup-path" title="${escapeHtml(file.path)}">${escapeHtml(file.path)}</span>
              <span class="muted dup-date">${escapeHtml(file.modified)}</span>
              ${index === 0 ? `<span class="pill pill-green" title="The oldest copy. It is kept when every copy in a group is selected.">Oldest</span>` : ""}
            </label>`
            )
            .join("")}
        </div>`
    )
    .join("");
  updateDupActions();
}

function setDupScanUi(running) {
  const scanBtn = document.getElementById("btn-dup-scan");
  scanBtn.disabled = running;
  scanBtn.innerHTML = running ? spinnerHtml() : `${uiIcon("search")} Scan`;
  document.getElementById("btn-dup-stop").classList.toggle("hidden", !running);
}

async function scanDuplicates() {
  if (dupState.scanning) return;
  const root = document.getElementById("dup-root").value;
  if (!root) {
    showToast("Choose a drive first.", "error");
    return;
  }
  dupState.scanning = true;
  setDupScanUi(true);
  document.getElementById("dup-summary").textContent =
    "Scanning... large drives can take several minutes. Stop cancels the scan.";
  document.getElementById("dup-groups").innerHTML = "";
  try {
    const scan = await invoke("scan_duplicates", { root, minMb: dupState.minMb });
    dupState.groups = scan.groups;
    dupState.selected = new Set();
    document.getElementById("dup-summary").textContent = scan.groups.length
      ? `${scan.groups.length} group(s) · ${formatBytes(scan.wasted_bytes)} reclaimable · ${scan.files_checked.toLocaleString()} files over ${dupState.minMb} MB checked`
      : `No duplicates found among ${scan.files_checked.toLocaleString()} files over ${dupState.minMb} MB.`;
    renderDuplicates();
    loadActivity();
  } catch (err) {
    dupState.groups = [];
    dupState.selected = new Set();
    document.getElementById("dup-summary").textContent = isScanStopped(err) ? "Scan stopped." : `Scan failed: ${err}`;
    renderDuplicates();
  } finally {
    dupState.scanning = false;
    setDupScanUi(false);
  }
}

async function recycleDuplicates() {
  const toRemove = [];
  for (const group of dupState.groups) {
    const allSelected = group.files.every((file) => dupState.selected.has(file.path));
    group.files.forEach((file, index) => {
      if (!dupState.selected.has(file.path)) return;
      if (allSelected && index === 0) return;
      toRemove.push(file);
    });
  }
  if (!toRemove.length) return;

  const bytes = toRemove.reduce((sum, file) => sum + file.size, 0);
  if (
    !(await askConfirm(
      `Send ${toRemove.length} file(s) (${formatBytes(bytes)}) to the Recycle Bin? The oldest copy in each group is always kept.`,
      { title: "Recycle duplicates?", confirmLabel: "Recycle", tone: "danger", icon: "recycling" }
    ))
  ) {
    return;
  }

  const btn = document.getElementById("btn-dup-recycle");
  btn.disabled = true;
  try {
    const res = await invoke("recycle_paths", { paths: toRemove.map((file) => file.path) });
    const failed = new Set(res.failed.map((line) => line.split(": ")[0]));
    const moved = new Set(toRemove.map((file) => file.path).filter((path) => !failed.has(path)));
    dupState.groups = dupState.groups
      .map((group) => {
        const files = group.files.filter((file) => !moved.has(file.path));
        return { ...group, files, wasted: group.size * Math.max(0, files.length - 1) };
      })
      .filter((group) => group.files.length > 1);
    moved.forEach((path) => dupState.selected.delete(path));
    document.getElementById("dup-summary").textContent = dupState.groups.length
      ? `${dupState.groups.length} group(s) left · ${formatBytes(dupTotalWasted())} reclaimable`
      : "All duplicate groups are resolved.";
    renderDuplicates();
    showToast(`Sent ${res.moved} file(s) to the Recycle Bin`, "success");
    if (res.failed.length) {
      showToast(`${res.failed.length} file(s) could not be moved, possibly because they are in use.`, "error");
    }
    loadActivity();
    loadHealth();
  } catch (err) {
    showToast(`Recycle failed: ${err}`, "error");
  } finally {
    updateDupActions();
  }
}

document.getElementById("dup-min-pills").addEventListener("click", (e) => {
  const btn = e.target.closest(".disk-threshold-btn");
  if (!btn) return;
  document.querySelectorAll("#dup-min-pills .disk-threshold-btn").forEach((el) => el.classList.toggle("active", el === btn));
  dupState.minMb = Number(btn.dataset.min) || 10;
});

document.getElementById("btn-dup-scan").addEventListener("click", scanDuplicates);
document.getElementById("btn-dup-stop").addEventListener("click", () => invoke("stop_duplicate_scan"));
document.getElementById("btn-dup-clear").addEventListener("click", () => {
  dupState.selected.clear();
  renderDuplicates();
});
document.getElementById("btn-dup-extras").addEventListener("click", () => {
  dupState.selected = new Set();
  dupState.groups.forEach((group) => group.files.slice(1).forEach((file) => dupState.selected.add(file.path)));
  renderDuplicates();
});
document.getElementById("btn-dup-recycle").addEventListener("click", recycleDuplicates);
document.getElementById("dup-groups").addEventListener("change", (e) => {
  const box = e.target.closest("input[data-dup-path]");
  if (!box) return;
  if (box.checked) dupState.selected.add(box.dataset.dupPath);
  else dupState.selected.delete(box.dataset.dupPath);
  updateDupActions();
});

// ================= MAINTENANCE WIZARD =================
const wizard = { running: false, done: false, cleanup: [] };

function wizardIsAdmin() {
  return Boolean(state.health?.is_admin);
}

function wizardCleanupSelectedBytes() {
  return [...document.querySelectorAll("[data-wiz-cat]:checked")].reduce((sum, box) => {
    const cat = wizard.cleanup.find((c) => c.id === box.dataset.wizCat);
    return sum + Number(cat?.bytes || 0);
  }, 0);
}

function updateWizardEstimate() {
  const updates = document.getElementById("wiz-updates").checked
    ? `${availableUpdates().length} app update(s)`
    : "no app updates";
  document.getElementById("wiz-estimate").textContent =
    `Frees about ${formatBytes(wizardCleanupSelectedBytes())} · ${updates}`;
}

function renderWizardCleanup() {
  const list = document.getElementById("wiz-cleanup");
  if (!wizard.cleanup.length) {
    list.innerHTML = `<div class="loading-inline">${spinnerHtml()}<span class="muted">Measuring cleanup categories...</span></div>`;
    return;
  }
  const admin = wizardIsAdmin();
  list.innerHTML = wizard.cleanup
    .map((cat) => {
      const needsAdmin = cat.id === "delivery_optimization" || cat.id === "windows_temp";
      const disabled = needsAdmin && !admin ? "disabled" : "";
      const checked = cat.default_selected && !disabled ? "checked" : "";
      const note = needsAdmin && !admin ? " (needs Administrator)" : "";
      return `<label class="check-item">
        <input type="checkbox" data-wiz-cat="${escapeHtml(cat.id)}" ${checked} ${disabled} />
        <span>${escapeHtml(cat.name)}${note}</span>
        <span class="muted">${formatBytes(cat.bytes)}</span>
      </label>`;
    })
    .join("");
  updateWizardEstimate();
}

async function openWizard() {
  if (wizard.running) return;
  wizard.done = false;
  const admin = wizardIsAdmin();
  document.getElementById("wizard-plan").classList.remove("hidden");
  document.getElementById("wizard-progress").classList.add("hidden");
  document.getElementById("wizard-progress").innerHTML = "";
  document.getElementById("btn-wizard-start").disabled = false;
  document.getElementById("btn-wizard-start").textContent = "Start";
  document.getElementById("btn-wizard-cancel").disabled = false;

  const restore = document.getElementById("wiz-restore");
  restore.checked = admin;
  restore.disabled = !admin;
  restore.parentElement.title = admin
    ? "Create a Windows restore point before changes are made."
    : "Run PC Care as Administrator to create a restore point.";

  const scan = document.getElementById("wiz-scan");
  scan.checked = admin && Boolean(state.security?.defender?.available);
  scan.disabled = !admin;

  const updates = document.getElementById("wiz-updates");
  updates.checked = true;
  document.getElementById("wiz-updates-label").textContent = state.lastUpdatesCheck
    ? `Install ${availableUpdates().length} app update(s)`
    : "Check for app updates and install them";

  wizard.cleanup = [];
  renderWizardCleanup();
  document.getElementById("maint-wizard-modal").classList.remove("hidden");

  try {
    const cats = await invoke("scan_cleanup");
    wizard.cleanup = cats.filter((cat) => cat.id !== "windows_old");
  } catch (err) {
    wizard.cleanup = [];
    showToast(`Could not measure cleanup: ${err}`, "error");
  }
  renderWizardCleanup();
}

function closeWizard() {
  if (wizard.running) return;
  document.getElementById("maint-wizard-modal").classList.add("hidden");
}

function wizardStepHtml(step) {
  const icon = {
    pending: uiIcon("more_horiz"),
    running: spinnerHtml(),
    done: uiIcon("check"),
    failed: uiIcon("warning"),
    skipped: uiIcon("block"),
  }[step.status];
  return `<div class="wizard-step ${step.status}">
    <span class="wizard-step-icon">${icon}</span>
    <div class="wizard-step-copy"><strong>${escapeHtml(step.label)}</strong><span class="muted">${escapeHtml(step.detail || "")}</span></div>
  </div>`;
}

async function runWizard() {
  if (wizard.done) {
    closeWizard();
    return;
  }
  if (wizard.running) return;
  wizard.running = true;

  const restoreWanted = document.getElementById("wiz-restore").checked && !document.getElementById("wiz-restore").disabled;
  const cleanupIds = [...document.querySelectorAll("[data-wiz-cat]:checked")].map((box) => box.dataset.wizCat);
  const updatesWanted = document.getElementById("wiz-updates").checked;
  const scanWanted = document.getElementById("wiz-scan").checked && !document.getElementById("wiz-scan").disabled;

  const steps = {
    restore: { label: "Restore point", status: restoreWanted ? "pending" : "skipped", detail: restoreWanted ? "" : "Not selected" },
    cleanup: { label: "Cleanup", status: cleanupIds.length ? "pending" : "skipped", detail: cleanupIds.length ? "" : "No categories selected" },
    updates: { label: "App updates", status: updatesWanted ? "pending" : "skipped", detail: updatesWanted ? "" : "Not selected" },
    scan: { label: "Defender quick scan", status: scanWanted ? "pending" : "skipped", detail: scanWanted ? "" : "Not selected" },
  };
  const order = ["restore", "cleanup", "updates", "scan"];
  const render = () => {
    const box = document.getElementById("wizard-progress");
    box.classList.remove("hidden");
    box.innerHTML = order.map((key) => wizardStepHtml(steps[key])).join("");
  };
  const setStep = (key, status, detail = "") => {
    steps[key].status = status;
    steps[key].detail = detail;
    render();
  };

  document.getElementById("wizard-plan").classList.add("hidden");
  document.getElementById("btn-wizard-start").disabled = true;
  document.getElementById("btn-wizard-cancel").disabled = true;
  render();

  let freed = 0;
  let installed = 0;
  let updateFailures = 0;
  let restoreOk = null;
  try {
    if (restoreWanted) {
      setStep("restore", "running", "Creating restore point...");
      try {
        const msg = await invoke("create_restore_point");
        restoreOk = true;
        setStep("restore", "done", msg);
      } catch (err) {
        restoreOk = false;
        setStep("restore", "failed", String(err));
      }
    }

    if (cleanupIds.length) {
      setStep("cleanup", "running", "Cleaning selected categories...");
      try {
        const res = await invoke("run_cleanup", { categoryIds: cleanupIds });
        freed = res.bytes_freed;
        const notes = res.notes?.length ? ` ${res.notes.join(" ")}` : "";
        setStep("cleanup", "done", `Freed ${formatBytes(freed)}.${notes}`);
      } catch (err) {
        setStep("cleanup", "failed", String(err));
      }
    }

    if (updatesWanted) {
      setStep("updates", "running", "Checking for updates...");
      try {
        if (!state.lastUpdatesCheck) await scanUpdates();
        const ids = availableUpdates().map((u) => u.id);
        if (ids.length) {
          setStep("updates", "running", `Installing ${ids.length} update(s)...`);
          const summary = await invoke("run_updates", { ids, force: false, names: updateNamesFor(ids) });
          installed = summary.succeeded.length;
          updateFailures = summary.failed.length;
          renderUpdateErrors(summary.failed);
          await scanUpdates();
          setStep(
            "updates",
            updateFailures ? "failed" : "done",
            `${installed} installed${updateFailures ? `, ${updateFailures} failed` : ""}.`
          );
        } else {
          setStep("updates", "done", "Everything is already up to date.");
        }
      } catch (err) {
        setStep("updates", "failed", String(err));
      }
    }

    if (scanWanted) {
      setStep("scan", "running", "Starting scan...");
      try {
        setStep("scan", "done", await invoke("start_quick_scan"));
      } catch (err) {
        setStep("scan", "failed", String(err));
      }
    }

    const parts = [`freed ${formatBytes(freed)}`, `${installed} update(s) installed`];
    if (updateFailures) parts.push(`${updateFailures} update(s) failed`);
    if (restoreOk !== null) parts.push(`restore point ${restoreOk ? "created" : "failed"}`);
    if (scanWanted) parts.push("quick scan started");
    await invoke("log_activity", { message: `Run Maintenance: ${parts.join(", ")}.` });
  } finally {
    wizard.running = false;
    wizard.done = true;
    const start = document.getElementById("btn-wizard-start");
    start.disabled = false;
    start.textContent = "Done";
    document.getElementById("btn-wizard-cancel").disabled = true;
    document.getElementById("wiz-estimate").textContent = "Maintenance finished. The activity log has the details.";
    loadHealth();
    loadActivity();
  }
}

document.getElementById("btn-run-maintenance").addEventListener("click", openWizard);
document.getElementById("btn-close-wizard").addEventListener("click", closeWizard);
document.getElementById("maint-wizard-backdrop").addEventListener("click", closeWizard);
document.getElementById("btn-wizard-cancel").addEventListener("click", closeWizard);
document.getElementById("btn-wizard-start").addEventListener("click", runWizard);
document.getElementById("maint-wizard-modal").addEventListener("change", updateWizardEstimate);

// ================= STARTUP WATCHDOG =================
function updateStartupBadge() {
  const newCount = state.startupItems.filter((i) => i.is_new).length;
  const badge = document.getElementById("badge-startup");
  badge.textContent = `${newCount} NEW`;
  badge.classList.toggle("hidden", newCount === 0);
}

function startupMatchesQueryAndSource(item) {
  if (state.startupSource !== "all" && item.source !== state.startupSource) return false;
  const q = state.startupQuery.toLowerCase();
  if (q && !item.name.toLowerCase().includes(q) && !item.command.toLowerCase().includes(q)) {
    return false;
  }
  return true;
}

function startupItemVisible(item) {
  if (!startupMatchesQueryAndSource(item)) return false;
  if (state.startupFilter === "new" && !item.is_new) return false;
  if (state.startupFilter === "enabled" && !item.enabled) return false;
  if (state.startupFilter === "disabled" && item.enabled) return false;
  return true;
}

function findStartupItem(uniqueId) {
  return state.startupItems.find((item) => item.unique_id === uniqueId);
}

function startupFamilyKey(uniqueId) {
  const id = String(uniqueId || "").toLowerCase();
  if (id.startsWith("scheduled task::\\onedrive startup task-") || id.startsWith("scheduled task::onedrive startup task-")) {
    return "scheduled task::onedrive startup task";
  }
  return "";
}

function startupGoogleQuery(item) {
  const exe = (String(item.command || "").match(/[^\\\/"]+\.exe/i) || [])[0];
  if (exe && !item.name.toLowerCase().includes(exe.toLowerCase())) {
    return `${item.name} ${exe}`;
  }
  return item.name;
}

function middleTruncate(text, max = 46) {
  const value = String(text || "");
  if (value.length <= max) return value;
  const keep = Math.max(8, Math.floor((max - 3) / 2));
  return `${value.slice(0, keep)}...${value.slice(value.length - keep)}`;
}

function startupIconKey(item) {
  return `${item.source}::${item.raw_key}::${item.command}`;
}

function closeStartupMenus() {
  document.querySelectorAll(".startup-menu.open").forEach((menu) => menu.classList.remove("open"));
}

function updateStartupFilterCounts() {
  const scoped = state.startupItems.filter(startupMatchesQueryAndSource);
  const counts = {
    all: scoped.length,
    new: scoped.filter((item) => item.is_new).length,
    enabled: scoped.filter((item) => item.enabled).length,
    disabled: scoped.filter((item) => !item.enabled).length,
  };
  document.querySelectorAll("#tab-startup .chip").forEach((chip) => {
    const key = chip.dataset.filter;
    const label = key === "enabled" ? "Active" : key === "disabled" ? "Disabled" : key === "new" ? "New" : "All";
    const icon = key === "enabled" ? "check" : key === "disabled" ? "ban" : key === "new" ? "plus" : "list";
    chip.innerHTML = `${uiIcon(icon)}<span>${label} ${counts[key] ?? 0}</span>`;
  });
}

function syncStartupSourceOptions() {
  const select = document.getElementById("startup-source");
  const sources = [...new Set(state.startupItems.map((item) => item.source))].sort();
  const current = state.startupSource;
  select.innerHTML =
    `<option value="all">All</option>` +
    sources.map((source) => `<option value="${escapeHtml(source)}">${escapeHtml(source)}</option>`).join("");
  select.value = current === "all" || sources.includes(current) ? current : "all";
  state.startupSource = select.value;
}

function startupToggleHtml(item) {
  return `<button type="button" class="startup-toggle${item.enabled ? " on" : ""}" role="switch" aria-checked="${item.enabled ? "true" : "false"}" title="${item.enabled ? `Disable ${escapeHtml(item.name)} so it does not start with Windows.` : `Enable ${escapeHtml(item.name)} so it starts with Windows again.`}" data-startup-toggle="1" data-startup-id="${escapeHtml(item.unique_id)}" data-source="${escapeHtml(item.source)}" data-key="${escapeHtml(item.raw_key)}" data-enable="${item.enabled ? "false" : "true"}"><span class="startup-toggle-knob"></span></button>`;
}

function startupMenuHtml(item) {
  return `
    <div class="startup-menu-wrap">
      <button type="button" class="icon-btn" data-startup-menu="1" data-startup-id="${escapeHtml(item.unique_id)}" title="More actions: open the file, copy the command, or remove this startup item." aria-label="More actions">
        ${uiIcon("more")}
      </button>
      <div class="startup-menu">
        <button type="button" data-startup-open="${escapeHtml(item.unique_id)}" title="Open the folder that contains this startup program.">${uiIcon("folder")}Open File Location</button>
        <button type="button" data-startup-copy="${escapeHtml(item.unique_id)}" title="Copy the startup command to the clipboard.">${uiIcon("copy")}Copy Command</button>
        <button type="button" class="danger" data-remove-source="${escapeHtml(item.source)}" data-remove-key="${escapeHtml(item.raw_key)}" data-startup-id="${escapeHtml(item.unique_id)}" title="Remove this startup item. PC Care will ask before deleting it.">${uiIcon("trash")}Remove</button>
      </div>
    </div>`;
}

function startupRowHtml(item, review) {
  const googleQuery = startupGoogleQuery(item);
  const displayName = middleTruncate(item.name);
  const truncated = displayName !== item.name;
  const letter = escapeHtml((item.name || "?").trim().charAt(0).toUpperCase() || "?");
  return `
    <div class="startup-row${item.enabled ? "" : " disabled"}" data-startup-id="${escapeHtml(item.unique_id)}">
      <div class="startup-app">
        <span class="startup-icon">
          <span class="startup-icon-fallback">${letter}</span>
          <img data-startup-icon="${escapeHtml(startupIconKey(item))}" data-startup-id="${escapeHtml(item.unique_id)}" alt="" />
        </span>
        <div class="row-main">
          <div class="row-title">
            <span class="startup-name${truncated ? " truncated" : ""}" title="${truncated ? escapeHtml(item.name) : `Startup item: ${escapeHtml(item.name)}`}" data-startup-name="${escapeHtml(item.name)}">${escapeHtml(displayName)}</span>
          </div>
          <div class="row-sub" title="Startup command: ${escapeHtml(item.command)}">${escapeHtml(item.command)}</div>
        </div>
      </div>
      <div class="startup-source"><span class="pill pill-blue" title="Where Windows stores this startup item: ${escapeHtml(item.source)}.">${escapeHtml(item.source)}</span></div>
      <div class="startup-status">${startupToggleHtml(item)}</div>
      <div class="startup-actions">
        ${
          review
            ? `<button class="btn btn-subtle btn-sm" data-mark-known="${escapeHtml(item.unique_id)}" title="${startupFamilyKey(item.unique_id) ? "Mark OneDrive startup tasks as known so later OneDrive task names stay off the review list." : `Mark ${escapeHtml(item.name)} as known so it leaves the review list.`}">${uiIcon("check")}Mark Known</button>`
            : ""
        }
        <button type="button" class="icon-btn" data-google-startup="${escapeHtml(googleQuery)}" title="Search online for this startup item with your default search." aria-label="Search Online">${uiIcon("public")}</button>
        ${startupMenuHtml(item)}
      </div>
    </div>`;
}

function refreshStartupRow() {
  renderStartup();
}

function applyStartupIcon(img, data) {
  img.src = data;
  img.classList.add("loaded");
  const fallback = img.parentElement && img.parentElement.querySelector(".startup-icon-fallback");
  if (fallback) fallback.classList.add("hidden");
}

async function fillStartupIcons() {
  const images = Array.from(document.querySelectorAll("#startup-list [data-startup-icon]"));
  for (const img of images) {
    const key = img.dataset.startupIcon;
    if (startupIconCache[key]) {
      applyStartupIcon(img, startupIconCache[key]);
      continue;
    }
    const item = findStartupItem(img.dataset.startupId);
    if (!item) continue;
    try {
      const data = await invoke("startup_icon", {
        command: item.command,
        source: item.source,
        rawKey: item.raw_key,
      });
      if (data) {
        startupIconCache[key] = data;
        if (img.isConnected) applyStartupIcon(img, data);
      }
    } catch {
      // Keep the letter fallback if Windows cannot read an icon.
    }
  }
}

function renderStartup() {
  const list = document.getElementById("startup-list");
  updateStartupBadge();
  updateStartupFilterCounts();
  closeStartupMenus();

  const filtered = sortTableRows(state.startupItems.filter(startupItemVisible), "startup", {
    name: (item) => item.name,
    source: (item) => item.source,
    status: (item) => (item.enabled ? 1 : 0),
  });
  if (filtered.length === 0) {
    list.innerHTML = `<div class="card"><div class="empty-state">No matching startup items.</div></div>`;
    return;
  }

  const review = filtered.filter((item) => item.is_new);
  const known = filtered.filter((item) => !item.is_new);
  const parts = [];

  if (review.length > 0) {
    parts.push(`
      <div class="card startup-review">
        <div class="startup-section-head">
          <h2 title="New startup items that have not been marked known yet.">${uiIcon("warning")}Needs Review (${review.length})</h2>
        </div>
        <div class="startup-table-head">
          <span>${tableSortButton("startup", "name", `${uiIcon("list")}Application`, "Sort by application name.")}</span>
          <span>${tableSortButton("startup", "source", `${uiIcon("folder")}Source`, "Sort by source.")}</span>
          <span>${tableSortButton("startup", "status", `${uiIcon("check")}Status`, "Sort by enabled or disabled.", true)}</span>
          <span title="Mark known, search online, or open more actions.">${uiIcon("wrench")}Actions</span>
        </div>
        <div class="list-container">
          ${review.map((item) => startupRowHtml(item, true)).join("")}
        </div>
      </div>`);
  }

  if (known.length > 0) {
    parts.push(`
      <div class="card table-card startup-known">
        <div class="startup-section-head">
          <h2 title="Startup items you already reviewed.">${uiIcon("check")}Known Startup Items</h2>
          <span class="muted" title="How many known startup items match the current filters.">${known.length} item${known.length === 1 ? "" : "s"}</span>
        </div>
        <div class="startup-table-head">
          <span>${tableSortButton("startup", "name", `${uiIcon("list")}Application`, "Sort by application name.")}</span>
          <span>${tableSortButton("startup", "source", `${uiIcon("folder")}Source`, "Sort by source.")}</span>
          <span>${tableSortButton("startup", "status", `${uiIcon("check")}Status`, "Sort by enabled or disabled.", true)}</span>
          <span title="Search online or open more actions.">${uiIcon("wrench")}Actions</span>
        </div>
        <div class="list-container">
          ${known.map((item) => startupRowHtml(item, false)).join("")}
        </div>
      </div>`);
  }

  list.innerHTML = parts.join("");
  fillStartupIcons();
}

async function loadStartup() {
  if (startupLoading) return;
  startupLoading = true;
  const list = document.getElementById("startup-list");
  list.innerHTML = `<div class="card table-card">${loadingPanelHtml("startup", 5)}</div>`;
  try {
    state.startupItems = await invoke("scan_startup");
    syncStartupSourceOptions();
    renderStartup();
    updateOverviewHub();
  } catch (err) {
    showToast(`Startup scan failed: ${err}`, "error");
  } finally {
    startupLoading = false;
  }
}

document.getElementById("btn-scan-startup").addEventListener("click", loadStartup);
document.getElementById("btn-mark-all-known").addEventListener("click", async () => {
  try {
    await invoke("mark_all_startup_known");
    state.startupItems.forEach((item) => {
      item.is_new = false;
    });
    renderStartup();
    showToast("Startup baseline updated", "success");
  } catch (err) {
    showToast(`Failed: ${err}`, "error");
  }
});

document.querySelectorAll("#tab-startup .chip").forEach((chip) => {
  chip.addEventListener("click", () => {
    document.querySelectorAll("#tab-startup .chip").forEach((c) => c.classList.remove("active"));
    chip.classList.add("active");
    state.startupFilter = chip.dataset.filter;
    renderStartup();
  });
});

document.getElementById("startup-search").addEventListener("input", (e) => {
  state.startupQuery = e.target.value;
  renderStartup();
});

document.getElementById("startup-source").addEventListener("change", (e) => {
  state.startupSource = e.target.value;
  renderStartup();
});

function setupSearchClearButtons() {
  document.querySelectorAll("input.search-input").forEach((input) => {
    if (input.parentElement && input.parentElement.classList.contains("search-wrap")) return;

    const wrap = document.createElement("div");
    wrap.className = "search-wrap";
    input.parentNode.insertBefore(wrap, input);
    wrap.appendChild(input);

    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "search-clear hidden";
    btn.setAttribute("aria-label", "Clear search");
    btn.title = "Clear this search box.";
    btn.innerHTML = uiIcon("close");
    wrap.appendChild(btn);

    const syncClear = () => {
      btn.classList.toggle("hidden", input.value.length === 0);
    };
    input.addEventListener("input", syncClear);
    btn.addEventListener("click", () => {
      input.value = "";
      input.dispatchEvent(new Event("input", { bubbles: true }));
      input.focus();
      syncClear();
    });
    syncClear();
  });
}

setupSearchClearButtons();

// ================= WEEKLY SCHEDULE =================
function setScheduleToggle(btn, on) {
  if (!btn) return;
  btn.classList.toggle("on", on);
  btn.setAttribute("aria-checked", on ? "true" : "false");
  refreshScheduleToggleTip(btn);
}

function refreshScheduleToggleTip(btn) {
  if (!btn) return;
  const on = btn.classList.contains("on");
  if (btn.id === "sched-enabled") {
    btn.title = on
      ? "Weekly auto-maintenance is on. Click to turn it off. Changes save immediately."
      : "Weekly auto-maintenance is off. Click to turn it on. Changes save immediately.";
  } else if (btn.id === "sched-ac-only") {
    btn.title = on
      ? "Weekly maintenance waits until this PC is on AC power. Click to allow battery too."
      : "Weekly maintenance can run on battery. Click to require AC power.";
  } else if (btn.id === "sched-skip-fullscreen") {
    btn.title = on
      ? "Weekly maintenance skips if a fullscreen app or game is running. Click to allow it anyway."
      : "Weekly maintenance can run during fullscreen apps. Click to skip those times.";
  }
}

function scheduleToggleOn(id) {
  return document.getElementById(id)?.classList.contains("on") || false;
}

const SCHEDULE_DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const SCHEDULE_DAY_FLAGS = {
  1: "Sunday",
  2: "Monday",
  4: "Tuesday",
  8: "Wednesday",
  16: "Thursday",
  32: "Friday",
  64: "Saturday",
};

function normalizeScheduleDay(day) {
  const raw = String(day || "").trim();
  if (SCHEDULE_DAY_FLAGS[raw]) return SCHEDULE_DAY_FLAGS[raw];
  const named = SCHEDULE_DAYS.find((name) => name.toLowerCase() === raw.toLowerCase());
  if (named) return named;
  const contained = SCHEDULE_DAYS.find((name) => raw.toLowerCase().includes(name.toLowerCase()));
  return contained || "Sunday";
}

function selectedScheduleDay() {
  return normalizeScheduleDay(
    document.querySelector("#sched-days .sched-day.active")?.dataset.day || "Sunday"
  );
}

function setScheduleDay(day) {
  const next = normalizeScheduleDay(day);
  document.querySelectorAll("#sched-days .sched-day").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.day === next);
  });
}

function parseScheduleTime(value) {
  const match = String(value || "10:00").match(/^(\d{1,2}):(\d{2})$/);
  let hour24 = match ? Number(match[1]) : 10;
  let minute = match ? Number(match[2]) : 0;
  if (hour24 > 23) hour24 = 10;
  if (minute > 59) minute = 0;
  const ampm = hour24 >= 12 ? "PM" : "AM";
  const hour12 = hour24 % 12 || 12;
  return { hour24, hour12, minute, ampm };
}

function formatScheduleTimeLabel(value) {
  const t = parseScheduleTime(value);
  return `${t.hour12}:${String(t.minute).padStart(2, "0")} ${t.ampm}`;
}

function toScheduleTimeValue(hour12, minute, ampm) {
  let hour24 = hour12 % 12;
  if (ampm === "PM") hour24 += 12;
  return `${String(hour24).padStart(2, "0")}:${String(minute).padStart(2, "0")}`;
}

let scheduleTimeDraft = "10:00";
let scheduleClockMode = "hour";
let scheduleClockDragging = false;

function setScheduleTime(value) {
  const input = document.getElementById("sched-time");
  const label = document.getElementById("sched-time-label");
  const next = parseScheduleTime(value);
  const stored = toScheduleTimeValue(next.hour12, next.minute, next.ampm);
  if (input) input.value = stored;
  if (label) label.textContent = formatScheduleTimeLabel(stored);
}

function clockNumberPosition(index, total, radius) {
  const angle = (index / total) * Math.PI * 2 - Math.PI / 2;
  return {
    left: `${50 + Math.cos(angle) * radius}%`,
    top: `${50 + Math.sin(angle) * radius}%`,
  };
}

function renderScheduleTimePicker() {
  const current = parseScheduleTime(scheduleTimeDraft);
  const hourBtn = document.getElementById("sched-clock-hour");
  const minuteBtn = document.getElementById("sched-clock-minute");
  const ampm = document.getElementById("sched-time-ampm");
  const numbers = document.getElementById("sched-clock-numbers");
  const hand = document.getElementById("sched-clock-hand");
  const knob = document.getElementById("sched-clock-knob");
  if (!hourBtn || !minuteBtn || !ampm || !numbers || !hand || !knob) return;

  if (document.activeElement !== hourBtn) {
    hourBtn.value = String(current.hour12).padStart(2, "0");
  }
  if (document.activeElement !== minuteBtn) {
    minuteBtn.value = String(current.minute).padStart(2, "0");
  }
  hourBtn.classList.toggle("active", scheduleClockMode === "hour");
  minuteBtn.classList.toggle("active", scheduleClockMode === "minute");

  ampm.innerHTML = ["AM", "PM"]
    .map((part) => `<button type="button" class="sched-time-opt${part === current.ampm ? " active" : ""}" data-time-ampm="${part}" title="Use ${part} for the weekly maintenance time.">${part}</button>`)
    .join("");

  const selectedIndex = scheduleClockMode === "hour" ? current.hour12 % 12 : current.minute / 5;
  const items = scheduleClockMode === "hour"
    ? Array.from({ length: 12 }, (_, i) => {
        const hour = i + 1;
        return { label: String(hour), active: hour === current.hour12, index: hour % 12, tick: false };
      })
    : Array.from({ length: 60 }, (_, minute) => ({
        label: minute % 5 === 0 ? String(minute).padStart(2, "0") : "",
        active: minute === current.minute,
        index: minute / 5,
        tick: minute % 5 !== 0,
      }));

  numbers.innerHTML = items
    .map((item) => {
      const pos = clockNumberPosition(item.index, 12, item.tick ? 40 : 38);
      if (item.tick) {
        return `<span class="sched-clock-tick" style="left:${pos.left};top:${pos.top}"></span>`;
      }
      return `<span class="sched-clock-num${item.active ? " active" : ""}" style="left:${pos.left};top:${pos.top}" title="${scheduleClockMode === "hour" ? `Set the hour to ${item.label}.` : `Set the minutes to ${item.label}.`}">${item.label}</span>`;
    })
    .join("");

  const knobPos = clockNumberPosition(selectedIndex, 12, 38);
  knob.style.left = knobPos.left;
  knob.style.top = knobPos.top;
  const degrees = scheduleClockMode === "hour"
    ? (current.hour12 % 12) * 30
    : current.minute * 6;
  hand.style.transform = `rotate(${degrees}deg)`;
}

function clockAngleFromEvent(event, face) {
  const rect = face.getBoundingClientRect();
  const x = event.clientX - rect.left - rect.width / 2;
  const y = event.clientY - rect.top - rect.height / 2;
  let deg = (Math.atan2(y, x) * 180) / Math.PI + 90;
  if (deg < 0) deg += 360;
  return deg;
}

function applyClockAngle(deg) {
  const current = parseScheduleTime(scheduleTimeDraft);
  if (scheduleClockMode === "hour") {
    const hour12 = Math.round(deg / 30) % 12 || 12;
    scheduleTimeDraft = toScheduleTimeValue(hour12, current.minute, current.ampm);
  } else {
    const minute = Math.round(deg / 6) % 60;
    scheduleTimeDraft = toScheduleTimeValue(current.hour12, minute, current.ampm);
  }
  renderScheduleTimePicker();
}

function closeScheduleTimePicker() {
  const modal = document.getElementById("sched-time-modal");
  const btn = document.getElementById("sched-time-btn");
  scheduleClockDragging = false;
  if (modal) modal.classList.add("hidden");
  if (btn) btn.setAttribute("aria-expanded", "false");
}

function openScheduleTimePicker() {
  const modal = document.getElementById("sched-time-modal");
  const btn = document.getElementById("sched-time-btn");
  if (!modal || !btn) return;
  scheduleTimeDraft = document.getElementById("sched-time")?.value || "10:00";
  scheduleClockMode = "hour";
  renderScheduleTimePicker();
  modal.classList.remove("hidden");
  btn.setAttribute("aria-expanded", "true");
}

function parseScheduleDate(raw) {
  if (!raw) return null;
  const date = new Date(String(raw).replace(" ", "T"));
  return Number.isNaN(date.getTime()) ? null : date;
}

function formatScheduleWhen(raw) {
  const date = parseScheduleDate(raw);
  if (!date) return raw || "";
  const day = date.toLocaleDateString(undefined, { weekday: "short", month: "short", day: "numeric" });
  const time = date.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  return `${day} · ${time}`;
}

function formatLogWhen(raw) {
  const date = parseScheduleDate(raw);
  if (!date) return "";
  const time = date.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  const today = new Date();
  const startToday = new Date(today.getFullYear(), today.getMonth(), today.getDate());
  const startThat = new Date(date.getFullYear(), date.getMonth(), date.getDate());
  const diffDays = Math.round((startToday - startThat) / 86400000);
  if (diffDays === 0) return `Today, ${time}`;
  if (diffDays === 1) return `Yesterday, ${time}`;
  return `${date.toLocaleDateString(undefined, { month: "short", day: "numeric" })}, ${time}`;
}

function parseLogLine(line) {
  const match = String(line || "").match(/^\[(\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2})\]\s*(.*)$/);
  const stamp = match ? match[1] : "";
  const message = match ? match[2] : String(line || "");
  return { stamp, message, kind: logKindFor(message), raw: line };
}

function visibleScheduleLogs() {
  const logs = Array.isArray(state.activityLogs) ? [...state.activityLogs].reverse() : [];
  const entries = logs
    .map(parseLogLine)
    .filter((entry) => state.scheduleLogFilter === "all" || entry.kind === state.scheduleLogFilter);
  return sortTableRows(entries, "logs", {
    type: (entry) => entry.kind,
    message: (entry) => entry.message,
    time: (entry) => entry.stamp,
  });
}

function renderScheduleLogHead() {
  const head = document.querySelector("#tab-schedule .maint-log-head");
  if (!head) return;
  head.innerHTML = `
    <span>${tableSortButton("logs", "type", `${uiIcon("info")}Type`, "Sort by log type.")}</span>
    <span>${tableSortButton("logs", "message", `${uiIcon("list")}Message`, "Sort by message.")}</span>
    <span>${tableSortButton("logs", "time", `${uiIcon("schedule")}Time`, "Sort by time.", true)}</span>`;
}

function renderScheduleLog() {
  const list = document.getElementById("maintenance-log");
  if (!list) return;
  renderScheduleLogHead();
  if (!state.activityLogs) {
    list.innerHTML = `<div class="loading-panel">${spinnerHtml()}<div class="maint-log-row phantom-row">${phantomHtml("72px")}${phantomHtml("72%")}${phantomHtml("88px")}</div><div class="maint-log-row phantom-row">${phantomHtml("72px")}${phantomHtml("64%")}${phantomHtml("88px")}</div><div class="maint-log-row phantom-row">${phantomHtml("72px")}${phantomHtml("70%")}${phantomHtml("88px")}</div></div>`;
    return;
  }
  const entries = visibleScheduleLogs();
  if (!entries.length) {
    const empty = state.scheduleLogFilter === "all"
      ? "No maintenance runs logged yet."
      : "No log entries in this filter.";
    list.innerHTML = `<div class="maint-log-empty">${empty}</div>`;
    return;
  }
  list.innerHTML = entries.map(renderLogRow).join("");
}

function renderSchedule(s) {
  state.schedule = s;
  if (Array.isArray(s.logs)) state.activityLogs = s.logs;
  setScheduleToggle(document.getElementById("sched-enabled"), !!s.enabled);
  document.getElementById("sched-enabled-label").textContent = s.enabled ? "Enabled" : "Disabled";
  setScheduleDay(s.day_of_week || "Sunday");
  setScheduleTime(s.time || "10:00");
  document.getElementById("sched-updates").checked = !!s.run_updates;
  setScheduleToggle(document.getElementById("sched-ac-only"), !!s.ac_only);
  setScheduleToggle(document.getElementById("sched-skip-fullscreen"), !!s.skip_fullscreen);

  document.querySelectorAll(".sched-cat").forEach((cb) => {
    cb.checked = (s.cleanup_categories || []).includes(cb.value);
  });

  const next = document.getElementById("schedule-next");
  if (!s.enabled) {
    next.textContent = "Weekly maintenance is off";
    next.classList.add("is-off");
  } else if (s.next_run) {
    next.textContent = `Next run: ${formatScheduleWhen(s.next_run)}`;
    next.classList.remove("is-off");
  } else {
    next.textContent = "Next run: not scheduled yet";
    next.classList.remove("is-off");
  }

  renderScheduleLog();
  updateOverviewHub();
}

async function loadSchedule() {
  if (scheduleLoading || scheduleSaving) return;
  scheduleLoading = true;
  const epoch = scheduleEpoch;
  if (!state.schedule) renderScheduleLog();
  try {
    const s = await invoke("get_schedule");
    if (!scheduleSaving && epoch === scheduleEpoch) renderSchedule(s);
  } catch (err) {
    showToast(`Failed to load schedule: ${err}`, "error");
  } finally {
    scheduleLoading = false;
  }
}

function readScheduleForm() {
  return {
    enabled: scheduleToggleOn("sched-enabled"),
    dayOfWeek: selectedScheduleDay(),
    time: document.getElementById("sched-time").value || "10:00",
    runUpdates: document.getElementById("sched-updates").checked,
    cleanupCategories: Array.from(document.querySelectorAll(".sched-cat"))
      .filter((cb) => cb.checked)
      .map((cb) => cb.value),
  };
}

async function saveScheduleFromForm(showSuccess = false) {
  if (scheduleSaving) {
    scheduleSaveQueued = true;
    return;
  }
  scheduleSaving = true;
  scheduleEpoch += 1;
  const next = document.getElementById("schedule-next");
  try {
    do {
      scheduleSaveQueued = false;
      if (next) {
        next.textContent = "Saving schedule...";
        next.classList.add("is-off");
      }
      const form = readScheduleForm();
      const s = await invoke("save_schedule", form);
      if (form.enabled && !s.enabled) {
        throw new Error("Windows did not keep the weekly task enabled.");
      }
      if (!scheduleSaveQueued) {
        renderSchedule(s);
        if (showSuccess) {
          showToast(
            form.enabled ? `Weekly schedule saved (${form.dayOfWeek} at ${form.time})` : "Weekly schedule disabled",
            "success"
          );
        }
      }
    } while (scheduleSaveQueued);
  } catch (err) {
    showToast(`Failed to save schedule: ${err}`, "error");
    try {
      const s = await invoke("get_schedule");
      renderSchedule(s);
    } catch (_) {}
    return;
  } finally {
    scheduleSaving = false;
  }
}

async function saveScheduleConditions() {
  const acOnly = scheduleToggleOn("sched-ac-only");
  const skipFullscreen = scheduleToggleOn("sched-skip-fullscreen");
  const s = await invoke("save_schedule_conditions", { acOnly, skipFullscreen });
  if (!scheduleSaving) renderSchedule(s);
}

document.getElementById("sched-enabled").addEventListener("click", () => {
  const btn = document.getElementById("sched-enabled");
  const on = !btn.classList.contains("on");
  setScheduleToggle(btn, on);
  document.getElementById("sched-enabled-label").textContent = on ? "Enabled" : "Disabled";
  saveScheduleFromForm();
});

document.getElementById("sched-days").addEventListener("click", (e) => {
  const btn = e.target.closest(".sched-day");
  if (!btn) return;
  setScheduleDay(btn.dataset.day);
  saveScheduleFromForm();
});

document.querySelectorAll(".sched-cat, #sched-updates").forEach((input) => {
  input.addEventListener("change", () => saveScheduleFromForm());
});

document.getElementById("sched-time-btn").addEventListener("click", () => {
  openScheduleTimePicker();
});

document.getElementById("sched-time-modal").addEventListener("click", (e) => {
  const ampm = e.target.closest("[data-time-ampm]");
  if (ampm) {
    const current = parseScheduleTime(scheduleTimeDraft);
    scheduleTimeDraft = toScheduleTimeValue(current.hour12, current.minute, ampm.dataset.timeAmpm);
    renderScheduleTimePicker();
    return;
  }
  const part = e.target.closest("[data-clock-mode]");
  if (!part) return;
  scheduleClockMode = part.dataset.clockMode;
  renderScheduleTimePicker();
});

function commitScheduleClockField(field) {
  const current = parseScheduleTime(scheduleTimeDraft);
  const raw = String(field.value || "").replace(/\D/g, "");
  if (field.dataset.clockMode === "hour") {
    let hour12 = Number(raw);
    if (!raw || hour12 < 1) hour12 = current.hour12;
    if (hour12 > 12) hour12 = 12;
    scheduleTimeDraft = toScheduleTimeValue(hour12, current.minute, current.ampm);
  } else {
    let minute = Number(raw);
    if (!raw) minute = current.minute;
    if (minute > 59) minute = 59;
    scheduleTimeDraft = toScheduleTimeValue(current.hour12, minute, current.ampm);
  }
  field.value = field.dataset.clockMode === "hour"
    ? String(parseScheduleTime(scheduleTimeDraft).hour12).padStart(2, "0")
    : String(parseScheduleTime(scheduleTimeDraft).minute).padStart(2, "0");
  renderScheduleTimePicker();
}

function bindScheduleClockField(id) {
  const field = document.getElementById(id);
  field.addEventListener("focus", () => {
    scheduleClockMode = field.dataset.clockMode;
    field.select();
    renderScheduleTimePicker();
  });
  field.addEventListener("input", () => {
    const digits = field.value.replace(/\D/g, "").slice(0, 2);
    field.value = digits;
    if (!digits) return;
    const current = parseScheduleTime(scheduleTimeDraft);
    if (field.dataset.clockMode === "hour") {
      const hour12 = Number(digits);
      if (hour12 >= 1 && hour12 <= 12) {
        scheduleTimeDraft = toScheduleTimeValue(hour12, current.minute, current.ampm);
        renderScheduleTimePicker();
      }
      if (digits.length === 2 || hour12 > 1) {
        document.getElementById("sched-clock-minute").focus();
      }
    } else {
      const minute = Number(digits);
      if (minute >= 0 && minute <= 59) {
        scheduleTimeDraft = toScheduleTimeValue(current.hour12, minute, current.ampm);
        renderScheduleTimePicker();
      }
    }
  });
  field.addEventListener("blur", () => commitScheduleClockField(field));
  field.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      commitScheduleClockField(field);
      if (field.dataset.clockMode === "hour") document.getElementById("sched-clock-minute").focus();
      else document.getElementById("btn-sched-time-set").focus();
    }
  });
}

bindScheduleClockField("sched-clock-hour");
bindScheduleClockField("sched-clock-minute");

document.getElementById("sched-clock-face").addEventListener("pointerdown", (e) => {
  const face = document.getElementById("sched-clock-face");
  scheduleClockDragging = true;
  face.setPointerCapture(e.pointerId);
  applyClockAngle(clockAngleFromEvent(e, face));
});

document.getElementById("sched-clock-face").addEventListener("pointermove", (e) => {
  if (!scheduleClockDragging) return;
  applyClockAngle(clockAngleFromEvent(e, document.getElementById("sched-clock-face")));
});

document.getElementById("sched-clock-face").addEventListener("pointerup", (e) => {
  if (!scheduleClockDragging) return;
  scheduleClockDragging = false;
  applyClockAngle(clockAngleFromEvent(e, document.getElementById("sched-clock-face")));
  if (scheduleClockMode === "hour") {
    scheduleClockMode = "minute";
    renderScheduleTimePicker();
  }
});

document.getElementById("sched-clock-face").addEventListener("pointercancel", () => {
  scheduleClockDragging = false;
});

document.getElementById("btn-sched-time-set").addEventListener("click", () => {
  setScheduleTime(scheduleTimeDraft);
  closeScheduleTimePicker();
  saveScheduleFromForm();
});

document.getElementById("btn-sched-time-cancel").addEventListener("click", closeScheduleTimePicker);
document.getElementById("sched-time-modal-backdrop").addEventListener("click", closeScheduleTimePicker);

document.getElementById("sched-ac-only").addEventListener("click", async () => {
  const btn = document.getElementById("sched-ac-only");
  const next = !btn.classList.contains("on");
  setScheduleToggle(btn, next);
  try {
    await saveScheduleConditions();
  } catch (err) {
    setScheduleToggle(btn, !next);
    showToast(`Could not save run conditions: ${err}`, "error");
  }
});

document.getElementById("sched-skip-fullscreen").addEventListener("click", async () => {
  const btn = document.getElementById("sched-skip-fullscreen");
  const next = !btn.classList.contains("on");
  setScheduleToggle(btn, next);
  try {
    await saveScheduleConditions();
  } catch (err) {
    setScheduleToggle(btn, !next);
    showToast(`Could not save run conditions: ${err}`, "error");
  }
});

document.getElementById("maint-log-filters").addEventListener("click", (e) => {
  const btn = e.target.closest("[data-log-filter]");
  if (!btn) return;
  state.scheduleLogFilter = btn.dataset.logFilter;
  document.querySelectorAll("#maint-log-filters .chip").forEach((chip) => {
    chip.classList.toggle("active", chip === btn);
  });
  renderScheduleLog();
});

document.getElementById("btn-copy-maint-log").addEventListener("click", async () => {
  const lines = visibleScheduleLogs().map((entry) => entry.raw);
  if (!lines.length) {
    showToast("Nothing to copy", "error");
    return;
  }
  try {
    await navigator.clipboard.writeText(lines.join("\n"));
    showToast("Log copied", "success");
  } catch (err) {
    showToast(`Could not copy log: ${err}`, "error");
  }
});

document.getElementById("btn-clear-maint-log").addEventListener("click", async () => {
  if (!(await askConfirm("This removes the maintenance log from this PC.", {
    title: "Clear maintenance log?",
    confirmLabel: "Clear",
  }))) {
    return;
  }
  try {
    const s = await invoke("clear_maintenance_log");
    renderSchedule(s);
    showToast("Maintenance log cleared", "success");
  } catch (err) {
    showToast(`Could not clear log: ${err}`, "error");
  }
});

document.getElementById("btn-run-maint-now").addEventListener("click", async () => {
  const btn = document.getElementById("btn-run-maint-now");
  if (!(await askConfirm("Selected cleanup categories will run, and app updates will run if that option is saved.", {
    title: "Run maintenance now?",
    confirmLabel: "Run Now",
  }))) {
    return;
  }
  btn.disabled = true;
  btn.innerHTML = `${spinnerHtml()}Running...`;
  try {
    const s = await invoke("run_maintenance_now");
    renderSchedule(s);
    loadHealth();
    showToast("Maintenance run complete! Check the log.", "success");
  } catch (err) {
    showToast(`Maintenance failed: ${err}`, "error");
  } finally {
    btn.disabled = false;
    btn.innerHTML = `${uiIcon("play")}Run Maintenance Now`;
  }
});

function refreshAll() {
  loadHealth();
  loadStartup();
  loadCleaner();
  scanUpdates();
  loadSchedule();
  loadDiskHealth();
  populateDriveSelect();
  loadToolsTab();
  loadSettingsForm();
}

// Initial bootstrap
loadSystemTheme();
refreshAll();
window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", loadSystemTheme);
window.matchMedia("(forced-colors: active)").addEventListener("change", loadSystemTheme);
window.addEventListener("focus", loadSystemTheme);
listen("system-theme-changed", (event) => {
  applySystemTheme(event.payload);
});

// ======================================================================
// v1.1 additions: delegated actions, pins/history, disk tools, tools tab
// ======================================================================

function fmtNum(n) {
  return Number(n || 0).toLocaleString();
}

document.addEventListener("click", async (e) => {
  const name = e.target.closest("[data-startup-name]");
  if (name && name.classList.contains("truncated")) {
    try {
      await navigator.clipboard.writeText(name.dataset.startupName || "");
      showToast("Full name copied", "success");
    } catch (err) {
      showToast(`Could not copy name: ${err}`, "error");
    }
    return;
  }

  if (!e.target.closest(".startup-menu-wrap")) {
    closeStartupMenus();
  }

  const link = e.target.closest("[data-google-startup]");
  if (!link) return;
  e.preventDefault();
  try {
    await invoke("open_google_search", { query: link.dataset.googleStartup });
  } catch (err) {
    showToast(`Could not search online: ${err}`, "error");
  }
});

// ---------- Delegated button / checkbox handlers ----------
document.addEventListener("click", async (e) => {
  const t = e.target.closest("button");
  if (!t) return;
  const d = t.dataset;
  if (d.openUrl) {
    try {
      await invoke("open_https_url", { url: d.openUrl });
    } catch (err) {
      showToast(String(err), "error");
    }
    return;
  }
  if (d.copyText) {
    try {
      await navigator.clipboard.writeText(d.copyText);
      showToast("Copied", "success");
    } catch (err) {
      showToast(`Could not copy: ${err}`, "error");
    }
    return;
  }
  if (d.aboutClone) {
    setAboutClone(d.aboutClone);
    return;
  }
  if (d.aboutLib) {
    aboutLibKind = d.aboutLib;
    document.querySelectorAll("#about-lib-tabs [data-about-lib]").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.aboutLib === aboutLibKind);
    });
    filterAboutLibraries();
    return;
  }

  try {
    if (d.reconnectLetter) {
      t.disabled = true;
      t.textContent = "Connecting...";
      try {
        const msg = await invoke("reconnect_drive", {
          letter: d.reconnectLetter,
          remote: d.reconnectRemote,
        });
        showToast(msg, "success");
      } catch (err) {
        showToast(`Reconnect failed: ${err}`, "error");
      }
      loadHealth();
    } else if (d.pin) {
      closeStartupMenus();
      t.disabled = true;
      await invoke("pin_package", { id: d.pin });
      showToast(`Pinned ${d.pin}`, "success");
      state.updates = state.updates.filter((p) => p.id !== d.pin);
      state.selectedUpdateIds.delete(d.pin);
      renderUpdates();
      loadPinsAndHistory();
    } else if (d.unpin) {
      t.disabled = true;
      await invoke("unpin_package", { id: d.unpin });
      showToast(`Unpinned ${d.unpin}`, "success");
      await scanUpdates();
    } else if (d.updateMenu) {
      const wrap = t.closest(".startup-menu-wrap");
      const menu = wrap && wrap.querySelector(".startup-menu");
      const open = menu && menu.classList.contains("open");
      closeStartupMenus();
      if (menu && !open) {
        menu.classList.add("open");
        const rect = t.getBoundingClientRect();
        menu.classList.toggle("up", rect.bottom + 140 > window.innerHeight);
      }
    } else if (d.updateOne) {
      enqueueUpdates([d.updateOne]);
    } else if (d.unqueueUpdate) {
      state.updateQueue = state.updateQueue.filter((item) => item.id !== d.unqueueUpdate);
      delete state.updateRowStatus[d.unqueueUpdate];
      refreshUpdateQueueCount();
      renderUpdates();
    } else if (d.toggleExclude) {
      closeStartupMenus();
      const nextExcluded = d.excluded !== "true";
      await invoke("toggle_exclude", { id: d.toggleExclude, excluded: nextExcluded });
      const pkg = state.updates.find((p) => p.id === d.toggleExclude);
      if (pkg) pkg.excluded = nextExcluded;
      if (nextExcluded) state.selectedUpdateIds.delete(d.toggleExclude);
      renderUpdates();
      showToast(nextExcluded ? `Excluded ${d.toggleExclude}` : `Included ${d.toggleExclude}`);
    } else if (d.forceRetryHist) {
      enqueueUpdates([d.forceRetryHist], true);
    } else if (d.markKnown) {
      t.disabled = true;
      await invoke("mark_startup_known", { uniqueId: d.markKnown });
      const family = startupFamilyKey(d.markKnown);
      state.startupItems.forEach((entry) => {
        if (entry.unique_id === d.markKnown || (family && startupFamilyKey(entry.unique_id) === family)) {
          entry.is_new = false;
        }
      });
      refreshStartupRow();
      showToast(family ? "OneDrive startup tasks marked as known" : "Marked as known startup item", "success");
    } else if (d.startupMenu) {
      const wrap = t.closest(".startup-menu-wrap");
      const menu = wrap && wrap.querySelector(".startup-menu");
      const open = menu && menu.classList.contains("open");
      closeStartupMenus();
      if (menu && !open) {
        menu.classList.add("open");
        const rect = t.getBoundingClientRect();
        menu.classList.toggle("up", rect.bottom + 140 > window.innerHeight);
      }
    } else if (d.startupOpen) {
      closeStartupMenus();
      const item = findStartupItem(d.startupOpen);
      if (!item) return;
      const path = await invoke("startup_target_path", {
        command: item.command,
        source: item.source,
        rawKey: item.raw_key,
      });
      await invoke("reveal_path", { path });
    } else if (d.startupCopy) {
      closeStartupMenus();
      const item = findStartupItem(d.startupCopy);
      if (!item) return;
      await navigator.clipboard.writeText(item.command || "");
      showToast("Command copied", "success");
    } else if (d.openTab) {
      openTab(d.openTab);
    } else if (d.attention === "restart") {
      await restartPc();
    } else if (d.attention === "windows-security") {
      await invoke("open_windows_security");
    } else if (d.watchedRemove) {
      await removeWatchedApp(d.watchedRemove);
    } else if (d.watchedPick) {
      await addWatchedApp(d.watchedPick, d.watchedPickPath);
    } else if (d.taskPick) {
      await addMonitoredTask(d.taskPick);
    } else if (d.autorestartToggle) {
      const enable = d.enable === "true";
      const name = d.autorestartToggle;
      t.classList.toggle("on", enable);
      t.setAttribute("aria-checked", enable ? "true" : "false");
      t.dataset.enable = enable ? "false" : "true";
      const watched = (state.health?.watched_apps || []).find((w) => w.name === name);
      if (watched) watched.auto_restart = enable;
      try {
        await invoke("set_auto_restart", { name, enabled: enable });
        showToast(
          enable
            ? `${name} will restart automatically if it stops`
            : `Auto-restart off for ${name}`,
          "success"
        );
      } catch (err) {
        t.classList.toggle("on", !enable);
        t.setAttribute("aria-checked", enable ? "false" : "true");
        t.dataset.enable = enable ? "true" : "false";
        if (watched) watched.auto_restart = !enable;
        showToast(`Failed: ${err}`, "error");
      }
    } else if (d.startupToggle) {
      t.disabled = true;
      const enable = d.enable === "true";
      await invoke("set_startup_enabled", {
        source: d.source,
        rawKey: d.key,
        enabled: enable,
      });
      const item = findStartupItem(d.startupId);
      if (item) item.enabled = enable;
      refreshStartupRow();
      showToast(enable ? "Startup item enabled" : "Startup item disabled", "success");
    } else if (d.removeSource) {
      const source = d.removeSource;
      const rawKey = d.removeKey;
      closeStartupMenus();
      if (!(await askConfirm(`This removes the startup item.\n\n${rawKey}`, {
        title: "Remove this startup item?",
        confirmLabel: "Remove",
        tone: "danger",
      }))) return;
      t.disabled = true;
      await invoke("remove_startup", { source, rawKey });
      state.startupItems = state.startupItems.filter((item) => item.unique_id !== d.startupId);
      refreshStartupRow();
      showToast(`Removed startup item`, "success");
    } else if (d.reveal) {
      await invoke("reveal_path", { path: d.reveal });
    } else if (d.recycle) {
      if (!(await askConfirm(`This sends the item to the Recycle Bin.\n\n${d.recycle}`, {
        title: "Move to Recycle Bin?",
        confirmLabel: "Move",
        tone: "danger",
        icon: "recycle",
      }))) return;
      await invoke("recycle_path", { path: d.recycle });
      showToast("Moved to Recycle Bin", "success");
      forgetDiskSearchPath(d.recycle);
    } else if (d.ignoreLeftover) {
      await invoke("ignore_leftover", { path: d.ignoreLeftover });
      forgetDiskSearchPath(d.ignoreLeftover);
      showToast("Hidden from future scans", "success");
    } else if (d.startTask) {
      await invoke("start_task", { name: d.startTask });
      showToast(`Started ${d.startTask}`, "success");
      loadTaskMonitors();
    } else if (d.startIntegration) {
      await invoke("start_integration", { name: d.startIntegration });
      showToast(`Started ${d.startIntegration}`, "success");
      loadIntegrations();
    } else if (d.removeTask) {
      if (!(await askConfirm(`Stop watching the scheduled task ${d.removeTask}?`, {
        title: "Remove monitored task?",
        confirmLabel: "Remove",
        tone: "danger",
      }))) {
        t.disabled = false;
        return;
      }
      const names = (state.monitoredTasks || []).filter((name) => name !== d.removeTask);
      await invoke("update_monitored_tasks", { names });
      showToast(`Removed ${d.removeTask}`, "success");
      loadTaskMonitors();
    }
  } catch (err) {
    showToast(String(err), "error");
    t.disabled = false;
  }
});

// ---------- Background status from tray worker ----------
listen("background-status", (event) => {
  const p = event.payload;
  state.hubUpdates = p.updates;
  state.hubNewStartup = p.new_startup;
  const ub = document.getElementById("badge-updates");
  ub.textContent = p.updates;
  ub.classList.toggle("hidden", p.updates === 0);
  const sb = document.getElementById("badge-startup");
  sb.textContent = `${p.new_startup} NEW`;
  sb.classList.toggle("hidden", p.new_startup === 0);
  updateOverviewHub();
});

// ---------- Pins & history ----------
async function loadPinsAndHistory() {
  try {
    state.updatePins = await invoke("list_pins");
  } catch (err) {
    state.updatePins = [];
    showToast(`Could not read pins: ${err}`, "error");
  }

  try {
    state.updateHistory = await invoke("get_update_history");
  } catch (err) {
    state.updateHistory = [];
    showToast(`Could not load history: ${err}`, "error");
  }

  if (!updatesScanning) renderUpdates();
}

document.getElementById("btn-clear-history").addEventListener("click", async () => {
  await invoke("clear_update_history");
  loadPinsAndHistory();
});

// ---------- Disk tools ----------
let diskTabReady = false;

function initDiskTab() {
  if (!diskTabReady) {
    diskTabReady = true;
    loadDiskHealth();
  }
  populateDriveSelect();
  if (!lastLargeFileScan) renderLargeFileScan(null);
  if (lastLeftoverScan == null) renderLeftoverScan(null);
}

async function populateDriveSelect() {
  if (!state.health) await loadHealth();
  const sel = document.getElementById("lf-root");
  const dupSel = document.getElementById("dup-root");
  if (sel.options.length > 0) {
    if (!dupSel.options.length) dupSel.innerHTML = sel.innerHTML;
    return;
  }
  const drives = (state.health?.drives || []).filter((d) => d.drive_type === "Local Disk");
  sel.innerHTML = drives
    .map((d) => `<option value="${escapeHtml(d.letter)}\\">${escapeHtml(d.letter)} ${escapeHtml(d.label)}</option>`)
    .join("");
  dupSel.innerHTML = sel.innerHTML;
}

function diskHealthPercent(d) {
  if (d.wear_percent !== null && d.wear_percent !== undefined) {
    return Math.max(0, Math.min(100, 100 - Number(d.wear_percent)));
  }
  const health = (d.health || "").toLowerCase();
  if (health === "healthy") return 100;
  if (health === "warning") return 70;
  return 40;
}

function diskHealthBarClass(percent, healthy) {
  if (!healthy || percent < 70) return "bad";
  if (percent < 90) return "warn";
  return "ok";
}

function diskMediaLabel(d) {
  const media = (d.media_type || "").trim();
  const bus = (d.bus_type || "").trim();
  if (bus && media) return `${bus} ${media}`;
  return media || bus || "Drive";
}

function diskVolumeSummary(d) {
  const volumes = d.volumes || [];
  if (!volumes.length) return "";
  return volumes
    .map((v) => `${v.letter}${v.label ? ` ${v.label}` : ""}`.trim())
    .join(", ");
}

function diskFreeBytes(d) {
  return (d.volumes || []).reduce((sum, v) => sum + (Number(v.free) || 0), 0);
}

function diskIconSvg(d) {
  const media = `${d.media_type || ""} ${d.bus_type || ""}`.toLowerCase();
  if (media.includes("hdd") || media.includes("unspecified")) {
    return uiIcon("disk");
  }
  return `<span class="material-symbols-outlined ui-icon" aria-hidden="true">memory</span>`;
}

function diskHealthCardsHtml(disks) {
  return disks
    .map((d, index) => {
      const healthy = (d.health || "").toLowerCase() === "healthy";
      const percent = diskHealthPercent(d);
      const worn = d.wear_percent !== null && d.wear_percent !== undefined ? `${d.wear_percent}% worn` : healthy ? "0% worn" : d.health || "Unknown";
      const free = diskFreeBytes(d);
      const volumeLine = diskVolumeSummary(d);
      const hasTemp = d.temp_c !== null && d.temp_c !== undefined && Number(d.temp_c) > 0;
      const tempC = hasTemp ? Math.round(Number(d.temp_c)) : null;
      const midLabel = hasTemp ? "TEMP" : "POWER-ON";
      const midValue = hasTemp
        ? `${tempC}\u00B0C`
        : d.power_on_hours
          ? `${fmtNum(d.power_on_hours)} hrs`
          : "n/a";
      const tempClass = hasTemp && tempC >= 70 ? " disk-temp-hot" : hasTemp && tempC >= 60 ? " disk-temp-warm" : "";
      const details = [];
      if (d.operational) details.push(`Status: ${d.operational}`);
      if (d.bus_type) details.push(`Bus: ${d.bus_type}`);
      if (d.media_type) details.push(`Media: ${d.media_type}`);
      if (d.wear_percent !== null && d.wear_percent !== undefined) details.push(`Wear: ${d.wear_percent}%`);
      if (d.power_on_hours) details.push(`Power-on: ${fmtNum(d.power_on_hours)} hrs`);
      if (hasTemp) details.push(`Temp: ${tempC}\u00B0C`);
      const errs = (d.read_errors || 0) + (d.write_errors || 0);
      details.push(`I/O errors: ${fmtNum(errs)}`);
      return `
        <article class="disk-drive-card">
          <div class="disk-drive-top">
            <div class="disk-drive-id">
              <span class="disk-drive-icon" aria-hidden="true">${diskIconSvg(d)}</span>
              <div>
                <div class="disk-drive-name">${escapeHtml(d.name)}</div>
                <div class="disk-drive-meta">
                  ${volumeLine ? `<span>${escapeHtml(volumeLine)}</span>` : ""}
                  <span>${escapeHtml(diskMediaLabel(d))}</span>
                </div>
              </div>
            </div>
            <span class="pill ${healthy ? "pill-green" : "pill-red"}" title="${healthy ? "Windows reports this drive as healthy." : `Windows reports this drive as ${escapeHtml(d.health || "Unknown")}.`}"><span>${escapeHtml(d.health || "Unknown")}</span>${uiIcon(healthy ? "check" : "warning")}</span>
          </div>
          <div class="disk-metric-grid">
            <div class="disk-metric" title="Estimated remaining health from SMART wear and error data.">
              <div class="disk-metric-label">HEALTH</div>
              <div class="disk-metric-value">${Math.round(percent)}%</div>
              <div class="progress-track"><div class="progress-fill ${diskHealthBarClass(percent, healthy)}" style="width:${percent}%"></div></div>
              <div class="disk-metric-sub">${escapeHtml(worn)}</div>
            </div>
            <div class="disk-metric" title="${midLabel === "TEMP" ? "Current drive temperature." : "How many hours this drive has been powered on."}">
              <div class="disk-metric-label">${midLabel}</div>
              <div class="disk-metric-value${tempClass}">${escapeHtml(midValue)}</div>
              <div class="progress-track disk-metric-spacer"></div>
              <div class="disk-metric-sub">&nbsp;</div>
            </div>
            <div class="disk-metric" title="Total size of this physical disk, and free space on its volumes.">
              <div class="disk-metric-label">CAPACITY</div>
              <div class="disk-metric-value">${d.size ? formatBytes(d.size) : "n/a"}</div>
              <div class="progress-track disk-metric-spacer"></div>
              <div class="disk-metric-sub">${free ? `${formatBytes(free)} free` : "&nbsp;"}</div>
            </div>
          </div>
          <div class="disk-smart-toggle">
            <button type="button" data-smart-details="${index}" title="Show or hide SMART details such as bus, wear, temperature, and I/O errors.">SMART Details</button>
          </div>
          <div class="disk-smart-details hidden" id="disk-smart-${index}" title="SMART details for this drive.">${escapeHtml(details.join(" \u00B7 "))}</div>
        </article>`;
    })
    .join("");
}

function diskHealthMetricPhantomHtml() {
  return `<div class="disk-metric">
    <div class="disk-metric-label"><span class="phantom" style="width:48px"></span></div>
    <div class="disk-metric-value"><span class="phantom" style="width:42px;height:16px"></span></div>
    <div class="progress-track"><span class="phantom phantom-bar"></span></div>
    <div class="disk-metric-sub"><span class="phantom" style="width:54px"></span></div>
  </div>`;
}

function diskHealthLoadingHtml(count = 2) {
  const cards = Math.max(1, count);
  return Array.from({ length: cards }, () => `
    <article class="disk-drive-card phantom-row">
      <div class="disk-drive-top">
        <div class="disk-drive-id">
          <span class="phantom phantom-icon"></span>
          <div>
            <div class="disk-drive-name"><span class="phantom" style="width:132px"></span></div>
            <div class="disk-drive-meta"><span class="phantom" style="width:108px"></span></div>
          </div>
        </div>
        <span class="phantom disk-health-pill-phantom"></span>
      </div>
      <div class="disk-metric-grid">
        ${diskHealthMetricPhantomHtml()}
        ${diskHealthMetricPhantomHtml()}
        ${diskHealthMetricPhantomHtml()}
      </div>
      <div class="disk-smart-toggle"><span class="phantom" style="width:96px"></span></div>
    </article>`).join("");
}

async function loadDiskHealth() {
  if (diskHealthLoading) return;
  diskHealthLoading = true;
  const el = document.getElementById("disk-health-list");
  const keepVisible = Boolean(state.diskHealth?.length);
  if (!keepVisible) {
    el.innerHTML = diskHealthLoadingHtml(state.diskHealth?.length || 2);
  }
  try {
    const disks = await invoke("get_disk_health");
    state.diskHealth = disks;
    if (!disks.length) {
      el.innerHTML = `<div class="empty-state">No physical disks reported.</div>`;
      return;
    }
    el.innerHTML = diskHealthCardsHtml(disks);
  } catch (err) {
    if (!keepVisible) {
      el.innerHTML = `<div class="empty-state">Could not read drive health (some details need Admin): ${escapeHtml(err)}</div>`;
    }
  } finally {
    diskHealthLoading = false;
    updateOverviewHub();
  }
}

document.getElementById("btn-disk-health").addEventListener("click", loadDiskHealth);

document.getElementById("disk-health-list").addEventListener("click", (e) => {
  const btn = e.target.closest("[data-smart-details]");
  if (!btn) return;
  const panel = document.getElementById(`disk-smart-${btn.dataset.smartDetails}`);
  if (panel) panel.classList.toggle("hidden");
});

document.getElementById("lf-min-pills").addEventListener("click", (e) => {
  const btn = e.target.closest(".disk-threshold-btn");
  if (!btn) return;
  document.querySelectorAll(".disk-threshold-btn").forEach((el) => el.classList.toggle("active", el === btn));
  document.getElementById("lf-min").value = btn.dataset.min;
});

let largeFileScanRunning = false;
let leftoverScanRunning = false;
let lastLargeFileScan = null;
let lastLeftoverScan = null;
let largeFileScanSnapshot = null;
let leftoverScanSnapshot = null;
let largeFileStopRequested = false;
let leftoverStopRequested = false;
let diskSearchMode = "files";

function isScanStopped(err) {
  return String(err || "").toLowerCase().includes("scan stopped");
}

function diskScanRunning() {
  return largeFileScanRunning || leftoverScanRunning;
}

function diskScanButtonHtml() {
  return `${uiIcon("search")} Scan`;
}

function setDiskSearchMode(mode) {
  diskSearchMode = mode === "leftovers" ? "leftovers" : "files";
  document.querySelectorAll("#disk-search-modes .chip").forEach((chip) => {
    chip.classList.toggle("active", chip.dataset.diskSearch === diskSearchMode);
  });
  const filesMode = diskSearchMode === "files";
  document.getElementById("disk-search-file-fields")?.classList.toggle("hidden", !filesMode);
  document.getElementById("disk-finder-bar")?.classList.toggle("hidden", !filesMode);
  document.getElementById("disk-search-files-results")?.classList.toggle("hidden", !filesMode);
  document.getElementById("leftover-list")?.classList.toggle("hidden", filesMode);
  document.getElementById("btn-disk-ignore")?.classList.toggle("hidden", filesMode);
  const subtitle = document.getElementById("disk-search-subtitle");
  if (subtitle) {
    subtitle.textContent = filesMode
      ? "Scan a drive or folder to find the biggest space hogs. Recycle moves files and folders to the Recycle Bin."
      : "Finds orphaned folders from uninstalled programs unchanged for 30+ days. Recycle moves them to the Recycle Bin.";
  }
  const scanBtn = document.getElementById("btn-disk-scan");
  if (scanBtn) {
    scanBtn.title = filesMode
      ? "Scan the selected drive or folder for large files."
      : "Scan AppData and ProgramData for leftover folders.";
  }
  updateDiskSearchActions();
}

function setDiskScanUi(running) {
  const scanBtn = document.getElementById("btn-disk-scan");
  const stopBtn = document.getElementById("btn-disk-stop");
  if (scanBtn) {
    scanBtn.disabled = running;
    scanBtn.innerHTML = running ? spinnerHtml() : diskScanButtonHtml();
  }
  if (stopBtn) {
    stopBtn.classList.toggle("hidden", !running);
    stopBtn.disabled = false;
    stopBtn.innerHTML = `${uiIcon("stop")}Stop`;
  }
}

const tableSort = {
  updates: { key: "", dir: "asc" },
  startup: { key: "", dir: "asc" },
  logs: { key: "", dir: "desc" },
  libraries: { key: "", dir: "asc" },
};

function compareTableValues(a, b, dir) {
  const mul = dir === "asc" ? 1 : -1;
  if (typeof a === "number" && typeof b === "number") return (a - b) * mul;
  return String(a || "").localeCompare(String(b || ""), undefined, { numeric: true, sensitivity: "base" }) * mul;
}

function sortTableRows(rows, table, getters) {
  const spec = tableSort[table];
  if (!spec || !spec.key || !getters[spec.key]) return rows;
  const read = getters[spec.key];
  return [...rows].sort((a, b) => compareTableValues(read(a), read(b), spec.dir));
}

function setTableSort(table, key) {
  const current = tableSort[table];
  if (!current || !key) return;
  if (current.key === key) {
    current.dir = current.dir === "asc" ? "desc" : "asc";
  } else {
    current.key = key;
    current.dir = key === "time" || key === "status" ? "desc" : "asc";
  }
}

function tableSortMark(table, key) {
  const spec = tableSort[table];
  if (!spec || spec.key !== key) return "";
  return spec.dir === "asc" ? " ↑" : " ↓";
}

function tableSortButton(table, key, label, title, end = false) {
  const spec = tableSort[table] || { key: "" };
  const active = spec.key === key ? " active" : "";
  return `<button type="button" class="col-sort${active}${end ? " col-sort-end" : ""}" data-table-sort="${table}" data-sort-key="${key}" title="${title}">${label}${tableSortMark(table, key)}</button>`;
}

function applyTableSort(table) {
  if (table === "updates") renderUpdates();
  if (table === "startup") renderStartup();
  if (table === "logs") renderScheduleLog();
  if (table === "libraries") {
    renderAboutLibHead();
    filterAboutLibraries();
  }
}

const diskSort = {
  folders: { key: "size", dir: "desc" },
  files: { key: "size", dir: "desc" },
  leftovers: { key: "size", dir: "desc" },
};

const diskSelected = {
  folders: new Set(),
  files: new Set(),
  leftovers: new Set(),
};

function diskSortMark(table, key) {
  if (diskSort[table].key !== key) return "";
  return diskSort[table].dir === "asc" ? " ↑" : " ↓";
}

function diskSortButton(table, key, label, title, end = false) {
  const active = diskSort[table].key === key ? " active" : "";
  return `<button type="button" class="disk-sort${active}${end ? " disk-sort-end" : ""}" data-disk-sort="${table}" data-sort-key="${key}" title="${title}">${label}${diskSortMark(table, key)}</button>`;
}

function sortDiskRows(rows, table, getters) {
  const { key, dir } = diskSort[table];
  const mul = dir === "asc" ? 1 : -1;
  const read = getters[key] || getters.size;
  return [...rows].sort((a, b) => {
    const av = read(a);
    const bv = read(b);
    if (typeof av === "number" && typeof bv === "number") return (av - bv) * mul;
    return String(av || "").localeCompare(String(bv || ""), undefined, { sensitivity: "base" }) * mul;
  });
}

function setDiskSort(table, key) {
  const current = diskSort[table];
  if (!current) return;
  if (current.key === key) {
    current.dir = current.dir === "asc" ? "desc" : "asc";
  } else {
    current.key = key;
    current.dir = key === "name" || key === "path" || key === "location" || key === "modified" ? "asc" : "desc";
  }
  if (table === "leftovers" && lastLeftoverScan) renderLeftoverScan(lastLeftoverScan);
  if ((table === "folders" || table === "files") && lastLargeFileScan) renderLargeFileScan(lastLargeFileScan);
}

function diskSelectBox(kind, path, label) {
  const checked = diskSelected[kind].has(path) ? "checked" : "";
  return `<span><input type="checkbox" data-disk-select="${kind}" data-path="${escapeHtml(path)}" ${checked} aria-label="Select ${escapeHtml(label)}" title="Select ${escapeHtml(label)}." /></span>`;
}

function diskOpenButton(path) {
  return `<button type="button" class="icon-btn" data-reveal="${escapeHtml(path)}" title="Open this folder in File Explorer." aria-label="Open folder">${uiIcon("folder")}</button>`;
}

function diskSelectAllBox(kind, paths) {
  const selected = paths.filter((path) => diskSelected[kind].has(path)).length;
  const checked = paths.length > 0 && selected === paths.length ? "checked" : "";
  const disabled = paths.length ? "" : "disabled";
  return `<span><input type="checkbox" data-disk-select-all="${kind}" ${checked} ${disabled} aria-label="Select all visible ${kind}" title="Select or clear every row in this list." /></span>`;
}

function pruneDiskSelection(kind, paths) {
  const keep = new Set(paths);
  [...diskSelected[kind]].forEach((path) => {
    if (!keep.has(path)) diskSelected[kind].delete(path);
  });
}

function syncDiskSelectAll(kind) {
  const box = document.querySelector(`[data-disk-select-all="${kind}"]`);
  if (!(box instanceof HTMLInputElement)) return;
  const rows = [...document.querySelectorAll(`[data-disk-select="${kind}"]`)];
  const selected = rows.filter((input) => input.checked).length;
  box.checked = rows.length > 0 && selected === rows.length;
  box.indeterminate = selected > 0 && selected < rows.length;
}

function currentDiskSelection() {
  if (diskSearchMode === "leftovers") {
    return [...diskSelected.leftovers].map((path) => ({ kind: "leftovers", path }));
  }
  return [
    ...[...diskSelected.folders].map((path) => ({ kind: "folders", path })),
    ...[...diskSelected.files].map((path) => ({ kind: "files", path })),
  ];
}

function diskItemSize(kind, path) {
  if (kind === "leftovers") {
    return Number((lastLeftoverScan || []).find((item) => item.path === path)?.size || 0);
  }
  const list = kind === "folders" ? lastLargeFileScan?.folders : lastLargeFileScan?.files;
  return Number((list || []).find((item) => item.path === path)?.size || 0);
}

function selectedDiskBytes() {
  const selected = currentDiskSelection();
  const folderPaths = selected.filter((item) => item.kind === "folders").map((item) => item.path);
  return selected.reduce((sum, item) => {
    if (
      item.kind === "files" &&
      folderPaths.some((folder) => item.path.toLowerCase().startsWith(`${folder.replace(/\\+$/, "")}\\`.toLowerCase()))
    ) {
      return sum;
    }
    return sum + diskItemSize(item.kind, item.path);
  }, 0);
}

function updateDiskSearchActions() {
  const selected = currentDiskSelection();
  const count = selected.length;
  const countEl = document.getElementById("disk-search-selected-count");
  const ignoreBtn = document.getElementById("btn-disk-ignore");
  const recycleBtn = document.getElementById("btn-disk-recycle");
  if (countEl) countEl.textContent = `${count} selected, ${formatBytes(selectedDiskBytes())}`;
  if (ignoreBtn) ignoreBtn.disabled = diskSearchMode !== "leftovers" || count === 0;
  if (recycleBtn) recycleBtn.disabled = count === 0;
}

function setDiskRowSelected(kind, path, selected) {
  if (selected) diskSelected[kind].add(path);
  else diskSelected[kind].delete(path);
  const row = [...document.querySelectorAll(`.disk-table-row[data-disk-kind="${kind}"]`)].find(
    (item) => item.dataset.diskPath === path
  );
  if (row) row.classList.toggle("selected", selected);
  const box = row?.querySelector(`[data-disk-select="${kind}"]`);
  if (box instanceof HTMLInputElement) box.checked = selected;
  syncDiskSelectAll(kind);
  updateDiskSearchActions();
}

function diskTableShell(headClass, headHtml, bodyHtml) {
  return `<div class="disk-table">
    <div class="disk-table-head ${headClass}">${headHtml}</div>
    <div class="disk-table-body">${bodyHtml}</div>
  </div>`;
}

function diskEmptyBody(text) {
  return `<div class="disk-table-empty empty-state">${text}</div>`;
}

function diskPhantomRows(kind, count = 6) {
  return Array.from({ length: count }, (_, i) => {
    const name = `${46 + (i % 3) * 8}%`;
    const path = `${58 - (i % 3) * 6}%`;
    if (kind === "folders") {
      return `<div class="disk-table-row disk-folder-row phantom-row">
        <span class="phantom phantom-check"></span>
        <div class="disk-table-name">${phantomHtml(name)}</div>
        <strong class="disk-table-end">${phantomHtml("56px")}</strong>
        <span class="phantom phantom-icon"></span>
      </div>`;
    }
    if (kind === "leftovers") {
      return `<div class="disk-table-row disk-leftover-row phantom-row">
        <span class="phantom phantom-check"></span>
        <div class="disk-table-name">${phantomHtml(name)}</div>
        <span class="phantom disk-health-pill-phantom"></span>
        <div class="disk-table-path">${phantomHtml(path)}</div>
        <div class="disk-table-end">${phantomHtml("28px")}</div>
        <strong class="disk-table-end">${phantomHtml("52px")}</strong>
        <span class="phantom phantom-icon"></span>
      </div>`;
    }
    return `<div class="disk-table-row disk-file-row phantom-row">
      <span class="phantom phantom-check"></span>
      <div class="disk-table-name">
        <div>${phantomHtml(name)}</div>
        <div class="disk-table-path">${phantomHtml(path)}</div>
      </div>
      <div>${phantomHtml("72px")}</div>
      <strong class="disk-table-end">${phantomHtml("52px")}</strong>
      <span class="phantom phantom-icon"></span>
    </div>`;
  }).join("");
}

function diskLoadingBody(kind, count) {
  return diskPhantomRows(kind, count);
}

function forgetDiskSearchPath(path) {
  diskSelected.folders.delete(path);
  diskSelected.files.delete(path);
  diskSelected.leftovers.delete(path);
  if (lastLargeFileScan) {
    lastLargeFileScan.files = (lastLargeFileScan.files || []).filter((item) => item.path !== path);
    lastLargeFileScan.folders = (lastLargeFileScan.folders || []).filter((item) => item.path !== path);
    renderLargeFileScan(lastLargeFileScan);
  }
  if (lastLeftoverScan) {
    lastLeftoverScan = lastLeftoverScan.filter((item) => item.path !== path);
    renderLeftoverScan(lastLeftoverScan);
  }
  updateDiskSearchActions();
}

function renderLargeFileScan(r) {
  const foldersEl = document.getElementById("lf-folders");
  const filesEl = document.getElementById("lf-files");
  const summaryEl = document.getElementById("lf-summary");
  if (!r) {
    summaryEl.textContent = "";
    foldersEl.innerHTML = "";
    filesEl.innerHTML = diskTableShell(
      "disk-file-head",
      `${diskSelectAllBox("files", [])}
       <span>${diskSortButton("files", "name", `${uiIcon("file")}File`, "Sort files by name.")}</span>
       <span>${diskSortButton("files", "modified", "Modified", "Sort files by modified date.")}</span>
       <span>${diskSortButton("files", "size", "Size", "Sort files by size.", true)}</span>
       <span></span>`,
      diskEmptyBody("Scan a drive or folder to list large files.")
    );
    updateDiskSearchActions();
    return;
  }

  summaryEl.textContent = `${fmtNum(r.file_count)} files, ${formatBytes(r.total_bytes)} total in ${r.root}`;

  const folders = sortDiskRows(r.folders || [], "folders", {
    name: (f) => f.name,
    size: (f) => Number(f.size || 0),
  });
  pruneDiskSelection("folders", folders.map((f) => f.path));
  foldersEl.innerHTML = folders.length
    ? `<div class="sub-heading">Biggest folders</div>` +
      diskTableShell(
        "disk-folder-row",
        `${diskSelectAllBox("folders", folders.map((f) => f.path))}
         <span>${diskSortButton("folders", "name", `${uiIcon("folder")}Folder`, "Sort folders by name.")}</span>
         <span>${diskSortButton("folders", "size", "Size", "Sort folders by size.", true)}</span>
         <span></span>`,
        folders
          .map((f) => {
            const selected = diskSelected.folders.has(f.path);
            return `<div class="disk-table-row disk-folder-row${selected ? " selected" : ""}" data-disk-kind="folders" data-disk-path="${escapeHtml(f.path)}">
              ${diskSelectBox("folders", f.path, f.name)}
              <div class="disk-table-name" title="${escapeHtml(f.path)}">${escapeHtml(f.name)}</div>
              <strong class="clean-size disk-table-end">${formatBytes(f.size)}</strong>
              ${diskOpenButton(f.path)}
            </div>`;
          })
          .join("")
      )
    : "";
  syncDiskSelectAll("folders");

  const files = sortDiskRows(r.files || [], "files", {
    name: (f) => f.path.split("\\").pop(),
    path: (f) => f.path,
    modified: (f) => f.modified || "",
    size: (f) => Number(f.size || 0),
  });
  pruneDiskSelection("files", files.map((f) => f.path));
  filesEl.innerHTML =
    `<div class="sub-heading">Largest files (${files.length})</div>` +
    diskTableShell(
      "disk-file-head",
      `${diskSelectAllBox("files", files.map((f) => f.path))}
       <span>${diskSortButton("files", "name", `${uiIcon("file")}File`, "Sort files by name.")}</span>
       <span>${diskSortButton("files", "modified", "Modified", "Sort files by modified date.")}</span>
       <span>${diskSortButton("files", "size", "Size", "Sort files by size.", true)}</span>
       <span></span>`,
      files.length
        ? files
            .map((f) => {
              const name = f.path.split("\\").pop();
              const selected = diskSelected.files.has(f.path);
              return `<div class="disk-table-row disk-file-row${selected ? " selected" : ""}" data-disk-kind="files" data-disk-path="${escapeHtml(f.path)}">
                ${diskSelectBox("files", f.path, name)}
                <div class="disk-table-name">
                  <div>${escapeHtml(name)}</div>
                  <div class="disk-table-path" title="${escapeHtml(f.path)}">${escapeHtml(f.path)}</div>
                </div>
                <div class="disk-table-path" title="${escapeHtml(f.modified || "")}">${escapeHtml(f.modified || "")}</div>
                <strong class="clean-size disk-table-end">${formatBytes(f.size)}</strong>
                ${diskOpenButton(f.path)}
              </div>`;
            })
            .join("")
        : diskEmptyBody("No files over this size.")
    );
  syncDiskSelectAll("files");
  updateDiskSearchActions();
}

function shortLeftoverPath(item) {
  return `...\\${item.location}\\${item.name}`;
}

function leftoverSummaryText(list) {
  if (!list) return "";
  const total = list.reduce((sum, item) => sum + Number(item.size || 0), 0);
  return `${fmtNum(list.length)} folders, ${formatBytes(total)} total`;
}

function renderLeftoverScan(list) {
  const el = document.getElementById("leftover-list");
  el.classList.remove("compact-list");
  const rows = sortDiskRows(list || [], "leftovers", {
    name: (l) => l.name,
    location: (l) => l.location,
    path: (l) => l.path,
    age: (l) => Number(l.age_days || 0),
    size: (l) => Number(l.size || 0),
  });
  pruneDiskSelection("leftovers", rows.map((l) => l.path));
  const emptyText = list == null ? "Scan AppData and ProgramData to list leftover folders." : "No likely leftovers found.";
  const summary = leftoverSummaryText(list);
  el.innerHTML = `${summary ? `<div class="muted lf-summary" title="Total leftover folders and space found by this scan.">${escapeHtml(summary)}</div>` : ""}${diskTableShell(
    "disk-leftover-head",
    `${diskSelectAllBox("leftovers", rows.map((l) => l.path))}
     <span>${diskSortButton("leftovers", "name", `${uiIcon("folder")}Folder`, "Sort leftover folders by name.")}</span>
     <span>${diskSortButton("leftovers", "location", "Location", "Sort leftover folders by location.")}</span>
     <span>${diskSortButton("leftovers", "path", "Path", "Sort leftover folders by path.")}</span>
     <span>${diskSortButton("leftovers", "age", "Age", "Sort leftover folders by how long they have been untouched.", true)}</span>
     <span>${diskSortButton("leftovers", "size", "Size", "Sort leftover folders by size.", true)}</span>
     <span></span>`,
    rows.length
      ? rows
          .map((l) => {
            const selected = diskSelected.leftovers.has(l.path);
            return `<div class="disk-table-row disk-leftover-row${selected ? " selected" : ""}" data-disk-kind="leftovers" data-disk-path="${escapeHtml(l.path)}">
              ${diskSelectBox("leftovers", l.path, l.name)}
              <div class="disk-table-name">${escapeHtml(l.name)}</div>
              <span class="pill pill-blue" title="This leftover folder was found in ${escapeHtml(l.location)}.">${escapeHtml(l.location)}</span>
              <div class="disk-table-path" title="${escapeHtml(l.path)}">${escapeHtml(shortLeftoverPath(l))}</div>
              <div class="disk-table-end" title="Untouched for ${l.age_days} days.">${l.age_days}d</div>
              <strong class="clean-size disk-table-end">${formatBytes(l.size)}</strong>
              ${diskOpenButton(l.path)}
            </div>`;
          })
          .join("")
      : diskEmptyBody(emptyText)
  )}`;
  syncDiskSelectAll("leftovers");
  updateDiskSearchActions();
}

function renderDiskSearchLoading() {
  if (diskSearchMode === "leftovers") {
    document.getElementById("leftover-list").innerHTML = diskTableShell(
      "disk-leftover-head",
      `${diskSelectAllBox("leftovers", [])}
       <span>${diskSortButton("leftovers", "name", `${uiIcon("folder")}Folder`, "Sort leftover folders by name.")}</span>
       <span>${diskSortButton("leftovers", "location", "Location", "Sort leftover folders by location.")}</span>
       <span>${diskSortButton("leftovers", "path", "Path", "Sort leftover folders by path.")}</span>
       <span>${diskSortButton("leftovers", "age", "Age", "Sort leftover folders by how long they have been untouched.", true)}</span>
       <span>${diskSortButton("leftovers", "size", "Size", "Sort leftover folders by size.", true)}</span>
       <span></span>`,
      diskLoadingBody("leftovers", 8)
    );
    return;
  }
  document.getElementById("lf-folders").innerHTML = "";
  document.getElementById("lf-files").innerHTML = diskTableShell(
    "disk-file-head",
    `${diskSelectAllBox("files", [])}
     <span>${diskSortButton("files", "name", `${uiIcon("file")}File`, "Sort files by name.")}</span>
     <span>${diskSortButton("files", "modified", "Modified", "Sort files by modified date.")}</span>
     <span>${diskSortButton("files", "size", "Size", "Sort files by size.", true)}</span>
     <span></span>`,
    diskLoadingBody("files", 8)
  );
}

async function recycleSelectedDiskItems() {
  const selected = currentDiskSelection();
  if (!selected.length) return;
  const paths = [...new Set(selected.map((item) => item.path))].sort((a, b) => a.length - b.length);
  const message =
    paths.length === 1
      ? `This sends the item to the Recycle Bin.\n\n${paths[0]}`
      : `This sends ${paths.length} items to the Recycle Bin.`;
  if (!(await askConfirm(message, {
    title: paths.length === 1 ? "Move to Recycle Bin?" : "Move selected items to Recycle Bin?",
    confirmLabel: "Move",
    tone: "danger",
    icon: "recycle",
  }))) return;
  const recycled = [];
  for (const path of paths) {
    if (recycled.some((parent) => path.toLowerCase().startsWith(`${parent.replace(/\\+$/, "")}\\`.toLowerCase()))) {
      forgetDiskSearchPath(path);
      continue;
    }
    await invoke("recycle_path", { path });
    recycled.push(path);
    forgetDiskSearchPath(path);
  }
  showToast(paths.length === 1 ? "Moved to Recycle Bin" : `Moved ${paths.length} items to Recycle Bin`, "success");
}

async function ignoreSelectedLeftovers() {
  const paths = [...diskSelected.leftovers];
  if (!paths.length) return;
  for (const path of paths) {
    await invoke("ignore_leftover", { path });
    forgetDiskSearchPath(path);
  }
  showToast(paths.length === 1 ? "Hidden from future scans" : `Hid ${paths.length} folders from future scans`, "success");
}

document.getElementById("disk-search-modes").addEventListener("click", (e) => {
  const chip = e.target.closest("[data-disk-search]");
  if (!chip) return;
  setDiskSearchMode(chip.dataset.diskSearch);
});

document.querySelector(".disk-search-card")?.addEventListener("click", (e) => {
  const sortBtn = e.target.closest("[data-disk-sort]");
  if (sortBtn) {
    setDiskSort(sortBtn.dataset.diskSort, sortBtn.dataset.sortKey);
    return;
  }
  if (e.target.closest("input, button")) return;
  const row = e.target.closest(".disk-table-row[data-disk-path]");
  if (!row) return;
  const kind = row.dataset.diskKind;
  const path = row.dataset.diskPath;
  if (!kind || !path) return;
  setDiskRowSelected(kind, path, !diskSelected[kind].has(path));
});

document.querySelector(".disk-search-card")?.addEventListener("change", (e) => {
  const target = e.target;
  if (!(target instanceof HTMLInputElement) || target.type !== "checkbox") return;
  if (target.dataset.diskSelectAll) {
    const kind = target.dataset.diskSelectAll;
    const checked = target.checked;
    document.querySelectorAll(`[data-disk-select="${kind}"]`).forEach((box) => {
      if (!(box instanceof HTMLInputElement) || !box.dataset.path) return;
      setDiskRowSelected(kind, box.dataset.path, checked);
    });
    target.checked = checked;
    target.indeterminate = false;
    return;
  }
  if (target.dataset.diskSelect && target.dataset.path) {
    setDiskRowSelected(target.dataset.diskSelect, target.dataset.path, target.checked);
  }
});

document.getElementById("btn-disk-recycle")?.addEventListener("click", () => {
  recycleSelectedDiskItems().catch((err) => showToast(String(err), "error"));
});
document.getElementById("btn-disk-ignore")?.addEventListener("click", () => {
  ignoreSelectedLeftovers().catch((err) => showToast(String(err), "error"));
});

async function scanLargeFiles() {
  if (diskScanRunning()) return;
  const custom = document.getElementById("lf-custom").value.trim();
  const root = custom || document.getElementById("lf-root").value;
  const minMb = parseInt(document.getElementById("lf-min").value, 10) || 100;
  if (!root) {
    showToast("Pick a drive or enter a folder path", "error");
    return;
  }
  largeFileScanRunning = true;
  largeFileStopRequested = false;
  largeFileScanSnapshot = {
    summary: document.getElementById("lf-summary").innerHTML,
    folders: document.getElementById("lf-folders").innerHTML,
    files: document.getElementById("lf-files").innerHTML,
    hadResults: Boolean(lastLargeFileScan),
  };
  setDiskScanUi(true);
  document.getElementById("lf-summary").innerHTML = `<span class="loading-inline">${spinnerHtml()}${phantomHtml("220px")}</span>`;
  renderDiskSearchLoading();
  try {
    const r = await invoke("scan_large_files", { root, minMb });
    if (largeFileStopRequested) {
      throw "Scan stopped";
    }
    lastLargeFileScan = r;
    diskSelected.folders.clear();
    diskSelected.files.clear();
    renderLargeFileScan(r);
  } catch (err) {
    if (isScanStopped(err) || largeFileStopRequested) {
      if (largeFileScanSnapshot?.hadResults) {
        renderLargeFileScan(lastLargeFileScan);
      } else {
        document.getElementById("lf-summary").textContent = "Scan stopped.";
        renderLargeFileScan(null);
      }
      showToast("Large file scan stopped");
    } else {
      renderLargeFileScan(lastLargeFileScan);
      showToast(`Scan failed: ${err}`, "error");
    }
  } finally {
    largeFileScanRunning = false;
    setDiskScanUi(false);
  }
}

document.getElementById("btn-disk-scan").addEventListener("click", () => {
  if (diskSearchMode === "leftovers") scanLeftovers();
  else scanLargeFiles();
});

document.getElementById("btn-disk-stop").addEventListener("click", async () => {
  const stopBtn = document.getElementById("btn-disk-stop");
  if (!diskScanRunning() || !stopBtn) return;
  stopBtn.disabled = true;
  stopBtn.innerHTML = `${spinnerHtml()}Stopping`;
  try {
    if (largeFileScanRunning) {
      largeFileStopRequested = true;
      await invoke("stop_large_file_scan");
    }
    if (leftoverScanRunning) {
      leftoverStopRequested = true;
      await invoke("stop_leftover_scan");
    }
  } catch (err) {
    stopBtn.disabled = false;
    stopBtn.innerHTML = `${uiIcon("stop")}Stop`;
    showToast(`Could not stop the scan: ${err}`, "error");
  }
});

async function scanLeftovers() {
  if (diskScanRunning()) return;
  const el = document.getElementById("leftover-list");
  leftoverScanRunning = true;
  leftoverStopRequested = false;
  leftoverScanSnapshot = {
    html: el.innerHTML,
    hadResults: lastLeftoverScan != null,
  };
  setDiskScanUi(true);
  el.classList.remove("compact-list");
  renderDiskSearchLoading();
  try {
    const list = await invoke("scan_leftovers");
    if (leftoverStopRequested) {
      throw "Scan stopped";
    }
    lastLeftoverScan = list;
    diskSelected.leftovers.clear();
    renderLeftoverScan(list);
  } catch (err) {
    if (isScanStopped(err) || leftoverStopRequested) {
      if (leftoverScanSnapshot?.hadResults) {
        renderLeftoverScan(lastLeftoverScan);
      } else {
        el.classList.remove("compact-list");
        renderLeftoverScan(null);
      }
      showToast("Leftover scan stopped");
    } else {
      renderLeftoverScan(lastLeftoverScan);
      showToast(`Scan failed: ${err}`, "error");
    }
  } finally {
    leftoverScanRunning = false;
    setDiskScanUi(false);
  }
}

// ---------- Tools & Health ----------
function toolsIconHtml(name, path) {
  const letter = escapeHtml((name || "?").trim().charAt(0).toUpperCase() || "?");
  return `
        <span class="startup-icon tools-row-icon">
          <span class="startup-icon-fallback">${letter}</span>
          <img data-tools-icon="${escapeHtml(name)}" data-tools-path="${escapeHtml(path || "")}" alt="" />
        </span>`;
}

async function fillToolsIcons() {
  const images = Array.from(document.querySelectorAll("#integration-list [data-tools-icon]"));
  for (const img of images) {
    const path = img.dataset.toolsPath || img.dataset.toolsIcon;
    if (!path) continue;
    const key = `tools::${path}`;
    if (startupIconCache[key]) {
      applyStartupIcon(img, startupIconCache[key]);
      continue;
    }
    try {
      const data = await invoke("startup_icon", {
        command: path,
        source: "HKCU Run",
        rawKey: img.dataset.toolsIcon,
      });
      if (data) {
        startupIconCache[key] = data;
        if (img.isConnected) applyStartupIcon(img, data);
      }
    } catch {
      // Keep the letter fallback if Windows cannot read an icon.
    }
  }
}

function formatHoursLabel(hours) {
  const n = Number(hours) || 6;
  return n === 1 ? "Every 1 hour" : `Every ${n} hours`;
}

function setHoursValue(hours) {
  const n = Math.min(168, Math.max(1, Number(hours) || 6));
  const select = document.getElementById("set-hours");
  if (!select) return;
  if (![...select.options].some((opt) => Number(opt.value) === n)) {
    const option = document.createElement("option");
    option.value = String(n);
    option.textContent = formatHoursLabel(n);
    const next = [...select.options].find((opt) => Number(opt.value) > n);
    select.insertBefore(option, next || null);
  }
  select.value = String(n);
}

function formatWatchdogIntervalLabel(seconds) {
  const n = Number(seconds) || 60;
  if (n < 60) return n === 1 ? "Every 1 second" : `Every ${n} seconds`;
  if (n % 60 === 0) {
    const minutes = n / 60;
    return minutes === 1 ? "Every 1 minute" : `Every ${minutes} minutes`;
  }
  return `Every ${n} seconds`;
}

function setWatchdogIntervalValue(seconds) {
  const n = Math.min(3600, Math.max(15, Number(seconds) || 60));
  const select = document.getElementById("set-watchdog-interval");
  if (!select) return;
  if (![...select.options].some((opt) => Number(opt.value) === n)) {
    const option = document.createElement("option");
    option.value = String(n);
    option.textContent = formatWatchdogIntervalLabel(n);
    const next = [...select.options].find((opt) => Number(opt.value) > n);
    select.insertBefore(option, next || null);
  }
  select.value = String(n);
}

const INTEGRATION_INSTALL = {
  Everything: {
    url: "https://www.voidtools.com/downloads/",
    title: "Open the Everything download page.",
  },
  Windhawk: {
    url: "https://windhawk.net/",
    title: "Open the Windhawk install page.",
  },
  "Windhawk: Better file sizes": {
    url: "https://windhawk.net/mods/explorer-details-better-file-sizes",
    title: "Open the Better file sizes install page.",
  },
};

async function loadIntegrations() {
  const el = document.getElementById("integration-list");
  el.innerHTML = loadingPanelHtml("tools", 2);
  try {
    const items = await invoke("get_integrations");
    el.innerHTML = items
      .map((i) => {
        const cls = i.level === "ok" ? "pill-green" : i.level === "warn" ? "pill-warn" : "pill-blue";
        const label = i.level === "ok" ? "OK" : i.level === "warn" ? "Attention" : "Info";
        const install = INTEGRATION_INSTALL[i.name];
        const installed = Boolean(i.exe_path) || i.name === "Windhawk: Better file sizes";
        const installLink = install && !installed
          ? `<button type="button" class="pill pill-blue" data-open-url="${escapeHtml(install.url)}" title="${escapeHtml(install.title)}">Install${uiIcon("download")}</button>`
          : "";
        const start = i.can_start
          ? `<button class="btn btn-secondary btn-sm" data-start-integration="${escapeHtml(i.name)}" title="Start ${escapeHtml(i.name)} now.">Start</button>`
          : "";
        return `
        <div class="tools-row" title="${escapeHtml(i.message)}">
          ${toolsIconHtml(i.name, i.exe_path)}
          <div class="row-main">
            <div class="row-title">${escapeHtml(i.name)}</div>
            <div class="row-sub" style="white-space:normal">${escapeHtml(i.message)}</div>
          </div>
          <div class="row-actions">
            <span class="pill ${cls}" title="${label === "OK" ? "This integration looks healthy." : label === "Attention" ? "This integration needs a look." : "This is informational."}">${label}</span>
            ${installLink}
            ${start}
          </div>
        </div>`;
      })
      .join("");
    fillToolsIcons();
  } catch (err) {
    el.innerHTML = `<div class="empty-state">Check failed: ${escapeHtml(err)}</div>`;
  }
}

async function loadTaskMonitors() {
  const el = document.getElementById("task-monitor-list");
  el.innerHTML = loadingPanelHtml("tools", 2);
  try {
    const tasks = await invoke("get_task_monitors");
    el.innerHTML = tasks.length
      ? tasks
          .map((t) => {
            let pill = `<span class="pill pill-red" title="No scheduled task with this name was found.">Not found</span>`;
            let action = "";
            if (t.exists) {
              const running = (t.state || "").toLowerCase() === "running";
              pill = running
                ? `<span class="pill pill-green" title="This scheduled task is running.">Running</span>`
                : `<span class="pill pill-warn" title="This scheduled task is ${escapeHtml(t.state || "Stopped")}.">${escapeHtml(t.state || "Stopped")}</span>`;
              if (!running) {
                action = `<button class="btn btn-subtle btn-sm" data-start-task="${escapeHtml(t.name)}" title="Start the ${escapeHtml(t.name)} scheduled task now.">${uiIcon("play")}Start</button>`;
              }
            }
            const sub = t.exists
              ? `Last run: ${t.last_run || "never"}${t.state ? ` · ${escapeHtml(t.state)}` : ""}`
              : "No scheduled task with this name";
            return `
          <div class="tools-row">
            <div class="row-main">
              <div class="row-title">${escapeHtml(t.name)}</div>
              <div class="row-sub">${sub}</div>
            </div>
            <div class="row-actions">
              ${pill}${action}
              <button type="button" class="icon-btn" data-remove-task="${escapeHtml(t.name)}" title="Stop watching ${escapeHtml(t.name)}." aria-label="Remove ${escapeHtml(t.name)}">${uiIcon("close")}</button>
            </div>
          </div>`;
          })
          .join("")
      : `<div class="empty-state">No tasks monitored. Add one below.</div>`;
    state.monitoredTasks = tasks.map((t) => t.name);
    if (state.taskModalOpen) renderTaskSuggestions();
  } catch (err) {
    el.innerHTML = `<div class="empty-state">Check failed: ${escapeHtml(err)}</div>`;
  }
}

function cleanTaskName(raw) {
  return String(raw || "").trim();
}

function taskSuggestions() {
  const query = cleanTaskName(document.getElementById("task-search")?.value || "").toLowerCase();
  const watched = new Set((state.monitoredTasks || []).map((name) => name.toLowerCase()));
  return (state.scheduledTasks || [])
    .filter((task) => !watched.has(String(task.name || "").toLowerCase()))
    .filter((task) => !query || String(task.name || "").toLowerCase().includes(query));
}

function renderTaskSuggestions() {
  const box = document.getElementById("task-suggestions");
  if (!box) return;
  const query = cleanTaskName(document.getElementById("task-search")?.value || "");
  const matches = taskSuggestions();
  const typedName = cleanTaskName(query);
  const watched = new Set((state.monitoredTasks || []).map((name) => name.toLowerCase()));
  const typedAlreadyListed = matches.some((task) => String(task.name || "").toLowerCase() === typedName.toLowerCase());
  const typedRow =
    typedName && !typedAlreadyListed && !watched.has(typedName.toLowerCase())
      ? `
      <div class="watched-suggestion">
        ${toolsIconHtml(typedName, "")}
        <span class="watched-name">${escapeHtml(typedName)}</span>
        <button type="button" class="btn btn-secondary btn-sm" data-task-pick="${escapeHtml(typedName)}" title="Watch ${escapeHtml(typedName)} even if it is not in the scheduled task list.">${uiIcon("plus")}Add</button>
      </div>`
      : "";

  if (matches.length === 0 && !typedRow) {
    box.innerHTML = query
      ? `<div class="empty-state">No scheduled task matches that name.</div>`
      : `<div class="empty-state">No other scheduled tasks to add.</div>`;
    return;
  }

  box.innerHTML =
    typedRow +
    matches
      .map(
        (task) => `
      <div class="watched-suggestion">
        ${toolsIconHtml(task.name, task.exe_path)}
        <span class="watched-name">${escapeHtml(task.name)}</span>
        <span class="pill ${String(task.state || "").toLowerCase() === "running" ? "pill-green" : "pill-muted"}">${escapeHtml(task.state || "Ready")}</span>
        <button type="button" class="btn btn-secondary btn-sm" data-task-pick="${escapeHtml(task.name)}" title="Add ${escapeHtml(task.name)} to the monitored tasks.">${uiIcon("plus")}Add</button>
      </div>`
      )
      .join("");
  fillTaskIcons();
}

async function fillTaskIcons() {
  const images = Array.from(document.querySelectorAll("#task-suggestions [data-tools-icon]"));
  for (const img of images) {
    const path = img.dataset.toolsPath || "";
    if (!path) continue;
    const key = `task::${path}`;
    if (startupIconCache[key]) {
      applyStartupIcon(img, startupIconCache[key]);
      continue;
    }
    try {
      const data = await invoke("startup_icon", {
        command: path,
        source: "HKCU Run",
        rawKey: img.dataset.toolsIcon,
      });
      if (data) {
        startupIconCache[key] = data;
        if (img.isConnected) applyStartupIcon(img, data);
      }
    } catch {
      // Keep the letter fallback if Windows cannot read an icon.
    }
  }
}

async function addMonitoredTask(rawName) {
  const name = cleanTaskName(rawName);
  if (!name) {
    showToast("Type a scheduled task name to watch", "error");
    return;
  }
  const names = state.monitoredTasks || [];
  if (names.some((item) => item.toLowerCase() === name.toLowerCase())) {
    showToast(`${name} is already watched`);
    return;
  }
  try {
    await invoke("update_monitored_tasks", { names: names.concat(name) });
    state.monitoredTasks = names.concat(name);
    showToast(`Watching ${name}`, "success");
    await loadTaskMonitors();
    if (state.taskModalOpen) document.getElementById("task-search")?.focus();
  } catch (err) {
    showToast(`Failed to add: ${err}`, "error");
  }
}

async function openTaskModal() {
  state.taskModalOpen = true;
  document.getElementById("task-modal").classList.remove("hidden");
  const box = document.getElementById("task-suggestions");
  if (box) box.innerHTML = loadingPanelHtml("suggestion", 5);
  try {
    state.scheduledTasks = await invoke("list_scheduled_tasks");
  } catch (err) {
    state.scheduledTasks = [];
    showToast(`Could not list scheduled tasks: ${err}`, "error");
  }
  renderTaskSuggestions();
  document.getElementById("task-search")?.focus();
}

function closeTaskModal() {
  state.taskModalOpen = false;
  document.getElementById("task-modal").classList.add("hidden");
  const search = document.getElementById("task-search");
  if (search) {
    search.value = "";
    search.dispatchEvent(new Event("input", { bubbles: true }));
  }
}

async function loadRestoreStatus() {
  const el = document.getElementById("restore-status");
  if (!el) return;
  try {
    const status = await invoke("get_restore_status");
    const protection = status.enabled ? "Enabled" : "Disabled";
    const last = status.last_point ? status.last_point : "none yet";
    el.textContent = `System Protection: ${protection} · Last Point: ${last}`;
  } catch {
    el.textContent = "System Protection: could not be checked.";
  }
}

async function loadSettingsForm() {
  if (settingsSaving) return;
  try {
    const s = await invoke("get_settings");
    if (settingsSaving) return;
    document.getElementById("set-autostart").checked = s.autostart;
    document.getElementById("set-tray").checked = s.close_to_tray;
    document.getElementById("set-notify").checked = s.notifications_enabled;
    document.getElementById("set-restore").checked = s.restore_point_before_updates;
    setHoursValue(s.background_check_hours);
    setWatchdogIntervalValue(s.watchdog_interval_seconds);
    applyAppearanceForm(s);
  } catch (err) {
    showToast(`Could not load settings: ${err}`, "error");
  }
}

function setChoice(rowId, value) {
  document.querySelectorAll(`#${rowId} .choice-btn`).forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.value === value);
  });
}

function getChoice(rowId, fallback) {
  return document.querySelector(`#${rowId} .choice-btn.active`)?.dataset.value || fallback;
}

function applyAppearanceForm(s) {
  const theme = s.theme_mode === "light" || s.theme_mode === "dark" ? s.theme_mode : "system";
  const color = s.color_mode === "custom" ? "custom" : "system";
  const accent = /^#[0-9a-fA-F]{6}$/.test(s.custom_accent || "") ? s.custom_accent : "#0078d4";
  setChoice("set-theme", theme);
  setChoice("set-color", color);
  const picker = document.getElementById("set-custom-color");
  const label = document.getElementById("set-custom-color-label");
  const field = document.getElementById("set-custom-color-field");
  if (picker) picker.value = accent;
  if (label) label.textContent = accent;
  if (field) field.classList.toggle("hidden", color !== "custom");
}

async function saveSettingsFromForm(showSuccess = false) {
  const hours = parseInt(document.getElementById("set-hours").value, 10);
  const watchdogSeconds = parseInt(document.getElementById("set-watchdog-interval").value, 10);
  const settings = {
    autostart: document.getElementById("set-autostart").checked,
    close_to_tray: document.getElementById("set-tray").checked,
    notifications_enabled: document.getElementById("set-notify").checked,
    restore_point_before_updates: document.getElementById("set-restore").checked,
    background_check_hours: Number.isFinite(hours) && hours > 0 ? hours : 6,
    watchdog_interval_seconds: Number.isFinite(watchdogSeconds) && watchdogSeconds > 0 ? watchdogSeconds : 60,
    theme_mode: getChoice("set-theme", "system"),
    color_mode: getChoice("set-color", "system"),
    custom_accent: document.getElementById("set-custom-color")?.value || "#0078d4",
  };
  settingsSaving = true;
  try {
    await invoke("save_settings", { settings });
    await loadSystemTheme();
    if (showSuccess) showToast("Settings saved", "success");
  } catch (err) {
    showToast(`Failed to save settings: ${err}`, "error");
    settingsSaving = false;
    await loadSettingsForm();
    return;
  } finally {
    settingsSaving = false;
  }
}

function loadToolsTab() {
  toolsLoaded = true;
  loadIntegrations();
  loadTaskMonitors();
  loadRestoreStatus();
}

document.getElementById("btn-tools-refresh").addEventListener("click", loadToolsTab);

document.getElementById("btn-add-task").addEventListener("click", () => {
  openTaskModal();
});
document.getElementById("btn-close-task-modal").addEventListener("click", closeTaskModal);
document.getElementById("task-modal-backdrop").addEventListener("click", closeTaskModal);
document.getElementById("task-search").addEventListener("input", () => {
  if (state.taskModalOpen) renderTaskSuggestions();
});
document.getElementById("task-search").addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    e.preventDefault();
    addMonitoredTask(e.target.value);
  }
});

["set-autostart", "set-tray", "set-notify", "set-restore", "set-hours", "set-watchdog-interval"].forEach((id) => {
  document.getElementById(id).addEventListener("change", () => saveSettingsFromForm());
});
document.querySelectorAll("#set-theme .choice-btn, #set-color .choice-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    setChoice(btn.parentElement.id, btn.dataset.value);
    applyAppearanceForm({
      theme_mode: getChoice("set-theme", "system"),
      color_mode: getChoice("set-color", "system"),
      custom_accent: document.getElementById("set-custom-color").value,
    });
    saveSettingsFromForm();
  });
});
document.getElementById("set-custom-color").addEventListener("input", () => {
  const accent = document.getElementById("set-custom-color").value;
  document.getElementById("set-custom-color-label").textContent = accent;
  saveSettingsFromForm();
});

document.getElementById("btn-restore-point").addEventListener("click", async () => {
  const btn = document.getElementById("btn-restore-point");
  btn.disabled = true;
  btn.innerHTML = `${spinnerHtml()}Creating...`;
  try {
    const msg = await invoke("create_restore_point");
    showToast(msg, "success");
    loadRestoreStatus();
  } catch (err) {
    showToast(String(err), "error");
  } finally {
    btn.disabled = false;
    btn.innerHTML = `${uiIcon("restore")}Create Restore Point Now`;
  }
});

document.getElementById("btn-export").addEventListener("click", async () => {
  try {
    const path = await invoke("export_config");
    document.getElementById("backup-result").textContent = `Saved to ${path}`;
    showToast("Settings exported", "success");
    await invoke("reveal_path", { path });
  } catch (err) {
    showToast(`Export failed: ${err}`, "error");
  }
});

document.getElementById("btn-import").addEventListener("click", async () => {
  try {
    const path = await invoke("import_config");
    if (path) {
      document.getElementById("backup-result").textContent = `Imported ${path}`;
      showToast("Settings imported", "success");
      loadToolsTab();
      loadSettingsForm();
      loadSystemTheme();
      loadHealth();
    }
  } catch (err) {
    showToast(`Import failed: ${err}`, "error");
  }
});

function applyStaticTooltips() {
  const tips = [
    [".brand", "PC Care is a native Windows maintenance app."],
    ['.nav-item[data-tab="overview"]', "See memory, uptime, drives, watched apps, and shortcuts to the rest of PC Care."],
    ['.nav-item[data-tab="updates"]', "Scan installed apps with Winget and install the updates you choose."],
    ['.nav-item[data-tab="cleaner"]', "Find and remove safe temp files and caches."],
    ['.nav-item[data-tab="startup"]', "Review programs that start with Windows and flag new ones."],
    ['.nav-item[data-tab="schedule"]', "Set a weekly cleanup, optional app updates, and run conditions."],
    ['.nav-item[data-tab="disk"]', "Check drive health, find large files, and review leftover app folders."],
    ['.nav-item[data-tab="tools"]', "Check integrations, monitored tasks, and restore points."],
    ['.nav-item[data-tab="settings"]', "Change how PC Care starts, stays in the tray, notifies you, and backs up settings."],
    ['.nav-item[data-tab="about"]', "See the libraries, source repository, and contributors for this build."],
    ["#badge-updates", "How many app updates are available."],
    ["#badge-startup", "How many new startup items still need review."],
    ["#admin-status", "Shows whether PC Care is running as Administrator."],
    ["#tab-overview h1", "A snapshot of this PC: memory, uptime, space freed, drives, and watched apps."],
    ["#overview-subtitle", "The processor name and a short status line for this PC."],
    ["#btn-refresh-health", "Reload memory, uptime, drives, and watched apps."],
    ["#tab-overview .stat-card:nth-child(1)", "How much RAM is in use right now."],
    ["#stat-ram", "Current memory use."],
    ["#bar-ram", "How full system memory is."],
    ["#stat-ram-meta", "Used and total memory."],
    ["#tab-overview .stat-card:nth-child(2)", "How long this PC has been running since the last start."],
    ["#stat-uptime", "Time since Windows last started."],
    ["#stat-os", "The Windows version on this PC."],
    ["#tab-overview .stat-card:nth-child(3)", "Total space PC Care has freed with the cleaner."],
    ["#stat-freed", "Lifetime space freed by Cleaner."],
    ["#stat-last-clean", "When Cleaner last ran."],
    [".overview-clean-btn", "Open Cleaner to free temp files and caches."],
    ["#tab-overview .two-col .card:nth-child(1) h2", "Local and mapped drives, with used and free space."],
    ["#drives-list", "Each drive shows used space. Clean opens Cleaner. Reconnect retries a mapped network drive."],
    ["#tab-overview .two-col .card:nth-child(2) h2", "Apps you asked PC Care to watch. Auto-restart can start them again if they stop."],
    ["#watched-list", "Watched apps, whether they are running, and the auto-restart switch."],
    ["#btn-add-watched-card", "Pick a running app, or type a name, to watch it."],
    ["#tab-overview .overview-hub h2", "Shortcuts to Startup Watchdog, App Updates, and Weekly Schedule."],
    ["#hub-startup-badge", "New startup items are waiting for review."],
    ['[data-open-tab="startup"]', "Open Startup Watchdog to review new items."],
    ['[data-open-tab="updates"]', "Open App Updates. Scan Now checks Winget for newer versions."],
    ['[data-open-tab="schedule"]', "Open Weekly Schedule to set the day, time, and tasks."],
    ["#tab-updates h1", "Find and install newer versions of apps that Winget knows about."],
    ["#updates-subtitle", "Updates come from Windows Package Manager. This line also shows the last scan time."],
    ["#btn-scan-updates", "Ask Winget which installed apps have a newer version."],
    ["#btn-run-updates", "Add every available update that is not excluded to the queue."],
    ["#update-progress-box", "Shows which app is updating, how far the download has gone, and whether Winget is still working."],
    ["#btn-stop-updates", "Stop the current app update and clear the rest of the queue."],
    ["#btn-dismiss-errors", "Hide the failed updates list."],
    ['[data-updates-filter="available"]', "Show apps that have a newer version ready to install."],
    ['[data-updates-filter="pinned"]', "Show apps whose current version is pinned, so the update stays hidden."],
    ['[data-updates-filter="excluded"]', "Show apps that Update All and weekly updates skip."],
    ['[data-updates-filter="history"]', "Show recent update results."],
    ["#updates-search", "Filter the update list by app name or package id."],
    ["#btn-clear-history", "Clear the update history list."],
    ["#updates-select-all", "Select or clear every visible available update."],
    ["#btn-update-selected", "Add the checked updates to the queue."],
    ["#btn-clear-selection", "Uncheck every selected update."],
    ["#updates-head-check", "Select or clear every visible update."],
    ["#tab-cleaner h1", "Remove safe temp files and caches. Locked files are skipped."],
    ["#tab-cleaner .subtitle", "Cleaner only targets rebuildable caches and temporary files."],
    ["#btn-scan-cleaner", "Measure each cleaner category again."],
    ["#btn-run-cleaner", "Delete the selected cleaner categories. Locked files are skipped."],
    ["#cleaner-selected-size", "How much space the selected categories can free."],
    ["#cleaner-selected-files", "How many files are selected, and the total space found."],
    ["#tab-cleaner .cleaner-summary .pill", "If a file is locked or in use, Cleaner leaves it alone."],
    ["#cleaner-stack", "Each color is a selected category. The dark part is unselected space."],
    ["#btn-cleaner-defaults", "Select the safer default categories: user temp, Recycle Bin, and shader caches."],
    ["#btn-cleaner-all", "Select every cleaner category."],
    ["#btn-cleaner-clear", "Clear every cleaner category."],
    ["#tab-startup h1", "Lists programs that start with Windows, including Run keys, Startup folders, and logon tasks."],
    ["#tab-startup .subtitle", "New entries show up in Needs Review until you mark them known."],
    ["#btn-scan-startup", "Scan startup items again."],
    ["#btn-mark-all-known", "Mark every new startup item as known."],
    ['#tab-startup [data-filter="all"]', "Show every startup item that matches the search and source filters."],
    ['#tab-startup [data-filter="new"]', "Show only startup items that still need review."],
    ['#tab-startup [data-filter="enabled"]', "Show startup items that are currently on."],
    ['#tab-startup [data-filter="disabled"]', "Show startup items that are currently off."],
    [".source-filter", "Limit the list to one startup source, such as a Run key or Startup folder."],
    ["#startup-source", "Choose which startup source to show."],
    ["#startup-search", "Filter startup items by name or command."],
    ["#tab-schedule h1", "PC Care can run a quiet cleanup on a day and time you choose."],
    ["#tab-schedule .page-header .subtitle", "This uses a Windows Scheduled Task, so it can run in the background."],
    ["#btn-run-maint-now", "Run the selected maintenance tasks now."],
    ["#tab-schedule .schedule-settings-head h2", "Turn weekly maintenance on, then pick the day, time, and tasks."],
    ["#schedule-next", "When weekly maintenance will run next, or that it is off."],
    [".sched-enable-row > span", "Turn the weekly Windows scheduled task on or off. Changes save immediately."],
    ["#sched-enabled-label", "Whether weekly auto-maintenance is on."],
    ["#sched-enabled", "Turn weekly auto-maintenance on or off. Changes save immediately."],
    ['#sched-days [data-day="Sunday"]', "Run weekly maintenance on Sunday."],
    ['#sched-days [data-day="Monday"]', "Run weekly maintenance on Monday."],
    ['#sched-days [data-day="Tuesday"]', "Run weekly maintenance on Tuesday."],
    ['#sched-days [data-day="Wednesday"]', "Run weekly maintenance on Wednesday."],
    ['#sched-days [data-day="Thursday"]', "Run weekly maintenance on Thursday."],
    ['#sched-days [data-day="Friday"]', "Run weekly maintenance on Friday."],
    ['#sched-days [data-day="Saturday"]', "Run weekly maintenance on Saturday."],
    ["#sched-time-btn", "Open the clock to pick the weekly maintenance time. Changes save immediately."],
    ['.sched-cat[value="user_temp"]', "Include user temp files in the weekly cleanup."],
    ['.sched-cat[value="recycle_bin"]', "Empty the Recycle Bin during weekly maintenance."],
    ['.sched-cat[value="shader_cache"]', "Clear GPU and DirectX shader caches during weekly maintenance. Games rebuild these."],
    ['.sched-cat[value="windows_temp"]', "Clear Windows system temp during weekly maintenance. This needs Administrator."],
    ['.sched-cat[value="dev_caches"]', "Clear npm, pip, and Cargo download caches during weekly maintenance."],
    ["#sched-updates", "Also update Winget apps that are not excluded."],
    ["#tab-schedule .schedule-left .card:nth-child(2) h2", "Optional rules for when weekly maintenance is allowed to run."],
    ["#sched-ac-only", "Only run weekly maintenance when this PC is on AC power."],
    ["#sched-skip-fullscreen", "Skip weekly maintenance if a fullscreen app or game is running."],
    ["#tab-schedule .schedule-log-card h2", "Recent maintenance and watchdog messages."],
    ['[data-log-filter="all"]', "Show every maintenance log entry."],
    ['[data-log-filter="maintenance"]', "Show only maintenance runs."],
    ['[data-log-filter="watchdog"]', "Show only watched-app events."],
    ["#btn-copy-maint-log", "Copy the visible maintenance log to the clipboard."],
    ["#btn-clear-maint-log", "Clear the maintenance log. PC Care will ask first."],
    ["#tab-schedule .maint-log-head span:nth-child(1)", "The kind of log entry: maintenance, watchdog, or check."],
    ["#tab-schedule .maint-log-head span:nth-child(2)", "What happened."],
    ["#tab-schedule .maint-log-head span:nth-child(3)", "When it happened."],
    ["#tab-disk h1", "Drive health, large files, and leftover folders from uninstalled apps."],
    ["#tab-disk .page-header .subtitle", "Use SMART for drive health, then scan for large files or leftover folders."],
    ["#btn-disk-health", "Read SMART health for each physical drive again."],
    ["#tab-disk .disk-health-card h2", "Physical drives and the health Windows reports from SMART."],
    ["#lf-root", "Choose the drive to scan for large files."],
    ["#lf-custom", "Optional folder path. If this is filled, the scan uses this folder instead of the drive."],
    ['#lf-min-pills [data-min="100"]', "Show files that are at least 100 MB."],
    ['#lf-min-pills [data-min="500"]', "Show files that are at least 500 MB."],
    ['#lf-min-pills [data-min="1000"]', "Show files that are at least 1 GB."],
    ['[data-disk-search="files"]', "Search a drive or folder for the largest files."],
    ['[data-disk-search="leftovers"]', "Search AppData and ProgramData for leftover folders. Caches and SDKs with no uninstall entry can appear here. Use Ignore to hide a folder you still need."],
    ["#disk-search-subtitle", "The current Disk Search mode and what it looks for."],
    ["#btn-disk-scan", "Scan using the selected Disk Search mode."],
    ["#btn-disk-stop", "Stop the current disk search."],
    ["#disk-search-selected-count", "How many rows are selected, and the total size Recycle would move."],
    [".disk-table-row .icon-btn[data-reveal]", "Open this folder in File Explorer."],
    ["#btn-disk-ignore", "Hide the selected leftover folders from future scans. They stay on disk. Ignore is remembered after you close PC Care."],
    ["#btn-disk-recycle", "Move the selected files or folders to the Recycle Bin. PC Care will ask first."],
    ["#tab-tools h1", "Integration checks, monitored tasks, and restore points."],
    ["#btn-tools-refresh", "Reload integration checks, monitored tasks, and restore status."],
    ["#tab-settings h1", "How PC Care starts, stays in the tray, notifies you, looks, checks in the background, and backs up settings."],
    ["#integration-list", "Each row is a helper app PC Care checks, such as Everything or Windhawk."],
    ["#task-monitor-list", "Each row is a scheduled task PC Care watches. Start appears if the task is stopped."],
    ["#btn-add-task", "Add a scheduled task for PC Care to watch."],
    ["#task-modal-title", "Add a scheduled task, or type a name, to the watched list."],
    ["#btn-close-task-modal", "Close this window without adding a task."],
    ["#task-modal-backdrop", "Close this window."],
    ["#task-search", "Search scheduled tasks, or type a name to watch."],
    ["#set-autostart", "Start PC Care when Windows starts, minimized to the tray."],
    ["#set-tray", "Closing the window keeps PC Care running in the tray."],
    ["#set-notify", "Show desktop notifications for new updates, new startup items, and watchdog events."],
    ["#set-restore", "Create a restore point before bulk app updates. This needs Administrator."],
    ["#set-hours", "How often PC Care checks for updates and new startup items in the background. The change saves immediately."],
    ["#set-watchdog-interval", "How often PC Care looks to see whether watched background apps are still running. The change saves immediately."],
    ["#restore-status", "Whether System Protection is on, and when the last restore point was made."],
    ["#btn-restore-point", "Create a Windows restore point now. This needs Administrator and System Protection."],
    ["#btn-export", "Save PC Care settings to a file so you can restore them later."],
    ["#btn-import", "Load PC Care settings from a backup file."],
    ["#set-theme", "Choose Light, Dark, or follow the Windows theme."],
    ['#set-theme [data-value="light"]', "Always use the light theme."],
    ['#set-theme [data-value="dark"]', "Always use the dark theme."],
    ['#set-theme [data-value="system"]', "Match the Windows light or dark theme."],
    ["#set-color", "Use the Windows accent color, or pick a custom color."],
    ['#set-color [data-value="system"]', "Use the Windows accent color."],
    ['#set-color [data-value="custom"]', "Pick a custom accent color for PC Care."],
    ["#set-custom-color", "Pick the custom accent color."],
    ["#tab-about h1", "The version, Git repository, MIT license, and open-source libraries."],
    ["#about-version", "The installed PC Care version."],
    ["#btn-copy-system-info", "Copy the PC Care version and this PC's system details."],
    ["#btn-about-check-updates", "Check GitHub and install a newer PC Care release."],
    ["#about-contributors h2", "The Git remote, clone URL, default branch, and commit history."],
    [".about-person-link", "Open this contributor's GitHub page."],
    ["#about-contributors .about-repo[data-open-url='https://github.com/JiveTurkey80/pc-care/issues']", "Open the issue tracker on GitHub."],
    ["#about-contributors .about-repo[data-open-url='https://github.com/JiveTurkey80/pc-care/commits/main']", "Open the commit history on GitHub."],
    [".about-repo-link[data-open-url='https://github.com/JiveTurkey80/pc-care']", "Open the Git repository on GitHub."],
    [".about-repo-link[data-open-url='https://github.com/JiveTurkey80/pc-care/tree/main'], #about-contributors .pill[data-open-url='https://github.com/JiveTurkey80/pc-care/tree/main']", "Open the main branch on GitHub."],
    [".about-repo-link[data-open-url='https://github.com/JiveTurkey80/pc-care/commit/9b43ba2']", "Open the latest commit on GitHub."],
    ["#about-contributors .sub-heading", "People listed on this Git repository."],
    ["#about-clone-modes [data-about-clone='https']", "Show the HTTPS clone URL."],
    ["#about-clone-modes [data-about-clone='ssh']", "Show the SSH clone URL."],
    ["#btn-copy-clone", "Copy the clone URL."],
    ["#about-license-text", "The MIT license text for PC Care."],
    ["#about-license .about-repo-link", "Open the LICENSE file on GitHub."],
    ["#about-lib-tabs [data-about-lib='rust']", "Show the Rust crates compiled into this build."],
    ["#about-lib-tabs [data-about-lib='frontend']", "Show frontend packages bundled with this window."],
    ["#watched-modal-title", "Add a running app, or type a name, to the watched list."],
    ["#btn-close-watched-modal", "Close this window without adding an app."],
    ["#watched-modal-backdrop", "Close this window."],
    ["#watched-search", "Search running apps, or type a name to watch."],
    ["#sched-time-modal-title", "Pick the hour and minute for weekly maintenance."],
    ["#sched-clock-hour", "Type the hour, or click the clock face."],
    ["#sched-clock-minute", "Type the minutes, or click the clock face."],
    ["#sched-clock-face", "Click or drag on the clock to set the hour or minutes."],
    ["#btn-sched-time-cancel", "Close the time picker and keep the previous time."],
    ["#btn-sched-time-set", "Use this time for weekly maintenance. The change saves immediately."],
    ["#sched-time-modal-backdrop", "Cancel the time picker."],
    ["#btn-confirm-cancel", "Cancel this action."],
    ["#btn-confirm-ok", "Continue with this action."],
    ["#confirm-modal-backdrop", "Cancel this action."],
  ];

  tips.forEach(([selector, text]) => {
    if (!text) return;
    document.querySelectorAll(selector).forEach((el) => {
      el.setAttribute("title", text);
    });
  });

  document.querySelectorAll("#tab-cleaner .clean-card").forEach((card, index) => {
    const cat = CLEANER_CATALOG[index];
    if (cat) card.setAttribute("title", cat.description);
  });

  document.querySelector("#about-license h2")?.setAttribute(
    "title",
    "PC Care is released under the MIT license."
  );

  document.querySelector("#about-libraries h2")?.setAttribute(
    "title",
    "Libraries compiled into this version of PC Care, with the license each crate declares and its source repository."
  );

  document.querySelectorAll("#tab-schedule .check-item").forEach((label) => {
    const input = label.querySelector("input");
    if (input?.title) label.setAttribute("title", input.title);
  });

  document.querySelectorAll("#tab-settings .check-item").forEach((label) => {
    const input = label.querySelector("input");
    if (input?.title) label.setAttribute("title", input.title);
  });

  document.querySelectorAll("#tab-schedule .sched-condition-row > span").forEach((label) => {
    const row = label.parentElement;
    const toggle = row?.querySelector(".startup-toggle");
    if (toggle?.title) label.setAttribute("title", toggle.title);
  });

  const diskSearchHead = document.querySelector("#tab-disk .disk-search-card h2");
  if (diskSearchHead) diskSearchHead.title = "Find large files, or leftover folders from uninstalled apps.";

  const integrationHead = document.querySelector("#integration-list")?.closest(".card")?.querySelector("h2");
  if (integrationHead) integrationHead.title = "Checks whether Everything and Windhawk are running.";
  const taskHead = document.querySelector("#task-monitor-list")?.closest(".card")?.querySelector("h2");
  if (taskHead) taskHead.title = "Windows scheduled tasks PC Care watches. Start a stopped task from this list.";
  const settingsHead = document.querySelector("#set-autostart")?.closest(".card")?.querySelector("h2");
  if (settingsHead) settingsHead.title = "How PC Care starts, stays in the tray, notifies you, and checks in the background.";
  const restoreHead = document.querySelector("#btn-restore-point")?.closest(".card")?.querySelector("h2");
  if (restoreHead) restoreHead.title = "Create a Windows restore point now.";
  const restoreNote = document.querySelector("#btn-restore-point")?.closest(".card")?.querySelector(".note");
  if (restoreNote) restoreNote.title = "A restore point lets Windows roll back if an update or change causes trouble.";
  const appearanceHead = document.querySelector("#set-theme")?.closest(".card")?.querySelector("h2");
  if (appearanceHead) appearanceHead.title = "Light, Dark, or System theme, and System or Custom color.";
  const backupHead = document.querySelector("#btn-export")?.closest(".card")?.querySelector("h2");
  if (backupHead) backupHead.title = "Export or import PC Care settings.";
  const backupNote = document.querySelector("#btn-export")?.closest(".card")?.querySelector(".note");
  if (backupNote) backupNote.title = "Export saves exclusions, watched apps, and the startup baseline.";

  const dayLabel = document.querySelector('#tab-schedule .field label');
  if (dayLabel) dayLabel.title = "Pick the day weekly maintenance should run.";
  const timeLabel = document.querySelector('#tab-schedule label[for="sched-time-btn"]');
  if (timeLabel) timeLabel.title = "Pick the time weekly maintenance should run.";
  const tasksLabel = document.querySelectorAll("#tab-schedule .field > label")[2];
  if (tasksLabel) tasksLabel.title = "Choose which cleanup and update tasks weekly maintenance should run.";
  const hoursLabel = document.querySelector('#tab-settings label[for="set-hours"]');
  if (hoursLabel) hoursLabel.title = "How often PC Care checks in the background.";
  const watchdogLabel = document.querySelector('#tab-settings label[for="set-watchdog-interval"]');
  if (watchdogLabel) watchdogLabel.title = "How often PC Care looks for watched background apps.";

  refreshScheduleToggleTip(document.getElementById("sched-enabled"));
  refreshScheduleToggleTip(document.getElementById("sched-ac-only"));
  refreshScheduleToggleTip(document.getElementById("sched-skip-fullscreen"));
}

document.addEventListener("click", (e) => {
  const btn = e.target.closest("[data-table-sort]");
  if (!btn) return;
  setTableSort(btn.dataset.tableSort, btn.dataset.sortKey);
  applyTableSort(btn.dataset.tableSort);
});

applyStaticTooltips();
setDiskSearchMode("files");
renderLargeFileScan(null);
renderLeftoverScan(null);
renderAboutLibHead();
renderScheduleLogHead();
