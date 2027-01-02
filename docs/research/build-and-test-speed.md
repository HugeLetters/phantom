# Faster tests, CI and builds

What was measured on 25 December 2026, what came of it, and what isn't worth trying again. The measurements are in this
file's history: `git log -p -- docs/research/build-and-test-speed.md`.

## Done

1. **No LTO in the test profile** (`Cargo.toml`): compiling the GUI's tests takes about half the processor time.
2. **A filtered run builds only the test program it needs** (`--bin`, in [agent-workflow.md](../agent-workflow.md) step 4):
   a GUI run got its tests about a quarter sooner.
3. **Small runs go before big ones** in `heavy.sh`'s queue. In a replay of a day's jobs, the small runs' 90th-percentile
   wait fell from 38 to 9 minutes, and the big ones' rose from 44 to 55.
4. **One command shape in CI's macOS job:** `--workspace` everywhere, so its last steps rebuild nothing.

## Open

- **Test the merge on GitHub before landing,** when master has moved since the PR's checks. Two PRs, each green, broke
  master together (#1431 with #1440); `land.sh` compiles the merge but runs no tests. The plan: `land.sh` pushes the merge to a branch of
  its own, and a small workflow runs the Linux tests on it. 7 to 10 minutes for about half the landings. Every other way
  costs more: on the laptop 5 minutes of a slot each, and GitHub's rule that a branch is up to date runs everything again.
- **`debug = "line-tables-only"` for our own crates:** programs half the size. Compile time not measured. CI does it.
- **A third laptop slot for `check` and `clippy` only.** Three full slots don't fit in 14 GB: one GUI test compile takes 4.3 GB.
- **GUI tests at `opt-level = 0`:** a quarter of the processor time to compile, but property tests run about 5 times
  slower (#194). Only as a second profile for the style and view tests.
- **The test without default features as a CI job of its own:** 44–50 s off the Linux job.
- **A trial of `macos-15-intel`:** more cores than GitHub's Apple-chip runners, which often get no machine; its queue may be shorter.
- **The laptop's `performance` power setting:** not measured, needs root, makes more heat.
- **Several deliberate breaks in one run,** behind a switch only tests have: as a branch each, every one costs a slot a rebuild.

## Turned down

| | Why | Look again when |
|---|---|---|
| GitHub's merge queue | only for repositories of an organization | the repository moves to one |
| mold or wild as the linker | about a second saved of a compile of minutes; lld is already the default | |
| A memory disk, or no copy-on-write, for build folders | no faster; a slot's folder is over 70 GB | |
| The compiler's parallel frontend, `-Zshare-generics` | unstable, and we pin the Rust that Verus pins | they're stable |
| Cranelift | nightly only, and its programs run slower | it's stable |
| sccache | skips crates built incrementally, which are ours | |
| cargo-hakari | `--workspace` already gives one set of features | |
| Splitting `gui` or `service` | no gain for an edit, 30–50 s on a clean build | |
| Fewer dependencies, or tests split over machines | they're compiled once for each slot; moving the programs costs about what it saves | |
| A slot for small runs only, or one big run at a time | in the same replay small runs still waited 21 and 17 minutes, against 9 | |
| Merging equal runs in the queue | 15 in a week, half an hour | |
| Another host for macOS | Cirrus closed; CircleCI's free credits are 10 to 15 jobs a month; the user's Mac can't serve a public repository | a host offers more |
