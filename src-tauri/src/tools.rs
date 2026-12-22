//! Settings, restore points, backup/restore, integration health, task monitors, network drives.
use crate::config::*;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use sysinfo::System;
use winreg::enums::*;
use winreg::RegKey;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

// ---------------- Settings ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub notifications_enabled: bool,
    pub background_check_hours: u32,
    pub close_to_tray: bool,
    pub restore_point_before_updates: bool,
    pub autostart: bool,
}

pub fn get_autostart() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>("PC Care"))
        .is_ok()
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)
        .map_err(|e| e.to_string())?;
    if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let cmd = format!("\"{}\" --tray", exe.display());
        key.set_value("PC Care", &cmd).map_err(|e| e.to_string())?;
    } else {
        let _ = key.delete_value("PC Care");
    }
    Ok(())
}

pub fn get_settings() -> Settings {
    let c = load_config();
    Settings {
        notifications_enabled: c.notifications_enabled,
        background_check_hours: c.background_check_hours,
        close_to_tray: c.close_to_tray,
        restore_point_before_updates: c.restore_point_before_updates,
        autostart: get_autostart(),
    }
}

pub fn save_settings(s: Settings) -> Result<Settings, String> {
    let mut c = load_config();
    c.notifications_enabled = s.notifications_enabled;
    c.background_check_hours = s.background_check_hours.clamp(1, 168);
    c.close_to_tray = s.close_to_tray;
    c.restore_point_before_updates = s.restore_point_before_updates;
    save_config(&c)?;
    set_autostart(s.autostart)?;
    Ok(get_settings())
}

// ---------------- Restore point ----------------

pub fn create_restore_point(reason: &str) -> Result<String, String> {
    let script = r#"
$w = $null
Checkpoint-Computer -Description '__DESC__' -RestorePointType MODIFY_SETTINGS -WarningVariable w -ErrorAction Stop
if ($w) { Write-Output ('SKIPPED: ' + ($w -join ' ')) } else { Write-Output 'OK' }
"#
    .replace("__DESC__", &ps_quote(reason));

    match run_powershell(&script) {
        Ok(out) if out.starts_with("SKIPPED") => {
            append_log(&format!("Restore point skipped: {}", out));
            Ok("Windows skipped it (only one restore point is allowed per 24 hours by default).".to_string())
        }
        Ok(_) => {
            append_log(&format!("Restore point created: {}", reason));
            Ok("Restore point created.".to_string())
        }
        Err(e) => {
            let lower = e.to_lowercase();
            if lower.contains("access") || lower.contains("denied") || lower.contains("administrator") {
                Err("Needs Administrator rights. Use 'Relaunch as Admin' in the sidebar.".to_string())
            } else if lower.contains("disabled") || lower.contains("not enabled") {
                Err("System Protection is turned off for this drive. Enable it in System Properties > System Protection.".to_string())
            } else {
                Err(e)
            }
        }
    }
}

// ---------------- Backup / restore settings ----------------

pub fn export_config() -> Result<String, String> {
    let docs = run_powershell("[Environment]::GetFolderPath('MyDocuments')")?;
    let dir = PathBuf::from(docs.trim());
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(format!(
        "PC-Care-backup-{}.json",
        Local::now().format("%Y%m%d-%H%M%S")
    ));
    let json = serde_json::to_string_pretty(&load_config()).map_err(|e| e.to_string())?;
    fs::write(&dest, json).map_err(|e| e.to_string())?;
    append_log(&format!("Settings exported to {}", dest.display()));
    Ok(dest.to_string_lossy().to_string())
}

pub fn import_config() -> Result<Option<String>, String> {
    let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$f = New-Object System.Windows.Forms.Form
$f.TopMost = $true
$d = New-Object System.Windows.Forms.OpenFileDialog
$d.Filter = 'PC Care backup (*.json)|*.json'
$d.Title = 'Import PC Care settings'
if ($d.ShowDialog($f) -eq 'OK') { Write-Output $d.FileName }
"#;
    let chosen = run_powershell_sta(script)?;
    if chosen.trim().is_empty() {
        return Ok(None);
    }
    let raw = fs::read_to_string(chosen.trim()).map_err(|e| e.to_string())?;
    let cfg: AppConfig =
        serde_json::from_str(&raw).map_err(|e| format!("Not a valid PC Care backup: {}", e))?;
    save_config(&cfg)?;
    append_log(&format!("Settings imported from {}", chosen.trim()));
    Ok(Some(chosen.trim().to_string()))
}

// ---------------- Integration health ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrationCheck {
    pub name: String,
    pub level: String, // ok | warn | info
    pub message: String,
}

fn process_running(sys: &System, name: &str) -> bool {
    let needle = name.to_lowercase();
    sys.processes().values().any(|p| {
        p.name()
            .to_string_lossy()
            .to_lowercase()
            .trim_end_matches(".exe")
            == needle
    })
}

fn read_ini_value(path: &PathBuf, key: &str) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    let prefix = format!("{}=", key);
    raw.lines()
        .find(|l| l.starts_with(&prefix))
        .map(|l| l[prefix.len()..].trim().to_string())
}

