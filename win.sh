#!/usr/bin/env bash
# WSL-side launcher: runs the Windows-side build/run through PowerShell 7.
# Source stays in WSL; cargo on Windows writes target to %TEMP%\sm_hub_build.
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
PWSH="/mnt/c/Program Files/PowerShell/7/pwsh.exe"
if [ ! -x "$PWSH" ]; then
  PWSH="/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe"
fi
if [ ! -x "$PWSH" ]; then
  echo "pwsh.exe not found under /mnt/c" >&2
  exit 1
fi
WIN_PS1="$(wslpath -w "$DIR/win.ps1")"
exec "$PWSH" -NoProfile -ExecutionPolicy Bypass -File "$WIN_PS1" "$@"
