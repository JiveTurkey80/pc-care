#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_update;
mod cleaner;
mod config;
mod disk;
mod duplicates;
mod extras;
mod github;
mod health;
mod icons;
mod scheduler;
mod security;
mod startup;
mod theme;
mod tools;
mod updates;
mod watchdog;

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tauri_plugin_notification::NotificationExt;

static LAST_UPDATES: AtomicU32 = AtomicU32::new(0);
static LAST_NEW_STARTUP: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, serde::Serialize)]
struct BackgroundStatus {
    updates: u32,
    new_startup: u32,
}

// ---------------- Window / tray / background helpers ----------------

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        theme::keep_dark_titlebar(app);
    }
}

fn notify(app: &AppHandle, title: &str, body: &str) {
    if !config::load_config().notifications_enabled {
        return;
    }
    let _ = app.notification().builder().title(title).body(body).show();
}

fn run_background_check(app: &AppHandle) -> BackgroundStatus {
    let updates = updates::scan_winget_updates()
        .map(|v| v.into_iter().filter(|p| !p.excluded).count() as u32)
        .unwrap_or(0);
    let new_startup = startup::scan_startup_items()
        .iter()
        .filter(|i| i.is_new)
        .count() as u32;

    let prev_updates = LAST_UPDATES.swap(updates, Ordering::SeqCst);
    let prev_new = LAST_NEW_STARTUP.swap(new_startup, Ordering::SeqCst);

    if updates > prev_updates {
        notify(
            app,
            "App updates available",
            &format!("{} app update(s) are ready to install.", updates),
        );
    }
    if new_startup > prev_new {
        notify(
            app,
            "New startup item detected",
            &format!(
                "{} new program(s) were added to Windows startup. Open PC Care to review.",
                new_startup
            ),
        );
    }

    let tip = format!(
        "PC Care - {} update(s), {} new startup item(s)",
        updates, new_startup
    );
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(tip));
    }

    let status = BackgroundStatus {
        updates,
        new_startup,
    };
    let _ = app.emit("background-status", status.clone());
    config::append_log(&format!(
        "Background check: {} update(s), {} new startup item(s)",
        updates, new_startup
    ));
    status
}

