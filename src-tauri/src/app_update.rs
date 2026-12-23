use crate::config::{self, CREATE_NO_WINDOW};
use crate::github::{self, ReleaseAsset};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use winreg::enums::*;
use winreg::RegKey;

const DETACHED_PROCESS: u32 = 0x0000_0008;
const MAX_DOWNLOAD_BYTES: u64 = 80 * 1024 * 1024;
const MIN_DOWNLOAD_BYTES: u64 = 1_000_000;

#[derive(Debug, Clone, Serialize)]
pub struct AppInstallResult {
    pub started: bool,
    pub message: String,
}

#[derive(Clone, Serialize)]
struct AppUpdateProgress {
    label: String,
    percent: u32,
}

enum InstallKind {
    Setup,
    Portable,
    LocalBuild,
}

fn emit_progress(app: &AppHandle, label: &str, percent: u32) {
    let _ = app.emit(
        "app-update-progress",
        AppUpdateProgress {
            label: label.to_string(),
            percent,
        },
    );
}

fn download_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("PC-Care")
        .timeout(Duration::from_secs(120))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() > 8 {
                return attempt.error("too many redirects");
            }
            if allowed_download_host(attempt.url().as_str()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|e| format!("Could not start the download: {e}"))
}

fn allowed_download_host(url: &str) -> bool {
    url.starts_with("https://github.com/JiveTurkey80/pc-care/releases/download/")
        || url.starts_with("https://objects.githubusercontent.com/")
        || url.starts_with("https://release-assets.githubusercontent.com/")
        || url.starts_with("https://github-releases.githubusercontent.com/")
}

fn current_exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("Could not find this PC Care copy: {e}"))
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

fn installed_dir() -> Option<PathBuf> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let key = hklm.open_subkey("Software\\PC Care").ok()?;
    let dir: String = key.get_value("InstallDir").ok()?;
    let dir = dir.trim();
    if dir.is_empty() {
        None
    } else {
        Some(PathBuf::from(dir))
    }
}

fn install_kind(exe: &Path) -> InstallKind {
    let exe_key = path_key(exe);
    let name = exe
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if cfg!(debug_assertions)
        || name == "pc-care.exe"
        || exe_key.contains("\\target\\debug\\")
        || exe_key.contains("\\target\\release\\")
    {
        return InstallKind::LocalBuild;
    }
    if let Some(dir) = installed_dir() {
        if let Some(parent) = exe.parent() {
            if path_key(parent) == path_key(&dir) {
                return InstallKind::Setup;
            }
        }
    }
    let program_files = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    let default_dir = PathBuf::from(program_files).join("PC Care");
    if let Some(parent) = exe.parent() {
        if path_key(parent) == path_key(&default_dir) {
            return InstallKind::Setup;
        }
    }
    InstallKind::Portable
}

fn update_dir() -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("pc-care-update");
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create the update folder: {e}"))?;
    Ok(dir)
}

