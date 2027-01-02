#!/usr/bin/env bash
# Usage: scripts/package-windows.sh
#
# Builds Phantom for 64-bit Windows and writes dist/Phantom-<version>-windows-x86_64-setup.exe, which installs it for
# the current user (windows/setup.iss says what goes where). Installs nothing.
#
# Runs on Windows, in Git's bash. Needs Inno Setup 6.7 or newer, which GitHub's Windows runner has, and jq and cargo-about
# (scripts/notices.sh).
set -euo pipefail
cd "$(dirname "$0")/.."

# Before the build: a license that isn't accepted fails at once.
mkdir -p dist
scripts/notices.sh x86_64-pc-windows-msvc dist/THIRD-PARTY-NOTICES.txt
# Without the `headless` feature (#778), as scripts/package-mac.sh.
cargo build --release --no-default-features --bin phantom-gui --bin phantom-service --bin phantom
"$(cygpath "$(printenv 'ProgramFiles(x86)')")/Inno Setup 6/ISCC.exe" windows/setup.iss
