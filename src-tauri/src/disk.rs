//! Disk health (SMART), large file finder, and leftover AppData folder finder.
use crate::config::*;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;
use sysinfo::System;
use walkdir::WalkDir;

fn fmt_date(t: SystemTime) -> String {
    DateTime::<Local>::from(t).format("%Y-%m-%d").to_string()
}

// ---------------- Disk health ----------------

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
}

pub fn get_disk_health() -> Result<Vec<DiskHealth>, String> {
    let script = r#"
$out = foreach ($d in Get-PhysicalDisk) {
  $r = $d | Get-StorageReliabilityCounter -ErrorAction SilentlyContinue
  [PSCustomObject]@{
    name = [string]$d.FriendlyName
    media_type = [string]$d.MediaType
    bus_type = [string]$d.BusType
    health = [string]$d.HealthStatus
    operational = [string]$d.OperationalStatus
    size = [double]$d.Size
    temp_c = if ($r) { $r.Temperature } else { $null }
    wear_percent = if ($r) { $r.Wear } else { $null }
    power_on_hours = if ($r) { $r.PowerOnHours } else { $null }
    read_errors = if ($r) { $r.ReadErrorsTotal } else { $null }
    write_errors = if ($r) { $r.WriteErrorsTotal } else { $null }
  }
}
ConvertTo-Json -Compress -InputObject @($out)
"#;
    let raw = run_powershell(script)?;
    Ok(parse_json_list::<DiskHealth>(&raw))
}

// ---------------- Safe delete / reveal ----------------

pub fn reveal_path(path: String) -> Result<(), String> {
    if !Path::new(&path).exists() {
        return Err("Path no longer exists".to_string());
    }
    Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", path))
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn recycle_path(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err("Path no longer exists".to_string());
    }
    let lower = path.to_lowercase().replace('/', "\\");
    let lower = lower.trim_end_matches('\\').to_string();
    let protected = [
        r"c:\windows",
        r"c:\program files",
        r"c:\program files (x86)",
        r"c:\programdata\microsoft",
    ];
    let profile = std::env::var("USERPROFILE")
        .unwrap_or_default()
        .to_lowercase();
    let is_protected = protected
        .iter()
        .any(|b| lower == *b || lower.starts_with(&format!("{}\\", b)));
    if p.parent().is_none() || lower == profile || lower == r"c:\users" || is_protected {
        return Err("This location is protected and cannot be removed from here.".to_string());
    }

    let method = if p.is_dir() { "DeleteDirectory" } else { "DeleteFile" };
    let script = format!(
        "Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::{}('{}','OnlyErrorDialogs','SendToRecycleBin')",
        method,
        ps_quote(&path)
    );
    run_powershell(&script)?;
    append_log(&format!("Sent to Recycle Bin: {}", path));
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

pub fn scan_large_files(root: String, min_mb: u64, limit: usize) -> Result<DiskScanResult, String> {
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

fn installed_names() -> Vec<String> {
    let mut names: Vec<String> = Vec::new();

    let script = r#"
$paths = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*','HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*','HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*'
Get-ItemProperty $paths -ErrorAction SilentlyContinue | ForEach-Object { $_.DisplayName; $_.Publisher }
Get-AppxPackage -ErrorAction SilentlyContinue | ForEach-Object { $_.Name }
"#;
    if let Ok(out) = run_powershell(script) {
        for line in out.lines() {
            let n = norm_alnum(line);
            if n.len() >= 3 {
                names.push(n);
            }
        }
    }

    // Program Files style folders (also catches portable installs)
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let dirs = vec![
        PathBuf::from(r"C:\Program Files"),
        PathBuf::from(r"C:\Program Files (x86)"),
        PathBuf::from(&local).join("Programs"),
    ];
    for d in dirs {
        if let Ok(rd) = fs::read_dir(d) {
            for e in rd.flatten() {
                let n = norm_alnum(&e.file_name().to_string_lossy());
                if n.len() >= 3 {
                    names.push(n);
                }
            }
        }
    }

    // Anything currently running
    let sys = System::new_all();
    for p in sys.processes().values() {
        let n = norm_alnum(p.name().to_string_lossy().trim_end_matches(".exe"));
        if n.len() >= 3 {
            names.push(n);
        }
    }

    names.sort();
    names.dedup();
    names
}

fn dir_size(path: &Path) -> u64 {
    WalkDir::new(path)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

pub fn scan_leftovers() -> Result<Vec<Leftover>, String> {
    const SKIP: &[&str] = &[
        "microsoft", "windows", "packages", "temp", "programs", "history", "d3dscache",
        "crashdumps", "connecteddevicesplatform", "publishers", "comms", "virtualstore",
        "diagnostics", "packagecache", "ssh", "microsoftedge", "pip", "npm", "nuget", "cache",
        "caches", "cargo", "rustup", "pccare", "dotnet", "wer", "microsoftedge", "tauri",
        "placeholdertilelogofolder", "applicationdata", "installer", "software", "usoshared",
        "usoprivate", "ssh", "regid", "startmenu", "desktop", "documents", "downloads",
    ];

    let installed = installed_names();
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
            if cfg
                .ignored_leftovers
                .iter()
                .any(|i| i.eq_ignore_ascii_case(&path_str))
            {
                continue;
            }
            if installed
                .iter()
                .any(|i| i.contains(&n) || (i.len() >= 4 && n.contains(i.as_str())))
            {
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

            let size = dir_size(&path);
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

pub fn ignore_leftover(path: String) -> Result<(), String> {
    let mut cfg = load_config();
    if !cfg
        .ignored_leftovers
        .iter()
        .any(|i| i.eq_ignore_ascii_case(&path))
    {
        cfg.ignored_leftovers.push(path);
        save_config(&cfg)?;
    }
    Ok(())
}
