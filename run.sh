#!/usr/bin/env bash
# Linux/WSL-side build+run (GPU/display inside WSL).
# Windows-side build/run: use win.cmd / win.ps1 instead.
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$DIR"
# User-space GPUI Linux sysroot (see README); ignored on Windows.
export PKG_CONFIG_PATH="$DIR/.sysroot/usr/lib/x86_64-linux-gnu/pkgconfig"
export PKG_CONFIG_SYSROOT_DIR="$DIR/.sysroot"
export LD_LIBRARY_PATH="$DIR/.sysroot/usr/lib/x86_64-linux-gnu:${LD_LIBRARY_PATH:-}"
exec cargo run -p sm_hub -- "$@"
