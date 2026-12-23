#!/bin/bash
# Usage: scripts/test-heavy-queue.sh
#
# Checks heavy.sh's queues (one per target: the worker, the Mac's slot; neither blocks the other): with the one slot taken, a landing
# goes first, then runs in the order they came; --if-free doesn't jump the queue; a killed run's place
# is passed over; a remote run isn't blocked by an older Mac waiter, nor the reverse; a run that falls back
# from the worker to the Mac keeps its turn; a dropped connection is tried again; a run that ends leaves no ticket. No worker
# needed: a stand-in for ssh holds the worker's slot, a stand-in for cargo the Mac's (with temp lock
# paths, never the real /tmp/phantom-heavy.N), and the repo is a throwaway one, whose remote.local gives
# the Mac one slot. Also: without it the Mac has two; which runs wait for no slot, and which run from
# the slot's tree.
set -u
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/phantom-queue-test.XXXXXX") && tmp=$(cd "$tmp" && pwd -P) || exit 1
trap 'kill $(jobs -p) 2>/dev/null; rm -rf "$tmp"' EXIT
export T=$tmp PHANTOM_HEAVY_QUEUE=$tmp/queue PHANTOM_HEAVY_LOCK=$tmp/lock PHANTOM_REMOTE_HOST=queue-test PHANTOM_REMOTE_DIR=/d PATH=$tmp/bin:$PATH
unset PHANTOM_HEAVY_WHERE PHANTOM_HEAVY_REEXEC
mkdir -p "$tmp/bin" "$tmp/queue/remote" "$tmp/queue/mac" "$tmp/repo/scripts"
cat >"$tmp/bin/ssh" <<'EOF'
#!/bin/bash
[[ ${!#} == true ]] && { [[ -e $T/down ]] && exit 1; exit 0; }
mkdir "$T/dropped" 2>/dev/null && exit 255 # the first connection
mkdir "$T/slot" 2>/dev/null || exit 75
echo "$RUN" >>"$T/order"
while [[ ! -e $T/go ]]; do sleep 0.1; done
rmdir "$T/slot"
EOF
chmod +x "$tmp/bin/ssh"
cp "$here"/{heavy,remote,with-timeout}.sh "$tmp/repo/scripts/"
cd "$tmp/repo" || exit 1
git init -q -b main && git config user.email t@example.com && git config user.name t
printf '/target*\n/scripts/remote.local\n' >.gitignore
git add -A && git commit -qm x && echo mac_slots=1 >scripts/remote.local && git init -q --bare "$tmp/origin" && git remote add origin "$tmp/origin"
git worktree add -q -b l "$tmp/land-7" && git push -q origin main l || exit 1

until_ok() { # at most 20 s
    local i
    for ((i = 0; i < 200; i++)); do "$@" && return; sleep 0.1; done
    echo "BAD  never: $*"
    exit 1
}
waiting() { [[ $(find "$tmp/queue" -type f | wc -l) -eq $1 ]]; }
run() { RUN=$1 scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1 & }

run first
until_ok test -e "$tmp/order"
until_ok waiting 0
touch -t "$(date -v-5M +%Y%m%d%H%M)" "$tmp/queue/remote/0-1-1" # killed while it waited (not old enough to be swept)
run a
until_ok waiting 2
sleep 1 # places are by the second
run b
until_ok waiting 3
(cd "$tmp/land-7" && RUN=landing scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1) &
until_ok waiting 4
RUN=if-free scripts/heavy.sh --if-free 60 cargo check >>"$tmp/log" 2>&1
[[ $? == 75 ]] || { echo "BAD  --if-free took a slot others wait for"; exit 1; }
touch "$tmp/go"
all() { [[ $(wc -l <"$tmp/order") -eq 4 ]]; }
until_ok all
wait
got=$(tr '\n' ' ' <"$tmp/order")
[[ $got == "first landing a b " ]] || { echo "BAD  order: $got"; cat "$tmp/log"; exit 1; }
waiting 1 || { echo "BAD  a run that ended keeps its place"; exit 1; }
echo "ok   order: $got"

# The Mac's slot: the same queue, with PHANTOM_HEAVY_WHERE=mac. The stand-in cargo holds the slot
# until $tmp/go2.
cat >"$tmp/bin/cargo" <<'EOF'
#!/bin/bash
echo "$RUN" >>"$T/morder"
while [[ ! -e $T/go2 ]]; do sleep 0.1; done
EOF
chmod +x "$tmp/bin/cargo"
export PHANTOM_HEAVY_WHERE=mac
find "$tmp/queue" -type f -delete
mrun() { RUN=$1 scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1 & }
mrun m-first
until_ok test -e "$tmp/morder"
until_ok waiting 0 # a run holding the slot has no ticket
mrun m-a
until_ok waiting 1
sleep 1
mrun m-killed
until_ok waiting 2
killed=$!
sleep 1
mrun m-b
until_ok waiting 3
sleep 1
mrun m-c
until_ok waiting 4
(cd "$tmp/land-7" && RUN=m-landing scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1) &
until_ok waiting 5
kill -9 "$killed" # no trap runs: its ticket goes stale, and must not block the others
RUN=m-if-free scripts/heavy.sh --if-free 60 cargo check >>"$tmp/log" 2>&1
[[ $? == 75 ]] || { echo "BAD  --if-free took the Mac's slot others wait for"; exit 1; }
sleep 1
[[ $(wc -l <"$tmp/morder") -eq 1 ]] || { echo "BAD  a second run took the held slot"; exit 1; }
touch "$tmp/go2"
mall() { [[ $(wc -l <"$tmp/morder") -eq 5 ]]; }
until_ok mall
for p in $(jobs -p); do [[ $p == "$killed" ]] || wait "$p"; done
got=$(tr '\n' ' ' <"$tmp/morder")
[[ $got == "m-first m-landing m-a m-b m-c " ]] || { echo "BAD  Mac order: $got"; cat "$tmp/log"; exit 1; }
left=$(find "$tmp/queue" -type f | wc -l)
[[ $left -le 1 ]] || { echo "BAD  Mac runs left $left tickets"; ls "$tmp/queue"; exit 1; }
echo "ok   Mac order: $got"

# Per target: the Mac's slot is held and a Mac run waits; a remote run goes through at once.
rm -f "$tmp/go2" "$tmp/go3" "$tmp/order" "$tmp/morder"
find "$tmp/queue" -type f -delete
sed -i.bak 's/go2/go3/' "$tmp/bin/cargo" && rm -f "$tmp/bin/cargo.bak"
touch "$tmp/go" # the worker's stand-in finishes at once
export PHANTOM_HEAVY_WHERE=mac
mrun x-holder
until_ok test -e "$tmp/morder"
sleep 1
mrun x-mac-waiter
until_ok waiting 1
PHANTOM_HEAVY_WHERE=remote RUN=x-remote scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1
[[ $(cat "$tmp/order" 2>/dev/null) == x-remote ]] || { echo "BAD  a remote run waited behind a Mac waiter"; cat "$tmp/log"; exit 1; }
echo "ok   a remote run isn't blocked by an older Mac waiter"
# The reverse: the worker's slot is held and a remote run waits; a Mac run takes the free Mac slot.
touch "$tmp/go3"
for p in $(jobs -p); do wait "$p"; done
rm -f "$tmp/go" "$tmp/go3" "$tmp/order" "$tmp/morder"
find "$tmp/queue" -type f -delete
unset PHANTOM_HEAVY_WHERE
RUN=y-holder scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1 &
until_ok test -e "$tmp/order"
sleep 1
RUN=y-remote-waiter scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1 &
until_ok waiting 1
PHANTOM_HEAVY_WHERE=mac RUN=y-mac scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1
[[ $(cat "$tmp/morder" 2>/dev/null) == y-mac ]] || { echo "BAD  a Mac run waited behind a remote waiter"; cat "$tmp/log"; exit 1; }
echo "ok   a Mac run isn't blocked by an older remote waiter"
touch "$tmp/go"
for p in $(jobs -p); do wait "$p"; done

# Two runs queued in the same second get distinct tickets and keep their order (the pid breaks the tie).
rm -f "$tmp/go3" "$tmp/order" "$tmp/morder"
find "$tmp/queue" -type f -delete
printf '#!/bin/bash\n[[ $* == +%%s ]] && { echo 1000; exit 0; }\nexec /bin/date "$@"\n' >"$tmp/bin/date"
chmod +x "$tmp/bin/date"
PHANTOM_HEAVY_WHERE=mac RUN=s-holder scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1 &
until_ok test -e "$tmp/morder"
PHANTOM_HEAVY_WHERE=mac RUN=s-1 scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1 &
until_ok waiting 1
PHANTOM_HEAVY_WHERE=mac RUN=s-2 scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1 &
until_ok waiting 2
[[ $(find "$tmp/queue" -type f -name '1-1000-*' | wc -l) -eq 2 ]] || { echo "BAD  same-second runs share a ticket"; ls "$tmp/queue/mac"; exit 1; }
touch "$tmp/go3"
same() { [[ $(wc -l <"$tmp/morder") -eq 3 ]]; }
until_ok same
for p in $(jobs -p); do wait "$p"; done
rm -f "$tmp/bin/date"
got=$(tr '\n' ' ' <"$tmp/morder")
[[ $got == "s-holder s-1 s-2 " ]] || { echo "BAD  same-second order: $got"; cat "$tmp/log"; exit 1; }
echo "ok   same-second runs keep distinct tickets and their order: $got"

# A fallback keeps its turn: the Mac's slot is held; f (older) starts for the worker, which is down,
# so it joins the Mac's queue with its own time; a younger Mac-only run must not pass it.
rm -f "$tmp/go" "$tmp/go3" "$tmp/order" "$tmp/morder"
find "$tmp/queue" -type f -delete
touch "$tmp/down"
rm -f /tmp/phantom-heavy.down.queue_test
PHANTOM_HEAVY_WHERE=mac RUN=f-holder scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1 &
until_ok test -e "$tmp/morder"
sleep 1
RUN=f-fallback scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1 &
macq() { [[ $(find "$tmp/queue/mac" -type f | wc -l) -eq 1 ]]; }
until_ok macq
sleep 1
PHANTOM_HEAVY_WHERE=mac RUN=f-young scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1 &
until_ok waiting 2
[[ $(find "$tmp/queue/remote" -type f | wc -l) -eq 0 ]] || { echo "BAD  a fallback left a ticket in the worker's queue"; exit 1; }
touch "$tmp/go3"
fall() { [[ $(wc -l <"$tmp/morder") -eq 3 ]]; }
until_ok fall
for p in $(jobs -p); do wait "$p"; done
rm -f /tmp/phantom-heavy.down.queue_test "$tmp/down"
got=$(tr '\n' ' ' <"$tmp/morder")
[[ $got == "f-holder f-fallback f-young " ]] || { echo "BAD  fallback order: $got"; cat "$tmp/log"; exit 1; }
echo "ok   a fallback keeps its turn: $got"

# The Mac has two slots, remote.local's mac_slots= when it's there: for every run, so none that may use
# slot 2 waits behind one that may not (PHANTOM_HEAVY_SLOTS, which set it for one run, is ignored).
holds() { # holds N [VAR=value]: start two Mac runs, wait, and check N of them hold a slot
    local n=$1 p
    rm -f "$tmp/go3" "$tmp/morder"
    for r in n-1 n-2; do
        env "${@:2}" PHANTOM_HEAVY_WHERE=mac RUN=$r scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1 &
        sleep 1
    done
    sleep 2
    got=$(wc -l <"$tmp/morder")
    touch "$tmp/go3"
    for p in $(jobs -p); do wait "$p"; done
    find "$tmp/queue" -type f -delete
    [[ $got -eq $n ]] || { echo "BAD  $n Mac slots expected, ${got} runs held one ($*)"; cat "$tmp/log"; exit 1; }
}
holds 1
holds 1 PHANTOM_HEAVY_SLOTS=2
rm scripts/remote.local
holds 2
holds 2 PHANTOM_HEAVY_SLOTS=1
echo "ok   the Mac has two slots, or mac_slots= of remote.local"

# Light cargo: at once, in the caller's tree, with both slots held and runs waiting.
cat >"$tmp/bin/cargo" <<'EOF'
#!/bin/bash
echo "$RUN|$PWD|${CARGO_TARGET_DIR:-}|${PHANTOM_DATA_DIR:-}|$(cat edited 2>/dev/null)|$*" >>"$T/where"
[[ $RUN == hold* ]] || exit 0
while [[ ! -e $T/go4 ]]; do sleep 0.1; done
EOF
export PHANTOM_HEAVY_WHERE=mac
tree=$tmp/lock.slots/slot
RUN=hold-1 scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1 &
RUN=hold-2 scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1 &
held() { [[ $(grep -c '^hold' "$tmp/where" 2>/dev/null) -eq 2 ]]; }
until_ok held
RUN=waits scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1 &
until_ok waiting 1
RUN=fmt scripts/heavy.sh 10 cargo fmt >>"$tmp/log" 2>&1
grep -q "^fmt|$tmp/repo||" "$tmp/where" || { echo "BAD  cargo fmt waited, or ran elsewhere"; cat "$tmp/where"; exit 1; }
grep -q '^waits' "$tmp/where" && { echo "BAD  a run passed two held slots"; exit 1; }
touch "$tmp/go4"
for p in $(jobs -p); do wait "$p"; done
echo "ok   cargo fmt takes no slot"

# Where a run works: cargo in the slot's tree, with the caller's changes; what can't, in the caller's.
at() { # NAME PATTERN [VAR=value...] command...: runs it, and checks its line in where
    local name=$1 want=$2
    shift 2
    RUN=$name /usr/bin/env "$VARS" scripts/heavy.sh 60 "$@" >>"$tmp/log" 2>&1
    # shellcheck disable=SC2053 # a pattern
    [[ $(grep "^$name|" "$tmp/where") == $want ]] ||
        { echo "BAD  $name: $(grep "^$name|" "$tmp/where"), wanted $want"; tail -5 "$tmp/log"; exit 1; }
}
VARS=X=1
echo new >edited
at build "build|$tree.[12]/tree|$tree.[12]/target||new|build" cargo build
VARS=PHANTOM_DATA_DIR=data
at data "data|$tree.[12]/tree|*/target|$tmp/repo/data|new|*" cargo test --lib
VARS=CARGO_TARGET_DIR=$tmp/own
at own-target "own-target|$tmp/repo|$tmp/own|*" cargo check
VARS=X=1
at run "run|$tmp/repo||*" cargo run
at no-run "no-run|$tmp/repo||*" cargo test --no-run
at manifest "manifest|$tmp/repo||*" cargo check --manifest-path "$tmp/repo/Cargo.toml"
at script "script|$tmp/repo||*" bash -c 'cargo build'
git checkout -q --detach
at detached "detached|$tree.[12]/tree|*" cargo clippy
mkdir -p "$tmp/other/sub" && (cd "$tmp/other" && git init -q)
(cd "$tmp/other" && RUN=other "$tmp/repo/scripts/heavy.sh" 60 cargo check >>"$tmp/log" 2>&1)
grep -q "^other|$tmp/other||" "$tmp/where" || { echo "BAD  another repo's run left its tree"; exit 1; }
[[ $(git status --porcelain) == "?? edited" && ! -e $tmp/repo/data ]] || { echo "BAD  the caller's tree changed"; git status --short; exit 1; }
echo "ok   cargo runs in the slot's tree, the rest in the caller's"

# heavy.sh stopped: the run in the slot stops too, and the slot is free again.
rm -f "$tmp/go4"
RUN=hold-stop scripts/heavy.sh 60 cargo check >>"$tmp/log" 2>&1 &
p=$!
stopping() { grep -q '^hold-stop' "$tmp/where"; }
until_ok stopping
kill "$p"
wait "$p"
[[ $? == 143 ]] || { echo "BAD  a stopped heavy.sh exits 143"; exit 1; }
free_again() { lockf -k -s -t 0 "$tmp/lock.1" true && lockf -k -s -t 0 "$tmp/lock.2" true; }
until_ok free_again
echo "ok   a stopped run frees its slot"