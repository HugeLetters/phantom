# Faster tests, CI, builds and queue

What would make our workflow faster, measured 2026-12-25 on master at `92397aaf`, Rust 1.100.0. Research only: nothing here is built yet.

**Where the time goes:** in the week from 18 December the laptop's two slots ran 1,659 jobs in 78 hours. A test run spends about 43% of its time compiling and 57% testing. Most runs want one crate's tests but build every crate's.

| # | Change | Saves | Effort | Risk | Do it? |
| --- | --- | --- | --- | --- | --- |
| 1 | Turn off thin-local LTO in the test profile | **Measured:** GUI test compile 967 → 510 CPU-seconds (−47%). Its style tests then cost 11% more CPU. Wall time: not shown, the laptop's load changed | One line, one rebuild of all dependencies | Low | **Now** |
| 2 | A filtered run builds only the test program it needs | **Measured** after a GUI-only switch: a GUI run compiles in 199 instead of 258 s (−23%). **Worked out:** a service run skips all 258 s | Small change in `heavy.sh` and the docs | Low: a filter that needs an integration test must keep the full build | **Now** |
| 3 | Small runs go before big ones in the queue | **Simulated** on today's jobs, 9:00 on: small runs' 90th-percentile wait 38 → 9 min; big runs' 44 → 55 min | Small change in `heavy.sh` and its test | Low, with a 2-hour limit on being overtaken | **Now** |
| 4 | macOS CI: keep one command shape in its last steps | **From CI logs:** 79 s (watcher step) and 82–86 s (AppKit step) of rebuilding per job of 9–17 min | Two lines | Low | **Now** |
| 5 | Test the merge on GitHub before landing, when master has moved | Stops breaks like #1431 with #1440. Costs 7–10 min for about half the landings, and no laptop time | `land.sh` and a workflow trigger | Medium: a new step in landing | **Now** |
| 6 | Compile check before a queued test run | **From the log:** 57 of 785 test runs ended in cargo's error status, mostly a compile error (1.4 h of slot time); those with a logged wait had waited a median 7 min | Habit now; a check-only lane later | Low | **Now** as a habit |
| 7 | `debug = "line-tables-only"` for our crates | Programs half the size (GUI 313 → 136 MB). Compile time **unmeasured** | One line | Low: debugger loses variables | Try |
| 8 | A third laptop slot for `check` and `clippy` only | **Estimated:** 326 runs a week stop waiting | Medium | Medium: memory | Try after 3 |
| 9 | Split the CI jobs further (a job for the no-default-features test) | **From CI logs:** 44–50 s off the Linux job | Small | Low | Try |
| 10 | GUI tests at `opt-level = 0` | **Measured:** 967 → 222 CPU-seconds to compile. The tests' own cost **unmeasured** | One line | Slower GUI property tests: #194 found 5× | Try, for style and view tests only |
| 11 | mold or wild instead of lld | **Measured:** at most about 0.5 s a link | Small | Low | No |
| 12 | Compiler threads, Cranelift | Unmeasured | Nightly, or a trick | High for us | No, wait for stable |

## How far to trust the numbers

- **The laptop was never quiet.** Load was 5 to 50. Where the wall time says nothing, the table uses CPU time (user time of the whole build), which moves less with load.
- **Most of runs A and B is thrown away.** They ran side by side for 40 minutes and, by my mistake, also shared one build folder. Each waited for the other's lock and dropped the other's incremental cache. Only the time of each link and rustc's own breakdown are used from that stretch. B was stopped early; A hit its time limit before the debug-info part.
- **Runs C and D** used a folder of their own, one after the other, beside other agents' jobs. Compare only within a run. One measurement each.
- **The log starts when a run gets its slot.** Waits come from agents' own logs: 534 laptop runs this week.
- Two runs of 8.3 hours on 24 December are left out: the laptop's lid was shut.

## Where the laptop's hours go

78.0 hours, 18 to 25 December:

| By profile | Runs | Hours |
| --- | --- | --- |
| debug and test | 1,413 | 51.9 |
| release | 235 | 24.3 |
| `perf` | 11 | 1.8 |

| Within them | Runs | Hours |
| --- | --- | --- |
| `nextest run`, all | 785 | 47.3 |
| – GUI tests only, by its filter | 288 | 16.5 |
| – service tests only | 197 | 10.0 |
| – the full suite | 86 | 7.5 |
| – the long property profile or raised case counts | 46 | 3.7 |
| Renders and benchmarks | 211 | 16.9 |
| `tmp-` branches (a deliberate break, a before-and-after) | 173 | 12.5 |

The rows of the second table overlap.

