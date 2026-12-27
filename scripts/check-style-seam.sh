#!/bin/bash
# Fails when a style or the shared parts (gui/src/ui/) reach past their seam (#1552): the kit must not
# know Phantom, and a style draws with the kit and Rune alone, so that either can be a package another
# app uses. Non-test code of gui only:
#
#   a style (gui/src/style/<name>/, and standin.rs) may use std, rune, rune_kit, its own modules,
#   crate::ui and crate::style. Refused: any other crate or module of gui, another style's name
#   (Phantom's too), and SCRIM, preview_key, TOGGLE_BUTTON, CHIP, ROW_PIC, Place, SurfacePlace,
#   window_layout.
#   gui/src/ui/ may use std, rune, rune_kit, crate::ui and crate::style. Refused: any other crate or
#   module of gui, and any style's name, inside an identifier too (phantom_dialog).
#
# Phantom's own style is checked like the others, except that it may name Phantom.
# Today's uses are in ALLOWED below, by file and name, each with the finding of #1552's audit (A5) or
# the step of the issue that ends it. A use that isn't listed fails, and so does an entry with no use
# left, so the list only shrinks. Comments and strings don't count; there's no exception by comment.
# Usage: scripts/check-style-seam.sh
#
# Test code isn't looked at: files named tests.rs or *_tests.rs, files in a tests/ folder, and the
# item under #[cfg(test)], #[cfg(all(test, ...))] or #[test].
set -euo pipefail
cd "$(dirname "$0")/.."
python3 -I - <<'PY'
import os, re, subprocess, sys

# file -> {refused name: what ends it}. Never add to it: see the message at the end.
ALLOWED = {
    "gui/src/style/standin.rs": {"PHANTOM": "B10", "phantom": "B10"},
    "gui/src/style/thieves/chip.rs": {"CHIP": "B8"},
    "gui/src/style/thieves/float.rs": {"window_layout": "B5"},
    "gui/src/style/thieves/icon_button.rs": {"TOGGLE_BUTTON": "B8"},
    "gui/src/style/thieves/mod.rs": {"PHANTOM": "B10", "phantom": "B10"},
    "gui/src/style/thieves/picture.rs": {"ROW_PIC": "B8", "preview_key": "B8"},
    "gui/src/style/thieves/progress.rs": {"proto": "A5"},
    "gui/src/style/thieves/speed.rs": {"phantom": "A6"},
    "gui/src/style/thieves/surface.rs": {"SCRIM": "B11", "SurfacePlace": "B3"},
    "gui/src/style/thieves/tabs.rs": {"Place": "B4"},
    "gui/src/style/thieves/warning.rs": {"phantom": "A6"},
    "gui/src/ui/backdrop.rs": {"phantom": "step 8"},
    "gui/src/ui/blocks.rs": {
        "machine": "step 8",
        "phantom": "step 8",
        "phantom_band": "step 8",
        "phantom_dot": "step 8",
        "phantom_tab_bar": "step 8",
    },
    "gui/src/ui/button.rs": {"phantom": "step 8"},
    "gui/src/ui/chip.rs": {"phantom": "step 8"},
    "gui/src/ui/divider.rs": {"phantom": "step 8"},
    "gui/src/ui/empty.rs": {"client": "step 8"},
    "gui/src/ui/highlight.rs": {"phantom": "step 8"},
    "gui/src/ui/icon.rs": {"machine": "step 8"},
    "gui/src/ui/local.rs": {"crate::platform": "step 8", "crate::windows": "step 8"},
    "gui/src/ui/menu.rs": {"client": "step 8"},
    "gui/src/ui/notice.rs": {"client": "step 8", "crate::notice": "step 8"},
    "gui/src/ui/path.rs": {"client": "step 8", "crate::platform": "step 8"},
    "gui/src/ui/picture.rs": {"phantom": "step 8"},
    "gui/src/ui/popover.rs": {"client": "step 8"},
    "gui/src/ui/progress.rs": {"phantom": "step 8", "proto": "A5, step 7"},
    "gui/src/ui/sentence.rs": {"client": "step 8", "crate::platform": "step 8"},
    "gui/src/ui/speed.rs": {"phantom": "step 8"},
    "gui/src/ui/status.rs": {"phantom_dot": "step 8"},
    "gui/src/ui/surface.rs": {
        "phantom": "step 8",
        "phantom_dialog": "step 8",
        "phantom_room": "step 8",
        "phantom_scrim": "step 8",
        "phantom_sheet": "step 8",
    },
    "gui/src/ui/table.rs": {"client": "step 8", "phantom": "A7, step 4"},
    "gui/src/ui/tabs.rs": {"phantom_band": "step 8", "phantom_tab_bar": "step 8"},
    "gui/src/ui/text.rs": {"phantom": "step 8", "phantom_measure": "step 8", "phantom_plain": "step 8"},
    "gui/src/ui/text_field.rs": {"phantom": "step 8", "phantom_on": "step 8"},
    "gui/src/ui/toggle.rs": {"phantom": "step 8"},
    "gui/src/ui/warning.rs": {"phantom": "step 8"},
}

