#!/bin/bash
# Usage: scripts/test-slot-tree.sh [--two-trees]
#
# Checks remote.sh's slot worktree: branches take turns in one slot, and after each step the binary
# built must carry that commit's marker, not another branch's, and rustc must have kept its
# incremental cache. Also the slot choice. --two-trees builds each branch from a worktree of its own
# into the same target, to see that the check can fail (it must: cargo calls A's older sources fresh
# after B's build and links B's crate). Needs git and cargo, not the laptop: a throwaway repo in a
# temp dir.
set -u # as remote.sh
here=$(cd "$(dirname "$0")" && pwd)
two=${1:-}
tmp=$(mktemp -d "${TMPDIR:-/tmp}/phantom-slot-test.XXXXXX") && tmp=$(cd "$tmp" && pwd -P) || exit 1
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

fail() { echo "FAIL: $*" >&2; exit 1; }
failed=0
main=$repo
# Slot affinity: slot_order's choice, with three slots' last commits and lock files of known age.
eval "$(sed -n '/^slot_order() {/,/^}/p' "$here/remote.sh")"
check_order() { # description expected
    local got
    got=$(slot_order | tr '\n' ' ')
    if [[ $got == "$2 " ]]; then echo "ok   slot order: $1: $got"; else echo "BAD  slot order: $1: $got, wanted $2"; failed=1; fi
}
sed_locks=$tmp/locks
mkdir -p "$tmp/d/slot.1" "$tmp/d/slot.2" "$tmp/d/slot.3" "$sed_locks"
echo "c1 b1" >"$tmp/d/slot.1/last"
echo "c2 b2" >"$tmp/d/slot.2/last"
# lock files: /tmp/phantom-heavy.N are the real ones, so run slot_order on a copy that reads ours
eval "$(declare -f slot_order | sed "s#/tmp/phantom-heavy\\.#$sed_locks/lock.#g")"
touch -t 202001010000 "$sed_locks/lock.1"; touch -t 202001010200 "$sed_locks/lock.2"; touch -t 202001010100 "$sed_locks/lock.3"
slots=3 dir=$tmp/d
commit=c2 branch=bZ check_order "same commit first" "2 1 3"
commit=cZ branch=b2 check_order "same branch next" "2 1 3"
commit=cZ branch=b1 check_order "same branch next" "1 3 2"
commit=cZ branch=bZ check_order "else least recently used" "1 3 2"
commit=c1 branch=b2 check_order "commit beats branch" "1 2 3"

# remote.sh's own functions, as they are there, with the variables they read.
sed -n -e '/^ours() {/,/^}/p' -e '/^checkout_tree() {/,/^}/p' -e '/^check_clock() {/,/^}/p' "$here/remote.sh" >"$tmp/functions.sh"
. "$tmp/functions.sh"
slot=1 tree=$tmp/d/slot.1/tree
export CARGO_TARGET_DIR=$tmp/d/slot.1/target RUSTC_BOOTSTRAP=1 RUSTFLAGS=-Zincremental-info
build() { (cd "$tree" && PHANTOM_HEAVY=1 cargo build "$@" >"$tmp/build.log" 2>&1) || { cat "$tmp/build.log"; fail build; }; }
step() { # branch commit expected-marker
    commit=$2
    [[ $two == --two-trees ]] && tree=$tmp/d/slot.1/tree-$1
    [[ $two == --two-trees ]] || check_clock
    checkout_tree
    build
    local got
    got=$("$CARGO_TARGET_DIR/debug/app")
    if [[ $got == "$3" ]]; then echo "ok   $1 at $3: the binary says $got"; else echo "BAD  $1 at $3: the binary says $got"; failed=1; fi
    if grep -q 'ignoring cache' "$tmp/build.log"; then echo "BAD  $1 at $3: rustc dropped its incremental cache"; failed=1; fi
}
step a "$A" A
step b "$B" B
step a "$A" A
step b "$B" B
step a "$A2" A2
step b "$B" B
if [[ $two == --two-trees ]]; then exit $failed; fi

# What a run left in the tree is gone at the next: an edit, an untracked file, an ignored one, git's lock.
echo 'pub fn marker() -> &'"'static"' str { "edited" }' >"$tree/lib/src/lib.rs"
mkdir -p "$tree/target" && touch "$tree/new" "$tree/target/ignored" "$repo/.git/worktrees/tree/index.lock"
step b "$B" B
[[ ! -e $tree/new && ! -e $tree/target ]] || { echo "BAD  files left in the tree"; failed=1; }
# A run killed after building one crate of two.
commit=$A
checkout_tree
build -p lib
step b "$B" B
# A run killed between the checkout and the build.
commit=$A
checkout_tree
step b "$B" B
step a "$A" A
# The clock set back an hour: the last build's times are ahead of every file's.
find "$CARGO_TARGET_DIR" \( -name invoked.timestamp -o -name 'dep-*' \) -exec touch -t "$(date -v+1H +%Y%m%d%H%M 2>/dev/null || date -d +1hour +%Y%m%d%H%M)" {} +
step b "$B" B
exit $failed
