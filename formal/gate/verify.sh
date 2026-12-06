#!/bin/bash
# Usage: formal/gate/verify.sh [REPO | -]
#
# -: the generated file is read from stdin (formal/mutate.py).
#
# Proves the gate's properties (formal/gate/proofs.rs) about lifecycle/src/gate.rs as it is in REPO
# (default: this checkout), with Verus on the Linux worker: Verus and its pinned Rust toolchain are
# installed there only (~/tools/verus, see docs/research/formal-checks.md), never on the Mac. The
# generated file goes over ssh, as scripts/heavy.sh sends its runs; the worker is the one in
# scripts/remote.local, or PHANTOM_REMOTE_HOST. Exits with Verus's status.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=${1:-$here/../..}
main=$(git -C "$here" worktree list --porcelain | sed -n '1s/^worktree //p')
host=
for f in "$here/../../scripts/remote.local" "$main/scripts/remote.local"; do
    if [[ -f $f ]]; then
        # shellcheck source=/dev/null
        . "$f"
        break
    fi
done
host=${PHANTOM_REMOTE_HOST:-$host}
verus=${PHANTOM_VERUS:-'~/tools/verus/verus'}
[[ -n $host ]] || { echo "verify: no worker set up (scripts/remote.local)" >&2; exit 2; }
if [[ $repo == - ]]; then cat; else python3 "$here/extract.py" "$repo"; fi |
    "$main/scripts/with-timeout.sh" 600 ssh -T -o BatchMode=yes -o ConnectTimeout=5 "$host" \
        "d=\$(mktemp -d) && trap 'rm -rf \$d' EXIT && cat > \$d/gate_proofs.rs && export PATH=\$HOME/.cargo/bin:\$PATH && $verus --crate-type=bin \$d/gate_proofs.rs"
