//! Disk health (SMART), large file finder, and leftover AppData folder finder.
use crate::config::*;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::SystemTime;
use sysinfo::System;
use walkdir::WalkDir;

fn fmt_date(t: SystemTime) -> String {
    DateTime::<Local>::from(t).format("%Y-%m-%d").to_string()
}

// ---------------- Disk health ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskVolume {
    pub letter: String,
    pub label: String,
    pub size: Option<f64>,
    pub free: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskHealth {
    pub name: String,
    pub media_type: String,
    pub bus_type: String,
    pub health: String,
    pub operational: String,
    pub size: Option<f64>,
    pub temp_c: Option<f64>,
    pub wear_percent: Option<f64>,
    pub power_on_hours: Option<f64>,
    pub read_errors: Option<f64>,
    pub write_errors: Option<f64>,
    #[serde(default, deserialize_with = "one_or_many_volumes")]
    pub volumes: Vec<DiskVolume>,
}

fn one_or_many_volumes<'de, D>(deserializer: D) -> Result<Vec<DiskVolume>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    match value {
        serde_json::Value::Null => Ok(Vec::new()),
        serde_json::Value::Array(items) => items
            .into_iter()
            .map(|item| serde_json::from_value(item).map_err(serde::de::Error::custom))
            .collect(),
        other => Ok(vec![serde_json::from_value(other).map_err(serde::de::Error::custom)?]),
    }
}

pub fn get_disk_health() -> Result<Vec<DiskHealth>, String> {
    let script = r#"
$out = foreach ($d in Get-PhysicalDisk) {
  $r = $d | Get-StorageReliabilityCounter -ErrorAction SilentlyContinue
  $diskNum = $null
  try { $diskNum = [int]$d.DeviceId } catch {}
  $vols = @()
  if ($diskNum -ne $null) {
    $vols = @(Get-Partition -DiskNumber $diskNum -ErrorAction SilentlyContinue |
      Where-Object { $_.DriveLetter } |
      ForEach-Object {
        $vol = Get-Volume -DriveLetter $_.DriveLetter -ErrorAction SilentlyContinue
        [PSCustomObject]@{
          letter = "$($_.DriveLetter):"
          label = if ($vol) { [string]$vol.FileSystemLabel } else { "" }
          size = if ($vol -and $vol.Size) { [double]$vol.Size } else { $null }
          free = if ($vol -and $null -ne $vol.SizeRemaining) { [double]$vol.SizeRemaining } else { $null }
        }
      })
  }
  [PSCustomObject]@{
    name = [string]$d.FriendlyName
    media_type = [string]$d.MediaType
    bus_type = [string]$d.BusType
    health = [string]$d.HealthStatus
    operational = [string]$d.OperationalStatus
    size = [double]$d.Size
    temp_c = if ($r -and $r.Temperature -gt 0) { $r.Temperature } else { $null }
    wear_percent = if ($r) { $r.Wear } else { $null }
    power_on_hours = if ($r) { $r.PowerOnHours } else { $null }
    read_errors = if ($r) { $r.ReadErrorsTotal } else { $null }
    write_errors = if ($r) { $r.WriteErrorsTotal } else { $null }
    volumes = @($vols)
  }
}
ConvertTo-Json -Compress -Depth 5 -InputObject @($out)
"#;
    let raw = run_powershell(script)?;
    Ok(parse_json_list::<DiskHealth>(&raw))
}

// ---------------- Safe delete / reveal ----------------

