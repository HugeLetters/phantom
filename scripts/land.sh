#!/bin/bash
# Usage: scripts/land.sh PR [--visual] [--dry-run]
#
# Squash-merges a PR only once it builds on top of the master it lands on, not just the master it
# was branched from. Two PRs that are each green can still break master together: one removes a
# function nothing used, the other starts using it (#825 and #827). GitHub's merge queue would
# catch that, but it's for organisations only, so every merge goes through here.
#
# 1. Every check must be green on the PR's head, macOS included: GitHub requires only some, and
#    #1206 merged with its macOS tests red, #1249 with them cancelled (only "pass" and "skipping"
#    buckets count). CI skips the macOS tests of a PR that needs no Mac (scripts/without-mac.sh).
#    With --visual, only for a PR of the interface or docs alone (scripts/ci-scope.sh), it waits for
#    none: just one that failed stops it (the user, 2026-12-30). If it touches kit/, which every
#    screen and style draws with, the Linux tests must have passed (the user, 2026-12-31). Master's CI runs them after.
# 2. It's merged onto the latest origin/master in a scratch worktree. A conflict stops here:
#    rebase the PR.
# 3. CI's own quick checks (scripts/check-*.sh: an interface PR doesn't wait for CI, and #1848 broke one),
#    then `cargo clippy -D warnings` on the whole workspace (it checks all `cargo check` does), then
#    `cargo check` of gui without its default features (what users install, #778), run on that
#    merge through scripts/heavy.sh.
# 4. If origin/master moved meanwhile, go back to 2 (at most 5 times). Otherwise squash-merge
#    with the head pinned (`sha`), so nothing newer slips in.
#
# It checks that the code compiles, not that the tests pass on the merge: master CI still runs
# everything after the merge. --dry-run stops before merging.
set -euo pipefail

pr=${1:?usage: scripts/land.sh PR [--visual] [--dry-run]}
# One landing at a time: two would keep moving master under each other.
if [[ -z ${PHANTOM_LAND_LOCKED:-} ]]; then
	exec env PHANTOM_LAND_LOCKED=1 lockf -k /tmp/phantom-land.lock "$0" "$@"
fi
dry= visual=
for arg in "${@:2}"; do
	case $arg in
	--dry-run) dry=1 ;;
	--visual) visual=1 ;;
	*) echo "land.sh: unknown $arg"; exit 1 ;;
	esac
done
repo=HugeLetters/phantom
main=$(git rev-parse --show-toplevel)
scratch="$main/../land-$pr"

cleanup() {
	git -C "$main" worktree remove --force "$scratch" 2>/dev/null || true
	git -C "$main" branch -D "land/$pr" 2>/dev/null || true
	git -C "$main" update-ref -d "refs/land/$pr" 2>/dev/null || true
}
trap cleanup EXIT

head=$(gh pr view "$pr" --repo "$repo" --json headRefOid --jq .headRefOid)
state=$(gh pr view "$pr" --repo "$repo" --json state --jq .state)
[ "$state" = OPEN ] || { echo "PR $pr is $state"; exit 1; }
# `gh pr checks` exits 0 for a CANCELLED check (#1249 merged with its macOS job cancelled), so
# read the buckets: only "pass" and "skipping" are green.
checks=$(gh pr checks "$pr" --repo "$repo" --json name,bucket,state --jq '.[] | "\(.bucket)\t\(.name)\t\(.state)"') ||
	[ -n "${checks:-}" ] || { echo "PR $pr: can't read its checks"; exit 1; }
if [ -n "$visual" ]; then
	# The words the screens show, and the styles' own check, go with them.
	paths=$(gh pr diff "$pr" --repo "$repo" --name-only | sed -E 's#^(client/src/display/.*|scripts/check-style-seam\.sh)$#gui/&#')
	[ "$("$main/scripts/ci-scope.sh" <<<"$paths")" != all ] || { echo "PR $pr touches more than the interface and docs: land it without --visual"; exit 1; }
	red=$(echo "$checks" | awk -F'\t' '$1 == "fail"')
	if grep -q '^kit/' <<<"$paths" && ! grep -q $'^pass\tLinux tests\t' <<<"$checks"; then red="Linux tests"; fi
else
	red=$(echo "$checks" | awk -F'\t' '$1 != "pass" && $1 != "skipping"')
	[ -n "$checks" ] || red=none
fi
if [ -n "$red" ]; then
	echo "PR $pr: checks aren't all green on ${head:0:8}"
	echo "$checks" | awk -F'\t' '{ printf "  %-9s %s (%s)\n", $1, $2, $3 }'
	echo "A cancelled job never ran: re-run it with \`gh run rerun <run id> --failed\`."
	exit 1
fi

for attempt in 1 2 3 4 5; do
	git -C "$main" fetch -q origin master "+pull/$pr/head:refs/land/$pr"
	base=$(git -C "$main" rev-parse origin/master)
	[ "$(git -C "$main" rev-parse "refs/land/$pr")" = "$head" ] || { echo "PR $pr's head moved; run again"; exit 1; }
	cleanup
	git -C "$main" worktree add -q -b "land/$pr" "$scratch" "$base"
	if ! git -C "$scratch" merge -q --no-edit --no-ff "$head" >/dev/null 2>&1; then
		echo "PR $pr doesn't merge cleanly onto master ${base:0:8}: rebase it"
		exit 1
	fi
	echo "PR $pr (${head:0:8}) on master ${base:0:8}: checking the merge (attempt $attempt)"
	(
		# `&&`: errexit is off on the left of `||`.
		cd "$scratch" &&
			scripts/check-crate-map.sh && scripts/check-platform-seam.sh && scripts/check-style-seam.sh &&
			scripts/heavy.sh 1800 cargo clippy --workspace --all-targets --locked -- -D warnings &&
			scripts/heavy.sh 1800 cargo check -p gui --no-default-features --locked
	) || { echo "PR $pr breaks the build on top of master ${base:0:8}"; exit 1; }
	git -C "$main" fetch -q origin master
	if [ "$(git -C "$main" rev-parse origin/master)" != "$base" ]; then
		echo "master moved while checking; again"
		continue
	fi
	if [ -n "$dry" ]; then
		echo "dry run: PR $pr would merge onto ${base:0:8}"
		exit 0
	fi
	sha=$(gh api -X PUT "repos/$repo/pulls/$pr/merge" -f merge_method=squash -f sha="$head" --jq .sha)
	echo "merged PR $pr as ${sha:0:8}"
	exit 0
done
echo "master kept moving; gave up after 5 attempts"
exit 1
