use crate::config::{append_log, is_winget_id, load_config, run_hidden_command, save_config};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::io::{Read, Seek, SeekFrom};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use sysinfo::System;
use tauri::{AppHandle, Emitter};
use winreg::enums::*;
use winreg::RegKey;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, LUID};
use windows::Win32::Security::{
    AdjustTokenPrivileges, DuplicateTokenEx, LookupPrivilegeValueW, SecurityImpersonation,
    TokenPrimary, LUID_AND_ATTRIBUTES, SE_INCREASE_QUOTA_NAME, SE_PRIVILEGE_ENABLED,
    TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_PRIVILEGES, TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY,
    TOKEN_DUPLICATE, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Threading::{
    CreateProcessWithTokenW, GetCurrentProcess, GetExitCodeProcess, OpenProcess, OpenProcessToken,
    TerminateProcess, WaitForSingleObject, CREATE_NO_WINDOW, CREATE_PROCESS_LOGON_FLAGS,
    PROCESS_INFORMATION, PROCESS_QUERY_INFORMATION, STARTUPINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};

static UNELEVATED_SEQ: AtomicU64 = AtomicU64::new(1);
static UPDATE_CANCEL: AtomicBool = AtomicBool::new(false);
static UPDATE_PID: AtomicU32 = AtomicU32::new(0);
const UNELEVATED_TIMEOUT_MS: u32 = 10 * 60 * 1000;
const WAIT_TIMEOUT_CODE: u32 = 0x0000_0102;
const CREATE_NO_WINDOW_FLAG: u32 = 0x0800_0000;

pub fn stop_updates() {
    UPDATE_CANCEL.store(true, Ordering::SeqCst);
    let pid = UPDATE_PID.load(Ordering::SeqCst);
    if pid != 0 {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW_FLAG)
            .status();
    }
}

fn updates_cancelled() -> bool {
    UPDATE_CANCEL.load(Ordering::SeqCst)
}

fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if next.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        if ch != '\u{0000}' {
            out.push(ch);
        }
    }
    out
}

fn parse_percent(line: &str) -> Option<u32> {
    let bytes = line.as_bytes();
    let mut found = None;
    for (idx, window) in bytes.windows(1).enumerate() {
        if window[0] != b'%' {
            continue;
        }
        let mut start = idx;
        while start > 0 && (bytes[start - 1].is_ascii_digit() || bytes[start - 1] == b'.') {
            start -= 1;
        }
        if start == idx {
            continue;
        }
        if let Ok(value) = line[start..idx].parse::<f32>() {
            if (0.0..=100.0).contains(&value) {
                found = Some(value.round() as u32);
            }
        }
    }
    found
}

fn parse_download_sizes(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let slash = lower.find('/')?;
    let left = line[..slash].trim();
    let right = line[slash + 1..].trim();
    let take_size = |part: &str| -> Option<String> {
        let token = part
            .split_whitespace()
            .rev()
            .take(2)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(" ");
        let lower = token.to_ascii_lowercase();
        if lower.contains("kb") || lower.contains("mb") || lower.contains("gb") || lower.contains("b")
        {
            Some(token)
        } else {
            None
        }
    };
    match (take_size(left), take_size(right)) {
        (Some(a), Some(b)) => Some(format!("{a} / {b}")),
        _ => None,
    }
}

fn winget_live_status(line: &str, name: &str) -> Option<(String, Option<u32>)> {
    let cleaned = strip_ansi(line);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let percent = parse_percent(trimmed);
    let sizes = parse_download_sizes(trimmed);
    if lower.contains("download") || sizes.is_some() || (percent.is_some() && (trimmed.contains('█') || trimmed.contains('▒') || lower.contains("mb") || lower.contains("kb"))) {
        let mut message = format!("Downloading {name}");
        if let Some(value) = percent {
            message.push_str(&format!(" {value}%"));
        }
        if let Some(value) = sizes {
            message.push_str(&format!(" ({value})"));
        } else if percent.is_none() {
            message.push_str("...");
        }
        return Some((message, percent));
    }
    if lower.contains("verif") {
        return Some((format!("Verifying {name} download..."), Some(100)));
    }
    if lower.contains("starting package install") || lower.contains("installing") {
        return Some((format!("Installing {name}..."), None));
    }
    None
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.1} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.0} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

fn format_elapsed(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    if secs >= 3600 {
        format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
    } else if secs >= 60 {
        format!("{}m {:02}s", secs / 60, secs % 60)
    } else {
        format!("{secs}s")
    }
}

fn winget_diag_dir() -> PathBuf {
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    local
        .join("Packages")
        .join("Microsoft.DesktopAppInstaller_8wekyb3d8bbwe")
        .join("LocalState")
        .join("DiagOutputDir")
}

fn find_winget_log(package_id: &str, started: SystemTime) -> Option<PathBuf> {
    let earliest = started
        .checked_sub(Duration::from_secs(3))
        .unwrap_or(started);
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in fs::read_dir(winget_diag_dir()).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("WinGet-") || !name.ends_with(".log") {
            continue;
        }
        let meta = entry.metadata().ok()?;
        let modified = meta.modified().ok()?;
        if modified < earliest {
            continue;
        }
        let path = entry.path();
        let Ok(mut file) = File::open(&path) else {
            continue;
        };
        let mut head = vec![0u8; 2048];
        let Ok(n) = file.read(&mut head) else {
            continue;
        };
        let text = String::from_utf8_lossy(&head[..n]);
        if !text.contains(package_id) {
            continue;
        }
        if best.as_ref().map(|(when, _)| modified > *when).unwrap_or(true) {
            best = Some((modified, path));
        }
    }
    best.map(|(_, path)| path)
}

