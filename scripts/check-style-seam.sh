#!/bin/bash
# Fails when a style or the kit reaches past its seam (#1552): the kit must not know Phantom, and a style
# draws with the kit and Rune alone, so that a style can be a package another app uses, as the kit is one.
# Non-test code only:
#
#   a style (gui/src/style/<name>/, standin.rs, and the crate thieves/) may use std, rune, rune_kit, kit and
#   its own modules. Refused: any other crate or module of gui, another style's name (Phantom's too), and
#   SCRIM, CHIP, ROW_PIC, window_layout. gui/src/style/thieves/ is no style but the app's adapter for the
#   crate, and isn't looked at.
#   thieves/ depends on kit, rune and rune-kit alone (itself, for its tests).
#   kit/ names no style, inside an identifier neither (phantom_dialog), and depends on no crate of this
#   workspace. With that, the compiler sees to the rest.
#
# Phantom's own style is checked like the others, except that it may name Phantom. Comments and strings
# don't count, and there are no exceptions, by a list or by a comment.
# Usage: scripts/check-style-seam.sh
#
# Test code isn't looked at: files named tests.rs or *_tests.rs, files in a tests/ folder, and the
# item under #[cfg(test)], #[cfg(all(test, ...))] or #[test].
set -euo pipefail
cd "$(dirname "$0")/.."
python3 -I - <<'PY'
import os, re, subprocess, sys

STYLE_ITEMS = {"SCRIM", "CHIP", "ROW_PIC", "window_layout"}
# Every folder of gui/src/style/ is a style but these: the App icon's, and the adapter of a style in its own crate.
NOT_A_STYLE = {"icon", "thieves"}
# The styles that are crates of their own, each in a folder of its name.
CRATES = ["thieves"]
STYLE_NAME = re.compile(r"(?:^|_)(phantom|thieves|reload|jose|stand_?in)(?=_|$)")

LEX = re.compile(
    r"""(?P<line>//[^\n]*)|(?P<block>/\*)|(?P<raw>\b[bc]?r(?P<h>#*)"[\s\S]*?"(?P=h))"""
    r"""|(?P<str>[bc]?"(?:\\[\s\S]|[^"\\])*")|(?P<char>b?'(?:\\[^\n]+?|[^\\'\n])')"""
    r"""|(?P<word>\w+)|(?P<punct>::|\S)"""
)


def tokens(text):
    # (token, line) pairs, without comments and with every literal left out.
    at, line, out = 0, 1, []
    while True:
        m = LEX.search(text, at)
        if not m:
            return out
        line += text.count("\n", at, m.start())
        end = m.end()
        if m.lastgroup == "block":
            depth = 1
            for c in re.compile(r"/\*|\*/").finditer(text, end):
                depth += 1 if c.group() == "/*" else -1
                end = c.end()
                if not depth:
                    break
        elif m.lastgroup in ("word", "punct"):
            out.append((m.group(), line))
        line += text.count("\n", m.start(), end)
        at = end


def closing(toks, i):
    # The index of the bracket that closes the one at i.
    depth = 0
    for j in range(i, len(toks)):
        depth += (toks[j][0] in ("(", "[", "{")) - (toks[j][0] in (")", "]", "}"))
        if not depth:
            return j
    return len(toks) - 1


def item_end(toks, i):
    # The index of the last token of the item (field, arm, statement) that starts at i.
    whole = False  # an item whose commas don't end it: they're in its generics or its use tree
    while i < len(toks):
        t = toks[i][0]
        if t == "#" and toks[i + 1][0] == "[":
            i = closing(toks, i + 1) + 1
            continue
        whole = whole or t in ("fn", "mod", "impl", "struct", "enum", "trait", "use", "const", "static", "type")
        if t == ";" or (t == "," and not whole):
            return i
        if t in (")", "]", "}"):
            return i - 1
        if t in ("(", "[", "{"):
            j = closing(toks, i)
            if t == "{" and not (j + 1 < len(toks) and toks[j + 1][0] == ";"):
                return j
            i = j
        i += 1
    return i


def without_tests(toks):
    out, i = [], 0
    while i < len(toks):
        if toks[i][0] == "#" and i + 1 < len(toks) and toks[i + 1][0] == "[":
            j = closing(toks, i + 1)
            attr = "".join(t for t, _ in toks[i + 2 : j])
            if re.match(r"cfg\(test\)$|cfg\(all\(test\b|(\w+::)?test\b", attr):
                i = item_end(toks, j + 1) + 1
                continue
        out.append(toks[i])
        i += 1
    return out


def use_tree(toks, i, prefix, out):
    # Every path of the use tree at i, as (segments, line); returns the index after it.
    segs, line = list(prefix), toks[i][1]
    while i < len(toks):
        t, line = toks[i]
        if t == "{":
            i += 1
            while toks[i][0] != "}":
                i = use_tree(toks, i, segs, out)
                if toks[i][0] == ",":
                    i += 1
            return i + 1
        if t in (",", ";", "}"):
            break
        if t == "as":
            i += 2
            break
        if t != "::":
            segs.append(t)
        i += 1
    out.append((segs, line))
    return i


