# What an adversarial review checks

Engine, gate and data-format PRs get one ([agent-workflow.md](agent-workflow.md), step 6). The
brief for a reviewer names the PR number and the areas it touches; everything else is here.

## How a review works

1. Read the PR and the issue it closes. Run the passes below for each area touched.
2. Report each finding as `file:line`, a severity and what breaks: **blocks merge**, **should fix**
   or **nit**.
3. The author fixes them. The re-check looks only at the fixes, and at what each fix touched.

Three rules hold for every pass:

- **Continuing a review:** first check the earlier findings against the current code and the
  user's later decisions. What the user settled isn't open again.
- **A hole is a hole once it can happen.** Before reporting one, show in the code (the caller, the
  state, the ordering) that it is reachable.
- **Reach a state the way the app does:** a click, a command, a script (`--script`), a client
  request. Writing into the state by hand proves a state the app may never produce.

## Passes per area

Each pass is a question; the pointer says where to look.

### Engine and file safety

- **Crash points.** Where can the service die in this change, and what does each point leave on
  disk, in the record and in `undo.json`? Tests kill with `Engine::kill`
  (`service/src/engine/mod.rs`); see `engine/tests/crashed.rs`. After a crash only what rule 10 names is
  finished ([ADR 0014](adr/0014-surprises-stop-check-decides.md), amended by ADR 0015): a Delete cut
  short, and a Move once every file is in place. Everything else is left as it is and shows as
  Missing files or Error.
- **Model and oracle.** Does `engine/model_tests.rs` have a step for the new behavior, and does
  the model say what the engine does after it? Does `engine/tests/oracle.rs` reach every route
  that writes to a torrent's files: *Safe* (a person's bytes never change unless allowed) and
  *Alive* (its own files keep working)? A route the oracle can't reach is a finding.
- **Races.** Which tasks does the change put beside the actor: add tasks, a lane per torrent, the
  watcher, a blocking task for a Delete or undo? What ordering does each pair allow?
  `engine/race_tests.rs` holds the adds at gates and runs generated commands and restarts against
  them. Check the places a Move or an undo claims (`engine/places.rs`) against a first add.
- **Gate proofs.** CI runs the Verus proofs of lifecycle/src/gate.rs on every PR
  (formal/gate/verify.sh --local, [formal-checks.md](research/formal-checks.md)). A change to a
  rule changes its lemma in formal/gate/proofs.rs: read that diff, not only that the job is green.
- **Default deny.** Phantom writes into no file it hasn't verified, erases nothing (it moves to
  the Trash), and the gate denies by default (ADR 0014). Is every new write one of the allowed
  cases, each decided where `Allow` in the oracle says? Is anything allowed because nothing
  forbids it?
- **Undo ends in a Check.** Does every undo that puts files back (a Delete's or Move to Trash's)
  run a Check of the whole torrent before it seeds? A Remove's doesn't, by choice: it puts nothing
  back (`actor/undoing.rs`, `put_back_ended`). A refusal before anything moves changes nothing; a failure
  after it began leaves what came back. See `engine/undo.rs`, `undo/src/lib.rs`.