fn read_log_from(path: &Path, offset: &mut u64) -> String {
    let Ok(mut file) = File::open(path) else {
        return String::new();
    };
    let Ok(len) = file.metadata().map(|meta| meta.len()) else {
        return String::new();
    };
    if len < *offset {
        *offset = 0;
    }
    if file.seek(SeekFrom::Start(*offset)).is_err() {
        return String::new();
    }
    let mut text = String::new();
    if file.read_to_string(&mut text).is_err() {
        return String::new();
    }
    *offset = len;
    text
}

fn package_temp_bytes(package_id: &str) -> Option<(PathBuf, u64)> {
    let root = std::env::temp_dir().join("WinGet");
    let mut best: Option<(SystemTime, PathBuf, u64)> = None;
    let prefix = format!("{package_id}.");
    for entry in fs::read_dir(&root).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name != package_id && !name.starts_with(&prefix) {
            continue;
        }
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let mut total = 0u64;
        let mut newest = entry.metadata().ok().and_then(|meta| meta.modified().ok());
        if let Ok(files) = fs::read_dir(&dir) {
            for file in files.flatten() {
                let Ok(meta) = file.metadata() else {
                    continue;
                };
                if meta.is_file() {
                    total = total.saturating_add(meta.len());
                    if let Ok(modified) = meta.modified() {
                        newest = Some(newest.map(|when| when.max(modified)).unwrap_or(modified));
                    }
                }
            }
        }
        let when = newest.unwrap_or(SystemTime::UNIX_EPOCH);
        if best.as_ref().map(|(prev, _, _)| when > *prev).unwrap_or(true) {
            best = Some((when, dir, total));
        }
    }
    best.map(|(_, dir, total)| (dir, total))
}

fn log_tail_after<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    let idx = line.find(marker)?;
    Some(line[idx + marker.len()..].trim())
}

struct LiveUpdate {
    message: String,
    detail: String,
    percent: Option<u32>,
    phase: String,
    steps: Vec<String>,
}

struct WingetActivity {
    package_id: String,
    name: String,
    started_at: SystemTime,
    started: Instant,
    phase: String,
    phase_started: Instant,
    log_path: Option<PathBuf>,
    log_offset: u64,
    download_path: Option<PathBuf>,
    last_bytes: u64,
    last_growth: Instant,
    last_speed: f64,
    last_emit: Instant,
    last_message: String,
    last_detail: String,
    stdout_percent: Option<u32>,
    steps: Vec<String>,
}

impl WingetActivity {
    fn new(package_id: &str, name: &str) -> Self {
        let now = Instant::now();
        Self {
            package_id: package_id.to_string(),
            name: name.to_string(),
            started_at: SystemTime::now(),
            started: now,
            phase: "looking".to_string(),
            phase_started: now,
            log_path: None,
            log_offset: 0,
            download_path: None,
            last_bytes: 0,
            last_growth: now,
            last_speed: 0.0,
            last_emit: now.checked_sub(Duration::from_secs(2)).unwrap_or(now),
            last_message: String::new(),
            last_detail: String::new(),
            stdout_percent: None,
            steps: Vec::new(),
        }
    }

    fn reset_watch(&mut self) {
        self.started_at = SystemTime::now();
        self.log_path = None;
        self.log_offset = 0;
        self.download_path = None;
        self.last_bytes = 0;
        self.last_growth = Instant::now();
        self.last_speed = 0.0;
        self.stdout_percent = None;
        self.set_phase("looking");
        self.push_step("Retrying without Administrator.");
    }

    fn set_phase(&mut self, phase: &str) {
        if self.phase != phase {
            self.phase = phase.to_string();
            self.phase_started = Instant::now();
        }
    }

    fn push_step(&mut self, step: &str) {
        if self.steps.last().map(|last| last == step).unwrap_or(false) {
            return;
        }
        self.steps.push(step.to_string());
        if self.steps.len() > 6 {
            self.steps.remove(0);
        }
    }

    fn note_stdout(&mut self, line: &str) {
        if let Some((_, percent)) = winget_live_status(line, &self.name) {
            if percent.is_some() {
                self.stdout_percent = percent;
            }
        }
        let lower = line.to_ascii_lowercase();
        if lower.contains("found ") {
            self.push_step("Found the package in Winget.");
        } else if lower.contains("download") {
            self.set_phase("downloading");
            self.push_step("Downloading the installer.");
        } else if lower.contains("verif") {
            self.set_phase("verifying");
            self.push_step("Verifying the download.");
        } else if lower.contains("install") {
            self.set_phase("installing");
            self.push_step("Installing the package.");
        }
    }

    fn read_watch_log(&mut self) {
        if self.log_path.is_none() {
            self.log_path = find_winget_log(&self.package_id, self.started_at);
        }
        let Some(path) = self.log_path.clone() else {
            return;
        };
        let chunk = read_log_from(&path, &mut self.log_offset);
        if chunk.is_empty() {
            return;
        }
        for line in chunk.lines() {
            self.apply_log_line(line);
        }
    }

