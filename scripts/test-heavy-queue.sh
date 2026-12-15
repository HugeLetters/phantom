#!/bin/bash
# Usage: scripts/test-heavy-queue.sh
#
# Checks heavy.sh's queue, for the worker and for the Mac's slot: with the one slot taken, a landing
# goes first, then runs in the order they came; --if-free doesn't jump the queue; a killed run's place
# is passed over; a dropped connection is tried again; a run that ends leaves no ticket. No worker
# needed: a stand-in for ssh holds the worker's slot, a stand-in for cargo the Mac's (with temp lock
# paths, never the real /tmp/phantom-heavy.N), and the repo is a throwaway one.
set -u
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/phantom-queue-test.XXXXXX") && tmp=$(cd "$tmp" && pwd -P) || exit 1
trap 'kill $(jobs -p) 2>/dev/null; rm -rf "$tmp"' EXIT
export T=$tmp PHANTOM_HEAVY_QUEUE=$tmp/queue PHANTOM_HEAVY_LOCK=$tmp/lock PHANTOM_REMOTE_HOST=queue-test PHANTOM_REMOTE_DIR=/d PATH=$tmp/bin:$PATH
unset PHANTOM_HEAVY_WHERE PHANTOM_HEAVY_REEXEC
mkdir -p "$tmp/bin" "$tmp/queue" "$tmp/repo/scripts"
cat >"$tmp/bin/ssh" <<'EOF'
#!/bin/bash
[[ ${!#} == true ]] && exit 0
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
git add -A && git commit -qm x && git init -q --bare "$tmp/origin" && git remote add origin "$tmp/origin"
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
touch -t "$(date -v-5M +%Y%m%d%H%M)" "$tmp/queue/0-1-1" # killed while it waited (not old enough to be swept)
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
rm -f "$tmp/queue"/*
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
