use crate::config::{append_log, is_winget_id, load_config, run_hidden_command, save_config};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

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

        let res = run_hidden_command("winget", &args);

        match res {
            Ok((true, _out, _err)) => {
                append_log(&format!(
                    "Winget upgraded{}: {}",
                    if force { " (forced)" } else { "" },
                    id
                ));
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
