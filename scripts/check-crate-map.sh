#!/bin/bash
# Fails when ARCHITECTURE.md's crate diagram and the workspace's Cargo.toml files disagree (#966).
# Usage: scripts/check-crate-map.sh
#
# Workspace edges come from `cargo metadata --no-deps` (normal, dev and optional dependencies
# alike: the diagram's dotted arrows). Diagram edges are the mermaid arrows (`a --> b`,
# `a -. label .-> b`) of the first block, plus the rule written under it: every crate but
# `machine`, `kit`, `cases` and `docktile` imports `proto` (not one arrow each). An edge in only one of the two fails.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo metadata --no-deps --format-version 1 --offline 2>/dev/null | python3 -I -c '
import json, re, sys

meta = json.load(sys.stdin)
members = {p["name"] for p in meta["packages"]}
cargo = {(p["name"], d["name"]) for p in meta["packages"] for d in p["dependencies"] if d["name"] in members and d["name"] != p["name"]}

doc = open("ARCHITECTURE.md").read()
block = re.search(r"```mermaid\n(.*?)```", doc, re.S).group(1)
node = lambda s: re.match(r"\w+", s).group(0)
nodes = {m.group(1): m.group(2) for m in re.finditer(r"^\s*(\w+)\[\"(\w+)<br", block, re.M)}
name = lambda n: nodes.get(n, n)
drawn = {(name(a), name(b)) for a, b in re.findall(r"^\s*(\w+)\s+(?:-->|-\.[^.>]*\.->)\s+(\w+)\s*$", block, re.M)}
rule = re.search(r"Every crate but\s+((?:`\w+`(?:,\s*|\s+and\s+)?)+)\s+imports\s+`proto`", doc)
if not rule:
    sys.exit("ARCHITECTURE.md: the sentence \"Every crate but `a`, `b` and `c` imports `proto`\" is missing")
exempt = set(re.findall(r"\w+", rule.group(1))) | {"proto"}
drawn |= {(c, "proto") for c in members - exempt}

for label, edges in (("in Cargo.toml, not in the diagram", cargo - drawn), ("in the diagram, not in Cargo.toml", drawn - cargo)):
    for a, b in sorted(edges):
        print(f"{a} -> {b}: {label}")
if cargo != drawn:
    sys.exit("ARCHITECTURE.md crate diagram and Cargo.toml disagree: fix whichever is wrong")
print(f"crate map ok: {len(cargo)} edges")
'
