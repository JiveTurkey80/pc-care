const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const state = {
  health: null,
  updates: [],
  cleanupCategories: [],
  selectedCleanupIds: new Set(),
  startupItems: [],
  startupFilter: "all",
  startupQuery: "",
  schedule: null,
};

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

    if (tab === "cleaner" && state.cleanupCategories.length === 0) loadCleaner();
    if (tab === "startup" && state.startupItems.length === 0) loadStartup();
    if (tab === "schedule" && !state.schedule) loadSchedule();
    if (tab === "updates") loadPinsAndHistory();
    if (tab === "disk") initDiskTab();
    if (tab === "tools") loadToolsTab();
  });
});

// ================= OVERVIEW / HEALTH =================
async function loadHealth() {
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

    const rebootBanner = document.getElementById("reboot-banner");
    if (h.pending_reboot) {
      document.getElementById("reboot-reasons").textContent = h.reboot_reasons.join(" · ");
      rebootBanner.classList.remove("hidden");
    } else {
      rebootBanner.classList.add("hidden");
    }

    const adminPill = document.getElementById("admin-status");
    const relaunchBtn = document.getElementById("btn-relaunch-admin");
    if (h.is_admin) {
      adminPill.textContent = "Running as Administrator";
      adminPill.classList.add("elevated");
      relaunchBtn.classList.add("hidden");
    } else {
      adminPill.textContent = "Standard User Mode";
      adminPill.classList.remove("elevated");
      relaunchBtn.classList.remove("hidden");
    }

    // Drives
    const drivesEl = document.getElementById("drives-list");
    if (h.drives.length === 0) {
      drivesEl.innerHTML = `<div class="empty-state">No drives detected.</div>`;
    } else {
      drivesEl.innerHTML = h.drives
        .map((d) => {
          if (d.disconnected) {
            return `
              <div class="drive-row">
                <div class="drive-top">
                  <span class="drive-name">${escapeHtml(d.letter)} ${escapeHtml(d.label)}</span>
                  <span class="row-actions"><span class="pill pill-warn">Disconnected Network Drive</span>${d.remote_path ? `<button class="btn btn-subtle btn-sm" data-reconnect-letter="${escapeHtml(d.letter)}" data-reconnect-remote="${escapeHtml(d.remote_path)}">Reconnect</button>` : ""}</span>
                </div>
              </div>`;
          }
          const warnClass = d.used_percent > 88 ? "warn" : "";
          return `
            <div class="drive-row">
              <div class="drive-top">
                <span class="drive-name">${escapeHtml(d.letter)} ${escapeHtml(d.label)}</span>
                <span class="drive-meta">${formatBytes(d.free_bytes)} free of ${formatBytes(d.total_bytes)} (${d.used_percent.toFixed(0)}%)</span>
              </div>
              <div class="progress-track">
                <div class="progress-fill ${warnClass}" style="width:${Math.min(100, d.used_percent)}%"></div>
              </div>
            </div>`;
        })
        .join("");
    }

    // Watched apps
    const watchedEl = document.getElementById("watched-list");
    watchedEl.innerHTML = h.watched_apps
      .map(
        (w) => `
      <div class="watched-row">
        <span>${escapeHtml(w.name)}</span>
        <span class="row-actions">
          <label class="mini-check" title="${w.path_known ? "Restart automatically if it stops" : "Open the app once while PC Care is running so its path can be learned"}"><input type="checkbox" data-autorestart="${escapeHtml(w.name)}" ${w.auto_restart ? "checked" : ""} /> Auto-restart</label>
          <span class="pill ${w.running ? "pill-green" : "pill-muted"}">${w.running ? "Running" : "Not Running"}</span>
        </span>
      </div>`
      )
      .join("");
  } catch (err) {
    showToast(`Health check failed: ${err}`, "error");
  }
}

document.getElementById("btn-refresh-health").addEventListener("click", loadHealth);

document.getElementById("btn-edit-watched").addEventListener("click", () => {
  const ed = document.getElementById("watched-editor");
  const inp = document.getElementById("watched-input");
  inp.value = (state.health?.watched_apps || []).map((w) => w.name).join(", ");
  ed.classList.remove("hidden");
});

document.getElementById("btn-cancel-watched").addEventListener("click", () => {
  document.getElementById("watched-editor").classList.add("hidden");
});

document.getElementById("btn-save-watched").addEventListener("click", async () => {
  const raw = document.getElementById("watched-input").value;
  const apps = raw.split(",").map((s) => s.trim()).filter(Boolean);
  try {
    await invoke("update_watched_apps", { apps });
    document.getElementById("watched-editor").classList.add("hidden");
    showToast("Watched apps updated", "success");
    loadHealth();
  } catch (err) {
    showToast(`Failed to save: ${err}`, "error");
  }
});

