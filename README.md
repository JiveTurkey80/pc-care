# PC Care

A lightweight, native Windows 11 desktop maintenance utility built with **Tauri v2** and **Rust**. No Electron bloat, no telemetry, and no risky registry cleaners — just fast, transparent tools for keeping Windows clean, updated, secure, and healthy.

## Download

Grab the latest Windows installer (`PC Care Setup <ver>.exe`) or portable ZIP (`PC-Care_<ver>_x64-portable.zip`) from the [**Releases**](https://github.com/JiveTurkey80/pc-care/releases) page.

---

## Features

### System Overview, Health Score & Security
- **Health Score & "Needs Attention" List:** Live 0–100 health ring with actionable one-click items covering disk space, SMART status, pending restarts, app updates, new startup entries, memory, watched apps, cleanup age, schedule, and security.
- **Security Status Card:** Displays Microsoft Defender (real-time protection & definition age), Windows Firewall profiles, and BitLocker encryption status on `C:`, with one-click buttons for **Windows Security** and **Run Quick Scan**.
- **Run Maintenance Wizard:** Guided one-click maintenance dialog that previews restore point creation, cleanup categories with sizes, app updates, and a Defender quick scan before running them step by step.
- **Recent Activity Timeline:** Unified, filterable activity feed on Overview and Schedule (`Maintenance`, `Cleanup`, `Updates`, `Security`, `Watchdog`, `System`).
- **System Stats & Process Watchdog:** Live memory usage, uptime, OS build details, per-drive capacity bars (with one-click reconnect for mapped network drives), and auto-restart monitoring for watched background utilities (e.g., `Everything`, `FanControl`, `windhawk`, `RTSS`). How often PC Care looks for those apps is set in Settings.

### App Updates (`winget`)
- Scans installed software for available updates via Windows Package Manager (`winget`).
- **Automatic User-Scope Fallback:** Because PC Care runs elevated as Administrator, any `winget` package installed in user scope that blocks admin upgrades is automatically retried in standard user context.
- **Persistent Exclusions, Pins & History:** Exclude packages from bulk updates, pin packages directly in `winget`, track update history, and optionally create a System Restore Point before upgrading.

### Safe Temp & Cache Cleaner
- Targets safe, rebuildable temporary directories and caches (User Temp, Windows Temp, Recycle Bin, DirectX/GPU Shader Caches, browser caches, and optional developer caches like `npm`, `pip`, and `Cargo`).
- **Windows.old & Delivery Optimization Cleanup:** Opt-in removal of Previous Windows Installations (`Windows.old`) and Delivery Optimization Cache via Windows' native Disk Cleanup (`cleanmgr`).
- Safely skips locked or in-use files and tracks lifetime disk space freed.

### Disk Tools
- **Duplicate File Finder:** Scans a selected drive above a configurable size threshold (`1 MB+`, `10 MB+`, `100 MB+`), grouping by size → sampled hash → byte-for-byte verification while skipping system and build (`target`) folders. Keeps the oldest copy by default and sends extra copies safely to the **Recycle Bin**.
- **SMART Drive Health:** Checks physical disk health and status.
- **Large File Finder:** Quickly locates space-hogging files and folders above a chosen size threshold.
- **Leftover App Folders:** Identifies stale `AppData` / `ProgramData` directories that no longer match installed software and moves removals safely to the **Recycle Bin**.

### Startup & Weekly Auto-Maintenance
- **Startup Watchdog:** Audits Windows Registry `Run` keys, Startup folders, and logon/boot Scheduled Tasks against a known-good baseline, notifying you when new startup items appear.
- **Weekly Headless Auto-Maintenance:** Registers a native Windows Scheduled Task (`pc-care.exe --auto-maintain`) to run your selected cleanup and update tasks on a schedule, with AC-power and fullscreen-app checks.

### Settings, Theme & Tools
- **Native Windows 11 Styling:** Follows system light/dark mode and accent colors (with custom accent & Material Symbols icons) and autosaves maintenance preferences.
- **Integrations & Backup:** Diagnoses `Everything` and `Windhawk`, monitors custom Scheduled Tasks, creates manual System Restore Points, and exports/imports configuration JSON.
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
- *(Optional, for live-reload dev mode)* [Node.js](https://nodejs.org/)
- *(Optional, for NSIS installer packaging)* [NSIS](https://nsis.sourceforge.io/) (`makensis.exe`)

### Build & Run (Dev / Release)

```powershell
# Live-reload dev mode (auto-installs @tauri-apps/cli)
.\compile.bat

# Build release binary and launch
.\compile.bat release

# Or build release binary directly with Cargo
cd src-tauri
cargo build --release
```

### Package Portable ZIP & NSIS Installer

```powershell
.\build.bat
```

Local packages are written to `release\` (`PC Care Setup <ver>.exe`, `PC-Care_<ver>_x64-portable.zip`, and `.sha256`).
