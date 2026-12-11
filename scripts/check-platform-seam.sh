#!/bin/bash
# Fails when a system-specific thing sits outside a 'platform' module (#1138): a cfg on
# target_os, unix or windows (#[cfg], cfg_attr, cfg!), a std::os:: path or a libc:: path, in
# non-test code of a .rs file outside platform/ (or platform.rs). What's left is in ALLOWED
# below, each with its reason; one that no longer has a hit fails too, so the list only shrinks.
# The rule, in one line, is in ARCHITECTURE.md.
# Usage: scripts/check-platform-seam.sh
#
# Test code isn't looked at: files named tests.rs or *_tests.rs, files in a tests/ folder, the
# item after a "#[cfg(test)]" line (a mod, a fn, a block), and a line whose cfg is
# all(test, ...) or that sits on a #[test].
set -euo pipefail
cd "$(dirname "$0")/.."
git ls-files '*.rs' | python3 -I -c "$(cat <<'PY'
import re, sys

# file -> why it keeps system-specific code outside a platform module. Each is a place to look at
# when a system arrives (Windows, #1138), or to move into a platform module, not a licence.
ALLOWED = {
    "client/src/display/app.rs": "the words for Reveal and Finder or Files, by cfg!(target_os = \"macos\"): wording",
    "client/src/display/torrents.rs": "the words for what Reveal does (Finder): wording",
    "gui/src/commands.rs": "REVEAL_KEYWORDS: the other word the palette finds Reveal by, wording",
    "gui/src/main.rs": "the match arm for IconChange::Theme and ::Loaded, which exist on macOS and in the tests only",
    "gui/src/model/settings/app_icon.rs": "IconChange::Theme and ::Loaded, and AppIcon::shown, are the Dock's (macOS, Linux); the tests watch them",
    "gui/src/shortcuts.rs": "a dead_code allow: accelerator is the macOS menu bar's",
    # The service is being moved behind platform by #597 (#1153): each entry goes as that lands.
    "service/src/engine/files.rs": "#597: macOS's FSEvents kinds, by cfg!(target_os = \"macos\")",
    "service/src/engine/reach.rs": "#597: Local Network is macOS's, by cfg!(target_os = \"macos\")",
    "service/src/main.rs": "#597: the service is Unix-only: its modules and main are cfg(unix), a stand-in main elsewhere (#1153)",
    "service/src/spawn_lock.rs": "#597: a dead_code allow, only macOS's tests spawn a child",
}

CFG = re.compile(r"\bcfg(?:_attr)?!?\(.*?(?:\btarget_os\b|\btarget_family\b|\bunix\b|\bwindows\b)")
PATH = re.compile(r"\bstd::os::|\blibc::")


def tests_file(path):
    name = path.rsplit("/", 1)[-1]
    return name == "tests.rs" or name.endswith("_tests.rs") or "/tests/" in path


def platform_file(path):
    return "/platform/" in path or path.endswith("/platform.rs")


def test_item_end(lines, n):
    # The line the item after a "#[cfg(test)]" on line n ends on: its closing brace, or its ";".
    depth, opened = 0, False
    for m in range(n + 1, len(lines)):
        code = lines[m].split("//", 1)[0]
        depth += code.count("{") - code.count("}")
        opened = opened or "{" in code
        if (opened and depth <= 0) or (not opened and code.rstrip().endswith(";")):
            return m
    return len(lines) - 1


found = {}
for path in sys.stdin.read().split():
    if platform_file(path) or tests_file(path):
        continue
    lines = open(path, encoding="utf-8").read().split("\n")
    skip_to = -1
    for n, line in enumerate(lines):
        if re.match(r"\s*#\[cfg\(test\)\]\s*$", line):
            skip_to = max(skip_to, test_item_end(lines, n))
        if n <= skip_to:
            continue
        code = line.split("//", 1)[0]
        if not (CFG.search(code) or PATH.search(code)):
            continue
        if re.search(r"\bcfg\(all\(test\b", code) or any(re.match(r"\s*#\[(\w+::)?test\b", l) for l in lines[n + 1 : n + 4]):
            continue
        found.setdefault(path, []).append(n + 1)

bad = False
for path, hits in sorted(found.items()):
    if path not in ALLOWED:
        bad = True
        print(path + ":" + ",".join(map(str, hits)) + ": system-specific code outside a platform module")
for path in sorted(ALLOWED):
    if path not in found:
        bad = True
        print(path + ": allowed, but has nothing system-specific any more: drop it from ALLOWED")
if bad:
    sys.exit("scripts/check-platform-seam.sh: move it behind a platform module, or allow the file with its reason")
print("platform seam ok: %d files allowed" % len(found))
PY
)"