document.getElementById("btn-relaunch-admin").addEventListener("click", async () => {
  try {
    await invoke("relaunch_as_admin");
  } catch (err) {
    showToast(`Could not relaunch as Admin: ${err}`, "error");
  }
});

// ================= APP UPDATES =================
function renderUpdates() {
  const container = document.getElementById("updates-container");
  const activeCount = state.updates.filter((u) => !u.excluded).length;
  const badge = document.getElementById("badge-updates");
  badge.textContent = activeCount;
  badge.classList.toggle("hidden", activeCount === 0);

  const runBtn = document.getElementById("btn-run-updates");
  runBtn.disabled = activeCount === 0;
  runBtn.textContent = activeCount > 0 ? `Update All (${activeCount})` : "Update All";

  if (state.updates.length === 0) {
    container.innerHTML = `<div class="empty-state">All winget apps are up to date!</div>`;
    return;
  }

  container.innerHTML = state.updates
    .map(
      (pkg) => `
    <div class="list-row ${pkg.excluded ? "excluded" : ""}">
      <div class="row-main">
        <div class="row-title">
          <span>${escapeHtml(pkg.name)}</span>
          ${pkg.excluded ? `<span class="pill pill-muted">Excluded</span>` : ""}
        </div>
        <div class="row-sub">${escapeHtml(pkg.id)}</div>
      </div>
      <div class="version-tag">${escapeHtml(pkg.current_version)} &rarr; <strong>${escapeHtml(pkg.available_version)}</strong></div>
      <div class="row-actions">
        <button class="btn btn-ghost btn-sm" data-pin="${escapeHtml(pkg.id)}">Pin</button>
        <button class="btn btn-ghost btn-sm" data-toggle-exclude="${escapeHtml(pkg.id)}" data-excluded="${pkg.excluded}">
          ${pkg.excluded ? "Include" : "Exclude"}
        </button>
        ${
          !pkg.excluded
            ? `<button class="btn btn-subtle btn-sm" data-update-one="${escapeHtml(pkg.id)}">Update</button>`
            : ""
        }
      </div>
    </div>`
    )
    .join("");

  container.querySelectorAll("[data-toggle-exclude]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const id = btn.dataset.toggleExclude;
      const nextExcluded = btn.dataset.excluded !== "true";
      try {
        await invoke("toggle_exclude", { id, excluded: nextExcluded });
        const pkg = state.updates.find((p) => p.id === id);
        if (pkg) pkg.excluded = nextExcluded;
        renderUpdates();
        showToast(nextExcluded ? `Excluded ${id}` : `Included ${id}`);
      } catch (err) {
        showToast(`Failed to update exclusion: ${err}`, "error");
      }
    });
  });

  container.querySelectorAll("[data-update-one]").forEach((btn) => {
    btn.addEventListener("click", () => runWingetUpgrades([btn.dataset.updateOne]));
  });
}