pub fn reveal_path(path: String) -> Result<(), String> {
    if path.contains('"') {
        return Err("That path cannot be opened from here.".to_string());
    }
    let resolved = canonical_existing(Path::new(&path))?;
    if !resolved.exists() {
        return Err("Path no longer exists".to_string());
    }
    Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", resolved.display()))
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn validate_recycle_target(path: &str) -> Result<PathBuf, String> {
    let original = PathBuf::from(path);
    if !original.exists() {
        return Err("Path no longer exists".to_string());
    }
    if is_reparse_point(&original) {
        return Err("Links and junctions cannot be recycled from here.".to_string());
    }

    let resolved = canonical_existing(&original)?;
    if is_reparse_point(&resolved) || is_protected_recycle_path(&resolved) {
        return Err("This location is protected and cannot be removed from here.".to_string());
    }
    Ok(resolved)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecycleSummary {
    pub moved: u32,
    pub failed: Vec<String>,
}

pub fn recycle_paths(paths: Vec<String>) -> Result<RecycleSummary, String> {
    let mut failed = Vec::new();
    let mut targets = Vec::new();
    for raw in paths {
        match validate_recycle_target(&raw) {
            Ok(resolved) => targets.push(resolved.to_string_lossy().to_string()),
            Err(e) => failed.push(format!("{}: {}", raw, e)),
        }
    }
    if targets.is_empty() {
        return Ok(RecycleSummary { moved: 0, failed });
    }

    let items = targets
        .iter()
        .map(|p| format!("'{}'", ps_quote(p)))
        .collect::<Vec<_>>()
        .join(",");
    let script = format!(
        "Add-Type -AssemblyName Microsoft.VisualBasic; foreach ($p in @({})) {{ try {{ [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($p,'OnlyErrorDialogs','SendToRecycleBin') }} catch {{}} }}",
        items
    );
    run_powershell(&script)?;

    let mut moved = 0u32;
    for target in targets {
        if Path::new(&target).exists() {
            failed.push(format!("{}: Windows did not move that item to the Recycle Bin.", target));
        } else {
            moved += 1;
            append_log(&format!("Sent to Recycle Bin: {}", target));
        }
    }
    Ok(RecycleSummary { moved, failed })
}

pub fn recycle_path(path: String) -> Result<(), String> {
    let resolved = validate_recycle_target(&path)?;

    let method = if resolved.is_dir() {
        "DeleteDirectory"
    } else {
        "DeleteFile"
    };
    let resolved_str = resolved.to_string_lossy().to_string();
    let script = format!(
        "Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::{}('{}','OnlyErrorDialogs','SendToRecycleBin')",
        method,
        ps_quote(&resolved_str)
    );
    run_powershell(&script)?;
    if resolved.exists() {
        return Err("Windows did not move that item to the Recycle Bin.".to_string());
    }
    append_log(&format!("Sent to Recycle Bin: {}", resolved_str));
    Ok(())
}

// ---------------- Large file finder ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LargeFile {
    pub path: String,
    pub size: u64,
    pub modified: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderUsage {
    pub name: String,
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskScanResult {
    pub root: String,
    pub files: Vec<LargeFile>,
    pub folders: Vec<FolderUsage>,
    pub total_bytes: u64,
    pub file_count: u64,
}

static LARGE_SCAN_CANCEL: AtomicBool = AtomicBool::new(false);
static LEFTOVER_SCAN_CANCEL: AtomicBool = AtomicBool::new(false);
static LARGE_SCAN_PENDING_STOP: AtomicBool = AtomicBool::new(false);
static LEFTOVER_SCAN_PENDING_STOP: AtomicBool = AtomicBool::new(false);
static LARGE_SCAN_ID: AtomicU64 = AtomicU64::new(1);
static LEFTOVER_SCAN_ID: AtomicU64 = AtomicU64::new(1);

fn scan_stopped_error() -> String {
    "Scan stopped".to_string()
}

fn begin_scan(id: &AtomicU64, cancel: &AtomicBool, pending_stop: &AtomicBool) -> Result<u64, String> {
    let scan_id = id.fetch_add(1, Ordering::SeqCst) + 1;
    cancel.store(false, Ordering::SeqCst);
    if pending_stop.swap(false, Ordering::SeqCst) || id.load(Ordering::SeqCst) != scan_id {
        cancel.store(true, Ordering::SeqCst);
        return Err(scan_stopped_error());
    }
    Ok(scan_id)
}

fn stop_scan(id: &AtomicU64, cancel: &AtomicBool, pending_stop: &AtomicBool) {
    pending_stop.store(true, Ordering::SeqCst);
    cancel.store(true, Ordering::SeqCst);
    id.fetch_add(1, Ordering::SeqCst);
}

pub fn begin_large_file_scan() -> Result<u64, String> {
    begin_scan(&LARGE_SCAN_ID, &LARGE_SCAN_CANCEL, &LARGE_SCAN_PENDING_STOP)
}

pub fn begin_leftover_scan() -> Result<u64, String> {
    begin_scan(&LEFTOVER_SCAN_ID, &LEFTOVER_SCAN_CANCEL, &LEFTOVER_SCAN_PENDING_STOP)
}

pub fn stop_large_file_scan() {
    stop_scan(&LARGE_SCAN_ID, &LARGE_SCAN_CANCEL, &LARGE_SCAN_PENDING_STOP);
}

pub fn stop_leftover_scan() {
    stop_scan(&LEFTOVER_SCAN_ID, &LEFTOVER_SCAN_CANCEL, &LEFTOVER_SCAN_PENDING_STOP);
}

fn large_scan_cancelled(scan_id: u64) -> bool {
    LARGE_SCAN_CANCEL.load(Ordering::SeqCst) || LARGE_SCAN_ID.load(Ordering::SeqCst) != scan_id
}

fn leftover_scan_cancelled(scan_id: u64) -> bool {
    LEFTOVER_SCAN_CANCEL.load(Ordering::SeqCst) || LEFTOVER_SCAN_ID.load(Ordering::SeqCst) != scan_id
}

pub fn scan_large_files(root: String, min_mb: u64, limit: usize, scan_id: u64) -> Result<DiskScanResult, String> {
    let root_path = PathBuf::from(&root);
    if !root_path.is_dir() {
        return Err(format!("Not a folder: {}", root));
    }
    let min_bytes = min_mb.saturating_mul(1024 * 1024);

    let mut files: Vec<LargeFile> = Vec::new();
    let mut folder_sizes: HashMap<String, u64> = HashMap::new();
    let mut total = 0u64;
    let mut count = 0u64;

    for entry in WalkDir::new(&root_path).into_iter().filter_map(|e| e.ok()) {
        if large_scan_cancelled(scan_id) {
            return Err(scan_stopped_error());
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let size = meta.len();
        total = total.saturating_add(size);
        count += 1;

        let top = entry
            .path()
            .strip_prefix(&root_path)
            .ok()
            .and_then(|rel| {
                let mut c = rel.components();
                let first = c.next()?;
                if c.next().is_some() {
                    Some(first.as_os_str().to_string_lossy().to_string())
                } else {
                    None
                }
            })
            .unwrap_or_else(|| "(files directly in root)".to_string());
        *folder_sizes.entry(top).or_insert(0) += size;

        if size >= min_bytes {
            files.push(LargeFile {
                path: entry.path().to_string_lossy().to_string(),
                size,
                modified: meta.modified().map(fmt_date).unwrap_or_default(),
            });
            if files.len() > limit.saturating_mul(4).max(200) {
                files.sort_by(|a, b| b.size.cmp(&a.size));
                files.truncate(limit);
            }
        }
    }

    files.sort_by(|a, b| b.size.cmp(&a.size));
    files.truncate(limit);

    let mut folders: Vec<FolderUsage> = folder_sizes
        .into_iter()
        .map(|(name, size)| FolderUsage {
            path: root_path.join(&name).to_string_lossy().to_string(),
            name,
            size,
        })
        .collect();
    folders.sort_by(|a, b| b.size.cmp(&a.size));
    folders.truncate(25);

    Ok(DiskScanResult {
        root,
        files,
        folders,
        total_bytes: total,
        file_count: count,
    })
}

// ---------------- Leftover folder finder ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Leftover {
    pub path: String,
    pub name: String,
    pub location: String,
    pub size: u64,
    pub last_modified: String,
    pub age_days: u64,
}

fn norm_alnum(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}

fn push_installed_name(names: &mut Vec<String>, raw: &str) {
    let n = norm_alnum(raw);
    if n.len() >= 3 {
        names.push(n);
    }
}

fn push_installed_path(names: &mut Vec<String>, path: &Path) {
    if let Some(name) = path.file_name() {
        let raw = name.to_string_lossy();
        let trimmed = raw.trim_end_matches(".exe").trim_end_matches(".EXE");
        push_installed_name(names, trimmed);
    }
}

fn collect_child_dir_names(names: &mut Vec<String>, dir: &Path) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        if entry.path().is_dir() {
            push_installed_path(names, &entry.path());
        }
    }
}

fn collect_start_menu_names(names: &mut Vec<String>) {
    let mut roots = vec![PathBuf::from(
        r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs",
    )];
    if let Ok(appdata) = std::env::var("APPDATA") {
        roots.push(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    for root in roots {
        for entry in WalkDir::new(&root).max_depth(4).into_iter().filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.is_dir() {
                push_installed_path(names, path);
            } else if path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("lnk"))
                .unwrap_or(false)
            {
                if let Some(stem) = path.file_stem() {
                    push_installed_name(names, &stem.to_string_lossy());
                }
            }
        }
    }
}

fn steam_library_roots() -> Vec<PathBuf> {
    let mut roots = vec![PathBuf::from(r"C:\Program Files (x86)\Steam")];
    let vdf = PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\libraryfolders.vdf");
    if let Ok(text) = fs::read_to_string(vdf) {
        for line in text.lines() {
            let trimmed = line.trim();
            if !trimmed.starts_with("\"path\"") {
                continue;
            }
            if let Some(start) = trimmed.rfind('"').and_then(|end| {
                trimmed[..end].rfind('"').map(|start| (start + 1, end))
            }) {
                let path = trimmed[start.0..start.1].replace("\\\\", "\\");
                if !path.is_empty() {
                    roots.push(PathBuf::from(path));
                }
            }
        }
    }
    roots.sort();
    roots.dedup();
    roots
}

fn collect_steam_names(names: &mut Vec<String>) {
    for root in steam_library_roots() {
        let steamapps = root.join("steamapps");
        collect_child_dir_names(names, &steamapps.join("common"));
        let Ok(rd) = fs::read_dir(&steamapps) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            let fname = entry.file_name().to_string_lossy().to_string();
            if !fname.starts_with("appmanifest_") || !fname.ends_with(".acf") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            for line in text.lines() {
                let trimmed = line.trim();
                if !(trimmed.starts_with("\"name\"") || trimmed.starts_with("\"installdir\"")) {
                    continue;
                }
                if let Some((start, end)) = trimmed.rfind('"').and_then(|end| {
                    trimmed[..end].rfind('"').map(|start| (start + 1, end))
                }) {
                    push_installed_name(names, &trimmed[start..end]);
                }
            }
        }
    }
}

