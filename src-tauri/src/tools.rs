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
const AUTOSTART_TASK: &str = "PCCareAutostart";

// ---------------- Settings ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub notifications_enabled: bool,
    pub background_check_hours: u32,
    pub watchdog_interval_seconds: u32,
    pub close_to_tray: bool,
    pub restore_point_before_updates: bool,
    pub autostart: bool,
    pub theme_mode: String,
    pub color_mode: String,
    pub custom_accent: String,
}

fn run_key_autostart() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>("PC Care"))
        .is_ok()
}

fn task_autostart() -> bool {
    matches!(
        run_hidden_command("schtasks.exe", &["/Query", "/TN", AUTOSTART_TASK]),
        Ok((true, _, _))
    )
}

fn clear_run_key_autostart() {
    if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)
    {
        let _ = key.delete_value("PC Care");
    }
}

pub fn get_autostart() -> bool {
    run_key_autostart() || task_autostart()
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let tr = format!("\"{}\" --tray", exe.display());
        let (ok, stdout, stderr) = run_hidden_command(
            "schtasks.exe",
            &[
                "/Create",
                "/TN",
                AUTOSTART_TASK,
                "/TR",
                &tr,
                "/SC",
                "ONLOGON",
                "/RL",
                "HIGHEST",
                "/F",
            ],
        )?;
        if !ok {
            let msg = if !stderr.trim().is_empty() {
                stderr
            } else {
                stdout
            };
            return Err(format!("Could not enable Start with Windows: {}", msg.trim()));
        }
        clear_run_key_autostart();
    } else {
        let _ = run_hidden_command("schtasks.exe", &["/Delete", "/TN", AUTOSTART_TASK, "/F"]);
        clear_run_key_autostart();
    }
    Ok(())
}

/// Move a legacy HKCU Run autostart entry to an elevated logon task.
pub fn migrate_autostart() {
    if run_key_autostart() {
        let _ = set_autostart(true);
    }
}

pub fn get_settings() -> Settings {
    let c = load_config();
    Settings {
        notifications_enabled: c.notifications_enabled,
        background_check_hours: c.background_check_hours,
        watchdog_interval_seconds: c.watchdog_interval_seconds,
        close_to_tray: c.close_to_tray,
        restore_point_before_updates: c.restore_point_before_updates,
        autostart: get_autostart(),
        theme_mode: normalize_theme_mode(&c.theme_mode),
        color_mode: normalize_color_mode(&c.color_mode),
        custom_accent: normalize_accent(&c.custom_accent),
    }
}

fn normalize_theme_mode(value: &str) -> String {
    match value {
        "light" | "dark" => value.to_string(),
        _ => "system".to_string(),
    }
}

fn normalize_color_mode(value: &str) -> String {
    if value == "custom" {
        "custom".to_string()
    } else {
        "system".to_string()
    }
}

fn normalize_accent(value: &str) -> String {
    let hex = value.trim().trim_start_matches('#');
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        format!("#{}", hex.to_ascii_lowercase())
    } else {
        "#0078d4".to_string()
    }
}

pub fn save_settings(s: Settings) -> Result<Settings, String> {
    let mut c = load_config();
    c.notifications_enabled = s.notifications_enabled;
    c.background_check_hours = s.background_check_hours.clamp(1, 168);
    c.watchdog_interval_seconds = if s.watchdog_interval_seconds == 0 {
        60
    } else {
        s.watchdog_interval_seconds.clamp(15, 3600)
    };
    c.close_to_tray = s.close_to_tray;
    c.restore_point_before_updates = s.restore_point_before_updates;
    c.theme_mode = normalize_theme_mode(&s.theme_mode);
    c.color_mode = normalize_color_mode(&s.color_mode);
    c.custom_accent = normalize_accent(&s.custom_accent);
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
                Err("Needs Administrator rights.".to_string())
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
    let mut cfg: AppConfig =
        serde_json::from_str(&raw).map_err(|e| format!("Not a valid PC Care backup: {}", e))?;
    // Keep machine-local launch paths. Imported files must not choose executables.
    cfg.known_app_paths = load_config().known_app_paths;
    crate::config::sanitize_config(&mut cfg);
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
    pub exe_path: Option<String>,
    pub can_start: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreStatus {
    pub enabled: bool,
    pub last_point: Option<String>,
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

fn process_exe(sys: &System, name: &str) -> Option<String> {
    let needle = name.to_lowercase();
    sys.processes().values().find_map(|p| {
        let pname = p.name().to_string_lossy().to_lowercase();
        if pname.trim_end_matches(".exe") == needle {
            p.exe().map(|path| path.to_string_lossy().to_string())
        } else {
            None
        }
    })
}

fn first_existing(paths: &[PathBuf]) -> Option<String> {
    paths
        .iter()
        .find(|path| path.is_file())
        .map(|path| path.to_string_lossy().to_string())
}

fn find_everything_exe(sys: &System) -> Option<String> {
    if let Some(path) = process_exe(sys, "everything") {
        return Some(path);
    }
    let mut candidates = Vec::new();
    if let Ok(pf) = std::env::var("ProgramFiles") {
        candidates.push(PathBuf::from(pf).join(r"Everything\Everything.exe"));
    }
    if let Ok(pf) = std::env::var("ProgramFiles(x86)") {
        candidates.push(PathBuf::from(pf).join(r"Everything\Everything.exe"));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join(r"Everything\Everything.exe"));
    }
    first_existing(&candidates)
}

fn find_windhawk_exe(sys: &System) -> Option<String> {
    if let Some(path) = process_exe(sys, "windhawk") {
        return Some(path);
    }
    let mut candidates = Vec::new();
    if let Ok(pf) = std::env::var("ProgramFiles") {
        candidates.push(PathBuf::from(pf).join(r"Windhawk\windhawk.exe"));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join(r"Programs\Windhawk\windhawk.exe"));
    }
    first_existing(&candidates)
}

