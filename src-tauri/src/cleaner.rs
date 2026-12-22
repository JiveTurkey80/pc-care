use crate::config::{append_log, load_config, run_powershell, save_config};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupCategory {
    pub id: String,
    pub name: String,
    pub description: String,
    pub default_selected: bool,
    pub bytes: u64,
    pub file_count: u64,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupResult {
    pub bytes_freed: u64,
    pub files_deleted: u64,
    pub files_skipped: u64,
    pub total_lifetime_freed: u64,
}

fn category_paths(id: &str) -> Vec<PathBuf> {
    let temp = std::env::var("TEMP").unwrap_or_default();
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let profile = std::env::var("USERPROFILE").unwrap_or_default();

    match id {
        "user_temp" => vec![PathBuf::from(temp)],
        "windows_temp" => vec![PathBuf::from(r"C:\Windows\Temp")],
        "shader_cache" => vec![
            PathBuf::from(&local).join("D3DSCache"),
            PathBuf::from(&local).join(r"NVIDIA\DXCache"),
            PathBuf::from(&local).join(r"AMD\DxCache"),
        ],
        "windows_update" => vec![PathBuf::from(r"C:\Windows\SoftwareDistribution\Download")],
        "dev_caches" => vec![
            PathBuf::from(&local).join("npm-cache"),
            PathBuf::from(&local).join(r"pip\Cache"),
            PathBuf::from(&profile).join(r".cargo\registry\cache"),
        ],
        _ => Vec::new(),
    }
    .into_iter()
    .filter(|p| !p.as_os_str().is_empty() && p.exists())
    .collect()
}

fn measure_paths(paths: &[PathBuf]) -> (u64, u64) {
    let mut bytes = 0u64;
    let mut count = 0u64;
    for root in paths {
        for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
            if entry.file_type().is_file() {
                if let Ok(meta) = entry.metadata() {
                    bytes = bytes.saturating_add(meta.len());
                    count = count.saturating_add(1);
                }
            }
        }
    }
    (bytes, count)
}

fn measure_recycle_bin() -> (u64, u64) {
    let script = r#"
$shell = New-Object -ComObject Shell.Application
$rb = $shell.NameSpace(0xA)
$items = $rb.Items()
$count = $items.Count
$size = 0
foreach ($i in $items) { $size += $i.Size }
Write-Output "$size|$count"
"#;
    if let Ok(out) = run_powershell(script) {
        let parts: Vec<&str> = out.split('|').collect();
        if parts.len() == 2 {
            let bytes = parts[0].trim().parse::<u64>().unwrap_or(0);
            let count = parts[1].trim().parse::<u64>().unwrap_or(0);
            return (bytes, count);
        }
    }
    (0, 0)
}

fn clean_directory_contents(root: &Path) -> (u64, u64, u64) {
    let mut freed = 0u64;
    let mut deleted = 0u64;
    let mut skipped = 0u64;

    // Delete files first, then empty directories deepest-first
    let mut dirs: Vec<PathBuf> = Vec::new();
    for entry in WalkDir::new(root).min_depth(1).into_iter().filter_map(|e| e.ok()) {
        let path = entry.path().to_path_buf();
        if entry.file_type().is_file() {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            match fs::remove_file(&path) {
                Ok(_) => {
                    freed = freed.saturating_add(size);
                    deleted = deleted.saturating_add(1);
                }
                Err(_) => {
                    skipped = skipped.saturating_add(1);
                }
            }
        } else if entry.file_type().is_dir() {
            dirs.push(path);
        }
    }

    dirs.sort_by(|a, b| b.components().count().cmp(&a.components().count()));
    for d in dirs {
        let _ = fs::remove_dir(d);
    }

    (freed, deleted, skipped)
}

pub fn scan_cleanup_categories() -> Vec<CleanupCategory> {
    let defs = [
        (
            "user_temp",
            "User Temp Files",
            "Temporary files created by apps in %TEMP%",
            true,
        ),
        (
            "recycle_bin",
            "Recycle Bin",
            "Files waiting in the Windows Recycle Bin",
            true,
        ),
        (
            "shader_cache",
            "GPU & DirectX Shader Caches",
            "Rebuilt automatically by games (DirectX, NVIDIA, AMD)",
            true,
        ),
        (
            "windows_temp",
            "Windows System Temp",
            "Temporary files in C:\\Windows\\Temp (some require Admin)",
            true,
        ),
        (
            "windows_update",
            "Windows Update Download Cache",
            "Old installer files in SoftwareDistribution\\Download",
            false,
        ),
        (
            "dev_caches",
            "Developer Package Caches",
            "npm, pip, and Cargo registry download caches",
            false,
        ),
    ];

    defs.into_iter()
        .map(|(id, name, desc, default_selected)| {
            if id == "recycle_bin" {
                let (bytes, file_count) = measure_recycle_bin();
                CleanupCategory {
                    id: id.to_string(),
                    name: name.to_string(),
                    description: desc.to_string(),
                    default_selected,
                    bytes,
                    file_count,
                    paths: vec!["Recycle Bin".to_string()],
                }
            } else {
                let paths = category_paths(id);
                let (bytes, file_count) = measure_paths(&paths);
                CleanupCategory {
                    id: id.to_string(),
                    name: name.to_string(),
                    description: desc.to_string(),
                    default_selected,
                    bytes,
                    file_count,
                    paths: paths.iter().map(|p| p.to_string_lossy().to_string()).collect(),
                }
            }
        })
        .collect()
}

pub fn run_cleanup(category_ids: Vec<String>) -> Result<CleanupResult, String> {
    let mut bytes_freed = 0u64;
    let mut files_deleted = 0u64;
    let mut files_skipped = 0u64;

    for id in &category_ids {
        if id == "recycle_bin" {
            let (before_bytes, before_count) = measure_recycle_bin();
            if before_count > 0 {
                let _ = run_powershell("Clear-RecycleBin -Force -ErrorAction SilentlyContinue");
                let (after_bytes, after_count) = measure_recycle_bin();
                bytes_freed = bytes_freed.saturating_add(before_bytes.saturating_sub(after_bytes));
                files_deleted =
                    files_deleted.saturating_add(before_count.saturating_sub(after_count));
            }
        } else {
            for p in category_paths(id) {
                let (f, d, s) = clean_directory_contents(&p);
                bytes_freed = bytes_freed.saturating_add(f);
                files_deleted = files_deleted.saturating_add(d);
                files_skipped = files_skipped.saturating_add(s);
            }
        }
    }

    let mut cfg = load_config();
    cfg.total_bytes_freed = cfg.total_bytes_freed.saturating_add(bytes_freed);
    cfg.last_cleanup_at = Some(Local::now().format("%Y-%m-%d %H:%M").to_string());
    let _ = save_config(&cfg);

    append_log(&format!(
        "Cleanup finished: freed {:.2} MB ({} files deleted, {} locked/skipped)",
        bytes_freed as f64 / (1024.0 * 1024.0),
        files_deleted,
        files_skipped
    ));

    Ok(CleanupResult {
        bytes_freed,
        files_deleted,
        files_skipped,
        total_lifetime_freed: cfg.total_bytes_freed,
    })
}
