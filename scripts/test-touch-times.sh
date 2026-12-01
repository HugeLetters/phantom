#!/bin/bash
# Usage: scripts/test-touch-times.sh [--no-touch]
#
# Checks remote.sh's refresh_times (the touch before a build in a slot's shared target dir): two
# branches' worktrees take turns in one target dir (A, B, A, B, then A's next commit), and after each
# step the binary built must carry that commit's marker, not the other branch's. --no-touch skips the
# refresh, to see that the check can fail (it must: cargo calls A's older sources fresh after B's
# build and links B's crate). Needs git and cargo, not the laptop: a throwaway repo in a temp dir.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
skip=${1:-}
tmp=$(mktemp -d "${TMPDIR:-/tmp}/phantom-touch-test.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
repo=$tmp/repo
mkdir -p "$repo/lib/src" "$repo/app/src"
cd "$repo"
git init -q -b main
git config user.email t@example.com && git config user.name t
cat >Cargo.toml <<'EOF'
[workspace]
resolver = "3"
members = ["lib", "app"]
EOF
printf '[package]\nname = "lib"\nversion = "0.1.0"\nedition = "2024"\n' >lib/Cargo.toml
printf '[package]\nname = "app"\nversion = "0.1.0"\nedition = "2024"\n[dependencies]\nlib = { path = "../lib" }\n' >app/Cargo.toml
echo 'fn main() { println!("{}", lib::marker()); }' >app/src/main.rs
echo '/target' >.gitignore
commit() { # marker -> commit sha
    echo "pub fn marker() -> &'static str { \"$1\" }" >lib/src/lib.rs
    git add -A && git commit -qm "$1" && git rev-parse HEAD
}
A=$(commit A)
B=$(commit B)
A2=$(commit A2)
git worktree add -q --detach "$tmp/wtA" "$A"
git worktree add -q --detach "$tmp/wtB" "$B"

# remote.sh's refresh_times, as it is there, with the variables it reads.
eval "$(sed -n '/^refresh_times() {/,/^}/p' "$here/remote.sh")"
fail() { echo "FAIL: $*" >&2; exit 1; }
main=$repo slot=1 CARGO_TARGET_DIR=$tmp/target
export CARGO_TARGET_DIR
failed=0
# Slot affinity: slot_order's choice, with stamps in three target dirs and lock files of known age.
eval "$(sed -n '/^slot_order() {/,/^}/p' "$here/remote.sh")"
check_order() { # description expected
    local got
    got=$(slot_order | tr '\n' ' ')
    if [[ $got == "$2 " ]]; then echo "ok   slot order: $1: $got"; else echo "BAD  slot order: $1: $got, wanted $2"; failed=1; fi
}
sed_locks=$tmp/locks
mkdir -p "$tmp/d/target.1" "$tmp/d/target.2" "$tmp/d/target.3" "$sed_locks"
echo "c1 b1" >"$tmp/d/target.1/.phantom-commit"
echo "c2 b2" >"$tmp/d/target.2/.phantom-commit"
# lock files: /tmp/phantom-heavy.N are the real ones, so run slot_order on a copy that reads ours
eval "$(declare -f slot_order | sed "s#/tmp/phantom-heavy\\.#$sed_locks/lock.#g")"
touch -t 202001010000 "$sed_locks/lock.1"; touch -t 202001010200 "$sed_locks/lock.2"; touch -t 202001010100 "$sed_locks/lock.3"
slots=3 dir=$tmp/d
commit=c2 branch=bZ check_order "same commit first" "2 1 3"
commit=cZ branch=b2 check_order "same branch next" "2 1 3"
commit=cZ branch=b1 check_order "same branch next" "1 3 2"
commit=cZ branch=bZ check_order "else least recently used" "1 3 2"
commit=c1 branch=b2 check_order "commit beats branch" "1 2 3"
step() { # branch worktree commit expected-marker
    branch=$1 wt=$2 commit=$3
    git -C "$wt" checkout -q --detach --force "$commit"
    [[ $skip == --no-touch ]] || refresh_times
    sleep 1 # coarse mtimes: a build and the next edit are never in the same tick
    (cd "$wt" && cargo build -q 2>&1) || fail "build"
    got=$("$CARGO_TARGET_DIR/debug/app")
    if [[ $got == "$4" ]]; then echo "ok   $branch at $4: binary says $got"; else echo "BAD  $branch at $4: binary says $got"; failed=1; fi
}
step a "$tmp/wtA" "$A" A
step b "$tmp/wtB" "$B" B
step a "$tmp/wtA" "$A" A
step b "$tmp/wtB" "$B" B
step a "$tmp/wtA" "$A2" A2
step b "$tmp/wtB" "$B" B
exit $failed
