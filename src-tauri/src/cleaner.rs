use crate::config::{
    append_log, canonical_existing, is_forbidden_clean_root, is_reparse_point, is_under_or_equal,
    load_config, path_key, run_powershell, save_config, CREATE_NO_WINDOW,
};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};
use winreg::enums::*;
use winreg::RegKey;

const VOLUME_CACHES: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VolumeCaches";
const CLEANMGR_FLAG: &str = "StateFlags0047";
const CLEANMGR_SAGESET: u32 = 47;
const CLEANUP_IDS: &[&str] = &[
    "user_temp",
    "recycle_bin",
    "shader_cache",
    "windows_temp",
    "windows_update",
    "dev_caches",
    "delivery_optimization",
    "windows_old",
];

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
    pub files_scheduled: u64,
    pub total_lifetime_freed: u64,
    #[serde(default)]
    pub notes: Vec<String>,
}

fn existing_canonical(path: PathBuf) -> Option<PathBuf> {
    if path.as_os_str().is_empty() || !path.exists() || is_reparse_point(&path) {
        return None;
    }
    canonical_existing(&path).ok()
}

fn safe_user_temp() -> Option<PathBuf> {
    let raw = std::env::var("TEMP")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("TMP").ok())?;
    let resolved = existing_canonical(PathBuf::from(raw))?;
    if is_forbidden_clean_root(&resolved) {
        append_log(&format!(
            "Skipped user temp cleanup because TEMP resolved to a protected folder: {}",
            resolved.display()
        ));
        return None;
    }
    let last = resolved
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let local_temp = std::env::var("LOCALAPPDATA")
        .ok()
        .and_then(|local| existing_canonical(PathBuf::from(local).join("Temp")));
    let looks_like_temp = last == "temp" || last == "tmp";
    let under_local_temp = local_temp
        .as_ref()
        .map(|root| is_under_or_equal(&resolved, root))
        .unwrap_or(false);
    if looks_like_temp || under_local_temp {
        Some(resolved)
    } else {
        append_log(&format!(
            "Skipped user temp cleanup because TEMP does not look like a temp folder: {}",
            resolved.display()
        ));
        None
    }
}

fn safe_child(base: &Path, child: &Path) -> Option<PathBuf> {
    let resolved_base = existing_canonical(base.to_path_buf())?;
    let resolved_child = existing_canonical(child.to_path_buf())?;
    if is_forbidden_clean_root(&resolved_child) {
        return None;
    }
    if path_key(&resolved_child) == path_key(&resolved_base) {
        return None;
    }
    if is_under_or_equal(&resolved_child, &resolved_base) {
        Some(resolved_child)
    } else {
        None
    }
}

fn category_paths(id: &str) -> Vec<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let profile = std::env::var("USERPROFILE").unwrap_or_default();
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());

    let paths = match id {
        "user_temp" => safe_user_temp().into_iter().collect(),
        "windows_temp" => safe_child(
            Path::new(&windir),
            &PathBuf::from(&windir).join("Temp"),
        )
        .into_iter()
        .collect(),
        "shader_cache" => {
            let base = PathBuf::from(&local);
            [
                base.join("D3DSCache"),
                base.join(r"NVIDIA\DXCache"),
                base.join(r"AMD\DxCache"),
            ]
            .into_iter()
            .filter_map(|p| safe_child(&base, &p))
            .collect()
        }
        "windows_update" => safe_child(
            Path::new(&windir),
            &PathBuf::from(&windir).join(r"SoftwareDistribution\Download"),
        )
        .into_iter()
        .collect(),
        "dev_caches" => {
            let local_base = PathBuf::from(&local);
            let profile_base = PathBuf::from(&profile);
            let mut out = Vec::new();
            if let Some(p) = safe_child(&local_base, &local_base.join("npm-cache")) {
                out.push(p);
            }
            if let Some(p) = safe_child(&local_base, &local_base.join(r"pip\Cache")) {
                out.push(p);
            }
            if let Some(p) = safe_child(&profile_base, &profile_base.join(r".cargo\registry\cache")) {
                out.push(p);
            }
            out
        }
        "delivery_optimization" => {
            let base = PathBuf::from(&windir)
                .join(r"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization");
            safe_child(&base, &base.join("Cache")).into_iter().collect()
        }
        "windows_old" => {
            let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
            let old = PathBuf::from(format!(r"{}\Windows.old", drive));
            existing_canonical(old).into_iter().collect()
        }
        _ => Vec::new(),
    };

    paths
        .into_iter()
        .filter(|p| p.exists() && !is_reparse_point(p) && !is_forbidden_clean_root(p))
        .collect()
}