fn spawn_background(app: AppHandle) {
    watchdog::remember_running();
    std::thread::spawn(move || {
        let started = Instant::now();
        let mut last_watchdog: Option<Instant> = None;
        let mut last_check: Option<Instant> = None;
        loop {
            let cfg = config::load_config();
            let watchdog_secs = cfg.watchdog_interval_seconds.clamp(15, 3600) as u64;
            let watchdog_due = match last_watchdog {
                None => true,
                Some(t) => t.elapsed() >= Duration::from_secs(watchdog_secs),
            };
            if watchdog_due {
                for event in watchdog::tick() {
                    notify(&app, "PC Care watchdog", &event);
                }
                last_watchdog = Some(Instant::now());
            }

            let hours = cfg.background_check_hours.max(1) as u64;
            let check_due = started.elapsed() >= Duration::from_secs(45)
                && match last_check {
                    None => true,
                    Some(t) => t.elapsed() >= Duration::from_secs(hours * 3600),
                };
            if check_due {
                run_background_check(&app);
                last_check = Some(Instant::now());
            }

            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open PC Care", true, None::<&str>)?;
    let check = MenuItem::with_id(app, "check", "Check for updates now", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit PC Care", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &check, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("PC Care")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main(app),
            "check" => {
                let handle = app.clone();
                std::thread::spawn(move || {
                    run_background_check(&handle);
                });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

// ---------------- Commands: health ----------------

#[tauri::command]
fn get_system_theme(app: AppHandle) -> theme::SystemTheme {
    let theme = theme::get_system_theme();
    theme::apply_theme_to_window(&app, &theme);
    theme
}

#[tauri::command]
async fn get_health() -> Result<health::SystemHealth, String> {
    tauri::async_runtime::spawn_blocking(health::get_system_health)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_running_apps() -> Result<Vec<health::RunningApp>, String> {
    tauri::async_runtime::spawn_blocking(health::list_running_apps)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_watched_apps(apps: Vec<String>) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut cfg = config::load_config();
        cfg.watched_processes = apps
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        config::save_config(&cfg)?;
        watchdog::remember_running();
        Ok(cfg.watched_processes)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_auto_restart(name: String, enabled: bool) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || watchdog::set_auto_restart(name, enabled))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn restart_windows() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(health::restart_windows)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn check_now(app: AppHandle) -> Result<BackgroundStatus, String> {
    tauri::async_runtime::spawn_blocking(move || run_background_check(&app))
        .await
        .map_err(|e| e.to_string())
}

// ---------------- Commands: updates ----------------

#[tauri::command]
async fn scan_updates() -> Result<Vec<updates::WingetPackage>, String> {
    tauri::async_runtime::spawn_blocking(updates::scan_winget_updates)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn toggle_exclude(id: String, excluded: bool) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || updates::toggle_winget_exclude(id, excluded))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn run_updates(
    app: AppHandle,
    ids: Vec<String>,
    force: Option<bool>,
    names: Option<std::collections::HashMap<String, String>>,
) -> Result<updates::UpdateRunSummary, String> {
    let use_force = force.unwrap_or(false);
    let names = names.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config::load_config();
        if cfg.restore_point_before_updates && ids.len() > 1 {
            match tools::create_restore_point("PC Care - before app updates") {
                Ok(m) => config::append_log(&format!("Pre-update restore point: {}", m)),
                Err(e) => config::append_log(&format!("Pre-update restore point failed: {}", e)),
            }
        }
        updates::upgrade_packages(Some(&app), ids, use_force, names, true)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_update_history() -> Result<Vec<extras::HistoryEntry>, String> {
    Ok(extras::load_history())
}

#[tauri::command]
async fn clear_update_history() -> Result<(), String> {
    extras::clear_history();
    Ok(())
}

#[tauri::command]
async fn list_pins() -> Result<Vec<extras::PinEntry>, String> {
    tauri::async_runtime::spawn_blocking(extras::list_pins)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn pin_package(id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || extras::pin_package(&id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn unpin_package(id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || extras::unpin_package(&id))
        .await
        .map_err(|e| e.to_string())?
}

// ---------------- Commands: cleaner ----------------

#[tauri::command]
async fn scan_cleanup() -> Result<Vec<cleaner::CleanupCategory>, String> {
    tauri::async_runtime::spawn_blocking(cleaner::scan_cleanup_categories)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn run_cleanup(category_ids: Vec<String>) -> Result<cleaner::CleanupResult, String> {
    tauri::async_runtime::spawn_blocking(move || cleaner::run_cleanup(category_ids))
        .await
        .map_err(|e| e.to_string())?
}

// ---------------- Commands: startup ----------------

#[tauri::command]
async fn scan_startup() -> Result<Vec<startup::StartupItem>, String> {
    tauri::async_runtime::spawn_blocking(startup::scan_startup_items)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_startup(source: String, raw_key: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || startup::remove_startup_item(source, raw_key))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_startup_enabled(source: String, raw_key: String, enabled: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || startup::set_startup_enabled(source, raw_key, enabled))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn mark_all_startup_known() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(startup::mark_all_startup_known)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn mark_startup_known(unique_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || startup::mark_startup_item_known(unique_id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn startup_icon(command: String, source: String, raw_key: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || icons::startup_icon(command, source, raw_key))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn package_icon(name: String, id: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || icons::package_icon(name, id))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn startup_target_path(command: String, source: String, raw_key: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        icons::resolve_startup_target(&command, &source, &raw_key)
            .map(|path| path.to_string_lossy().to_string())
            .ok_or_else(|| "Could not find that file.".to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn percent_encode_query(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

#[tauri::command]
fn open_google_search(query: String) -> Result<(), String> {
    let query = query.trim();
    if query.is_empty() || query.len() > 200 {
        return Err("Invalid search.".to_string());
    }
    let url = format!(
        "https://www.google.com/search?q={}",
        percent_encode_query(query)
    );
    std::process::Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn()
        .map_err(|e| format!("Could not open the browser: {}", e))?;
    Ok(())
}

#[tauri::command]
async fn github_contributors() -> Result<Vec<github::AboutContributor>, String> {
    github::list_contributors().await
}

#[tauri::command]
async fn check_app_release(app: AppHandle) -> Result<github::AppReleaseCheck, String> {
    let current = app.package_info().version.to_string();
    github::check_latest_release(&current).await
}

#[tauri::command]
async fn install_app_release(app: AppHandle) -> Result<app_update::AppInstallResult, String> {
    let current = app.package_info().version.to_string();
    app_update::install_latest_release(app, &current).await
}

#[tauri::command]
fn open_https_url(url: String) -> Result<(), String> {
    let url = url.trim();
    let allowed = [
        "https://github.com/",
        "https://crates.io/crates/",
        "https://docs.rs/",
        "https://www.voidtools.com/",
        "https://voidtools.com/",
        "https://windhawk.net/",
        "https://www.windhawk.net/",
    ];
    if url.len() > 180
        || url.chars().any(|c| c.is_whitespace() || c == '"' || c == '\'')
        || !allowed.iter().any(|prefix| url.starts_with(prefix))
    {
        return Err("That link cannot be opened from here.".to_string());
    }
    std::process::Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn()
        .map_err(|e| format!("Could not open the browser: {}", e))?;
    Ok(())
}

// ---------------- Commands: schedule ----------------

#[tauri::command]
async fn get_schedule() -> Result<scheduler::ScheduleStatus, String> {
    tauri::async_runtime::spawn_blocking(scheduler::get_schedule_status)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn save_schedule(
    enabled: bool,
    day_of_week: String,
    time: String,
    cleanup_categories: Vec<String>,
    run_updates: bool,
) -> Result<scheduler::ScheduleStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        scheduler::set_weekly_schedule(enabled, day_of_week, time, cleanup_categories, run_updates)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn save_schedule_conditions(
    ac_only: bool,
    skip_fullscreen: bool,
) -> Result<scheduler::ScheduleStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        scheduler::set_schedule_conditions(ac_only, skip_fullscreen)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn clear_maintenance_log() -> Result<scheduler::ScheduleStatus, String> {
    tauri::async_runtime::spawn_blocking(scheduler::clear_maintenance_log)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn run_maintenance_now() -> Result<scheduler::ScheduleStatus, String> {
    tauri::async_runtime::spawn_blocking(|| {
        scheduler::run_maintenance_now();
        scheduler::get_schedule_status()
    })
    .await
    .map_err(|e| e.to_string())
}

// ---------------- Commands: disk tools ----------------

#[tauri::command]
async fn get_disk_health() -> Result<Vec<disk::DiskHealth>, String> {
    tauri::async_runtime::spawn_blocking(disk::get_disk_health)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn scan_large_files(root: String, min_mb: u64) -> Result<disk::DiskScanResult, String> {
    let scan_id = disk::begin_large_file_scan()?;
    tauri::async_runtime::spawn_blocking(move || disk::scan_large_files(root, min_mb, 100, scan_id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn stop_large_file_scan() {
    disk::stop_large_file_scan();
}

#[tauri::command]
async fn scan_leftovers() -> Result<Vec<disk::Leftover>, String> {
    let scan_id = disk::begin_leftover_scan()?;
    tauri::async_runtime::spawn_blocking(move || disk::scan_leftovers(scan_id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn stop_leftover_scan() {
    disk::stop_leftover_scan();
}

#[tauri::command]
async fn ignore_leftover(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || disk::ignore_leftover(path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn reveal_path(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || disk::reveal_path(path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn recycle_path(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || disk::recycle_path(path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn recycle_paths(paths: Vec<String>) -> Result<disk::RecycleSummary, String> {
    tauri::async_runtime::spawn_blocking(move || disk::recycle_paths(paths))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn scan_duplicates(root: String, min_mb: u64) -> Result<duplicates::DuplicateScan, String> {
    tauri::async_runtime::spawn_blocking(move || duplicates::scan_duplicates(root, min_mb))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn stop_duplicate_scan() {
    duplicates::stop_duplicate_scan();
}

#[tauri::command]
fn stop_updates() {
    updates::stop_updates();
}

#[tauri::command]
fn log_activity(message: String) {
    let text = message.trim();
    if !text.is_empty() {
        config::append_log(&text.chars().take(300).collect::<String>());
    }
}

#[tauri::command]
fn get_activity_logs() -> Vec<String> {
    config::read_recent_logs(150)
}

// ---------------- Commands: security ----------------

#[tauri::command]
async fn get_security_status() -> Result<security::SecurityStatus, String> {
    tauri::async_runtime::spawn_blocking(security::get_security_status)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn start_quick_scan() -> Result<String, String> {
    security::start_quick_scan()
}

#[tauri::command]
fn open_windows_security() -> Result<(), String> {
    security::open_windows_security()
}

// ---------------- Commands: tools ----------------

#[tauri::command]
async fn get_settings() -> Result<tools::Settings, String> {
    tauri::async_runtime::spawn_blocking(tools::get_settings)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn save_settings(settings: tools::Settings) -> Result<tools::Settings, String> {
    tauri::async_runtime::spawn_blocking(move || tools::save_settings(settings))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn create_restore_point() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(|| tools::create_restore_point("PC Care manual restore point"))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_restore_status() -> Result<tools::RestoreStatus, String> {
    tauri::async_runtime::spawn_blocking(tools::get_restore_status)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn start_integration(name: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || tools::start_integration(&name))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn export_config() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(tools::export_config)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn import_config() -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(tools::import_config)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_integrations() -> Result<Vec<tools::IntegrationCheck>, String> {
    tauri::async_runtime::spawn_blocking(tools::check_integrations)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_task_monitors() -> Result<Vec<tools::TaskMonitor>, String> {
    tauri::async_runtime::spawn_blocking(tools::get_task_monitors)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn start_task(name: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || tools::start_task(&name))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn list_scheduled_tasks() -> Result<Vec<tools::ScheduledTaskChoice>, String> {
    tauri::async_runtime::spawn_blocking(tools::list_scheduled_tasks)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_monitored_tasks(names: Vec<String>) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || tools::update_monitored_tasks(names))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn reconnect_drive(letter: String, remote: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || tools::reconnect_drive(letter, remote))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn relaunch_as_admin(app: AppHandle) -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .to_string_lossy()
        .replace('\'', "''");
    let script = format!("Start-Process -FilePath '{}' -Verb RunAs", exe);
    config::run_powershell(&script)?;
    app.exit(0);
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--auto-maintain") {
        scheduler::run_headless_maintenance();
        return;
    }
    let start_hidden = args.iter().any(|a| a == "--tray");
    std::thread::spawn(|| {
        tools::migrate_autostart();
        scheduler::ensure_elevated_weekly_task();
    });

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app);
        }))
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![
            get_system_theme,
            get_health,
            list_running_apps,
            update_watched_apps,
            set_auto_restart,
            restart_windows,
            check_now,
            scan_updates,
            toggle_exclude,
            run_updates,
            get_update_history,
            clear_update_history,
            list_pins,
            pin_package,
            unpin_package,
            scan_cleanup,
            run_cleanup,
            scan_startup,
            remove_startup,
            set_startup_enabled,
            mark_all_startup_known,
            mark_startup_known,
            startup_icon,
            package_icon,
            startup_target_path,
            open_google_search,
            github_contributors,
            check_app_release,
            install_app_release,
            open_https_url,
            get_schedule,
            save_schedule,
            save_schedule_conditions,
            clear_maintenance_log,
            run_maintenance_now,
            get_disk_health,
            scan_large_files,
            stop_large_file_scan,
            scan_leftovers,
            stop_leftover_scan,
            ignore_leftover,
            reveal_path,
            recycle_path,
            recycle_paths,
            scan_duplicates,
            stop_duplicate_scan,
            stop_updates,
            log_activity,
            get_activity_logs,
            get_security_status,
            start_quick_scan,
            open_windows_security,
            get_settings,
            save_settings,
            create_restore_point,
            get_restore_status,
            start_integration,
            export_config,
            import_config,
            get_integrations,
            get_task_monitors,
            list_scheduled_tasks,
            start_task,
            update_monitored_tasks,
            reconnect_drive,
            relaunch_as_admin,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            build_tray(&handle)?;
            if !start_hidden {
                show_main(&handle);
            }
            spawn_background(handle.clone());
            theme::watch_system_theme(handle);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" && config::load_config().close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
            if let WindowEvent::Focused(true) = event {
                if window.label() == "main" {
                    theme::keep_dark_titlebar(window.app_handle());
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running PC Care");
}