pub fn start_integration(name: &str) -> Result<(), String> {
    let sys = System::new_all();
    let exe = match name.trim().to_ascii_lowercase().as_str() {
        "everything" => find_everything_exe(&sys),
        "windhawk" => find_windhawk_exe(&sys),
        _ => return Err("That app cannot be started from here.".to_string()),
    }
    .ok_or_else(|| format!("{} is not installed.", name.trim()))?;
    std::process::Command::new(&exe)
        .spawn()
        .map_err(|e| format!("Could not start {}: {}", name.trim(), e))?;
    append_log(&format!("Started {}", name.trim()));
    Ok(())
}

pub fn get_restore_status() -> RestoreStatus {
    let script = r#"
$enabled = $true
try {
  $disable = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore' -Name DisableSR -ErrorAction SilentlyContinue).DisableSR
  if ($disable -eq 1) { $enabled = $false }
} catch {}
$last = $null
try {
  $pt = Get-ComputerRestorePoint -ErrorAction SilentlyContinue | Sort-Object SequenceNumber | Select-Object -Last 1
  if ($pt -and $pt.CreationTime) {
    $last = [Management.ManagementDateTimeConverter]::ToDateTime($pt.CreationTime).ToString('MMM d, h:mm tt')
  }
} catch {}
[PSCustomObject]@{ enabled = [bool]$enabled; last_point = $last } | ConvertTo-Json -Compress
"#;
    run_powershell(script)
        .ok()
        .and_then(|raw| serde_json::from_str::<RestoreStatus>(raw.trim()).ok())
        .unwrap_or(RestoreStatus {
            enabled: false,
            last_point: None,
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

    let everything_exe = find_everything_exe(&sys);
    let windhawk_exe = find_windhawk_exe(&sys);

    out.push(IntegrationCheck {
        name: "Everything".into(),
        level: if everything_running { "ok" } else { "warn" }.into(),
        message: if everything_running {
            format!("Running. Index file size: {}, index folder size: {}.", index_size, index_folder_size)
        } else {
            "Not running. Folder sizes via Everything and instant search will not work.".into()
        },
        exe_path: everything_exe.clone(),
        can_start: !everything_running,
    });

    out.push(IntegrationCheck {
        name: "Windhawk".into(),
        level: if windhawk_running { "ok" } else { "warn" }.into(),
        message: if windhawk_running {
            "Running.".into()
        } else {
            "Not running. Your Windhawk mods are not being applied.".into()
        },
        exe_path: windhawk_exe.clone(),
        can_start: !windhawk_running,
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
            exe_path: windhawk_exe,
            can_start: false,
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
    let cfg = load_config();
    if !cfg
        .monitored_tasks
        .iter()
        .any(|task| task.eq_ignore_ascii_case(name.trim()))
    {
        return Err("That task is not in the monitored list.".to_string());
    }
    if !crate::config::is_safe_task_name(name) {
        return Err("Invalid task name.".to_string());
    }
    let script = format!(
        "Start-ScheduledTask -TaskName '{}' -ErrorAction Stop",
        ps_quote(name)
    );
    run_powershell(&script).map(|_| ()).map_err(|e| {
        if e.to_lowercase().contains("denied") {
            "Access denied. Administrator rights are required.".to_string()
        } else {
            e
        }
    })?;
    append_log(&format!("Started scheduled task: {}", name));
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledTaskChoice {
    pub name: String,
    pub state: String,
    pub path: String,
    pub exe_path: Option<String>,
}

pub fn list_scheduled_tasks() -> Vec<ScheduledTaskChoice> {
    let script = r#"
$tasks = Get-ScheduledTask -ErrorAction SilentlyContinue | Where-Object {
    $_.TaskPath -notlike '\Microsoft\*' -and
    $_.TaskName -ne 'PCCareWeeklyMaintenance' -and
    $_.TaskName -ne 'PCCareAutostart'
} | ForEach-Object {
    $exe = $null
    foreach ($action in $_.Actions) {
        if ($action.Execute) { $exe = [string]$action.Execute; break }
    }
    [PSCustomObject]@{
        name = $_.TaskName
        state = [string]$_.State
        path = $_.TaskPath
        exe_path = $exe
    }
}
if ($tasks) { ConvertTo-Json -Compress -InputObject @($tasks) }
"#;
    run_powershell(script)
        .ok()
        .map(|raw| crate::config::parse_json_list::<ScheduledTaskChoice>(&raw))
        .unwrap_or_default()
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
    if !remote.starts_with("\\\\")
        || remote.contains(['"', '\'', '\n', '\r'])
        || remote.len() > 512
    {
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