fn hex_sha256(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn parse_hash_file(text: &str) -> Option<String> {
    text.split_whitespace()
        .find(|part| part.len() == 64 && part.chars().all(|c| c.is_ascii_hexdigit()))
        .map(|part| part.to_ascii_lowercase())
}

async fn fetch_text(client: &reqwest::Client, url: &str) -> Result<String, String> {
    if !github::safe_download_url(url) {
        return Err("That checksum link cannot be downloaded from here.".to_string());
    }
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Could not download the checksum: {e}"))?;
    if !allowed_download_host(resp.url().as_str()) {
        return Err("The checksum download left GitHub.".to_string());
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub returned {} for the checksum.", resp.status()));
    }
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Could not read the checksum: {e}"))?;
    if text.len() > 400 {
        return Err("The checksum file was too large.".to_string());
    }
    Ok(text)
}

async fn expected_hash(
    client: &reqwest::Client,
    asset: &ReleaseAsset,
    hash_url: Option<&str>,
) -> Result<String, String> {
    let mut expected = asset.sha256.clone();
    if let Some(url) = hash_url {
        let from_file = parse_hash_file(&fetch_text(client, url).await?)
            .ok_or_else(|| "The checksum file did not contain a SHA-256 hash.".to_string())?;
        if !expected.is_empty() && expected != from_file {
            return Err("GitHub's checksums for this release do not match.".to_string());
        }
        expected = from_file;
    }
    if expected.len() != 64 {
        return Err("This release does not include a SHA-256 checksum, so PC Care will not install it.".to_string());
    }
    Ok(expected)
}

async fn download_asset(
    app: &AppHandle,
    client: &reqwest::Client,
    asset: &ReleaseAsset,
    dest: &Path,
) -> Result<String, String> {
    if !github::safe_download_url(&asset.url) {
        return Err("That download link cannot be opened from here.".to_string());
    }
    if asset.size > 0 && (asset.size < MIN_DOWNLOAD_BYTES || asset.size > MAX_DOWNLOAD_BYTES) {
        return Err("The GitHub download is not a size PC Care will install.".to_string());
    }
    emit_progress(app, "Downloading the new PC Care", 5);
    let mut resp = client
        .get(&asset.url)
        .send()
        .await
        .map_err(|e| format!("Could not download the update: {e}"))?;
    if !allowed_download_host(resp.url().as_str()) {
        return Err("The download left GitHub.".to_string());
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub returned {} for the download.", resp.status()));
    }
    let total = resp.content_length().unwrap_or(asset.size);
    if total > MAX_DOWNLOAD_BYTES {
        return Err("The GitHub download is larger than PC Care will install.".to_string());
    }
    let mut file = File::create(dest).map_err(|e| format!("Could not save the update: {e}"))?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0u64;
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("The download stopped early: {e}"))?
    {
        downloaded += chunk.len() as u64;
        if downloaded > MAX_DOWNLOAD_BYTES {
            let _ = fs::remove_file(dest);
            return Err("The GitHub download is larger than PC Care will install.".to_string());
        }
        hasher.update(&chunk);
        file.write_all(&chunk)
            .map_err(|e| format!("Could not save the update: {e}"))?;
        let percent = if total > 0 {
            5 + ((downloaded.saturating_mul(80)) / total).min(80) as u32
        } else {
            40
        };
        emit_progress(app, "Downloading the new PC Care", percent);
    }
    file.flush()
        .map_err(|e| format!("Could not finish saving the update: {e}"))?;
    if downloaded < MIN_DOWNLOAD_BYTES {
        let _ = fs::remove_file(dest);
        return Err("The downloaded file was too small to be a PC Care release.".to_string());
    }
    if asset.size > 0 && downloaded != asset.size {
        let _ = fs::remove_file(dest);
        return Err("The downloaded file size did not match GitHub.".to_string());
    }
    Ok(hex_sha256(&hasher.finalize()))
}

fn unblock_file(path: &Path) {
    let _ = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            "Unblock-File -LiteralPath $args[0]",
            &path.to_string_lossy(),
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

fn write_helper(path: &Path, body: &str) -> Result<(), String> {
    fs::write(path, body).map_err(|e| format!("Could not write the update helper: {e}"))
}

fn ps_single(path: &Path) -> String {
    path.to_string_lossy().replace('\'', "''")
}

fn spawn_helper(script: &Path) -> Result<(), String> {
    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &script.to_string_lossy(),
        ])
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn()
        .map_err(|e| format!("Could not start the installer: {e}"))?;
    Ok(())
}

fn start_setup_helper(setup: &Path, relaunch: &Path) -> Result<(), String> {
    let dir = update_dir()?;
    let script = dir.join("install-setup.ps1");
    let body = format!(
        "$ErrorActionPreference = 'Stop'\r\n\
         $pidToWait = {pid}\r\n\
         $setup = '{setup}'\r\n\
         $exe = '{exe}'\r\n\
         while (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue) {{ Start-Sleep -Milliseconds 200 }}\r\n\
         Start-Sleep -Milliseconds 500\r\n\
         $p = Start-Process -FilePath $setup -ArgumentList '/S' -Wait -PassThru\r\n\
         if ($p.ExitCode -eq 0 -and (Test-Path -LiteralPath $exe)) {{ Start-Process -FilePath $exe }}\r\n",
        pid = std::process::id(),
        setup = ps_single(setup),
        exe = ps_single(relaunch),
    );
    write_helper(&script, &body)?;
    spawn_helper(&script)
}