- **Compiling against testing:** in 297 debug test runs with both times in their log, 13.0 h compiled and 17.3 h tested. Median compile 150 s, median test 80 s.
- **Switching branches is normal:** 1,056 of 1,659 runs came after another branch in their slot. Their median was 122 s, against 43 s on the same branch. This isn't all the switch: the commands differ too.
- **Dependencies are rarely rebuilt.** 12 of the 534 logged runs rebuilt more than three, 0.9 h of compiling in all. The `--workspace` rule works. The worst were the first `perf` build in a slot (15 and 12 min).
- **Almost nothing runs twice:** 15 repeats of the same commit and command in a week, 0.5 h. Merging equal runs isn't worth building.
- **Waits today:** median 5 min, 75th percentile 19, 90th 32, longest 55.
- **One agent often queues five or six runs in the same second.** Each is its own branch, so each costs a switch and a compile.

## Do now

### 1. No thin-local LTO in tests

`[profile.test.package.gui] opt-level = 1` (#194) brings a second cost with it. Cargo's default, `lto = false`, optimizes a crate again across its own codegen units, except at `opt-level = 0` ([Cargo book, `lto`](https://doc.rust-lang.org/cargo/reference/profiles.html#lto)). rustc's breakdown shows it as the biggest single part of the GUI's test compile: 68 of 151 s.

| GUI's test program, compiled whole (run C) | CPU | Wall | Its 198 style tests: CPU | Wall |
| --- | --- | --- | --- | --- |
| As now | 967 s | 157 s | 270 s | 44 s |
| No thin-local LTO | 510 s | 156 s | 299 s | 54 s |
| `opt-level = 0` | 222 s | 143 s | cut off | cut off |

The wall times barely differ because the laptop was busier in the second and third row: parts of the compiler that don't depend on the setting took two to three times longer. So the CPU saving is measured, and a faster wall time is expected but not shown. "As now" also built six small crates of ours, a small part of its CPU.

```toml
[profile.test]
lto = "off"
```

It has to be the whole profile: a package override can't set `lto` (same page, *Overrides*). So dependencies are rebuilt once in each slot. The run above set it for the GUI alone, through a wrapper.

**For the whole profile**, timed before building it (one job on the busy laptop, CPU time): compiling the GUI and its tests took 831 s instead of 1,783 and 1,720 s, and the whole GUI suite 1,606 s instead of 1,426 s, so both together about 23% less. On CI the 500-case run took 180 s, against 143 to 198 s in six runs without it.

It should help CI as well. There the GUI is compiled on 4 cores and compiling takes 2 min 51 s to 3 min 28 s of the Linux job.

### 2. Build only the test program that's needed

`cargo nextest run --workspace -E 'package(gui) …'` compiles all test programs, then runs one. Cargo builds the plain programs too, because integration tests need them ([cargo test, *Target selection*](https://doc.rust-lang.org/cargo/commands/cargo-test.html#target-selection)). So a style test also waits for the service, its 20 integration tests, and a second GUI.

`--workspace --bin phantom-gui` keeps the dependencies' features, so nothing else is rebuilt, and compiles the one program.

| Run D: slot moves to another commit, 42 files of `gui` differ | CPU | Wall |
| --- | --- | --- |
| The GUI's test program only | 1,024 s | 199 s |
| Then everything else (the plain GUI) | 418 s | 59 s |

So a GUI run gets its tests about a quarter sooner. The gain grows in two cases:

- **A service run after a GUI change.** `service` doesn't depend on `gui`, so it needs none of those 258 s. Today it pays them all. (Worked out from the table, not timed.)
- **After change 1**, when the GUI's test program is a smaller share of the whole.

If the service differs too, a GUI run also skips its programs. Run D had no time left to measure that.

`heavy.sh` could add it when a filter names only `package(gui)` or `package(service)`. It must leave the run alone if the filter can match an integration test. Simplest rule: the person writes `--bin`, the table in [agent-workflow.md](../agent-workflow.md) shows it, and `heavy.sh` prints a hint.

### 3. Small runs first

Replaying today's 347 jobs, with their real run times and arrival times worked out from the waits:

| Queue, 9:00 on | Small runs: median / 90th / longest wait | Big runs |
| --- | --- | --- |
| As now | 8 / 38 / 50 min | 13 / 44 / 51 min |
| **Small first** | **4 / 9 / 17** | 20 / 55 / 68 |
| One slot only for small | 6 / 21 / 28 | 15 / 47 / 68 |
| At most one big at a time | 6 / 17 / 23 | 15 / 51 / 68 |

- "Big" is read from the command: release or `perf`, a render, a benchmark, the long profile, model, race or oracle tests, or a whole suite with no filter. The rest is small: 220 of 347 runs, median 93 s.
- Landings stay first. A big run that has waited two hours can't be overtaken.
- 95 jobs had no logged wait, so they got their neighbours'. Jobs still waiting at the time aren't in it.
- The biggest effect is not in the order. If every run were 20% shorter (changes 1 and 2), the total wait would fall from 35 to 20 hours with the queue as it is.

### 4. macOS CI: stop rebuilding in the last steps

Two steps use `-p`, which picks other features and rebuilds: the FSEvents watcher (`-p service`, 79 s of compiling for a 2 s test) and AppKit (`-p gui`, 82–86 s). Use `cargo nextest run --workspace … -E 'test(the_watcher…)'` and `cargo test --workspace --test appkit --test open_events`. It's the rule `heavy.sh` already applies here. The saving assumes everything is then up to date; not tried.

### 5. Test the merge before landing

**The case:** #1431 merged at 16:41 UTC. #1440 had run its CI at 16:18 and merged at 17:09. Each was green alone; together one test failed, and master went red.

Of the 82 PRs merged this week, 45 landed after master had moved past what their CI tested, 44 of them by code. So this can happen often, though in the last 100 runs on master I found one Linux failure of this kind.

| Way | Cost per landing | Catches it? |
| --- | --- | --- |
| On the laptop, warm, GUI alone | about 5 min: 3.2 compiling, 1.8 testing (medians of logged runs) | Yes |
| On the laptop, warm, everything | about 6.5 min: 3.5 and 2.9 | Yes |
| **On GitHub's Linux runner** | 7 min (GUI) to 10 min (all), starts in about 7 s, no laptop time | Yes |
| GitHub's merge queue | – | Not available |
| "Up to date" as a branch rule | The whole CI again, macOS too | Yes |
| As now, fix after | None, until master is red for everyone | No |

- **The merge queue is still for organisations only:** "available in any public repository owned by an organization" or on Enterprise Cloud ([GitHub docs](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-a-merge-queue)). Ours belongs to a personal account. Moving it to a free organisation would open it.
- **The branch rule** ([GitHub docs](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches#require-status-checks-before-merging)) needs a new commit on the PR each time. That restarts every job, and the macOS one gets no runner about half the time. Every landing also puts all other open PRs out of date.
- **On the laptop** it would add about 4 to 5 h of slot time a week, at the front of the queue.

**Recommended:** `land.sh` pushes its merge to a `landing/<pr>` branch, and a small workflow runs Lint and the Linux tests on it, scoped by `ci-scope.sh` over the PR's changes and master's since. Skip it when master hasn't moved by code since the PR's CI: that CI already tested the merge. Lint there also takes the landing's clippy and check off the laptop. Landings go one at a time, so about six an hour when each needs the test. #1442 (interface PRs without a macOS runner) fits beside it unchanged.

### 6. Habits that make runs unnecessary

- **Check before you queue tests.** `cargo check` takes a median 6 s on the laptop once it has a slot, and clippy 21 s. 57 test runs this week ended in cargo's error status, 22 of them today. With small runs first, a check comes back in minutes, so queue the check, then the tests.
- **One run for a set of deliberate breaks.** Seven branches that each break one line cost seven switches. Put the breaks behind a test-only switch and run them in one go.
- **Debug builds for stills.** Release runs took 24 h this week but only 2.4 h today; keep it so.
- **No full suite before pushing:** 86 of them took 7.5 h, and CI runs it anyway.

## Try

- **Smaller debug info (7).** Cargo's own advice for fast builds ([Cargo book, *Build performance*](https://doc.rust-lang.org/cargo/guide/build-performance.html)), and CI already does it. Measured here only by size: the service's plain program is 85 instead of 185 MB, and linking the GUI's took 0.6 s instead of about 1 s. Backtraces keep line numbers.
- **A check-only third slot (8).** One GUI test compile peaks at 4.3 GB, so a third full slot doesn't fit safely in 14 GB: the laptop already had 2.5 GB in swap. A check stops before that part, at about 1.4 GB. It needs its own build folder. In the simulation, three slots with every run 1.5 times slower gain nothing.
- **GUI tests at `opt-level = 0` (10)** compile with less than a quarter of the CPU. #194 raised it because the property tests ran 5 times faster, so this could only be a second profile for style and view tests. A second profile means a second set of build files. Try it only if change 1 isn't enough.
- **The no-default-features test as its own CI job (9).** It rebuilds the GUI for 44–50 s at the end of the Linux job.
- **macOS runners.** From 21 to 25 December 187 macOS jobs got no machine and 202 ran. GitHub's own message blames capacity for Apple-chip Macs, and [others report the same 15-minute cancellations](https://github.com/actions/runner/issues/4833) since November.
  - Ask for fewer: skip the job on PRs that #1442 lets land without it.
  - `macos-15-intel` has 4 cores and 14 GB, against 3 and 7 ([runner list](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)), and may have a shorter queue. One [guide](https://macbuildcloud.com/guides/github-actions-macos-jobs-cancelled/) says Intel was hit too on 4 November. Worth one trial job.
  - The limit of five macOS jobs at a time ([limits](https://docs.github.com/en/actions/reference/limits)) can also bite when many PRs are open.
- **The laptop's power setting.** It runs `powersave` with the hint `balance_performance`. `performance` favours speed ([kernel docs](https://docs.kernel.org/admin-guide/pm/amd-pstate.html)). It needs root and makes more heat; unmeasured.

## Not worth it

- **mold, wild.** lld has been Rust's default on x86-64 Linux [since 1.90](https://blog.rust-lang.org/2025/09/01/rust-lld-on-1.90.0-stable/). The same inputs linked three times each, on a busy laptop:

  | Program | lld | mold 3.1.0 | wild 0.11.0 |
  | --- | --- | --- | --- |
  | service, 185 MB | 0.9–1.0 s | 0.7–2.0 s | 0.5–0.6 s |
  | GUI, 313 MB | 1.7–2.2 s | 1.4–2.1 s | 1.4–2.1 s |

  Two of these links ran at the same time, so the spread is large. A faster linker can't win more than about a second from a compile of minutes.
- **tmpfs, or no copy-on-write, for build folders.** Links to either took 2.0–4.5 s in the same replay, slower than the normal folder; load may have changed in between, but nothing suggests a gain. A slot's folder is over 70 GB and the laptop has 14 GB of memory.
- **The compiler's parallel frontend.** `--jobs-frontend` is in the stable manual, but 1.100 refuses it without `-Z unstable-options`, and [1.101's source](https://github.com/rust-lang/rust/blob/1.101.0/compiler/rustc_session/src/config.rs) still marks it unstable. We pin the Rust that Verus pins, so nightly would mean a second toolchain. My timing of it was spoiled. Look again when it's stable: before the last phase the GUI's compile is mostly one thread.
- **Cranelift.** Nightly only, and its programs run slower (Cargo book, *Build performance*). From docs alone.
- **`-Zshare-generics`.** Unstable as well, so it has the same toolchain cost. Not measured.
- **Rust 1.101** (24 December): its [release notes](https://doc.rust-lang.org/stable/releases.html) list nothing that speeds up our builds.
- **sccache.** It skips crates built incrementally, which are ours ([its docs](https://github.com/mozilla/sccache/blob/main/docs/Rust.md)). Our dependencies already stay in the slots, so little is left for it to save.
- **cargo-hakari.** `--workspace` already gives one set of features: see the 12 rebuilds above.
- **Splitting `gui` or `service`.** Measured on 1 December: no gain for an edit, perhaps 30–50 s on a clean build. The GUI has grown from 57,000 to 96,000 lines since. Changes 1 and 2 attack the same cost for far less work.
- **Trimming dependencies.** 54 crates are there in two or more versions, mostly through Rune and the Windows and macOS bindings. They're compiled once per slot, so removing them saves nothing daily.
- **Splitting tests over machines, or archives.** nextest [can do both](https://nexte.st/docs/ci-features/archiving/). In a Linux CI job of about 10 minutes, tests take 2.5 to 5, and each part would start with moving about a gigabyte of programs. Not measured.
- **The slowest tests.** None holds up the suite alone: the longest take 60–110 s of a suite of 120–240 s. What matters is their total CPU, not one test.
- **More slots of the full kind.** See *Try*: memory.
- **Other hosts for macOS.** Cirrus CI [closed on 1 June](https://cirruslabs.org/). CircleCI gives [30,000 free macOS credits a month](https://support.circleci.com/en/articles/15091231-are-free-credits-available-for-macos-open-source-projects) at [200 a minute](https://circleci.com/pricing/price-list/): 150 minutes, or about 10 to 15 of our jobs. Azure's [public projects are retired](https://learn.microsoft.com/en-us/azure/devops/pipelines/licensing/concurrent-jobs). A self-hosted runner on the user's Mac is out: the repo is public.
- **The Mac's slots.** This log has 14 test runs there: 10 hit their time limit. Mac-only work only, as now.
- **CI's caches.** Every job I read found its cache. The two sets add up to 11 GB, just over GitHub's 10 GB, and the old set is the one that goes.

## CI, for reference

Successful jobs among 40 runs, 24 to 25 December:

| Job | Median | Longest | Mostly |
| --- | --- | --- | --- |
| Lint | 1.3 min | 1.5 | clippy, 25 s |
| Windows | 2.1 | 2.4 | restoring the cache, checking |
| Linux tests | 7.2 | 10.3 | 3 min compiling, 2.5–5 testing |
| macOS tests | 10.7 | 19.4 | 5 min compiling, 2–5 testing |
| Long runs, when they run | 5.4–6.7 | 6.7 | 1–2.7 min compiling, then the cases |

Linux and Windows jobs start within seconds.