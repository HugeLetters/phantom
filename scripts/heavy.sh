#!/bin/bash
# Usage: scripts/heavy.sh [--if-free] SECONDS command [args...]
#
# --if-free: take a slot only if one is free right now (the worker's or the Mac's, by the routing
# below); otherwise print one line and exit 75 at once, without waiting. For an optional early run
# before pushing, where CI is the fallback.
#
# Runs a heavy command (a whole test suite, a long property run, a release build) in one of the
# machine's SLOTS (2 on the Mac), waiting for a free one, for at most SECONDS, counted from when it
# has the slot. Several agents share this Mac (8 cores): each nextest run starts up to 24 test
# processes, so three at once drive the load past 300 and every timing-sensitive test fails. Slots are
# flock(2) locks on /tmp/phantom-heavy.N, released when the command ends, however it ends.
# Light cargo (fmt, metadata, tree, fetch, update, add, remove) runs at once, without a slot.
#
# An optional remote Linux worker comes first: a command Linux can run (cargo nextest, build,
# check, clippy, scripts/windows-check.sh (the Windows type-check), and cargo test unless it may reach gui's appkit or open_events) goes there when it
# answers and has a free slot; if its slots are all busy it WAITS for one, it does not take the
# Mac's slot (the Mac stays light: ten agents' overflow once drove it to load 118). The Mac runs
# only Mac-only commands, and everything when the worker is unreachable (a 3 s probe, remembered
# for a minute), taken out of use (coordination/remote.off), or can't take the tree (detached HEAD).
# Whatever runs on the Mac runs at low priority: `nice -n 10`, so the person's own apps go first, and
# on battery `taskpolicy -b` too (background QoS, only the efficiency cores, where one build took over
# 90 minutes; a slot's run changes over when the charger goes in or out), with cargo capped at CARGO_BUILD_JOBS=4 unless set. The worker runs the branch's pushed commit (scripts/remote.sh); a
# tree that isn't pushed as it is (uncommitted changes, unpushed commits) goes as a snapshot pushed over
# ssh to the worker's own clone, never to origin (the repo is public), as a throwaway ref
# refs/heavy/<branch>-<pid> there, deleted when the run ends (a killed -9 run leaves it: delete it with
# git push <host>:<dir>/phantom :refs/heavy/...). A detached HEAD stays on the Mac, loudly.
# Run from a worktree, a copy that differs from the main checkout's re-executes the main
# checkout's, so the routing is always master's; the cwd's tree is what runs. Output streams back; the exit status is the
# remote command's. A build there checks the code but leaves no binary here.
#
# On the Mac too, each slot has one worktree and one warm target for all branches (scripts/remote.sh
# runs both), in ~/Library/Caches/phantom-heavy.noindex/slot.N, at most 15 GB each, so a run on
# another branch builds only what differs. runs.log there has each run's times.
#   what runs       cargo build, check, clippy, test and nextest, from the slot's tree at HEAD, or at
#                   a snapshot of the tree, taken as the run joins the Mac's queue: later
#                   edits aren't in it
#   what comes back the programs `cargo build` made, in this worktree's target/<profile>/, as if built
#                   here (a clone: no space), and changes to files git doesn't ignore (a blessed
#                   golden file, a proptest seed, `--fix`)
#   what stays      everything else runs from this worktree, in the slot but with its own target/:
#                   scripts (install-mac.sh, package-mac.sh and their codesign), `cargo run`, a program
#                   for stills, and cargo with CARGO_TARGET_DIR, --target-dir, --manifest-path,
#                   --no-run or a path into this worktree
#   environment     the caller's; a relative PHANTOM_DATA_DIR or PHANTOM_DOWNLOAD_DIR is made absolute.
#                   stdin is empty
#
# A prerelease build (optimized, with headless runs for measurements): `cargo build
# --release`, `gui`'s feature `headless` being on by default, with PHANTOM_HEAVY_WHERE=mac to get
# the binary here; what users install is `--no-default-features` (scripts/package-*.sh, #778).
#
# The worker is set up in scripts/remote.local (git-ignored; see remote.local.example), in this
# checkout or the main one, or by PHANTOM_REMOTE_HOST, _DIR, _SLOTS and _NICE. Without a host,
# every run stays on the Mac. mac_slots= there changes how many slots the Mac has: for the machine, not
# for one run, since a run that may only use slot 1 would hold up those behind it while slot 2 is free.
# mac_overflow=600 there lets a run that has waited 600 s for the worker take a free slot of the Mac (for a
# night, say, when nobody uses it), unless it's big (is_big): that would hold the slot for the best part
# of an hour. Never if left out.
#   PHANTOM_HEAVY_WHERE=mac|remote   force one (remote refuses a Mac-only command or an unpushed tree)
#   PHANTOM_HEAVY_LOCK, _QUEUE       the Mac slots' lock path prefix (/tmp/phantom-heavy; slot N is
#                                    <prefix>.N) and the queues' folder (/tmp/phantom-heavy.queues); tests
#                                    set both to a temp dir, and the slots' folders are then <prefix>.slots
# One command shape: `-p X` (and `--package X`) on build, check, clippy and `nextest run` becomes
# `--workspace` (nextest runs only `package(X)`'s tests, `-E 'package(X)'`). Cargo unifies a
# dependency's features over the packages a command selects, so `-p gui`, `-p service` and
# `--workspace` each build tokio, objc2, windows... with other features, and a target dir that saw
# one shape rebuilt them all for the next (120-374 s). Left alone: `cargo test` (it has no filter),
# commands with target, feature or filter flags (--test, --bin, --features, -E...), and any `--workspace`
# already there. A run filtered to some of the GUI's or the service's tests gets a hint (hint_bin) that
# `--bin` builds one test program instead of all. PHANTOM_HEAVY_DRYRUN=1 prints the command that would run and exits.
# Runs wait in a queue PER TARGET (<queue>/remote/ for the worker, <queue>/mac/ for the Mac's slots), so
# a run for the worker never waits behind runs waiting for the Mac, or the other way round. In each:
# landings (scripts/land.sh: run from its worktree, land-<PR>) first, then the longest waiting; in the
# worker's, small runs go before big ones (is_big), except one that has waited two hours. A run
# starts only when no live ticket of its own target is ahead of it, so a free slot goes to the first
# in turn, not to whoever polls at the right moment. A run that leaves the worker for the Mac (it
# doesn't answer, or can't take the tree) moves its ticket to the Mac's queue, keeping its time and so
# its turn. scripts/test-heavy-queue.sh checks it.
# PROPTEST_*, NEXTEST_*, RUST_BACKTRACE, RUST_LOG and CARGO_TERM_COLOR go along to the worker.# The marker with-timeout.sh wants before it runs cargo: its commands come through here.
export PHANTOM_HEAVY=1
here=$(cd "$(dirname "$0")" && pwd)
host= dir= slots= nice= mac_slots= mac_slow_slot= mac_overflow=
main=$(git -C "$here" worktree list --porcelain 2>/dev/null | sed -n '1s/^worktree //p')
# Routing is master's, whatever branch the worktree started from: a copy that differs from the main
# checkout's hands over to it. The tree it works on is still the caller's (the cwd).
if [[ -z ${PHANTOM_HEAVY_REEXEC:-} && -n $main && $here != "$main/scripts" && -f $main/scripts/heavy.sh ]] &&
    ! { cmp -s "$0" "$main/scripts/heavy.sh" && cmp -s "$here/remote.sh" "$main/scripts/remote.sh"; }; then
    export PHANTOM_HEAVY_REEXEC=1
    exec /bin/bash "$main/scripts/heavy.sh" "$@"
