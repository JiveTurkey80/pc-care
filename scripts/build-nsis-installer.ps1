#Requires -Version 5.1
<#
.SYNOPSIS
  Build the NSIS installer from a staged portable folder.

.DESCRIPTION
  Local installer only. Does not upload to a server or website.
#>
param(
    [string]$ProjectRoot = "",
    [string]$StageDir = ""
)

$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot "nsis-tools.ps1")

function Get-PackageVersion {
    param([string]$Root)
    $cargo = Join-Path $Root "src-tauri\Cargo.toml"
    $text = Get-Content -LiteralPath $cargo -Raw
    if ($text -match '(?m)^\s*version\s*=\s*"([^"]+)"') { return $Matches[1] }
    return "0.0.0"
}

if (-not $ProjectRoot) {
    $ProjectRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
} else {
    $ProjectRoot = (Resolve-Path -LiteralPath $ProjectRoot).Path
}

$version = Get-PackageVersion $ProjectRoot
$releaseDir = Join-Path $ProjectRoot "release"
$folderName = "PC-Care_${version}_x64-portable"
$defaultStage = Join-Path $releaseDir $folderName
$outFile = Join-Path $releaseDir "PC Care Setup $version.exe"
$nsi = Join-Path $ProjectRoot "installer\pc-care.nsi"

$makensis = Get-MakensisPath
if (-not $makensis) {
    Write-Error "makensis.exe not found. Install NSIS from https://nsis.sourceforge.io/ and re-run build.bat."
    exit 1
}

if (-not $StageDir) {
    if (Test-Path -LiteralPath $defaultStage) {
        $StageDir = $defaultStage
    } else {
        $env:PCCARE_KEEP_PORTABLE_STAGE = "1"
        & (Join-Path $PSScriptRoot "package-portable.ps1") -ProjectRoot $ProjectRoot
        if ($LASTEXITCODE -ne 0) {
            throw "Could not stage portable files for the installer."
        }
        $StageDir = $defaultStage
    }
}

if (-not (Test-Path -LiteralPath (Join-Path $StageDir "PC Care.exe"))) {
    throw "Staged PC Care.exe missing: $StageDir"
}

New-Item -ItemType Directory -Path $releaseDir -Force | Out-Null
if (Test-Path -LiteralPath $outFile) {
    Remove-Item -LiteralPath $outFile -Force
}

Write-Host "makensis: $makensis"
& $makensis `
    "/DPRODUCT_VERSION=$version" `
    "/DSTAGE_DIR=$StageDir" `
    "/DOUT_FILE=$outFile" `
    $nsi
if ($LASTEXITCODE -ne 0) {
    throw "makensis failed with exit $LASTEXITCODE"
}
if (-not (Test-Path -LiteralPath $outFile)) {
    throw "Installer missing after makensis: $outFile"
}

$item = Get-Item -LiteralPath $outFile
Write-Host ""
Write-Host "Installer ready:"
Write-Host "  $($item.FullName)"
Write-Host "  $([math]::Round($item.Length / 1MB, 1)) MB"
exit 0
