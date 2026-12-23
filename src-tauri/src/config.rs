use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const ALLOWED_CLEANUP_IDS: &[&str] = &[
    "user_temp",
    "recycle_bin",
    "shader_cache",
    "windows_temp",
    "windows_update",
    "dev_caches",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub excluded_winget_ids: Vec<String>,
    pub watched_processes: Vec<String>,
    pub startup_baseline: Vec<String>,
    pub weekly_cleanup_categories: Vec<String>,
    pub weekly_day: String,
    pub weekly_run_updates: bool,
    pub weekly_ac_only: bool,
    pub weekly_skip_fullscreen: bool,
    pub total_bytes_freed: u64,
    pub last_cleanup_at: Option<String>,
    pub auto_restart_apps: Vec<String>,
    pub known_app_paths: HashMap<String, String>,
    pub monitored_tasks: Vec<String>,
    pub notifications_enabled: bool,
    pub background_check_hours: u32,
    pub watchdog_interval_seconds: u32,
    pub close_to_tray: bool,
    pub restore_point_before_updates: bool,
    pub ignored_leftovers: Vec<String>,
    pub theme_mode: String,
    pub color_mode: String,
    pub custom_accent: String,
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
                "shader_cache".to_string(),
            ],
            weekly_day: "Sunday".to_string(),
            weekly_run_updates: false,
            weekly_ac_only: false,
            weekly_skip_fullscreen: false,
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
            watchdog_interval_seconds: 60,
            close_to_tray: true,
            restore_point_before_updates: false,
            ignored_leftovers: Vec::new(),
            theme_mode: "system".to_string(),
            color_mode: "system".to_string(),
            custom_accent: "#0078d4".to_string(),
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

pub fn sanitize_config(cfg: &mut AppConfig) {
    cfg.background_check_hours = cfg.background_check_hours.clamp(1, 168);
    if cfg.watchdog_interval_seconds == 0 {
        cfg.watchdog_interval_seconds = 60;
    }
    cfg.watchdog_interval_seconds = cfg.watchdog_interval_seconds.clamp(15, 3600);
    cfg.weekly_day = canonical_week_day(&cfg.weekly_day);
    cfg.weekly_cleanup_categories
        .retain(|id| ALLOWED_CLEANUP_IDS.contains(&id.as_str()));
    cfg.watched_processes = cfg
        .watched_processes
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    cfg.auto_restart_apps.retain(|name| {
        cfg.watched_processes
            .iter()
            .any(|watched| norm_process_name(watched) == norm_process_name(name))
    });
    cfg.known_app_paths
        .retain(|name, path| learned_exe_matches(name, path));
    cfg.monitored_tasks = cfg
        .monitored_tasks
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| is_safe_task_name(s))
        .collect();
}

pub fn load_config() -> AppConfig {
    let path = config_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&raw) {
            sanitize_config(&mut cfg);
            return cfg;
        }
        let backup = path.with_extension("json.bak");
        let _ = fs::rename(&path, &backup);
        append_log("Config was unreadable. A backup was saved and defaults were restored.");
    }
    let cfg = AppConfig::default();
    let _ = save_config(&cfg);
    cfg
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let mut clean = cfg.clone();
    sanitize_config(&mut clean);
    let path = config_path();
    let tmp = path.with_extension("json.tmp");
    let prev = path.with_extension("json.prev");
    let json = serde_json::to_string_pretty(&clean).map_err(|e| e.to_string())?;
    fs::write(&tmp, json).map_err(|e| e.to_string())?;
    if path.exists() {
        let _ = fs::remove_file(&prev);
        fs::rename(&path, &prev).map_err(|e| e.to_string())?;
    }
    match fs::rename(&tmp, &path) {
        Ok(()) => Ok(()),
        Err(_) => {
            fs::copy(&tmp, &path).map_err(|e| e.to_string())?;
            let _ = fs::remove_file(&tmp);
            Ok(())
        }
    }
}

pub fn append_log(message: &str) {
    let path = log_path();
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > 1_000_000 {
            if let Ok(raw) = fs::read_to_string(&path) {
                let kept: Vec<&str> = raw.lines().rev().take(400).collect();
                let trimmed = kept.into_iter().rev().collect::<Vec<_>>().join("\n");
                let _ = fs::write(&path, format!("{}\n", trimmed));
            }
        }
    }
    let ts = Local::now().format("%Y-%m-%d %H:%M:%S");
    let line = format!("[{}] {}\n", ts, message);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn clear_logs() -> Result<(), String> {
    fs::write(log_path(), "").map_err(|e| e.to_string())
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

pub fn norm_process_name(s: &str) -> String {
    s.trim().to_lowercase().trim_end_matches(".exe").to_string()
}

pub fn parse_week_day(raw: &str) -> Option<String> {
    const DAYS: [(&str, u16); 7] = [
        ("Sunday", 1),
        ("Monday", 2),
        ("Tuesday", 4),
        ("Wednesday", 8),
        ("Thursday", 16),
        ("Friday", 32),
        ("Saturday", 64),
    ];
    let value = raw.trim();
    if value.is_empty() {
        return None;
    }
    if let Ok(flag) = value.parse::<u16>() {
        return DAYS
            .iter()
            .find(|(_, bit)| *bit == flag)
            .map(|(name, _)| (*name).to_string());
    }
    for (name, _) in DAYS {
        if value.eq_ignore_ascii_case(name) {
            return Some(name.to_string());
        }
    }
    let lower = value.to_ascii_lowercase();
    DAYS.iter()
        .find(|(name, _)| lower.contains(&name.to_ascii_lowercase()))
        .map(|(name, _)| (*name).to_string())
}

pub fn canonical_week_day(raw: &str) -> String {
    parse_week_day(raw).unwrap_or_else(|| "Sunday".to_string())
}

pub fn is_winget_id(id: &str) -> bool {
    let id = id.trim();
    !id.is_empty()
        && id.len() <= 256
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
}

pub fn is_safe_task_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && name.len() <= 256
        && !name.contains(['\'', '"', '`', '$', ';', '|', '&', '\n', '\r'])
}

