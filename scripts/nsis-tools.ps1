#Requires -Version 5.1
<#
  Find makensis.exe for local PC Care installer builds.
#>

function Get-MakensisPath {
    $candidates = @(
        $env:NSIS_HOME,
        "C:\Program Files\NSIS",
        "C:\Program Files (x86)\NSIS",
        (Join-Path $env:LOCALAPPDATA "Programs\NSIS"),
        (Join-Path $env:USERPROFILE "scoop\apps\nsis\current"),
        "C:\ProgramData\chocolatey\lib\nsis\tools"
    ) | Where-Object { $_ }

    foreach ($c in $candidates) {
        if (-not $c) { continue }
        if ($c -like "*.exe" -and (Test-Path -LiteralPath $c)) {
            return (Resolve-Path -LiteralPath $c).Path
        }
        $exe = Join-Path $c "makensis.exe"
        if (Test-Path -LiteralPath $exe) {
            return (Resolve-Path -LiteralPath $exe).Path
        }
    }

    foreach ($regRoot in @("HKLM:\SOFTWARE\NSIS", "HKLM:\SOFTWARE\WOW6432Node\NSIS")) {
        try {
            $props = Get-ItemProperty -LiteralPath $regRoot -ErrorAction Stop
            foreach ($key in @("", "BinPath", "InstallDir", "Path")) {
                $dir = [string]($props.$key).Trim()
                if ($dir -eq "") { continue }
                $exe = Join-Path $dir "makensis.exe"
                if (Test-Path -LiteralPath $exe) {
                    return (Resolve-Path -LiteralPath $exe).Path
                }
            }
        } catch {
        }
    }

    $cmd = Get-Command makensis.exe -ErrorAction SilentlyContinue
    if ($cmd -and $cmd.Source) {
        return $cmd.Source
    }

    return $null
}