def paths(toks, module):
    # (segments, line, the module it's written in) for every use and every path in code.
    out, mods, depth, i = [], [], 0, 0
    while i < len(toks):
        t, line = toks[i]
        here = module + [name for name, _ in mods]
        if t == "mod" and i + 2 < len(toks) and toks[i + 2][0] == "{":
            mods.append((toks[i + 1][0], depth))
            depth += 1
            i += 3
        elif t == "{":
            depth += 1
            i += 1
        elif t == "}":
            depth -= 1
            if mods and mods[-1][1] == depth:
                mods.pop()
            i += 1
        elif t == "use":
            found = []
            i = use_tree(toks, i + 1, [], found)
            out += [(segs, at, here, True) for segs, at in found]
        elif re.match(r"\w", t):
            segs = [t]
            while i + 2 < len(toks) and toks[i + 1][0] == "::" and re.match(r"\w", toks[i + 2][0]):
                segs.append(toks[i + 2][0])
                i += 2
            out.append((segs, line, here, False))
            i += 1
        else:
            i += 1
    return out


def dependencies(manifest):
    # What it names there, dev-dependencies left out.
    names, inside = set(), False
    for line in open(manifest, encoding="utf-8"):
        if line.startswith("["):
            inside = line.strip().endswith("dependencies]") and "dev-" not in line
            one = re.match(r"\[(?:.*\.)?dependencies\.([\w-]+)\]", line)
            if one:
                names.add(one.group(1))
        elif inside and re.match(r"[\w-]+\s*[=.]", line):
            names.add(re.match(r"[\w-]+", line).group())
    return {n.replace("-", "_") for n in names}


def refused(path, crates):
    # (name, line) for every use in the file that its seam refuses.
    parts = path.split("/src/", 1)[1][: -len(".rs")].split("/")
    if parts[-1] == "mod":
        parts.pop()
    top = path.split("/", 1)[0]
    if top == "kit":
        own = None
    elif top in CRATES:
        own = top
    elif parts[0] == "style" and len(parts) > 1 and (os.path.isdir("gui/src/style/" + parts[1]) or parts[1] == "standin") and parts[1] not in NOT_A_STYLE:
        own = parts[1].replace("_", "")
    else:
        return []
    toks = without_tests(tokens(open(path, encoding="utf-8").read()))
    hits = set()
    for name, line in toks:
        word = STYLE_NAME.search(name.lower())
        if own is None:
            if word:
                hits.add((name, line))
        elif name in STYLE_ITEMS or (word and word.group(1).replace("_", "") != own):
            hits.add((name, line))
    if own is None:
        return hits
    for segs, line, module, used in paths(toks, parts):
        if segs[0] in crates and (used or len(segs) > 1):
            hits.add((segs[0], line))
            continue
        # A crate's own modules are all its own.
        if top in CRATES:
            continue
        if segs[0] == "crate":
            full = segs[1:]
        elif segs[0] in ("self", "super"):
            full = list(module)
            for s in segs:
                if s == "super":
                    full = full[:-1]
                elif s != "self":
                    full.append(s)
        else:
            continue
        # A lone one is a visibility: pub(crate), pub(super).
        if len(segs) > 1 and full[:2] != parts[:2]:
            hits.add(("::".join(["crate", *full[:2]]), line))
    return hits


crates = dependencies("gui/Cargo.toml") | {"gui"}
crates -= {"rune", "rune_kit", "kit", *CRATES}
found = {}
ours = set(re.findall(r'"(\w+)"', re.search(r"^members = \[(.*?)\]", open("Cargo.toml", encoding="utf-8").read(), re.M | re.S).group(1)))
for name in dependencies("kit/Cargo.toml") & ours:
    found["kit/Cargo.toml", name] = {1}
for crate in CRATES:
    for name in dependencies(crate + "/Cargo.toml") - {"rune", "rune_kit", "kit"}:
        found[crate + "/Cargo.toml", name] = {1}
listed = ["git", "ls-files", "--cached", "--others", "--exclude-standard", "gui/src/style/*.rs", "kit/src/*.rs", *[c + "/src/*.rs" for c in CRATES]]
for path in subprocess.check_output(listed, text=True).split():
    name = path.rsplit("/", 1)[-1]
    if name == "tests.rs" or name.endswith("_tests.rs") or "/tests/" in path or not os.path.exists(path):
        continue
    for used, line in refused(path, crates):
        found.setdefault((path, used), set()).add(line)

for (path, used), lines in sorted(found.items()):
    print("%s:%s: %s is past the style seam" % (path, ",".join(map(str, sorted(lines))), used))
if found:
    sys.exit(
        "scripts/check-style-seam.sh: a style and the kit know nothing of Phantom (#1552, design/ui-kit.md). "
        "Have gui hand in what's needed as plain data: a field of the slot's data or wiring, a Spacing length, "
        "or something the kit offers."
    )
print("style seam ok")
PY