- **Surprises stop.** Does a surprise stop the torrent in one of the named states (Missing
  files, Files don't match, Destination unavailable, Error) instead of a new recovery path? A
  fix that adds a path beside Check is the pattern ADR 0014 removed; if fixes in one area keep
  breeding cases, say so: the feature goes to the user ([agent-workflow.md](agent-workflow.md),
  step 6).

### Stored data

The record (`service/src/engine/store.rs`, [ADR 0012](adr/0012-the-record-in-a-database.md)), `undo.json`, `gui.json` (`gui/src/settings.rs`,
`settings/file.rs`), `settings.json`.

- **No migration.** Is there code reading an old format or taking an old file over? That is a
  finding, whatever it saves.
- **Repair resets, with a notice.** Does a damaged or invalid file reset what's invalid, and
  say so (`proto/src/tolerant.rs` for the settings files; a Saved Look Preset is repaired and
  named in the notice)? Does a change to one field leave the others as they were? (The user's
  exception: an unreadable `undo.json` is reset with no notice, log only.)

### Protocol

- **Both ends.** A new or changed message in `proto`: does the service send it, and does
  `client` handle it, with a test through `client` (ARCHITECTURE.md, *Rules*)? A message one
  side ignores is a finding.
- **Typed reasons, wording in `client`.** The service sends a reason as data; the sentence is in
  `client/src/display/`, shared by the CLI and the GUI. A sentence in the service, or in only
  one client, is a finding.
- **The fake follows shared code.** `gui/src/service/memory.rs` fakes only mechanics (where data
  lives, IO, time). A decision it makes itself (what an action does now, what's refused, what
  clients see) must come from `lifecycle`; a rule the fake needs and can't reach moves into shared
  code first.

### GUI

Render with the steps in [agent-workflow.md](agent-workflow.md) (step 5), reaching the state by a
`--script`, then look at every still.

- **Stills.** Both Tones, 960x600, 640x600 and the 640x320 minimum. Is any text cut off or
  shortened, anything out of its box, anything misaligned? Is a long path or name on one line, cut
  in the middle (a path keeps its file name and parent folder), with the whole text on hover, rather than
  wrapped or cut at its end ([gui/GUIDELINES.md](../gui/GUIDELINES.md), *a dynamic value*)? A new one is built with `ui.dialog_value`.
- **Dialog buttons.** Placed by role through `DialogButtons`, none by hand: together at the right,
  the dialog's own action (its verb) rightmost, where the eye ends, Cancel just left of it; the default
  (focus, bright, Return) is the safe choice, Cancel when the verb trashes. Is a two-button dialog split
  into a left and a right? Is a lone button off at the left? Only several extra actions (a clash's
  Replace, Use existing) group at the far left, and none of them is the default. Is a clash dialog's
  default anything but Rename…?
- **Keyboard.** Can every new action be reached and done with keys alone, in the main window, in
  Settings and in each sheet? Does Esc, Tab and ⌘W do what [gui/GUIDELINES.md](../gui/GUIDELINES.md)
  says for it?
- **Commands declared once.** A new command is one `Decl` in `gui/src/commands.rs`; the menu bar,
  menus, palette, tooltips and keys read it. A second list of commands, or a key bound
  elsewhere, is a finding. `gui/src/tests/surfaces.rs` compares every surface with
  `surfaces.txt`: a change there must be one the PR means.
- **Blocks only.** Screens draw only with `gui/src/ui` blocks; a new look or size is a change to the kit, not to one screen.
- **Guidelines.** Each rule in [gui/GUIDELINES.md](../gui/GUIDELINES.md) the change touches
  (wording, "…", layout, platforms, sheets, palette); a user correction the PR applies is added
  there. New words are in the glossary of `gui/` or the root.

### Tests

- **A new property is seen failing once** and reaches the outcomes it claims
  ([agent-workflow.md](agent-workflow.md), step 4, #569). Does the PR name the break it tried and
  the failure seen? Does it say how many cases reached each outcome?
- **Waits on events.** A fixed `sleep` "long enough" is a finding. A wait is a status, a gate or
  a counter (`size_checks`, `polls`, `settled`, `judged`, `probes` in the engine tests); that
  something *doesn't* happen waits for what proves its moment passed, then looks.
- **The 20 s budget.** Is any new test near it? `cargo nextest run --workspace --profile budget`
  fails one past it. Independent cases run `side_by_side`; engine properties use
  `cases::proptest!` or `cases::prop_state_machine!`.
- **Seeds become named tests.** A fix's shrunk case is a named test, and its seed line is gone
  from `proptest-regressions/` (`lifecycle/`, `undo/`, `settings_changes/`, `service/`, `gui/`) in the same PR.
- **Property first.** Is a new behavior a property or a step of the generated sequences, with an
  example test only for what can't be generated, and the PR saying why?
- **Isolation.** Does anything that starts a real service set `PHANTOM_DATA_DIR` and
  `PHANTOM_DOWNLOAD_DIR` to a temp dir?

### Platform

- **Linux and Mac both.** The workspace builds and its tests run on Linux (`service/src/platform/`
  has both sides). A test that fails only on Linux is a bug unless it assumes macOS; then it is
  gated with `#[cfg(target_os = "macos")]`.
- **Mac-only runs stay on the Mac:** `appkit`, `open_events`, stills, `codesign`, `hdiutil`
  (`scripts/heavy.sh`, `PHANTOM_HEAVY_WHERE`). A run of anything else on the Mac is a waste, not
  a finding.
- **Off macOS the app says what that platform says** (`gui/GUIDELINES.md`, *Platforms*).
