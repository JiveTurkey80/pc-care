use crate::config::{append_log, load_config, ps_quote, run_powershell, save_config};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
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

fn scan_scheduled_tasks(out: &mut Vec<StartupItem>) {
    let script = r#"
$tasks = Get-ScheduledTask -ErrorAction SilentlyContinue | Where-Object {
    $_.TaskPath -notlike '\Microsoft\*' -and
    $_.TaskName -ne 'PCCareWeeklyMaintenance' -and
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
        cfg.startup_baseline = items.iter().map(|i| i.unique_id.clone()).collect();
        let _ = save_config(&cfg);
    } else {
        for item in &mut items {
            item.is_new = !cfg
                .startup_baseline
                .iter()
                .any(|known| known.eq_ignore_ascii_case(&item.unique_id));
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
    cfg.startup_baseline = items.into_iter().map(|i| i.unique_id).collect();
    save_config(&cfg)
}

pub fn mark_startup_item_known(unique_id: String) -> Result<(), String> {
    let mut cfg = load_config();
    if !cfg
        .startup_baseline
        .iter()
        .any(|k| k.eq_ignore_ascii_case(&unique_id))
    {
        cfg.startup_baseline.push(unique_id);
        save_config(&cfg)?;
    }
    Ok(())
}

fn split_task(raw_key: &str) -> (String, String) {
    match raw_key.rfind('\\') {
        Some(idx) => (raw_key[..=idx].to_string(), raw_key[idx + 1..].to_string()),
        None => ("\\".to_string(), raw_key.to_string()),
    }
}

fn friendly_admin_error(e: String) -> String {
    if e.to_lowercase().contains("denied") {
        "Requires Administrator privileges. Click 'Relaunch as Admin' in the sidebar.".to_string()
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

pub fn set_startup_enabled(source: String, raw_key: String, enabled: bool) -> Result<(), String> {
    match source.as_str() {
        "HKCU Run" | "HKLM Run" => write_approved(APPROVED_RUN, &raw_key, enabled)?,
        "HKLM Run (32-bit)" => write_approved(APPROVED_RUN32, &raw_key, enabled)?,
        "Startup Folder" | "Common Startup Folder" => {
            let file = Path::new(&raw_key)
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .ok_or_else(|| "Invalid startup shortcut path".to_string())?;
            write_approved(APPROVED_FOLDER, &file, enabled)?;
        }
        "Scheduled Task" => {
            let (path, name) = split_task(&raw_key);
            let verb = if enabled { "Enable" } else { "Disable" };
            let script = format!(
                "{}-ScheduledTask -TaskPath '{}' -TaskName '{}' -ErrorAction Stop | Out-Null",
                verb,
                ps_quote(&path),
                ps_quote(&name)
            );
            run_powershell(&script).map_err(friendly_admin_error)?;
        }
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
                .map_err(|_| "Requires Administrator privileges. Click 'Relaunch as Admin' in the sidebar.".to_string())?;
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
                .map_err(|_| "Requires Administrator privileges. Click 'Relaunch as Admin' in the sidebar.".to_string())?;
            key.delete_value(&raw_key)
                .map_err(|e| format!("Failed to remove {}: {}", raw_key, e))?;
        }
        "Startup Folder" | "Common Startup Folder" => {
            fs::remove_file(&raw_key)
                .map_err(|e| format!("Failed to delete shortcut (may require Admin): {}", e))?;
        }
        "Scheduled Task" => {
            let (task_path, task_name) = split_task(&raw_key);
            let script = format!(
                "Unregister-ScheduledTask -TaskPath '{}' -TaskName '{}' -Confirm:$false -ErrorAction Stop",
                ps_quote(&task_path),
                ps_quote(&task_name)
            );
            run_powershell(&script).map_err(friendly_admin_error)?;
        }
        _ => return Err(format!("Unsupported startup source: {}", source)),
    }

    append_log(&format!("Removed startup item [{}]: {}", source, raw_key));
    Ok(())
}
