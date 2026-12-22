//! Update history, winget pinning, and shared winget table parsing.
use crate::config::{app_data_dir, is_winget_id, run_hidden_command};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub time: String,
    pub id: String,
    pub status: String,
    pub message: String,
    pub forced: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PinEntry {
    pub name: String,
    pub id: String,
    pub version: String,
    pub pin_type: String,
}

fn history_path() -> PathBuf {
    app_data_dir().join("update-history.json")
}

fn read_history_raw() -> Vec<HistoryEntry> {
    fs::read_to_string(history_path())
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn record_history(id: &str, status: &str, message: &str, forced: bool) {
    let mut entries = read_history_raw();
    entries.push(HistoryEntry {
        time: Local::now().format("%Y-%m-%d %H:%M").to_string(),
        id: id.to_string(),
        status: status.to_string(),
        message: message.to_string(),
        forced,
    });
    if entries.len() > 200 {
        let drop = entries.len() - 200;
        entries.drain(0..drop);
    }
    if let Ok(json) = serde_json::to_string_pretty(&entries) {
        let _ = fs::write(history_path(), json);
    }
}

pub fn load_history() -> Vec<HistoryEntry> {
    let mut entries = read_history_raw();
    entries.reverse();
    entries
}

pub fn clear_history() {
    let _ = fs::remove_file(history_path());
}

/// Parse a winget text table into rows keyed by header name.
pub fn parse_table(stdout: &str) -> Vec<HashMap<String, String>> {
    let lines: Vec<&str> = stdout.lines().collect();
    let Some(sep) = lines.iter().position(|l| {
        let t = l.trim();
        t.len() >= 10 && t.chars().all(|c| c == '-')
    }) else {
        return Vec::new();
    };
    if sep == 0 {
        return Vec::new();
    }

    let header: Vec<char> = lines[sep - 1].chars().collect();
    let mut cols: Vec<(String, usize)> = Vec::new();
    let mut i = 0;
    while i < header.len() {
        if header[i] == ' ' {
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i;
        while j < header.len() && !(header[j] == ' ' && (j + 1 >= header.len() || header[j + 1] == ' '))
        {
            j += 1;
        }
        let name: String = header[start..j].iter().collect();
        cols.push((name.trim().to_string(), start));
        i = j;
    }
    if cols.is_empty() {
        return Vec::new();
    }

    let mut rows = Vec::new();
    for line in &lines[sep + 1..] {
        if line.trim().is_empty() {
            break;
        }
        let chars: Vec<char> = line.chars().collect();
        let mut row = HashMap::new();
        for (idx, (name, start)) in cols.iter().enumerate() {
            let end = cols.get(idx + 1).map(|c| c.1).unwrap_or(chars.len());
            let s = (*start).min(chars.len());
            let e = end.min(chars.len()).max(s);
            let val: String = chars[s..e].iter().collect();
            row.insert(name.clone(), val.trim().to_string());
        }
        rows.push(row);
    }
    rows
}

pub fn list_pins() -> Result<Vec<PinEntry>, String> {
    let (_ok, out, _err) = run_hidden_command(
        "winget",
        &["pin", "list", "--accept-source-agreements", "--disable-interactivity"],
    )?;
    let rows = parse_table(&out);
    Ok(rows
        .into_iter()
        .filter_map(|r| {
            let id = r.get("Id")?.clone();
            if id.is_empty() || id.contains(' ') {
                return None;
            }
            Some(PinEntry {
                name: r.get("Name").cloned().unwrap_or_default(),
                id,
                version: r.get("Version").cloned().unwrap_or_default(),
                pin_type: r.get("Pin type").cloned().unwrap_or_default(),
            })
        })
        .collect())
}

fn last_useful_line(out: &str, err: &str) -> String {
    let src = if !err.trim().is_empty() { err } else { out };
    src.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .last()
        .unwrap_or("winget returned an error")
        .to_string()
}

pub fn pin_package(id: &str) -> Result<(), String> {
    if !is_winget_id(id) {
        return Err("Invalid package id.".to_string());
    }
    let (ok, out, err) = run_hidden_command(
        "winget",
        &["pin", "add", "--id", id, "--exact", "--accept-source-agreements", "--force"],
    )?;
    if ok {
        Ok(())
    } else {
        Err(last_useful_line(&out, &err))
    }
}

pub fn unpin_package(id: &str) -> Result<(), String> {
    if !is_winget_id(id) {
        return Err("Invalid package id.".to_string());
    }
    let (ok, out, err) = run_hidden_command("winget", &["pin", "remove", "--id", id, "--exact"])?;
    if ok {
        Ok(())
    } else {
        Err(last_useful_line(&out, &err))
    }
}
