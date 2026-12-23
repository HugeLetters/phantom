#!/bin/bash
# Usage: scripts/new-worktree.sh <issue> <slug>
#
# Creates ../<slug>, beside the main checkout in phantom/, on branch <issue>-<slug> (from origin/master; an existing branch is
# checked out as it is). Safe to rerun: an existing worktree is kept, and so is its target/. That starts
# empty: cargo builds in a slot's shared, warm folder, and heavy.sh puts the programs here.
#
# `target` is a link to `target.noindex`: Spotlight skips a folder whose name ends in `.noindex`,
# and indexing every build's files loaded the machine (`.metadata_never_index` no longer works
# in a folder on macOS 26). Cargo and every `target/...` path go through the link.
set -euo pipefail

if [[ $# -ne 2 ]]; then
    echo "usage: $0 <issue> <slug>" >&2
    exit 2
fi
issue=$1
slug=$2
branch="$issue-$slug"

# The main checkout is the first entry of `git worktree list`, wherever this runs from.
main=$(git worktree list --porcelain | sed -n '1s/^worktree //p')
dest="$main/../$slug"

git -C "$main" fetch --quiet origin

if [[ -d "$dest" ]]; then
    echo "worktree $dest exists, keeping it"
elif git -C "$main" show-ref --verify --quiet "refs/heads/$branch"; then
    git -C "$main" worktree add "$dest" "$branch"
else
    git -C "$main" worktree add "$dest" -b "$branch" origin/master
fi

if [[ ! -e "$dest/target" ]]; then
    mkdir -p "$dest/target.noindex"
    [[ -L "$dest/target" ]] || ln -s target.noindex "$dest/target"
fi
echo "$dest"
