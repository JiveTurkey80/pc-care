//! Auto-restart watchdog for background apps (FanControl, RTSS, etc).
use crate::config::{
    append_log, learned_exe_matches, load_config, norm_process_name, run_hidden_command, save_config,
};
use std::collections::{HashMap, HashSet};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use sysinfo::System;

static LAST_RESTART: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
static SEEN_RUNNING: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

const DETACHED_PROCESS: u32 = 0x0000_0008;

pub fn norm(s: &str) -> String {
    norm_process_name(s)
}

fn scan_running() -> HashMap<String, String> {
    let sys = System::new_all();
    let mut running: HashMap<String, String> = HashMap::new();
    for p in sys.processes().values() {
        let name = norm(&p.name().to_string_lossy());
        let path = p
            .exe()
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_default();
        running.entry(name).or_insert(path);
    }
    running
}

fn seen_running() -> &'static Mutex<HashSet<String>> {
    SEEN_RUNNING.get_or_init(|| Mutex::new(HashSet::new()))
}

fn mark_seen(cfg: &mut crate::config::AppConfig, running: &HashMap<String, String>) -> bool {
    let mut changed = false;
    for app in cfg.watched_processes.clone() {
        let key = norm(&app);
        if let Some(path) = running.get(&key) {
            seen_running()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(key.clone());
            if learned_exe_matches(&app, path) && cfg.known_app_paths.get(&key) != Some(path) {
                cfg.known_app_paths.insert(key.clone(), path.clone());
                changed = true;
            }
        }
    }
    changed
}

/// Remember watched apps that are running right now, and learn their exe paths.
pub fn remember_running() {
    let mut cfg = load_config();
    if cfg.watched_processes.is_empty() {
        return;
    }
    let running = scan_running();
    if mark_seen(&mut cfg, &running) {
        let _ = save_config(&cfg);
    }
}

fn restart_app(name: &str, path: Option<&String>, allow_task: bool) -> Result<String, String> {
    let task = name.trim().trim_end_matches(".exe").to_string();

    // Only start a same-named task when the user already monitors that task.
    if allow_task {
        if let Ok((true, _, _)) = run_hidden_command("schtasks", &["/Query", "/TN", &task]) {
            if let Ok((true, _, _)) = run_hidden_command("schtasks", &["/Run", "/TN", &task]) {
                return Ok(format!("started via Scheduled Task '{}'", task));
            }
        }
    }

    let p = path.ok_or_else(|| "exe path not learned yet (app must run once while PC Care is open)".to_string())?;
    if !learned_exe_matches(name, p) {
        return Err(format!("refusing to launch untrusted path for {}", name));
    }
    let parent = Path::new(p).parent().map(|x| x.to_path_buf());
    let mut cmd = Command::new(p);
    if let Some(dir) = parent {
        cmd.current_dir(dir);
    }
    cmd.creation_flags(DETACHED_PROCESS)
        .spawn()
        .map_err(|e| format!("failed to launch {}: {}", p, e))?;
    Ok(format!("launched {}", p))
}

/// One watchdog pass. Returns human-readable events (restarts performed).
pub fn tick() -> Vec<String> {
    let mut cfg = load_config();
    if cfg.watched_processes.is_empty() {
        return Vec::new();
    }

    let running = scan_running();
    let last = LAST_RESTART.get_or_init(|| Mutex::new(HashMap::new()));

    let changed = mark_seen(&mut cfg, &running);
    let mut events = Vec::new();

    for app in cfg.watched_processes.clone() {
        let key = norm(&app);
        if running.contains_key(&key) {
            continue;
        }

        let wants_restart = cfg.auto_restart_apps.iter().any(|a| norm(a) == key);
        let was_seen = seen_running()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&key);
        if !wants_restart || !was_seen {
            continue;
        }

        {
            let mut guard = last.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(t) = guard.get(&key) {
                if t.elapsed() < Duration::from_secs(300) {
                    continue;
                }
            }
            guard.insert(key.clone(), Instant::now());
        }

        let allow_task = cfg
            .monitored_tasks
            .iter()
            .any(|task| norm(task) == key);
        match restart_app(&app, cfg.known_app_paths.get(&key), allow_task) {
            Ok(how) => {
                append_log(&format!("Watchdog: {} was not running; {}", app, how));
                events.push(format!("{} had stopped and was restarted", app));
            }
            Err(e) => append_log(&format!("Watchdog: could not restart {}: {}", app, e)),
        }
    }

    if changed {
        let _ = save_config(&cfg);
    }
    events
}

pub fn set_auto_restart(name: String, enabled: bool) -> Result<Vec<String>, String> {
    let mut cfg = load_config();
    let key = norm(&name);
    if !cfg.watched_processes.iter().any(|watched| norm(watched) == key) {
        return Err("That app is not in the watched list.".to_string());
    }
    cfg.auto_restart_apps.retain(|a| norm(a) != key);
    if enabled {
        cfg.auto_restart_apps.push(name);
    }
    save_config(&cfg)?;
    remember_running();
    Ok(cfg.auto_restart_apps)
}
