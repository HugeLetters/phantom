#!/bin/bash
# Usage: scripts/test-heavy-queue.sh
#
# Checks heavy.sh's queue for the worker: with its one slot taken, a landing goes first, then runs in
# the order they came; --if-free doesn't jump the queue; a killed run's place is passed over; a dropped connection is tried
# again. No
# worker needed: a stand-in for ssh holds the slot, and the repo is a throwaway one.
set -u
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/phantom-queue-test.XXXXXX") && tmp=$(cd "$tmp" && pwd -P) || exit 1
trap 'kill $(jobs -p) 2>/dev/null; rm -rf "$tmp"' EXIT
export T=$tmp PHANTOM_HEAVY_QUEUE=$tmp/queue PHANTOM_REMOTE_HOST=queue-test PHANTOM_REMOTE_DIR=/d PATH=$tmp/bin:$PATH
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
touch -t 202001010000 "$tmp/queue/0-1-1" # killed while it waited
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
