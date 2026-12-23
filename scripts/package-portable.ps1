#Requires -Version 5.1
<#
.SYNOPSIS
  Stage a portable PC Care folder and zip it under release\.

.DESCRIPTION
  Expects src-tauri\target\release\pc-care.exe (run cargo build --release first,
  or use build.bat). Writes a local zip only. Does not copy to a website or server.
#>
param(
    [string]$ProjectRoot = ""
)

$ErrorActionPreference = "Stop"

function Get-AppVersion {
    param([string]$Root)
    $cargoToml = Join-Path $Root "src-tauri\Cargo.toml"
    $text = Get-Content -LiteralPath $cargoToml -Raw -ErrorAction Stop
    if ($text -match '(?m)^\s*version\s*=\s*"([^"]+)"') {
        return $Matches[1].Trim()
    }
    return "0.0.0"
}

if (-not $ProjectRoot) {
    $ProjectRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
} else {
    $ProjectRoot = (Resolve-Path -LiteralPath $ProjectRoot).Path
}

$version = Get-AppVersion $ProjectRoot
$releaseDir = Join-Path $ProjectRoot "release"
$folderName = "PC-Care_${version}_x64-portable"
$stageRoot = Join-Path $releaseDir $folderName
$zipPath = Join-Path $releaseDir "$folderName.zip"
$product = "PC Care"

$cargoExe = Join-Path $ProjectRoot "src-tauri\target\release\pc-care.exe"
$namedExe = Join-Path $ProjectRoot "src-tauri\target\release\PC Care.exe"
$sourceExe = $null
if (Test-Path -LiteralPath $cargoExe) {
    $sourceExe = $cargoExe
} elseif (Test-Path -LiteralPath $namedExe) {
    $sourceExe = $namedExe
} else {
    throw "Release exe missing. Run build.bat first."
}

New-Item -ItemType Directory -Path $releaseDir -Force | Out-Null
if (Test-Path -LiteralPath $stageRoot) {
    Remove-Item -LiteralPath $stageRoot -Recurse -Force
}
New-Item -ItemType Directory -Path $stageRoot -Force | Out-Null

Copy-Item -LiteralPath $sourceExe -Destination (Join-Path $stageRoot "$product.exe") -Force

$icon = Join-Path $ProjectRoot "src-tauri\icons\icon.ico"
if (Test-Path -LiteralPath $icon) {
    Copy-Item -LiteralPath $icon -Destination (Join-Path $stageRoot "icon.ico") -Force
}

$readmePath = Join-Path $stageRoot "README-PORTABLE.txt"
@"
$product $version - portable Windows build
================================================

What this is
------------
Extract-and-run PC Care. No installer.

Requirements
------------
- Windows 10/11, 64-bit
- Microsoft Edge WebView2 Runtime (already on most Windows 10/11 PCs)

How to run
----------
1. Unzip this folder anywhere.
2. Double-click "$product.exe".
3. If Windows SmartScreen warns, choose More info -> Run anyway.

Notes
-----
- Settings: %APPDATA%\pc-care\
- Built as a portable zip; not a signed installer
- This package was built locally and was not uploaded anywhere
"@ | Set-Content -LiteralPath $readmePath -Encoding UTF8

if (Test-Path -LiteralPath $zipPath) {
    Remove-Item -LiteralPath $zipPath -Force
}

Write-Host "Creating zip..."
Push-Location $releaseDir
try {
    & tar.exe -a -cf $zipPath -C $releaseDir $folderName
    if ($LASTEXITCODE -ne 0) {
        throw "tar failed with exit $LASTEXITCODE"
    }
} finally {
    Pop-Location
}

$zipItem = Get-Item -LiteralPath $zipPath
$sha = [System.BitConverter]::ToString(
    [System.Security.Cryptography.SHA256]::Create().ComputeHash(
        [System.IO.File]::ReadAllBytes($zipPath)
    )
).Replace("-", "").ToLowerInvariant()
Set-Content -LiteralPath "$zipPath.sha256" -Value "$sha  $($zipItem.Name)`n" -Encoding ASCII -NoNewline

if ($env:PCCARE_KEEP_PORTABLE_STAGE -ne "1") {
    Remove-Item -LiteralPath $stageRoot -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host ""
Write-Host "Portable ZIP ready:"
Write-Host "  $($zipItem.FullName)"
Write-Host "  $([math]::Round($zipItem.Length / 1MB, 1)) MB"
exit 0
