#!/bin/bash
# Usage: scripts/land.sh PR [--dry-run]
#
# Squash-merges a PR only once it builds on top of the master it lands on, not just the master it
# was branched from. Two PRs that are each green can still break master together: one removes a
# function nothing used, the other starts using it (#825 and #827). GitHub's merge queue would
# catch that, but it's for organisations only, so every merge goes through here.
#
# 1. Every check must be green on the PR's head, macOS included: GitHub requires only some, and
#    #1206 merged with its macOS tests red.
# 2. It's merged onto the latest origin/master in a scratch worktree. A conflict stops here:
#    rebase the PR.
# 3. `cargo clippy -D warnings` on the whole workspace (it checks all `cargo check` does), then
#    `cargo check` of gui without its default features (what users install, #778), run on that
#    merge through scripts/heavy.sh.
# 4. If origin/master moved meanwhile, go back to 2 (at most 5 times). Otherwise squash-merge
#    with the head pinned (`sha`), so nothing newer slips in.
#
# It checks that the code compiles, not that the tests pass on the merge: master CI still runs
# everything after the merge. --dry-run stops before merging.
set -euo pipefail

pr=${1:?usage: scripts/land.sh PR [--dry-run]}
# One landing at a time: two would keep moving master under each other.
if [[ -z ${PHANTOM_LAND_LOCKED:-} ]]; then
	exec env PHANTOM_LAND_LOCKED=1 lockf -k /tmp/phantom-land.lock "$0" "$@"
fi
dry=${2:-}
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
if ! gh pr checks "$pr" --repo "$repo" >/dev/null 2>&1; then
	echo "PR $pr: checks aren't all green on ${head:0:8}"
	gh pr checks "$pr" --repo "$repo" || true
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
			scripts/heavy.sh 1800 cargo clippy --workspace --all-targets --locked -- -D warnings &&
			scripts/heavy.sh 1800 cargo check -p gui --no-default-features --locked
	) || { echo "PR $pr breaks the build on top of master ${base:0:8}"; exit 1; }
	git -C "$main" fetch -q origin master
	if [ "$(git -C "$main" rev-parse origin/master)" != "$base" ]; then
		echo "master moved while checking; again"
		continue
	fi
	if [ "$dry" = --dry-run ]; then
		echo "dry run: PR $pr would merge onto ${base:0:8}"
		exit 0
	fi
	sha=$(gh api -X PUT "repos/$repo/pulls/$pr/merge" -f merge_method=squash -f sha="$head" --jq .sha)
	echo "merged PR $pr as ${sha:0:8}"
	exit 0
done
echo "master kept moving; gave up after 5 attempts"
exit 1
