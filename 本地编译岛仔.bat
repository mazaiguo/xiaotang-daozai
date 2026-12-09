@echo off
rem Local build helper for Daozai. Double-click or run from a terminal.
rem Usage: (no args)  release build, same features as the shipped exe
rem        debug      debug build, much faster, for local testing
setlocal
cd /d "%~dp0"

set "CARGO_ARGS=--locked --release"
set "OUT_DIR=release"
if /i "%~1"=="debug" (
    set "CARGO_ARGS=--locked"
    set "OUT_DIR=debug"
)
echo Building daozai (%OUT_DIR%) ...

rem Reuse the wireless battery helper from a previous package.ps1 run, if present.
if exist "target\halo-battery\dist\daozai-halo.exe" set "DAOZAI_BUNDLED_HALO=%~dp0target\halo-battery\dist\daozai-halo.exe"
if defined DAOZAI_BUNDLED_HALO echo Halo battery helper bundled.

cargo build %CARGO_ARGS% --features sdk-js,sdk-material --bin daozai --bin daozai-codex-adapter --target x86_64-pc-windows-msvc
if errorlevel 1 (
    echo.
    echo Build FAILED.
    pause
    exit /b 1
)

echo.
echo Build OK:
echo   target\x86_64-pc-windows-msvc\%OUT_DIR%\daozai.exe
pause
endlocal