async function scanUpdates() {
  const btn = document.getElementById("btn-scan-updates");
  const container = document.getElementById("updates-container");
  btn.disabled = true;
  btn.textContent = "Scanning...";
  container.innerHTML = `<div class="empty-state">Querying winget for available updates...</div>`;
  try {
    state.updates = await invoke("scan_updates");
    renderUpdates();
  } catch (err) {
    container.innerHTML = `<div class="empty-state">Error scanning winget: ${escapeHtml(err)}</div>`;
    showToast(`Winget scan failed: ${err}`, "error");
  } finally {
    btn.disabled = false;
    btn.textContent = "Check for Updates";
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
      <button class="btn btn-subtle btn-sm" data-force-retry="${escapeHtml(id)}">Retry with --force</button>
    </div>`
    )
    .join("");

  list.querySelectorAll("[data-force-retry]").forEach((btn) => {
    btn.addEventListener("click", () => runWingetUpgrades([btn.dataset.forceRetry], true));
  });
}

document.getElementById("btn-dismiss-errors").addEventListener("click", () => {
  renderUpdateErrors([]);
});

async function runWingetUpgrades(ids, force = false) {
  if (!ids.length) return;
  const box = document.getElementById("update-progress-box");
  const text = document.getElementById("update-progress-text");
  const count = document.getElementById("update-progress-count");
  const bar = document.getElementById("update-progress-bar");
  const runBtn = document.getElementById("btn-run-updates");
  const scanBtn = document.getElementById("btn-scan-updates");

  box.classList.remove("hidden");
  runBtn.disabled = true;
  scanBtn.disabled = true;
  text.textContent = force
    ? `Force upgrading ${ids.length} package(s)...`
    : `Starting ${ids.length} update(s)...`;
  count.textContent = `0 / ${ids.length}`;
  bar.style.width = "0%";

  try {
    const summary = await invoke("run_updates", { ids, force });
    const ok = summary.succeeded.length;
    const fail = summary.failed.length;
    renderUpdateErrors(summary.failed);
    showToast(
      `Updates finished: ${ok} succeeded${fail > 0 ? `, ${fail} failed` : ""}`,
      fail > 0 ? "error" : "success"
    );
    await scanUpdates();
  } catch (err) {
    showToast(`Update error: ${err}`, "error");
  } finally {
    box.classList.add("hidden");
    scanBtn.disabled = false;
  }
}

document.getElementById("btn-scan-updates").addEventListener("click", scanUpdates);
document.getElementById("btn-run-updates").addEventListener("click", () => {
  const ids = state.updates.filter((u) => !u.excluded).map((u) => u.id);
  runWingetUpgrades(ids);
});

listen("update-progress", (event) => {
  const p = event.payload;
  document.getElementById("update-progress-text").textContent = `${p.id}: ${p.message}`;
  document.getElementById("update-progress-count").textContent = `${p.index} / ${p.total}`;
  const pct = p.total > 0 ? Math.round((p.index / p.total) * 100) : 0;
  document.getElementById("update-progress-bar").style.width = `${pct}%`;
});

// ================= CLEANER =================
function updateCleanerSummary() {
  let bytes = 0;
  let files = 0;
  for (const cat of state.cleanupCategories) {
    if (state.selectedCleanupIds.has(cat.id)) {
      bytes += cat.bytes;
      files += cat.file_count;
    }
  }
  document.getElementById("cleaner-selected-size").textContent = formatBytes(bytes);
  document.getElementById("cleaner-selected-files").textContent = `(${files.toLocaleString()} files)`;
  document.getElementById("btn-run-cleaner").disabled = state.selectedCleanupIds.size === 0 || files === 0;
}

function renderCleaner() {
  const list = document.getElementById("cleaner-list");
  list.innerHTML = state.cleanupCategories
    .map((cat) => {
      const checked = state.selectedCleanupIds.has(cat.id) ? "checked" : "";
      return `
        <label class="card clean-card">
          <input type="checkbox" data-clean-id="${escapeHtml(cat.id)}" ${checked} />
          <div class="clean-info">
            <div class="clean-top">
              <strong>${escapeHtml(cat.name)}</strong>
              <span class="clean-size">${formatBytes(cat.bytes)}</span>
            </div>
            <div class="clean-desc">${escapeHtml(cat.description)}</div>
            <div class="clean-desc">${cat.file_count.toLocaleString()} file(s)</div>
          </div>
        </label>`;
    })
    .join("");

  list.querySelectorAll("[data-clean-id]").forEach((cb) => {
    cb.addEventListener("change", () => {
      if (cb.checked) state.selectedCleanupIds.add(cb.dataset.cleanId);
      else state.selectedCleanupIds.delete(cb.dataset.cleanId);
      updateCleanerSummary();
    });
  });

  updateCleanerSummary();
}

async function loadCleaner() {
  const list = document.getElementById("cleaner-list");
  const btn = document.getElementById("btn-scan-cleaner");
  btn.disabled = true;
  list.innerHTML = `<div class="empty-state">Measuring temp files and caches...</div>`;
  try {
    const cats = await invoke("scan_cleanup");
    state.cleanupCategories = cats;
    if (state.selectedCleanupIds.size === 0) {
      cats.filter((c) => c.default_selected).forEach((c) => state.selectedCleanupIds.add(c.id));
    }
    renderCleaner();
  } catch (err) {
    showToast(`Cleanup scan failed: ${err}`, "error");
  } finally {
    btn.disabled = false;
  }
}

document.getElementById("btn-scan-cleaner").addEventListener("click", loadCleaner);
document.getElementById("btn-run-cleaner").addEventListener("click", async () => {
  const btn = document.getElementById("btn-run-cleaner");
  const ids = Array.from(state.selectedCleanupIds);
  if (!ids.length) return;
  btn.disabled = true;
  btn.textContent = "Cleaning...";
  try {
    const res = await invoke("run_cleanup", { categoryIds: ids });
    showToast(
      `Freed ${formatBytes(res.bytes_freed)} (${res.files_deleted} files removed, ${res.files_skipped} locked/skipped)`,
      "success"
    );
    await loadCleaner();
    loadHealth();
  } catch (err) {
    showToast(`Cleanup failed: ${err}`, "error");
  } finally {
    btn.textContent = "Clean Selected";
  }
});

// ================= STARTUP WATCHDOG =================
function renderStartup() {
  const list = document.getElementById("startup-list");
  const newCount = state.startupItems.filter((i) => i.is_new).length;
  const badge = document.getElementById("badge-startup");
  badge.textContent = `${newCount} NEW`;
  badge.classList.toggle("hidden", newCount === 0);

  const q = state.startupQuery.toLowerCase();
  const filtered = state.startupItems.filter((item) => {
    if (state.startupFilter === "new" && !item.is_new) return false;
    if (state.startupFilter === "enabled" && !item.enabled) return false;
    if (q && !item.name.toLowerCase().includes(q) && !item.command.toLowerCase().includes(q)) {
      return false;
    }
    return true;
  });

  if (filtered.length === 0) {
    list.innerHTML = `<div class="empty-state">No matching startup items.</div>`;
    return;
  }

  list.innerHTML = filtered
    .map(
      (item) => `
    <div class="list-row">
      <div class="row-main">
        <div class="row-title">
          <span>${escapeHtml(item.name)}</span>
          ${item.is_new ? `<span class="pill pill-warn">NEW</span>` : ""}
          <span class="pill pill-blue">${escapeHtml(item.source)}</span>
          ${!item.enabled ? `<span class="pill pill-muted">Disabled</span>` : ""}
        </div>
        <div class="row-sub" title="${escapeHtml(item.command)}">${escapeHtml(item.command)}</div>
      </div>
      <div class="row-actions">
        ${
          item.is_new
            ? `<button class="btn btn-subtle btn-sm" data-mark-known="${escapeHtml(item.unique_id)}">Mark Known</button>`
            : ""
        }
        <button class="btn btn-ghost btn-sm" data-startup-toggle="1" data-source="${escapeHtml(item.source)}" data-key="${escapeHtml(item.raw_key)}" data-enable="${item.enabled ? "false" : "true"}">${item.enabled ? "Disable" : "Enable"}</button>
        <button class="btn btn-danger btn-sm" data-remove-source="${escapeHtml(item.source)}" data-remove-key="${escapeHtml(item.raw_key)}">Remove</button>
      </div>
    </div>`
    )
    .join("");

  list.querySelectorAll("[data-mark-known]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      try {
        await invoke("mark_startup_known", { uniqueId: btn.dataset.markKnown });
        await loadStartup();
        showToast("Marked as known startup item", "success");
      } catch (err) {
        showToast(`Failed: ${err}`, "error");
      }
    });
  });

  list.querySelectorAll("[data-remove-source]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const source = btn.dataset.removeSource;
      const rawKey = btn.dataset.removeKey;
      try {
        await invoke("remove_startup", { source, rawKey });
        showToast(`Removed startup item`, "success");
        await loadStartup();
      } catch (err) {
        showToast(String(err), "error");
      }
    });
  });
}

async function loadStartup() {
  const list = document.getElementById("startup-list");
  list.innerHTML = `<div class="empty-state">Scanning Registry, Startup folders, and Scheduled Tasks...</div>`;
  try {
    state.startupItems = await invoke("scan_startup");
    renderStartup();
  } catch (err) {
    showToast(`Startup scan failed: ${err}`, "error");
  }
}

document.getElementById("btn-scan-startup").addEventListener("click", loadStartup);
document.getElementById("btn-mark-all-known").addEventListener("click", async () => {
  try {
    await invoke("mark_all_startup_known");
    await loadStartup();
    showToast("Startup baseline updated", "success");
  } catch (err) {
    showToast(`Failed: ${err}`, "error");
  }
});

document.querySelectorAll(".chip").forEach((chip) => {
  chip.addEventListener("click", () => {
    document.querySelectorAll(".chip").forEach((c) => c.classList.remove("active"));
    chip.classList.add("active");
    state.startupFilter = chip.dataset.filter;
    renderStartup();
  });
});

document.getElementById("startup-search").addEventListener("input", (e) => {
  state.startupQuery = e.target.value;
  renderStartup();
});

// ================= WEEKLY SCHEDULE =================
function renderSchedule(s) {
  state.schedule = s;
  document.getElementById("sched-enabled").checked = s.enabled;
  document.getElementById("sched-day").value = s.day_of_week || "Sunday";
  document.getElementById("sched-time").value = s.time || "10:00";
  document.getElementById("sched-updates").checked = s.run_updates;

  const badge = document.getElementById("schedule-badge");
  badge.textContent = s.enabled ? "Active" : "Disabled";
  badge.classList.toggle("active", s.enabled);

  document.querySelectorAll(".sched-cat").forEach((cb) => {
    cb.checked = s.cleanup_categories.includes(cb.value);
  });

  const metaParts = [];
  if (s.next_run) metaParts.push(`Next run: ${s.next_run}`);
  if (s.last_run) metaParts.push(`Last run: ${s.last_run}`);
  document.getElementById("schedule-meta").textContent = metaParts.join(" · ");

  document.getElementById("maintenance-log").textContent =
    s.logs && s.logs.length ? s.logs.join("\n") : "No maintenance runs logged yet.";
}

async function loadSchedule() {
  try {
    const s = await invoke("get_schedule");
    renderSchedule(s);
  } catch (err) {
    showToast(`Failed to load schedule: ${err}`, "error");
  }
}

document.getElementById("btn-save-schedule").addEventListener("click", async () => {
  const enabled = document.getElementById("sched-enabled").checked;
  const dayOfWeek = document.getElementById("sched-day").value;
  const time = document.getElementById("sched-time").value || "10:00";
  const runUpdates = document.getElementById("sched-updates").checked;
  const cleanupCategories = Array.from(document.querySelectorAll(".sched-cat"))
    .filter((cb) => cb.checked)
    .map((cb) => cb.value);

  try {
    const s = await invoke("save_schedule", {
      enabled,
      dayOfWeek,
      time,
      cleanupCategories,
      runUpdates,
    });
    renderSchedule(s);
    showToast(enabled ? `Weekly schedule saved (${dayOfWeek} at ${time})` : "Weekly schedule disabled", "success");
  } catch (err) {
    showToast(`Failed to save schedule: ${err}`, "error");
  }
});

document.getElementById("btn-run-maint-now").addEventListener("click", async () => {
  const btn = document.getElementById("btn-run-maint-now");
  btn.disabled = true;
  btn.textContent = "Running...";
  try {
    const s = await invoke("run_maintenance_now");
    renderSchedule(s);
    loadHealth();
    showToast("Maintenance run complete! Check the log.", "success");
  } catch (err) {
    showToast(`Maintenance failed: ${err}`, "error");
  } finally {
    btn.disabled = false;
    btn.textContent = "Run Maintenance Now";
  }
});

// Initial bootstrap
loadHealth();
loadStartup();

// ======================================================================
// v1.1 additions: delegated actions, pins/history, disk tools, tools tab
// ======================================================================

function fmtNum(n) {
  return Number(n || 0).toLocaleString();
}

// ---------- Delegated button / checkbox handlers ----------
document.addEventListener("click", async (e) => {
  const t = e.target.closest("button");
  if (!t) return;
  const d = t.dataset;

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
      t.disabled = true;
      await invoke("pin_package", { id: d.pin });
      showToast(`Pinned ${d.pin}`, "success");
      state.updates = state.updates.filter((p) => p.id !== d.pin);
      renderUpdates();
      loadPinsAndHistory();
    } else if (d.unpin) {
      t.disabled = true;
      await invoke("unpin_package", { id: d.unpin });
      showToast(`Unpinned ${d.unpin}`, "success");
      loadPinsAndHistory();
    } else if (d.startupToggle) {
      await invoke("set_startup_enabled", {
        source: d.source,
        rawKey: d.key,
        enabled: d.enable === "true",
      });
      showToast(d.enable === "true" ? "Startup item enabled" : "Startup item disabled", "success");
      await loadStartup();
    } else if (d.reveal) {
      await invoke("reveal_path", { path: d.reveal });
    } else if (d.recycle) {
      if (!confirm(`Send to the Recycle Bin?\n\n${d.recycle}`)) return;
      await invoke("recycle_path", { path: d.recycle });
      showToast("Moved to Recycle Bin", "success");
      const row = t.closest(".compact-row");
      if (row) row.remove();
    } else if (d.ignoreLeftover) {
      await invoke("ignore_leftover", { path: d.ignoreLeftover });
      const row = t.closest(".compact-row");
      if (row) row.remove();
      showToast("Hidden from future scans", "success");
    } else if (d.startTask) {
      await invoke("start_task", { name: d.startTask });
      showToast(`Started ${d.startTask}`, "success");
      loadTaskMonitors();
    }
  } catch (err) {
    showToast(String(err), "error");
    t.disabled = false;
  }
});

document.addEventListener("change", async (e) => {
  const cb = e.target;
  if (cb.dataset && cb.dataset.autorestart) {
    try {
      await invoke("set_auto_restart", { name: cb.dataset.autorestart, enabled: cb.checked });
      showToast(
        cb.checked
          ? `${cb.dataset.autorestart} will restart automatically if it stops`
          : `Auto-restart off for ${cb.dataset.autorestart}`,
        "success"
      );
    } catch (err) {
      showToast(`Failed: ${err}`, "error");
      cb.checked = !cb.checked;
    }
  }
});

// ---------- Background status from tray worker ----------
listen("background-status", (event) => {
  const p = event.payload;
  const ub = document.getElementById("badge-updates");
  ub.textContent = p.updates;
  ub.classList.toggle("hidden", p.updates === 0);
  const sb = document.getElementById("badge-startup");
  sb.textContent = `${p.new_startup} NEW`;
  sb.classList.toggle("hidden", p.new_startup === 0);
});

// ---------- Pins & history ----------
async function loadPinsAndHistory() {
  const pinsEl = document.getElementById("pins-list");
  const histEl = document.getElementById("history-list");

  try {
    const pins = await invoke("list_pins");
    pinsEl.innerHTML = pins.length
      ? pins
          .map(
            (p) => `
        <div class="compact-row">
          <div class="row-main">
            <div class="row-title">${escapeHtml(p.name || p.id)}</div>
            <div class="row-sub">${escapeHtml(p.id)}${p.version ? ` &middot; ${escapeHtml(p.version)}` : ""}</div>
          </div>
          <button class="btn btn-subtle btn-sm" data-unpin="${escapeHtml(p.id)}">Unpin</button>
        </div>`
          )
          .join("")
      : `<div class="empty-state">No pinned apps. Use <strong>Pin</strong> on an update to freeze it.</div>`;
  } catch (err) {
    pinsEl.innerHTML = `<div class="empty-state">Could not read pins: ${escapeHtml(err)}</div>`;
  }

  try {
    const hist = await invoke("get_update_history");
    histEl.innerHTML = hist.length
      ? hist
          .slice(0, 40)
          .map(
            (h) => `
        <div class="compact-row">
          <div class="row-main">
            <div class="row-title">${escapeHtml(h.id)}
              <span class="pill ${h.status === "success" ? "pill-green" : "pill-red"}">${h.status === "success" ? "Updated" : "Failed"}</span>
              ${h.forced ? `<span class="pill pill-muted">forced</span>` : ""}
            </div>
            <div class="row-sub" title="${escapeHtml(h.message)}">${escapeHtml(h.time)} &middot; ${escapeHtml(h.message)}</div>
          </div>
          ${
            h.status !== "success"
              ? `<button class="btn btn-ghost btn-sm" data-force-retry-hist="${escapeHtml(h.id)}">Retry</button>`
              : ""
          }
        </div>`
          )
          .join("")
      : `<div class="empty-state">No updates recorded yet.</div>`;
  } catch (err) {
    histEl.innerHTML = `<div class="empty-state">Could not load history: ${escapeHtml(err)}</div>`;
  }
}

document.getElementById("history-list").addEventListener("click", (e) => {
  const b = e.target.closest("[data-force-retry-hist]");
  if (b) runWingetUpgrades([b.dataset.forceRetryHist], false);
});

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
}

async function populateDriveSelect() {
  if (!state.health) await loadHealth();
  const sel = document.getElementById("lf-root");
  if (sel.options.length > 0) return;
  const drives = (state.health?.drives || []).filter((d) => d.drive_type === "Local Disk");
  sel.innerHTML = drives
    .map((d) => `<option value="${escapeHtml(d.letter)}\\">${escapeHtml(d.letter)} ${escapeHtml(d.label)}</option>`)
    .join("");
}

async function loadDiskHealth() {
  const el = document.getElementById("disk-health-list");
  el.innerHTML = `<div class="empty-state">Reading drive health...</div>`;
  try {
    const disks = await invoke("get_disk_health");
    if (!disks.length) {
      el.innerHTML = `<div class="empty-state">No physical disks reported.</div>`;
      return;
    }
    el.innerHTML = disks
      .map((d) => {
        const healthy = (d.health || "").toLowerCase() === "healthy";
        const bits = [];
        if (d.media_type) bits.push(d.media_type);
        if (d.bus_type) bits.push(d.bus_type);
        if (d.size) bits.push(formatBytes(d.size));
        if (d.temp_c) bits.push(`${d.temp_c}\u00B0C`);
        if (d.wear_percent !== null && d.wear_percent !== undefined) bits.push(`${d.wear_percent}% worn`);
        if (d.power_on_hours) bits.push(`${fmtNum(d.power_on_hours)} power-on hrs`);
        const errs = (d.read_errors || 0) + (d.write_errors || 0);
        if (errs > 0) bits.push(`${fmtNum(errs)} I/O errors`);
        return `
        <div class="compact-row">
          <div class="row-main">
            <div class="row-title">${escapeHtml(d.name)}</div>
            <div class="row-sub">${escapeHtml(bits.join(" \u00B7 "))}</div>
          </div>
          <span class="pill ${healthy ? "pill-green" : "pill-red"}">${escapeHtml(d.health || "Unknown")}</span>
        </div>`;
      })
      .join("");
  } catch (err) {
    el.innerHTML = `<div class="empty-state">Could not read drive health (some details need Admin): ${escapeHtml(err)}</div>`;
  }
}

document.getElementById("btn-disk-health").addEventListener("click", loadDiskHealth);

document.getElementById("btn-lf-scan").addEventListener("click", async () => {
  const btn = document.getElementById("btn-lf-scan");
  const custom = document.getElementById("lf-custom").value.trim();
  const root = custom || document.getElementById("lf-root").value;
  const minMb = parseInt(document.getElementById("lf-min").value, 10);
  if (!root) {
    showToast("Pick a drive or enter a folder path", "error");
    return;
  }
  btn.disabled = true;
  btn.textContent = "Scanning...";
  document.getElementById("lf-summary").textContent =
    "Scanning... a whole drive can take a few minutes.";
  document.getElementById("lf-folders").innerHTML = "";
  document.getElementById("lf-files").innerHTML = "";
  try {
    const r = await invoke("scan_large_files", { root, minMb });
    document.getElementById("lf-summary").textContent =
      `${fmtNum(r.file_count)} files, ${formatBytes(r.total_bytes)} total in ${r.root}`;

    const max = r.folders.length ? r.folders[0].size : 1;
    document.getElementById("lf-folders").innerHTML =
      `<div class="sub-heading">Biggest folders</div>` +
      r.folders
        .map(
          (f) => `
      <div class="compact-row">
        <div class="row-main"><div class="row-title">${escapeHtml(f.name)}</div></div>
        <div class="row-actions">
          <div class="bar-mini"><div style="width:${Math.max(2, (f.size / max) * 100)}%"></div></div>
          <strong class="clean-size">${formatBytes(f.size)}</strong>
          <button class="btn btn-ghost btn-sm" data-reveal="${escapeHtml(f.path)}">Show</button>
        </div>
      </div>`
        )
        .join("");

    document.getElementById("lf-files").innerHTML =
      `<div class="sub-heading">Largest files (${r.files.length})</div>` +
      (r.files.length
        ? r.files
            .map(
              (f) => `
      <div class="compact-row">
        <div class="row-main">
          <div class="row-title">${escapeHtml(f.path.split("\\").pop())}</div>
          <div class="row-sub" title="${escapeHtml(f.path)}">${escapeHtml(f.path)} &middot; ${escapeHtml(f.modified)}</div>
        </div>
        <div class="row-actions">
          <strong class="clean-size">${formatBytes(f.size)}</strong>
          <button class="btn btn-ghost btn-sm" data-reveal="${escapeHtml(f.path)}">Show</button>
          <button class="btn btn-danger btn-sm" data-recycle="${escapeHtml(f.path)}">Recycle</button>
        </div>
      </div>`
            )
            .join("")
        : `<div class="empty-state">No files over this size.</div>`);
  } catch (err) {
    document.getElementById("lf-summary").textContent = "";
    showToast(`Scan failed: ${err}`, "error");
  } finally {
    btn.disabled = false;
    btn.textContent = "Scan";
  }
});

document.getElementById("btn-leftover-scan").addEventListener("click", async () => {
  const btn = document.getElementById("btn-leftover-scan");
  const el = document.getElementById("leftover-list");
  btn.disabled = true;
  btn.textContent = "Scanning...";
  el.innerHTML = `<div class="empty-state">Comparing AppData folders against installed programs...</div>`;
  try {
    const list = await invoke("scan_leftovers");
    el.innerHTML = list.length
      ? list
          .map(
            (l) => `
        <div class="compact-row">
          <div class="row-main">
            <div class="row-title">${escapeHtml(l.name)} <span class="pill pill-blue">${escapeHtml(l.location)}</span></div>
            <div class="row-sub" title="${escapeHtml(l.path)}">${escapeHtml(l.path)} &middot; untouched ${l.age_days} days</div>
          </div>
          <div class="row-actions">
            <strong class="clean-size">${formatBytes(l.size)}</strong>
            <button class="btn btn-ghost btn-sm" data-reveal="${escapeHtml(l.path)}">Show</button>
            <button class="btn btn-ghost btn-sm" data-ignore-leftover="${escapeHtml(l.path)}">Ignore</button>
            <button class="btn btn-danger btn-sm" data-recycle="${escapeHtml(l.path)}">Recycle</button>
          </div>
        </div>`
          )
          .join("")
      : `<div class="empty-state">No likely leftovers found.</div>`;
  } catch (err) {
    el.innerHTML = `<div class="empty-state">Scan failed: ${escapeHtml(err)}</div>`;
  } finally {
    btn.disabled = false;
    btn.textContent = "Scan";
  }
});

// ---------- Tools & Health ----------
async function loadIntegrations() {
  const el = document.getElementById("integration-list");
  try {
    const items = await invoke("get_integrations");
    el.innerHTML = items
      .map((i) => {
        const cls = i.level === "ok" ? "pill-green" : i.level === "warn" ? "pill-warn" : "pill-blue";
        const label = i.level === "ok" ? "OK" : i.level === "warn" ? "Attention" : "Info";
        return `
        <div class="compact-row">
          <div class="row-main">
            <div class="row-title">${escapeHtml(i.name)}</div>
            <div class="row-sub" style="white-space:normal">${escapeHtml(i.message)}</div>
          </div>
          <span class="pill ${cls}">${label}</span>
        </div>`;
      })
      .join("");
  } catch (err) {
    el.innerHTML = `<div class="empty-state">Check failed: ${escapeHtml(err)}</div>`;
  }
}

async function loadTaskMonitors() {
  const el = document.getElementById("task-monitor-list");
  try {
    const tasks = await invoke("get_task_monitors");
    el.innerHTML = tasks.length
      ? tasks
          .map((t) => {
            let pill = `<span class="pill pill-red">Not found</span>`;
            let action = "";
            if (t.exists) {
              const running = (t.state || "").toLowerCase() === "running";
              pill = running
                ? `<span class="pill pill-green">Running</span>`
                : `<span class="pill pill-warn">${escapeHtml(t.state || "Stopped")}</span>`;
              if (!running) {
                action = `<button class="btn btn-subtle btn-sm" data-start-task="${escapeHtml(t.name)}">Start</button>`;
              }
            }
            const sub = t.exists
              ? `Last run: ${t.last_run || "never"}${t.last_result ? ` &middot; result 0x${(t.last_result >>> 0).toString(16)}` : ""}`
              : "No scheduled task with this name";
            return `
          <div class="compact-row">
            <div class="row-main">
              <div class="row-title">${escapeHtml(t.name)}</div>
              <div class="row-sub">${sub}</div>
            </div>
            <div class="row-actions">${pill}${action}</div>
          </div>`;
          })
          .join("")
      : `<div class="empty-state">No tasks monitored. Click Edit to add some.</div>`;
    state.monitoredTasks = tasks.map((t) => t.name);
  } catch (err) {
    el.innerHTML = `<div class="empty-state">Check failed: ${escapeHtml(err)}</div>`;
  }
}

async function loadSettingsForm() {
  try {
    const s = await invoke("get_settings");
    document.getElementById("set-autostart").checked = s.autostart;
    document.getElementById("set-tray").checked = s.close_to_tray;
    document.getElementById("set-notify").checked = s.notifications_enabled;
    document.getElementById("set-restore").checked = s.restore_point_before_updates;
    document.getElementById("set-hours").value = s.background_check_hours;
  } catch (err) {
    showToast(`Could not load settings: ${err}`, "error");
  }
}

function loadToolsTab() {
  loadIntegrations();
  loadTaskMonitors();
  loadSettingsForm();
}

document.getElementById("btn-tools-refresh").addEventListener("click", loadToolsTab);

document.getElementById("btn-edit-tasks").addEventListener("click", () => {
  document.getElementById("task-input").value = (state.monitoredTasks || []).join(", ");
  document.getElementById("task-editor").classList.remove("hidden");
});
document.getElementById("btn-cancel-tasks").addEventListener("click", () => {
  document.getElementById("task-editor").classList.add("hidden");
});
document.getElementById("btn-save-tasks").addEventListener("click", async () => {
  const names = document
    .getElementById("task-input")
    .value.split(",")
    .map((s) => s.trim())
    .filter(Boolean);
  try {
    await invoke("update_monitored_tasks", { names });
    document.getElementById("task-editor").classList.add("hidden");
    loadTaskMonitors();
  } catch (err) {
    showToast(`Failed: ${err}`, "error");
  }
});

document.getElementById("btn-save-settings").addEventListener("click", async () => {
  const hours = parseInt(document.getElementById("set-hours").value, 10);
  const settings = {
    autostart: document.getElementById("set-autostart").checked,
    close_to_tray: document.getElementById("set-tray").checked,
    notifications_enabled: document.getElementById("set-notify").checked,
    restore_point_before_updates: document.getElementById("set-restore").checked,
    background_check_hours: Number.isFinite(hours) && hours > 0 ? hours : 6,
  };
  try {
    await invoke("save_settings", { settings });
    showToast("Settings saved", "success");
    loadSettingsForm();
  } catch (err) {
    showToast(`Failed to save settings: ${err}`, "error");
  }
});

document.getElementById("btn-restore-point").addEventListener("click", async () => {
  const btn = document.getElementById("btn-restore-point");
  btn.disabled = true;
  btn.textContent = "Creating...";
  try {
    const msg = await invoke("create_restore_point");
    showToast(msg, "success");
  } catch (err) {
    showToast(String(err), "error");
  } finally {
    btn.disabled = false;
    btn.textContent = "Create Restore Point Now";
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
      loadHealth();
    }
  } catch (err) {
    showToast(`Import failed: ${err}`, "error");
  }
});