fi
for f in "$here/remote.local" "$main/scripts/remote.local"; do
    if [[ -f $f ]]; then
        # shellcheck source=/dev/null
        . "$f"
        break
    fi
done
remote=${PHANTOM_REMOTE_HOST:-$host}
remote_dir=${PHANTOM_REMOTE_DIR:-$dir}
remote_slots=${PHANTOM_REMOTE_SLOTS:-${slots:-2}}
remote_nice=${PHANTOM_REMOTE_NICE:-${nice:-10}}
slots=${mac_slots:-2} slow=$mac_slow_slot
# The Mac's slot folders, and the most each may hold (GB), and the free disk space (GB) under which
# they don't grow. ~/Library/Caches isn't backed up, and Spotlight skips a *.noindex folder.
lock=${PHANTOM_HEAVY_LOCK:-/tmp/phantom-heavy}
mac_dir=${PHANTOM_HEAVY_LOCK:+$PHANTOM_HEAVY_LOCK.slots}
mac_dir=${mac_dir:-$HOME/Library/Caches/phantom-heavy.noindex}
mac_limit=15 mac_free=40
where=${PHANTOM_HEAVY_WHERE:-}
ssh_opts=(-T -o BatchMode=yes -o ConnectTimeout=3 -o ServerAliveInterval=10 -o ServerAliveCountMax=3)

