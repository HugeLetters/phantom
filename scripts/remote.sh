#!/bin/bash
# The remote Linux worker's side of scripts/heavy.sh, which sends this file's text over ssh (it isn't
# run from a checkout there, so it works whatever the worker has checked out):
#   bash -c "<this file>" remote SLOTS NICE DIR SECONDS BRANCH COMMIT SUBDIR SNAPREF [VAR=value...] -- command [args...]
#
# DIR (a leading ~/ is the worker's home) holds a clone of the repo, DIR/phantom, whose origin is
# the repo's GitHub; a snapshot of an unpushed tree is pushed into it over ssh (as refs/heavy/..., SNAPREF). The script takes a free slot of SLOTS (flock(1) on /tmp/phantom-heavy.N, the Mac's lockf
# names), checks COMMIT out in the slot's worktree DIR/slot.N/tree (made if missing), then runs the
# command from SUBDIR of it under `nice -n NICE`, for at most SECONDS, with CARGO_TARGET_DIR
# DIR/slot.N/target. The slot is the free one that last built this commit, else this branch, else the
# least recently used. Each run adds a line to DIR/runs.log. Exits 75 when no slot is free and 76 when
# the run couldn't be set up, else with the command's status.
#
# One worktree per slot, not per branch, so switching branches is fast and right
# (scripts/test-slot-tree.sh):
# - rustc throws a crate's incremental cache away when it's compiled from another folder, so every
#   branch switch between worktrees was a cold build of our crates (1-4 minutes against 20 s).
# - Cargo rebuilds a crate only when a source is newer than its last build, and takes a crate in two
#   worktrees for the same one: an older worktree's sources look fresh after another branch's
#   build, and the wrong code is linked. In one worktree, git rewrites exactly the files that differ,
#   with the current time.
# So nothing but this script may build into a slot's target, from anywhere but the slot's tree.
#
# The slot's lock is held on fd 9, which the command and everything it starts inherit: the lock
# goes only once the last of them has exited. The command runs in a session of its own, so killing
# the session (`pkill -s`) reaches nextest's test processes too, which each have a process group
# of their own. stdin is the link to the Mac: heavy.sh writes a line a second, and at EOF (the ssh
# or heavy.sh killed, the Mac gone) the session is killed and the slot freed.
set -u
slots=$1 niceness=$2 dir=$3 secs=$4 branch=$5 commit=$6 subdir=$7 snapref=$8
shift 8
vars=()
while [[ $# -gt 0 && $1 != -- ]]; do
    vars+=("$1")
    shift
done
shift
[[ $dir == "~/"* ]] && dir=$HOME/${dir#"~/"}
main=$dir/phantom
export PATH=$HOME/.cargo/bin:$PATH # rustup's

fail() {
    echo "heavy (remote): $*" >&2
    exit 76
}

[[ -d $main/.git ]] || fail "no clone at $main"
# Slot affinity: a slot is warm for what it built last (DIR/slot.N/last: commit and
# branch), so the free slot that last built this commit comes first, then one that last built this
# branch, then the least recently used (the lock file's mtime, touched whenever a run takes the slot).
# Lock order only; the stamp is read without the lock, and a stale read just picks a worse slot.
slot_order() {
    local s c b score m
    for ((s = 1; s <= slots; s++)); do
        c= b=
        [[ -f $dir/slot.$s/last ]] && read -r c b <"$dir/slot.$s/last"
        if [[ -n $c && $c == "$commit" ]]; then score=0; elif [[ -n $b && $b == "$branch" ]]; then score=1; else score=2; fi
        m=$(stat -c %Y "/tmp/phantom-heavy.$s" 2>/dev/null || stat -f %m "/tmp/phantom-heavy.$s" 2>/dev/null || echo 0)
        echo "$score $m $s"
    done | sort -n -k1,1 -k2,2 -k3,3 | cut -d' ' -f3
}
slot=
for s in $(slot_order); do
    exec 9>>"/tmp/phantom-heavy.$s" || continue
    if flock -n 9; then
        slot=$s
        touch "/tmp/phantom-heavy.$s"
        break
    fi
    exec 9>&-
done
[[ -n $slot ]] || exit 75
tree=$dir/slot.$slot/tree
export CARGO_TARGET_DIR=$dir/slot.$slot/target
began=$EPOCHSECONDS

ours() { # a worktree heavy.sh made: its admin folder has a phantom-heavy file
    local top admin
    top=$(git -C "$1" rev-parse --show-toplevel 2>/dev/null) && [[ $top == "$1" ]] &&
        admin=$(git -C "$1" rev-parse --absolute-git-dir 2>/dev/null) && [[ -e $admin/phantom-heavy ]]
}

in_use() { # a process works in the folder
    local p c
    for p in /proc/[0-9]*; do
        c=$(readlink "$p/cwd" 2>/dev/null) || continue
        [[ $c == "$1" || $c == "$1"/* ]] && return 0
    done
    return 1
}

# Once a day:
# - the slot's target loses what no build used for three days: incremental caches and test
#   binaries, under names only an older Cargo.lock or feature set gives (cargo never removes them);
#   all of it when the disk has under 200 GB free.
# - the per-branch worktrees heavy.sh once made under wt/ go, unless a process works in one.
prune() {
    local stamp=$dir/slot.$slot/pruned d
    [[ -e $stamp && -z $(find "$stamp" -mmin +1440) ]] && return
    touch "$stamp"
    if (($(df --output=avail -k "$dir" | tail -n 1) < 200 * 1024 * 1024)); then
        echo "heavy (remote): under 200 GB free: slot $slot starts from an empty target" >&2
        rm -rf "$CARGO_TARGET_DIR"
    elif [[ -d $CARGO_TARGET_DIR ]]; then
        find "$CARGO_TARGET_DIR" -mindepth 3 -maxdepth 4 -type d \( -path '*/incremental/*' -o -path '*/run/*' \) \
            -mtime +3 -prune -exec rm -rf {} +
        find "$CARGO_TARGET_DIR" -path '*/deps/*' -type f -mtime +3 \( ! -name '*.*' -size +10M -o -name '*.rcgu.o' \) -delete
    fi
    git -C "$main" worktree list --porcelain | sed -n 's/^worktree //p' | while read -r d; do
        [[ $d == "$dir/wt/"* ]] && ours "$d" && ! in_use "$d" && git -C "$main" worktree remove --force "$d" &&
            echo "heavy (remote): removed the old worktree $d" >&2
    done
    git -C "$main" worktree prune
}

# Puts the slot's worktree at $commit, as a fresh clone would have it: git rewrites the files that
# differ from what's there, deletes the rest, and leaves the others' times alone.
checkout_tree() {
    if [[ -e $tree ]]; then
        ours "$tree" || fail "$tree isn't heavy.sh's worktree"
        # A run killed inside git leaves its lock; only the slot's holder gets here.
        rm -f "$(git -C "$tree" rev-parse --absolute-git-dir)/index.lock"
        git -C "$tree" checkout --quiet --force --detach "$commit" && git -C "$tree" clean -ffdxq ||
            fail "couldn't check $commit out in $tree"
    else
        mkdir -p "${tree%/*}" && git -C "$main" worktree add --quiet --detach "$tree" "$commit" ||
            fail "couldn't add the worktree $tree"
        touch "$(git -C "$tree" rev-parse --absolute-git-dir)/phantom-heavy"
    fi
}

# A clock set back (a dual boot, a first sync) dates the checkout before the last builds, and cargo
# would call changed files fresh: then the target goes.
check_clock() {
    local now=$dir/slot.$slot/now
    [[ -d $CARGO_TARGET_DIR ]] || return 0
    touch "$now"
    [[ -n $(find "$CARGO_TARGET_DIR" \( -name incremental -o -name run \) -prune -o \
        -name invoked.timestamp -newer "$now" -print | head -n 1) ]] || return 0
    echo "heavy (remote): the clock went back: slot $slot starts from an empty target" >&2
    rm -rf "$CARGO_TARGET_DIR"
}

mkdir -p "$dir/wt" || fail "can't make $dir/wt"
# Git work in the shared clone, one at a time: concurrent fetches fight over ref locks.
{
    flock -w 300 7 || fail "the git lock stayed busy for 5 minutes"
    # A snapshot was pushed to this clone as the ref $snapref (heavy.sh deletes it after the run).
    git -C "$main" cat-file -e "$commit^{commit}" 2>/dev/null ||
        git -C "$main" fetch --quiet --prune origin || fail "git fetch failed in $main"
    git -C "$main" cat-file -e "$commit^{commit}" 2>/dev/null || fail "$commit isn't on origin, nor pushed here"
    rm -f "$dir/slot.$slot/last"
    check_clock
    checkout_tree
    echo "$commit $branch" >"$dir/slot.$slot/last"
    prune
} 7>>"$dir/wt/.git.lock" </dev/null # stdin is the Mac's link: git mustn't read it

cd "$tree/$subdir" || fail "no $subdir in $tree"
ready=$EPOCHSECONDS
echo "heavy: on $(hostname) (slot $slot), $branch at ${commit:0:10}: $*" >&2

setsid nice -n "$niceness" env ${vars[@]+"${vars[@]}"} "$@" </dev/null &
pid=$! # setsid execs in place (a background job isn't a group leader): pid is the session's id

stop() {
    pkill -TERM -s "$pid" 2>/dev/null
    for _ in 1 2 3 4 5; do
        pgrep -s "$pid" >/dev/null || return
        sleep 1
    done
    pkill -KILL -s "$pid" 2>/dev/null
}
trap 'stop; exit 129' HUP INT TERM PIPE

end=$((SECONDS + secs))
while kill -0 "$pid" 2>/dev/null; do
    if ((SECONDS >= end)); then
        echo "heavy (remote): killed after ${secs}s: $*" >&2
        stop
        break
    fi
    read -r -t 1 _
    rc=$?
    if ((rc > 0 && rc <= 128)); then # EOF, not the 1 s timeout: the Mac is gone
        stop
        exit 129
    fi
done
wait "$pid"
rc=$?
pkill -KILL -s "$pid" 2>/dev/null # anything it left running would keep the slot's lock
# When it started, the slot, the seconds git took and the command took, its status, and what ran.
printf '%(%F %T)T slot=%s git=%s run=%s status=%s %s %s: %s\n' "$began" "$slot" $((ready - began)) \
    $((EPOCHSECONDS - ready)) "$rc" "$branch" "${commit:0:10}" "$*" >>"$dir/runs.log"
exit $rc