pub fn check_integrations() -> Vec<IntegrationCheck> {
    let mut out = Vec::new();
    let sys = System::new_all();

    let everything_running = process_running(&sys, "everything");
    let windhawk_running = process_running(&sys, "windhawk");

    let ini = std::env::var("APPDATA")
        .map(|a| PathBuf::from(a).join(r"Everything\Everything.ini"))
        .unwrap_or_default();
    let index_folder_size = read_ini_value(&ini, "index_folder_size").unwrap_or_else(|| "?".into());
    let index_size = read_ini_value(&ini, "index_size").unwrap_or_else(|| "?".into());

    let mod_key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Windhawk\Engine\Mods\explorer-details-better-file-sizes");
    let mod_installed = mod_key.is_ok();
    let mod_disabled = mod_key
        .as_ref()
        .ok()
        .and_then(|k| k.get_value::<u32, _>("Disabled").ok())
        .unwrap_or(0)
        == 1;
    let calc = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Windhawk\Engine\Mods\explorer-details-better-file-sizes\Settings")
        .and_then(|k| k.get_value::<String, _>("calculateFolderSizes"))
        .unwrap_or_else(|_| "disabled".to_string());

    out.push(IntegrationCheck {
        name: "Everything".into(),
        level: if everything_running { "ok" } else { "warn" }.into(),
        message: if everything_running {
            format!("Running. Index file size: {}, index folder size: {}.", index_size, index_folder_size)
        } else {
            "Not running. Folder sizes via Everything and instant search will not work.".into()
        },
    });

    out.push(IntegrationCheck {
        name: "Windhawk".into(),
        level: if windhawk_running { "ok" } else { "warn" }.into(),
        message: if windhawk_running {
            "Running.".into()
        } else {
            "Not running. Your Windhawk mods are not being applied.".into()
        },
    });

    if mod_installed && !mod_disabled {
        let (level, message) = match (calc.as_str(), index_folder_size.as_str()) {
            ("always", _) => (
                "warn",
                "'Better file sizes' calculates folder sizes manually on every selection, which can freeze Explorer. Switch it to 'Enabled via Everything integration'.".to_string(),
            ),
            ("everything", "0") => (
                "warn",
                "Mod uses Everything for folder sizes, but Everything's 'Index folder size' is off, so sizes will not appear.".to_string(),
            ),
            ("everything", _) if !everything_running => (
                "warn",
                "Mod uses Everything for folder sizes, but Everything is not running.".to_string(),
            ),
            ("everything", _) => ("ok", "Folder sizes via Everything are configured correctly.".to_string()),
            ("withShiftKey", _) => ("ok", "Folder sizes are calculated only while holding Shift.".to_string()),
            _ => ("info", "Folder sizes are disabled in the mod (Explorer stays fast).".to_string()),
        };
        out.push(IntegrationCheck {
            name: "Windhawk: Better file sizes".into(),
            level: level.into(),
            message,
        });
    }

    out
}

// ---------------- Monitored scheduled tasks ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskMonitor {
    pub name: String,
    pub exists: bool,
    pub state: Option<String>,
    pub last_run: Option<String>,
    pub last_result: Option<i64>,
}

pub fn get_task_monitors() -> Vec<TaskMonitor> {
    let cfg = load_config();
    if cfg.monitored_tasks.is_empty() {
        return Vec::new();
    }
    let names = cfg
        .monitored_tasks
        .iter()
        .map(|n| format!("'{}'", ps_quote(n)))
        .collect::<Vec<_>>()
        .join(",");

    let script = r#"
$names = @(__NAMES__)
$out = foreach ($n in $names) {
  $t = Get-ScheduledTask -TaskName $n -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($t) {
    $i = Get-ScheduledTaskInfo -TaskName $t.TaskName -TaskPath $t.TaskPath -ErrorAction SilentlyContinue
    $lr = $null
    if ($i -and $i.LastRunTime.Year -gt 2000) { $lr = $i.LastRunTime.ToString('yyyy-MM-dd HH:mm') }
    $res = $null
    if ($i) { $res = [int64]$i.LastTaskResult }
    [PSCustomObject]@{ name = $n; exists = $true; state = [string]$t.State; last_run = $lr; last_result = $res }
  } else {
    [PSCustomObject]@{ name = $n; exists = $false; state = $null; last_run = $null; last_result = $null }
  }
}
ConvertTo-Json -Compress -InputObject @($out)
"#
    .replace("__NAMES__", &names);

    run_powershell(&script)
        .map(|raw| parse_json_list::<TaskMonitor>(&raw))
        .unwrap_or_default()
}

pub fn start_task(name: &str) -> Result<(), String> {
    let script = format!(
        "Start-ScheduledTask -TaskName '{}' -ErrorAction Stop",
        ps_quote(name)
    );
    run_powershell(&script).map(|_| ()).map_err(|e| {
        if e.to_lowercase().contains("denied") {
            "Access denied. Use 'Relaunch as Admin' in the sidebar.".to_string()
        } else {
            e
        }
    })?;
    append_log(&format!("Started scheduled task: {}", name));
    Ok(())
}

pub fn update_monitored_tasks(names: Vec<String>) -> Result<Vec<String>, String> {
    let mut cfg = load_config();
    cfg.monitored_tasks = names
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    save_config(&cfg)?;
    Ok(cfg.monitored_tasks)
}

// ---------------- Network drive reconnect ----------------

pub fn reconnect_drive(letter: String, remote: String) -> Result<String, String> {
    let l = letter.trim().to_string();
    let valid_letter = l.len() == 2
        && l.ends_with(':')
        && l.chars().next().map(|c| c.is_ascii_alphabetic()).unwrap_or(false);
    if !valid_letter {
        return Err("Invalid drive letter".to_string());
    }
    if !remote.starts_with("\\\\") {
        return Err("Not a network path".to_string());
    }
    let (ok, out, err) = run_hidden_command("net", &["use", &l, &remote, "/persistent:yes"])?;
    if ok {
        append_log(&format!("Reconnected {} to {}", l, remote));
        Ok(format!("{} reconnected", l))
    } else {
        let msg = if !err.trim().is_empty() { err } else { out };
        Err(msg
            .lines()
            .map(|x| x.trim())
            .find(|x| !x.is_empty())
            .unwrap_or("net use failed (is the share online?)")
            .to_string())
    }
}
