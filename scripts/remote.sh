#!/bin/bash
# One run in a slot, for scripts/heavy.sh: on the remote Linux worker, which gets this file's text over
# ssh (it isn't run from a checkout there, so it works whatever the worker has checked out), and on the
# Mac, which runs the file:
#   bash -c "<this file>" remote SLOTS NICE DIR SECONDS BRANCH COMMIT SUBDIR SNAPREF [VAR=value...] -- command [args...]
#
# DIR (a leading ~/ is the worker's home) holds the slots and, on the worker, a clone of the repo,
# DIR/phantom, whose origin is the repo's GitHub; a snapshot of an unpushed tree is pushed into it over
# ssh (as refs/heavy/..., SNAPREF). The script takes a free slot of SLOTS (flock(2) on
# /tmp/phantom-heavy.N), checks COMMIT out in the slot's worktree DIR/slot.N/tree (made if missing), then
# runs the command from SUBDIR of it under `nice -n NICE`, for at most SECONDS, with CARGO_TARGET_DIR
# DIR/slot.N/target. The slot is the free one that last built this commit, else this branch, else the
# least recently used one that has a target. Each run adds a line to DIR/runs.log. Exits 75 when no slot is free, 76 when
# the run couldn't be set up and 124 when SECONDS ran out, else with the command's status.
#
# A heavy.sh that was already waiting when this file changed sends the new text with its old arguments:
# keep them as they are, and add what's new as an optional SLOT_* variable. The Mac sets these (the worker gets SLOT_WAITED alone):
#   SLOT_REPO    the repo the trees are worktrees of (else DIR/phantom): the main checkout's own, so a
#                snapshot is there already and nothing is fetched
#   SLOT_LOCK    the locks' path prefix (else /tmp/phantom-heavy)
#   SLOT_TICKET  the run's place in the queue, removed once a slot is held
#   SLOT_PARENT  heavy.sh's pid: the run is stopped when that's gone
#   SLOT_BACK    the caller's worktree: what the run wrote into the tree goes back to it, and with
#                SLOT_BUILD the programs built too (hand_back)
#   SLOT_LIMIT, SLOT_FREE  GB: the most a slot's target keeps after a run (trim), and the free disk
#                space under which it may not grow
#   SLOT_WAITED  the seconds the run waited for a slot, for runs.log
#   SLOT_SLOW    a slot always on the Mac's efficiency cores: taken only when no other is free. There,
#                as on battery, runs get three times SECONDS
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
# goes only once the last of them has exited, so a run's leftovers are killed at its end. On Linux
# they're found by session (the command has one of its own; nextest's test processes each have a
# process group, so a group isn't enough), on macOS, whose pkill knows no sessions, by the file
# only they hold open (DIR/slot.N/running, fd 8). On the worker stdin is the link to the Mac:
# heavy.sh writes a line a second, and at EOF (the ssh or heavy.sh killed, the Mac gone) the run is
# killed and the slot freed.
#
# macOS: this must run on its bash 3.2 and BSD tools.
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
main=${SLOT_REPO:-$dir/phantom} lock=${SLOT_LOCK:-/tmp/phantom-heavy} ticket=${SLOT_TICKET:-} parent=${SLOT_PARENT:-}
back=${SLOT_BACK:-} built=${SLOT_BUILD:-} limit=${SLOT_LIMIT:-} keep_free=${SLOT_FREE:-0} slow=${SLOT_SLOW:-}
unset SLOT_REPO SLOT_LOCK SLOT_TICKET SLOT_PARENT SLOT_BACK SLOT_BUILD SLOT_LIMIT SLOT_FREE SLOT_SLOW
mac=
[[ $(uname) == Darwin ]] && mac=yes
[[ -n $mac ]] || export PATH=$HOME/.cargo/bin:$PATH # rustup's

