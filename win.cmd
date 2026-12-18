@echo off
setlocal
rem Windows-side build/run. Source stays in WSL; target goes to %TEMP%\sm_hub_build.
rem Usage: win.cmd                     (cargo run -p sm_hub)
rem        win.cmd build
rem        win.cmd <any cargo args>
pushd "%~dp0" >nul
set "CARGO_TARGET_DIR=%TEMP%\sm_hub_build"
rem GPUI on Windows needs the MSVC toolchain (DirectWrite/D3D11 + Windows SDK).
set "RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-msvc"
if "%~1"=="" (
  cargo run -p sm_hub
) else if /I "%~1"=="run" (
  cargo run -p sm_hub -- %2 %3 %4 %5 %6 %7 %8 %9
) else if /I "%~1"=="build" (
  cargo build -p sm_hub
) else if /I "%~1"=="test" (
  cargo test -p sm_hub
) else (
  cargo %*
)
set "RC=%ERRORLEVEL%"
popd
exit /b %RC%