if_free=
if [[ ${1:-} == --if-free ]]; then
    if_free=yes
    shift
fi
if [[ $# -lt 2 || ! $1 =~ ^[0-9]+$ ]]; then
    echo "usage: $0 [--if-free] SECONDS command [args...]" >&2
    exit 2
fi
case $where in
'' | mac | remote) ;;
*)
    echo "heavy: PHANTOM_HEAVY_WHERE is mac or remote, not '$where'" >&2
    exit 2
    ;;
esac

# The cargo subcommand of a command (`cargo +nightly fmt`, `env A=b cargo fmt`), or nothing.
cargo_sub() {
    [[ $1 == env ]] && shift
    while [[ ${1:-} == [A-Za-z_]*=* ]]; do shift; done
    [[ ${1:-} == cargo ]] || return 0
    shift
    [[ ${1:-} == +* ]] && shift
    echo "${1:-}"
}
sub=$(cargo_sub "${@:2}")

# Light cargo takes no slot and no place in the queue: three `cargo fmt` once held up the Mac's runs
# for 35 minutes. It works on the caller's own files.
case $sub in
fmt | metadata | tree | fetch | update | add | remove)
    [[ -n ${PHANTOM_HEAVY_DRYRUN:-} ]] || exec "$here/with-timeout.sh" "$@"
    ;;
esac

# The worker can be taken out of use by hand (its maintenance, a reinstall): a file
# coordination/remote.off in the main checkout, its first line the reason. Runs started after it
# exists go to the Mac, PHANTOM_HEAVY_WHERE=remote included; runs already on the worker finish.
off_file=${main:-$here/..}/coordination/remote.off
if [[ -n $remote && -e $off_file ]]; then
    echo "heavy: $remote is taken out of use ($(head -n 1 "$off_file")); running on the Mac" >&2
    remote=
    [[ $where == remote ]] && where=
fi

