@echo off
setlocal EnableExtensions EnableDelayedExpansion
cd /d "%~dp0"
rem Usage:
rem   build.bat                 - cargo --release, portable ZIP, NSIS installer
rem   build.bat package         - portable ZIP only (existing release exe)
rem   build.bat skippackage     - release binary only
rem   build.bat skipinstaller   - release + portable ZIP (no NSIS)
rem
rem Output under release\:
rem   PC-Care_<ver>_x64-portable.zip
rem   PC Care Setup <ver>.exe   (needs NSIS / makensis)
rem
rem This build stays on this PC. It does not upload to a server or website.

if exist "%USERPROFILE%\.cargo\bin\cargo.exe" (
    set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
)

set "DO_COMPILE=1"
set "DO_PACKAGE=1"
set "DO_INSTALLER=1"
if /i "%~1"=="package" set "DO_COMPILE=0"
if /i "%~1"=="skippackage" (
    set "DO_PACKAGE=0"
    set "DO_INSTALLER=0"
)
if /i "%~1"=="skipinstaller" set "DO_INSTALLER=0"

echo Stopping stale PC Care instances...
echo ##PROGRESS kind=build pct=5 label=Stopping stale processes
powershell -NoProfile -ExecutionPolicy Bypass -Command "foreach ($name in @('pc-care','PC Care')) { Get-Process -Name $name -ErrorAction SilentlyContinue | ForEach-Object { try { Stop-Process -Id $_.Id -Force -ErrorAction Stop; Write-Output ('Stopped ' + $name + ' PID ' + $_.Id); } catch { Write-Output ('Could not stop ' + $name + ' PID ' + $_.Id + ': ' + $_.Exception.Message); } } }"
ping -n 2 127.0.0.1 >nul

if "%DO_COMPILE%"=="1" (
    echo Building release binary...
    echo ##PROGRESS kind=build pct=35 label=cargo build --release
    call cargo build --release --manifest-path src-tauri\Cargo.toml
    set "BUILD_EXIT=!errorlevel!"
    if !BUILD_EXIT! neq 0 goto build_failed
    if not exist "%~dp0src-tauri\target\release\pc-care.exe" (
        echo Release exe missing after cargo build.
        goto build_failed
    )
    copy /y "%~dp0src-tauri\target\release\pc-care.exe" "%~dp0src-tauri\target\release\PC Care.exe" >nul
    if errorlevel 1 (
        echo Could not copy release exe to PC Care.exe.
        goto build_failed
    )
) else (
    echo Skipping compile.
    if not exist "%~dp0src-tauri\target\release\pc-care.exe" if not exist "%~dp0src-tauri\target\release\PC Care.exe" (
        echo Release exe missing. Run build.bat without arguments first.
        goto build_failed
    )
)

if "%DO_PACKAGE%"=="1" (
    echo Packaging portable ZIP...
    echo ##PROGRESS kind=build pct=70 label=Packaging portable ZIP
    rem Keep staged folder so NSIS can pack the same payload.
    set "PCCARE_KEEP_PORTABLE_STAGE=1"
    powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\package-portable.ps1" -ProjectRoot "%~dp0."
    set "BUILD_EXIT=!errorlevel!"
    if !BUILD_EXIT! neq 0 goto build_failed
) else (
    echo Skipping portable ZIP.
)

if "%DO_INSTALLER%"=="1" (
    echo Building NSIS installer...
    echo ##PROGRESS kind=build pct=88 label=Building NSIS installer
    powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\build-nsis-installer.ps1" -ProjectRoot "%~dp0."
    set "BUILD_EXIT=!errorlevel!"
    if !BUILD_EXIT! neq 0 goto build_failed
) else (
    echo Skipping NSIS installer.
)

echo ##PROGRESS kind=build pct=100 label=Build complete
echo Local packages are under release\. Nothing was uploaded.
set "BUILD_EXIT=0"
goto build_done

:build_failed
set "BUILD_EXIT=1"

:build_done
echo.
echo Build command exited with code !BUILD_EXIT!.
if !BUILD_EXIT! equ 0 (
    powershell -NoProfile -Command "$p = New-Object Media.SoundPlayer 'C:\Windows\Media\Windows Ding.wav'; $p.PlaySync()"
) else (
    powershell -NoProfile -Command "$p = New-Object Media.SoundPlayer 'C:\Windows\Media\Windows Critical Stop.wav'; 1..3 | ForEach-Object { $p.PlaySync(); Start-Sleep -Milliseconds 200 }"
)
if !BUILD_EXIT! neq 0 if not defined PCCARE_NONINTERACTIVE pause
exit /b !BUILD_EXIT!
