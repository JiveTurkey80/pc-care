@echo off
setlocal EnableExtensions EnableDelayedExpansion
cd /d "%~dp0"
rem Usage:
rem   compile.bat           - live reload: UI edits refresh, Rust edits rebuild
rem   compile.bat build     - cargo build only (no launch)
rem   compile.bat run       - launch existing debug exe (build if missing)
rem   compile.bat release   - cargo build --release, then launch
rem   compile.bat elevated  - same as default, after a UAC prompt
rem
rem PC Care asks for Administrator when it starts. Live reload and launch
rem need this window to be elevated, because Windows will not start an
rem admin exe from a normal compile.bat. compile.bat asks for UAC itself.
rem Keep this window open while live reload is running.
rem This script never uploads to a server or website.

if /i "%~1"=="--elevated" shift

if exist "%USERPROFILE%\.cargo\bin\cargo.exe" (
    set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
)

set "PCCARE_BUILD_ONLY="
set "PCCARE_RUN_ONLY="
set "PCCARE_RELEASE="
set "PCCARE_MODE_ARGS="

:parse_args
if "%~1"=="" goto args_done
if /i "%~1"=="build" (
    set "PCCARE_BUILD_ONLY=1"
    set "PCCARE_MODE_ARGS=build"
    shift
    goto parse_args
)
if /i "%~1"=="run" (
    set "PCCARE_RUN_ONLY=1"
    set "PCCARE_MODE_ARGS=run"
    shift
    goto parse_args
)
if /i "%~1"=="release" (
    set "PCCARE_RELEASE=1"
    set "PCCARE_MODE_ARGS=release"
    shift
    goto parse_args
)
if /i "%~1"=="elevated" (
    shift
    goto parse_args
)
shift
goto parse_args

:args_done

if not defined PCCARE_BUILD_ONLY (
    fltmc >nul 2>&1
    if !errorlevel! neq 0 (
        echo.
        echo PC Care needs Administrator. Approve UAC to continue.
        echo If you chose Yes, continue in the elevated window that opened.
        echo If you chose No, run compile.bat again.
        if defined PCCARE_MODE_ARGS (
            powershell -NoProfile -ExecutionPolicy Bypass -Command "try { Start-Process -FilePath '%~f0' -ArgumentList '--elevated','%PCCARE_MODE_ARGS%' -WorkingDirectory '%~dp0' -Verb RunAs; exit 0 } catch { Write-Host $_.Exception.Message; exit 1 }"
        ) else (
            powershell -NoProfile -ExecutionPolicy Bypass -Command "try { Start-Process -FilePath '%~f0' -ArgumentList '--elevated' -WorkingDirectory '%~dp0' -Verb RunAs; exit 0 } catch { Write-Host $_.Exception.Message; exit 1 }"
        )
        set "BUILD_EXIT=!errorlevel!"
        if !BUILD_EXIT! neq 0 (
            echo Elevation failed or UAC was declined.
            goto build_failed
        )
        exit /b 0
    )
    echo Running elevated.
)

call :resolve_exes
if errorlevel 1 goto build_failed

call :kill_pc_care
if errorlevel 1 goto build_failed

set "PCCARE_CARGO_BUILD=cargo build --manifest-path src-tauri\Cargo.toml"
if defined PCCARE_RELEASE set "PCCARE_CARGO_BUILD=cargo build --release --manifest-path src-tauri\Cargo.toml"

if defined PCCARE_BUILD_ONLY goto do_build_only
if defined PCCARE_RUN_ONLY goto do_run
if defined PCCARE_RELEASE goto do_release

call :do_dev
if !BUILD_EXIT! neq 0 goto build_failed
goto build_done

:do_release
call :do_cargo_build
if !BUILD_EXIT! neq 0 goto build_failed
call :publish_product_exe
if !BUILD_EXIT! neq 0 goto build_failed
call :launch_app
if !BUILD_EXIT! neq 0 goto build_failed
goto build_done

:do_build_only
echo Build-only mode: compiling ^(no launch^)...
call :do_cargo_build
if !BUILD_EXIT! neq 0 goto build_failed
call :publish_product_exe
if !BUILD_EXIT! neq 0 goto build_failed
echo.
echo Build succeeded: !EXE!
goto build_done

:do_run
if not exist "!EXE_CARGO!" (
    echo Exe missing - building first...
    call :do_cargo_build
    if !BUILD_EXIT! neq 0 goto build_failed
)
call :publish_product_exe
if !BUILD_EXIT! neq 0 goto build_failed
call :launch_app
if !BUILD_EXIT! neq 0 goto build_failed
goto build_done

:do_dev
echo.
echo Live reload mode.
echo Edit HTML, CSS, or JS under src\ and the window updates.
echo Rust changes rebuild and restart PC Care.
echo Keep this window open. Close it or press Ctrl+C to stop.
echo.
call :ensure_tauri_cli
if errorlevel 1 (
    set "BUILD_EXIT=1"
    exit /b 1
)
call npx --no-install tauri dev
set "BUILD_EXIT=!errorlevel!"
exit /b !BUILD_EXIT!

:ensure_tauri_cli
where npm >nul 2>&1
if errorlevel 1 (
    echo npm is required for live reload. Install Node.js, then run compile.bat again.
    exit /b 1
)
if exist "%~dp0node_modules\@tauri-apps\cli\tauri.js" exit /b 0
if exist "%~dp0node_modules\.bin\tauri.cmd" exit /b 0
echo Installing Tauri CLI for live reload...
call npm install
if errorlevel 1 (
    echo Could not install the Tauri CLI.
    exit /b 1
)
exit /b 0