# One command shape (see the header): sets norm to the command with its `-p X` replaced by
# `--workspace` (and, for nextest run, a package filter), or leaves it empty when nothing changes.
norm=()
normalise() {
    local i=0 n sub run= a in_dd= pkgs=() out=() pre=() post=() filter p
    local args=("$@")
    n=${#args[@]}
    while ((i < n)); do
        case ${args[i]} in env | [A-Za-z_]*=*) out+=("${args[i]}"); i=$((i + 1)) ;; *) break ;; esac
    done
    [[ ${args[i]:-} == cargo ]] || return 0
    out+=(cargo)
    i=$((i + 1))
    if [[ ${args[i]:-} == +* ]]; then out+=("${args[i]}"); i=$((i + 1)); fi
    sub=${args[i]:-}
    case $sub in
    build | check | clippy) ;;
    nextest) [[ ${args[i + 1]:-} == run ]] || return 0; run=yes ;;
    *) return 0 ;;
    esac
    out+=("$sub")
    i=$((i + 1))
    if [[ -n $run ]]; then out+=(run); i=$((i + 1)); fi
    for ((; i < n; i++)); do
        a=${args[i]}
        if [[ -n $in_dd ]]; then post+=("$a"); continue; fi
        case $a in
        --) in_dd=yes; post+=("$a") ;;
        --workspace | --all | --exclude | --exclude=* | --manifest-path | --manifest-path=* | --test | --test=* | --bin | --bin=* | \
            --lib | --example | --example=* | --bench | --bench=* | --doc | --features | --features=* | -F | -F?* | \
            --no-default-features | --all-features | -E | --filterset | --filterset=* | --filter-expr | --filter-expr=*)
            return 0 ;;
        -p | --package) pkgs+=("${args[i + 1]:-}"); i=$((i + 1)) ;;
        -p?*) pkgs+=("${a#-p}") ;;
        --package=*) pkgs+=("${a#--package=}") ;;
        *) pre+=("$a") ;;
        esac
    done
    ((${#pkgs[@]} > 0)) || return 0
    for p in "${pkgs[@]}"; do
        [[ $p =~ ^[A-Za-z0-9_-]+$ ]] || return 0 # a spec with a version or a glob: leave it
        filter+="${filter:+ | }package($p)"
    done
    out+=(--workspace)
    [[ -n $run ]] && out+=(-E "$filter")
    norm=("${out[@]}" ${pre[@]+"${pre[@]}"} ${post[@]+"${post[@]}"})
}

# Whether a run is big, read from its command, as docs/research/build-and-test-speed.md does (change 3):
# release or `perf`, a render, a benchmark, the long profile or a set case count, the model, race or
# oracle tests, or a whole suite: no filter, or one that names only the GUI's or the service's package. A
# wrong guess changes the run's turn, and whether it may leave the worker for the Mac.
is_big() {
    whole() { [[ $1 =~ (package|deps)\(=?(gui|service)\) && ! $1 =~ (test|binary|kind)\( ]]; }
    local a prev= sub= filtered=
    [[ -z ${PROPTEST_CASES:-} ]] || return 0
    [[ $* =~ PROPTEST_CASES=|render|stills|films|bench|model_tests|race_tests|oracle ]] && return 0
    for a; do
        case $prev in
        --profile | --cargo-profile | -P) [[ $a =~ ^(release|perf|long)$ ]] && return 0 ;;
        -E | --filterset | --filter-expr)
            whole "$a" || filtered=yes
            prev=$a
            continue
            ;;
        esac
        case $a in
        --release | -r | --profile=release | --profile=perf | --profile=long | --cargo-profile=release | --cargo-profile=perf) return 0 ;;
        -E | --filterset | --filter-expr) ;;
        -E* | --filterset=* | --filter-expr=*) whole "$a" || filtered=yes ;;
        -p* | --package* | --test | --test=* | --bin | --bin=* | --lib | --doc | --example | --example=*)
            filtered=yes ;;
        -*) ;;
        nextest | test) if [[ -z $sub ]]; then sub=$a; else filtered=yes; fi ;;
        run) [[ $prev == nextest ]] || filtered=yes ;;
        *)
            # A test's name, unless it's the value of the flag before it.
            case $prev in
            --profile | --cargo-profile | -P | -j | --jobs | --build-jobs | --test-threads | --retries | --max-fail | --stress-count | --partition | \
                --run-ignored | --status-level | --final-status-level | --success-output | --failure-output | --message-format | \
                --color | --config | --target | --exclude | --features | -F) ;;
            *) [[ -z $sub ]] || filtered=yes ;;
            esac
            ;;
        esac
        prev=$a
    done
    [[ -n $sub && -z $filtered ]]
}

# A test run filtered to some of the GUI's or the service's tests builds every test program first. Only
# the person knows whether those in <package>/tests/ are wanted, so this says how to build one program,
# and changes nothing.
hint_bin() {
    local a prev= filter= p
    [[ " $* " == *" nextest run "* ]] || return 0
    for a; do
        case $a in --bin | --bin=* | --bins | --test | --test=* | --tests | --lib | --all-targets) return 0 ;; esac
        case $prev in -E | --filterset | --filter-expr) filter+=" $a" ;; esac
        case $a in -E?* | --filterset=* | --filter-expr=*) filter+=" $a" ;; esac
        prev=$a
    done
    [[ $filter == *"test("* && $filter != *"binary("* && $filter != *"kind("* && $filter != *"deps("* ]] || return 0
    case $filter in
    *"package("*"package("*) return 0 ;;
    *"package(gui)"*) p=gui ;;
    *"package(service)"*) p=service ;;
    *) return 0 ;;
    esac
    echo "heavy: hint: this builds every test program. If all the tests you want are in $p/src/, --workspace --bin phantom-$p with the same -E builds only theirs, and leaves out those in $p/tests/" >&2
}

