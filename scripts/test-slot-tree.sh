#!/bin/bash
# Usage: scripts/test-slot-tree.sh [--two-trees]
#
# Checks remote.sh's slot worktree: branches take turns in one slot, and after each step the binary
# built must carry that commit's marker, not another branch's, and rustc must have kept its
# incremental cache. Also the slot choice. --two-trees builds each branch from a worktree of its own
# into the same target, to see that the check can fail (it must: cargo calls A's older sources fresh
# after B's build and links B's crate). On a Mac it then runs remote.sh as heavy.sh does there: what
# comes back to the caller, what a run leaves behind, the slot choice, the size limit. Needs git and
# cargo, not the laptop: a throwaway repo in a temp dir.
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
lock=$sed_locks/lock # never the real /tmp/phantom-heavy.N
touch -t 202001010000 "$sed_locks/lock.1"; touch -t 202001010200 "$sed_locks/lock.2"; touch -t 202001010100 "$sed_locks/lock.3"
slots=3 dir=$tmp/d
commit=c2 branch=bZ check_order "same commit first" "2 1 3"
commit=cZ branch=b2 check_order "same branch next" "2 1 3"
commit=cZ branch=b1 check_order "same branch next" "1 3 2"
commit=cZ branch=bZ check_order "else least recently used" "1 3 2"
commit=c1 branch=b2 check_order "commit beats branch" "1 2 3"
slow=1 commit=c1 branch=b1 check_order "the slow slot last, even warm" "3 2 1"

# remote.sh's own functions, as they are there, with the variables they read.
for f in ours checkout_tree check_clock; do sed -n "/^$f() {/,/^}/p" "$here/remote.sh"; done >"$tmp/functions.sh"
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
((failed == 0)) || exit 1
[[ $(uname) == Darwin ]] || exit 0

# The Mac's slots, through remote.sh itself as heavy.sh runs it there, with folders and locks of its own.
unset CARGO_TARGET_DIR RUSTFLAGS RUSTC_BOOTSTRAP
bad() { echo "BAD  $*"; cat "$tmp/run.log"; failed=1; }
S=$tmp/mac-slots
back=$tmp/caller
git -C "$repo" worktree add -q --detach "$back" "$A"
slot_run() { # branch commit command...: status in rc, output in run.log
    local b=$1 c=$2
    shift 2
    env SLOT_REPO="$repo" SLOT_LOCK="$tmp/mac-lock" SLOT_PARENT=${PARENT:-$$} SLOT_BACK="$back" SLOT_BUILD="${BUILD:-}" \
        SLOT_LIMIT=${LIMIT:-15} SLOT_FREE=${FREE:-0} /bin/bash "$here/remote.sh" "${SLOTS:-1}" 0 "$S" "${SECS:-120}" "$b" "$c" . - \
        A_VAR=1 -- "$@" >"$tmp/run.log" 2>&1
    rc=$?
}
BUILD=yes slot_run a "$A" cargo build
[[ $rc == 0 && $("$back/target/debug/app") == A && -f $back/target/CACHEDIR.TAG ]] || bad "cargo build's program and Cargo's tag come back (status $rc)"
BUILD=yes slot_run b "$B" cargo build
[[ $("$back/target/debug/app") == B ]] || bad "the other branch's program comes back"
grep -q Compiling "$tmp/run.log" || bad "the other branch is built"
rm -rf "$back/target" "$back/target.noindex"
BUILD=yes slot_run b "$B" cargo build
grep -q Compiling "$tmp/run.log" && bad "the same commit compiled again"
[[ $("$back/target/debug/app") == B ]] || bad "a build with nothing to compile still gives its program"
BUILD=yes slot_run a "$A" cargo build -p lib
[[ ! -e $S/slot.1/target/debug/app ]] || bad "another run's program is left at the top of the target"
echo "ok   Mac: programs come back, each its own commit's"

# Files the run writes: back in the caller's worktree, or a patch when they changed there too. Then gone here.
slot_run a "$A" bash -c 'echo "// blessed" >>lib/src/lib.rs; echo seed >lib/seeds'
grep -q blessed "$back/lib/src/lib.rs" && [[ -f $back/lib/seeds ]] || bad "a file the run wrote comes back"
git -C "$back" checkout -q . && rm "$back/lib/seeds" && echo '// mine' >"$back/lib/src/lib.rs"
slot_run a "$A" bash -c 'echo "// blessed" >>lib/src/lib.rs'
[[ $(cat "$back/lib/src/lib.rs") == '// mine' && -s $back/target/heavy.patch ]] || bad "a file changed on both sides is left alone, with a patch"
slot_run a "$A" bash -c '[[ ! -e lib/seeds && $A_VAR == 1 ]] && ! grep blessed lib/src/lib.rs'
[[ $rc == 0 ]] || bad "a run's files are gone at the next"
echo "ok   Mac: files the run wrote come back"

