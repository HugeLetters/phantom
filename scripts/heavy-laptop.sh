#!/bin/bash
# The laptop's side of scripts/heavy.sh, which sends this file's text over ssh (it isn't run from a
# checkout there, so it works whatever the laptop has checked out):
#   bash -c "<this file>" heavy-laptop SLOTS SECONDS BRANCH COMMIT SUBDIR [VAR=value...] -- command [args...]
#
# Takes a free slot of the laptop's SLOTS (flock(1) on /tmp/phantom-heavy.N, the Mac's lockf
# names), checks COMMIT out in the branch's worktree ~/projects/phantom-ci/wt/<BRANCH> (made if
# missing), then runs the command from SUBDIR of it under `nice -n 10`, for at most SECONDS.
# Exits 75 when no slot is free (or the branch's worktree is busy with another run) and 76 when
# the run couldn't be set up, else with the command's status.
#
# The slot's lock is held on fd 9, which the command and everything it starts inherit: the lock
# goes only once the last of them has exited. The command runs in a session of its own, so killing
# the session (`pkill -s`) reaches nextest's test processes too, which each have a process group
# of their own. stdin is the link to the Mac: heavy.sh writes a line a second, and at EOF (the ssh
# or heavy.sh killed, the Mac gone) the session is killed and the slot freed.
set -u
slots=$1 secs=$2 branch=$3 commit=$4 subdir=$5
shift 5
vars=()
while [[ $# -gt 0 && $1 != -- ]]; do
    vars+=("$1")
    shift
done
shift
ci=$HOME/projects/phantom-ci
main=$ci/phantom
wt=$ci/wt/$branch
export PATH=$HOME/.cargo/bin:$PATH

fail() {
    echo "heavy (laptop): $*" >&2
    exit 76
}

slot=
for ((s = 1; s <= slots; s++)); do
    exec 9>>"/tmp/phantom-heavy.$s" || continue
    if flock -n 9; then
        slot=$s
        break
    fi
    exec 9>&-
done
[[ -n $slot ]] || exit 75

# One run per branch at a time: a second would check another commit out under the first.
mkdir -p "$ci/wt/.locks" || fail "can't make $ci/wt/.locks"
exec 8>>"$ci/wt/.locks/${branch//\//%}.lock" || fail "can't open the branch's lock"
flock -n 8 || exit 75

ours() { # a worktree heavy.sh made: its admin folder has a phantom-heavy file
    local dir=$1 admin top
    top=$(git -C "$dir" rev-parse --show-toplevel 2>/dev/null) && [[ $top == "$dir" ]] &&
        admin=$(git -C "$dir" rev-parse --absolute-git-dir 2>/dev/null) && [[ -e $admin/phantom-heavy ]]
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
# heavy.sh's own go unless a run holds them. wt/ also holds worktrees agents made by hand: those go
# only clean (`worktree remove` without --force refuses changed or untracked files) and with no
# process working in them.
prune() {
    local stamp=$ci/wt/.pruned dir b
    [[ -e $stamp && -z $(find "$stamp" -mmin +1440) ]] && return
    touch "$stamp"
    git -C "$main" worktree list --porcelain | sed -n 's/^worktree //p' | while read -r dir; do
        [[ $dir == "$ci/wt/"* ]] || continue
        b=${dir#"$ci/wt/"}
        [[ $b == "$branch" ]] && continue
        git -C "$main" show-ref --verify --quiet "refs/remotes/origin/$b" && continue
        if ours "$dir"; then
            (flock -n 6 && git -C "$main" worktree remove --force "$dir") 6>>"$ci/wt/.locks/${b//\//%}.lock"
        else
            ! in_use "$dir" && git -C "$main" worktree remove "$dir" 2>/dev/null
        fi && echo "heavy (laptop): removed the worktree wt/$b, gone from origin" >&2
    done
    git -C "$main" worktree prune
}

# Git work in the shared clone, one at a time: concurrent fetches fight over ref locks.
{
    flock -w 300 7 || fail "the git lock stayed busy for 5 minutes"
    git -C "$main" fetch --quiet --prune origin || fail "git fetch failed in $main"
    git -C "$main" cat-file -e "$commit^{commit}" 2>/dev/null || fail "$commit isn't on origin"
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
} 7>>"$ci/wt/.git.lock" </dev/null # stdin is the Mac's link: git mustn't read it

cd "$wt/$subdir" || fail "no $subdir in $wt"
# A target folder per slot, kept warm across branches: runs sharing one wait on cargo's lock,
# rebuild each other's branches, and overwrite each other's test binaries between nextest's
# build and its runs.
export CARGO_TARGET_DIR=$ci/target.$slot
echo "heavy: on $(hostname) (slot $slot), $branch at ${commit:0:10}: $*" >&2

setsid nice -n 10 env ${vars[@]+"${vars[@]}"} "$@" </dev/null &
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
        echo "heavy (laptop): killed after ${secs}s: $*" >&2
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