# Whether Linux can run the command as it would here. Anything but cargo stays on the Mac (stills,
# codesign, hdiutil), as do cargo fmt (a worker may lack rustfmt) and gui's appkit and open_events
# tests: they're macOS-only and would pass on Linux by running nothing.
linux_ok() {
    local sub a narrowed= gui=yes
    shift # SECONDS
    [[ $1 == env ]] && shift
    while [[ $1 == [A-Za-z_]*=* ]]; do shift; done
    # The Windows type-check is a Linux-only script around cargo check (it stubs the C toolchain).
    [[ $1 == scripts/windows-check.sh || $1 == ./scripts/windows-check.sh ]] && return 0
    [[ $1 == cargo ]] || return 1
    shift
    [[ $1 == +* ]] && shift
    sub=$1
    shift
    for a; do
        case $a in *appkit* | *open_events* | *codesign* | *hdiutil* | --fix) return 1 ;; esac
    done
    case $sub in
    nextest | build | check | clippy) return 0 ;;
    test)
        # cargo test runs every target of the packages it picks: gui's appkit and open_events
        # too, unless the targets are narrowed or gui isn't among the packages.
        local prev=
        gui=maybe
        for a; do
            [[ $a == -- ]] && break
            case $a in
            --lib | --bins | --bin | --bin=* | --test | --test=* | --doc | --examples | --example | --example=*) narrowed=yes ;;
            esac
            case $prev in -p | --package) [[ $a == gui ]] && gui=yes || { [[ $gui == maybe ]] && gui=no; } ;; esac
            case $a in
            -pgui | --package=gui) gui=yes ;;
            -p?* | --package=*) [[ $gui == maybe ]] && gui=no ;;
            --workspace | --all) gui=yes ;;
            esac
            prev=$a
        done
        [[ -n $narrowed || $gui == no ]]
        ;;
    *) return 1 ;;
    esac
}

# Whether the worker can run this tree as it is: sets branch, commit and subdir, or why.
why=
pushed() {
    local tip
    branch=$(git symbolic-ref --quiet --short HEAD) || { why="HEAD is detached"; return 1; }
    subdir=$(git rev-parse --show-prefix)
    if [[ -n $(git status --porcelain --untracked-files=no) ]]; then
        why="uncommitted changes: commit and push them first"
        return 1
    fi
    commit=$(git rev-parse HEAD)
    tip=$(git ls-remote origin "refs/heads/$branch" 2>/dev/null | cut -f1)
    if [[ -z $tip ]]; then
        why="$branch isn't on origin: push it first"
        return 1
    fi
    if [[ $tip != "$commit" ]]; then
        why="HEAD isn't origin/$branch ($(git rev-parse --short "$tip")): push first"
        return 1
    fi
}

