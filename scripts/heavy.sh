#!/bin/bash
# Usage: scripts/heavy.sh SECONDS command [args...]
#
# Runs a heavy command (a whole test suite, a long property run, a release build) in one of the
# machine's SLOTS (default 2), waiting for a free one, then under scripts/with-timeout.sh SECONDS.
# Several agents share this Mac (8 cores): each nextest run starts up to 24 test processes, so three
# at once drive the load past 300 and every timing-sensitive test fails. The timeout starts once a
# slot is held. Slots are lockf(1) locks on /tmp/phantom-heavy.N, released when the command ends,
# however it ends.
#
# The laptop takes the overflow: a command Linux can run (cargo nextest, build, check, clippy, and
# cargo test unless it may reach gui's appkit or open_events) goes there when both Mac slots are
# taken, if the laptop answers and has a free slot of its own; until one of either frees, it waits.
# The laptop runs the branch's pushed commit (scripts/heavy-laptop.sh), so the working tree must
# match it: no changes to tracked files, HEAD pushed as origin's branch. heavy.sh pushes nothing
# itself, since a push publishes work in progress to the PR and its reviewers; a tree that doesn't
# match keeps the run on the Mac. Output streams back; the exit status is the remote command's.
#
#   PHANTOM_HEAVY_WHERE=mac|laptop   force one (laptop refuses a Mac-only command or an unpushed tree)
#   PHANTOM_HEAVY_SLOTS              Mac slots (2)
#   PHANTOM_HEAVY_LAPTOP             ssh host (hp-laptop); empty: never the laptop
#   PHANTOM_HEAVY_LAPTOP_SLOTS       laptop slots (2)
# PROPTEST_*, NEXTEST_*, RUST_BACKTRACE, RUST_LOG and CARGO_TERM_COLOR go along to the laptop.
slots=${PHANTOM_HEAVY_SLOTS:-2}
where=${PHANTOM_HEAVY_WHERE:-}
laptop=${PHANTOM_HEAVY_LAPTOP-hp-laptop}
laptop_slots=${PHANTOM_HEAVY_LAPTOP_SLOTS:-2}
here=$(cd "$(dirname "$0")" && pwd)
ssh_opts=(-T -o BatchMode=yes -o ConnectTimeout=3 -o ServerAliveInterval=10 -o ServerAliveCountMax=3)

if [[ $# -lt 2 || ! $1 =~ ^[0-9]+$ ]]; then
    echo "usage: $0 SECONDS command [args...]" >&2
    exit 2
fi
case $where in
'' | mac | laptop) ;;
*)
    echo "heavy: PHANTOM_HEAVY_WHERE is mac or laptop, not '$where'" >&2
    exit 2
    ;;
esac

# Whether Linux can run the command as it would here. Anything but cargo stays on the Mac (stills,
# codesign, hdiutil), as do cargo fmt (no rustfmt on the laptop) and gui's appkit and open_events
# tests: they're macOS-only and would pass on Linux by running nothing.
linux_ok() {
    local sub a narrowed= gui=yes
    shift # SECONDS
    [[ $1 == env ]] && shift
    while [[ $1 == [A-Za-z_]*=* ]]; do shift; done
    [[ $1 == cargo ]] || return 1
    shift
    [[ $1 == +* ]] && shift
    sub=$1
    shift
    for a; do
        case $a in *appkit* | *open_events* | *codesign* | *hdiutil*) return 1 ;; esac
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

# Whether the laptop can run this tree: sets branch, commit and subdir, or why.
why=
pushed() {
    local tip
    branch=$(git symbolic-ref --quiet --short HEAD) || { why="HEAD is detached"; return 1; }
    if [[ -n $(git status --porcelain --untracked-files=no) ]]; then
        why="uncommitted changes: commit and push them first"
        return 1
    fi
    commit=$(git rev-parse HEAD)
    subdir=$(git rev-parse --show-prefix)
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

reachable() {
    ssh -n "${ssh_opts[@]}" "$laptop" true 2>/dev/null
}

# One try on the laptop: 75 when its slots are busy, 76 when the run couldn't be set up, else the
# command's status. stdin is a line a second while this script lives: when the ssh or this script
# is killed, the laptop sees EOF and kills the run.
on_laptop() {
    local secs=$1 name vars=() q a
    shift
    for name in $(compgen -e); do
        case $name in PROPTEST_* | NEXTEST_* | RUST_BACKTRACE | RUST_LOG | CARGO_TERM_COLOR) vars+=("$name=${!name}") ;; esac
    done
    q="bash -c $(printf %q "$(cat "$here/heavy-laptop.sh")") heavy-laptop"
    for a in "$laptop_slots" "$secs" "$branch" "$commit" "${subdir:-.}" ${vars[@]+"${vars[@]}"} -- "$@"; do
        q+=" $(printf %q "$a")"
    done
    { while kill -0 $$ 2>/dev/null && echo; do sleep 1; done; } 2>/dev/null | ssh "${ssh_opts[@]}" "$laptop" "$q"
    return "${PIPESTATUS[1]}"
}

# One try on the Mac's slots: returns only if all are taken.
on_mac() {
    local s rc
    for ((s = 1; s <= slots; s++)); do
        # -t 0: don't wait for this slot; 75 (EX_TEMPFAIL) means it's taken.
        lockf -s -t 0 "/tmp/phantom-heavy.$s" "$here/with-timeout.sh" "$@"
        rc=$?
        [ $rc -ne 75 ] && exit $rc
    done
}

# The laptop, if it can take the run: sets use_laptop to yes or no, the first time it matters.
use_laptop=
if [[ -z $laptop ]] || ! linux_ok "$@"; then
    if [[ $where == laptop ]]; then
        echo "heavy: this command runs on the Mac only: $*" >&2
        exit 2
    fi
    use_laptop=no
elif [[ $where == mac ]]; then
    use_laptop=no
fi
if [[ $where == laptop ]]; then
    if ! pushed; then
        echo "heavy: can't run on $laptop: $why" >&2
        exit 2
    fi
    if ! reachable; then
        echo "heavy: $laptop doesn't answer" >&2
        exit 2
    fi
    use_laptop=yes
    slots=0
fi

waited=0
next_probe=0
while :; do
    on_mac "$@"
    if [[ -z $use_laptop ]]; then
        if pushed; then use_laptop=yes; else
            echo "heavy: the Mac's slots are taken; not using $laptop: $why" >&2
            use_laptop=no
        fi
    fi
    if [[ $use_laptop == yes ]] && ((SECONDS >= next_probe)); then
        if [[ $where != laptop ]] && ! reachable; then
            ((next_probe == 0)) && echo "heavy: $laptop doesn't answer; trying it again each minute" >&2
            next_probe=$((SECONDS + 60))
        else
            on_laptop "$@"
            rc=$?
            case $rc in
            75) ;;
            76)
                [[ $where == laptop ]] && exit 76
                use_laptop=no
                ;;
            *) exit $rc ;;
            esac
        fi
    fi
    if ((waited % 60 == 0)); then echo "heavy: waiting for a free slot (${waited}s)" >&2; fi
    sleep 5
    waited=$((waited + 5))
done
