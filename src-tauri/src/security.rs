//! Windows security status: Defender, Firewall, and BitLocker.
use crate::config::{append_log, run_powershell, CREATE_NO_WINDOW};
use serde::{Deserialize, Serialize};
use std::os::windows::process::CommandExt;
use std::process::Command;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DefenderStatus {
    pub available: bool,
    pub realtime_enabled: bool,
    pub signature_updated: Option<String>,
    pub last_quick_scan: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FirewallProfile {
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BitLockerVolume {
    pub mount: String,
    pub protected: bool,
    pub percent: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SecurityStatus {
    pub defender: DefenderStatus,
    pub firewall: Vec<FirewallProfile>,
    pub bitlocker_available: bool,
    pub bitlocker_checked: bool,
    pub bitlocker: Vec<BitLockerVolume>,
    pub checked_at: String,
}

const SECURITY_SCRIPT: &str = r#"
$defender = [PSCustomObject]@{ available = $false; realtime_enabled = $false; signature_updated = $null; last_quick_scan = $null }
try {
  $m = Get-MpComputerStatus -ErrorAction Stop
  $defender = [PSCustomObject]@{
    available = $true
    realtime_enabled = [bool]($m.AntivirusEnabled -and $m.RealTimeProtectionEnabled)
    signature_updated = if ($m.AntivirusSignatureLastUpdated -and $m.AntivirusSignatureLastUpdated.Year -gt 2000) { $m.AntivirusSignatureLastUpdated.ToString('yyyy-MM-dd HH:mm') } else { $null }
    last_quick_scan = if ($m.QuickScanEndTime -and $m.QuickScanEndTime.Year -gt 2000) { $m.QuickScanEndTime.ToString('yyyy-MM-dd HH:mm') } else { $null }
  }
} catch {}

$firewall = @(Get-NetFirewallProfile -ErrorAction SilentlyContinue | ForEach-Object {
  [PSCustomObject]@{ name = [string]$_.Name; enabled = ([string]$_.Enabled -eq 'True') }
})

$bitlockerAvailable = [bool](Get-Command Get-BitLockerVolume -ErrorAction SilentlyContinue)
$bitlockerChecked = $false
$bitlocker = @()
if ($bitlockerAvailable) {
  try {
    $bitlocker = @(Get-BitLockerVolume -ErrorAction Stop | ForEach-Object {
      [PSCustomObject]@{
        mount = [string]$_.MountPoint
        protected = ([string]$_.ProtectionStatus -eq 'On')
        percent = [double]$_.EncryptionPercentage
      }
    })
    $bitlockerChecked = $true
  } catch {}
}

[PSCustomObject]@{
  defender = $defender
  firewall = $firewall
  bitlocker_available = $bitlockerAvailable
  bitlocker_checked = $bitlockerChecked
  bitlocker = $bitlocker
  checked_at = (Get-Date).ToString('yyyy-MM-dd HH:mm')
} | ConvertTo-Json -Depth 5 -Compress
"#;

pub fn get_security_status() -> Result<SecurityStatus, String> {
    let raw = run_powershell(SECURITY_SCRIPT)?;
    serde_json::from_str(&raw).map_err(|e| format!("Could not read security status: {}", e))
}

pub fn start_quick_scan() -> Result<String, String> {
    std::thread::spawn(|| {
        match run_powershell("Start-MpScan -ScanType QuickScan") {
            Ok(_) => append_log("Defender quick scan finished."),
            Err(e) => append_log(&format!("Defender quick scan failed: {}", e)),
        }
    });
    append_log("Defender quick scan started.");
    Ok("Quick scan started. Check back here when it finishes.".to_string())
}

pub fn open_windows_security() -> Result<(), String> {
    Command::new("explorer.exe")
        .arg("windowsdefender:")
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open Windows Security: {}", e))
}