# A tree that isn't pushed as it is goes to the worker as a snapshot: a commit on HEAD holding the
# working tree (tracked changes and untracked, unignored files), pushed over ssh straight to the
# worker's clone (never to origin: the repo is public) as a throwaway ref refs/heavy/<branch>-<pid>,
# which is deleted there when this script ends. Not visible as a branch or PR.
snap_ref=
snap_url=
worker_url() { # the worker's clone, as a git ssh URL (scp-like: a path relative to its home, or absolute)
    local d=$remote_dir
    [[ $d == "~/"* ]] && d=${d#"~/"}
    echo "$remote:$d/phantom"
}
worker_git() { GIT_SSH_COMMAND="ssh -o BatchMode=yes -o ConnectTimeout=3" git "$@"; }
cleanup() {
    [[ -n ${ticket:-} ]] && rm -f "$ticket"
    [[ -n $snap_ref ]] && worker_git push -q "$snap_url" ":$snap_ref" >/dev/null 2>&1
    return 0
}
trap cleanup EXIT
trap 'exit 143' HUP INT TERM
# Sets commit to one holding the working tree, in this repo.
commit_tree() {
    local idx tree
    idx=$(mktemp "${TMPDIR:-/tmp}/phantom-heavy-index.XXXXXX") || return 1
    rm -f "$idx"
    tree=$(
        export GIT_INDEX_FILE=$idx
        git read-tree HEAD && git add -A -- "$(git rev-parse --show-toplevel)" >/dev/null 2>&1 && git write-tree
    )
    rm -f "$idx"
    [[ -n $tree ]] || { why="couldn't snapshot the tree"; return 1; }
    commit=$(git commit-tree "$tree" -p HEAD -m "heavy.sh snapshot of $branch") || { why="couldn't snapshot the tree"; return 1; }
}
snapshot() {
    commit_tree || return 1
    snap_ref=refs/heavy/${branch//[^A-Za-z0-9._-]/_}-$$
    snap_url=$(worker_url)
    if ! worker_git push -q "$snap_url" "$commit:$snap_ref" >/dev/null 2>&1; then
        snap_ref=
        why="couldn't push the snapshot to $remote"
        return 1
    fi
    return 0
}

# Sets branch, commit and subdir for the worker: the pushed commit, else a snapshot of the tree.
# Returns 1 with why when neither works.
prepare() {
    local reason
    pushed && return 0
    reason=$why
    [[ $why == "HEAD is detached" ]] && return 1
    echo "heavy: $reason; running a snapshot of the tree on $remote (commit and push to run the commit itself)" >&2
    snapshot
}

# The worker may be off: a 3 s connect timeout, and 10 s for the whole probe, in case it answers
# but stalls.
reachable() {
    "$here/with-timeout.sh" 10 ssh -n "${ssh_opts[@]}" "$remote" true >/dev/null 2>&1
}

# One try on the worker: 75 when its slots are busy, 76 when the run couldn't be set up, else the
# command's status. stdin is a line a second while this script lives: when the ssh or this script
# is killed, the worker sees EOF and kills the run.
on_remote() {
    local secs=$1 name vars=() q a
    shift
    for name in $(compgen -e); do
        case $name in PROPTEST_* | NEXTEST_* | RUST_BACKTRACE | RUST_LOG | CARGO_TERM_COLOR) vars+=("$name=${!name}") ;; esac
    done
    vars+=(PHANTOM_HEAVY=1)
    q="SLOT_WAITED=$(($(date +%s) - came)) bash -c $(printf %q "$(cat "$here/remote.sh")") remote"
    for a in "$remote_slots" "$remote_nice" "$remote_dir" "$secs" "$branch" "$commit" "${subdir:-.}" "${snap_ref:--}" ${vars[@]+"${vars[@]}"} -- "$@"; do
        q+=" $(printf %q "$a")"
    done
    { while kill -0 $$ 2>/dev/null && echo; do sleep 1; done; } 2>/dev/null | ssh "${ssh_opts[@]}" "$remote" "$q"
    return "${PIPESTATUS[1]}"
}

# Whether a command may run on the Mac from a slot's tree instead of the caller's: a cargo run of this
# repo whose results are what it prints, what `cargo build` leaves in target/, or changes to files git
# knows of (hand_back in remote.sh). The rest stays in the caller's tree: scripts (install-mac.sh,
# package-mac.sh), `cargo run`, stills, and cargo told where to build or what to leave there.
slot_ok() {
    local a top common
    [[ -z ${CARGO_TARGET_DIR:-} ]] || return 1
    case $sub in build | check | clippy | nextest | test) ;; *) return 1 ;; esac
    [[ " $* " != *" nextest archive "* ]] || return 1
    top=$(git rev-parse --show-toplevel 2>/dev/null) && common=$(git rev-parse --git-common-dir) &&
        [[ $(cd "$common" && pwd -P) == "$(cd "$main/.git" 2>/dev/null && pwd -P)" ]] || return 1
    for a; do
        case $a in
        --) break ;;
        CARGO_TARGET_DIR=* | --target-dir* | --manifest-path* | --artifact-dir* | --no-run | *"$top"*) return 1 ;;
        esac
    done
}

# Sets branch, commit and subdir for a slot of the Mac: HEAD, or a snapshot of the tree as it is now.
# The slots' trees are worktrees of this repo, so nothing is pushed.
prepare_mac() {
    branch=$(git symbolic-ref --quiet --short HEAD) || branch=detached-$(basename "$(git rev-parse --show-toplevel)")
    subdir=$(git rev-parse --show-prefix)
    commit=$(git rev-parse HEAD) || return 1
    [[ -z $(git status --porcelain) ]] || commit_tree
}

