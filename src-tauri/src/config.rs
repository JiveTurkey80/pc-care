use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub excluded_winget_ids: Vec<String>,
    pub watched_processes: Vec<String>,
    pub startup_baseline: Vec<String>,
    pub weekly_cleanup_categories: Vec<String>,
    pub weekly_run_updates: bool,
    pub total_bytes_freed: u64,
    pub last_cleanup_at: Option<String>,
    pub auto_restart_apps: Vec<String>,
    pub known_app_paths: HashMap<String, String>,
    pub monitored_tasks: Vec<String>,
    pub notifications_enabled: bool,
    pub background_check_hours: u32,
    pub close_to_tray: bool,
    pub restore_point_before_updates: bool,
    pub ignored_leftovers: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            excluded_winget_ids: Vec::new(),
            watched_processes: vec![
                "Everything".to_string(),
                "FanControl".to_string(),
                "windhawk".to_string(),
                "RTSS".to_string(),
            ],
            startup_baseline: Vec::new(),
            weekly_cleanup_categories: vec![
                "user_temp".to_string(),
                "recycle_bin".to_string(),
                "shader_cache".to_string(),
            ],
            weekly_run_updates: true,
            total_bytes_freed: 0,
            last_cleanup_at: None,
            auto_restart_apps: Vec::new(),
            known_app_paths: HashMap::new(),
            monitored_tasks: vec![
                "AIDA64_HA_MQTT_Bridge".to_string(),
                "FanControl".to_string(),
            ],
            notifications_enabled: true,
            background_check_hours: 6,
            close_to_tray: true,
            restore_point_before_updates: false,
            ignored_leftovers: Vec::new(),
        }
    }
}

pub fn app_data_dir() -> PathBuf {
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    let dir = base.join("pc-care");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn config_path() -> PathBuf {
    app_data_dir().join("config.json")
}

pub fn log_path() -> PathBuf {
    app_data_dir().join("maintenance.log")
}

pub fn load_config() -> AppConfig {
    let path = config_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(cfg) = serde_json::from_str::<AppConfig>(&raw) {
            return cfg;
        }
    }
    let cfg = AppConfig::default();
    let _ = save_config(&cfg);
    cfg
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let path = config_path();
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

pub fn append_log(message: &str) {
    let ts = Local::now().format("%Y-%m-%d %H:%M:%S");
    let line = format!("[{}] {}\n", ts, message);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path()) {
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn read_recent_logs(max_lines: usize) -> Vec<String> {
    let Ok(raw) = fs::read_to_string(log_path()) else {
        return Vec::new();
    };
    let lines: Vec<String> = raw.lines().map(|s| s.to_string()).collect();
    if lines.len() <= max_lines {
        lines
    } else {
        lines[lines.len() - max_lines..].to_vec()
    }
}

/// Escape a string for use inside a single-quoted PowerShell literal.
pub fn ps_quote(s: &str) -> String {
    s.replace('\'', "''")
}

/// Parse PowerShell ConvertTo-Json output that may be either an array or a single object.
pub fn parse_json_list<T: serde::de::DeserializeOwned>(raw: &str) -> Vec<T> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Vec::new();
    }
    if raw.starts_with('[') {
        serde_json::from_str(raw).unwrap_or_default()
    } else {
        serde_json::from_str::<T>(raw)
            .map(|x| vec![x])
            .unwrap_or_default()
    }
}

fn run_ps_with_args(extra: &[&str], script: &str) -> Result<String, String> {
    let mut args: Vec<&str> = vec!["-NoProfile", "-ExecutionPolicy", "Bypass"];
    args.extend_from_slice(extra);
    args.push("-Command");
    args.push(script);

    let output = Command::new("powershell.exe")
        .args(&args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to run PowerShell: {}", e))?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Err(if !stderr.is_empty() { stderr } else { stdout })
    }
}

pub fn run_powershell(script: &str) -> Result<String, String> {
    run_ps_with_args(&["-NonInteractive"], script)
}

/// Single-threaded apartment PowerShell, required for Windows Forms dialogs.
pub fn run_powershell_sta(script: &str) -> Result<String, String> {
    run_ps_with_args(&["-STA"], script)
}

pub fn run_hidden_command(program: &str, args: &[&str]) -> Result<(bool, String, String), String> {
    let output = Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to launch {}: {}", program, e))?;

    Ok((
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    ))
}
