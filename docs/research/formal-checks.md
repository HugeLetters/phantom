# Formal checks: Stateright on the connection and the lifecycle, Verus on the gate

The pilot of [#617](https://github.com/HugeLetters/phantom/issues/617), as of 2026-12-06, and the
service's lifecycle after it ([#1307](https://github.com/HugeLetters/phantom/issues/1307),
2026-12-18). Checks over code that already runs, each audited by seeding bugs:

- **Stateright** explores the client's connection machine (`client/src/connection.rs`, the "link":
  replacing, telling to quit, starting, losing a service) in every small world.
- **Stateright** explores the service's lifecycle with its clients (`service/src/run/explore.rs`):
  two starts racing, an old service asked to make way, an update while an old app runs, a crash.
- **Verus** proves the gate's tables (`lifecycle/src/gate.rs`: `may`, `grant`, `judge`, `may_start`, `resumes`)
  for every input.

## How to run them

| Check | Command | Time | Where |
|---|---|---|---|
| Stateright | any run of `client`'s tests (it's `connection::explore`, a normal `#[test]`) | 0.2 s, 7,013 states | CI already runs it, like every other test |
| Stateright, lifecycle | any run of `service`'s tests (`run::explore`: three normal `#[test]`s, the two after #1308 with slow engine starts and the asked rule) | 0.3 s each, about 92,000 states | CI already runs it |
| Verus | `formal/gate/verify.sh` (--local in CI) | 2 s | CI's Linux tests job on every PR; the Linux worker over ssh by default |
| Mutation audit | `formal/mutate.py link` / `formal/mutate.py life` / `formal/mutate.py gate [NAME...]` | ~1 min a mutant on a loaded laptop | the Linux worker (`scripts/heavy.sh`, then ssh) |

On the laptop, Verus and its toolchain are: the release zip unpacked in `~/tools/verus`
(`0.2026.11.29.f823b28`, 141 MB), and the Rust toolchain it pins (`rustup install
1.100.0-x86_64-unknown-linux-gnu`, 600 MB). Nothing of Verus is in the workspace: `formal/` isn't a
crate, and `cargo nextest run --workspace` neither builds nor needs it. The project's own Rust is pinned to the same version in rust-toolchain.toml (1.100.0, with clippy and rustfmt), so the laptop and CI build with the Rust Verus uses; every CI job installs it from that file (.github/actions/rust-toolchain). The Mac has Homebrew's Rust (1.100.1), not rustup: cargo there ignores the file and follows Homebrew. A new Verus release pins a
new toolchain: download both again together, change rust-toolchain.toml, and change the version in the cache key and download step of .github/workflows/ci.yml (the Linux tests job) too.

