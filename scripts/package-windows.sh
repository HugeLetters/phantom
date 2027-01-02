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
# The themes' shaders, compiled here so that no PC does it at every start (gui/src/style/shipped.rs). The test also fails if Rune
# wouldn't take them.
shaders="$(cygpath -m "$PWD")/target/shaders"
rm -rf "$shaders"
PHANTOM_WRITE_SHADERS="$shaders" cargo test -p gui --bin phantom-gui -- --exact tests::shipped::compiled::rune_finds_the_compiled_shaders_and_compiles_none
# Without the `headless` feature (#778), as scripts/package-mac.sh.
PHANTOM_SHADERS="$shaders" cargo build --release --no-default-features --bin phantom-gui --bin phantom-service --bin phantom
"$(cygpath "$(printenv 'ProgramFiles(x86)')")/Inno Setup 6/ISCC.exe" windows/setup.iss
