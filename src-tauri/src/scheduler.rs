use crate::cleaner;
use crate::config::{append_log, load_config, read_recent_logs, run_powershell, save_config};
use crate::updates;
use serde::{Deserialize, Serialize};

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

    let (enabled, day_of_week, time, next_run, last_run) = match parsed {
        Some(p) => (
            p.enabled,
            p.day.unwrap_or_else(|| "Sunday".to_string()),
            p.time.unwrap_or_else(|| "10:00".to_string()),
            p.next_run,
            p.last_run,
        ),
        None => (false, "Sunday".to_string(), "10:00".to_string(), None, None),
    };

    ScheduleStatus {
        enabled,
        day_of_week,
        time,
        next_run,
        last_run,
        cleanup_categories: cfg.weekly_cleanup_categories,
        run_updates: cfg.weekly_run_updates,
        logs: read_recent_logs(40),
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

    let valid_days = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    let day = valid_days
        .iter()
        .find(|d| d.eq_ignore_ascii_case(&day_of_week))
        .copied()
        .unwrap_or("Sunday");

    let exe = std::env::current_exe()
        .map_err(|e| format!("Failed to locate executable: {}", e))?
        .to_string_lossy()
        .to_string();
    let escaped_exe = exe.replace('\'', "''");
    let escaped_time = time.replace('\'', "''");

    let script = format!(
        r#"
$action = New-ScheduledTaskAction -Execute '{}' -Argument '--auto-maintain'
$trigger = New-ScheduledTaskTrigger -Weekly -DaysOfWeek {} -At '{}'
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable
Register-ScheduledTask -TaskName '{}' -Action $action -Trigger $trigger -Settings $settings -Description 'PC Care weekly safe cleanup and app updates' -Force | Out-Null
"#,
        escaped_exe, day, escaped_time, TASK_NAME
    );

    run_powershell(&script)?;
    append_log(&format!(
        "Weekly scheduled maintenance set for {} at {}.",
        day, time
    ));

    Ok(get_schedule_status())
}

pub fn run_headless_maintenance() {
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
                    let summary = updates::upgrade_packages(None, ids, false);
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
