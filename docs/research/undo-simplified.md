# Undo, simplified: for the "oops" moments

A decision of 2026-12-09 (master `07ac91d0`), with a build plan (§6), built in #1032 but its step 4
(all or nothing, §3.3), dropped on 2026-12-10. It answers the user's new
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

**Decided 2026-12-09: option B, revised** (§4). The stack still survives restarts; five rules change:

1. **The stack survives restarts** (`undo.json` stays). A crash in the middle of an action or an
   undo drops, at the next start, only the entries of the torrents it touched. This removes
   restacking or resuming a cut-short undo and the entry-by-entry repair of `undo.json`.
2. **Priority changes are undo steps of their own.** A torrent's entries are a chain, newest
   first; only a Move… of the whole torrent and Replace drop its older entries. This removes
   `Observed::Moving`, `Undoes::files`, `Leave::Moved`, the Rename's "renamed since" check,
   `CantUndo::Moved`, `rename_would_wait` and `CantUndo::Busy`, and the special rules for
   priorities and Normal again.
3. ~~**An undo does all of it or nothing**~~, checked before anything moves ("Can't undo: something
   changed since"). **Dropped 2026-12-10** (§6, step 4): an undo still puts back what it can and says
   what stayed.
4. **⌘Z during a running Delete still aborts it**, as today. The abort machinery stays.
5. **Settings and theme undo** stay as they are.

Five PRs follow in §6, each removing code, after #358's engine PRs land.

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
| 1.1 kept across a restart | Yes, for a port change, a quit, a reboot or an update between action and ⌘Z | **keep** (decided) |
| 1.2 item by item, "already back" left alone | The safety core and the Finder Put Back case | keep the judging, drop partial results |
| 1.2 emptied item: the rest comes back | No | refuse, nothing moves (decided) |
| 1.2 folder merged into a new folder at its path | No | refuse |
| 1.3 something else at its path stays | Safety | keep, as a refusal before anything moves |
| 1.4 crash mid-undo resumes on the stack | No | drop only the touched torrents' entries (decided) |
| 1.5 set Normal again | Yes: ⌘Z sets it Off, ⌘Z again brings it back | a priority step on the chain (decided) |
| 1.5 moved or renamed: dropped | Yes | only a Move… of the whole torrent drops (§3.2) |
| 1.5 priorities changed since | Yes | each change is its own step (§3.2) |
| 1.5 newest first over several actions | Yes | keep |
| 1.5 ⌘Z on a running action | Rarely | Delete still aborts (decided); Move to Trash still waits |
| 1.6 Rename's wait refused as Busy | No: the Move that causes it drops the entry | goes |
| 1.6 Cancel-move ladder | Not undo's | keep |
| 1.7 `removed_behind` | Not undo's | keep |
| 1.8 parts kept for an entry | Yes | keep while the entry lives |
| 1.9 `Rewritten` | No (crash only) | goes with 1.4 |
| 1.10 partial Delete's own undo, absorbing | Partly | **not decided; stays as today** |
| 1.11 #358's drop | Yes, but a special case | falls out of §3.2 |
| 1.12 abort a running Delete | Rarely | stays (decided) |
| 1.12 per-torrent report of a selection's undo | No | all or nothing per press |
| 1.12 another torrent has the files | Safety | keep |

## 3. Decision

### 3.1 The stack survives restarts; a crash drops what it touched

- `undo.json` is saved and loaded as today: a port change, quitting the service, a reboot or an
  update keeps the stack. The ids an entry brings back are never given to a new torrent while it
  lives; a stash's files (`undo/`) go with their entry.
- **A crash** in the middle of an action or an undo: at the next start the entries of the
  torrents it touched are dropped, and no others. The write-ahead already on disk says which
  torrents those are (`Running::renaming`, `Running::placing`, a Delete's). The action itself
  is still finished or rolled back at the start (rule 10).
- **A file that doesn't read cleanly is reset whole**, with the usual notice and
  `undo.invalid.json`. No entry-by-entry repair, and no migration code (AGENTS.md).
- **The write-ahead stays** where it is. It's crash safety, not undo, and moving it isn't
  simpler.

**What goes:** `restack_undos` and the `Restarted` row's undo half, `Observed::Rewritten`,
`Observed::Unremoved`, `drop_removes_cut_short`, `back_already`, `end_cut_short`'s undo
arms, the two test hooks (`save_undoing_unchecked`, `save_undoing_taking_out`), the crash
refusals in `can_undo`, and `decode`'s repair. Tests: the six crash tests in `undo_place.rs`,
the crash-resume tests in `tests.rs`, `KillMidUndo`, the engine model's Kill-then-Undo
sequences. Roughly 450 lines of code and 600 of tests.

**What a person loses:** after a crash during an action or undo, no ⌘Z for the torrents it
touched. What went back stays back, the rest is in the Trash for Finder's Put Back, and a Delete's
torrent is added again by hand. Everything else on the stack still works.

**Safety:** an undo never starts before its action's end is saved, so a crash mid-undo never
leaves a record the next start would finish by trashing files an undo put back (the entry is
written ahead before the record goes, `delete_ended`). PR 1 keeps a test that crashes at each
point of a Delete followed by its undo and checks that nothing put back reaches the Trash.

### 3.2 Priority steps and the chain

**A priority change is an undo step** on the stack, one per command (a selection's change is one
step). Its undo puts the old priorities back. It counts against the depth of 20.

> **A torrent's entries are a chain, newest first.** A newer step for the torrent (Remove,
> Delete, Move to Trash, Rename, a priority change; Move to Folder… and Rename… of files once
> #358 is built) goes on top of it: undone first, it puts back what the older one expects. The
> **only** commands that drop a torrent's older entries are a **Move… of the whole torrent** and
> **Replace** (however it's reached: the clash dialog, Resume's ask). A priority change of another
> file, or setting Normal again, drops nothing. What Phantom does on its own never breaks a chain:
> an undo's own priority changes and Check, a Move to Trash setting its files Off, rule 6's
> let-go, a drive coming back.

An entry of several torrents (a selection's Delete) is dropped whole when any of its torrents
takes a dropping command. The drop happens when the command arrives, so the notice's Undo turns
off at once, "Changed since". A Move cancelled later doesn't bring the entry back.

**Example.** Trash `a.mkv`, set it Normal: the new download starts at its path, the file's old
copy is in the Trash. ⌘Z sets it Off again; ⌘Z again brings the old copy back from the Trash.

**A priority step's undo is safe:** setting a file Off needs nothing. Setting a file Normal again
is the same command as a person's, so a path that holds a file Phantom didn't write refuses the
undo ("Can't undo: something changed since"); it never reaches Replace.

**What goes:**

- `Observed::Moving` and `Undoes::files` (a Move of the whole torrent and Replace are the only
  drops, named in one place); `Leave::Moved` and "Moved to another folder since" (one reason,
  `Leave::Changed`).
- `can_undo`'s `CantUndo::Moved` and `Back::Renamed::now` with its "renamed since" refusal. A
  Rename's undo keeps its own safety: no clash asked, `PathTaken` for anything not the torrent's
  own, `RENAME_EXCL`.
- `rename_would_wait`, `CantUndo::Busy` and the check in both shells.
- Rule 9's "priorities changed" rule and #276's stub-dropping for "set Normal again": the step on
  top is undone first. What stays: a Move to Trash's undo restores the priorities it set Off, only
  for the files that came back (§3.3 race).
- #358's planned "drop all Move to Trash entries": `PlaceFiles` is an action on the stack.

Tests that go: `a_move_drops_*` (2) narrow to the Move of the whole torrent,
`a_rename_drops_the_undo_of_a_move_to_trash_before_it`,
`an_undo_behind_a_move_of_its_torrent_refuses_as_the_move`, `a_rename_would_wait_*`,
`undo_of_a_rename_whose_torrent_is_moving_*`, `the_undo_of_a_move_to_trash_leaves_a_new_download_*`,
the priorities proptest. One generated property replaces them: after any sequence, an entry on the
stack has no dropping command of its torrents after it. Roughly 200 lines of code removed, 100
added for the step.

**What a person loses:** *Move to Folder… the whole torrent, ⌘Z.* The Move to Trash entries before
it are gone, as today once the Move starts, but also when it's cancelled before it starts.

### 3.3 All or nothing per undo

**Dropped 2026-12-10** (§6, step 4). What follows is what was proposed.

When the undo step starts, it judges every item of every torrent in the entry with
`trash::judge`, before anything moves. If every item is in the Trash as it went, or already back
at its path, and nothing else holds any path, it runs. Otherwise nothing moves and it's refused
with the first reason: "Can't undo: something changed since", with the path, as typed
`CantUndo` reasons the client words. The entry is dropped, as any refused undo is. **An item
emptied from the Trash makes the whole undo refused**: the user accepted this.

A put-back that loses a race after the check (a file appears at a path between the check and its
rename) still meets `rename_free`: that item stays in the Trash, and the run goes on. The undo
ends as **failed**, naming what stayed. A Delete's torrent is added back and checked (what stayed
shows as Missing files), and a Move to Trash's files that came back get their priorities while the
ones that stayed keep Off, so a person's file at that path is never set Normal. The entry is
dropped. That is the one partial outcome left.

**What goes:** `Item::Merge` and `AtPath::Folder`'s merge, an emptied item letting the rest come
back, `Undid::Back { stayed }` and `Leave::Undone { refused, stayed }` (stayed only in the failed
case), `NotBack` and the per-torrent report of a selection, and the client's words for each
`Stayed`. Roughly 350 lines and 15 tests. The abort machinery is **not** in it.

**What a person loses:**

- *Delete three torrents, one torrent's folder name taken meanwhile.* Today two come back and the
  notice names the third. Now none comes back and the notice names the path; Finder's Put Back
  works for all three.
- *Move to Trash five files, empty the Trash of one, ⌘Z.* Today four come back. Now refused,
  nothing moves.

### 3.4 ⌘Z during a running action

**Unchanged.** ⌘Z on a running Delete or Remove stops it after the item in flight and rolls back
what it moved (`StepPhase::Aborting`, `Runs`, `Do::Abort`, `World::aborted`,
`carry_out_until`'s stop flag). A Move to Trash is waited for, and a queued action is dropped.
The user rejected "wait for it" for Delete. Rule 10's "a held Delete stopping after the file in
flight when ⌘Z comes" stays.

### 3.5 What stays as it is

- The depth of 20, the lanes, one press one step (#235), the order across clients (#255).
- `::undo::item`'s safety rows, `rename_free`, never through a link, inside the destination
  only, and nothing an undo put back going to the Trash again.
- #371's refusal while another listed torrent has the files, and `places.rs`. It also covers a
  torrent added again while an entry brings the same one back.
- #468: commands refused while a torrent is being put back, Restoring after half a second.
- The Remove's stash and the kept-aside parts while its entry lives.
- A partial Delete's own undo and absorbing (1.10): not part of this decision (since decided: §6,
  step 5).
- Every undo with items ends in a Check (ADR 0014).
- Settings and theme undo (1.13).

## 4. Options

| | A: as today, minus crash resume | **B (decided): A + steps, chain, all or nothing** | C: B, stricter |
|---|---|---|---|
| Stack across a restart | yes; a crash drops touched torrents' entries | same | same |
| When an entry drops | as today, at ⌘Z time | only a Move… of the whole torrent and Replace | any newer step on the torrent; and after 10 minutes |
| Priority changes | as today | steps of their own | as B |
| Partial undo | as today | none: refused before anything moves | none |
| ⌘Z on a running Delete | aborts | aborts | waits |
| Removes (rough) | 450 code, 600 tests | 900–1,000 code net, 900 tests | adds a clock |

B is what the user chose on 2026-12-09, with two deviations from the first proposal: the stack
survives restarts, and ⌘Z on a running Delete still aborts it. C needs time as an input to a pure
machine and breaks "a person may want to undo several changes" for trashing several files of one
torrent.

## 5. Stored data

No migration code (AGENTS.md). A priority step is a new entry kind in `undo.json`. A file an
older build wrote that doesn't read cleanly is reset whole with the usual `undo.invalid.json`
copy and warning, as `undo::load` does today for a file it can't read; no entry is repaired. A
file that reads is taken as it is.

## 6. Build plan

**These start only after #358's engine PRs land** (#1023, the engine model, the CLI): both touch
the undo crate, and PR 2 needs `PlaceFiles` on the stack. Each PR changes ADR 0008, rule 9 of
[the files doc](../how-phantom-treats-your-files.md) and the glossary's Undo entry for its part.

1. **A crash drops only what it touched** (§3.1). Removes `restack_undos`, `Rewritten`,
   `Unremoved`, `drop_removes_cut_short`, `back_already`, the test hooks and `decode`'s repair;
   drops the touched torrents' entries at the start. About −450 code, −600 tests. Rule 9's "also
   after a restart" and rule 10's "Its undo is on the stack" change here.
   *Built in #1035, but `Rewritten`: it also lists a partial Delete's torrent as it'll come back
   while its undo puts it back (1.10), so it goes with `Back::InList` in PR 5.*
2. **The chain** (§3.2, first half). Only a Move… of the whole torrent and Replace drop. Removes
   `Moving`, `files`, `Moved`, `CantUndo::Moved`, `Renamed::now`, `rename_would_wait`,
   `Busy`. About −200 code, −8 tests.
   *Built, with one change: `can_undo`'s path check for a Move to Trash stays, as
   `CantUndo::Changed`. A newer undo of the torrent that's refused (a Rename's, its old name taken)
   breaks the chain, and the Move to Trash's undo under it would put files into whatever is at the old
   paths now. `Placed::now` goes with `Renamed::now`, and `Command::Refuse` with `Busy`.*
3. **Priority changes as steps** (§3.2, second half). Adds the step; removes rule 9's priority
   rules and #276's stub handling. About −60 code removed, +100 added: **the one PR that doesn't
   shrink the code**, but PR 2 can't drop the priority rules before it.
   *Built, with one change the user chose (Q3 of ADR 0015, partly reversed): a Move to Trash's undo
   sends a file at a path that its torrent's note names to the Trash first, then puts the old copy
   back, so the example above ends with the old copy back. #276's stub handling stays: setting a file
   Normal still drops its stub (rule 6), which is the command's, not the undo's.*
4. **All or nothing** (§3.3). Removes `Merge`, `stayed`, `NotBack`, the per-torrent report and
   their words. About −350 code, −15 tests. Reverses ADR 0015's Q1; the user accepted it.
   *Dropped by the user on 2026-12-10, its PR (#1050) closed unmerged: partial undo is kinder when a
   file can't go back and no less safe, and building it showed it saved only about 100 lines of app
   code, not 350. ADR 0015's Q1 stands.*
5. **A failed Delete's undo, simpler** (1.10, decided 2026-12-10). Nothing absorbs an entry any more:
   a Delete that failed partway and the Delete tried again are undone one at a time, newest first. The
   first undo leaves the torrent in Error, the last one whole. The torrent stays in the list while its
   files go back, instead of being taken out and added again. Removes `Undoes::absorbs`,
   `Leave::Absorbed`, `Rewritten`, `take_out_for_undo` and the "listed as before its first Delete"
   lookup.

Rough total: 900–1,000 lines of code net and 900 of tests, ±50 %. Settings and theme undo and the
abort machinery are untouched.

## Review

This review read the first proposal, before the user's decision above; its findings that still apply are folded into §3.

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
