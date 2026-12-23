# PC Care

A lightweight, native Windows desktop maintenance utility built with **Tauri v2** and **Rust**. No Electron bloat, no telemetry, and no risky registry cleaners — just fast, transparent tools for keeping Windows clean, updated, and healthy.

## Download

Grab the latest standalone executable or installer from the [**Releases**](https://github.com/JiveTurkey80/pc-care/releases) page.

---

## Features

### System Overview & Process Watchdog
- Live memory usage, system uptime, OS build details, pending-reboot detection, and per-drive capacity bars (including one-click reconnect for disconnected mapped network drives).
- **Watched Background Apps:** Monitor key background utilities (e.g., `Everything`, `FanControl`, `windhawk`, `RTSS`) and optionally auto-restart them if they stop running. How often PC Care looks for those apps is set in Settings.

### App Updates (`winget`)
- Scans installed software for available updates via Windows Package Manager (`winget`).
- **Persistent Exclusions & Pins:** Exclude specific packages from bulk updates or pin packages directly in `winget` so they are never upgraded.
- **Update History & Pre-Update Safety:** Tracks succeeded/failed package upgrades and can automatically create a Windows System Restore Point before running bulk updates.

### Safe Temp & Cache Cleaner
- Targets only safe, rebuildable temporary directories and caches (User Temp, Windows Temp, Recycle Bin, DirectX/GPU Shader Caches, browser caches, and optional developer caches like `npm`, `pip`, and `Cargo`).
- Safely skips locked or in-use files and tracks lifetime disk space freed.

### Startup & Scheduled Task Watchdog
- Audits Windows Registry `Run` keys, Startup folders, and logon/boot Scheduled Tasks.
- Maintains a known-good baseline and sends a desktop notification whenever a **new** startup entry appears.
- Toggle entries on/off or remove unwanted startup items directly.

### Weekly Headless Auto-Maintenance
- Registers a native Windows Scheduled Task that runs `pc-care.exe --auto-maintain` silently in the background on your chosen day and time.
- Configurable to clean selected temp/cache categories and update non-excluded `winget` apps, logging every run to `%APPDATA%\pc-care\maintenance.log`.

### Disk Tools
- **SMART Drive Health:** Checks physical disk health and status.
- **Large File Finder:** Quickly locates space-hogging files and folders above a chosen size threshold (100 MB – 1 GB+).
- **Leftover App Folders:** Identifies stale `AppData` / `ProgramData` directories that no longer match installed software (30+ days inactive) and moves removals safely to the **Recycle Bin**.

### Tools, Integrations & Backup
- **Integration Health:** Diagnoses `Everything` and `Windhawk` status (including checking `explorer-details-better-file-sizes` settings to prevent File Explorer freezes).
- **Monitored Scheduled Tasks:** Tracks custom Windows Scheduled Tasks (state, last run time, exit code) with one-click manual start.
- **Safety & Portability:** Create manual System Restore Points, relaunch elevated as Administrator when needed, and export/import your PC Care configuration JSON across Windows installs.
- **About:** Check GitHub for a newer PC Care release from the About tab. If a newer release is there, PC Care downloads it, checks the SHA-256 hash, and installs it.

---

## Command-Line Flags

| Flag | Description |
| :--- | :--- |
| *(none)* | Launches the PC Care main window and system tray icon. |
| `--tray` | Starts PC Care minimized to the system tray (used for Windows autostart). |
| `--auto-maintain` | Runs configured weekly cleanup & `winget` updates headlessly and exits. |

Configuration and logs are stored locally in `%APPDATA%\pc-care\` (`config.json` and `maintenance.log`).

---

## Building from Source

### Prerequisites
- Windows 10 / 11 (x64) with WebView2 Runtime (built into Windows 11 and modern Windows 10)
- [Rust toolchain](https://rustup.rs/) (`cargo` 1.77+)
- *(Optional, for NSIS/MSI installer bundling)* [Node.js](https://nodejs.org/) or `tauri-cli` (`cargo install tauri-cli --version "^2"`)

### Build Portable Executable

```powershell
cd src-tauri
cargo build --release
```

The standalone native executable is output to `src-tauri\target\release\pc-care.exe`.

### Build Installer Bundles (NSIS / MSI)

```powershell
npx @tauri-apps/cli@2 build
```

Installer bundles are output under `src-tauri\target\release\bundle\`.
