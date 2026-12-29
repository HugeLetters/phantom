#!/bin/bash
# Usage: scripts/without-mac.sh BASE HEAD
#
# Whether the PR from BASE to HEAD may merge without the macOS tests, which CI then skips
# (.github/workflows/ci.yml, "Mac scope"). It may if it touches only the interface or docs
# (scripts/ci-scope.sh), whose tests the Linux job runs too, and nothing made for the Mac:
#   gui/src/platform/ and gui/tests/ (the AppKit and opening-files tests)
#   a file of gui, kit or thieves with code only the Mac compiles, before the PR or after it (test files may)
# Exits 0 if so. Otherwise prints why and exits 1.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
head=${2:?usage: scripts/without-mac.sh BASE HEAD}
base=$(git merge-base "$1" "$head")
paths=$(git diff --name-only --no-renames "$base" "$head")

if [ "$("$here/ci-scope.sh" <<<"$paths")" = all ]; then
	echo "it touches more than the interface and docs"
	exit 1
fi
while IFS= read -r path; do
	case $path in
	gui/src/platform/* | gui/tests/*)
		echo "$path is made for the system"
		exit 1
		;;
	gui/src/*/tests/* | gui/src/tests/* | gui/src/*tests.rs) ;;
	gui/*.rs | kit/*.rs | thieves/*.rs)
		for rev in "$base" "$head"; do
			# Read whole: `grep -q` on a pipe would stop `git show` early, which pipefail takes for no match.
			text=$(git show "$rev:$path" 2>/dev/null) || continue
			if grep -qE 'target_os = "macos"|objc2' <<<"$text"; then
				echo "$path has code for the Mac"
				exit 1
			fi
		done
		;;
	esac
done <<<"$paths"
