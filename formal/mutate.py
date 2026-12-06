#!/usr/bin/env python3
"""The mutation audit of the formal checks (#617): seeds each bug in formal/mutants.py into the code,
runs the checks, and says which caught it. A bug no check catches means the spec is too weak.

    formal/mutate.py link [NAME...]   the Stateright model, beside the connection's property tests
    formal/mutate.py gate [NAME...]   the Verus proofs, beside the gate's unit tables

Run from the worktree, tree committed or not: each mutant is written into the file, run on the Linux
worker (scripts/heavy.sh, formal/gate/verify.sh's ssh), and the file put back, however the run ends.
Prints a Markdown table; each run's log goes to $TMPDIR/mutants/.
"""

import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from mutants import GATE, LINK  # noqa: E402

repo = Path(__file__).resolve().parents[1]
logs = Path(os.environ.get("TMPDIR", "/tmp")) / "mutants"
logs.mkdir(exist_ok=True)
env = dict(os.environ, PHANTOM_HEAVY_WHERE="remote")


def seeded(path, old, new):
    """`path`'s text with `old`, which must be there once, made `new`."""
    text = (repo / path).read_text()
    if text.count(old) != 1:
        sys.exit(f"mutate: {old!r} is in {path} {text.count(old)} times, not once")
    return text.replace(old, new)


def failed(log):
    """The tests a cargo test log says failed."""
    return sorted(set(re.findall(r"^test (\S+) \.\.\. FAILED", log, re.M)))


def cargo(name, args):
    run = subprocess.run(
        ["scripts/heavy.sh", "1500", "cargo", "test", *args], cwd=repo, env=env, capture_output=True, text=True
    )
    log = run.stdout + run.stderr
    (logs / f"{name}.log").write_text(log)
    if run.returncode != 0 and not failed(log):
        return ["(didn't build or run: see the log)"]
    return failed(log)


def with_mutant(path, text, run):
    original = (repo / path).read_text()
    try:
        (repo / path).write_text(text)
        return run()
    finally:
        (repo / path).write_text(original)


def verus(name, files):
    """The Verus lemmas that fail with `files` (path: text) in place of the checkout's."""
    with tempfile.TemporaryDirectory() as tmp:
        for path in ["lifecycle/src/gate.rs", "lifecycle/src/disk.rs"]:
            (Path(tmp) / path).parent.mkdir(parents=True, exist_ok=True)
            (Path(tmp) / path).write_text(files.get(path, (repo / path).read_text()))
        source = subprocess.run(
            [sys.executable, str(repo / "formal/gate/extract.py"), tmp], capture_output=True, text=True, check=True
        ).stdout
    run = subprocess.run([str(repo / "formal/gate/verify.sh"), "-"], input=source, capture_output=True, text=True)
    log = run.stdout + run.stderr
    (logs / f"{name}.verus.log").write_text(log)
    lines = source.splitlines()
    lemmas = set()
    for n in re.findall(r"gate_proofs\.rs:(\d+)", log):
        for line in reversed(lines[: int(n)]):
            m = re.match(r"\s*proof fn (\w+)", line)
            if m:
                lemmas.add(m.group(1))
                break
    if run.returncode != 0 and not lemmas:
        return ["(didn't verify: see the log)"]
    return sorted(lemmas)


def short(names, prefix):
    return ", ".join(n.removeprefix(prefix) for n in names) or "**survived**"


def main():
    target, only = sys.argv[1], set(sys.argv[2:])
    mutants = {"link": LINK, "gate": GATE}[target]
    if target == "link":
        print("| # | Bug seeded | Stateright (`explore`) | Property tests (`connection::tests`) |")
    else:
        print("| # | Bug seeded | Verus lemmas failing | Unit tables (`gate::tests`) |")
    print("|---|---|---|---|")
    for i, (name, says, path, old, new) in enumerate(mutants, 1):
        if only and name not in only:
            continue
        text = seeded(path, old, new)
        if target == "link":
            fails = with_mutant(path, text, lambda: cargo(name, ["-p", "client", "--lib", "connection::"]))
            model = [f for f in fails if "explore" in f or f.startswith("(")]
            tests = [f for f in fails if "explore" not in f]
            # The model's own report names the property: the first line of its panic.
            log = (logs / f"{name}.log").read_text()
            props = re.findall(r'Unexpected "([^"]+)" counterexample|Expected a "([^"]+)" example', log)
            caught = "; ".join(a or b for a, b in props) if model else ""
            print(f"| {i} | {says} | {caught or short(model, '')} | {short(tests, 'connection::tests::')} |", flush=True)
        else:
            lemmas = verus(name, {path: text})
            tests = with_mutant(path, text, lambda: cargo(name, ["-p", "lifecycle", "--lib", "gate::"]))
            print(f"| {i} | {says} | {short(lemmas, '')} | {short(tests, 'gate::tests::')} |", flush=True)


main()
