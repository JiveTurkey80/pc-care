//! Duplicate file finder: group by size, then sampled hash, then full byte comparison.
use crate::config::append_log;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::fs::{self, File};
use std::hash::Hasher;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;
use walkdir::WalkDir;

static DUP_CANCEL: AtomicBool = AtomicBool::new(false);

const SAMPLE: usize = 64 * 1024;
const CHUNK: usize = 256 * 1024;
const MAX_FILES: usize = 300_000;
const MAX_GROUPS: usize = 200;
const SKIP_FRAGMENTS: &[&str] = &[
    "\\appdata\\",
    "\\windows\\",
    "\\program files",
    "\\programdata\\",
    "\\node_modules\\",
    "\\target\\",
    "\\.git\\",
    "\\.cargo\\",
    "\\.rustup\\",
    "\\$recycle.bin\\",
    "\\system volume information\\",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateFile {
    pub path: String,
    pub size: u64,
    pub modified: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub size: u64,
    pub wasted: u64,
    pub files: Vec<DuplicateFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateScan {
    pub root: String,
    pub groups: Vec<DuplicateGroup>,
    pub files_checked: u64,
    pub wasted_bytes: u64,
}

pub fn stop_duplicate_scan() {
    DUP_CANCEL.store(true, Ordering::SeqCst);
}

fn stopped() -> bool {
    DUP_CANCEL.load(Ordering::SeqCst)
}

fn fmt_date(t: SystemTime) -> String {
    DateTime::<Local>::from(t).format("%Y-%m-%d").to_string()
}

fn skipped_location(path: &Path) -> bool {
    let key = path.to_string_lossy().to_lowercase();
    SKIP_FRAGMENTS.iter().any(|frag| key.contains(frag))
}

fn sample_hash(path: &Path, size: u64) -> io::Result<u64> {
    let mut file = File::open(path)?;
    let mut hasher = DefaultHasher::new();
    let mut buf = vec![0u8; SAMPLE];
    let head = (size as usize).min(SAMPLE);
    file.read_exact(&mut buf[..head])?;
    hasher.write(&buf[..head]);
    if size > (2 * SAMPLE) as u64 {
        file.seek(SeekFrom::End(-(SAMPLE as i64)))?;
        file.read_exact(&mut buf)?;
        hasher.write(&buf);
    }
    Ok(hasher.finish())
}

fn read_full(reader: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        let n = reader.read(&mut buf[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}

fn files_identical(a: &Path, b: &Path) -> io::Result<bool> {
    let mut fa = File::open(a)?;
    let mut fb = File::open(b)?;
    let mut ba = vec![0u8; CHUNK];
    let mut bb = vec![0u8; CHUNK];
    loop {
        let na = read_full(&mut fa, &mut ba)?;
        let nb = read_full(&mut fb, &mut bb)?;
        if na != nb || ba[..na] != bb[..nb] {
            return Ok(false);
        }
        if na == 0 {
            return Ok(true);
        }
    }
}

fn identical_clusters(candidates: Vec<PathBuf>) -> io::Result<Vec<Vec<PathBuf>>> {
    let mut remaining = candidates;
    let mut clusters = Vec::new();
    while let Some(first) = remaining.pop() {
        let mut cluster = vec![first.clone()];
        let mut rest = Vec::new();
        for other in remaining.drain(..) {
            if stopped() {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "Scan stopped"));
            }
            match files_identical(&first, &other) {
                Ok(true) => cluster.push(other),
                _ => rest.push(other),
            }
        }
        remaining = rest;
        clusters.push(cluster);
    }
    Ok(clusters)
}

fn group_for(size: u64, paths: Vec<PathBuf>) -> DuplicateGroup {
    let mut files: Vec<DuplicateFile> = paths
        .into_iter()
        .map(|p| {
            let modified = fs::metadata(&p)
                .and_then(|m| m.modified())
                .map(fmt_date)
                .unwrap_or_default();
            DuplicateFile {
                path: p.to_string_lossy().to_string(),
                size,
                modified,
            }
        })
        .collect();
    files.sort_by(|a, b| a.modified.cmp(&b.modified).then(a.path.cmp(&b.path)));
    let wasted = size.saturating_mul(files.len().saturating_sub(1) as u64);
    DuplicateGroup { size, wasted, files }
}

pub fn scan_duplicates(root: String, min_mb: u64) -> Result<DuplicateScan, String> {
    DUP_CANCEL.store(false, Ordering::SeqCst);
    let root_path = PathBuf::from(&root);
    if !root_path.is_dir() {
        return Err(format!("Not a folder: {}", root));
    }
    let min_bytes = min_mb.max(1).saturating_mul(1024 * 1024);

    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    let mut checked = 0usize;
    for entry in WalkDir::new(&root_path).into_iter().filter_map(|e| e.ok()) {
        if stopped() {
            return Err("Scan stopped".to_string());
        }
        let ft = entry.file_type();
        if !ft.is_file() || ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        if skipped_location(path) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let size = meta.len();
        if size < min_bytes {
            continue;
        }
        checked += 1;
        if checked > MAX_FILES {
            break;
        }
        by_size.entry(size).or_default().push(path.to_path_buf());
    }

    let mut groups: Vec<DuplicateGroup> = Vec::new();
    for (size, paths) in by_size.into_iter().filter(|(_, p)| p.len() > 1) {
        if stopped() {
            return Err("Scan stopped".to_string());
        }
        let mut by_hash: HashMap<u64, Vec<PathBuf>> = HashMap::new();
        for p in paths {
            if let Ok(h) = sample_hash(&p, size) {
                by_hash.entry(h).or_default().push(p);
            }
        }
        for candidates in by_hash.into_values().filter(|c| c.len() > 1) {
            let clusters = identical_clusters(candidates).map_err(|e| {
                if stopped() {
                    "Scan stopped".to_string()
                } else {
                    e.to_string()
                }
            })?;
            for cluster in clusters.into_iter().filter(|c| c.len() > 1) {
                groups.push(group_for(size, cluster));
            }
        }
    }

    groups.sort_by(|a, b| b.wasted.cmp(&a.wasted));
    groups.truncate(MAX_GROUPS);
    let wasted_bytes = groups.iter().map(|g| g.wasted).sum();

    append_log(&format!(
        "Duplicate scan of {}: {} group(s), {:.1} MB reclaimable",
        root,
        groups.len(),
        wasted_bytes as f64 / (1024.0 * 1024.0)
    ));

    Ok(DuplicateScan {
        root,
        groups,
        files_checked: checked as u64,
        wasted_bytes,
    })
}