fn measure_paths(paths: &[PathBuf]) -> (u64, u64) {
    let mut bytes = 0u64;
    let mut count = 0u64;
    for root in paths {
        for entry in WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
            if entry.file_type().is_symlink() || is_reparse_point(entry.path()) {
                continue;
            }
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

fn to_wide(path: &Path) -> Vec<u16> {
    OsStr::new(path).encode_wide().chain(std::iter::once(0)).collect()
}

fn schedule_delete_on_reboot(path: &Path) -> bool {
    let wide = to_wide(path);
    unsafe {
        MoveFileExW(
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        )
        .is_ok()
    }
}

fn try_remove_file(path: &Path) -> bool {
    if fs::remove_file(path).is_ok() {
        return true;
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            if fs::set_permissions(path, perms).is_ok() && fs::remove_file(path).is_ok() {
                return true;
            }
        }
    }
    false
}

fn clean_directory_contents(root: &Path) -> (u64, u64, u64, u64) {
    let mut freed = 0u64;
    let mut deleted = 0u64;
    let mut skipped = 0u64;
    let mut scheduled = 0u64;

    // Delete files first, then empty directories deepest-first
    let mut dirs: Vec<PathBuf> = Vec::new();
    for entry in WalkDir::new(root).min_depth(1).into_iter().filter_map(|e| e.ok()) {
        let path = entry.path().to_path_buf();
        if entry.file_type().is_symlink() || is_reparse_point(&path) {
            skipped = skipped.saturating_add(1);
            continue;
        }
        if entry.file_type().is_file() {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if try_remove_file(&path) {
                freed = freed.saturating_add(size);
                deleted = deleted.saturating_add(1);
            } else if schedule_delete_on_reboot(&path) {
                scheduled = scheduled.saturating_add(1);
            } else {
                skipped = skipped.saturating_add(1);
            }
        } else if entry.file_type().is_dir() {
            dirs.push(path);
        }
    }

    dirs.sort_by(|a, b| b.components().count().cmp(&a.components().count()));
    for d in dirs {
        if fs::remove_dir(&d).is_err() {
            let _ = schedule_delete_on_reboot(&d);
        }
    }

    (freed, deleted, skipped, scheduled)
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
            false,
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
        (
            "delivery_optimization",
            "Delivery Optimization Cache",
            "Windows Update peer-download cache. Rebuilt as needed (needs Admin)",
            false,
        ),
        (
            "windows_old",
            "Previous Windows Install",
            "Windows.old from the last upgrade. You cannot roll back afterward (needs Admin)",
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

fn cleanmgr_key(id: &str) -> Option<&'static str> {
    match id {
        "windows_old" => Some("Previous Installations"),
        "delivery_optimization" => Some("Delivery Optimization Files"),
        _ => None,
    }
}

fn run_cleanmgr(keys: &[&str]) -> Result<(), String> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let caches = hklm
        .open_subkey_with_flags(VOLUME_CACHES, KEY_READ | KEY_SET_VALUE)
        .map_err(|_| "Requires Administrator privileges.".to_string())?;
    let names: Vec<String> = caches.enum_keys().flatten().collect();
    for name in &names {
        let wanted = keys.iter().any(|k| k.eq_ignore_ascii_case(name));
        if let Ok(sub) = caches.open_subkey_with_flags(name, KEY_SET_VALUE) {
            let flag: u32 = if wanted { 2 } else { 0 };
            let _ = sub.set_value(CLEANMGR_FLAG, &flag);
        }
    }

    let status = std::process::Command::new("cleanmgr.exe")
        .arg(format!("/sagerun:{}", CLEANMGR_SAGESET))
        .creation_flags(CREATE_NO_WINDOW)
        .status();

    for name in &names {
        if let Ok(sub) = caches.open_subkey_with_flags(name, KEY_SET_VALUE) {
            let _ = sub.delete_value(CLEANMGR_FLAG);
        }
    }

    status
        .map(|_| ())
        .map_err(|e| format!("Could not run Windows Disk Cleanup: {}", e))
}

fn measure_ids(ids: &[String]) -> (u64, u64) {
    let paths: Vec<PathBuf> = ids.iter().flat_map(|id| category_paths(id)).collect();
    measure_paths(&paths)
}

pub fn run_cleanup(category_ids: Vec<String>) -> Result<CleanupResult, String> {
    let mut bytes_freed = 0u64;
    let mut files_deleted = 0u64;
    let mut files_skipped = 0u64;
    let mut files_scheduled = 0u64;
    let mut notes: Vec<String> = Vec::new();
    let mut disk_cleanup_ids: Vec<String> = Vec::new();

    for id in &category_ids {
        if !CLEANUP_IDS.contains(&id.as_str()) {
            continue;
        }
        if cleanmgr_key(id).is_some() {
            if !disk_cleanup_ids.contains(id) {
                disk_cleanup_ids.push(id.clone());
            }
            continue;
        }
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
                let (f, d, s, q) = clean_directory_contents(&p);
                bytes_freed = bytes_freed.saturating_add(f);
                files_deleted = files_deleted.saturating_add(d);
                files_skipped = files_skipped.saturating_add(s);
                files_scheduled = files_scheduled.saturating_add(q);
            }
        }
    }

    if !disk_cleanup_ids.is_empty() {
        let (before_bytes, before_count) = measure_ids(&disk_cleanup_ids);
        let keys: Vec<&str> = disk_cleanup_ids
            .iter()
            .filter_map(|id| cleanmgr_key(id))
            .collect();
        match run_cleanmgr(&keys) {
            Ok(()) => {
                let (after_bytes, after_count) = measure_ids(&disk_cleanup_ids);
                let freed = before_bytes.saturating_sub(after_bytes);
                bytes_freed = bytes_freed.saturating_add(freed);
                files_deleted = files_deleted.saturating_add(before_count.saturating_sub(after_count));
                if freed == 0 && before_count > 0 {
                    notes.push("Windows Disk Cleanup did not remove the previous install files. Try again or check the Disk Cleanup app.".to_string());
                }
            }
            Err(e) => notes.push(e),
        }
    }

    let mut cfg = load_config();
    cfg.total_bytes_freed = cfg.total_bytes_freed.saturating_add(bytes_freed);
    cfg.last_cleanup_at = Some(Local::now().format("%Y-%m-%d %H:%M").to_string());
    let _ = save_config(&cfg);

    append_log(&format!(
        "Cleanup finished: freed {:.2} MB ({} files deleted, {} queued for restart, {} locked/skipped)",
        bytes_freed as f64 / (1024.0 * 1024.0),
        files_deleted,
        files_scheduled,
        files_skipped
    ));

    Ok(CleanupResult {
        bytes_freed,
        files_deleted,
        files_skipped,
        files_scheduled,
        total_lifetime_freed: cfg.total_bytes_freed,
        notes,
    })
}