fn collect_epic_names(names: &mut Vec<String>) {
    let manifests = PathBuf::from(r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests");
    let Ok(rd) = fs::read_dir(manifests) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("item") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        if let Some(name) = value.get("DisplayName").and_then(|v| v.as_str()) {
            push_installed_name(names, name);
        }
        if let Some(name) = value.get("AppName").and_then(|v| v.as_str()) {
            push_installed_name(names, name);
        }
        if let Some(location) = value.get("InstallLocation").and_then(|v| v.as_str()) {
            push_installed_path(names, Path::new(location));
        }
    }
    collect_child_dir_names(names, Path::new(r"C:\Program Files\Epic Games"));
    collect_child_dir_names(names, Path::new(r"C:\Program Files (x86)\Epic Games"));
}

fn add_launcher_aliases(names: &mut Vec<String>) {
    let has = |token: &str| names.iter().any(|name| name == token || name.contains(token));
    let ea_installed = has("eaapp") || names.iter().any(|name| name == "ea");
    let epic_installed = has("epicgameslauncher") || has("epicgames");
    if ea_installed {
        for alias in ["eadesktop", "ealaunchhelper", "origin", "eagames"] {
            push_installed_name(names, alias);
        }
    }
    if epic_installed {
        for alias in ["unrealenginelauncher", "epicgameslauncher", "epicgames"] {
            push_installed_name(names, alias);
        }
    }
}

