use crate::cleaner;
use crate::config::{append_log, clear_logs, load_config, read_recent_logs, run_powershell, save_config};
use crate::updates;
use serde::{Deserialize, Serialize};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};

const TASK_NAME: &str = "PCCareWeeklyMaintenance";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleStatus {
    pub enabled: bool,
    pub day_of_week: String,
    pub time: String,
    pub next_run: Option<String>,
    pub last_run: Option<String>,
    pub cleanup_categories: Vec<String>,
    pub run_updates: bool,
    pub ac_only: bool,
    pub skip_fullscreen: bool,
    pub logs: Vec<String>,
}

#[derive(Deserialize)]
struct RawTaskInfo {
    #[serde(rename = "Enabled")]
    enabled: bool,
    #[serde(rename = "Day")]
    day: Option<String>,
    #[serde(rename = "Time")]
    time: Option<String>,
    #[serde(rename = "NextRun")]
    next_run: Option<String>,
    #[serde(rename = "LastRun")]
    last_run: Option<String>,
}

pub fn get_schedule_status() -> ScheduleStatus {
    let cfg = load_config();
    let script = format!(
        r#"
$t = Get-ScheduledTask -TaskName '{}' -ErrorAction SilentlyContinue
if ($t) {{
    $info = Get-ScheduledTaskInfo -TaskName '{}' -ErrorAction SilentlyContinue
    $trig = $t.Triggers | Select-Object -First 1
    $day = 'Sunday'
    if ($trig.DaysOfWeek) {{
        $day = $trig.DaysOfWeek.ToString()
    }}
    $time = '10:00'
    if ($trig.StartBoundary) {{
        try {{ $time = ([DateTime]$trig.StartBoundary).ToString('HH:mm') }} catch {{}}
    }}
    $next = if ($info.NextRunTime -and $info.NextRunTime.Year -gt 2000) {{ $info.NextRunTime.ToString('yyyy-MM-dd HH:mm') }} else {{ $null }}
    $last = if ($info.LastRunTime -and $info.LastRunTime.Year -gt 2000) {{ $info.LastRunTime.ToString('yyyy-MM-dd HH:mm') }} else {{ $null }}
    [PSCustomObject]@{{
        Enabled = ($t.State -ne 'Disabled')
        Day     = $day
        Time    = $time
        NextRun = $next
        LastRun = $last
    }} | ConvertTo-Json -Compress
}}
"#,
        TASK_NAME, TASK_NAME
    );

    let parsed = run_powershell(&script)
        .ok()
        .filter(|s| !s.is_empty())
        .and_then(|s| serde_json::from_str::<RawTaskInfo>(&s).ok());

    let saved_day = crate::config::canonical_week_day(&cfg.weekly_day);
    let (enabled, day_of_week, time, next_run, last_run) = match parsed {
        Some(p) => (
            p.enabled,
            p.day
                .as_deref()
                .and_then(crate::config::parse_week_day)
                .unwrap_or(saved_day),
            p.time.unwrap_or_else(|| "10:00".to_string()),
            p.next_run,
            p.last_run,
        ),
        None => (false, saved_day, "10:00".to_string(), None, None),
    };

    ScheduleStatus {
        enabled,
        day_of_week,
        time,
        next_run,
        last_run,
        cleanup_categories: cfg.weekly_cleanup_categories,
        run_updates: cfg.weekly_run_updates,
        ac_only: cfg.weekly_ac_only,
        skip_fullscreen: cfg.weekly_skip_fullscreen,
        logs: read_recent_logs(80),
    }
}

pub fn set_weekly_schedule(
    enabled: bool,
    day_of_week: String,
    time: String,
    cleanup_categories: Vec<String>,
    run_updates: bool,
) -> Result<ScheduleStatus, String> {
    let mut cfg = load_config();
    cfg.weekly_cleanup_categories = cleanup_categories;
    cfg.weekly_run_updates = run_updates;
    cfg.weekly_day = crate::config::canonical_week_day(&day_of_week);
    crate::config::sanitize_config(&mut cfg);
    save_config(&cfg)?;

    if !enabled {
        let script = format!(
            "Unregister-ScheduledTask -TaskName '{}' -Confirm:$false -ErrorAction SilentlyContinue",
            TASK_NAME
        );
        let _ = run_powershell(&script);
        append_log("Weekly scheduled maintenance disabled.");
        return Ok(get_schedule_status());
    }

    let day = cfg.weekly_day.clone();

    let time_ok = time.len() == 5
        && time.as_bytes().get(2) == Some(&b':')
        && time[..2].chars().all(|c| c.is_ascii_digit())
        && time[3..].chars().all(|c| c.is_ascii_digit())
        && time[..2].parse::<u32>().unwrap_or(99) < 24
        && time[3..].parse::<u32>().unwrap_or(99) < 60;
    if !time_ok {
        return Err("Time must be HH:MM in 24-hour format.".to_string());
    }

    register_weekly_task(&day, &time, cfg.weekly_ac_only)?;
    append_log(&format!(
        "Weekly scheduled maintenance set for {} at {}.",
        day, time
    ));

    Ok(get_schedule_status())
}