CI runs formal/gate/verify.sh --local in the Linux tests job on every PR, after the tests. The release zip (38 MB) is cached with actions/cache, keyed on its version (the Rust is the project's, from rust-toolchain.toml), and a lemma that fails fails the job. It was shown failing on a seeded gate bug (PR #1210).

## Stateright: the connection

`client/src/connection/explore.rs` runs the real `decide` and `next` against a world that answers
each `Do` in every way it may:

- **The service on the socket.** Nothing, or one service: ours, the build installed since, or
  another. Asked to stop, it goes (saying how far its stop has got, or not), holds on, or never hears
  it (the #598 bug). Told to quit, it goes, doesn't, or can't be told.
- **Starting one.** A start fails, exits before it holds the data dir, or starts any build.
- **While connected.** The service crashes, goes, or starts stopping by itself, at once or after
  `STABLE_AFTER`.
- **A silent service** (#1915), there at first or falling silent as it starts: it stays so, answers, or goes.
- **The person.** Restart service, when stuck or silent. Ended by force, the service goes, or doesn't, or can't be
  ended, or answers just before.

Times are the machine's own (`TICK`, `REPLACE_WITHIN`...). Each state is shifted to a common "now",
which keeps the states finite.

**Proven for every state reached** (each a property in `explore.rs`):

- A service is asked to make way once at most: the #598 loop.
- Only a service asked to stop is ever told to quit. A Shutdown goes only to a service that said
  hello as another build.
- A service is started only when none holds the data dir, at most once on each way to settled,
  and `RETRY_AFTER` apart.
- Stuck is left only by Restart service, until ending the service has failed: then it goes on by itself, as Silent does.
  Restart service changes nothing anywhere but in those two.
- A service is ended by force only as the person presses Restart service, once for each press.
- Silent looks again by itself within `SILENT_LOOK`.
- Outdated comes only from the installed-since build's hello, and lasts for good.
- Connected only to our build. Stuck only once a service was asked, then told or found it can't be: a silent one is
  Silent, never Stuck, as nobody asked it to stop.
- A service asked to stop that won't go is never left to Lost.
- Lost tries again by itself within `RETRY_AFTER`.
- Requests are held on the way, run when connected, and refused otherwise.
- **Liveness, as a bound:** a connection on its way settles (connected, lost, stuck, silent or outdated)
  within `SETTLES_WITHIN` (≈ 81 s), and the clock moves within 8 steps, so no wait loops without time
  passing.
- **`sometimes`:** every outcome is reached at least once, so no property passes for want of a case:
  connected, the kinds of stuck and silent, outdated, terminating, a progress rise, and every kind of Lost.

**What it doesn't see:**
- *Quiet stretches are compressed.* A world that has nothing new to say at a look (still stopping,
  still starting) stays quiet until the last look before the deadline. Something new comes at a
  wait's first look or its last, never at one of the ~300 between. A bug that shows only mid-wait
  is missed.
- *No hello fails except a start's or a telling's.* A failed hello while replacing makes the
  connection Lost, and from there it may ask the same service again. The property tests'
  fake doesn't fail hellos either.
- *`Requests` and `turn` aren't in the model.* The property tests cover them.

## Stateright: the service's lifecycle

`service/src/run/explore.rs` puts the service processes of one data dir and two clients together.
Each client is the real `client::connection` machine, and each service's lifetime is the real
`lifetime` machine (`decide`, `next`, `admit`). What carries them out is written in the model after
the code that does it, and has to follow that code by hand:
- `serve_until_stopped`: the lock (tried for 5 s), then the socket (removed, bound), then `main`'s
  loop. The loop decides what comes in except while it stops the engine; while it starts or
  restarts it, it decides as things come (#1308). A stop is watched (`watch_stop`): from its start,
  or from a Shutdown during the engine's start or restart until the engine is back, whose end is
  progress. The socket goes when the loop ends, then what still runs has
  `RUNS_OUT_WITHIN`, and the lock goes with the process.
- `serve_requests`: a Shutdown's connection closes only once the service refuses.
- The client's `Socket`: a hello, else whether a live process holds the lock, and which build
  answered. Telling to quit (SIGTERM, read by the loop as a Shutdown) only after a hello. A start
  runs the build installed now.

**The worlds.**
- Two clients racing to start one.
- One client, with crashes and slow starts.
- An old service, idle or starting its engine, that the new app replaces.
- The old app on its own service, while Phantom is updated and the new app opened.
- The old app starting its service while Phantom is updated.

**Faults**, one at most a run: a process crashes, or its engine fails to start. Or a step is slow:
its start, its engine's stop (with one rise of progress), or what runs out at its end. Its engine's
start or restart may be slow in a run of its own.

**Time.** A step takes no time unless a fault makes it slow. The clock moves only when nothing is
left to do now, to the next deadline anyone has. A connection looks again only when it would see
something new, so the looks of a wait that see the same are skipped. A deadline that has passed is
heard before the next look, as the real `Wait` and `Tick` order it.

**Proven for every state reached**, each a written rule:

- One service per data dir: one process holds the lock, from taking it until it's gone, and only it
  is on the socket (#1116). No lock is held by a process that's gone.
- A service that took the lock gets on the socket, unless it crashes: nothing a dead one left (a
  stale socket) keeps it out.
- A client is connected only to the data dir's service, of its own build.
- A client starts a service only once it saw none holding the data dir (ADR 0001).
- A stopping service never answers a hello as itself. A client whose Shutdown was answered never
  meets that service answering again (`serve_requests`).
- A service asked to stop, or stopping, is gone within `STOP_WITHIN` of its last progress, and
  `RUNS_OUT_WITHIN` after.
- A service with a client connected never stops by itself (ADR 0001).
- **Liveness, as bounds**, when nothing but a crash went wrong:
  - A client that wants a service has one of its build, or is outdated, within 107 s, and is never
    stuck.
  - At rest, every client that wants a service is connected or outdated, and every service has a
    client.
  - The clock moves within 40 steps.
- **`sometimes`:** connected, outdated, an old service replaced, a start that lost the race,
  connected again after a crash, a stale socket, a slow stop, a stop's progress rising, an idle
  service stopping, a Shutdown during the engine's start or restart, stuck, and lost. In a run of its own,
  a service asked to stop never again answers a hello as itself, "asked" counting from the Shutdown's arrival.

**Found: [#1308](https://github.com/HugeLetters/phantom/issues/1308).** `main`'s loop awaits the
engine's start or restart outside its `select!`. A Shutdown or SIGTERM that comes meanwhile waits
unread, and hellos are answered as before. Nothing watches the wait. With a slow first engine
start, the old service is asked at 0 s, still there at 22 s (the stop rule broken), and the new app
is Stuck at 40 s. Fixed: the loop decides what comes in while the engine starts or restarts, and a
stop asked meanwhile is watched. Two checks, `#[ignore]`d until then, guard it:

| Check | What it adds | Failed on |
|---|---|---|
| `a_stop_asked_during_a_slow_engine_start_ends` | an engine's start or restart may be slow | a service asked to stop is gone within `STOP_WITHIN` |
| `a_service_asked_to_stop_never_answers_as_itself_again` | "asked" counts from the Shutdown's arrival, not its decision | the same, for a hello |

**Found on the way, not filed:** a client that told an old service to quit can end Stuck on a
service another client just started, if that one is slow to bind (`Terminating` reads the lock as
"still there"). It takes a slow start, a fault here, and the person's Restart service recovers.

**What it doesn't see:**
- *No service is silent there* (#1915), so nobody presses Restart service: only the connection's model has both.
- *It follows `run.rs` by hand.* A change to the order of the service's start, its loop or its end
  needs the same change in the model. Mutants seeded there (below) show the properties would catch
  the bug, not that `run.rs` is free of it.
- *Two copies of different builds open at once* (`dist/` and `/Applications`) aren't modelled.
  Each takes the other's service for another build. Nothing in the rules stops them from replacing
  each other for as long as both run.
- *A setting's restart* (`Command::Restart`) isn't driven; only the first engine's start is.
- *A hello's own connection* isn't counted by the service: it would only move the idle grace.
- *Events at the same instant* are taken processes first, then clients.
- *Bounds:* three services started a run, and four things queued for a busy loop.

## Verus: the gate

`formal/gate/extract.py` copies the gate's tables out of `gate.rs` and `disk.rs` as they are now,
as Verus `spec` functions, and appends the lemmas in `formal/gate/proofs.rs`. These are pure matches
over enums, booleans and `u64`s: no loop, no overflow, no panic. So the spec function means what the
Rust means, and the proofs are about the code that runs, not a copy kept by hand. `gate.rs` itself
is unchanged.

Two rewrites make the copy something Verus takes, both meaning-preserving:
- `pub fn` becomes `pub open spec fn`, and derives go.
- A match arm with an or-pattern and a guard (`A | B if g`) becomes one arm per alternative, in order.
  Verus has no such arm.

The extractor exits with an error when an item it copies is gone, appears twice, or has a pattern
it can't spell out, so the proofs can't go stale silently.

**Proven for every input** (27 lemmas, by rule of
[How Phantom treats your files](../how-phantom-treats-your-files.md)):

- **Rule 1, closed by default.**
  - Write, Carry, TrashOrRemove and Vouch are allowed only for the file the torrent's note names.
  - What's written is a plain file (no other name) of a size the torrent's can have.
  - Make happens only where nothing is and no note says a file was.
  - Whether the person asked matters only to PlaceOver.
- **The grant.**
  - It writes only a file made just now, one its note names, or an empty one.
  - It never writes one longer than the torrent's, a hard link, or any file while a noted file is
    gone.
  - Its Write and Adopt are exactly `may`'s rows.
  - A whole hard link is read only; an incomplete one is the person's.
- **Completeness.** The torrent's own file is written, carried, trashed and vouched for, and an
  empty unnoted one is adopted. Without these lemmas, a gate that allowed nothing would pass every
  other lemma.
- **Rule 2, the verdict.**
  - Other bytes are the person's.
  - A file is the torrent's only by a matching piece, by being empty, or by its own note.
  - Zeros with no note of the torrent's are the person's.
  - Another file's note counts as none, and a note only ever helps.
  - Other bytes outweigh a match.
- **`may` agrees with `judge`.** A file the check finds the person's, with no note of the torrent's,
  is never written, carried, trashed or vouched for. What the grant adopts, a check finds the
  torrent's.
- **Rules 3, 6, 10.**
  - Nothing is made, written or adopted while a noted file is gone.
  - A torrent starts only with its destination there, no let-go pending, nothing of a size it can't
    have, and its check noted.
  - A pending let-go comes first.
  - It resumes without a Check exactly when the saved pieces are at hand and every file is as kept.

**Found on the way:** `may` alone lets librqbit write into a file noted as the torrent's that a
check found holding other bytes (edited in place). What stops it is the torrent's phase (Files don't
match), outside the gate's tables. The agreement lemma holds only for files with no note of the
torrent's. This is by design, but the gate isn't closed by itself here. If the engine ever asks
`grant` for a torrent at Files don't match, nothing in the gate refuses.

**Not covered:**
- `judged`, `takes`, `over` and `mismatched` loop over `BTreeSet`s and `BTreeMap`s, which vstd has
  no specs for. Their per-file rule is `judge`, which is covered.
- `as_kept`, `wrote` and `Found::add` aren't covered either.

## The mutation audit

Each bug in `formal/mutants.py` is seeded into the code, the checks run, and the file goes back.
The existing tests ran beside each check for comparison.

**The connection: Stateright catches 13 of 14, the property tests 13 of 14.**

| # | Bug seeded | Stateright: the property that failed | Property tests that failed |
|---|---|---|---|
| 1 | #598 back: one asked that won't go is left to Lost | asked to make way once at most | 6 (one hangs) |
| 2 | one only seen stopping is told to quit | only one asked is told | 4 |
| 3 | #625's extension on any progress, risen or not | settles within `SETTLES_WITHIN` | 5 (one hangs) |
| 4 | asked again, it's taken for one only seen stopping | asked to make way once at most | 2 (one hangs) |
| 5 | stuck keeps looking at the service | the clock moves within 8 steps | 1 |
| 6 | a crash just after connecting restarts at once | started `RETRY_AFTER` apart | 1 |
| 7 | another build answering our start is replaced | started `RETRY_AFTER` apart | 5 |
| 8 | the installed-since build answering our start is replaced | Shutdown only after another build's hello | 9 |
| 9 | one that can't be told is Lost, not Stuck | asked to make way once at most | 2 (the table's) |
| 10 | one told that won't go is Lost, not Stuck | asked to make way once at most | 4 |
| 11 | ours, seen stopping while connected, is asked to stop | Shutdown only after another build's hello | 10 |
| 12 | lost looks again at once | the clock moves within 8 steps | 1 |
| 13 | a request runs while a service starts | requests held, run, refused | 3 |
| 14 | a crash exactly `STABLE_AFTER` after connecting counts as early | **survived** | **survived** |

**The lifecycle: Stateright catches 14 of 14.** Bugs 1 to 9 are seeded into the machines the model
runs. Bugs 10 to 14 are seeded into the model's copy of `run.rs` and have no other test. Four
properties were added after a first round, which they survived: 4, 7, 11 and 14 (what a stopping
service answers, starting only on none, a stale socket, a Shutdown's close).

| # | Bug seeded | Stateright: the property that failed | The machine's own tests that failed |
|---|---|---|---|
| 1 | an idle service doesn't count a connection that opens: it stops under its client | a service with a client never stops by itself | 2 |
| 2 | a Shutdown (or SIGTERM) to a running service is ignored | gone within `STOP_WITHIN` | 2 |
| 3 | its engine stopped, the service stays stopping | the clock moves within 40 steps | 1 |
| 4 | a stopping service answers hellos as itself | a stopping service never answers as itself | 1 |
| 5 | a client takes an old service, after an update, as its own | connected only to its own build | 3 |
| 6 | a client whose start was taken by another build connects to it | connected only to its own build | 1 |
| 7 | a client starts a service while one still holds the data dir | starts only on seeing none | 3 |
| 8 | the last client closing leaves the service serving none | at rest, every service has a client | 1 |
| 9 | a connection whose service went after a while is stuck, not started again | has one within 107 s | 2 |
| 10 | #1116 back: the lock let go when the loop ends, before what runs has run out | one service per data dir | n/a |
| 11 | a start doesn't remove a socket a crash left | a service that took the lock gets on the socket | n/a |
| 12 | a stop that sticks is never cut short (no watchdog) | gone within `STOP_WITHIN` | n/a |
| 13 | the lock is a file a crash leaves held | no lock held by a process that's gone | n/a |
| 14 | a Shutdown's connection closes at once, not once the service refuses | the asker never meets it answering again | n/a |

**The gate: Verus catches 17 of 17, the unit tables 15 of 17.**

| # | Bug seeded | Verus lemmas that failed | Unit tables |
|---|---|---|---|
| 1 | #903 back: a file longer than the torrent's is written | 5 | caught |
| 2 | an incomplete hard link is written | 4 | caught |
| 3 | #864 back: written while a noted file is gone | 5 | caught |
| 4 | any unnoted file is adopted, not only an empty one | 3 | caught |
| 5 | #757 back: a noted file gone is made anew | 2 | caught |
| 6 | a Move's copy goes over what's there, unasked | 1 | caught |
| 7 | a Delete trashes a file another note names | 2 | caught |
| 8 | zeros with no note are the torrent's (Z2, rejected) | 2 | caught |
| 9 | #858 back: a shared piece, no note, is the torrent's | 1 | caught |
| 10 | a matching piece outweighs other bytes | 1 | caught |
| 11 | a torrent starts before its check is noted | 1 | caught |
| 12 | a let-go waits behind Files don't match | 1 | caught |
| 13 | #859 back: a file not written since is vouched for | 1 | caught |
| 14 | the grant opens a whole hard link for writing | 3 | caught |
| 15 | off by one: a whole file counts as too long | 2 | caught |
| 16 | the whole-hard-link row reads only noted files: an empty unnoted hard link is adopted | 3 | **survived** |
| 17 | resumed without a Check from no pieces when the destination is away | 1 | **survived** |

Before the completeness lemmas, mutant 15 was caught by only one lemma, and only by accident.
That's the weakness #617 warned of: a spec that says only "never wrongly allowed" passes a gate
that allows nothing.

## cargo-mutants: the gate and the machines

Run 2026-12-18 on the Linux laptop, cargo-mutants 27.1.0, over master at `0a60653ac`. It mutates
each function and operator of a file in its own copy of the tree, then runs the tests.

**What ran.** The gate and what its tables read (`lifecycle/src/gate.rs`, `disk.rs`), the connection
(`client/src/connection.rs`), the rest of `lifecycle` (`lib.rs`, `moving.rs`, `moving/ladder.rs`,
`seeding.rs`, `counting.rs`, `streaming.rs`) and the engine's own machines
(`service/src/engine/machine/add.rs`, `librqbit.rs`). Each mutant ran first against its own crate's
tests (the engine's machines: their unit tests only). Each mutant missed in `lifecycle` then ran
against the lifecycle, service and undo tests.

| Files | Mutants | Caught | Unviable | Missed, own tests | Missed, whole suite |
|---|---|---|---|---|---|
| `gate.rs` | 69 | 62 | 7 | 0 | 0 |
| `disk.rs` | 72 | 62 | 2 | 8 | 0 |
| `connection.rs` | 62 | 30 + 4 hung | 25 | 3 | 3 |
| the rest of `lifecycle` | 183 | 113 | 38 | 32 | 14 |
| the engine's machines | 24 | 14 | 9 | 1 | 1 |
| **all** | **410** | **285** | **81** | **44** | **18** |

The whole-suite column is `lifecycle`'s misses run against the lifecycle, service and undo tests; the
other rows repeat their own-tests count. The GUI's tests were left out: four GUI builds at once ran
the laptop out of memory. They were run later, one build at a time (below).

**The 18, and what became of them:**
- **Killed by new tests (12):**
  - The connection: no test said when a lost connection tries again, nor that a service gone exactly
    `STABLE_AFTER` after connecting didn't crash (#14 of the audit above, again). Rows in
    `connection/tests.rs` now say both. A `Cant` shown as an error is worded as the window words it.
  - `Torrent`'s and `Add`'s `Machine::next` were never called: their tables called the free
    function. The tables now go through the trait.
  - Status: no test read a seeding limit off Done or Moving while whole, nor a Seeded torrent not
    whole as Paused. `a_status_says_whats_wanted_and_a_limit_while_its_whole` does.
  - A Move ending at Restoring from Error: no sample moved from Error. Now one does.
  - Seeding: the settings' limits converted to the meter's (`Limits::from`) were never compared, and
    a size-0 torrent reaching a ratio limit was a 1-in-2,000 draw.
- **Equivalent (2):**
  - `answer`'s `(FilesDontMatch, Resume) if !files.is_empty()` guard: with no files listed,
    `decide` gives Resume the same `Does`.
  - `decide`'s `known` at Destination unavailable (`!files.is_empty() && …` to `||`): `known` only
    picks `files` over the empty set, and with no files listed, they're the same.
- **Dead code (4):** `Phase::being_checked` has no caller, and `moving::Move`'s `Machine` impl
  has no user. They're left for the user: deleting them changes non-test code.

**Weak oracles found on the way.** Some mutants survived because the test's expectation called the
function the mutant broke: `Found::replaced` in `replaced_while_it_runs`, `Wants::runs`
in the librqbit table, `starts_round` in the round test, and `meter.round` in the seeding poll test.
The service tests caught some of these. `disk.rs`, `seeding.rs` and `counting.rs` now state those
expectations directly.

**After the fix:** the connection and `disk.rs` miss nothing against their own tests. `lifecycle`'s
own tests miss 15: the 6 above, and 9 only the service tests catch (`Phase::unchecked`,
`Wants::runs`, `State::halted`, and three `decide` guards).

**Against the GUI's tests** (a later pass, `-j 1`): the 15 ran against the GUI's tests alone. They catch 3:
`Phase::unchecked` to `true`, `State::halted` to `None`, and `State::status`'s
`!files.is_empty()` guard. They catch none of the 6, so the whole suite's survivors stay as above.

**Running it again.** About 20 min on the laptop for the own-crate runs; the whole-suite pass over
40 mutants took 42 min at `-j 2`. Three things the laptop needs:
- `TMPDIR` off `/tmp`: `/tmp` is a 7 GB tmpfs with a quota, and every worker copies the tree there.
- The tests' own temp dir on `/tmp`. On the home btrfs, compression changes what a file takes on
  disk, and the engine model tests' space needs fail there, unmutated.
- `--test-package` was ignored by 27.1.0. Use `--test-workspace=true -- -E '<filter>'` instead.

```sh
# Own tests: one file's crate.
cargo mutants --test-tool nextest -j 4 --timeout 60 -f lifecycle/src/gate.rs -f lifecycle/src/disk.rs
# A crate's misses against the suites that use it: --iterate retests only what the last run in -o missed.
cargo mutants --test-tool nextest -j 2 --iterate -o <last run> --test-workspace=true -f lifecycle/src/lib.rs \
  -- -E 'package(lifecycle) | package(service) | package(undo)'
```

### `undo` and `settings_changes`

Run 2026-12-18 on the laptop, cargo-mutants 27.1.0, over master at `fcf03746b`: `undo/src/lib.rs`,
`view.rs`, `settings_changes/src/lib.rs` and `port.rs`. Each mutant ran against its own crate's tests,
and each one missed then ran against the whole workspace, the GUI's tests included (`-j 2`).

| Files | Mutants | Caught | Unviable | Missed, own tests | Missed, whole suite |
|---|---|---|---|---|---|
| `undo` | 155 | 83 + 4 hung | 31 | 37 | 9 |
| `settings_changes` | 41 | 23 | 11 | 7 | 1 |
| **all** | **196** | **106 + 4 hung** | **42** | **44** | **10** |

Most own-test misses are accessors and `view`, which only the engine and the GUI's fake call; their
tests catch them.

**The 10:**
- **Killed by new tests (9),** all in `undo/src/tests.rs`:
  - `State::restored` trims the record of why entries left to `Left::KEPT`, but no test restored
    a record that long. `a_restored_record_of_why_entries_left_is_bounded_to_the_newest` does.
  - `removed_behind` was never called on its own: one test now finds an action that removes
    the torrent behind a step on its lane, one that doesn't, and nothing behind.
  - `World::follow` keeping an aborting action's stop: no test had news of an aborting action's
    part arrive after the stop was sent. `an_aborting_action_is_told_to_stop_once` does.
  - `rename_undo_refused`: no row for a `Clash` that names no file.
  - `view`: `put_back_why` behind a command that doesn't run alone, `put_back` keeping Cancel move
    behind a Move, and `shown` not counting a Move queued on its lane as done: a check due stays
    due behind it.
- **Equivalent (1):** `carried_out`'s Restart keeping the world's `keep_awake`: `next` keeps the
  computer awake before it restarts, so at a Restart the two are equal.

**Running it again.** The own-tests run takes 5 min; the whole-workspace pass takes 2 h for 48 mutants at
`-j 2`, most of it the GUI's build. Three more things the laptop needs:
- **The tests' temp dir.** A `[env]` entry in the copy's `.cargo/config.toml` doesn't override the
  `TMPDIR` cargo-mutants runs under unless it's forced: `TMPDIR = { value = "/tmp", force = true }`.
  Without that, the engine model tests fail on btrfs, and their failures pass for catches. The
  first pass here counted 24 that way; rerun, 10 of them were misses.
- **The wrapper's exec bit.** In cargo-mutants' copy of the tree, `scripts/own-folder.sh` can't be run
  (exit 126), so every test fails in the baseline. The copy's `.config/nextest.toml` runs it with
  `/bin/bash`.
- **Orphaned services.** A mutant that hangs leaves the `phantom-service` processes its tests
  started running, at about 70% of a core each. Kill them between runs: they slowed this run's
  second half, and timing tests fail under that load.

`--test-workspace=true` runs the baseline with `--package` but each mutant with `--workspace`, so
`--cargo-test-arg=--exclude` breaks the baseline. Skip it with `--baseline=skip` once the tree is green.

## What it costs to keep

- **Stateright.** A dev-dependency of `client` and `service`, and nothing outside their tests. Seven crates are new
  to the lockfile, all dev-only: `stateright`, `choice`, `id-set`, `nohash-hasher`, and `tiny_http`
  (its web explorer, unused here) with `ascii` and `chunked_transfer`. The rest it needs were
  already there.
  - `State`, `Step`, `Lost`, `Cant`, `OsError`, `TellRefusal`, `Build` and `Observed` derive `Hash`.
  - A new state or `Do` fails to compile in the model until it's handled. A new observation compiles
    but goes unexplored until the world says when it happens.
  - A new property is a line, and a timing constant change needs nothing.
  - The lifecycle's model reads the machines' times from the machines themselves. `acquire_lock`'s
    5 s is a literal in `run.rs`, copied. `lifetime::State` doesn't derive `Hash`, so the model wraps it.
  - The lifecycle's model follows `run.rs` by hand: a change to the service's start, loop or end
    changes the model too.
- **Verus.**
  - **A table change.** It's picked up at the next run. A new item the lemmas need is one line in
    `extract.py`'s list.
  - **Syntax Verus lacks.** A new construct may need a rewrite in the extractor, like the
    or-pattern one. It fails loudly when that happens.
  - **The toolchain.** It needs ~750 MB on the machine that runs it, and its own pinned Rust,
    updated by hand.
  - **The lemmas.** A rule that changes changes its lemma, by someone who reads Verus.
- **Agent time.** About a day for this pilot, the audit included.

## Recommendation

- **Keep Stateright, in CI as it is.** It's a 0.2 s unit test. It caught everything the property
  tests caught, and it states each guarantee by name with the shortest path to a failure. It already
  runs everywhere the tests do. The service's lifecycle, the next candidate #617 planned, is
  explored now too: 0.3 s in CI, and it found #1308 (fixed).
- **Keep Verus, in CI on every PR.** The user's choice. It's the only check here that found bugs
  the existing tests miss: mutants 16 and 17, inputs between the tables' sample rows. The Linux
  tests job runs it (verify.sh --local) with Verus and its Rust cached on their versions; the
  proofs take 2 s. The gate's adversarial review ([docs/review.md](../review.md)) still reads the lemmas when a rule changes.
- **cargo-mutants: dropped, the user's choice.** It ran once over the gate, the machines, `undo`
  and `settings_changes` (above), and the tests it showed missing were added. A run takes hours, too
  long for CI, and isn't worth running by hand. The GUI's machines were never run. The commands
  above stay as a record, not as a step to repeat.
