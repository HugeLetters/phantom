# One model for files: three kinds of piece, file-by-file Move, one rule at start

Status: accepted (2026-12-03). Amends [ADR 0014](0014-surprises-stop-check-decides.md) where marked below, and
[ADR 0008](0008-undo-is-inverse-commands-in-the-service.md) for undo after a crash.

## Context

From 2026-11-24 to 2026-12-03, 111 bugs were filed against Phantom's file handling. 15 put files at
risk, and a file put back or replaced by hand was in 14 of those. Most of the rest came from rules that
remember the past: which pieces a file once had (ADR 0014's "bar"), what an Off file had (`off_had`),
how far an undo or a let-go got before a crash. Each such memory has to be kept right across every
command, crash and restart, and each new case adds a rule. The person-facing model had grown to 36
rules (from a cost audit of the issues filed in that time).

The user settled ten rules instead ([How Phantom treats your files](../how-phantom-treats-your-files.md)).
This ADR records what changes in the design to match.

## Decision

**A Check judges each piece from what it reads now, with no memory:** a piece matches, is all zeros
(not downloaded yet, safe to download into), or holds other bytes. Any other bytes in a file stop the
torrent at Files don't match, and nothing is written into that file. A file with no note where no piece
matches and the rest is zeros is Files don't match too: zeros alone don't make a file the torrent's.
An empty file (0 bytes) is still the torrent's to download into, as today. *Replaces ADR 0014's "the bar is
the pieces that were had" and "a piece made of zero bytes alone isn't proof".*

**Pieces half-written (Q1, decided 2026-12-03; strict for unnoted files, decided for #858):** librqbit
writes a piece 16 KiB at a time, so a piece that doesn't match is other bytes only if every 16 KiB
block of it holds a non-zero byte; one with an all-zero block, or bytes past the file's end, is not
downloaded yet. For a file a note names, each file's own part of a block counts, so a neighbour that's
absent, empty or cut short leaves the piece not downloaded yet. For a file no note names, any file's
bytes in a block count: a BitTorrent v1 piece spanning two files can't say whose bytes are whose, and
the piece-wide reading let a neighbour's download write over a person's file (#858).

**A cancelled Check restores the state from before it.** If that was Unchecked, it stays Unchecked.
*Replaces ADR 0014's "Cancel check leaves it Unchecked".*

**A halted torrent has no progress number.** The GUI is told "halted, this status" and each theme
draws it. The shared counting rule (`lifecycle::counting`, #822) counts running torrents only.

**Resume at Files don't match asks "Download over them?"** Download Over Them leaves the menus and
the palette. It stays in the Move clash dialog. Amended (#974): once a file that didn't match, or a
missing one, changed since it was last read and is full size, Resume checks instead of asking.

**A Move or Rename decides file by file:** it carries the torrent's own files, carries nothing for a
missing one, leaves the person's, and asks through the clash dialog for anything at the target that
isn't the torrent's own. *Replaces ADR 0014's "No Move or Rename while any file the torrent gets is
missing" and the "Check first" refusal (#633), and #517's "find it here" exception.*

**The let-go stays, without memory.** When an Off file is found gone, the torrent leaves librqbit and
comes back without that file's pieces. Commands on that torrent wait until it's done. A record notes
"letting go" before it starts, and a start that finds the note adds the torrent back fresh and
Checks it. Nothing is written step by step. `off_had` goes: under the three kinds, a new copy
downloading into place is never confused with an old one. librqbit itself would keep offering a
deleted Off file's pieces and drop each peer that asked; the user chose not to offer what Phantom
can't serve, and not to change the fork.

**An Off file that isn't the torrent's has a stub (amended 2026-12-05, #912).** Whenever the file at an
Off file's path isn't the torrent's (changed since noted, gone, or never there), its torrent's file is
a stub in Phantom's folder (`<destination>/.phantom/<info hash>/`, hidden, never in the torrent's own
folder: one layout for any number of files, #1002): librqbit reads and writes the stub, so the Off file's part of a
piece it shares with a Normal file is downloaded there, and the person's file is never touched. A file
that changed is read piece by piece first: the pieces that still match stay offered (copied into the
stub), the rest are let go of; one that still reads as the torrent's stays where it is, noted anew. The
record keeps which files are stubbed (`stubs`), the only new stored data. *Amended 2026-12-11:* a stub is
`<destination>/.phantom/<info hash>/stubs/<file index>`, not the file's path inside Phantom's folder: two
such paths could clash where a drive treats names as one, or not fit it. A stub an earlier build made is
left where it is; its file's stub is missing where it's looked for now, which rule 10 checks at the start. Setting the file Normal again,
or ⌘Z of its Move to Trash, drops the stub; a Remove deletes the torrent's stubs. *Replaces the stub
made at the file's own path (#852).*

**A piece shared with a file that changed since noted is charged to that file (2026-12-05, #912).** A
Check that finds such a piece not matching marks it against the changed file alone; its neighbours
read it as not downloaded yet. With no note to compare, Q1's strict reading stays. Before, an Off
neighbour's edit made a Normal file that never changed Files don't match, and Replace trashed it.

**Undo survives restarts and is safe to repeat.** The stack stays in `undo.json`. An undo puts back
what's in the Trash, leaves what's already back (recognised by its note), and leaves in the Trash
anything whose path is now taken, saying so. An undo cut short by a crash isn't resumed: it stays on
the stack. A Delete cut short by a crash is finished at start, and its undo is on the stack.
*Amended by #1032: a crash in the middle of an action or an undo drops, at the next start, the
entries of the torrents it touched; nothing goes back on the stack.*
*Replaces ADR 0014's "an undo or Delete cut short leaves what happened, shown as Missing files or
Error", and ADR 0008's resumed undo.*

**⌘Z for Move to Trash stays, with fixed rules:** a Move or Rename of the torrent drops it.
*Amended by #1032: only a Move of the whole torrent and Replace drop it, with every other entry of
the torrent; a Rename's or a Place's undo runs first and puts the paths back, and if that one is
refused, this one is refused as changed.*
Priorities are restored for the files it puts back and for any the Move never moved (refused by the
Trash: with ⌘Z waiting for it and a crash dropping it, nothing else cuts it short; amended 2026-12-04); a file that stays in the Trash keeps the priority it has. Undos run newest first. ⌘Z waits for a Move to Trash still running. A crash
while its files go drops it; once each has gone, or was refused by the Trash, its undo stays (amended 2026-12-27, #1502). Setting the file Normal again doesn't drop it (amended 2026-12-04): the undo
goes file by file, so Phantom's new download at the file's path is something else there, and the old
copy stays in the Trash; a free path gets it back. *Replaces ADR 0014's "Undo after re-downloading a
trashed file is allowed" (Phantom's new copy to the Trash first).*
*Partly reversed by #1032 (Q3): setting the file Normal is a priority change on the stack, undone
first. Then the Move to Trash's undo finds, at the path, a file the torrent's note names (Phantom made
it, or a Check vouched for it): that file goes to the Trash first, closed as it goes, and the old copy
comes back. Rule 1 holds, as only a noted file moves; rule 8 holds, as it goes to the Trash. A file no
note names, the person's, still blocks, and the old copy stays in the Trash. Nothing new is stored, and
the new copy's trip to the Trash is no undo entry of its own: Finder's Put Back brings it back.*

**Every start follows one rule.** Each file's note gains its modified time, saved with what the
torrent has. At start, a torrent with a file whose size, modified time or identity differs from its
note gets a Check. Every other torrent starts without one, also one with an edit Phantom noted as its
own write (Consequences, #1568). Only a Move (rolled back) and a Delete (finished) are crash-specific.

**Unchanged from ADR 0014:** surprises stop in a named state, only the person's Check or Resume
gets a gone file from nothing, the gate denies by default, nothing is erased, Move's write-ahead
rollback, and `parts/` for Off and not-yet-granted files.

## Consequences

- A half-downloaded file put back resumes, where it didn't match before.
- A file edited in place stops at Files don't match. Resume offers to download over it.
- A file of the person's that is entirely zeros (a blank disk image) at a torrent's path stays
  Files don't match, as today.
- A half file from a client that fills unfinished space with junk stops at Files don't match.
- A noted file edited in place while Phantom runs, in a piece shared with a neighbour not downloaded
  yet, isn't caught by a Check; the next start's compare with its note checks it (rule 10), unless the
  file was still being downloaded (next).
- An edit in place to a file still being downloaded can be missed (corrected 2026-12-27, #1568). Phantom
  writes into that file too, so it notes the edit as its own: at a quit or a Pause, and before a
  crash if it looked at the file after the edit (it looks every 5 s, and when the folder changes). The next
  start, or a Resume, then has nothing to compare. The download goes over an edit of a part not downloaded
  yet. An edit of a part it had stays, offered to peers, until a Check; a start finds it only if it's
  in the few pieces librqbit samples. Accepted: telling the two kinds of write apart needs a new rule
  and stored state.
- A complete file Phantom has no note of, next to a neighbour in the same piece that isn't downloaded
  yet or is gone, stops at Files don't match when its bytes fill every block of that piece.
- A file missing only through a drive hiccup stays behind on a Move.
- A crash mid-download Checks only the torrents written after their last note. Untouched torrents
  start at once, after a quit or a crash.
- **Stored data:** the record gains a modified time per file and, for the stub, which files are stubbed,
  and loses `had_pieces`, `theirs` and `off_had`. The let-go's record becomes one flag. Under the no-migration rule, records an older build
  wrote may not load; nothing reads the old format.

**What it removes:** the bar and the bar's zero-piece and hard-link rules, `had_pieces`, persistent
`theirs`, `off_had`, the let-go's and undo's write-ahead and their resumption at start, the crash-only
undo refusals (#722, #739), Download Over Them in the menus, #633's refusal and #517's exception, and
counting for halted torrents. Four progress-count cases still failing in #773 go with it.

Two things that look like the bar stay:
- **A piece of zeros that matches still counts as zeros:** else a blank or sparse file of the person's
  with no note would read as the torrent's and be downloaded into.
- **`before_check`, now the pieces held in memory for Cancel check:** the Check replaces the saved
  pieces and notes hold none, so without it the state from before couldn't be restored.

## Considered options

Each was decided on the desk with the user:
- **Repair an edited file silently (1′):** an edit is the person's data; Phantom stops and asks instead.
- **Undo only while Phantom runs (A):** the user wants ⌘Z after a restart; dropping only the resumption gets most of the saving.
- **No ⌘Z for Move to Trash (B):** with the let-go, crash and resumption simplified, its six rules are cheap.
- **A frozen last progress number:** it's wrong in exactly the cases these statuses describe.
- **A Check after every crash:** the start rule covers crashes and edits while away alike, and checks less.
- **No let-go (5):** librqbit keeps offering a deleted Off file's pieces; the user won't offer what can't be served.
- **A cancelled Check always leaving Unchecked:** throws away a state that was known before the Check.
- **Zeros always safe to download into (Z2):** would write into a blank disk image of the person's.

## Plan

Each step is a seam change, sketched on the desk before code:
1. the three kinds of piece in the gate and the Check; the bar, `had_pieces` and `theirs` go
2. the start rule: modified time in the note, a Check only for what changed
3. the let-go without memory, with commands waiting and the crash reset; `off_had` goes
4. undo: safe to repeat, no resumption; ⌘Z for Move to Trash with its rules
5. Move and Rename file by file; #633's refusal goes, and #517 closes
6. cancelled Check restores the state from before it; halted torrents show no number; Resume asks
   at Files don't match
7. revisit the 2026-12-02/03 fixes (#759, #795/#814, #819, #827, #769, #790) and remove the rules
   these make unneeded
