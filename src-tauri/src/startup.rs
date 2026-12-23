use crate::config::{
    append_log, canonical_existing, is_reparse_point, load_config, path_key, run_powershell,
    save_config, CREATE_NO_WINDOW,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use winreg::enums::*;
use winreg::RegKey;

const APPROVED_RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const APPROVED_RUN32: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32";
const APPROVED_FOLDER: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartupItem {
    pub unique_id: String,
    pub name: String,
    pub command: String,
    pub source: String,
    pub enabled: bool,
    pub is_new: bool,
    pub requires_admin: bool,
    pub raw_key: String,
}

fn read_approved_map(root: winreg::HKEY, subkey: &str) -> HashMap<String, bool> {
    let mut map = HashMap::new();
    let hive = RegKey::predef(root);
    if let Ok(key) = hive.open_subkey(subkey) {
        for (name, val) in key.enum_values().flatten() {
            if let Some(&first) = val.bytes.first() {
                // 0x02 / 0x06 = enabled, 0x03 = disabled
                let enabled = first == 2 || first == 6;
                map.insert(name.to_lowercase(), enabled);
            }
        }
    }
    map
}

/// Machine-wide approval state, overridden by the per-user state (what Task Manager writes).
fn merged_approved(hklm_sub: Option<&str>, hkcu_sub: &str) -> HashMap<String, bool> {
    let mut map = HashMap::new();
    if let Some(sub) = hklm_sub {
        map.extend(read_approved_map(HKEY_LOCAL_MACHINE, sub));
    }
    map.extend(read_approved_map(HKEY_CURRENT_USER, hkcu_sub));
    map
}

fn scan_reg_run(
    root: winreg::HKEY,
    run_subkey: &str,
    approved: &HashMap<String, bool>,
    source_label: &str,
    requires_admin: bool,
    out: &mut Vec<StartupItem>,
) {
    let hive = RegKey::predef(root);
    if let Ok(key) = hive.open_subkey(run_subkey) {
        for (name, val) in key.enum_values().flatten() {
            let fallback = String::from_utf8_lossy(&val.bytes)
                .trim_matches('\0')
                .to_string();
            let cmd = key.get_value::<String, _>(&name).unwrap_or(fallback);
            let enabled = *approved.get(&name.to_lowercase()).unwrap_or(&true);
            out.push(StartupItem {
                unique_id: format!("{}::{}", source_label, name.to_lowercase()),
                name: name.clone(),
                command: cmd,
                source: source_label.to_string(),
                enabled,
                is_new: false,
                requires_admin,
                raw_key: name,
            });
        }
    }
}

fn scan_startup_folder(
    dir: PathBuf,
    approved: &HashMap<String, bool>,
    requires_admin: bool,
    out: &mut Vec<StartupItem>,
) {
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    let source = if requires_admin {
        "Common Startup Folder"
    } else {
        "Startup Folder"
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let file_name = entry.file_name().to_string_lossy().to_string();
            if file_name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let enabled = *approved.get(&file_name.to_lowercase()).unwrap_or(&true);
            out.push(StartupItem {
                unique_id: format!("{}::{}", source, file_name.to_lowercase()),
                name: file_name,
                command: path.to_string_lossy().to_string(),
                source: source.to_string(),
                enabled,
                is_new: false,
                requires_admin,
                raw_key: path.to_string_lossy().to_string(),
            });
        }
    }
}

#[derive(Deserialize)]
struct RawTask {
    #[serde(rename = "TaskName")]
    task_name: String,
    #[serde(rename = "TaskPath")]
    task_path: String,
    #[serde(rename = "Action")]
    action: Option<String>,
    #[serde(rename = "Enabled")]
    enabled: Option<bool>,
}

fn startup_family_key(unique_id: &str) -> Option<String> {
    let id = unique_id.to_lowercase();
    let (source, name) = id.split_once("::")?;
    if source != "scheduled task" {
        return None;
    }
    let task = name.trim_start_matches('\\');
    if task.starts_with("onedrive startup task-") {
        return Some("scheduled task::onedrive startup task".to_string());
    }
    None
}

fn baseline_knows_item(baseline: &[String], unique_id: &str) -> bool {
    if baseline
        .iter()
        .any(|known| known.eq_ignore_ascii_case(unique_id))
    {
        return true;
    }
    let Some(family) = startup_family_key(unique_id) else {
        return false;
    };
    baseline.iter().any(|known| {
        known.eq_ignore_ascii_case(&family)
            || startup_family_key(known).as_deref() == Some(family.as_str())
    })
}