# The status, the time limit, and nothing left running.
slot_run a "$A" bash -c 'exit 3'
[[ $rc == 3 ]] || bad "the command's status, not $rc"
SECS=1 slot_run a "$A" bash -c 'sleep 300.71 & sleep 300.72'
[[ $rc == 124 ]] || bad "124 at the time limit, not $rc"
slot_run a "$A" bash -c 'sleep 300.73 & :'
sleep 60 & caller=$!
(PARENT=$caller slot_run a "$A" bash -c 'touch "$0"; sleep 300.74' "$tmp/started"; echo "$rc" >"$tmp/rc") &
for ((i = 0; i < 100; i++)); do [[ -e $tmp/started ]] && break; sleep 0.1; done
kill "$caller"
wait 2>/dev/null
[[ $(cat "$tmp/rc") == 129 ]] || bad "the run stops when its caller is gone"
ps -axo command | grep -q '^sleep 300\.7' && bad "a run left processes behind"
echo "ok   Mac: status, time limit, nothing left running"

# Two slots, both free: the one that built the branch. Held: the other. Both held: 75. A lock file that
# was removed (an older heavy.sh's lockf without -k) doesn't let a second run in.
SLOTS=2 slot_run b "$B" true
grep -q '(slot 1)' "$tmp/run.log" || bad "a slot with a target comes before an empty one"
mkdir -p "$S/slot.2/target"
SLOTS=2 slot_run c "$A2" true
grep -q '(slot 2)' "$tmp/run.log" || bad "a new branch takes the least recently used slot"
SLOTS=2 slot_run b "$B" true
grep -q '(slot 1)' "$tmp/run.log" || bad "a branch goes back to its slot"
(
    exec 8>>"$tmp/mac-lock.1" && lockf -s -t 0 8
    SLOTS=2 slot_run b "$B" true
    grep -q '(slot 2)' "$tmp/run.log" || echo held-1
    exec 7>>"$tmp/mac-lock.2" && lockf -s -t 0 7
    SLOTS=2 slot_run b "$B" true
    [[ $rc == 75 ]] || echo held-2
) >"$tmp/held"
[[ ! -s $tmp/held ]] || bad "held slots: $(cat "$tmp/held")"
echo "ok   Mac: slot choice"

# Trimming: an incremental cache goes before any version of a crate, then the version not used last, and
# the next run with the other compiles nothing. Under a limit of 0 everything goes.
for f in target_kb mark_used trim; do sed -n "/^$f() {/,/^}/p" "$here/remote.sh"; done >"$tmp/functions.sh"
. "$tmp/functions.sh"
slot_run a "$A" cargo build
slot_run a "$A" env RUSTFLAGS=--cfg=old cargo build
sleep 1
slot_run a "$A" cargo build
grep -q Compiling "$tmp/run.log" && bad "the first version was kept"
versions() { ls -d "$S/slot.$s"/target/debug/build/*/* "$S/slot.$s"/target/debug/incremental/* | wc -l; }
s=$(sed -n 's/.*(slot \([0-9]\)).*/\1/p' "$tmp/run.log" | head -1)
built() { ls -d "$S/slot.$s"/target/debug/build/*/* | wc -l; }
n=$(versions) b=$(built)
(CARGO_TARGET_DIR=$S/slot.$s/target slot=$s; trim $(($(target_kb) - 1)))
[[ $(versions) -eq $((n - 1)) ]] || bad "one was to go: $n before, $(versions) after"
[[ $(built) -eq $b ]] || bad "a crate's version went before the incremental caches"
rm -rf "$S/slot.$s"/target/debug/incremental/*
(CARGO_TARGET_DIR=$S/slot.$s/target slot=$s; trim $(($(target_kb) - 1)))
[[ $(built) -eq $((b - 1)) ]] || bad "one old version was to go: $b before, $(built) after"
slot_run a "$A" cargo build
grep -q Compiling "$tmp/run.log" && bad "the version used last was removed"
LIMIT=0 slot_run a "$A" cargo build
[[ ! -d $S/slot.$s/target ]] || bad "a limit of 0 leaves a target"
echo "ok   Mac: incremental caches go first, then the least recently used versions"

# Too little free space: no first build in a slot without a folder; one with a folder doesn't grow.
rm -rf "$S"/slot.*/target
FREE=999999 slot_run a "$A" cargo build
[[ $rc == 1 && ! -d $S/slot.$s/target ]] || bad "a first build with too little space (status $rc)"
slot_run a "$A" cargo build
was=$(du -sk "$S/slot.$s/target" | cut -f1)
FREE=999999 slot_run a "$A" env RUSTFLAGS=--cfg=more cargo build
[[ $rc == 0 && $(du -sk "$S/slot.$s/target" | cut -f1) -le $((was + 100)) ]] || bad "a folder grew with too little space (status $rc)"
echo "ok   Mac: no growth with too little free space"
exit $failed