fail() {
    echo "heavy (slot): $*" >&2
    exit 76
}
now() { date +%s; }
lock_fd() { # FD SECONDS: flock(2) an open file, waiting at most SECONDS
    if [[ -n $mac ]]; then lockf -s -t "$2" "$1"; elif (($2 > 0)); then flock -w "$2" "$1"; else flock -n "$1"; fi
}
free_kb() { df -Pk "$dir" | awk 'NR == 2 { print $4 }'; }
# Whether fd 9 still is the file at that path: lockf(1) without -k, which heavy.sh used on the Mac,
# removes the file as it ends, and a lock on a removed file keeps nobody out.
same_file() { [[ -z $mac || $(stat -L -f %i /dev/fd/9 2>/dev/null) == $(stat -f %i "$1" 2>/dev/null) ]]; }

[[ -e $main/.git ]] || fail "no clone at $main"
mkdir -p "$dir/wt" || fail "can't make $dir/wt"
# Slot affinity: a slot is warm for what it built last (DIR/slot.N/last: commit and
# branch), so the free slot that last built this commit comes first, then one that last built this
# branch, then the least recently used (the lock file's mtime, touched whenever a run takes the slot);
# one that never built comes last, since everything is compiled there. The slow slot comes after them all.
# Lock order only; the stamp is read without the lock, and a stale read just picks a worse slot.
slot_order() {
    local s c b score m
    for ((s = 1; s <= slots; s++)); do
        c= b=
        [[ -f $dir/slot.$s/last ]] && read -r c b <"$dir/slot.$s/last"
        if [[ -n $c && $c == "$commit" ]]; then score=0; elif [[ -n $b && $b == "$branch" ]]; then score=1; elif [[ -d $dir/slot.$s/target ]]; then score=2; else score=3; fi
        [[ $s != "${slow:-}" ]] || score=4
        m=$(stat -c %Y "$lock.$s" 2>/dev/null || stat -f %m "$lock.$s" 2>/dev/null || echo 0)
        echo "$score $m $s"
    done | sort -n -k1,1 -k2,2 -k3,3 | cut -d' ' -f3
}
order=$(slot_order)
low=
if ((keep_free > 0 && $(free_kb) < keep_free * 1024 * 1024)); then
    # No slot without a target starts one: a first build adds several GB.
    low=yes warm=
    for s in $order; do [[ -d $dir/slot.$s/target ]] && warm+=" $s"; done
    order=$warm
    if [[ -z $order ]]; then
        rm -f "${ticket:-/nonexistent}"
        echo "heavy (slot): under $keep_free GB free on the disk and no slot has a build folder yet: not starting one" >&2
        exit 1
    fi
fi
slot=
for s in $order; do
    exec 9>>"$lock.$s" || continue
    if lock_fd 9 0 && same_file "$lock.$s"; then
        slot=$s
        touch "$lock.$s"
        break
    fi
    exec 9>&-
done
[[ -n $slot ]] || exit 75
[[ -n $ticket ]] && rm -f "$ticket"
tree=$dir/slot.$slot/tree
held=$dir/slot.$slot/running
export CARGO_TARGET_DIR=$dir/slot.$slot/target
began=$(now)
started=$(date '+%F %T')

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

# The worker, once a day (the Mac trims after every run instead):
# - the slot's target loses what no build used for three days: incremental caches and test
#   binaries, under names only an older Cargo.lock or feature set gives (cargo never removes them);
#   all of it when the disk has under 200 GB free.
# - the per-branch worktrees heavy.sh once made under wt/ go, unless a process works in one.
prune() {
    local stamp=$dir/slot.$slot/pruned d
    [[ -e $stamp && -z $(find "$stamp" -mmin +1440) ]] && return
    touch "$stamp"
    if (($(free_kb) < 200 * 1024 * 1024)); then
        echo "heavy (slot): under 200 GB free: slot $slot starts from an empty target" >&2
        rm -rf "$CARGO_TARGET_DIR"
    elif [[ -d $CARGO_TARGET_DIR ]]; then
        find "$CARGO_TARGET_DIR" -mindepth 3 -maxdepth 4 -type d \( -path '*/incremental/*' -o -path '*/run/*' \) \
            -mtime +3 -prune -exec rm -rf {} +
        find "$CARGO_TARGET_DIR" -path '*/deps/*' -type f -mtime +3 \( ! -name '*.*' -size +10M -o -name '*.rcgu.o' \) -delete
    fi
    git -C "$main" worktree list --porcelain | sed -n 's/^worktree //p' | while read -r d; do
        [[ $d == "$dir/wt/"* ]] && ours "$d" && ! in_use "$d" && git -C "$main" worktree remove --force "$d" &&
            echo "heavy (slot): removed the old worktree $d" >&2
    done
    git -C "$main" worktree prune
}