    fn apply_log_line(&mut self, line: &str) {
        if line.contains("Found one app.") {
            self.push_step("Found the package in Winget.");
            self.set_phase("looking");
        }
        if line.contains("WinINet downloading from url:") && line.contains("/manifests/") {
            self.push_step("Fetching the package details.");
        }
        if let Some(path) = log_tail_after(line, "Downloading to path:") {
            self.download_path = Some(PathBuf::from(path));
            self.set_phase("downloading");
            self.push_step("Downloading the installer.");
        }
        if line.contains("DeliveryOptimization downloading from url:")
            || (line.contains("WinINet downloading from url:") && !line.contains("/manifests/"))
        {
            self.set_phase("downloading");
            self.push_step("Downloading the installer.");
        }
        if line.contains("Download completed.") && self.phase == "downloading" {
            self.push_step("Download finished.");
            self.set_phase("verifying");
        }
        if line.contains("Installer hash verified") {
            self.push_step("Download verified.");
            self.set_phase("verifying");
        }
        if line.contains("Starting:")
            || line.contains("StagePackageAsync")
            || line.contains("Installer args:")
        {
            self.set_phase("installing");
            self.push_step("Installer is running.");
        }
        if line.contains("Leaf command succeeded") {
            self.push_step("Winget finished this package.");
        }
    }

    fn current_download_bytes(&self) -> u64 {
        if let Some(path) = &self.download_path {
            if let Ok(meta) = fs::metadata(path) {
                return meta.len();
            }
        }
        package_temp_bytes(&self.package_id)
            .map(|(_, total)| total)
            .unwrap_or(0)
    }

    fn poll(&mut self) -> Option<LiveUpdate> {
        self.read_watch_log();
        if self.phase == "looking" || self.phase == "downloading" {
            let bytes = self.current_download_bytes();
            if bytes > self.last_bytes {
                let dt = self.last_growth.elapsed().as_secs_f64().max(0.2);
                self.last_speed = (bytes - self.last_bytes) as f64 / dt;
                self.last_bytes = bytes;
                self.last_growth = Instant::now();
                if self.phase != "downloading" {
                    self.set_phase("downloading");
                    self.push_step("Downloading the installer.");
                }
            } else if bytes > 0 && self.phase == "looking" {
                self.last_bytes = bytes;
                self.set_phase("downloading");
            }
        }

        let phase_elapsed = format_elapsed(self.phase_started.elapsed());
        let total_elapsed = format_elapsed(self.started.elapsed());
        let (message, detail, percent) = match self.phase.as_str() {
            "downloading" => {
                let stalled = self.last_growth.elapsed();
                let mut detail = if self.last_bytes > 0 {
                    format!("{} so far", format_bytes(self.last_bytes))
                } else {
                    "Waiting for the download to start writing".to_string()
                };
                if self.last_speed >= 1.0 && stalled < Duration::from_secs(3) {
                    detail.push_str(&format!(", {}/s", format_bytes(self.last_speed as u64)));
                }
                detail.push_str(&format!(", {phase_elapsed}"));
                if stalled >= Duration::from_secs(8) {
                    detail.push_str(&format!(
                        ". No new data for {}",
                        format_elapsed(stalled)
                    ));
                } else {
                    detail.push_str(". Winget is still downloading");
                }
                (
                    format!("Downloading {}...", self.name),
                    detail,
                    self.stdout_percent,
                )
            }
            "verifying" => (
                format!("Verifying {} download...", self.name),
                format!("Checking the installer hash, {phase_elapsed}"),
                Some(100),
            ),
            "installing" => (
                format!("Installing {}...", self.name),
                format!(
                    "The installer is still running, {phase_elapsed}. Winget has been working for {total_elapsed}"
                ),
                None,
            ),
            _ => (
                format!("Looking up {}...", self.name),
                format!("Winget is preparing the update, {total_elapsed}"),
                None,
            ),
        };

        let changed = message != self.last_message || detail != self.last_detail;
        if !changed && self.last_emit.elapsed() < Duration::from_millis(900) {
            return None;
        }
        self.last_emit = Instant::now();
        self.last_message = message.clone();
        self.last_detail = detail.clone();
        Some(LiveUpdate {
            message,
            detail,
            percent,
            phase: self.phase.clone(),
            steps: self.steps.clone(),
        })
    }
}

fn consume_winget_bytes(pending: &mut Vec<u8>, chunk: &[u8], on_line: &mut dyn FnMut(&str)) {
    pending.extend_from_slice(chunk);
    loop {
        let Some(pos) = pending.iter().position(|b| *b == b'\n' || *b == b'\r') else {
            break;
        };
        let line = String::from_utf8_lossy(&pending[..pos]).to_string();
        let skip = if pending.get(pos) == Some(&b'\r') && pending.get(pos + 1) == Some(&b'\n') {
            2
        } else {
            1
        };
        pending.drain(..pos + skip);
        let cleaned = strip_ansi(&line);
        if !cleaned.trim().is_empty() {
            on_line(cleaned.trim());
        }
    }
}