fn remember_startup_known(baseline: &mut Vec<String>, unique_id: &str) {
    if !baseline
        .iter()
        .any(|known| known.eq_ignore_ascii_case(unique_id))
    {
        baseline.push(unique_id.to_string());
    }
    if let Some(family) = startup_family_key(unique_id) {
        if !baseline
            .iter()
            .any(|known| known.eq_ignore_ascii_case(&family))
        {
            baseline.push(family);
        }
    }
}

fn scan_scheduled_tasks(out: &mut Vec<StartupItem>) {
    let script = r#"
$tasks = Get-ScheduledTask -ErrorAction SilentlyContinue | Where-Object {
    $_.TaskPath -notlike '\Microsoft\*' -and
    $_.TaskName -ne 'PCCareWeeklyMaintenance' -and
    $_.TaskName -ne 'PCCareAutostart' -and
    ($_.Triggers | Where-Object { $_.CimClass.CimClassName -match 'Logon|Boot' })
} | ForEach-Object {
    $act = ($_.Actions | ForEach-Object { "$($_.Execute) $($_.Arguments)".Trim() }) -join '; '
    [PSCustomObject]@{
        TaskName = $_.TaskName
        TaskPath = $_.TaskPath
        Action   = $act
        Enabled  = [bool]($_.State -ne 'Disabled')
    }
}
if ($tasks) { ConvertTo-Json -Compress -InputObject @($tasks) }
"#;

    let Ok(raw) = run_powershell(script) else {
        return;
    };
    let list: Vec<RawTask> = crate::config::parse_json_list(&raw);

    for t in list {
        let full = format!("{}{}", t.task_path, t.task_name);
        out.push(StartupItem {
            unique_id: format!("Scheduled Task::{}", full.to_lowercase()),
            name: t.task_name,
            command: t.action.unwrap_or_default(),
            source: "Scheduled Task".to_string(),
            enabled: t.enabled.unwrap_or(true),
            is_new: false,
            requires_admin: true,
            raw_key: full,
        });
    }
}

