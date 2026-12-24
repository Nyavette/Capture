@echo off
setlocal
cd /d "%~dp0..\.." || exit /b 1
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
set "BUILD_TARGET=%CD%\build-cache"

if /I "%~1"=="--stage" goto compile
tasklist /FI "IMAGENAME eq Capture.exe" 2>nul | find /I "Capture.exe" >nul
if not errorlevel 1 (
    echo Capture.exe is still running. Close Capture from the tray or Task Manager, then run build.bat again.
    pause
    exit /b 1
)

:compile
cargo build --manifest-path app\Cargo.toml --locked --release --target-dir "%BUILD_TARGET%"
if errorlevel 1 (
    echo Build failed!
    pause
    exit /b 1
)
if /I "%~1"=="--stage" exit /b 0
copy /Y "%BUILD_TARGET%\release\capture.exe" "Capture.exe" >nul
if errorlevel 1 (
    echo Copy failed! Close Capture.exe and run build.bat again.
    pause
    exit /b 1
)
echo Build OK: %CD%\Capture.exe
pause