pub fn learned_exe_matches(name: &str, path: &str) -> bool {
    let p = Path::new(path);
    if !p.is_file() {
        return false;
    }
    match p.extension() {
        Some(ext) if ext.eq_ignore_ascii_case("exe") => {}
        _ => return false,
    }
    p.file_stem()
        .map(|stem| norm_process_name(&stem.to_string_lossy()) == norm_process_name(name))
        .unwrap_or(false)
}

pub fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{}", rest))
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

pub fn canonical_existing(path: &Path) -> Result<PathBuf, String> {
    fs::canonicalize(path)
        .map(|p| strip_verbatim_prefix(&p))
        .map_err(|e| format!("Could not resolve path: {}", e))
}

pub fn path_key(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

pub fn is_reparse_point(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
        .unwrap_or(false)
}

pub fn is_under_or_equal(path: &Path, root: &Path) -> bool {
    let path = path_key(path);
    let root = path_key(root);
    path == root || path.starts_with(&format!("{}\\", root))
}

fn env_path(name: &str) -> Option<PathBuf> {
    let value = std::env::var(name).ok()?;
    if value.trim().is_empty() {
        return None;
    }
    Some(PathBuf::from(value))
}

pub fn protected_recycle_roots() -> Vec<PathBuf> {
    let mut roots = vec![
        PathBuf::from(r"C:\Windows"),
        PathBuf::from(r"C:\Program Files"),
        PathBuf::from(r"C:\Program Files (x86)"),
        PathBuf::from(r"C:\ProgramData"),
        PathBuf::from(r"C:\ProgramData\Microsoft"),
        PathBuf::from(r"C:\Users"),
        PathBuf::from(r"C:\Boot"),
        PathBuf::from(r"C:\Recovery"),
        PathBuf::from(r"C:\System Volume Information"),
        PathBuf::from(r"C:\$Recycle.Bin"),
    ];
    if let Some(windir) = env_path("SystemRoot").or_else(|| env_path("WINDIR")) {
        roots.push(windir);
    }
    if let Some(pf) = env_path("ProgramFiles") {
        roots.push(pf);
    }
    if let Some(pf86) = env_path("ProgramFiles(x86)") {
        roots.push(pf86);
    }
    if let Some(profile) = env_path("USERPROFILE") {
        roots.push(profile);
    }
    roots.push(app_data_dir());
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            roots.push(parent.to_path_buf());
        }
    }
    roots
}

fn blocks_recycle_children(root: &Path) -> bool {
    let root_key = path_key(root);
    root_key.ends_with(r"\windows")
        || root_key.ends_with(r"\program files")
        || root_key.ends_with(r"\program files (x86)")
        || root_key.ends_with(r"\programdata\microsoft")
        || root_key.ends_with(r"\boot")
        || root_key.ends_with(r"\recovery")
        || root_key.ends_with(r"\pc-care")
        || root_key == path_key(&app_data_dir())
        || std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|p| path_key(p)))
            .map(|install| root_key == install)
            .unwrap_or(false)
}

pub fn is_protected_recycle_path(path: &Path) -> bool {
    if path.parent().is_none() {
        return true;
    }
    let key = path_key(path);
    if key.ends_with(r":\$recycle.bin") || key.contains(r"\system volume information") {
        return true;
    }
    protected_recycle_roots().iter().any(|root| {
        let root_key = path_key(root);
        if key == root_key {
            return true;
        }
        blocks_recycle_children(root) && key.starts_with(&format!("{}\\", root_key))
    })
}

pub fn is_forbidden_clean_root(path: &Path) -> bool {
    if path.parent().is_none() {
        return true;
    }
    let mut blocked = protected_recycle_roots();
    if let Some(profile) = env_path("USERPROFILE") {
        blocked.push(profile.join("Documents"));
        blocked.push(profile.join("Desktop"));
        blocked.push(profile.join("Downloads"));
        blocked.push(profile.join("Pictures"));
        blocked.push(profile.join("Videos"));
        blocked.push(profile.join("Music"));
        blocked.push(profile.clone());
        blocked.push(profile.join("AppData"));
        blocked.push(profile.join(r"AppData\Roaming"));
        blocked.push(profile.join(r"AppData\Local"));
    }
    blocked.iter().any(|root| path_key(path) == path_key(root))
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