# One run in a slot's tree: 75 when no slot is free, 76 when it couldn't be set up. In the
# background, so a signal that ends this script is taken at once; the run then stops too.
in_slot() {
    local name vars=("CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}")
    # A relative path is the caller's folder's, which the run isn't in.
    for name in PHANTOM_DATA_DIR PHANTOM_DOWNLOAD_DIR; do
        [[ -n ${!name:-} && ${!name} != /* ]] && vars+=("$name=$PWD/${!name}")
    done
    SLOT_REPO=$main SLOT_LOCK=$lock SLOT_TICKET=$ticket SLOT_PARENT=$$ SLOT_LIMIT=$mac_limit SLOT_FREE=$mac_free SLOT_SLOW=$slow \
        SLOT_WAITED=$(($(date +%s) - came)) \
        SLOT_BACK=$(git rev-parse --show-toplevel) SLOT_BUILD=$([[ $sub == build ]] && echo yes) \
        /bin/bash "$here/remote.sh" "$slots" 0 "$mac_dir" "$1" "$branch" "$commit" "${subdir:-.}" - "${vars[@]}" -- "${@:2}" &
    wait $!
}

# One try on the Mac's slots: returns only if all are taken, or if a run is ahead in the queue. The
# ticket is touched each pass, and removed once a slot is held, so a long run doesn't keep it live.
on_mac() {
    local s rc
    ((slots > 0)) || return 0
    goto mac
    touch "$ticket"
    n=$(ahead)
    ((n == 0)) || return 0
    if [[ -n $from_slot ]]; then
        in_slot "$@"
        rc=$?
        [ $rc -eq 75 ] && return 0
        [ $rc -ne 76 ] && exit $rc
        echo "heavy: no slot folder could be set up; building in this worktree's own target/" >&2
        from_slot=
        touch "$ticket"
    fi
    local low_priority battery=
    [[ $(pmset -g batt 2>/dev/null) == *"'Battery Power'"* ]] && battery=yes
    # The slow slot last. On the efficiency cores a run gets three times as long, as remote.sh has it.
    for s in $(seq "$slots" | grep -vx "$slow") $(seq "$slots" | grep -x "$slow"); do
        low_priority=(nice -n 10)
        set -- "$secs" "${@:2}"
        if [[ -n $battery || $s == "$slow" ]]; then
            low_priority=(taskpolicy -b nice -n 10)
            set -- $((secs * 3)) "${@:2}"
        fi
        # -t 0: don't wait for this slot; 75 (EX_TEMPFAIL) means it's taken. -k: a lock file that's
        # removed keeps nobody out.
        lockf -k -s -t 0 "$lock.$s" bash -c 'rm -f "$0"; exec "$@"' "$ticket" env "CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}" "${low_priority[@]}" "$here/with-timeout.sh" "$@"
        rc=$?
        [ $rc -ne 75 ] && exit $rc
    done
}

secs=$1
normalise "${@:2}"
if ((${#norm[@]} > 0)); then
    echo "heavy: one command shape: ${norm[*]}" >&2
    set -- "$secs" "${norm[@]}"
fi
hint_bin "${@:2}"
if [[ -n ${PHANTOM_HEAVY_DRYRUN:-} ]]; then
    echo "${*:2}"
    exit 0
fi

# The worker, if it can take the run: sets use_remote to yes or no. A worker that failed its probe
# in the last minute (down_file) is skipped without even the git check: the run goes to the Mac.
down_file=/tmp/phantom-heavy.down.${remote//[^A-Za-z0-9]/_}
up=
prepared= # whether the worker can have the tree (prepare)
next_probe=0
use_remote=no
if [[ -n $remote && $where != mac ]]; then
    if ! linux_ok "$@"; then
        if [[ $where == remote ]]; then
            echo "heavy: this command runs on the Mac only: ${*:2}" >&2
            exit 2
        fi
    else
        use_remote=yes
        if [[ $where != remote && -n $(find "$down_file" -mmin -1 2>/dev/null) ]]; then
            next_probe=$((SECONDS + 60))
        fi
    fi
fi
if [[ -n $remote && -z $remote_dir ]]; then
    echo "heavy: a remote host ($remote) needs its folder too: dir= in scripts/remote.local, or PHANTOM_REMOTE_DIR" >&2
    exit 2
fi
if [[ $where == remote ]]; then
    if [[ -z $remote ]]; then
        echo "heavy: no remote worker set up (scripts/remote.local.example)" >&2
        exit 2
    fi
    if ! reachable; then
        echo "heavy: $remote doesn't answer" >&2
        exit 2
    fi
    if ! prepare; then
        echo "heavy: can't run on $remote: $why" >&2
        exit 2
    fi
    prepared=yes
    slots=0
fi

# The worker comes first for what Linux can run, and busy means waiting; the Mac takes only what
# Linux can't, or everything when the worker doesn't answer. A failed probe is remembered for a minute across runs (down_file), so an
# offline worker costs one 3 s probe a minute, not one per run.

# The queues: a folder per target (remote, mac), a file per waiting run, named by its turn, when it came
# and its pid, which breaks a tie between runs queued in the same second. The turn is 0 for a landing,
# else 1, or 2 for a big run in the worker's queue, which small runs so pass, until it has waited two
# hours: it then takes the turn it would have had without that rule, before all that came after it.
# Each run touches its own every second, so a file untouched for 20 s is a run that was killed, and is
# passed over. Only the first in turn tries its target.
# The names' order is all that runs agree on: a copy of this script from before the turn 2, still
# waiting when this one arrives, names itself 1 and sorts the same names the same way.
queue=${PHANTOM_HEAVY_QUEUE:-/tmp/phantom-heavy.queues}
turn=1
[[ $PWD =~ /land-[0-9]+$ ]] && turn=0
big=
((turn == 1)) && is_big "${@:2}" && big=yes
came=$(date +%s)
target=
ticket=
goto() { # join the queue of a target, or move there (or to a new turn) keeping when it came
    local t=$turn to
    [[ $1 == remote && -n $big ]] && (($(date +%s) - came < 7200)) && t=2
    to=$queue/$1/$t-$came-$(printf %07d $$)
    [[ $to == "$ticket" ]] && return 0
    mkdir -p "$queue/$1"
    [[ -n $ticket && -e $ticket ]] && mv -f "$ticket" "$to"
    target=$1
    ticket=$to
}
ahead() { # how many wait ahead of this run, in its target's queue
    local f n=0
    for f in $(find "$queue/$target" -type f -mtime -20s 2>/dev/null); do
        [[ $f < $ticket ]] && n=$((n + 1))
    done
    echo "$n"
}
if [[ $use_remote == yes ]]; then goto remote; else goto mac; fi
from_slot= mac_ready=
find "$queue" -type f -mmin +10 -delete 2>/dev/null # leftovers of runs killed -9; the 20 s rule already passes them over
said=-60
drops=0
while :; do
    busy=
    if [[ $use_remote == yes ]] && ((SECONDS >= next_probe)); then
        if [[ $where != remote && -z $up ]] && ! reachable; then
            [[ -e $down_file ]] || echo "heavy: $remote doesn't answer; using the Mac, trying it again each minute" >&2
            touch "$down_file"
            next_probe=$((SECONDS + 60))
        else
            up=yes
            rm -f "$down_file"
            if [[ -z $prepared ]] && ! prepare; then
                echo "heavy: RUNNING ON THE MAC, not $remote: $why. Commit and push to use the laptop." >&2
                use_remote=no
                continue
            fi
            prepared=yes
            goto remote
            touch "$ticket"
            n=$(ahead)
            if ((n > 0)); then
                rc=75
            else
                # It takes a free slot within a second or two, and its turn ends then; an answer of
                # "busy" comes sooner, and keeps it.
                (sleep 4 && rm -f "$ticket") >/dev/null 2>&1 &
                leave=$!
                disown
                tried=$SECONDS
                on_remote "$@"
                rc=$?
                # ssh's own failure (a connection reset under load), before the run could start.
                if ((rc == 255 && SECONDS - tried < 10 && ++drops <= 5)); then
                    echo "heavy: the connection to $remote failed; trying again" >&2
                    rc=75
                    up=
                elif ((rc == 75)); then
                    drops=0
                fi
                if [[ $rc == 75 ]]; then
                    kill "$leave" 2>/dev/null
                    touch "$ticket"
                else
                    rm -f "$ticket"
                fi
            fi
            case $rc in
            75) busy=yes ;;
            76)
                [[ $where == remote ]] && exit 76
                use_remote=no
                ;;
            *) exit $rc ;;
            esac
        fi
    fi
    # A worker with busy slots means waiting for it, not the Mac's slot, unless mac_overflow= says how
    # long: then a run that isn't big also tries the Mac each pass, keeping its time in both queues.
    [[ -n $busy && -n $mac_overflow && -z $big && $where != remote ]] && (($(date +%s) - came >= mac_overflow)) && busy=
    if [[ -z $busy ]]; then
        if [[ -z $mac_ready ]]; then
            mac_ready=yes
            if ((slots > 0)) && slot_ok "${@:2}" && { [[ -n ${commit:-} ]] || prepare_mac; }; then from_slot=yes; fi
        fi
        on_mac "$@"
    fi
    if [[ -n $if_free ]]; then
        echo "heavy: no free slot right now; skipped (--if-free), rely on CI" >&2
        exit 75
    fi
    if ((SECONDS >= said + 60)); then
        said=$SECONDS
        echo "heavy: waiting for a free slot (${SECONDS}s, ${n:-0} ahead)" >&2
    fi
    if [[ -n $busy ]]; then
        # The first in turn asks the worker again every 2 s; the others watch the queue.
        sleep $((n > 0 ? 1 : 2))
    else
        sleep 5
    fi
done