fn register_weekly_task(day: &str, time: &str, ac_only: bool) -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Failed to locate executable: {}", e))?
        .to_string_lossy()
        .to_string();
    let escaped_exe = exe.replace('\'', "''");
    let escaped_time = time.replace('\'', "''");
    let battery = if ac_only {
        ""
    } else {
        "-AllowStartIfOnBatteries -DontStopIfGoingOnBatteries"
    };
    let script = format!(
        r#"
$action = New-ScheduledTaskAction -Execute '{}' -Argument '--auto-maintain'
$trigger = New-ScheduledTaskTrigger -Weekly -DaysOfWeek {} -At '{}'
$settings = New-ScheduledTaskSettingsSet {} -StartWhenAvailable
$principal = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel Highest
Register-ScheduledTask -TaskName '{}' -Action $action -Trigger $trigger -Settings $settings -Principal $principal -Description 'PC Care weekly safe cleanup and app updates' -Force | Out-Null
"#,
        escaped_exe, day, escaped_time, battery, TASK_NAME
    );
    run_powershell(&script)?;
    Ok(())
}

/// Existing weekly tasks were registered as Limited. The app now asks for admin,
/// so a Limited task cannot start it.
pub fn ensure_elevated_weekly_task() {
    let script = format!(
        r#"
$t = Get-ScheduledTask -TaskName '{}' -ErrorAction SilentlyContinue
if ($t -and $t.Principal.RunLevel -ne 'Highest') {{
    $p = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel Highest
    Set-ScheduledTask -TaskName '{}' -Principal $p | Out-Null
}}
"#,
        TASK_NAME, TASK_NAME
    );
    let _ = run_powershell(&script);
}

pub fn set_schedule_conditions(ac_only: bool, skip_fullscreen: bool) -> Result<ScheduleStatus, String> {
    let mut cfg = load_config();
    cfg.weekly_ac_only = ac_only;
    cfg.weekly_skip_fullscreen = skip_fullscreen;
    save_config(&cfg)?;

    let status = get_schedule_status();
    if status.enabled {
        let day = crate::config::canonical_week_day(&status.day_of_week);
        register_weekly_task(&day, &status.time, ac_only)?;
        return Ok(get_schedule_status());
    }
    Ok(status)
}

pub fn clear_maintenance_log() -> Result<ScheduleStatus, String> {
    clear_logs()?;
    Ok(get_schedule_status())
}

fn on_ac_power() -> bool {
    unsafe {
        let mut status = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut status).is_ok() {
            return status.ACLineStatus != 0;
        }
    }
    true
}

fn fullscreen_or_game_running() -> bool {
    unsafe {
        match SHQueryUserNotificationState() {
            Ok(state) => {
                state == QUNS_BUSY
                    || state == QUNS_RUNNING_D3D_FULL_SCREEN
                    || state == QUNS_PRESENTATION_MODE
            }
            Err(_) => false,
        }
    }
}

pub fn run_headless_maintenance() {
    run_maintenance(true);
}

pub fn run_maintenance_now() {
    run_maintenance(false);
}

fn run_maintenance(respect_conditions: bool) {
    let cfg = load_config();
    if respect_conditions && cfg.weekly_ac_only && !on_ac_power() {
        append_log("Scheduled maintenance skipped: this PC is not on AC power.");
        return;
    }
    if respect_conditions && cfg.weekly_skip_fullscreen && fullscreen_or_game_running() {
        append_log("Scheduled maintenance skipped: a fullscreen app or game is running.");
        return;
    }

    append_log("=== Starting scheduled maintenance ===");
    let cfg = load_config();

    if !cfg.weekly_cleanup_categories.is_empty() {
        let _ = cleaner::run_cleanup(cfg.weekly_cleanup_categories.clone());
    }

    if cfg.weekly_run_updates {
        match updates::scan_winget_updates() {
            Ok(pkgs) => {
                let ids: Vec<String> = pkgs
                    .into_iter()
                    .filter(|p| !p.excluded)
                    .map(|p| p.id)
                    .collect();
                if ids.is_empty() {
                    append_log("Winget: all non-excluded apps are already up to date.");
                } else {
                    let summary = updates::upgrade_packages(
                        None,
                        ids,
                        false,
                        std::collections::HashMap::new(),
                        false,
                    );
                    append_log(&format!(
                        "Winget maintenance finished: {} updated, {} failed.",
                        summary.succeeded.len(),
                        summary.failed.len()
                    ));
                }
            }
            Err(e) => append_log(&format!("Winget scan error: {}", e)),
        }
    }

    append_log("=== Scheduled maintenance complete ===");
}