fn start_portable_helper(zip: &Path, current_exe: &Path) -> Result<(), String> {
    let dir = update_dir()?;
    let extract = dir.join("portable");
    let script = dir.join("install-portable.ps1");
    let body = format!(
        "$ErrorActionPreference = 'Stop'\r\n\
         $pidToWait = {pid}\r\n\
         $zip = '{zip}'\r\n\
         $extract = '{extract}'\r\n\
         $exe = '{exe}'\r\n\
         while (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue) {{ Start-Sleep -Milliseconds 200 }}\r\n\
         Start-Sleep -Milliseconds 500\r\n\
         if (Test-Path -LiteralPath $extract) {{ Remove-Item -LiteralPath $extract -Recurse -Force }}\r\n\
         New-Item -ItemType Directory -Path $extract -Force | Out-Null\r\n\
         Expand-Archive -LiteralPath $zip -DestinationPath $extract -Force\r\n\
         $found = Get-ChildItem -LiteralPath $extract -Filter 'PC Care.exe' -Recurse | Select-Object -First 1\r\n\
         if (-not $found) {{ throw 'The portable zip did not contain PC Care.exe.' }}\r\n\
         Copy-Item -LiteralPath $found.FullName -Destination $exe -Force\r\n\
         $icon = Get-ChildItem -LiteralPath $found.DirectoryName -Filter 'icon.ico' | Select-Object -First 1\r\n\
         if ($icon) {{ Copy-Item -LiteralPath $icon.FullName -Destination (Join-Path (Split-Path -Parent $exe) 'icon.ico') -Force }}\r\n\
         Start-Process -FilePath $exe\r\n",
        pid = std::process::id(),
        zip = ps_single(zip),
        extract = ps_single(&extract),
        exe = ps_single(current_exe),
    );
    write_helper(&script, &body)?;
    spawn_helper(&script)
}

pub async fn install_latest_release(
    app: AppHandle,
    current_version: &str,
) -> Result<AppInstallResult, String> {
    emit_progress(&app, "Checking GitHub for a newer PC Care", 1);
    let release = github::fetch_latest_release().await?;
    if !github::version_is_newer(&release.latest_version, current_version) {
        return Ok(AppInstallResult {
            started: false,
            message: format!(
                "PC Care {} is up to date.",
                current_version.trim().trim_start_matches(['v', 'V'])
            ),
        });
    }

    let exe = current_exe()?;
    let kind = install_kind(&exe);
    if matches!(kind, InstallKind::LocalBuild) {
        return Ok(AppInstallResult {
            started: false,
            message: format!(
                "PC Care {} is available. This copy is a local build, so it was not replaced.",
                release.latest_version
            ),
        });
    }

    let client = download_client()?;
    let dir = update_dir()?;
    match kind {
        InstallKind::Setup => {
            let asset = release.setup.ok_or_else(|| {
                "GitHub's latest release does not include a PC Care installer.".to_string()
            })?;
            let expected = expected_hash(&client, &asset, release.setup_hash_url.as_deref()).await?;
            let dest = dir.join(&asset.name);
            let actual = download_asset(&app, &client, &asset, &dest).await?;
            if actual != expected {
                let _ = fs::remove_file(&dest);
                return Err("The downloaded installer did not match its SHA-256 checksum.".to_string());
            }
            emit_progress(&app, "Starting the installer", 92);
            unblock_file(&dest);
            let relaunch = installed_dir()
                .unwrap_or_else(|| {
                    exe.parent()
                        .unwrap_or_else(|| Path::new(r"C:\Program Files\PC Care"))
                        .to_path_buf()
                })
                .join("PC Care.exe");
            start_setup_helper(&dest, &relaunch)?;
        }
        InstallKind::Portable => {
            if let Some(asset) = release.portable {
                let expected =
                    expected_hash(&client, &asset, release.portable_hash_url.as_deref()).await?;
                let dest = dir.join(&asset.name);
                let actual = download_asset(&app, &client, &asset, &dest).await?;
                if actual != expected {
                    let _ = fs::remove_file(&dest);
                    return Err("The downloaded zip did not match its SHA-256 checksum.".to_string());
                }
                emit_progress(&app, "Replacing this portable copy", 92);
                start_portable_helper(&dest, &exe)?;
            } else {
                let asset = release.setup.ok_or_else(|| {
                    "GitHub's latest release does not include a PC Care download.".to_string()
                })?;
                let expected =
                    expected_hash(&client, &asset, release.setup_hash_url.as_deref()).await?;
                let dest = dir.join(&asset.name);
                let actual = download_asset(&app, &client, &asset, &dest).await?;
                if actual != expected {
                    let _ = fs::remove_file(&dest);
                    return Err(
                        "The downloaded installer did not match its SHA-256 checksum.".to_string()
                    );
                }
                emit_progress(&app, "Starting the installer", 92);
                unblock_file(&dest);
                let relaunch = PathBuf::from(
                    std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into()),
                )
                .join("PC Care")
                .join("PC Care.exe");
                start_setup_helper(&dest, &relaunch)?;
            }
        }
        InstallKind::LocalBuild => unreachable!(),
    }

    emit_progress(&app, "PC Care will close so the update can finish", 98);
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        handle.exit(0);
    });
    let _ = config::append_log(&format!(
        "App update: installing PC Care {}.",
        release.latest_version
    ));
    Ok(AppInstallResult {
        started: true,
        message: format!(
            "Installing PC Care {}. The app will close and open again when it is done.",
            release.latest_version
        ),
    })
}
