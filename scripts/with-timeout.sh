#!/bin/bash
# Usage: scripts/with-timeout.sh SECONDS command [args...]
#
# Runs the command under GNU timeout (gtimeout from coreutils, else timeout): in its own process group,
# which is killed (TERM, then KILL after 5 s) if the command is still running after SECONDS. Exits
# with the command's status (124 when the limit killed it, 137 if it needed KILL). Older macOS has no
# timeout: brew install coreutils.
#
# Refuses cargo build, test, nextest, clippy, run, check and bench unless scripts/heavy.sh started
# it (PHANTOM_HEAVY is set): heavy.sh picks the laptop or a Mac slot, and a bare run takes no
# slot and overloads the Mac. Cheap cargo (fmt, metadata) and everything else pass.
# Run from a worktree, a copy that differs from the main checkout's runs that one instead, so the
# guard is master's too (the cwd stays).
here=$(cd "$(dirname "$0")" && pwd)
if [[ -z ${PHANTOM_TIMEOUT_REEXEC:-} ]]; then
    main=$(git -C "$here" worktree list --porcelain 2>/dev/null | sed -n '1s/^worktree //p')
    if [[ -n $main && $here != "$main/scripts" && -f $main/scripts/with-timeout.sh ]] &&
        ! cmp -s "$0" "$main/scripts/with-timeout.sh"; then
        export PHANTOM_TIMEOUT_REEXEC=1
        exec /bin/bash "$main/scripts/with-timeout.sh" "$@"
    fi
fi
secs=$1
shift
cargo_sub() {
    local a
    for a; do
        case $a in
        env | [A-Za-z_]*=* | +*) ;;
        cargo) return 0 ;;
        *) return 1 ;;
        esac
    done
    return 1
}
if [[ -z ${PHANTOM_HEAVY:-} ]] && cargo_sub "$@"; then
    sub=
    seen=
    for a; do
        if [[ -n $seen ]]; then
            [[ $a == +* ]] || { sub=$a; break; }
        elif [[ $a == cargo ]]; then
            seen=1
        fi
    done
    case $sub in
    build | b | test | t | nextest | clippy | run | r | check | c | bench)
        echo "with-timeout: refusing 'cargo $sub' outside scripts/heavy.sh: run it as scripts/heavy.sh $secs cargo $sub ... (it picks the laptop or a Mac slot)" >&2
        exit 2
        ;;
    esac
fi
# GNU timeout (Homebrew: `brew install coreutils`, installed as gtimeout) starts the command in a
# process group of its own and signals the whole group: TERM at the limit, KILL 5 s later.
t=$(command -v gtimeout || command -v timeout) || {
    echo "with-timeout: needs GNU timeout: brew install coreutils" >&2
    exit 2
}
"$t" -k 5 "$secs" "$@"
rc=$?
((rc == 124)) && echo "with-timeout: killed after ${secs}s: $*" >&2
exit $rc
