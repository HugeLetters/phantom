#!/bin/bash
# Usage: scripts/test-land-checks.sh
#
# Checks land.sh's rule 1 with a stubbed `gh`: a PR whose checks are all pass/skipping gets past it
# (and stops at the next step), one with a cancelled, failed or pending check is refused. Then which
# PRs may merge without the macOS tests GitHub had no free Mac for.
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
*"pr checks"*link*) echo https://github.com/o/r/actions/runs/1/job/2 ;;
*"pr checks"*) printf '%b' "$STUB_CHECKS" ;;
*actions/jobs/2*) echo "${STUB_STEPS:-0}" ;;
*) echo "stub gh: unexpected $*" >&2; exit 99 ;;
esac
EOF
chmod +x "$tmp/bin/gh"
fail=0
run() { # name expected(green|red) checks
    out=$(cd "$here/.." && PATH="$tmp/bin:$PATH" PHANTOM_LAND_LOCKED=1 STUB_CHECKS=$3 STUB_STEPS=${STUB_STEPS:-0} ./scripts/land.sh 1 --dry-run 2>&1)
    if grep -q "aren't all green" <<<"$out"; then got=red; else got=green; fi
    if [ "$got" != "$2" ]; then echo "FAIL $1: expected $2, got $got"; echo "$out"; fail=1; else echo "ok   $1"; fi
}
run all-pass green 'pass\tLint\tSUCCESS\npass\tmacOS tests\tSUCCESS\n'
run skipping green 'pass\tLint\tSUCCESS\nskipping\tLong runs\tSKIPPED\n'
run cancelled red 'pass\tLint\tSUCCESS\ncancel\tmacOS tests\tCANCELLED\n'
run failed red 'fail\tLint\tFAILURE\n'
run mac-never-ran-pr-unreadable red 'pass\tLint\tSUCCESS\ncancel\tmacOS tests\tCANCELLED\n'
STUB_STEPS=7 run mac-cancelled-midway red 'pass\tLint\tSUCCESS\ncancel\tmacOS tests\tCANCELLED\n'
run mac-and-lint red 'fail\tLint\tFAILURE\ncancel\tmacOS tests\tCANCELLED\n'
run pending red 'pending\tLint\tIN_PROGRESS\n'

# GitHub had no free Mac: scripts/without-mac.sh decides, on a small repo of its own.
git init -q -b master "$tmp/repo" && cd "$tmp/repo" || exit 1
git config user.name t && git config user.email t@example.com
mkdir -p gui/src/platform gui/src/tests gui/tests service/src docs scripts
echo '// As on macOS.' >gui/src/view.rs
echo '#[cfg(target_os = "macos")] fn dock() {}' >gui/src/mac.rs
touch gui/src/tests/a.rs gui/src/tests.rs gui/src/platform/x.rs gui/tests/appkit.rs service/src/a.rs docs/a.md scripts/a.sh gui/Cargo.toml
git add -A && git commit -qm base && git tag base
may() { # name expected(yes|no) line path...
    local name=$1 expected=$2 line=$3
    shift 3
    git checkout -q --detach base
    for path in "$@"; do echo "$line" >>"$path"; done
    git add -A && git commit -qm change
    if "$here/without-mac.sh" base HEAD >/dev/null 2>&1; then got=yes; else got=no; fi
    if [ "$got" != "$expected" ]; then echo "FAIL $name: expected $expected, got $got"; fail=1; else echo "ok   $name"; fi
}
may a-view yes 'fn a() {}' gui/src/view.rs docs/a.md
may a-test-naming-the-mac yes 'if cfg!(target_os = "macos") {}' gui/src/tests/a.rs gui/src/tests.rs
may mac-code-in-the-file no 'fn a() {}' gui/src/mac.rs
may mac-code-added no '#[cfg(target_os = "macos")] fn a() {}' gui/src/view.rs
may platform no 'fn a() {}' gui/src/platform/x.rs
may appkit-tests no 'fn a() {}' gui/tests/appkit.rs
may service no 'fn a() {}' gui/src/view.rs service/src/a.rs
may manifest no '# a' gui/Cargo.toml
may scripts no '# a' scripts/a.sh
git checkout -q --detach base && git rm -q gui/src/mac.rs && git commit -qm gone
if "$here/without-mac.sh" base HEAD >/dev/null; then echo "FAIL mac-code-removed: expected no, got yes"; fail=1; else echo "ok   mac-code-removed"; fi
exit $fail
