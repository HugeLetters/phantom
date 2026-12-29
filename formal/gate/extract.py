#!/usr/bin/env python3
"""Writes the Verus crate root for the gate's proofs (#617) to stdout: the gate's tables, copied from
lifecycle/src/gate.rs and lifecycle/src/disk.rs as they are now, as Verus spec functions, then
formal/gate/proofs.rs.

The tables are pure matches over plain enums, structs, booleans and u64s, which mean the same as a
spec function as they do as Rust: no loop, no overflow, no panic. So the proofs are about the code
that runs, not about a copy kept by hand. An item that's gone or changed shape fails here, loudly.

Usage: formal/gate/extract.py [REPO] > gate_proofs.rs   (REPO: the checkout, default this one)
"""

import re
import sys
from pathlib import Path

repo = Path(sys.argv[1] if len(sys.argv) > 1 else Path(__file__).resolve().parents[2])

# What's copied, by the line that starts it, from each file. Methods not listed are dropped from an
# impl (Found::add takes `&mut self`: no spec function can).
ITEMS = {
    "lifecycle/src/disk.rs": ["pub enum Noted"],
    "lifecycle/src/gate.rs": [
        "pub struct Found",
        "impl Found",
        "pub enum Reading",
        "pub(crate) enum Verdict",
        "pub(crate) fn judge(",
        "pub struct Opened",
        "pub enum Grant",
        "pub fn grant(",
        "pub enum Act",
        "pub struct File",
        "pub enum There",
        "pub enum Linked",
        "pub enum May",
        "pub enum Status",
        "impl File",
        "pub fn may(",
        "pub struct Starting",
        "pub fn may_start(",
        "pub fn resumes(",
    ],
}
METHODS = {"impl Found": ["pub fn reading("], "impl File": ["pub(crate) fn opened("]}


def item(lines, start):
    """The item whose first line starts with `start`, with its doc comment and attributes, to its
    closing brace at column 0."""
    at = [i for i, line in enumerate(lines) if line.startswith(start)]
    if len(at) != 1:
        sys.exit(f"extract: {len(at)} items start with {start!r}, not one")
    first = last = at[0]
    while first > 0 and lines[first - 1].startswith(("///", "#[")):
        first -= 1
    if not lines[last].rstrip().endswith(";"):
        while lines[last] != "}":
            last += 1
    return lines[first : last + 1]


def methods(block, keep):
    """`block` (an impl) with only the methods that start with one of `keep`."""
    head, body, out = block[0], block[1:-1], []
    i = 0
    while i < len(body):
        j = i
        while body[j].strip().startswith(("///", "#[")):
            j += 1
        k = j
        while body[k] != "    }":
            k += 1
        if any(body[j].strip().startswith(m) for m in keep):
            out += body[i : k + 1]
        i = k + 1
        while i < len(body) and not body[i].strip():
            i += 1
    return [head] + out + ["}"]


def top_level(pattern, sep="|"):
    """`pattern` split at each `sep` outside brackets."""
    parts, depth, part = [], 0, ""
    for c in pattern:
        depth += c in "([{"
        depth -= c in ")]}"
        if c == sep and depth == 0:
            parts.append(part.strip())
            part = ""
        else:
            part += c
    return parts + [part.strip()]


def alternatives(pattern):
    """Every pattern `pattern`'s or-patterns stand for, without `|`: at its top level, and in each
    element of a tuple pattern."""
    out = []
    for p in top_level(pattern):
        if p.startswith("(") and p.endswith(")"):
            elements = [top_level(e) for e in top_level(p[1:-1], ",")]
            combos = [[]]
            for options in elements:
                combos = [c + [o] for c in combos for o in options]
            out += ["(" + ", ".join(c) + ")" for c in combos]
        else:
            out.append(p)
    if any("|" in p for p in out):
        sys.exit(f"extract: can't spell out the or-patterns of {pattern!r}")
    return out


def guarded_arms(lines):
    """Each match arm `A | B if g => e` as `A if g => e` and `B if g => e`, in order: the same
    arms to the first that fits, in a form Verus takes (it has no or-pattern with a guard). An arm's
    guard may be on the line after its pattern."""
    out, i = [], 0
    while i < len(lines):
        line = lines[i]
        if i + 1 < len(lines) and "=>" not in line and lines[i + 1].strip().startswith("if ") and "=>" in lines[i + 1]:
            line = line.rstrip() + " " + lines[i + 1].strip()
            i += 1
        m = re.match(r"^(\s*)(.*?) if (.*?) => (.*)$", line)
        if m and "|" in m.group(2):
            indent, pattern, guard, rest = m.groups()
            out += [f"{indent}{p} if {guard} => {rest}" for p in alternatives(pattern)]
        else:
            out.append(line)
        i += 1
    return out


def spec(lines):
    """Rust items as Verus spec items: functions become open spec functions; derives go (spec
    equality is structural)."""
    out = []
    for line in guarded_arms(lines):
        if re.match(r"\s*#\[derive\(", line):
            continue
        # The proofs are one file of their own, where the crate's visibility means nothing.
        line = re.sub(r"^(\s*)pub\(crate\) ", r"\1pub ", line)
        line = re.sub(r"^(\s*)pub fn ", r"\1pub open spec fn ", line)
        out.append(line)
    return out


body = []
for path, starts in ITEMS.items():
    lines = (repo / path).read_text().splitlines()
    for start in starts:
        block = item(lines, start)
        if start in METHODS:
            block = methods(block, METHODS[start])
        body += spec(block) + [""]

proofs = (Path(__file__).parent / "proofs.rs").read_text()
print("// Generated by formal/gate/extract.py from lifecycle/src/gate.rs and disk.rs: don't edit.")
print("#![allow(unused)]")
print("use vstd::prelude::*;")
print()
print("verus! {")
print()
print("\n".join(body))
print("// ---- formal/gate/proofs.rs ----")
print(proofs)
print("fn main() {}")
print()
print("} // verus!")