fn run_winget_streaming(
    args: &[&str],
    mut on_line: impl FnMut(&str),
    mut on_idle: impl FnMut(),
) -> Result<(bool, String, String), String> {
    let mut child = Command::new("winget")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW_FLAG)
        .spawn()
        .map_err(|e| format!("Failed to launch winget: {e}"))?;
    UPDATE_PID.store(child.id(), Ordering::SeqCst);

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_buf = Arc::new(Mutex::new(String::new()));
    let err_buf = Arc::new(Mutex::new(String::new()));
    let live = Arc::new(Mutex::new(Vec::<String>::new()));

    let spawn_reader = |pipe: Option<std::process::ChildStdout>, sink: Arc<Mutex<String>>, live_lines: Arc<Mutex<Vec<String>>>| {
        thread::spawn(move || {
            let Some(mut pipe) = pipe else { return };
            let mut pending = Vec::new();
            let mut chunk = [0u8; 512];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        consume_winget_bytes(&mut pending, &chunk[..n], &mut |line| {
                            if let Ok(mut text) = sink.lock() {
                                text.push_str(line);
                                text.push('\n');
                            }
                            if let Ok(mut lines) = live_lines.lock() {
                                lines.push(line.to_string());
                            }
                        });
                    }
                    Err(_) => break,
                }
            }
        })
    };
    let spawn_err_reader = |pipe: Option<std::process::ChildStderr>, sink: Arc<Mutex<String>>, live_lines: Arc<Mutex<Vec<String>>>| {
        thread::spawn(move || {
            let Some(mut pipe) = pipe else { return };
            let mut pending = Vec::new();
            let mut chunk = [0u8; 512];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        consume_winget_bytes(&mut pending, &chunk[..n], &mut |line| {
                            if let Ok(mut text) = sink.lock() {
                                text.push_str(line);
                                text.push('\n');
                            }
                            if let Ok(mut lines) = live_lines.lock() {
                                lines.push(line.to_string());
                            }
                        });
                    }
                    Err(_) => break,
                }
            }
        })
    };

    let out_thread = spawn_reader(stdout, Arc::clone(&out_buf), Arc::clone(&live));
    let err_thread = spawn_err_reader(stderr, Arc::clone(&err_buf), Arc::clone(&live));

    let mut cancelled = false;
    loop {
        if updates_cancelled() {
            cancelled = true;
            let _ = child.kill();
            break;
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if let Ok(mut lines) = live.lock() {
                    for line in lines.drain(..) {
                        on_line(&line);
                    }
                }
                on_idle();
                thread::sleep(Duration::from_millis(120));
            }
            Err(e) => {
                UPDATE_PID.store(0, Ordering::SeqCst);
                return Err(format!("Winget stopped unexpectedly: {e}"));
            }
        }
    }

    let _ = out_thread.join();
    let _ = err_thread.join();
    if let Ok(mut lines) = live.lock() {
        for line in lines.drain(..) {
            on_line(&line);
        }
    }
    let status = child.wait().ok();
    UPDATE_PID.store(0, Ordering::SeqCst);
    if cancelled || updates_cancelled() {
        return Err("Update stopped.".to_string());
    }
    let stdout = out_buf.lock().map(|s| s.clone()).unwrap_or_default();
    let stderr = err_buf.lock().map(|s| s.clone()).unwrap_or_default();
    Ok((status.map(|s| s.success()).unwrap_or(false), stdout, stderr))
}

fn needs_unelevated_retry(out: &str, err: &str) -> bool {
    let combined = format!("{}\n{}", out, err).to_ascii_lowercase();
    (combined.contains("administrator context") && combined.contains("user scope"))
        || combined.contains("not permitted from an administrator context")
        || combined.contains("0x8a15004d")
}

