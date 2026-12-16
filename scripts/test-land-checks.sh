#!/bin/bash
# Usage: scripts/test-land-checks.sh
#
# Checks land.sh's rule 1 with a stubbed `gh`: a PR whose checks are all pass/skipping gets past it
# (and stops at the next step), one with a cancelled, failed or pending check is refused.
set -u
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/phantom-land-test.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/bin"
cat >"$tmp/bin/gh" <<'EOF'
#!/bin/bash
case "$*" in
*"pr view"*headRefOid*) echo deadbeef ;;
*"pr view"*state*) echo OPEN ;;
*"pr checks"*) printf '%b' "$STUB_CHECKS" ;;
*) echo "stub gh: unexpected $*" >&2; exit 99 ;;
esac
EOF
chmod +x "$tmp/bin/gh"
fail=0
run() { # name expected(green|red) checks
    out=$(cd "$here/.." && PATH="$tmp/bin:$PATH" PHANTOM_LAND_LOCKED=1 STUB_CHECKS=$3 ./scripts/land.sh 1 --dry-run 2>&1)
    if grep -q "aren't all green" <<<"$out"; then got=red; else got=green; fi
    if [ "$got" != "$2" ]; then echo "FAIL $1: expected $2, got $got"; echo "$out"; fail=1; else echo "ok   $1"; fi
}
run all-pass green 'pass\tLint\tSUCCESS\npass\tmacOS tests\tSUCCESS\n'
run skipping green 'pass\tLint\tSUCCESS\nskipping\tLong runs\tSKIPPED\n'
run cancelled red 'pass\tLint\tSUCCESS\ncancel\tmacOS tests\tCANCELLED\n'
run failed red 'fail\tLint\tFAILURE\n'
run pending red 'pending\tLint\tIN_PROGRESS\n'
exit $fail
