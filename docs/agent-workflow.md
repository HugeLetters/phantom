# Working on an issue

0. **Words:** read the root `GLOSSARY.md` and the `GLOSSARY.md` of the domain you touch
   (`gui/`, `service/`). A new term goes to the domain that alone uses it, else to the root.
   Touching librqbit: read [docs/research/librqbit.md](research/librqbit.md), and update it with
   whatever you learn.
1. **Worktree:** `scripts/new-worktree.sh <issue> <slug>` (from any checkout). It fetches, adds
   `../<slug>`, beside the main checkout (`phantom/master`) in `phantom/`, on branch
   `<issue>-<slug>` from `origin/master` (an existing branch is checked out instead). Its `target/` starts empty and mostly stays small:
   builds run in a shared, warm folder (step 4), which puts the programs `cargo build` made into
   `target/debug/` as usual. Rerunning it is safe. Do everything in the worktree; the
   main checkout belongs to the coordinator. `target` is a link to `target.noindex`, which
   Spotlight skips; use `target/...` paths as usual.
2. **Isolation:** a real service only ever runs with `PHANTOM_DATA_DIR` and
   `PHANTOM_DOWNLOAD_DIR` in a temp dir. The GUI runs headless (`--snap`, `--tree`, `--script`;
   `PHANTOM_HEADLESS_SERVICE=1` to show a real service); never open windows, never run
   `scripts/install-mac.sh`. A build without the `headless` feature (what users install) refuses
   every `--` argument, and `phantom-service` every argument, before anything starts (#1085): never
   rely on that to run a binary without the two variables below. A binary run from Cargo's build
   folder (`target/`, any `CARGO_TARGET_DIR`, a `.app` assembled there) also refuses to start without
   `PHANTOM_DATA_DIR`, exit 2 with one line (`proto::build_folder`, #1088): a headless GUI, which picks
   its own temp dirs, and an installed or unpacked Phantom elsewhere don't meet it. It stops the slip; it's
   no reason to leave either variable out, and `PHANTOM_DATA_DIR=$(mktemp -d)` is the command. Still set both variables to a temp dir for every render and GIF
   run: a headless GUI falls back to a fresh temp dir by itself (`isolate_headless` in
   `gui/src/main.rs`), but the explicit variables are the rule, the fallback a safety net.
   Diagnosing a failure in a real install or a test that spawns a service: [docs/service-log.md](service-log.md) reads `service.log`.
3. **Decisions:** user-visible choices the issue doesn't settle (wording, placement, behaviour)
   go to the user: take the most conservative option and ask on the desk (`desk_ask`, label
   `pr:<n>` once the PR exists), one entry per question, with your recommendation. A PR's
   questions hang under its review entry: find it with `desk_list` (title "Review PR #<n>…") and
   pass it as `parent`; if it doesn't exist yet, create it first.

   **Small, reversible details don't wait.** A spacing, a label, a placement within an existing
   screen, or a default that's easy to change: decide it, build it, and file its own desk entry
   worded "Decided X; say if you object", so work goes on while the user reads. New screens, new
   behaviour, installs, data formats, dependencies and anything public still wait for an answer.

   **Seam changes: a sketch first.** Before building anything that adds or changes a seam (a
   public type or function of a crate, a crate boundary, the protocol, stored data, or a rule
   moving into `lifecycle`), stop and report a short sketch: the signatures, who calls what, and
   a small diagram if it helps. The coordinator takes it to the user, and you build only once they
   agree. Bug fixes, tests and changes inside one module don't need one. A new or changed ADR goes
   the same way before it's committed. A PR that changes a seam updates
   [ARCHITECTURE.md](../ARCHITECTURE.md) (the crate map) or the crate's own doc in the same PR.

   **UI wording and layout rules** are in [gui/GUIDELINES.md](../gui/GUIDELINES.md). When the user
   corrects the GUI's wording or behaviour, the PR that applies it also adds the rule there.
3c. **Fixing a bug: restore a rule, don't add a case** (the user, 2026-12-03). A failing seed is a
   symptom, and the fix answers to the rules, not to the seed:
   - **Name the rule the fix restores**, from [ADR 0014](adr/0014-surprises-stop-check-decides.md) and the
     ADR it touches. If the fix needs a rule that isn't written anywhere, stop: it's a design question
     for the user, and the fix doesn't merge.
   - **Count what it adds and removes:** stored fields, flags, branches, model rules. The PR says so. A
     fix that **adds** any of them goes to the user for the merge, as a seam change does. A fix that
     adds none may merge by the usual rules.
   - **Classes before cases.** Before fixing, search #773 and the closed issues for siblings: the same
     features meeting in the same way. With two or more, fix nothing. Write up the class and the
     simplest model that removes it, for the user.
   - **The engine model follows the rules, not the engine.** When the two disagree, decide which one
     breaks a written rule. If neither does, the rules are incomplete, and that's the user's call. Don't
     bend either side until the two agree.
   - **Before proposing any behaviour**, search the ADRs and issues' "Decided:" lines for the topic, and
     quote any earlier decision in the proposal.
4. **Checks:** run what your change can break; CI runs the full suite, once per PR.
   1. *Local, while working:* `cargo fmt`; `cargo check` of the touched crates; the tests your change
      adds or touches (a new one seen failing before it passes); and the row below that matches.
      Each command goes after `scripts/heavy.sh <seconds>`.

      | Changed | Run |
      | --- | --- |
      | a style (`gui/src/style/`) | `cargo nextest run --workspace --bin phantom-gui -E 'test(/thieves\|reload\|wired\|highlight\|style/)'` |
      | Phantom Thieves (`thieves/`) | `cargo nextest run --workspace -E 'package(thieves) or (package(gui) and test(/thieves\|wired\|highlight\|style/))'` |
      | a view | `cargo nextest run --workspace --bin phantom-gui -E 'test(/<screen>/)'`, e.g. `space`, `moving`; for `settings` and `files`, which `gui/tests/` tests too, `--workspace -E 'package(gui) and test(/<screen>/)'` |
      | the shared UI parts (`kit/`) | the tests near it, by name: `cargo nextest run --workspace -E 'package(kit) or test(/<part>\|<a screen with it>/)'`; the PR's CI runs all of them, and the merge waits for it |
      | the GUI's model (`gui/src/model*`) | the tests near it, by name: `cargo nextest run --workspace --bin phantom-gui -E 'test(/<part>/)'` |
      | the service | `cargo nextest run -p service` |
      | a shared crate (`lifecycle`, `proto`, …) | `cargo nextest run --workspace -E 'rdeps(<crate>)'` |
      | scripts only | the script's own `scripts/test-*.sh`, if it has one; no cargo |

      `--bin phantom-gui` or `--bin phantom-service` builds that one test program instead of all of them,
      and so leaves out the tests in the crate's `tests/` folder: when the filter could name one of those,
      or you aren't sure, leave `--bin` out.

      The whole workspace, clippy and the Windows check run locally only for engine work or with CI
      down. Also local, because CI can't do them: stills and GIFs (step 5), measurements, Linux
      desktop checks, installing a build.
   1b. *Early feedback on engine work, optional:* before pushing, `scripts/heavy.sh --if-free <seconds>
      cargo nextest run --workspace` (and `cargo clippy --workspace --all-targets -- -D warnings`: a
      warning fails, as in CI) takes a slot only if one is free right now; otherwise it exits 75 at
      once and you rely on CI. It never replaces CI.
   2. *PR CI* (`.github/workflows/ci.yml`, GitHub-hosted runners only): Lint (fmt, clippy
      `-D warnings`), Linux tests, macOS tests (with `appkit` and `open_events`), Windows (a real
      MSVC `cargo check`, the platform-free crates' tests, and the service's where the PR can affect it). GitHub's macOS
      runners are often short (a quarter of runs get none). An engine-model case goes
      by its cause, not as a case: one that matches a cause in
      [#773](https://github.com/HugeLetters/phantom/issues/773) gets one line there (commit, seed,
      steps) and no issue of its own; a new cause on the engine's side (what a person sees, or
      files) gets its own issue; a new model-only cause gets an entry in #773. An oracle failure (a
      person's files) always gets its own issue at once. The *Long runs* job (engine and lifecycle at
      `PROPTEST_CASES=256`, GUI generated tests at 500) also runs on a PR that touches what a part
      covers: `lifecycle/`, `undo/`, `settings_changes/` or `cases/` for both, `service/src/engine/`
      for the engine's, `gui/src/model` or `gui/src/tests/generated.rs` for the GUI's, and the part's
      `proptest-regressions/`; otherwise it passes at once. A PR that touches only `gui/`, `kit/`, `thieves/`, `design/`,
      `docs/` or `*.md` runs gui's, kit's and thieves' tests alone, or none (`scripts/ci-scope.sh`); master runs everything.
      `master` is protected: merge only on green, and only through `scripts/land.sh <pr>`,
      never `gh pr merge` or the merge API directly. It merges the PR onto the newest master in a
      scratch worktree, checks and clippies that merge (a PR green on its own base can still break
      master next to another one, as #825 and #827 did), and squash-merges with the head pinned.
      A conflict means rebase. **A PR that touches only `gui/`, `kit/`, `thieves/`, `design/`, `docs/`, `*.md` or the
      screens' words (`client/src/display/`) doesn't wait for CI** (the user, 2026-12-30): run the tests it can break here, then
      `scripts/land.sh <pr> --visual`, which refuses any other PR and one with a failed check. One that touches `kit/` waits for CI's *Linux tests*, which run
      everything the shared parts can break (the user, 2026-12-31). Master's CI
      still runs everything after; fix what it finds. So GitHub itself requires no check, `land.sh` does. A known flake gets one rerun
      (`gh run rerun --failed`); a second failure is real, or goes to its flake issue with the log.
      A PR that touches only the interface or docs, and nothing made for the Mac
      (`scripts/without-mac.sh`), skips the macOS job (the user, 2026-12-27): the Linux job runs the
      same tests, and master's CI runs them on a Mac after the merge. Before such a PR
      merges, run the tests it adds or edits once on our own Mac, by name (`PHANTOM_HEAVY_WHERE=mac
      scripts/heavy.sh 1800 cargo nextest run -p gui -E 'test(name)'`), and say so in the PR (the user, 2026-12-28:
      #1623's test failed only on a Mac, and nobody saw it for hours). Any other PR waits for it: don't
      merge on a red macOS job, and if it gets no runner (cancelled with no steps run), rerun it until
      it does. A run on our own Mac doesn't count for the merge.
   3. *Master CI:* after every merge the same workflow runs everything again. Of the macOS jobs still
      waiting for a runner only the newest is kept, so an older run reads "cancelled", and a Mac-only
      failure may come from any merge since the last run that finished. Install a build only from a
      commit whose macOS tests passed on master. A failure reaches the desk through the existing automation. Run a long run locally only to reproduce
      a CI failure, with its seed (`PROPTEST_CASES` as in CI).

   `lifecycle`, `undo`, `settings_changes` and `machine` deny `clippy::wildcard_enum_match_arm`, so a `decide` stays one
   written decision per state and event. The Windows gaps CI finds are listed in
   [docs/platform-parity.md](platform-parity.md#windows-gaps).

   **Read failures from a log, don't rerun to see them.** Send a suite's output to a file in your
   scratchpad and read the failures there. A docs-only or test-only change reruns only what it
   touched. Before adding a test, look for one that already covers the behaviour and extend it.
   **How the tests run.** nextest runs every test binary from its own folder,
   `target/debug/run/<binary>/` (a hard link, relinked after each rebuild: `scripts/own-folder.sh`,
   set up as a nextest wrapper in `.config/nextest.toml`). A process reads the directory its
   executable sits in at start (CoreText in the GUI, Foundation in the service), and
   `target/debug/deps` holds tens of thousands of files: 0.3 s of CPU per GUI test process there,
   0.04 s from its own folder. Plain `cargo test` still works, from `deps`, without the speedup.
   Dependencies are built at `opt-level = 2` (`[profile.dev.package."*"]`; our crates stay at 0):
   about a quarter less CPU for the suite, and the same incremental rebuild time. The price is the
   first build after a lockfile change (or a clean one), which compiles every dependency optimized:
   about three times longer, 5 minutes on a loaded machine instead of 2.

   Run them in the foreground with a long timeout: a background job can't wake you, so a turn
   that ends while one runs leaves the work unfinished. Wrap long runs in
   `scripts/with-timeout.sh <seconds> <command>` (GNU `timeout` underneath): it kills the whole
   process group and leaves nothing behind. A home-made wrapper with a background `sleep` as its
   watchdog can orphan that sleep, which keeps a `| grep` hanging long after the tests finished.

   **Every cargo build and test goes through `scripts/heavy.sh <seconds> cargo …`** (`build`,
   `test`, `nextest`, `clippy`, `run`, `check`): `with-timeout.sh` refuses them otherwise. Anything
   Linux can run goes to the Linux laptop first, when it answers and has a free slot; macOS-only work (`appkit`, `open_events`, stills, `codesign`, `hdiutil`) goes to the Mac's two slots. They take any
   other run too, once it has waited `mac_overflow=` seconds for the laptop (`scripts/remote.local`; never if left out), but never a big one. The laptop runs the branch's pushed commit,
   or a throwaway snapshot of an uncommitted or unpushed tree (sent over ssh, never to origin). A worktree's copy of the script hands over to the main
   checkout's, so the routing is master's whatever your branch started from. `cargo fmt` and `cargo metadata` need
   neither, and through `heavy.sh` they run at once. **Command shape:** heavy.sh turns `-p X` on `build`, `check`, `clippy` and
   `nextest run` into `--workspace` (nextest keeps `-E 'package(X)'`), because cargo unifies a
   dependency's features over the packages a command selects: `-p gui`, `-p service` and
   `--workspace` in one target dir rebuilt tokio, objc2, windows and more each (120–374 s). Write
   `--workspace` yourself; `cargo test -p X` and commands with `--test`/`--bin`/`--features`/`-E` are
   left as written. **Turns:** landings first, then small runs before big ones, on the laptop. Big is a release or `perf`
   build, a render, a benchmark, the long profile or a set `PROPTEST_CASES`, the model, race and oracle tests, and a
   whole suite: no filter, or only the GUI's or the service's package. Once a big run has waited two hours, no later run but a landing passes it. **Slots, on the laptop and the Mac:** a run takes the free slot that last built its commit,
   else its branch, else the least recently used. Each slot
   has one worktree and one target dir for all branches, so a run on another branch is an incremental
   build of what differs (`scripts/remote.sh`'s header says why; `scripts/test-slot-tree.sh` checks
   it and the slot choice with a throwaway repo). `~/projects/phantom-ci/runs.log` on the laptop, and `~/Library/Caches/phantom-heavy.noindex/runs.log` on the Mac, have each run's times.
   **On the Mac** a `cargo` run builds your tree as it was when the run joined the queue (uncommitted changes
   included), and you get back what it leaves: the programs `cargo build` made in `target/debug/`, and changes to files
   git knows of (a blessed file, a proptest seed, `--fix`). Give `heavy.sh` the `cargo` command itself: inside a script or
   `bash -c`, as with `cargo run` and `--no-run`, it builds in your worktree's own `target/`, from nothing. To see the
   app, `cargo build` first and run `target/debug/phantom-gui`. Never build into a slot's folder by hand. A snapshot goes to the laptop over ssh, never to origin. `with-timeout.sh` needs GNU timeout:
   `brew install coreutils`. `PHANTOM_HEAVY_WHERE=mac|remote` forces a side. Setup and details: the header of
   `scripts/heavy.sh` and, if present, `coordination/machines.md`. A test failing only on Linux is
   a real bug unless it's a macOS assumption in the test (then gate the test to macOS).

   **Flake hunts** use heavy load on purpose (parallel runs plus CPU burners), but never while
   another agent has a check run going: that load makes its unrelated timing-sensitive tests
   fail falsely. Check `pgrep -fl 'cargo|nextest'` for other worktrees first.

   **Keep tests fast.** A test's budget is 20 s on an idle machine: nextest flags one past it SLOW,
   and `cargo nextest run --workspace --profile budget` fails it there unless that profile lists it,
   with why (`.config/nextest.toml`: today the oracle). CI never runs that profile, and its runs and
   agents' are loaded, so a SLOW line there is not a breach: measure on an idle machine before listing
   a test (the default profile kills a test only at 300 s). Most of a test's time is waiting:
   - Wait on what happens, with a timeout: a status (`until`, `wait_for`), a gate's `waiting()`,
     a command handled (`engine.sent(..)`, then `engine.inspect(|_| ())`). A `sleep` is only the
     poll interval inside such a wait; a fixed one "long enough for it to happen" is slower than
     needed on an idle machine and too short on a loaded one.
   - That something *doesn't* happen: wait for what proves its moment passed, then look. In the
     engine tests: `size_checks(engine, n)`, `polls(engine, n)`, both (`settled`), a file put back
     judged (`judged`), a probe reported (`probes`), the watcher live (`watching`), a stop begun
     (`stop_begun`), an answer still pending (`unanswered`). A test-only counter or flag on the
     actor for a new moment is fine: small, and `cfg(test)` or harmless.
   - A fixture that stands for something slow (a trash, a disk, a lock another process holds)
     holds at a gate the test opens (`trash::hold`, `files::Gate`, `lock_until`).
   - Timers that are tokio's alone, with no real I/O between them, run on paused time:
     `#[tokio::test(start_paused = true)]` (or `tokio::time::pause()`), whose clock moves only
     when every task waits, so a 2 s timeout takes none (`engine::bitv::tests`).
   - A test's independent cases, each with its own temp dir and engine, run side by side
     (`side_by_side(width, cases, run)` in the engine tests), not in a loop: an engine spends
     most of its time waiting.
   - A property test whose cases start an engine, and so mostly wait, uses `cases::proptest!` or
     `cases::prop_state_machine!` (same form as proptest's): its cases run on several runners. One
     whose cases compute (the GUI's, rendering) keeps proptest's own: nextest already runs as
     many tests as there are cores, and more runners only cost CPU (the GUI's took a third more).
   - A GUI test's time is mostly building and laying out its windows. A frame builds only what
     changed, while `settle_all` has the next frame do it all, so send what has to cross first with
     plain frames and land the springs once, at the end (`Desk::settle_after`).
   - Use the existing small fixtures (`complete_torrent`, `multi_file_torrent`, 16 KiB pieces)
     rather than new large files.

   **What to test:** what the app does, not what it doesn't. Don't add a test that a removed or
   never-built feature stays absent (such as "an error never opens the popover"): the model-based
   tests compare the whole state after every step, so an unwanted change already fails them. A
   removed feature leaves only its machine-table row, stating what happens now.

   **A new property is seen failing once.** Before the PR goes up, break the code it guards
   (flip a condition, drop a step) and watch the property fail, then undo the break. Also check
   that its cases reach every outcome it claims to cover: count them once with a temporary
   tally (`eprintln!` per outcome, then remove it), since a generator that never
   reaches a case passes forever. The PR names the break tried and the failure seen.

   **Proptest seeds:** a fix's shrunk case goes into a named test, and its seed line is deleted
   from `proptest-regressions/` in the same PR. Every property test in a source file replays every
   seed in that file's regressions file, on top of its cases, and a seed is an RNG seed: once the
   generator changes it draws another case, so it no longer pins the bug.
5. **Artifacts:** for every user-visible change, render the real app headlessly, from a debug build,
   never `--release` (`gui`'s feature `headless` is on by default):
   - stills: `target/debug/phantom-gui --snap out.png --scene <scene> --size 960x600 --scale 2`
     (both `--theme dark` and `light` when colors change), plus the 640x320 minimum size. Add
     `--at 0.5` when the scene shows anything the service sends later, such as a torrent's files:
     the first frame has none yet;
   - interactions: a `--script` run written to frames (`--out frames/`) with `--keys --pointer`,
     so the keys pressed and the cursor show, turned into a GIF with
     `ffmpeg -framerate 30 -i frames/frame_%04d.png -vf "scale=960:-1:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse" out.gif`.
     Of Settings (`--window settings`), name a `--scene`, which opens the window, or start the script with ⌘,
     (`{"t":0.1,"type":"key","name":",","cmd":true}`). Rune records it closed otherwise, and reads no `Live` value there:
     what follows one shows as if it had none, stands still, then jumps.

   **Check your own stills before anyone else sees them.** Look at every still and GIF frame you
   rendered for: text cut off or shortened, anything spilling out of its box, misalignment, both
   Tones, and 960x600, 640x600 and 640x320. Then have a second, cheap agent look only at the
   stills and list problems; fix what either of you finds before the PR goes up. Most of the
   user's UI notes so far were things the author's own stills already showed.

   **Stills before code only for a new screen** (or a new sheet, popover or window). A change to
   an existing screen is built directly and its stills go in the PR.

   Publish them with `scripts/pr-artifacts.sh <branch> <files>…`, which prints the Markdown.
6. **Pull request:** docs change in the same PR: a glossary for a new word, the domain's doc when
   a module's job changes, an ADR for a choice a later change might undo, `README.md` when the
   install or the CLI changes. Push the branch and open it as a draft (`gh pr create --draft`). The body
   shows rather than tells: short, visual, focused on interfaces and architecture. In order:
   1. *Open questions*: one line, "On the desk (N)", or "None"; the questions themselves live
      only on the desk.
   2. *Artifacts*: the stills and GIFs.
   3. *Decisions*: choices you made that the user may want to veto, one line each.
   4. *Shape*: what changed in the code's structure, as compact visuals (see *Show, don't
      tell* below) rather than prose.
   5. *Tests*: one line each for what's covered, plus pass counts.

   End with `Closes #<issue>`. Mark it ready (`gh pr ready`) only once it's complete. While
   addressing review feedback it goes back to draft (`gh pr ready --undo`) until the fixes are
   pushed. The coordinator reviews and merges. PRs wait for the user's approval, asked on the
   desk, when they change what the user sees or does (UI, UX, CLI output, behaviour) or are
   sensitive (a new dependency, data formats on disk, anything hard to undo); the rest merge
   once the coordinator's review passes.

   **Review depth follows risk.** Engine, gate and data-format PRs get an adversarial review (its passes, per area: [docs/review.md](review.md)). Every
   other PR gets one review, whose reviewer fixes small findings itself rather than reporting
   them back. A new mechanism (a new state, a new stored file, a new way the engine and the gate
   talk) gets a short design note on the desk before it's built, so a design the user would drop
   is dropped at the note.

   **A feature that keeps breeding bugs goes back to the user.** When fixes in one area keep
   turning up new edge cases (each fix reveals another ordering, another state, another
   special case), stop patching and put the feature itself on the desk: the cases seen so far,
   what they have in common, and options to simplify the feature or change the model under it.
   The user judges features by their UX and may well trade a nicety for a simpler, sturdier
   model, as with dropping the automatic recovery of files for "surprises stop, Check decides"
   (ADR 0014). The coordinator watches for this across issues, not only within one PR.

   **Show, don't tell** (PR *Shape* and desk questions alike; after humanlayer's `show-me`): pick
   the smallest view that makes the point, put it beside the one line it supports, and cut the
   preamble. Keep only the calls, types, files and states the reader needs to judge this change
   or choose between the options. Usually one or two views, never all of them.
   - logic: pseudocode; runtime flow: a call tree or stack (indented names, no prose);
   - types and protocol: the new or changed signatures and messages, as code;
   - interaction or state: Mermaid (`sequenceDiagram`, `stateDiagram-v2`), parsed before posting
     (`mermaid.parse` with bun). In sequence diagrams, `actor` is a keyword and `;` ends a
     message: alias participants (`participant S as Service`);
   - responsibilities: a shallow file tree, one `# comment` per entry;
   - a change to an existing shape: a `diff` of that shape (`+`/`-` on the tree, stack, pseudocode
     or signature), with unchanged context only where it shows order or ownership;
   - a mostly new shape, or a copyable target: the whole block, no diff;
   - a desk question with options: the same view per option (before/after, or A/B side by side)
     so the user compares shapes instead of reading descriptions.

7. **After merge:** GitHub deletes the branch; `scripts/prune-merged.sh` in the main checkout
   removes the local branch and its worktree, and any copies a killed Chrome left behind.
   Installing (`scripts/install-mac.sh`) restarts the user's Phantom, so only the coordinator
   installs, and only after the user says go on the desk.
   Headless Chrome (tests, artifacts) is always closed normally (`browser.close()`), never
   killed.
   A note in `coordination/` (git-ignored, the main checkout only) is temporary: once its
   findings are an issue, an ADR, a domain doc or `docs/research/`, it's deleted. Git doesn't
   keep it, so move what lasts first. `machines.md` stays.