/// Run `winget` in the interactive desktop user's non-elevated token (via `explorer.exe`).
/// Needed because winget blocks upgrading user-scope packages from an elevated Admin process.
fn run_winget_unelevated(
    args: &[&str],
    mut on_line: impl FnMut(&str),
    mut on_idle: impl FnMut(),
) -> Result<(bool, String, String), String> {
    let seq = UNELEVATED_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let temp_dir = std::env::temp_dir();
    let out_path = temp_dir.join(format!("pc-care-winget-{}-{}-out.txt", pid, seq));
    let err_path = temp_dir.join(format!("pc-care-winget-{}-{}-err.txt", pid, seq));
    let _ = fs::remove_file(&out_path);
    let _ = fs::remove_file(&err_path);

    let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    let cmd_exe = PathBuf::from(system_root).join("System32").join("cmd.exe");

    let quoted_args: String = args
        .iter()
        .map(|a| format!("\"{}\"", a.replace('"', "")))
        .collect::<Vec<_>>()
        .join(" ");
    let inner = format!(
        "winget {} > \"{}\" 2> \"{}\"",
        quoted_args,
        out_path.display(),
        err_path.display()
    );
    let cmd_line = format!("\"{}\" /D /C \"{}\"", cmd_exe.display(), inner);
    let mut wide_cmd: Vec<u16> = cmd_line.encode_utf16().chain(std::iter::once(0)).collect();

    let exit_code: u32 = unsafe {
        // 1. Enable SeIncreaseQuotaPrivilege on our elevated token so CreateProcessWithTokenW succeeds.
        let mut self_token = HANDLE::default();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut self_token,
        )
        .is_ok()
        {
            let mut luid = LUID::default();
            if LookupPrivilegeValueW(PCWSTR::null(), SE_INCREASE_QUOTA_NAME, &mut luid).is_ok() {
                let tp = TOKEN_PRIVILEGES {
                    PrivilegeCount: 1,
                    Privileges: [LUID_AND_ATTRIBUTES {
                        Luid: luid,
                        Attributes: SE_PRIVILEGE_ENABLED,
                    }],
                };
                let _ = AdjustTokenPrivileges(self_token, false, Some(&tp), 0, None, None);
            }
            let _ = CloseHandle(self_token);
        }

        // 2. Borrow the desktop shell (explorer.exe) non-elevated token.
        let shell_hwnd = GetShellWindow();
        if shell_hwnd.0 == 0 {
            return Err("Desktop shell window not found for non-elevated retry.".to_string());
        }
        let mut shell_pid: u32 = 0;
        GetWindowThreadProcessId(shell_hwnd, Some(&mut shell_pid));
        if shell_pid == 0 {
            return Err("Could not determine desktop shell PID for non-elevated retry.".to_string());
        }

        let shell_proc = OpenProcess(PROCESS_QUERY_INFORMATION, false, shell_pid)
            .map_err(|e| format!("Failed to open desktop shell process: {}", e))?;

        let mut shell_token = HANDLE::default();
        let token_res = OpenProcessToken(shell_proc, TOKEN_DUPLICATE, &mut shell_token);
        let _ = CloseHandle(shell_proc);
        token_res.map_err(|e| format!("Failed to open desktop shell token: {}", e))?;

        let mut primary_token = HANDLE::default();
        let dup_res = DuplicateTokenEx(
            shell_token,
            TOKEN_ASSIGN_PRIMARY
                | TOKEN_DUPLICATE
                | TOKEN_QUERY
                | TOKEN_ADJUST_DEFAULT
                | TOKEN_ADJUST_SESSIONID,
            None,
            SecurityImpersonation,
            TokenPrimary,
            &mut primary_token,
        );
        let _ = CloseHandle(shell_token);
        dup_res.map_err(|e| format!("Failed to duplicate non-elevated token: {}", e))?;

        // 3. Launch hidden cmd.exe with the duplicated standard-user token.
        let mut si = STARTUPINFOW::default();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        let mut pi = PROCESS_INFORMATION::default();

        let create_res = CreateProcessWithTokenW(
            primary_token,
            CREATE_PROCESS_LOGON_FLAGS(0),
            PCWSTR::null(),
            PWSTR(wide_cmd.as_mut_ptr()),
            CREATE_NO_WINDOW,
            None,
            PCWSTR::null(),
            &si,
            &mut pi,
        );
        let _ = CloseHandle(primary_token);
        create_res.map_err(|e| format!("Failed to start non-elevated winget process: {}", e))?;

        UPDATE_PID.store(pi.dwProcessId, Ordering::SeqCst);
        let started = std::time::Instant::now();
        let mut seen = 0usize;
        loop {
            if let Ok(bytes) = fs::read(&out_path) {
                if bytes.len() > seen {
                    let text = String::from_utf8_lossy(&bytes).to_string();
                    for line in text[seen.min(text.len())..].split(['\r', '\n']) {
                        let line = line.trim();
                        if !line.is_empty() {
                            on_line(line);
                        }
                    }
                    seen = bytes.len();
                }
            }
            if updates_cancelled() {
                let _ = TerminateProcess(pi.hProcess, 1);
                let _ = CloseHandle(pi.hThread);
                let _ = CloseHandle(pi.hProcess);
                UPDATE_PID.store(0, Ordering::SeqCst);
                return Err("Update stopped.".to_string());
            }
            on_idle();
            let wait = WaitForSingleObject(pi.hProcess, 200);
            if wait.0 != WAIT_TIMEOUT_CODE {
                break;
            }
            if started.elapsed() >= Duration::from_millis(UNELEVATED_TIMEOUT_MS as u64) {
                let _ = TerminateProcess(pi.hProcess, 1);
                let _ = CloseHandle(pi.hThread);
                let _ = CloseHandle(pi.hProcess);
                UPDATE_PID.store(0, Ordering::SeqCst);
                return Err("Non-elevated winget retry did not finish within 10 minutes and was stopped.".to_string());
            }
        }
        UPDATE_PID.store(0, Ordering::SeqCst);
        let mut code: u32 = 1;
        let _ = GetExitCodeProcess(pi.hProcess, &mut code);
        let _ = CloseHandle(pi.hThread);
        let _ = CloseHandle(pi.hProcess);
        code
    };

    let stdout = fs::read(&out_path)
        .map(|b| String::from_utf8_lossy(&b).to_string())
        .unwrap_or_default();
    let stderr = fs::read(&err_path)
        .map(|b| String::from_utf8_lossy(&b).to_string())
        .unwrap_or_default();
    let _ = fs::remove_file(&out_path);
    let _ = fs::remove_file(&err_path);

    Ok((exit_code == 0, stdout, stderr))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WingetPackage {
    pub name: String,
    pub id: String,
    pub current_version: String,
    pub available_version: String,
    pub source: String,
    pub excluded: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateProgressEvent {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub index: usize,
    pub total: usize,
    pub status: String, // "looking" | "downloading" | "verifying" | "installing" | "running" | "restarting" | "success" | "failed" | "stopped"
    pub message: String,
    #[serde(default)]
    pub percent: Option<u32>,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub steps: Vec<String>,
}

fn emit_progress(
    app: Option<&AppHandle>,
    id: &str,
    name: &str,
    index: usize,
    total: usize,
    status: &str,
    message: String,
) {
    emit_progress_pct(app, id, name, index, total, status, message, None);
}

fn emit_progress_pct(
    app: Option<&AppHandle>,
    id: &str,
    name: &str,
    index: usize,
    total: usize,
    status: &str,
    message: String,
    percent: Option<u32>,
) {
    emit_live(
        app,
        id,
        name,
        index,
        total,
        status,
        message,
        percent,
        String::new(),
        status,
        Vec::new(),
    );
}

fn emit_live(
    app: Option<&AppHandle>,
    id: &str,
    name: &str,
    index: usize,
    total: usize,
    status: &str,
    message: String,
    percent: Option<u32>,
    detail: String,
    phase: &str,
    steps: Vec<String>,
) {
    if let Some(handle) = app {
        let _ = handle.emit(
            "update-progress",
            UpdateProgressEvent {
                id: id.to_string(),
                name: name.to_string(),
                index,
                total,
                status: status.to_string(),
                message,
                percent,
                detail,
                phase: phase.to_string(),
                steps,
            },
        );
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateRunSummary {
    pub succeeded: Vec<String>,
    pub failed: Vec<(String, String)>,
    #[serde(default)]
    pub stopped: bool,
}

pub fn scan_winget_updates() -> Result<Vec<WingetPackage>, String> {
    let (_ok, stdout, stderr) = run_hidden_command(
        "winget",
        &[
            "upgrade",
            "--accept-source-agreements",
            "--disable-interactivity",
        ],
    )?;

    if stdout.trim().is_empty() && !stderr.trim().is_empty() {
        return Err(stderr.trim().to_string());
    }

    let cfg = load_config();
    let lines: Vec<&str> = stdout.lines().collect();

    // Find the dashed separator line (e.g. "------------------") right below the column headers
    let sep_idx = lines
        .iter()
        .position(|l| l.trim().len() >= 20 && l.trim().chars().all(|c| c == '-' || c == ' '));

    let Some(sep_idx) = sep_idx else {
        // No upgrades available
        return Ok(Vec::new());
    };

    if sep_idx == 0 {
        return Ok(Vec::new());
    }

    let header = lines[sep_idx - 1];
    let id_col = header.find("Id");
    let ver_col = header.find("Version");
    let avail_col = header.find("Available");
    let src_col = header.find("Source");

    let mut packages = Vec::new();

    for line in &lines[sep_idx + 1..] {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.contains("upgrades available")
            || trimmed.contains("package(s) have version")
            || trimmed.starts_with("The following packages")
            || trimmed.starts_with("Name ")
            || trimmed.chars().all(|c| c == '-' || c == ' ')
        {
            break;
        }

        // Try column-based parsing first (handles spaces inside app names cleanly)
        let parsed = if let (Some(ic), Some(vc), Some(ac)) = (id_col, ver_col, avail_col) {
            let chars: Vec<char> = line.chars().collect();
            if chars.len() > ac {
                let slice = |start: usize, end: usize| -> String {
                    let s = start.min(chars.len());
                    let e = end.min(chars.len());
                    chars[s..e].iter().collect::<String>().trim().to_string()
                };
                let name = slice(0, ic);
                let id = slice(ic, vc);
                let current_version = slice(vc, ac);
                let (available_version, source) = if let Some(sc) = src_col {
                    (slice(ac, sc), slice(sc, chars.len()))
                } else {
                    (slice(ac, chars.len()), "winget".to_string())
                };
                Some((name, id, current_version, available_version, source))
            } else {
                None
            }
        } else {
            None
        };

        if let Some((name, id, current_version, available_version, source)) = parsed {
            if !id.is_empty() && !id.contains(' ') {
                let excluded = cfg.excluded_winget_ids.iter().any(|e| e.eq_ignore_ascii_case(&id));
                packages.push(WingetPackage {
                    name,
                    id,
                    current_version,
                    available_version,
                    source,
                    excluded,
                });
            }
        }
    }

    Ok(packages)
}

pub fn toggle_winget_exclude(id: String, excluded: bool) -> Result<Vec<String>, String> {
    if !is_winget_id(&id) {
        return Err("Invalid package id.".to_string());
    }
    let mut cfg = load_config();
    cfg.excluded_winget_ids
        .retain(|existing| !existing.eq_ignore_ascii_case(&id));
    if excluded {
        cfg.excluded_winget_ids.push(id);
    }
    save_config(&cfg)?;
    Ok(cfg.excluded_winget_ids)
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

fn compact_name(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn running_processes() -> Vec<(String, PathBuf)> {
    let sys = System::new_all();
    let mut rows = Vec::new();
    for process in sys.processes().values() {
        let Some(path) = process.exe() else {
            continue;
        };
        if path.as_os_str().is_empty() {
            continue;
        }
        rows.push((
            process.name().to_string_lossy().to_string(),
            path.to_path_buf(),
        ));
    }
    rows
}

fn push_root(roots: &mut Vec<PathBuf>, raw: &str) {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() {
        return;
    }
    let path = PathBuf::from(trimmed);
    let root = if path.is_file() {
        path.parent().map(|parent| parent.to_path_buf())
    } else {
        Some(path)
    };
    if let Some(root) = root {
        if root.exists() {
            let key = path_key(&root);
            if !roots.iter().any(|existing| path_key(existing) == key) {
                roots.push(root);
            }
        }
    }
}

fn uninstall_roots(name: &str, id: &str) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let name_key = compact_name(name);
    let id_leaf = compact_name(id.rsplit('.').next().unwrap_or(id));
    let hives = [
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];
    for (hive, subkey) in hives {
        let root = RegKey::predef(hive);
        let Ok(uninstall) = root.open_subkey(subkey) else {
            continue;
        };
        for key_name in uninstall.enum_keys().flatten() {
            let Ok(entry) = uninstall.open_subkey(&key_name) else {
                continue;
            };
            let display: String = entry.get_value("DisplayName").unwrap_or_default();
            let display_key = compact_name(&display);
            let key_match = key_name.eq_ignore_ascii_case(id);
            let name_match = !name_key.is_empty()
                && (display_key == name_key
                    || (name_key.len() >= 4 && display_key.contains(&name_key))
                    || (display_key.len() >= 4 && name_key.contains(&display_key)));
            let leaf_match = id_leaf.len() >= 4 && display_key.contains(&id_leaf);
            if !(key_match || name_match || leaf_match) {
                continue;
            }
            if let Ok(location) = entry.get_value::<String, _>("InstallLocation") {
                push_root(&mut roots, &location);
            }
            if let Ok(icon) = entry.get_value::<String, _>("DisplayIcon") {
                let icon_path = icon.split(',').next().unwrap_or("").trim().trim_matches('"');
                push_root(&mut roots, icon_path);
            }
        }
    }
    roots
}

fn path_under_root(path: &Path, root: &Path) -> bool {
    let file_key = path_key(path);
    let folder_key = path_key(root);
    file_key == folder_key || file_key.starts_with(&(folder_key + "\\"))
}

fn skip_restart_exe(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    name.contains("unins")
        || name.contains("uninstall")
        || name == "pc-care.exe"
        || name == "pc care.exe"
        || path_key(path).contains("\\windows\\system32\\")
        || path_key(path).contains("\\windows\\syswow64\\")
}

fn running_apps_for_package(name: &str, id: &str) -> Vec<PathBuf> {
    let roots = uninstall_roots(name, id);
    let name_key = compact_name(name);
    let id_leaf = compact_name(id.rsplit('.').next().unwrap_or(id));
    let mut found: Vec<PathBuf> = Vec::new();
    for (_proc_name, path) in running_processes() {
        if skip_restart_exe(&path) {
            continue;
        }
        let under_root = roots.iter().any(|root| path_under_root(&path, root));
        let stem = compact_name(
            path.file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or(""),
        );
        let name_match = (!name_key.is_empty() && stem == name_key)
            || (id_leaf.len() >= 4 && stem == id_leaf);
        let path_hint = path_key(&path);
        let hinted = name_match
            && (path_hint.contains(&name_key) || path_hint.contains(&id_leaf) || under_root);
        if !(under_root || hinted) {
            continue;
        }
        let key = path_key(&path);
        if !found.iter().any(|existing| path_key(existing) == key) {
            found.push(path);
        }
    }
    if found.len() > 1 {
        let preferred: Vec<PathBuf> = found
            .iter()
            .filter(|path| {
                let stem = compact_name(
                    path.file_stem()
                        .and_then(|value| value.to_str())
                        .unwrap_or(""),
                );
                (!name_key.is_empty() && (stem == name_key || name_key.contains(&stem) || stem.contains(&name_key)))
                    || (id_leaf.len() >= 3 && (stem == id_leaf || stem.contains(&id_leaf)))
            })
            .cloned()
            .collect();
        if !preferred.is_empty() {
            return preferred;
        }
    }
    found
}

fn process_running_at(path: &Path) -> bool {
    let want = path_key(path);
    running_processes()
        .into_iter()
        .any(|(_, running)| path_key(&running) == want)
}

fn resolve_restart_path(original: &Path, name: &str, id: &str) -> Option<PathBuf> {
    if original.is_file() {
        return Some(original.to_path_buf());
    }
    let file_name = original.file_name()?;
    for root in uninstall_roots(name, id) {
        let candidate = root.join(file_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn launch_app(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err("The app file is missing after the update.".to_string());
    }
    Command::new("explorer.exe")
        .arg(path)
        .creation_flags(crate::config::CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Could not restart {}: {e}", path.display()))?;
    Ok(())
}

fn restart_previously_running(name: &str, id: &str, paths: &[PathBuf]) -> Vec<String> {
    if paths.is_empty() {
        return Vec::new();
    }
    thread::sleep(Duration::from_millis(1200));
    let mut restarted = Vec::new();
    let mut seen = HashSet::new();
    for original in paths {
        let Some(path) = resolve_restart_path(original, name, id) else {
            continue;
        };
        let key = path_key(&path);
        if !seen.insert(key) {
            continue;
        }
        if process_running_at(&path) {
            continue;
        }
        if launch_app(&path).is_ok() {
            restarted.push(
                path.file_stem()
                    .and_then(|value| value.to_str())
                    .unwrap_or(name)
                    .to_string(),
            );
            append_log(&format!("Restarted {} after updating {}.", path.display(), id));
        }
    }
    restarted
}

pub fn upgrade_packages(
    app: Option<&AppHandle>,
    ids: Vec<String>,
    force: bool,
    names: HashMap<String, String>,
    restart_running: bool,
) -> UpdateRunSummary {
    let ids: Vec<String> = ids.into_iter().filter(|id| is_winget_id(id)).collect();
    let total = ids.len();
    let mut succeeded = Vec::new();
    let mut failed = Vec::new();
    let mut stopped = false;
    UPDATE_CANCEL.store(false, Ordering::SeqCst);

    for (idx, id) in ids.into_iter().enumerate() {
        if updates_cancelled() {
            stopped = true;
            emit_progress(app, &id, &id, idx + 1, total, "stopped", "Updates stopped.".to_string());
            break;
        }
        let name = names
            .get(&id)
            .cloned()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| id.clone());
        let running_before = if restart_running {
            running_apps_for_package(&name, &id)
        } else {
            Vec::new()
        };
        emit_progress(
            app,
            &id,
            &name,
            idx + 1,
            total,
            "running",
            if force {
                format!("Force updating {name}...")
            } else {
                format!("Updating {name}...")
            },
        );

        let mut args = vec![
            "upgrade",
            "--id",
            &id,
            "--exact",
            "--silent",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
        ];
        if force {
            args.push("--force");
        }

        let activity = RefCell::new(WingetActivity::new(&id, &name));
        let emit_activity = |activity: &RefCell<WingetActivity>| {
            if let Some(live) = activity.borrow_mut().poll() {
                emit_live(
                    app,
                    &id,
                    &name,
                    idx + 1,
                    total,
                    &live.phase,
                    live.message,
                    live.percent,
                    live.detail,
                    &live.phase,
                    live.steps,
                );
            }
        };
        let mut res = run_winget_streaming(
            &args,
            |line| {
                activity.borrow_mut().note_stdout(line);
                if let Some((message, percent)) = winget_live_status(line, &name) {
                    emit_progress_pct(app, &id, &name, idx + 1, total, "running", message, percent);
                }
            },
            || emit_activity(&activity),
        );
        emit_activity(&activity);
        let mut used_user_scope_fallback = false;

        if let Ok((false, ref out, ref err)) = res {
            if needs_unelevated_retry(out, err) {
                append_log(&format!(
                    "Winget requires user context for {}; retrying non-elevated...",
                    id
                ));
                emit_progress(
                    app,
                    &id,
                    &name,
                    idx + 1,
                    total,
                    "running",
                    format!("Retrying {name} without Administrator..."),
                );
                used_user_scope_fallback = true;
                activity.borrow_mut().reset_watch();
                res = run_winget_unelevated(
                    &args,
                    |line| {
                        activity.borrow_mut().note_stdout(line);
                        if let Some((message, percent)) = winget_live_status(line, &name) {
                            emit_progress_pct(app, &id, &name, idx + 1, total, "running", message, percent);
                        }
                    },
                    || emit_activity(&activity),
                );
                emit_activity(&activity);
            }
        }

        if updates_cancelled() || matches!(&res, Err(message) if message == "Update stopped.") {
            stopped = true;
            emit_progress(app, &id, &name, idx + 1, total, "stopped", format!("Stopped {name}."));
            break;
        }

        match res {
            Ok((true, _out, _err)) => {
                let note = match (force, used_user_scope_fallback) {
                    (true, true) => " (forced, user context)",
                    (true, false) => " (forced)",
                    (false, true) => " (user context)",
                    (false, false) => "",
                };
                append_log(&format!("Winget upgraded{}: {}", note, id));
                succeeded.push(id.clone());
                let mut message = format!("Updated {name}");
                if restart_running && !running_before.is_empty() {
                    emit_progress(
                        app,
                        &id,
                        &name,
                        idx + 1,
                        total,
                        "restarting",
                        format!("Restarting {name}..."),
                    );
                    let restarted = restart_previously_running(&name, &id, &running_before);
                    if !restarted.is_empty() {
                        message = format!("Updated {name} and restarted it");
                    } else if running_before
                        .iter()
                        .any(|path| resolve_restart_path(path, &name, &id).is_some_and(|resolved| process_running_at(&resolved)))
                    {
                        message = format!("Updated {name}. It was already running");
                    } else {
                        message = format!("Updated {name}. Could not restart it");
                    }
                }
                crate::extras::record_history(&id, "success", &message, force);
                emit_progress(app, &id, &name, idx + 1, total, "success", message);
            }
            Ok((false, out, err)) => {
                let extract_msg = |raw: &str| -> String {
                    let useful: Vec<&str> = raw
                        .lines()
                        .map(|l| l.trim())
                        .filter(|l| {
                            !l.is_empty()
                                && !l.chars().all(|c| "-\\|/█▒░ ".contains(c))
                                && !l.starts_with("Downloading ")
                        })
                        .collect();
                    let start = useful.len().saturating_sub(2);
                    useful[start..].join(" | ")
                };
                let msg = if !err.trim().is_empty() {
                    extract_msg(&err)
                } else {
                    extract_msg(&out)
                };
                let msg = if msg.is_empty() {
                    "Upgrade failed (no details from winget)".to_string()
                } else {
                    msg
                };
                append_log(&format!("Winget failed ({}): {}", id, msg));
                failed.push((id.clone(), msg.clone()));
                crate::extras::record_history(&id, "failed", &msg, force);
                emit_progress(
                    app,
                    &id,
                    &name,
                    idx + 1,
                    total,
                    "failed",
                    format!("{name} failed: {msg}"),
                );
            }
            Err(e) => {
                append_log(&format!("Winget error ({}): {}", id, e));
                failed.push((id.clone(), e.clone()));
                crate::extras::record_history(&id, "failed", &e, force);
                emit_progress(
                    app,
                    &id,
                    &name,
                    idx + 1,
                    total,
                    "failed",
                    format!("{name} failed: {e}"),
                );
            }
        }
    }

    UpdateRunSummary {
        succeeded,
        failed,
        stopped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_download_sizes_and_elapsed_time() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(format_elapsed(Duration::from_secs(9)), "9s");
        assert_eq!(format_elapsed(Duration::from_secs(75)), "1m 15s");
    }

    #[test]
    fn reads_download_path_from_winget_log_line() {
        let line = "2026-12-23 00:51:00.962 <I> [CORE] Downloading to path: C:\\Users\\josea\\AppData\\Local\\Temp\\WinGet\\EpicGames.EpicGamesLauncher.1.3.210.0\\d55d79710edfeaa107a62f2ea007bec1eeeac8b715a43c2ba3858eec7bc60337";
        assert_eq!(
            log_tail_after(line, "Downloading to path:"),
            Some(r"C:\Users\josea\AppData\Local\Temp\WinGet\EpicGames.EpicGamesLauncher.1.3.210.0\d55d79710edfeaa107a62f2ea007bec1eeeac8b715a43c2ba3858eec7bc60337")
        );
        let mut activity = WingetActivity::new("EpicGames.EpicGamesLauncher", "Epic Games Launcher");
        activity.apply_log_line(line);
        assert_eq!(activity.phase, "downloading");
        activity.apply_log_line("2026-12-23 00:51:23.995 <I> [CLI ] Installer args: /quiet /norestart");
        assert_eq!(activity.phase, "installing");
    }
}