:kill_pc_care
echo Stopping running PC Care...
call :pc_care_running
if errorlevel 1 (
    echo No running PC Care process.
    exit /b 0
)

taskkill /F /IM pc-care.exe /T >nul 2>&1
taskkill /F /IM "PC Care.exe" /T >nul 2>&1
ping -n 2 127.0.0.1 >nul

call :pc_care_running
if errorlevel 1 (
    echo Stopped PC Care.
    exit /b 0
)

fltmc >nul 2>&1
if !errorlevel! neq 0 (
    echo PC Care is running as Administrator. Approve UAC to close it.
    powershell -NoProfile -ExecutionPolicy Bypass -Command "try { Start-Process -FilePath \"$env:SystemRoot\System32\cmd.exe\" -Verb RunAs -Wait -ArgumentList '/c','taskkill /F /IM pc-care.exe /T & taskkill /F /IM \"PC Care.exe\" /T'; exit 0 } catch { Write-Host $_.Exception.Message; exit 1 }"
    if errorlevel 1 (
        echo Could not get Administrator permission to close PC Care.
        exit /b 1
    )
    ping -n 2 127.0.0.1 >nul
)

call :pc_care_running
if errorlevel 1 (
    echo Stopped PC Care.
    exit /b 0
)

echo Could not close PC Care. Close it from the tray, then run compile.bat again.
exit /b 1

:pc_care_running
tasklist /FI "IMAGENAME eq pc-care.exe" | find /I "pc-care.exe" >nul
if not errorlevel 1 exit /b 0
tasklist /FI "IMAGENAME eq PC Care.exe" | find /I "PC Care.exe" >nul
if not errorlevel 1 exit /b 0
exit /b 1

:resolve_exes
set "EXE_CARGO_DEBUG=%~dp0src-tauri\target\debug\pc-care.exe"
set "EXE_CARGO_RELEASE=%~dp0src-tauri\target\release\pc-care.exe"
set "EXE_DEBUG=%~dp0src-tauri\target\debug\PC Care.exe"
set "EXE_RELEASE=%~dp0src-tauri\target\release\PC Care.exe"
if defined PCCARE_RELEASE (
    set "EXE_CARGO=!EXE_CARGO_RELEASE!"
    set "EXE=!EXE_RELEASE!"
) else (
    set "EXE_CARGO=!EXE_CARGO_DEBUG!"
    set "EXE=!EXE_DEBUG!"
)
exit /b 0

:launch_app
echo.
echo Launching: !EXE!
if not exist "!EXE!" (
    echo Launch exe missing: !EXE!
    set "BUILD_EXIT=1"
    exit /b 1
)
start "PC Care" /D "%~dp0" "!EXE!"
if errorlevel 1 (
    echo Could not start PC Care.
    set "BUILD_EXIT=1"
    exit /b 1
)
echo PC Care is running. Close the window or use the tray icon to quit.
echo You can close this compile window anytime.
set "BUILD_EXIT=0"
exit /b 0

:publish_product_exe
if not exist "!EXE_CARGO!" (
    echo Built binary missing: !EXE_CARGO!
    set "BUILD_EXIT=1"
    exit /b 1
)
copy /y "!EXE_CARGO!" "!EXE!" >nul
if errorlevel 1 (
    echo.
    echo Could not update launch exe: !EXE!
    echo Close every PC Care window/tray icon, then run compile.bat again.
    set "BUILD_EXIT=1"
    exit /b 1
)
if not exist "!EXE!" (
    echo Could not copy to: !EXE!
    set "BUILD_EXIT=1"
    exit /b 1
)
for %%A in ("!EXE_CARGO!") do set "CARGO_SIZE=%%~zA"
for %%A in ("!EXE!") do set "LAUNCH_SIZE=%%~zA"
if not "!CARGO_SIZE!"=="!LAUNCH_SIZE!" (
    echo Launch exe size mismatch after copy ^(!LAUNCH_SIZE! vs !CARGO_SIZE!^).
    echo Close PC Care and rebuild so the new binary is what actually launches.
    set "BUILD_EXIT=1"
    exit /b 1
)
set "BUILD_EXIT=0"
exit /b 0

:do_cargo_build
echo.
echo Running: !PCCARE_CARGO_BUILD!
call !PCCARE_CARGO_BUILD!
set "BUILD_EXIT=!errorlevel!"
if !BUILD_EXIT! equ 0 exit /b 0
echo.
echo Build failed ^(exit !BUILD_EXIT!^). Cleaning stale PC Care objects and retrying once...
call cargo clean -p pc-care --manifest-path src-tauri\Cargo.toml
call !PCCARE_CARGO_BUILD!
set "BUILD_EXIT=!errorlevel!"
exit /b !BUILD_EXIT!

:build_failed
set "BUILD_EXIT=1"

:build_done
echo.
echo Compile command exited with code !BUILD_EXIT!.
if !BUILD_EXIT! equ 0 (
    powershell -NoProfile -Command "$p = New-Object Media.SoundPlayer 'C:\Windows\Media\Windows Ding.wav'; $p.PlaySync()"
) else (
    powershell -NoProfile -Command "$p = New-Object Media.SoundPlayer 'C:\Windows\Media\Windows Critical Stop.wav'; 1..3 | ForEach-Object { $p.PlaySync(); Start-Sleep -Milliseconds 200 }"
)
if !BUILD_EXIT! neq 0 pause
exit /b !BUILD_EXIT!
