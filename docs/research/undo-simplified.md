# Undo, simplified: for the "oops" moments

A proposal, as of 2026-12-09 (master `07ac91d0`). Nothing changes yet. It answers the user's new
principle for undo:

> undo is an easy way to revert accidental changes: you deleted a file and then "oh shit, wrong
> file"; you edited your theme, saved, looked around, realised it sucks; you clicked something and
> didn't realise what changed (maybe you wiped an input and don't recall what it was). We shouldn't
> try as hard to preserve every undo state. Focus on the "oh shit, that's wrong" moments, and
> reduce complexity by being more lax about when undo entries are dropped and when they're
> offered. The undo stack itself still makes sense: a person may want to undo several changes.

Today's rules: [ADR 0008](../adr/0008-undo-is-inverse-commands-in-the-service.md), amended by
[ADR 0014](../adr/0014-surprises-stop-check-decides.md) and [ADR 0015](../adr/0015-one-model-for-files.md),
and rule 9 of [How Phantom treats your files](../how-phantom-treats-your-files.md). Two safety rules
stay whatever is chosen here:

- **Never overwrite, trash or erase a person's file** (rules 1 and 8). An undo moves an item back
  only with an exclusive rename (`trash::rename_free`), never over anything at its path, never
  through a symbolic link, only inside the destination. Nothing an undo put back goes to the Trash
  again.
- **An undo that runs is safe to run again.** Each item is judged as it is now
  (`::undo::item`), so a second run, or a person's Put Back in Finder, leaves what's back alone.

## In short

Three changes carry most of the gain:

1. **The stack lives only as long as the service process.** A crash, a reboot or an update empties
   it; quitting the app or changing the port doesn't. This removes every rule about an undo or an action cut short by a
   crash (`restack_undos`, `Observed::Rewritten`, `Observed::Unremoved`, the crash refusals) and
   the format worries of `undo.json`.
2. **An entry is dropped when its torrent changes under it**, instead of each case being judged
   at ⌘Z time. A newer undoable action on the same torrent stacks (newest first keeps the paths
   right); anything else that changes the torrent's files, priorities or place drops its older
   entries. This replaces `Observed::Moving`, `Undoes::files`, `Leave::Moved`, the Rename's
   "renamed since" check, `CantUndo::Moved`, `rename_would_wait` and `CantUndo::Busy`, the priority
   rules for single files moved to the Trash, and #358's planned "drop all of the torrent's Move to
   Trash entries".