target_kb() { du -sk "$CARGO_TARGET_DIR" 2>/dev/null | cut -f1; }

# Which versions of a crate a run used. Cargo keeps each (a feature set, a profile, a Cargo.lock) in a
# folder of its own, <profile>/build/<crate>/<hash>, never removes one, and doesn't note its use. But
# it reads the version's fingerprint every time, and macOS moves a file's access time on the first
# read after it was set back: a version whose fingerprint was read since $1 (a file) gets a file
# `used` with the current time, and the access times go back for the next run.
mark_used() {
    (
        cd "$CARGO_TARGET_DIR" 2>/dev/null || exit
        prints() { find . -type f -path '*/build/*/*/fingerprint/*' ! -name '*.*' ! -name 'dep-*' ! -name 'output-*' "$@"; }
        prints -anewer "$1" -print | sed 's#/fingerprint/[^/]*$#/used#' | tr '\n' '\0' | xargs -0 touch
        prints -print0 | xargs -0 touch -a -t 200001010000
    )
}

# Deletes the incremental caches and then the versions, each least recently used first, until the
# target is under $1 KB: a later build makes again what it misses, and finds the rest. The caches go
# first: many branches leave up to 1.4 GB each, and without one a crate of ours compiles in a minute or
# so, while without their versions all of Rune does, in half an hour. A target with none of them
# (another cargo's layout) goes whole.
trim() {
    local have=$1 kb path gone=0
    have=$(target_kb)
    ((${have:-0} > $1)) || return 0
    while read -r _ kb path; do
        rm -rf "${CARGO_TARGET_DIR:?}/$path"
        have=$((have - kb)) gone=$((gone + kb))
        ((have > $1)) || break
    done < <(
        cd "$CARGO_TARGET_DIR" || exit
        versions() { find . \( -path '*/build/*/*' -o -path '*/incremental/*' \) -type d -prune -print0; }
        {
            versions | xargs -0 stat -f 'made %m %N'
            find . -path '*/build/*/*/used' -print0 | xargs -0 stat -f 'used %m %N'
            versions | xargs -0 du -sk | sed 's/^/size /'
        } | awk '
            $1 == "made" { at[$3] = $3 ~ "/incremental/" ? $2 - 1e9 : $2 }
            $1 == "used" { sub("/used$", "", $3); at[$3] = $2 }
            $1 == "size" { kb[$3] = $2 }
            END { for (p in kb) print at[p], kb[p], p }' | sort -n
    )
    if ((have > $1)); then
        rm -rf "$CARGO_TARGET_DIR"
        gone=all
    else
        gone="$((gone / 1024)) MB"
    fi
    echo "heavy (slot): slot $slot's build folder was over $(($1 / 1024)) MB: removed $gone, incremental caches first" >&2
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
        # --force: the folder may have been deleted by hand, and git still knows it.
        mkdir -p "${tree%/*}" && git -C "$main" worktree add --quiet --force --detach "$tree" "$commit" ||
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
    echo "heavy (slot): the clock went back: slot $slot starts from an empty target" >&2
    rm -rf "$CARGO_TARGET_DIR"
}

