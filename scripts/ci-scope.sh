#!/bin/bash
# Usage: git diff --name-only --no-renames BASE HEAD | scripts/ci-scope.sh
#
# Which tests a PR's changed files can break, for CI (.github/actions/ci-scope):
#   none   only docs/ and *.md: no test reads them
#   gui    only gui/, kit/, thieves/ and design/, docs with them or not: no other crate depends on gui, kit or thieves, or reads any
#   all    anything else, a manifest included: its features reach other crates' dependencies
set -euo pipefail

scope=
while IFS= read -r path; do
    case $path in
    */Cargo.toml) scope=all ;;
    *.md | docs/*) [[ -n $scope ]] || scope=none ;;
    gui/* | kit/* | thieves/* | design/*) [[ $scope == all ]] || scope=gui ;;
    *) scope=all ;;
    esac
done
# No paths at all is no answer: run everything.
echo "${scope:-all}"