fn folder_matches_installed(folder: &str, installed: &[String]) -> bool {
    installed.iter().any(|name| {
        name == folder
            || name.contains(folder)
            || (name.len() >= 4 && folder.contains(name.as_str()))
    })
}

fn installed_names() -> Vec<String> {
    let mut names: Vec<String> = Vec::new();

    let script = r#"
$paths = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*','HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*','HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*'
Get-ItemProperty $paths -ErrorAction SilentlyContinue | ForEach-Object {
  $_.DisplayName
  $_.Publisher
  $_.PSChildName
  if ($_.InstallLocation) { Split-Path $_.InstallLocation -Leaf }
  if ($_.DisplayIcon) { [IO.Path]::GetFileNameWithoutExtension(($_.DisplayIcon -split ',')[0]) }
}
Get-AppxPackage -ErrorAction SilentlyContinue | ForEach-Object { $_.Name }
"#;
    if let Ok(out) = run_powershell(script) {
        for line in out.lines() {
            push_installed_name(&mut names, line);
        }
    }

    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    for dir in [
        PathBuf::from(r"C:\Program Files"),
        PathBuf::from(r"C:\Program Files (x86)"),
        PathBuf::from(&local).join("Programs"),
        PathBuf::from(r"C:\XboxGames"),
        PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games"),
        PathBuf::from(r"C:\GOG Games"),
    ] {
        collect_child_dir_names(&mut names, &dir);
    }

    collect_steam_names(&mut names);
    collect_epic_names(&mut names);
    collect_start_menu_names(&mut names);

    let sys = System::new_all();
    for p in sys.processes().values() {
        push_installed_name(
            &mut names,
            p.name().to_string_lossy().trim_end_matches(".exe"),
        );
    }

    add_launcher_aliases(&mut names);
    names.sort();
    names.dedup();
    names
}

