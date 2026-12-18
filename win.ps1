# Windows-side build/run. Source stays in WSL; target goes to %TEMP%\sm_hub_build.
# Usage: .\win.ps1                      (cargo run -p sm_hub)
#        .\win.ps1 build
#        .\win.ps1 <any cargo args>      (e.g. .\win.ps1 check -p sm_hub)
$ErrorActionPreference = "Stop"
Set-Location -LiteralPath $PSScriptRoot
$env:CARGO_TARGET_DIR = Join-Path $env:TEMP "sm_hub_build"
# GPUI on Windows needs the MSVC toolchain (DirectWrite/D3D11 + Windows SDK).
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-msvc"
$argv = @($args)
$action = if ($argv.Count -gt 0) { $argv[0].ToLowerInvariant() } else { "run" }
$rest = if ($argv.Count -gt 1) { $argv[1..($argv.Count - 1)] } else { @() }
switch ($action) {
  "run"   { & cargo run -p sm_hub -- @rest }
  "build" { & cargo build -p sm_hub @rest }
  "test"  { & cargo test -p sm_hub @rest }
  default { & cargo @argv }
}
exit $LASTEXITCODE