profiles() { # the target's profile folders (debug, release, <triple>/debug...), relative to it
    (cd "$CARGO_TARGET_DIR" 2>/dev/null && find . -maxdepth 3 -name .cargo-lock | sed -e 's#^\./##' -e 's#/\.cargo-lock$##')
}

# The programs cargo puts at the top of a profile's folder are another run's until this one makes its
# own: gone before each run, so what's there after it is this commit's. Cargo links them anew from
# build/ even when nothing is compiled.
clear_built() {
    profiles | while read -r p; do
        find "$CARGO_TARGET_DIR/$p" -maxdepth 1 ! -name '.*' \( -type f -o -type l \) -exec rm -f {} +
    done
}

# Gives the caller's worktree $back what a run there would have left in it.
hand_back() {
    local patch=$dir/slot.$slot/back.patch p f to names=
    # Files the run wrote into the tree: a blessed golden file, a failed proptest's seed, `--fix`.
    git -C "$tree" add --all --intent-to-add 2>/dev/null
    # Whatever the person's git config says of diffs, a patch `git apply` reads.
    git -C "$tree" diff --binary --no-ext-diff --no-textconv --no-color --src-prefix=a/ --dst-prefix=b/ >"$patch"
    if [[ -s $patch ]]; then
        if git -C "$back" apply --whitespace=nowarn "$patch"; then
            echo "heavy (slot): the run changed files, now changed in $back: $(git -C "$tree" diff --name-only | tr '\n' ' ')" >&2
        else
            mkdir -p "$back/target"
            cp "$patch" "$back/target/heavy.patch"
            echo "heavy (slot): the run changed files that changed in $back meanwhile: git apply $back/target/heavy.patch" >&2
        fi
    fi
    [[ -n $built && $rc == 0 ]] || return 0
    if [[ ! -e $back/target ]]; then
        # As new-worktree.sh makes it: Spotlight skips *.noindex.
        mkdir -p "$back/target.noindex"
        [[ -L $back/target ]] || ln -s target.noindex "$back/target"
    fi
    # First of all Cargo's tag: a program refuses to run from a build folder without PHANTOM_DATA_DIR,
    # and it knows the folder by the tag (proto::build_folder).
    cp "$CARGO_TARGET_DIR/CACHEDIR.TAG" "$back/target/CACHEDIR.TAG" || return
    while read -r p; do
        to=$back/target/$p
        mkdir -p "$to"
        for f in "$CARGO_TARGET_DIR/$p"/*; do
            [[ -f $f || -L $f ]] || continue
            case $f in *.d | *.rlib | *.rmeta) continue ;; esac
            # A clone (-c) takes no space; a new file, since macOS kills a program whose file changes.
            rm -rf "$to/${f##*/}"
            cp -cRL "$f" "$to/${f##*/}" && names+=" ${f##*/}"
        done
        # A GUI run from a build folder reads the App icons from the tree it was built in, the slot's,
        # unless they're beside it (gui/src/platform/app_icon).
        if [[ -d $back/design/icons/app ]]; then ln -sfn "$back/design/icons/app" "$to/icons"; fi
        [[ -n $names ]] && echo "heavy (slot): built$names, now in $back/target/$p" >&2
        names=
    done < <(profiles)
}

# Git work in the shared clone, one at a time: concurrent fetches fight over ref locks. Without the
# slot's lock on fd 9, so nothing git leaves in the background keeps it.
{
    lock_fd 7 300 || fail "the git lock stayed busy for 5 minutes"
    # A snapshot was pushed to this clone as the ref $snapref (heavy.sh deletes it after the run).
    git -C "$main" cat-file -e "$commit^{commit}" 2>/dev/null ||
        git -C "$main" fetch --quiet --prune origin || fail "git fetch failed in $main"
    git -C "$main" cat-file -e "$commit^{commit}" 2>/dev/null || fail "$commit isn't on origin, nor pushed here"
    rm -f "$dir/slot.$slot/last"
    check_clock
    checkout_tree
    echo "$commit $branch" >"$dir/slot.$slot/last"
    if [[ -z $mac ]]; then prune; fi
} 7>>"$dir/wt/.git.lock" 9>&- </dev/null # stdin is the Mac's link: git mustn't read it

