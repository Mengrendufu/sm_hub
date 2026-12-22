# Windows-side build/run. Source stays in WSL; target goes to %TEMP%\sm_hub_build.
# Usage: .\win.ps1                      (cargo run -p sm_hub, debug)
#        .\win.ps1 release              (cargo run -p sm_hub --release)
#        .\win.ps1 build [release]
#        .\win.ps1 test [release]
#        .\win.ps1 <any cargo args>      (e.g. .\win.ps1 check -p sm_hub)
$ErrorActionPreference = "Stop"
Set-Location -LiteralPath $PSScriptRoot
$env:CARGO_TARGET_DIR = Join-Path $env:TEMP "sm_hub_build"
# GPUI on Windows needs the MSVC toolchain (DirectWrite/D3D11 + Windows SDK).
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-msvc"
$argv = @($args)
$action = if ($argv.Count -gt 0) { $argv[0].ToLowerInvariant() } else { "run" }
$rest = @()
if ($argv.Count -gt 1) { $rest = @($argv[1..($argv.Count - 1)]) }
# `release` (or `--release`) as the first option selects a release build;
# otherwise cargo defaults to debug.
$profile = @()
if ($rest.Count -gt 0 -and $rest[0] -in @("release", "--release")) {
  $profile = @("--release")
  $rest = @()
  if ($argv.Count -gt 2) { $rest = @($argv[2..($argv.Count - 1)]) }
}
switch ($action) {
  "run"            { & cargo run -p sm_hub @profile -- @rest }
  "build"          { & cargo build -p sm_hub @profile @rest }
  "test"           { & cargo test -p sm_hub @profile @rest }
  { $_ -in @("release", "--release") } { & cargo run -p sm_hub --release -- @rest }
  default          { & cargo @argv }
}
exit $LASTEXITCODE
