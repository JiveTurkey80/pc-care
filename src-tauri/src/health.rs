use crate::config::{load_config, norm_process_name, run_powershell};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use winreg::enums::*;
use winreg::RegKey;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveInfo {
    pub letter: String,
    pub label: String,
    pub drive_type: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_percent: f64,
    pub disconnected: bool,
    pub remote_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchedAppStatus {
    pub name: String,
    pub running: bool,
    pub auto_restart: bool,
    pub path_known: bool,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunningApp {
    pub name: String,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemHealth {
    pub os_name: String,
    pub cpu_name: String,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    pub ram_used_percent: f64,
    pub uptime_seconds: u64,
    pub pending_reboot: bool,
    pub reboot_reasons: Vec<String>,
    pub is_admin: bool,
    pub drives: Vec<DriveInfo>,
    pub watched_apps: Vec<WatchedAppStatus>,
    pub total_bytes_freed: u64,
    pub last_cleanup_at: Option<String>,
}

fn check_pending_reboot() -> (bool, Vec<String>) {
    let mut reasons = Vec::new();
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);

    if hklm
        .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending")
        .is_ok()
    {
        reasons.push("Component Based Servicing update pending".to_string());
    }
    if hklm
        .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired")
        .is_ok()
    {
        reasons.push("Windows Update requires restart".to_string());
    }
    if let Ok(sm) = hklm.open_subkey(r"SYSTEM\CurrentControlSet\Control\Session Manager") {
        if sm.get_raw_value("PendingFileRenameOperations").is_ok() {
            reasons.push("Pending file rename operations".to_string());
        }
    }

    (!reasons.is_empty(), reasons)
}

fn check_is_admin() -> bool {
    let script = r#"([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)"#;
    run_powershell(script)
        .map(|s| s.eq_ignore_ascii_case("True"))
        .unwrap_or(false)
}

#[derive(Deserialize)]
struct RawDisk {
    #[serde(rename = "DeviceID")]
    device_id: Option<String>,
    #[serde(rename = "VolumeName")]
    volume_name: Option<String>,
    #[serde(rename = "DriveType")]
    drive_type: Option<u32>,
    #[serde(rename = "Size")]
    size: Option<u64>,
    #[serde(rename = "FreeSpace")]
    free_space: Option<u64>,
    #[serde(rename = "ProviderName")]
    provider_name: Option<String>,
}

fn collect_drives() -> Vec<DriveInfo> {
    let script = r#"Get-CimInstance Win32_LogicalDisk | Select-Object DeviceID, VolumeName, DriveType, Size, FreeSpace, ProviderName | ConvertTo-Json -Compress"#;
    let Ok(out) = run_powershell(script) else {
        return Vec::new();
    };
    if out.is_empty() {
        return Vec::new();
    }

    let raw_list: Vec<RawDisk> = if out.starts_with('[') {
        serde_json::from_str(&out).unwrap_or_default()
    } else {
        serde_json::from_str::<RawDisk>(&out)
            .map(|d| vec![d])
            .unwrap_or_default()
    };

    raw_list
        .into_iter()
        .map(|d| {
            let dt = d.drive_type.unwrap_or(0);
            let drive_type = match dt {
                2 => "Removable",
                3 => "Local Disk",
                4 => "Network",
                5 => "Optical",
                _ => "Other",
            }
            .to_string();

            let total = d.size.unwrap_or(0);
            let free = d.free_space.unwrap_or(0);
            let disconnected = dt == 4 && total == 0;
            let used_percent = if total > 0 {
                ((total.saturating_sub(free)) as f64 / total as f64) * 100.0
            } else {
                0.0
            };

            let remote_path = d
                .provider_name
                .clone()
                .filter(|s| !s.trim().is_empty());

            let label = d
                .volume_name
                .filter(|s| !s.trim().is_empty())
                .or_else(|| d.provider_name.filter(|s| !s.trim().is_empty()))
                .unwrap_or_else(|| drive_type.clone());

            DriveInfo {
                letter: d.device_id.unwrap_or_default(),
                label,
                drive_type,
                total_bytes: total,
                free_bytes: free,
                used_percent,
                disconnected,
                remote_path,
            }
        })
        .collect()
}

pub fn get_system_health() -> SystemHealth {
    crate::watchdog::remember_running();
    let mut sys = System::new_all();
    sys.refresh_all();

    let cfg = load_config();
    let ram_total = sys.total_memory();
    let ram_used = sys.used_memory();
    let ram_used_percent = if ram_total > 0 {
        (ram_used as f64 / ram_total as f64) * 100.0
    } else {
        0.0
    };

    let cpu_name = sys
        .cpus()
        .first()
        .map(|c| c.brand().trim().to_string())
        .unwrap_or_else(|| "Unknown CPU".to_string());

    let os_name = format!(
        "{} {}",
        System::name().unwrap_or_else(|| "Windows".to_string()),
        System::os_version().unwrap_or_default()
    )
    .trim()
    .to_string();

    let running_names: Vec<String> = sys
        .processes()
        .values()
        .map(|p| {
            p.name()
                .to_string_lossy()
                .trim_end_matches(".exe")
                .to_lowercase()
        })
        .collect();

    let watched_apps = cfg
        .watched_processes
        .iter()
        .map(|name| {
            let needle = name.trim().trim_end_matches(".exe").to_lowercase();
            let running = running_names.iter().any(|p| p == &needle);
            WatchedAppStatus {
                name: name.clone(),
                running,
                auto_restart: cfg
                    .auto_restart_apps
                    .iter()
                    .any(|a| crate::watchdog::norm(a) == needle),
                path_known: cfg.known_app_paths.contains_key(&needle),
                path: cfg.known_app_paths.get(&needle).cloned(),
            }
        })
        .collect();

    let (pending_reboot, reboot_reasons) = check_pending_reboot();

    SystemHealth {
        os_name,
        cpu_name,
        ram_used_bytes: ram_used,
        ram_total_bytes: ram_total,
        ram_used_percent,
        uptime_seconds: System::uptime(),
        pending_reboot,
        reboot_reasons,
        is_admin: check_is_admin(),
        drives: collect_drives(),
        watched_apps,
        total_bytes_freed: cfg.total_bytes_freed,
        last_cleanup_at: cfg.last_cleanup_at,
    }
}

pub fn list_running_apps() -> Vec<RunningApp> {
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );

    let mut apps: HashMap<String, RunningApp> = HashMap::new();
    for process in sys.processes().values() {
        let raw_name = process.name().to_string_lossy();
        let key = norm_process_name(&raw_name);
        if key.is_empty() || key == "pc-care" || key == "idle" || key == "system" {
            continue;
        }
        let path = process
            .exe()
            .map(|exe| exe.to_string_lossy().to_string())
            .filter(|exe| !exe.is_empty());
        let trimmed = raw_name.trim();
        let display = if trimmed.len() >= 4 && trimmed[trimmed.len() - 4..].eq_ignore_ascii_case(".exe")
        {
            trimmed[..trimmed.len() - 4].to_string()
        } else {
            trimmed.to_string()
        };
        match apps.get(&key) {
            Some(existing) if existing.path.is_some() || path.is_none() => {}
            _ => {
                apps.insert(
                    key,
                    RunningApp {
                        name: if display.is_empty() {
                            raw_name.trim().to_string()
                        } else {
                            display
                        },
                        path,
                    },
                );
            }
        }
    }

    let mut list: Vec<RunningApp> = apps.into_values().collect();
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    list
}

pub fn restart_windows() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("shutdown.exe")
        .args(["/r", "/t", "0"])
        .creation_flags(crate::config::CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not restart Windows: {e}"))
}