STYLE_ITEMS = {"SCRIM", "preview_key", "TOGGLE_BUTTON", "CHIP", "ROW_PIC", "Place", "SurfacePlace", "window_layout"}
STYLE_NAME = re.compile(r"(?:^|_)(phantom|thieves|stand_?in)(?=_|$)")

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


def refused_crates():
    # Every dependency of gui but Rune's two.
    names, inside = set(), False
    for line in open("gui/Cargo.toml", encoding="utf-8"):
        if line.startswith("["):
            inside = line.strip().endswith("dependencies]") and "dev-" not in line
            one = re.match(r"\[(?:.*\.)?dependencies\.([\w-]+)\]", line)
            if one:
                names.add(one.group(1))
        elif inside and re.match(r"[\w-]+\s*[=.]", line):
            names.add(re.match(r"[\w-]+", line).group())
    return {n.replace("-", "_") for n in names} - {"rune", "rune_kit"}


def refused(path, crates):
    # (name, line) for every use in the file that its seam refuses.
    parts = path[len("gui/src/") : -len(".rs")].split("/")
    if parts[-1] == "mod":
        parts.pop()
    if parts[0] == "ui":
        own = None
    elif parts[0] == "style" and len(parts) > 1 and (os.path.isdir("gui/src/style/" + parts[1]) or parts[1] == "standin"):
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
    for segs, line, module, used in paths(toks, parts):
        if segs[0] in crates and (used or len(segs) > 1):
            hits.add((segs[0], line))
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
        if full and full[0] not in ("ui", "style"):
            hits.add(("crate::" + full[0], line))
    return hits


crates = refused_crates()
found = {}
listed = ["git", "ls-files", "--cached", "--others", "--exclude-standard", "gui/src/*.rs"]
for path in subprocess.check_output(listed, text=True).split():
    name = path.rsplit("/", 1)[-1]
    if name == "tests.rs" or name.endswith("_tests.rs") or "/tests/" in path or not os.path.exists(path):
        continue
    for used, line in refused(path, crates):
        found.setdefault((path, used), set()).add(line)

bad = False
for (path, used), lines in sorted(found.items()):
    if used not in ALLOWED.get(path, {}):
        bad = True
        print("%s:%s: %s is past the style seam" % (path, ",".join(map(str, sorted(lines))), used))
for path, names in sorted(ALLOWED.items()):
    for used in names:
        if (path, used) not in found:
            bad = True
            print("%s: %s is allowed, but not used any more: drop it from ALLOWED" % (path, used))
if bad:
    sys.exit(
        "scripts/check-style-seam.sh: a style and gui/src/ui/ know nothing of Phantom (#1552, design/ui-kit.md). "
        "Have gui hand in what's needed as plain data: a field of the slot's data or wiring, a Spacing length, "
        "or something crate::ui offers. ALLOWED only shrinks; drop an entry once its use is gone."
    )
ui = sum(path.startswith("gui/src/ui/") for path, _ in found)
print("style seam ok: allowed %d uses in styles, %d in gui/src/ui/" % (len(found) - ui, ui))
PY