before=
if [[ -n $limit ]]; then
    clear_built
    [[ -z $low ]] || before=$(target_kb)
    : >"$dir/slot.$slot/began"
fi
cd "$tree/$subdir" || fail "no $subdir in $tree"
ready=$(now)
echo "heavy: on $(hostname) (slot $slot), $branch at ${commit:0:10}: $*" >&2

# setsid execs in place (a background job isn't a group leader): pid is the session's id.
if [[ -n $mac ]]; then low_priority=(nice -n 10); else low_priority=(setsid nice -n "$niceness"); fi
"${low_priority[@]}" env ${vars[@]+"${vars[@]}"} "$@" </dev/null 8>"$held" &
pid=$!

members() { # the run's processes that are left
    if [[ -n $mac ]]; then lsof -t "$held" 2>/dev/null; else pgrep -s "$pid"; fi
}
signal() { # NAME
    local left
    left=$(members)
    # shellcheck disable=SC2086 # one pid per word
    [[ -z $left ]] || kill "-$1" $left 2>/dev/null
}
stop() {
    signal TERM
    for _ in 1 2 3 4 5; do
        [[ -n $(members) ]] || return
        sleep 1
    done
    signal KILL
}
caller_gone() { # waits up to a second
    local rc
    if [[ -n $parent ]]; then
        sleep 0.5
        ! kill -0 "$parent" 2>/dev/null
    else
        read -r -t 1 _
        rc=$?
        ((rc > 0 && rc <= 128)) # EOF, not the 1 s timeout
    fi
}
# The Mac on battery: the run goes to the efficiency cores (background QoS), and back on the charger. In
# the slow slot it stays there. What it starts later inherits that.
background=
follow_power() {
    local p now= flag=-B
    [[ $slot == "$slow" || $(pmset -g batt 2>/dev/null) == *"'Battery Power'"* ]] && now=yes flag=-b
    [[ $now != "$background" ]] || return 0
    background=$now
    for p in $(members); do taskpolicy "$flag" -p "$p" 2>/dev/null; done
}
trap 'stop; exit 129' HUP INT TERM PIPE

# On the efficiency cores only a third of the time counts.
end=$((SECONDS + secs))
timed_out=
power_at=0
while kill -0 "$pid" 2>/dev/null; do
    if [[ -n $mac ]] && ((SECONDS >= power_at)); then
        [[ -z $background ]] || end=$((end + 20))
        follow_power
        power_at=$((SECONDS + 30))
    fi
    if ((SECONDS >= end)); then
        echo "heavy (slot): killed after ${secs}s: $*" >&2
        timed_out=yes
        stop
        break
    fi
    if caller_gone; then
        stop
        exit 129
    fi
done
wait "$pid"
rc=$?
[[ -z $timed_out ]] || rc=124
signal KILL # anything it left running would keep the slot's lock
ran=$(now)
[[ -z $back ]] || hand_back
if [[ -n $limit ]]; then
    most=$((limit * 1024 * 1024))
    # Too little free space: no bigger than it was.
    [[ -n $before ]] && ((before < most)) && most=$before
    mark_used "$dir/slot.$slot/began"
    trim "$most"
fi
# When it started, the slot, the seconds it waited for one, git took, the command took and the cleaning after it, its
# status, and what ran.
printf '%s slot=%s waited=%s git=%s run=%s after=%s status=%s %s %s: %s\n' "$started" "$slot" "${SLOT_WAITED:-?}" $((ready - began)) \
    $((ran - ready)) $(($(now) - ran)) "$rc" "$branch" "${commit:0:10}" "$*" >>"$dir/runs.log"
exit $rc