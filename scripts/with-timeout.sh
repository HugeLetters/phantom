#!/bin/bash
# Usage: scripts/with-timeout.sh SECONDS command [args...]
#
# Runs the command in its own process group and, if it's still running after SECONDS, kills the
# whole group (TERM, then KILL after 5 s). Exits with the command's status (143 or 137 when
# killed). macOS has no `timeout`.
#
# The watchdog is a polling loop in this script, not a background `sleep`: a background sleep
# outlives the script when killed out of order, keeps the script's stdout open, and so hangs any
# `| grep` or `| tail` reading it until the sleep ends.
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
set -m
"$@" &
pid=$!
end=$((SECONDS + secs))
while kill -0 "$pid" 2>/dev/null; do
    if ((SECONDS >= end)); then
        echo "with-timeout: killed after ${secs}s: $*" >&2
        kill -TERM -"$pid" 2>/dev/null
        for _ in 1 2 3 4 5; do kill -0 "$pid" 2>/dev/null || break; sleep 1; done
        kill -KILL -"$pid" 2>/dev/null
        break
    fi
    sleep 1
done
wait "$pid"
