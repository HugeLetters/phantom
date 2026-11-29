#!/bin/bash
# Usage: scripts/heavy.sh SECONDS scripts/windows-check.sh [cargo check args...]
#
# Type-checks the whole workspace for Windows (x86_64-pc-windows-msvc) without a Windows machine:
# the "Windows gaps" check of docs/platform-parity.md. It needs the target once:
# `rustup target add x86_64-pc-windows-msvc` (user-level). Run it on the Linux laptop, through heavy.sh.
#
# `cargo check` still runs dependencies' build scripts, and a few of them compile C for the target
# (aws-lc-sys, libsql-ffi, blake3, stacker/psm), which needs a Windows C toolchain. Checking never
# links, so those objects are never read: the C compiler and archiver are stubbed (the compiler
# succeeds and writes nothing, the archiver writes an empty archive) and the crates' Rust is still
# checked in full. Nothing built here runs or links; this is a check, not a build. With `CC=true`
# the dependencies are checked under the cfgs a successful C build would set.
#
# The stub lives at a fixed path in the target folder: a path that changes per run would rebuild
# every crate whose build script reads `AR_*`, aws-lc-sys among them, each time.
set -euo pipefail
target=x86_64-pc-windows-msvc
if [[ ! -d $(rustc --print target-libdir --target "$target" 2>/dev/null) ]]; then
    echo "windows-check: the $target target isn't installed: rustup target add $target" >&2
    exit 1
fi
stub=$(cd "$(dirname "${CARGO_TARGET_DIR:-target}")" && pwd)/$(basename "${CARGO_TARGET_DIR:-target}")/windows-stub
mkdir -p "$stub"
cat >"$stub/ar.tmp" <<'AR'
#!/bin/bash
# lib.exe style (-out:archive objects...) or ar style (flags archive objects...): write an empty archive.
for a; do
    case $a in
    -out:* | /out:*) : >"${a#*:}" && exit 0 ;;
    *.a | *.lib) : >"$a" && exit 0 ;;
    esac
done
exit 1
AR
chmod +x "$stub/ar.tmp"
mv "$stub/ar.tmp" "$stub/ar"
export CC_x86_64_pc_windows_msvc=true CXX_x86_64_pc_windows_msvc=true AR_x86_64_pc_windows_msvc=$stub/ar
cargo check --workspace --all-targets --keep-going --target "$target" "$@"
