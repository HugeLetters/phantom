# The engine

Torrents: add (each into its destination), list, details, priorities, pause, check, cancel a check, remove. The only code that knows librqbit. Words follow
[the service's GLOSSARY.md](../../GLOSSARY.md). Each module's interface is documented at the top of its own
file; this page is the way between them.

```mermaid
flowchart TD
  api["Engine (mod.rs): the handle run uses"]
  actor["actor: owns every torrent"]
  machines["machine/: librqbit side (lib), add"]
  steps["actor/steps, undoing: Undo's steps"]
  ops["actor/moving, filetrash, over, letgo"]
  store["store: the record (records.db)"]
  gate["the gate: trashed, slots, parts, notes, bitv"]
  watch["probes, files, space, default_folder: off-actor disk probes"]
  trash["trash, undo, places"]
  api --> actor
  actor --> machines
  actor --> steps
  actor --> ops
  actor --> store
  actor --> gate
  actor --> watch
  steps --> trash
  ops --> trash
```

## The record

Phantom's record of each torrent is the torrent (#45, `store.rs`): its .torrent, destination, priorities and what's wanted, and its notes of which file at each path is its own (`notes.rs`, #374), each with the file's size and modified time as last seen with what the torrent has; the engine adds every torrent to librqbit itself, at a start too, and librqbit's session only keeps the pieces each has (`.bitv`). At a start, before librqbit's session does (`actor::checks_at_start`), a torrent with a file not as its note keeps it has its `.bitv` forgotten, so it's checked in full; every other one resumes from it (rule 10). A note's time is kept anew as it's made or checked, and wherever librqbit may have written since (`Torrent::writes`: on the regular tick, as it's paused or taken out, and at the stop, which waits out a coarse file system's tick, at most 2 s).

## The actor

One actor task owns every torrent: its record, its lifecycle, what's wanted plus a phase, decided by `lifecycle` (called by its crate name, as `undo` is) from the facts the actor reports, and its librqbit side (being added, in librqbit, resuming from the pieces it had, or out of it: `machine/librqbit.rs`, whose `reconcile` says what makes librqbit match the lifecycle and the record: resume, check, start, stop, take out, push the priorities; one away or not checked is out of librqbit, and checked in full once it's back; one missing files stays stopped in librqbit, the handle of a file deleted by hand closed by the size checks' probe, off the actor, so its space is freed, and at a start isn't added until it's checked or Ready again; one resuming, at every start too, is listed as its record says while librqbit samples its pieces, which counts as running on its lane: what's asked meanwhile is held there, shown done, and runs right after), and lists what can be done to each ([ADR 0006](../../../docs/adr/0006-torrent-lifecycle-as-an-actor.md)); owns torrent ids (above every id `undo.json` names, at a start) and de-duplication.

## Snapshots

After every event it publishes a snapshot (the list and the torrents' details) when it changed, numbered within an epoch (each start of the engine is a later one), which the service pushes to each subscribed connection (`Subscribe { watching }`, at most every 100 ms, the latest only, on across an engine restart) with the details it watches, the list it was built for and the settings reset at start; clients keep the latest by `(epoch, version)`.

## Watching the disk

Watches for files deleted outside Phantom (each destination one level deep and each torrent's own folder recursively, nothing else under a destination: `files::to_watch`, #614) and for destinations that can't be reached (never creating a missing one); neither a check, a restart nor an undo makes a file set Off that isn't there (only a piece it shares with a file the torrent gets is written into it): every add takes its folder and priorities from the record; has each destination's disk probed off the actor (`probes.rs`: `statfs`, and what's allocated to each file, in a thread per probe with a timeout, readings back as messages; a stalled disk's free space is unknown) and puts in each snapshot the disks torrents still need space on, with what each needs and what's free (`space.rs`: a warning, never a block; clients show it on every torrent that needs space there, a ⚠ with the disk's picture on hover), and watches the default destination as it does a torrent's, off the actor with the same timeout, so each snapshot says why it can't be reached, if it can't (`default_folder.rs`; the service tells it which folder it is).

## The record's database (`store.rs`)

Keeps the records in a libsql database in the data dir (`records.db`, #243, [ADR 0012](../../../docs/adr/0012-the-record-in-a-database.md)): a row per torrent by info hash, its record as JSON and its .torrent as a blob, and the next id; every save writes, as one transaction, the rows that changed since the last one, so a write-ahead step rewrites only its torrent's row and a crash leaves one save or the one before; librqbit's own list (`session.json`) is deleted at every start, so librqbit restores nothing; a record without its .torrent takes librqbit's copy (it had the torrent, and the engine hadn't heard as it stopped); a record whose .torrent can't be read is kept, an error until a Check reads it; a row whose record can't be read stays in the database, out of the list; a database that can't be read is kept aside as it was (`records.invalid.db`) and the service starts with none, saying where in every snapshot and in the settings for as long as that run lasts (`records_set_aside`, #308; the app warns once, the CLI's `settings` prints a line); nothing that can't be read is deleted.

## Adding (`machine/add.rs`)

`machine/add.rs`: an add's stages (#322: asked, held while its hash is busy, fetching, done, failed, existing, removed, or an orphan librqbit has that nobody listed), decided for the duplicate check, the add task's end and a Remove during it.

## Steps (`actor/steps.rs`)

`actor/steps.rs`: every command is a step of Undo's machine from the moment it comes (#190), through `Steps`: a step arrives (a Remove or Delete of several torrents one step, a part each: #235), the actor carries out what the machine says next, part by part, reports what each did, and its client hears how it went once every part did (and ⌘Z); the torrents are listed as their steps make them (`::undo::view`) (a Remove's or Delete's gone at once, one an Undo takes back listed again as it was, a Move to Trash's files Off at once).

## Undo (`undo.rs`, `actor/undoing.rs`)

`undo.rs` and `actor/undoing.rs`: Undo ([ADR 0008](../../../docs/adr/0008-undo-is-inverse-commands-in-the-service.md)): a Remove, or a Delete that moved something or took its torrent off the list, puts what reverses it on a stack of 20, kept in `undo.json` (with why the entries that left it did, the last 64, which every snapshot carries: #200) with a folder per torrent kept aside (its .torrent, from its record, and librqbit's `.bitv`, hard-linked from the session folder before librqbit deletes it); an undo is checked on the disk as it is (each item in the Trash as it went, its path free, no link on the way; for a Move to Trash's, but for a new copy Phantom made there), puts back what Delete moved on a blocking task (`trash.rs`, held at the trash's gate in tests), then adds the torrent again under its id, without a full check while its files are as they were kept; every step is written ahead, and `undo.json` loads whatever it holds.

## Move to Trash (`actor/filetrash.rs`, `trashed.rs`)

`actor/filetrash.rs`: Move to Trash for files (#151): those on disk only (#276), set Off first, then moved on the same blocking trashing (`trash::plan_files`, never through a link, off the actor), each move written ahead into its step, the torrent's other commands waiting on its lane; what moved is one undo entry that puts back what's still in the Trash and each file's priority, then checks the torrent. A trashing an Undo aborts stops after the item in flight (`trash::carry_out_until`). `trashed.rs`: librqbit's storage of every torrent (Phantom's own, `Files`) and a Move to Trash's hold on it ([ADR 0014](../../../docs/adr/0014-surprises-stop-check-decides.md)): each file moves with librqbit's changes to the torrent's files held still and is closed as it goes, so nothing reads, writes or seeds it from the Trash, and what was kept aside of it goes; the actor then lets go of its pieces (`letgo.rs`), and its undo puts it back (a new copy Phantom made at its path since goes to the Trash first, closed as it goes) and checks the torrent. A write that comes late, through a storage librqbit already took, is refused: librqbit gets the piece again.

## The gate (`slots.rs`, `parts.rs`, `notes.rs`, `bitv.rs`)

`parts.rs`: what librqbit writes into a file it may not write (#374), kept aside in the data dir (`parts/<info hash>/<file index>`, one append-only log per file, synced before the write returns, so a piece counted always has its bytes), read over the file, written into it and deleted when the file is its again; one that can't be kept fails the write, and the torrent goes to Error; a torrent neither listed nor on the undo stack loses its logs, one that can't be read is deleted at a start and its pieces cleared, and an older build's `undo-parts/` is deleted at a start. `slots.rs`: a torrent's open files (#374), one object per torrent outside librqbit: every storage librqbit gets of it has a handle of them, `take` hands them on once each read and write under way ended, and the handle that has them closes them as librqbit lets it go. Each `init` opens every file closed (read only: a check writes nothing, makes no file or folder and sets no length); the actor grants the files a torrent gets just before it lets librqbit run it (a Start, or a file set Normal as it runs), off the actor: one is opened for writing only if it's still the file the check read and the torrent's own (gate PR 6, closed by default, #374): its note names it, or, not there then and no note naming a file, it's made now (`O_EXCL`, noted Made), or it's empty with no note; one a note names that's gone isn't made, and a size check finds it Missing files (#757: only the person's Check or Resume, whose check drops that note, gets it from nothing; any other check keeps it); never longer than the torrent's nor, while incomplete, a hard link. A check's end is librqbit's, not the actor's sight of Checking ending, which a small torrent's check can be over before: each add remembers what was had and which pieces file librqbit had saved (`Unnoted`), a task waits on librqbit's `wait_until_initialized` and tells the actor (`Message::Initialized`), and a check of every piece is told by a new pieces file (librqbit writes one aside and renames it in only as such a check ends; `bitv::Saved` holds the file librqbit was given open and tells a new one by identity, so no new file can take its inode, and a save written into it in place, librqbit's own or a stopped session's landing late (#765), leaves a resume, which notes nothing); a start waits until it's noted. It notes a file it read only if it found enough of it (a piece where none was had, else every piece that was had of it, plus any more: the bar, kept in the record as `before_check`, one set of pieces a file, saved before the pieces file goes; which pieces librqbit has is what it says, running or stopped (`Held::pieces`; what it saved, once it failed), kept in the record as `had_pieces` for a check begun once it's out; a piece of zero bytes alone counts for nothing, which Phantom's storage tells as it reads, `trashed::Shown`); one librqbit holds busy just then is judged by none of it. One there it didn't, and one the gate refuses, stop the torrent in Files don't match (`Phase::FilesDontMatch { files, gone }`, gone being the files missing); the record keeps every file a check found not its own, set Off or missing too (`Record::theirs`, #607), so a Delete, or a Move, of it takes only those its notes name, whatever came since (a check under way, a restart), and the person's stay where they are (a Move's at the new place are missing). Its Download over them (`actor/over.rs`), a step of its lane run off the actor, moves those to the Trash, makes each again empty, noted Chosen, and checks it, refused for a file another torrent's note names; what's decided of each file (own, not its own, what a Delete, a Move or Download over them takes) is `lifecycle::gate`'s, over plain facts, the engine's and the fake's; another file at its path makes the check due again, and one of a size it can't have is size-checked, which finds it Missing files (a size check counts a hard link while incomplete as not matching, and a file not there that some of was had or that was noted). What librqbit writes into a closed file goes aside (`parts.rs`) and into it at its grant. The actor's side of this gate is a few calls on `Trashed`: `grant` (it hands over the torrent's file sizes, librqbit's progress per file and the destination, `Granting`; the gate decides which files are complete, but for the pieces they share with others), `writable` (which files are open in librqbit for writing), `close_deleted` (off the actor: closes the files deleted by hand), `replaced`, `take` (a Move to Trash), `keep_parts_of`.

## Move and Rename (`moving.rs`, `actor/moving.rs`)

`moving.rs` and `actor/moving.rs`: a Move (#24, `lifecycle::moving`): a step on its torrent's lane until it's over; folders told by volume and inode, not spelling (into its own folder: refused as there already; into one inside it: refused); refused while any file it gets is missing on disk, whatever it's doing (ADR 0014: Check first), so it never moves without one; its plan refused on a clash (or a link on the way) unless the client chose, the torrent kept aside with its `.bitv` and taken out of librqbit, its files staged in the new destination (each renamed, or copied in chunks on a blocking task that reports progress and stops between chunks, and its folders flushed), the new destination and what's staged of each file written ahead in the record (a save that fails stops the move), then each placed, checked again just before (`RENAME_EXCL`, no link on the way, nothing new at its path), and only once all have landed, and that's written ahead in the record too (one that can't be takes them back, and the move goes back), the old removed; what Replace and Use existing get rid of goes to the Trash. One blocked there, failed (a file gone or replaced in the old destination as it goes too), cancelled by a Remove or Delete, stopped at a shutdown or cut short by a crash before that point always goes back: what was renamed goes back (its folders made again) and what was copied goes; a copy whose original was deleted by hand goes to the Trash instead, and so does one renamed whose old path the person took. Then size-checked and added back with its pieces, no full check (in full if a file at its path isn't the one librqbit had). As it starts, the Moves to Trash of the torrent leave the stack.

## Letting go (`actor/letgo.rs`)

`actor/letgo.rs`: rule 6, letting go of a file set Off with nothing at its path (a Move to Trash took it, or it was deleted or moved away by hand, #276). Which files are due is read each time, never stored (`Actor::off_gone`: Off, not at its path, librqbit has a piece wholly inside it); a size check finds them, and the torrent is let go of once it's free (in librqbit, Ready, its lane idle; a Move to Trash's own step counts as idle, so it lets go before it ends). The let-go is one go on the actor, so every command waits: the record's `letting_go` flag is set and the files' notes dropped in one save, the torrent is kept aside and taken out of librqbit, added back without those pieces (librqbit can't withdraw a piece it has), and the flag is cleared. A start that finds the flag checks the torrent in full (`actor::checks_at_start`); a failure once it's out checks it in full too. A check drops the note of an Off file that's gone, so rule 10 doesn't check it again at every start.

## Tests

The engine runs over generated sequences against a reference model (`engine/model_tests.rs`;
`PROPTEST_CASES` runs more), and its add tasks, held at gates, against generated commands and
restarts, downloading from a local seeder that has half of each torrent, so progress never goes
down across a restart (`engine/race_tests.rs`). The rest go through `tests/` against a real
session in a temp dir.
