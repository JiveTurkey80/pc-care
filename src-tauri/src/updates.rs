use crate::config::{append_log, is_winget_id, load_config, run_hidden_command, save_config};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, Emitter};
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
const UNELEVATED_TIMEOUT_MS: u32 = 10 * 60 * 1000;
const WAIT_TIMEOUT_CODE: u32 = 0x0000_0102;

fn needs_unelevated_retry(out: &str, err: &str) -> bool {
    let combined = format!("{}\n{}", out, err).to_ascii_lowercase();
    (combined.contains("administrator context") && combined.contains("user scope"))
        || combined.contains("not permitted from an administrator context")
        || combined.contains("0x8a15004d")
}

/// Run `winget` in the interactive desktop user's non-elevated token (via `explorer.exe`).
/// Needed because winget blocks upgrading user-scope packages from an elevated Admin process.
fn run_winget_unelevated(args: &[&str]) -> Result<(bool, String, String), String> {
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

        if WaitForSingleObject(pi.hProcess, UNELEVATED_TIMEOUT_MS).0 == WAIT_TIMEOUT_CODE {
            let _ = TerminateProcess(pi.hProcess, 1);
            let _ = CloseHandle(pi.hThread);
            let _ = CloseHandle(pi.hProcess);
            return Err("Non-elevated winget retry did not finish within 10 minutes and was stopped.".to_string());
        }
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
    pub index: usize,
    pub total: usize,
    pub status: String, // "running" | "success" | "failed"
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateRunSummary {
    pub succeeded: Vec<String>,
    pub failed: Vec<(String, String)>,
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

pub fn upgrade_packages(
    app: Option<&AppHandle>,
    ids: Vec<String>,
    force: bool,
) -> UpdateRunSummary {
    let ids: Vec<String> = ids.into_iter().filter(|id| is_winget_id(id)).collect();
    let total = ids.len();
    let mut succeeded = Vec::new();
    let mut failed = Vec::new();

    for (idx, id) in ids.into_iter().enumerate() {
        if let Some(handle) = app {
            let _ = handle.emit(
                "update-progress",
                UpdateProgressEvent {
                    id: id.clone(),
                    index: idx + 1,
                    total,
                    status: "running".to_string(),
                    message: if force {
                        format!("Force upgrading {}...", id)
                    } else {
                        format!("Upgrading {}...", id)
                    },
                },
            );
        }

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

        let mut res = run_hidden_command("winget", &args);
        let mut used_user_scope_fallback = false;

        if let Ok((false, ref out, ref err)) = res {
            if needs_unelevated_retry(out, err) {
                append_log(&format!(
                    "Winget requires user context for {}; retrying non-elevated...",
                    id
                ));
                if let Some(handle) = app {
                    let _ = handle.emit(
                        "update-progress",
                        UpdateProgressEvent {
                            id: id.clone(),
                            index: idx + 1,
                            total,
                            status: "running".to_string(),
                            message: format!("Retrying {} in standard user context...", id),
                        },
                    );
                }
                used_user_scope_fallback = true;
                res = run_winget_unelevated(&args);
            }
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
                crate::extras::record_history(&id, "success", "Updated successfully", force);
                if let Some(handle) = app {
                    let _ = handle.emit(
                        "update-progress",
                        UpdateProgressEvent {
                            id: id.clone(),
                            index: idx + 1,
                            total,
                            status: "success".to_string(),
                            message: "Updated successfully".to_string(),
                        },
                    );
                }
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
                if let Some(handle) = app {
                    let _ = handle.emit(
                        "update-progress",
                        UpdateProgressEvent {
                            id: id.clone(),
                            index: idx + 1,
                            total,
                            status: "failed".to_string(),
                            message: msg,
                        },
                    );
                }
            }
            Err(e) => {
                append_log(&format!("Winget error ({}): {}", id, e));
                failed.push((id.clone(), e.clone()));
                crate::extras::record_history(&id, "failed", &e, force);
                if let Some(handle) = app {
                    let _ = handle.emit(
                        "update-progress",
                        UpdateProgressEvent {
                            id: id.clone(),
                            index: idx + 1,
                            total,
                            status: "failed".to_string(),
                            message: e,
                        },
                    );
                }
            }
        }
    }

    UpdateRunSummary { succeeded, failed }
}