pub fn scan_startup_items() -> Vec<StartupItem> {
    let mut items = Vec::new();

    let run_approved = merged_approved(
        Some(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"),
        APPROVED_RUN,
    );
    let run32_approved = merged_approved(
        Some(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32"),
        APPROVED_RUN32,
    );

    scan_reg_run(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Run",
        &run_approved,
        "HKCU Run",
        false,
        &mut items,
    );
    scan_reg_run(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
        &run_approved,
        "HKLM Run",
        true,
        &mut items,
    );
    scan_reg_run(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
        &run32_approved,
        "HKLM Run (32-bit)",
        true,
        &mut items,
    );

    let folder_approved = merged_approved(
        Some(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder"),
        APPROVED_FOLDER,
    );
    if let Ok(appdata) = std::env::var("APPDATA") {
        scan_startup_folder(
            PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\Startup"),
            &folder_approved,
            false,
            &mut items,
        );
    }
    scan_startup_folder(
        PathBuf::from(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Startup"),
        &folder_approved,
        true,
        &mut items,
    );

    scan_scheduled_tasks(&mut items);

    let mut cfg = load_config();
    if cfg.startup_baseline.is_empty() && !items.is_empty() {
        for item in &items {
            remember_startup_known(&mut cfg.startup_baseline, &item.unique_id);
        }
        let _ = save_config(&cfg);
    } else {
        for item in &mut items {
            item.is_new = !baseline_knows_item(&cfg.startup_baseline, &item.unique_id);
        }
    }

    items.sort_by(|a, b| {
        b.is_new
            .cmp(&a.is_new)
            .then(b.enabled.cmp(&a.enabled))
            .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    items
}

pub fn mark_all_startup_known() -> Result<(), String> {
    let items = scan_startup_items();
    let mut cfg = load_config();
    cfg.startup_baseline.clear();
    for item in items {
        remember_startup_known(&mut cfg.startup_baseline, &item.unique_id);
    }
    save_config(&cfg)
}

pub fn mark_startup_item_known(unique_id: String) -> Result<(), String> {
    let mut cfg = load_config();
    remember_startup_known(&mut cfg.startup_baseline, &unique_id);
    save_config(&cfg)
}

fn startup_folder_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        roots.push(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\Startup"));
    }
    roots.push(PathBuf::from(
        r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Startup",
    ));
    roots
}

fn verified_startup_shortcut(raw_key: &str) -> Result<PathBuf, String> {
    let path = Path::new(raw_key);
    if !path.exists() {
        return Err("That startup shortcut is no longer present.".to_string());
    }
    if is_reparse_point(path) {
        return Err("Startup links and junctions cannot be removed from here.".to_string());
    }
    let resolved = canonical_existing(path)?;
    let parent = resolved
        .parent()
        .ok_or_else(|| "Invalid startup shortcut path".to_string())?;
    for root in startup_folder_roots() {
        if let Ok(allowed) = canonical_existing(&root) {
            if path_key(parent) == path_key(&allowed) {
                return Ok(resolved);
            }
        }
    }
    Err("That file is not inside a Windows startup folder.".to_string())
}

fn missing_startup_item() -> String {
    "That startup item is no longer in the current scan. Rescan and try again.".to_string()
}

fn reg_value_exists(root: winreg::HKEY, subkey: &str, name: &str) -> bool {
    let hive = RegKey::predef(root);
    hive.open_subkey(subkey)
        .ok()
        .and_then(|key| key.get_raw_value(name).ok())
        .is_some()
}

fn file_directly_in_dir(raw_key: &str, dir: &Path) -> bool {
    let path = Path::new(raw_key);
    if !path.is_file() {
        return false;
    }
    match (canonical_existing(path), canonical_existing(dir)) {
        (Ok(resolved), Ok(allowed)) => resolved
            .parent()
            .map(|parent| path_key(parent) == path_key(&allowed))
            .unwrap_or(false),
        _ => false,
    }
}

fn decode_task_text(bytes: &[u8]) -> String {
    let utf16 = bytes.starts_with(&[0xFF, 0xFE])
        || (bytes.len() >= 4 && bytes[1] == 0 && bytes[3] == 0);
    if utf16 {
        let start = if bytes.starts_with(&[0xFF, 0xFE]) { 2 } else { 0 };
        let units: Vec<u16> = bytes[start..]
            .chunks_exact(2)
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

fn run_schtasks(args: &[&str]) -> Result<(bool, Vec<u8>, String), String> {
    let output = Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to run schtasks: {}", e))?;
    let stderr = decode_task_text(&output.stderr).trim().to_string();
    Ok((output.status.success(), output.stdout, stderr))
}

fn scheduled_task_protected(raw_key: &str) -> bool {
    let key = raw_key.to_lowercase();
    key.contains(r"\microsoft\")
        || key.ends_with("pccareweeklymaintenance")
        || key.ends_with("pccareautostart")
}

fn scheduled_startup_task_present(raw_key: &str) -> bool {
    if scheduled_task_protected(raw_key) {
        return false;
    }
    let Ok((true, xml, _)) = run_schtasks(&["/Query", "/TN", raw_key, "/XML"]) else {
        return false;
    };
    let xml = decode_task_text(&xml).to_ascii_lowercase();
    xml.contains("<logontrigger") || xml.contains("<boottrigger")
}

fn schtasks_error(stdout: &[u8], stderr: String) -> String {
    if !stderr.is_empty() {
        stderr
    } else {
        decode_task_text(stdout).trim().to_string()
    }
}

fn require_known_startup_item(source: &str, raw_key: &str) -> Result<(), String> {
    let found = match source {
        "HKCU Run" => reg_value_exists(
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            raw_key,
        ),
        "HKLM Run" => reg_value_exists(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
            raw_key,
        ),
        "HKLM Run (32-bit)" => reg_value_exists(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
            raw_key,
        ),
        "Startup Folder" => std::env::var("APPDATA")
            .ok()
            .map(|appdata| {
                file_directly_in_dir(
                    raw_key,
                    &PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\Startup"),
                )
            })
            .unwrap_or(false),
        "Common Startup Folder" => file_directly_in_dir(
            raw_key,
            Path::new(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Startup"),
        ),
        "Scheduled Task" => scheduled_startup_task_present(raw_key),
        _ => false,
    };
    if found {
        Ok(())
    } else {
        Err(missing_startup_item())
    }
}

fn friendly_admin_error(e: String) -> String {
    if e.to_lowercase().contains("denied") {
        "Requires Administrator privileges.".to_string()
    } else {
        e
    }
}

fn write_approved(subkey: &str, name: &str, enabled: bool) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(subkey)
        .map_err(|e| format!("Failed to open StartupApproved key: {}", e))?;
    let mut bytes = vec![0u8; 12];
    if enabled {
        bytes[0] = 2;
    } else {
        bytes[0] = 3;
        let ft: u64 = (chrono::Utc::now().timestamp() as u64) * 10_000_000 + 116_444_736_000_000_000;
        bytes[4..12].copy_from_slice(&ft.to_le_bytes());
    }
    key.set_raw_value(
        name,
        &winreg::RegValue {
            vtype: REG_BINARY,
            bytes,
        },
    )
    .map_err(|e| format!("Failed to update startup state: {}", e))
}

fn set_scheduled_task_enabled(raw_key: &str, enabled: bool) -> Result<(), String> {
    if scheduled_task_protected(raw_key) {
        return Err("That scheduled task is protected.".to_string());
    }
    if !scheduled_startup_task_present(raw_key) {
        return Err(missing_startup_item());
    }
    let flag = if enabled { "/ENABLE" } else { "/DISABLE" };
    let (ok, stdout, stderr) = run_schtasks(&["/Change", "/TN", raw_key, flag])?;
    if ok {
        Ok(())
    } else {
        Err(friendly_admin_error(schtasks_error(&stdout, stderr)))
    }
}

pub fn set_startup_enabled(source: String, raw_key: String, enabled: bool) -> Result<(), String> {
    if source != "Scheduled Task" {
        require_known_startup_item(&source, &raw_key)?;
    }
    match source.as_str() {
        "HKCU Run" | "HKLM Run" => write_approved(APPROVED_RUN, &raw_key, enabled)?,
        "HKLM Run (32-bit)" => write_approved(APPROVED_RUN32, &raw_key, enabled)?,
        "Startup Folder" | "Common Startup Folder" => {
            let verified = verified_startup_shortcut(&raw_key)?;
            let file = verified
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .ok_or_else(|| "Invalid startup shortcut path".to_string())?;
            write_approved(APPROVED_FOLDER, &file, enabled)?;
        }
        "Scheduled Task" => set_scheduled_task_enabled(&raw_key, enabled)?,
        _ => return Err(format!("Unsupported startup source: {}", source)),
    }

    append_log(&format!(
        "{} startup item [{}]: {}",
        if enabled { "Enabled" } else { "Disabled" },
        source,
        raw_key
    ));
    Ok(())
}

pub fn remove_startup_item(source: String, raw_key: String) -> Result<(), String> {
    require_known_startup_item(&source, &raw_key)?;
    match source.as_str() {
        "HKCU Run" => {
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let key = hkcu
                .open_subkey_with_flags(
                    r"Software\Microsoft\Windows\CurrentVersion\Run",
                    KEY_SET_VALUE,
                )
                .map_err(|e| format!("Failed to open HKCU Run: {}", e))?;
            key.delete_value(&raw_key)
                .map_err(|e| format!("Failed to remove {}: {}", raw_key, e))?;
        }
        "HKLM Run" => {
            let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
            let key = hklm
                .open_subkey_with_flags(
                    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
                    KEY_SET_VALUE,
                )
                .map_err(|_| "Requires Administrator privileges.".to_string())?;
            key.delete_value(&raw_key)
                .map_err(|e| format!("Failed to remove {}: {}", raw_key, e))?;
        }
        "HKLM Run (32-bit)" => {
            let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
            let key = hklm
                .open_subkey_with_flags(
                    r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
                    KEY_SET_VALUE,
                )
                .map_err(|_| "Requires Administrator privileges.".to_string())?;
            key.delete_value(&raw_key)
                .map_err(|e| format!("Failed to remove {}: {}", raw_key, e))?;
        }
        "Startup Folder" | "Common Startup Folder" => {
            let verified = verified_startup_shortcut(&raw_key)?;
            fs::remove_file(&verified)
                .map_err(|e| format!("Failed to delete shortcut (may require Admin): {}", e))?;
        }
        "Scheduled Task" => {
            if scheduled_task_protected(&raw_key) {
                return Err("That scheduled task is protected.".to_string());
            }
            let (ok, stdout, stderr) = run_schtasks(&["/Delete", "/TN", &raw_key, "/F"])?;
            if !ok {
                return Err(friendly_admin_error(schtasks_error(&stdout, stderr)));
            }
        }
        _ => return Err(format!("Unsupported startup source: {}", source)),
    }

    append_log(&format!("Removed startup item [{}]: {}", source, raw_key));
    Ok(())
}