fn dir_size(path: &Path, scan_id: u64) -> Result<u64, String> {
    let mut total = 0u64;
    for entry in WalkDir::new(path) {
        if leftover_scan_cancelled(scan_id) {
            return Err(scan_stopped_error());
        }
        let Ok(entry) = entry else {
            continue;
        };
        if !entry.file_type().is_file() {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            total = total.saturating_add(meta.len());
        }
    }
    Ok(total)
}

pub fn scan_leftovers(scan_id: u64) -> Result<Vec<Leftover>, String> {
    const SKIP: &[&str] = &[
        "microsoft", "windows", "packages", "temp", "programs", "history", "d3dscache",
        "crashdumps", "connecteddevicesplatform", "publishers", "comms", "virtualstore",
        "diagnostics", "packagecache", "ssh", "microsoftedge", "pip", "npm", "nuget", "cache",
        "caches", "cargo", "rustup", "pccare", "dotnet", "wer", "microsoftedge", "tauri",
        "placeholdertilelogofolder", "applicationdata", "installer", "software", "usoshared",
        "usoprivate", "ssh", "regid", "startmenu", "desktop", "documents", "downloads",
        "nvidia", "amd", "intel", "google", "mozilla", "discord", "steam", "epicgames",
        "spotify", "adobe", "dropbox", "onedrive", "icloud", "apple", "oracle", "java",
        "npmcache", "arduino15", "arduino", "pipcache", "yarn", "pnpm",
    ];

    let installed = installed_names();
    if leftover_scan_cancelled(scan_id) {
        return Err(scan_stopped_error());
    }
    let cfg = load_config();

    let roots: Vec<(&str, String)> = vec![
        ("Roaming", std::env::var("APPDATA").unwrap_or_default()),
        ("Local", std::env::var("LOCALAPPDATA").unwrap_or_default()),
        ("ProgramData", r"C:\ProgramData".to_string()),
    ];

    let mut results = Vec::new();
    let now = SystemTime::now();

    for (label, root) in roots {
        if root.is_empty() {
            continue;
        }
        let Ok(rd) = fs::read_dir(&root) else {
            continue;
        };
        for entry in rd.flatten() {
            if leftover_scan_cancelled(scan_id) {
                return Err(scan_stopped_error());
            }
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let n = norm_alnum(&name);
            if n.len() < 3 || SKIP.contains(&n.as_str()) {
                continue;
            }
            let path_str = path.to_string_lossy().to_string();
            if leftover_is_ignored(&cfg.ignored_leftovers, &path_str) {
                continue;
            }
            if folder_matches_installed(&n, &installed) {
                continue;
            }

            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let Ok(modified) = meta.modified() else {
                continue;
            };
            let age_days = now
                .duration_since(modified)
                .map(|d| d.as_secs() / 86_400)
                .unwrap_or(0);
            if age_days < 30 {
                continue;
            }

            let size = dir_size(&path, scan_id)?;
            if size < 100 * 1024 {
                continue;
            }

            results.push(Leftover {
                path: path_str,
                name,
                location: label.to_string(),
                size,
                last_modified: fmt_date(modified),
                age_days,
            });
        }
    }

    results.sort_by(|a, b| b.size.cmp(&a.size));
    results.truncate(150);
    Ok(results)
}

fn normalize_leftover_path(path: &str) -> String {
    path.trim()
        .trim_end_matches(['\\', '/'])
        .replace('/', "\\")
        .to_ascii_lowercase()
}

fn leftover_is_ignored(ignored: &[String], path: &str) -> bool {
    let needle = normalize_leftover_path(path);
    ignored
        .iter()
        .any(|item| normalize_leftover_path(item) == needle)
}

pub fn ignore_leftover(path: String) -> Result<(), String> {
    let stored = path.trim().trim_end_matches(['\\', '/']).to_string();
    let mut cfg = load_config();
    if !leftover_is_ignored(&cfg.ignored_leftovers, &stored) {
        cfg.ignored_leftovers.push(stored);
        save_config(&cfg)?;
    }
    Ok(())
}
