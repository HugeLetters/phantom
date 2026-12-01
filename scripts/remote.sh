#!/bin/bash
# The remote Linux worker's side of scripts/heavy.sh, which sends this file's text over ssh (it isn't
# run from a checkout there, so it works whatever the worker has checked out):
#   bash -c "<this file>" remote SLOTS NICE DIR SECONDS BRANCH COMMIT SUBDIR SNAPREF [VAR=value...] -- command [args...]
#
# DIR (a leading ~/ is the worker's home) holds a clone of the repo, DIR/phantom, whose origin is
# the repo's GitHub; a snapshot of an unpushed tree is pushed into it over ssh (as refs/heavy/..., SNAPREF). The script takes a free slot of SLOTS (flock(1) on /tmp/phantom-heavy.N, the Mac's lockf
# names), checks COMMIT out in the branch's worktree DIR/wt/<BRANCH> (made if missing), then runs the
# command from SUBDIR of it under `nice -n NICE`, for at most SECONDS, with CARGO_TARGET_DIR
# DIR/target.<slot> (the files that differ from the slot's last build touched first; every tracked file
# if that commit is unknown). The slot is the free one that last built this commit, else this branch,
# else the least recently used. Exits 75 when no
# slot is free (or the branch's worktree is busy with another run) and 76 when the run couldn't be set up, else with the command's status.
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
wt=$dir/wt/$branch
export PATH=$HOME/.cargo/bin:$PATH # rustup's

fail() {
    echo "heavy (remote): $*" >&2
    exit 76
}

[[ -d $main/.git ]] || fail "no clone at $main"
# Slot affinity: a slot's target dir is warm for what it built last (`.phantom-commit`: commit and
# branch), so the free slot that last built this commit comes first, then one that last built this
# branch, then the least recently used (the lock file's mtime, touched whenever a run takes the slot).
# Lock order only; the stamp is read without the lock, and a stale read just picks a worse slot.
slot_order() {
    local s c b score m
    for ((s = 1; s <= slots; s++)); do
        c= b=
        [[ -f $dir/target.$s/.phantom-commit ]] && read -r c b <"$dir/target.$s/.phantom-commit"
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

# One run per branch at a time: a second would check another commit out under the first.
mkdir -p "$dir/wt/.locks" || fail "can't make $dir/wt/.locks"
exec 8>>"$dir/wt/.locks/${branch//\//%}.lock" || fail "can't open the branch's lock"
flock -n 8 || exit 75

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

# Once a day, the worktrees under wt/ whose branch is gone from origin go: nothing else is removed.
# heavy.sh's own go unless a run holds them. wt/ may also hold worktrees made by hand: those go
# only clean (`worktree remove` without --force refuses changed or untracked files) and with no
# process working in them.
prune() {
    local stamp=$dir/wt/.pruned d b
    [[ -e $stamp && -z $(find "$stamp" -mmin +1440) ]] && return
    touch "$stamp"
    git -C "$main" worktree list --porcelain | sed -n 's/^worktree //p' | while read -r d; do
        [[ $d == "$dir/wt/"* ]] || continue
        b=${d#"$dir/wt/"}
        [[ $b == "$branch" ]] && continue
        git -C "$main" show-ref --verify --quiet "refs/remotes/origin/$b" && continue
        if ours "$d"; then
            (flock -n 6 && git -C "$main" worktree remove --force "$d") 6>>"$dir/wt/.locks/${b//\//%}.lock"
        else
            ! in_use "$d" && git -C "$main" worktree remove "$d" 2>/dev/null
        fi && echo "heavy (remote): removed the worktree wt/$b, gone from origin" >&2
    done
    git -C "$main" worktree prune
}

# Git work in the shared clone, one at a time: concurrent fetches fight over ref locks.
{
    flock -w 300 7 || fail "the git lock stayed busy for 5 minutes"
    git -C "$main" fetch --quiet --prune origin || fail "git fetch failed in $main"
    # A snapshot was pushed to this clone as the ref $snapref (heavy.sh deletes it after the run).
    git -C "$main" cat-file -e "$commit^{commit}" 2>/dev/null || fail "$commit isn't on origin, nor pushed here"
    if [[ -e $wt ]]; then
        ours "$wt" || fail "$wt exists and isn't heavy.sh's worktree; leaving it alone"
        git -C "$wt" checkout --quiet --force --detach "$commit" && git -C "$wt" clean -fdq ||
            fail "couldn't check $commit out in $wt"
    else
        mkdir -p "$(dirname "$wt")" && git -C "$main" worktree add --quiet --detach "$wt" "$commit" ||
            fail "couldn't add the worktree $wt"
        touch "$(git -C "$wt" rev-parse --absolute-git-dir)/phantom-heavy"
    fi
    prune
} 7>>"$dir/wt/.git.lock" </dev/null # stdin is the Mac's link: git mustn't read it

cd "$wt/$subdir" || fail "no $subdir in $wt"
# A target folder per slot, kept warm across branches: runs sharing one wait on cargo's lock,
# rebuild each other's branches, and overwrite each other's test binaries between nextest's
# build and its runs.
export CARGO_TARGET_DIR=$dir/target.$slot
# Cargo keys a workspace crate's build by its path inside the workspace, so every worktree shares
# the slot's fingerprints, and it rebuilds a crate only when a source file is newer than the last
# build. A worktree moved back to an older commit has sources older than another branch's build in
# the slot: cargo calls them fresh and links that branch's crates (the tests run against the wrong
# code). So when the slot's last build wasn't of this commit, every tracked file gets the current
# time: the workspace's crates rebuild, the dependencies (outside the worktree) don't. A file the
# same in the slot's last commit and this one has the content cargo built, whatever its time, so with
# that commit at hand only `git diff --name-only <last> <commit>` is touched (a few files when the
# branch moved on: an incremental build), else every tracked file. The stamp (commit and branch, one
# line) is dropped first and written once the touching is done, so an interrupted touch is redone.
# refresh_times: sets the mtimes cargo judges freshness by (tests/touch-times.sh runs this function).
refresh_times() {
    local stamp=$CARGO_TARGET_DIR/.phantom-commit built=
    [[ -f $stamp ]] && read -r built _ <"$stamp"
    [[ $built == "$commit" ]] && return 0
    rm -f "$stamp"
    mkdir -p "$CARGO_TARGET_DIR" || fail "couldn't make $CARGO_TARGET_DIR"
    if [[ -n $built ]] && git -C "$wt" cat-file -e "$built^{commit}" 2>/dev/null; then
        git -C "$wt" diff --name-only -z "$built" "$commit" | (cd "$wt" && xargs -0 -r touch -c --)
        [[ ${PIPESTATUS[0]} == 0 && ${PIPESTATUS[1]} == 0 ]] || fail "couldn't refresh the file times in $wt"
    else
        (cd "$wt" && git ls-files -z | xargs -0 touch -c --) || fail "couldn't refresh the file times in $wt"
    fi
    echo "$commit $branch" >"$stamp"
    # Keep the slot's last commit alive in the clone (a snapshot's ref is deleted after its run), so
    # the next diff against it works.
    git -C "$main" update-ref "refs/heavy/slot-$slot" "$commit" 2>/dev/null
    return 0
}
refresh_times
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
exit $rc