3. **An undo either does all of it or nothing**, checked before anything moves ("Can't undo:
   something changed since"), and ⌘Z on a running action waits for it to end. This removes the
   partial results (`stayed`, `refused` per torrent, `Item::Merge`), the abort and rollback of a
   running Delete (`StepPhase::Aborting`, `Runs`, `Do::Abort`), and the partial Delete's own undo
   (`Back::InList`, absorbing, `Leave::Absorbed`).

Recommendation: option B below, landed in five PRs, each removing code. Settings and theme undo
already work this way and stay as they are.

## 1. Inventory

Lines are rough (counted from the files named, ±50 %), tests are those whose subject is the rule.
"Both shells" means the engine and the GUI's fake each carry it.

### 1.1 The stack of 20, kept across restarts

| | |
|---|---|
| Handles | ⌘Z after a quit, crash, reboot or update; `phantom undo` from another client; the stack outliving the app. |
| Code | `service/src/engine/undo.rs`: `load`, `decode`, `save`, `undo.invalid.json`, `ids` (an entry's ids are never given to a new torrent), `tidy` of `undo/` stashes (~150). `undo/src/lib.rs`: `State::restored`, `last` kept across starts, `left` (the last 64 reasons) kept across starts (~40). `Stash` (hard-linked `.bitv` and `.torrent`, `same_files`, `restore_pieces`, ~80). |
| Tests | `the_stack_loads_back_as_saved`, `a_bad_stack_loads_as_what_can_be_read`, `the_engine_starts_whatever_undo_json_holds`, `undo_works_across_a_restart`, `an_undo_that_finished_is_undone_in_the_snapshot_and_after_a_restart`, `a_refused_undo_says_why_to_every_client_and_after_a_restart`, `twenty_one_removes_leave_twenty_undos`, `an_entry_pushed_past_twenty_is_aged_even_when_an_undo_follows_at_once`. |
| Why | #150 (ADR 0008: "it outlasts the app and the service restarting"), #255 (one order across clients). |
| Note | An engine restart for new settings (port, UPnP) starts a new engine, which reads `undo.json` again (`engine/mod.rs: start_with`). So the file is also how the stack survives a port change. |

### 1.2 Put-back file by file, "recognised as the torrent's own"

| | |
|---|---|
| Handles | Each item judged on its own: in the Trash as it went → put back; already at its path (put back by Finder, or by a run a crash cut short) → left alone; something else there → stays in the Trash and the undo says so; emptied → stays gone; a folder at a folder item's path → merged into it file by file. After a Move to Trash's undo, each file back as the same file gets its note again (`noted_again`, #374), so the Check takes it as the torrent's. |
| Code | `undo/src/lib.rs`: `InTrash`, `AtPath`, `Item`, `item` (~60, both shells). `engine/trash.rs`: `judge`, `at_path`, `on_the_way`, `put_back`, `put_back_one`, `make_way` (~100). `actor/undoing.rs`: `put_back_ended`'s `stayed`, `noted_again` (~50). `proto`: `Stayed`, `InTrash`; `Undid::Back { stayed }`, `Observed::Back`, `Leave::Undone { stayed }`. `client/src/display/undo.rs` words each `Stayed` (~40). |
| Tests | `trash.rs` put-back tests (~9), `undo_merges_a_folder_into_one_at_its_path_and_never_puts_a_file_back_over_one_there`, `undo_never_puts_files_back_through_a_link`, `undo_after_some_files_left_the_trash_goes_ahead_with_the_folder_that_is_there`, `the_undo_of_a_move_to_trash_leaves_a_persons_file_at_its_path`, `…_after_a_restart`, `a_file_put_back_that_is_not_the_one_that_went_doesnt_match`, `a_persons_own_file_put_back_is_the_torrents_again_whatever_a_crash_cut_short`, GUI `undone-taken` scene. |
| Why | ADR 0015 step 4a (PR #853): rule 9's "safe to repeat" once nothing resumes after a crash; ADR 0015 Q1 (an emptied item stays gone, the rest comes back); #162, #400. |

### 1.3 "Something else at its path stays in the Trash"

The safety half of 1.2: `AtPath::Other` and `AtPath::NotAFolder` → `Item::Stays`. One line of the
`item` table each, and `rename_free` underneath. **Stays in every option.** What can go is the
partial *result*: the undo finishing with some items back and others listed as stayed.

### 1.4 An undo cut short by a crash stays on the stack

| | |
|---|---|
| Handles | A crash mid-undo: at the next start the undo's action is back on the stack with its unfinished parts, and ⌘Z runs it again; a partial Delete's undo that took its torrent out of the list is already rewritten as "a torrent that left" (`Observed::Rewritten`, 1.9); a Remove cut short before its torrent left is dropped (`Observed::Unremoved`, #876); a Rename cut short is committed or not from its record (`end_cut_short`); a Move to Trash cut short is dropped, its files in the Trash and Off. |
| Code | `undo/src/lib.rs`: `restack_undos`, the `Restarted` row, `Unremoved` (~70). `actor/undoing.rs`: `end_cut_short`, `undoing_actions`, `drop_removes_cut_short`, `back_already`, test hooks `save_undoing_unchecked`, `save_undoing_taking_out` (~120). The crash refusals in `can_undo` (a drive away, the torrent added again). Both shells. |
| Tests | `undo_place.rs`: six `an_undo_a_crash_cut_short_*` / `of_two_undos_into_one_place_a_crash_cut_short_*` / `a_partial_deletes_undo_a_crash_cut_short_*` tests (~250 lines); `a_move_to_trash_undo_cut_short_by_a_crash_is_on_the_stack_and_runs_again`; `a_crash_while_a_move_to_trash_runs_drops_its_undo_its_files_in_the_trash_and_off`; `a_delete_cut_short_at_each_point_is_finished_at_start_and_one_undo_brings_everything_back`; race tests' `KillMidUndo`; the engine model's Kill + Undo sequences. |
| Why | #162, #400, #682, #722, #739 (crash refusals, removed by ADR 0015), #806, #876, #951; flakes #513, #542, #594. |

### 1.5 ⌘Z for single files moved to the Trash

Rule 9's list, one row each:

| Rule | Code | Why |
|---|---|---|
| **Set Normal again:** the new download at its path is "something else", the old copy stays in the Trash | falls out of 1.2 (`AtPath::Other`), but the stub is dropped by the undo; `the_undo_of_a_move_to_trash_leaves_a_new_download_and_the_old_copy_in_the_trash`, `a_file_set_off_and_moved_to_the_trash_shows_none_and_its_undo_leaves_the_new_download`, `an_off_file_in_the_trash_gets_a_stub_and_its_undo_drops_it` | #276, ADR 0015 (it replaced "the new copy goes to the Trash", #436) |
| **Moved or renamed:** dropped | `Observed::Moving(t)`, `Undoes::files`, `Leave::Moved`, "Moved to another folder since"; `can_undo`'s `CantUndo::Moved` path check for an undo pressed while a Move waited; ~60 lines, both shells; `a_move_drops_the_undo_of_a_move_to_trash_of_its_torrent_*` (2), `a_rename_drops_the_undo_of_a_move_to_trash_before_it`, `an_undo_behind_a_move_of_its_torrent_refuses_as_the_move` | #24, #331, ADR 0015 step 4b |
| **Priorities changed:** restore the remembered ones, also for a file never moved; one that stays in the Trash keeps the priority it has | `restore_priorities`, `restore_order`, `at_its_path` (~60) and its proptest; `undoing_a_move_to_trash_with_one_file_emptied_from_the_trash_keeps_that_file_off` | #151, #369, #622, #755 |
| **More files trashed, or the torrent deleted:** newest first | nothing of its own: lanes and the stack's order; `trash_two_files_then_delete_then_three_undos_bring_back_a_then_file_2_then_file_1`, `two_moves_*_then_as_many_undos_restore_the_start` | #190 |
| **Still running:** ⌘Z waits | `Runs::waited_for` (the one action that isn't aborted), `undo_of_a_running_move_to_trash_waits_for_it_then_puts_back_all_it_moved` | ADR 0015 |
| **Crash while it ran:** dropped | `end_cut_short`'s `TrashFiles` arm | ADR 0015 |
| **The folder stays** | nothing in undo | #993 |

### 1.6 The Cancel-move ladder and a Rename's wait

| | |
|---|---|
| Handles | `view::cancel_move_refusal`: Cancel move is refused for a torrent not listed or being put back, dequeues a Move waiting its turn, else "not waiting to move". `rename_would_wait`: ⌘Z on a Rename whose torrent is moving, or has a Move queued on its lane, is refused at once (`CantUndo::Busy`) rather than wait minutes behind the Move. |
| Code | `undo/src/view.rs` (~15), `undo/src/lib.rs` (~12), the call in each shell, `CantUndo::Busy` and its words. |
| Tests | `a_rename_would_wait_when_its_undo_would_queue_behind_a_move`, the ladder's table test, `undo_of_a_rename_whose_torrent_is_moving_is_refused_rather_than_wait`. |
| Why | #331, #270; moved into the undo crate by #981 (#524). |

### 1.7 `removed_behind`

A Move or a Rename at its turn with a Remove or a Delete of its torrent queued behind it is
cancelled rather than run (`State::removed_behind`, ~10 lines, both shells call it). This is #24's
"a Remove or a Delete cancels a move", a rule of Move and the lanes, not of undo. **Out of scope**:
nothing here changes it.

### 1.8 Kept-aside parts kept while an undo could need them

| | |
|---|---|
| Handles | `parts/<info hash>/` (what librqbit wrote for an Off or not-yet-granted file) is kept for a torrent off the list while the stack names it, so an undone Remove comes back with those bytes and no check. |
| Code | `Storage::keep_parts_of` (~20), `undo::machine::info_hashes` (~20), called at every `save_undo` and at start. |
| Tests | `a_torrent_removed_while_away_leaves_no_pieces_kept_aside`, `a_start_clears_the_pieces_kept_aside`. |
| Why | #374, #304. |

### 1.9 `Observed::Rewritten`

A partial Delete's undo takes its torrent out of the list first, then puts back and adds it again
from the stash. Before taking it out it rewrites its part from `Back::InList` to `Back::Gone`,
written ahead (`save_taking_out`), so ⌘Z after a crash finds a torrent that left rather than one
refused as not in the list. One event, one row (~20 lines in `undo`, ~25 in the actor, both
shells), and the tests `a_partial_deletes_undo_*`. It exists only for 1.4 and 1.10.

### 1.10 A partial Delete and absorbing

| | |
|---|---|
| Handles | A Delete that moved some files and failed on others leaves its torrent listed, partly deleted; its undo (`Back::InList`) takes the torrent out, puts back what went and adds it again whole. A Delete again of it absorbs the older entry (`Undoes::absorbs`, `Leave::Absorbed`), so one ⌘Z puts back what both moved; the notice of the older follows the newer. |
| Code | `Back::InList`, `take_out_for_undo`, `save_taking_out`, `whole`, the "listed as before its first Delete" lookup in `delete_ended`, `State::absorb` and its calls, `Leave::Absorbed` and the GUI's handling of it (~250). |
| Tests | `a_partial_delete_undoes_what_it_moved`, `a_partly_failed_delete_deleted_again_is_absorbed_not_undone`, `a_partly_failed_deletes_error_leaves_when_it_is_undone`, `a_failure_notice_of_two_partial_deletes_goes_with_their_one_undo`, `undoing_one_torrents_partial_delete_leaves_the_others_failure_notice_alone`, `undo_of_a_running_delete_takes_back_its_torrents_partial_delete_with_it`. |
| Why | #150, #178, #190, #677, #691. |

### 1.11 #358's "drop all of the torrent's Move to Trash entries"

The design note on #358 (Move to Folder… and Rename… of files) has `PlaceFiles` drop every Move to
Trash entry of its torrent, as `Moved`, because their `previous` paths are absolute. Not built.

### 1.12 The rest of the machine

Not listed in the task, but what a ⌘Z costs today besides the above:

- **⌘Z on a running action** stops a Delete or a Remove after the item in flight and rolls back
  what it moved in its place on its lanes (`StepPhase::Aborting`, `Runs`, `Do::Abort`,
  `World::aborted`, `carry_out_until`'s stop flag, `conclude_action`'s two aborting rows; ~120
  lines, both shells). Tests: `delete_a_delete_b_undo_undo_aborts_b_then_a_and_both_roll_back_at_once`,
  `undo_of_a_running_delete_takes_back_its_torrents_partial_delete_with_it`,
  `an_exit_in_the_middle_of_a_stops_trashing_keeps_every_item_it_moved_undoable`. Why: #190, #314,
  #560. Rule 10's "What stays" lists "a held Delete stopping after the file in flight when ⌘Z
  comes" (decided 2026-12-03).
- **A selection's undo reports per torrent** (#235): `Undid::Refused`, `NotBack`,
  `Leave::Undone { refused }`, `::undo::undone`, the notices that say which torrent didn't come back
  (~100, plus `client` words). Tests: `a_partial_undo_of_a_selection_says_which_torrent_didnt_come_back_to_every_client`,
  `another_clients_partial_undo_*`, `an_undo_of_a_selection_refused_in_part_*`.
- **Another torrent has the files** (#371): an undo of a Remove or a Delete is refused while another
  listed torrent has its paths, and keeps its place while it runs, so an add or a Move there waits
  or is refused (`engine/places.rs`, 146 lines; `another_has`, `reserve`; `undo_place.rs`, ~12
  tests). This guards two torrents writing the same file: **it stays**.
- **Nothing waits behind a put-back** (#468): `BeingPutBack`, "Restoring" after half a second.
  Decided by the user; stays.
- **Why an entry left** (#200): six `Leave` reasons, each with its own words for a disabled Undo.

### 1.13 Settings and themes

Already lax: the app keeps its last 20 settings changes in memory and forgets them when it quits;
the service keeps its own settings changes in memory (`settings_changes`, `SettingChange::KEPT`).
A sheet (Look Preset editor, Customize, App icon) is one session whose steps fold into one step on
Done (`gui/src/changes/session.rs`). A refused settings undo is gone. This already matches the
principle ("edited my theme, saved, looked around, it sucks"); nothing here changes it.

## 2. Each against the principle

"Oops" means: the last few actions, minutes ago, with nothing much in between.

| Rule | Serves an "oops"? | Verdict |
|---|---|---|
| 1.1 stack of 20 | Yes: several changes in a row | keep 20 |
| 1.1 kept across a crash, reboot or update | Rarely: an oops just before a restart | drop |
| 1.1 kept across an engine restart for new settings | Yes: a port change between the action and ⌘Z is ordinary | keep (`undo.json` within one service process) |
| 1.2 item by item, "already back" left alone | The safety core and the Finder Put Back case | keep the judging, drop partial results |
| 1.2 emptied item: the rest comes back | No: Trash emptied within minutes of an oops is rare | refuse ("something changed") |
| 1.2 folder merged into a new folder at its path | No | refuse |
| 1.3 something else at its path stays | Safety | keep, as a refusal before anything moves |
| 1.4 crash mid-undo stays on the stack | No | drop |
| 1.5 set Normal again | No: the person already reversed it by hand | drop the entry at the priority change |
| 1.5 moved or renamed: dropped | Yes, already lax | generalise (§3.2) |
| 1.5 priorities changed since | No | drop the entry at the change |
| 1.5 newest first over several actions | Yes | keep |
| 1.5 ⌘Z waits for a running one | Yes | generalise to every action (§3.3) |
| 1.6 Rename's wait refused as Busy | No: only after a Move, which now drops the entry | goes |
| 1.6 Cancel-move ladder | Not undo's: "nothing waits behind a put-back" | keep |
| 1.7 `removed_behind` | Not undo's | keep |
| 1.8 parts kept for an entry | Yes: Remove, oops, back without a check | keep while the entry lives |
| 1.9 `Rewritten` | No (crash only) | goes with 1.4 and 1.10 |
| 1.10 partial Delete's own undo, absorbing | Partly: the Delete is an oops, its failure is rare | one shape with Move to Trash (§3.4) |
| 1.11 #358's drop | Yes, but a special case | falls out of §3.2 |
| 1.12 abort a running Delete | Rarely: a Delete moves to the Trash on its own drive, a rename per item | wait instead |
| 1.12 per-torrent report of a selection's undo | No | all or nothing per press |
| 1.12 another torrent has the files | Safety | keep |

## 3. Proposal

### 3.1 The stack lives as long as the service process

- `undo.json` is still written, but read only by an engine restart for new settings (port, UPnP)
  within the same service process. That restart already waits for every Delete, put-back and Move
  under way, so it never reads an undo cut short. Handing the machine over in memory instead would
  need the id reservations, the stashes and the parts tidy handed over in the right order at every
  `Engine::start` in `service/src/run.rs`; keeping the file needs none of it.
- When the **service process** starts (after a quit of the service, a logout, a reboot, an update
  or a crash), it deletes `undo.json`, `undo.invalid.json` and every `undo/` stash no record
  names, unread, as it deletes `undo-parts/` today, and only then tidies `parts/`. No migration
  code. Quitting the **app** doesn't stop the service, so the stack survives it.
- At a stop, an undo that hasn't started yet (one waiting for its action, §3.3) is dropped with the
  rest of what waits; one under way finishes, as today.

**What goes:** `decode`'s entry-by-entry repair and `undo.invalid.json` (the file is only ever
this build's); `restack_undos`, the `Restarted` row's undo half, `Observed::Unremoved`,
`drop_removes_cut_short`, `end_cut_short`'s Rename arm (a Rename cut short is finished or rolled
back from its record, as today, with no entry), `back_already`, the two test hooks; the six crash
tests in `undo_place.rs`, the crash and restart undo tests in `tests.rs`, the race test's
`KillMidUndo` and the engine model's Kill-then-Undo sequences. Roughly 500 lines of code and 600 of
tests.

**What stays:** `save`, and `load` for an engine restart; the ids an entry brings back are never
given to a new torrent while it lives; a stash's files on disk (`undo/`), deleted with its entry.

**What a person loses:**

- *Delete, then the Mac restarts (an update, a crash) before ⌘Z.* No ⌘Z. The files are in the Trash
  as they went; Finder's Put Back works, and adding the torrent again finds them with a Check.
- *Remove, then a restart.* No ⌘Z. The torrent has to be added again from its file or link; its
  files are where they were, and a Check finds them.
- *A crash during an undo.* The undo is gone. What went back stays back, the rest stays in the
  Trash, and a Delete's torrent isn't in the list. Nothing of the person's is touched; the torrent
  is added again by hand.
- *A crash during a Delete.* Rule 10 still finishes the Delete at the next start; there's just no
  entry to undo it.

**Safety:** an undo never starts before its action's end is saved: a Delete's record is off the
store, or a partly deleted torrent's record saved as such (§3.4), before the first item moves. So a
crash mid-undo never leaves a record that the next start would finish by trashing files an undo put
back. This holds today too (the entry is written ahead before the record goes, `delete_ended`);
PR 1 keeps a test that crashes at each point of a Delete followed by its undo and checks that
nothing put back reaches the Trash.

### 3.2 An entry is dropped when its torrent changes under it

One rule, in `::undo::decide`, replacing several:

> **A torrent's entries are a chain, newest first.** A newer action on the stack for the torrent
> (Remove, Delete, Move to Trash, Rename; Move to Folder… and Rename… of files once #358 is built)
> goes on top of it: undone first, it puts back exactly what the older one expects. A command a
> client sends that changes the torrent's files, their priorities or its place drops every older
> entry of the torrent: a priority change, Move…, Replace however it's reached (the clash dialog,
> Resume's ask), or a newer action whose undo was refused or dropped. An add of a torrent that an
> entry brings back drops that entry. Pause, Resume, Check and Cancel check don't: a Move to Trash's
> files are Off, so neither makes a file at their paths, and a partly deleted torrent refuses
> both. What Phantom does on its own never breaks a chain: an undo's own priority changes and
> Check, a Move to Trash setting its files Off, rule 6's let-go, a drive coming back.

An entry of several torrents (a selection's Delete) is dropped whole when any of its torrents
breaks the chain: lax, and no parts are cut out of an entry any more.

The drop happens **when the command arrives**, not when ⌘Z comes, so the notice's Undo turns off
at once with one wording: "Changed since". A Move cancelled later (Cancel move, or a Remove behind
it) doesn't bring the entry back: lax, and listed below.

**What goes:**

- `Observed::Moving` and `Undoes::files` (the general rule covers a Move and a Rename);
  `Leave::Moved` and "Moved to another folder since" (one reason, `Leave::Changed`).
- `can_undo`'s `CantUndo::Moved` check for an undo pressed while a Move waited, and
  `Back::Renamed::now` with its "renamed since" refusal. A Rename's undo keeps its own safety: it
  asks no clash, so anything at the old name that isn't the torrent's own refuses it
  (`rename_undo_refused`: `PathTaken`), it never offers Replace or Use Existing, and it lands with
  `RENAME_EXCL`.
- `rename_would_wait`, `CantUndo::Busy` and the check in both shells: a Rename's entry can't be on
  top while its torrent moves, as the Move dropped it.
- Rule 9's "priorities changed" and "never moved" rules: priorities can't have changed since, so
  each file asked about whose item came back gets its old priority, Off first. The filter on
  "came back" stays, one line: after a lost race (§3.3) an item that stayed in the Trash keeps
  Off, so the file now at its path, a person's, is never set Normal and never reaches Replace.
- #276's "set Normal again" row: setting Normal drops the entry; the old copy stays in the Trash,
  where Finder's Put Back works.
- #358's planned drop: `PlaceFiles` is an action on the stack, so Move to Trash entries under it
  stay valid; undoing the Place first puts the files back where those entries expect them.

Tests that go: `a_move_drops_*` (2), `a_rename_drops_the_undo_of_a_move_to_trash_before_it`,
`an_undo_behind_a_move_of_its_torrent_refuses_as_the_move`,
`the_undo_of_an_older_rename_is_refused_as_moved_once_a_newer_one_was_refused`,
`a_rename_would_wait_*`, `undo_of_a_rename_whose_torrent_is_moving_*`,
`the_undo_of_a_move_to_trash_leaves_a_new_download_and_the_old_copy_in_the_trash`, the priorities
proptest. One generated property replaces them: after any sequence, an entry on the stack has no
non-chain command of its torrents after it.

**What a person loses:**

- *Move to Trash `a.mkv`, set it Normal again, ⌘Z.* Today ⌘Z keeps the new download and leaves the
  old copy in the Trash, saying so. Proposed: the Undo is off from the moment it's set Normal
  ("Changed since"); ⌘Z takes the next older change.
- *Move to Trash two files, change a third file's priority, ⌘Z.* Today both come back with their
  priorities. Proposed: the entry is gone at the priority change.
- *Delete, then Move… another torrent, ⌘Z.* Unchanged: the Move touched another torrent.
- *Move to Trash a file, Move… the torrent, Cancel move before it starts, ⌘Z.* Today the entry is
  still there (only a Move that starts drops it). Proposed: gone at the Move's arrival.

### 3.3 All or nothing, and ⌘Z waits for a running action

**All or nothing per press.** When the undo step starts (first in all its lanes), it judges every
item of every torrent in the entry with `trash::judge`, before anything moves. Today `can_undo`
refuses only when every item is gone, and each item is judged as `put_back` reaches it. If every item is in the Trash as it went, or already back at its path, and nothing else
holds any path, it runs. Otherwise nothing moves, and it's refused with the first reason: "Can't
undo: something changed since" with the path, as typed `CantUndo` reasons the client words.
The entry is dropped, as any refused undo is.

A put-back that loses a race after the check (a file appears at a path between the check and its
rename) still meets `rename_free`: that item stays in the Trash, and the rest of the run goes on.
The undo ends as **failed**, naming what stayed, and otherwise finishes as a whole one would: a
Delete's torrent is added back and checked (what stayed shows as Missing files), and a Move to
Trash's files that came back get their priorities while the ones that stayed keep Off. The entry
is dropped like any refused one; what stayed is in the Trash for Finder's Put Back. That's the one
partial outcome left, worded once, for a race no test needs to aim at.

**⌘Z on a running action waits for it to end**, then undoes it, as it already does for a Move to
Trash. A Delete trashes by renames on its own drive (it never copies across drives), so the wait is
short; a stalled network drive is the exception, and ⌘Z then waits as long as the Delete does. ⌘Z on an action still
queued drops it, as today.

A Check ends every undo with items, as today, except on an Unchecked torrent, which stays Unchecked
(`files_back`).

**What goes:** `Item::Merge` and `AtPath::Folder`'s merge, an emptied item letting the rest come
back, `Undid::Back { stayed }` and `Leave::Undone { refused, stayed }` (stayed only in the failed
case), `NotBack` and the per-torrent report of a selection, `StepPhase::Aborting`, `Runs`,
`Do::Abort`, `World::aborted`, the abort in both shells, `carry_out_until`'s stop flag, and the
aborting rows of `conclude_action`. Roughly 350 lines and 15 tests, and the client's words for each
`Stayed`.

**What a person loses:**

- *Delete three torrents, notice it, but one torrent's folder name was taken meanwhile (another
  download named the same).* Today two come back and the notice names the third. Proposed: none
  comes back; the notice says which path is taken. Finder's Put Back works for the other two.
- *Move to Trash five files, empty the Trash of one of them, ⌘Z.* Today four come back. Proposed:
  refused, nothing moves; the four are still in the Trash.
- *Delete a torrent of 50 GB on a slow network drive, ⌘Z right away.* Today it stops after the item
  in flight and brings back what went. Proposed: ⌘Z waits for the Delete to end, then brings it all
  back. This reverses rule 10's "a held Delete stopping after the file in flight when ⌘Z comes"
  (2026-12-03): the user's call.

### 3.4 A partial Delete is undone like a Move to Trash

A Delete that moved some files and failed on others leaves its torrent listed, partly deleted
(Error). Its entry becomes the same shape as a Move to Trash's: items in the Trash, the torrent
still in the list, and the notes of the files that went, so the Check after the undo takes each
back as the torrent's (as `noted_again` does, #374) rather than judging it unnoted (#858). Its
undo first saves the record as no longer partly deleted, then puts the items back (all or nothing,
§3.3), then checks the torrent. The torrent stays halted throughout, so librqbit writes nothing
while files go back; PR 5 confirms that a partly deleted torrent is out of librqbit or stopped, as
today's take-out guaranteed.

"Delete again" is a newer action on the torrent: under §3.2 it stacks. Its entry keeps the record
as it was before it, partly deleted, not made whole as `whole()` does today. So ⌘Z on it brings
the torrent back halted, Error, with the first Delete's files still in the Trash, and a second ⌘Z
puts those back.

**What goes:** `Back::InList`, `take_out_for_undo`, `save_taking_out`, `Observed::Rewritten`,
`whole`, the "listed as before its first Delete" lookup, `Undoes::absorbs`, `State::absorb`,
`Leave::Absorbed` and the GUI's notice following an absorbed entry. Roughly 250 lines and 6 tests.

**What it needs:** one lifecycle row (a partly deleted torrent whose files came back goes to Check,
not through a take-out and add), and the notes kept in the entry.

**What a person loses:**

- *Delete fails partway, Delete again succeeds, ⌘Z once.* Today one ⌘Z brings everything back.
  Proposed: one ⌘Z undoes the second Delete (the torrent is back, partly deleted, with the first
  Delete's files still in the Trash); a second ⌘Z puts those back.

### 3.5 What stays as it is

- The depth of 20, the lanes, one press one step (#235), the order across clients (#255).
- `::undo::item`'s safety rows, `rename_free`, never through a link, inside the destination only,
  and nothing an undo put back going to the Trash again.
- #371's refusal while another listed torrent has the files, and `places.rs`.
- #468: commands refused while a torrent is being put back, Restoring after half a second.
- The Remove's stash, so an undone Remove comes back without a full check, and kept-aside parts
  while its entry lives. An entry dropped because the same torrent was added again lets go of its
  parts without deleting them: `parts/<info hash>/` is then the listed torrent's.
- Every undo with items ends in a Check (ADR 0014).
- Settings and theme undo (1.13).

## 4. Options

| | A: one service process | **B: A + chain + all or nothing** | C: B, stricter |
|---|---|---|---|
| Stack across a restart | no | no | no |
| When an entry drops | as today, at ⌘Z time | when its torrent changes (§3.2) | any newer step on the torrent, undoable or not; and after 10 minutes |
| Partial undo | as today | none: refused before anything moves | none |
| ⌘Z on a running Delete | aborts | waits | waits |
| Partial Delete | `Back::InList`, absorbing | a Move to Trash's shape | a Move to Trash's shape |
| Removes (rough) | 500 code, 600 tests | 1,100–1,300 code, 1,200 tests | about B's; adds a clock |
| A person loses | ⌘Z after a restart | A, plus §3.2–3.4's scenarios | B, plus "trash two files of one torrent, ⌘Z twice" brings back only the second; an undo after a coffee break |

**C's clock** needs time as an input to a pure machine (an `Observed::Tick`, or an age checked at
⌘Z), words for "expired", and a GUI that shows the Undo going off at a time no event marks. The
action notice already leaves after a minute; an entry that stays reachable through ⌘Z for a long
session costs nothing once §3.2 drops it when its torrent changes. C's strict drop also breaks the
user's "a person may want to undo several changes" for the commonest case: several files of one
torrent trashed one after another.

**Recommendation: B**, in five PRs, each removing code and adding no stored field:

1. The stack lasts one service process (§3.1): the process start deletes `undo.json` and the
   stashes.
2. The chain (§3.2): `Leave::Changed`; `Moving`, `files`, `Busy`, `Moved` and the priority rules go.
3. ⌘Z waits for a running action (§3.3, second half).
4. All or nothing (§3.3, first half): the per-torrent report and `Merge` go.
5. A partial Delete as a Move to Trash's shape (§3.4).

Each changes ADR 0008, rule 9 of the files doc and the Undo entry of the glossary in its own PR.
PR 1 also changes rule 9's "also after a restart", rule 10's "Its undo is on the stack" and the
files doc's "What stays" (`undo.json`); PR 3 that list's "a held Delete stopping after the file in
flight when ⌘Z comes".
PR 3 reverses a rule the user settled on 2026-12-03, and PR 4 reverses ADR 0015's Q1 ("an item
emptied from the Trash stays gone, and the rest comes back"); both need the user's word before
they're built.

## 5. Stored data

No migration code (AGENTS.md). Under A or B, `undo.json` is only ever read by the build that wrote
it, within one service process: at its first start a new build deletes `undo.json`,
`undo.invalid.json` and every `undo/` stash no record names, unread, and starts with an empty stack. The person sees no notice for it,
as the stack is empty after any restart under this proposal. Under C (or any option that keeps
`undo.json`), an older file that doesn't fit is reset entry by entry with the usual
`undo.invalid.json` copy and warning, as `undo::load` does today.
## Review

One adversarial review (Claude Opus, 2026-12-09) read this proposal against rules 1–10 and the
put-back code, looking for a simplification that could lose or overwrite a person's file. What it
found, and where it's folded in:

- **A crash between a Delete and its waited undo** could leave a record the next start finishes,
  trashing files the undo put back. §3.1's safety paragraph: an undo starts only once its action's
  end is saved, and PR 1 keeps a crash test for it.
- **After a lost race, setting every file's old priority** would set Normal a path that now holds
  the person's file, one Resume away from Replace. §3.2 keeps the one-line "came back" filter, and
  §3.3 spells out the failed outcome.
- **Phantom's own steps** (an undo's priorities and Check, rule 6's let-go) would break the chain
  under a literal reading. §3.2: only commands a client sends break it.
- **A Rename's undo** needed its own safety stated once "renamed since" goes. §3.2: no clash asked,
  `PathTaken` on anything not the torrent's own, `RENAME_EXCL`.
- **Replace reached through Resume's ask**, and the claim about Resume. §3.2 names Replace however
  it's reached, and says why Resume and Check don't break a chain.
- **An engine restart handing the machine over in memory** was under-specified (ids, stashes, the
  parts tidy). §3.1 keeps `undo.json` within one service process instead.
- **A partial Delete undone twice** depended on the restored phase and on notes. §3.4: the newer
  entry keeps the record partly deleted, and the older one keeps its notes.
- **A stop behind a waited Delete**: §3.1 drops an undo not started yet at a stop.
- **#358's Place** missing from the chain list, the stash and parts lifetimes, and three
  descriptions of today's code: corrected in §3.2, §3.5, §3.3 and §4.
