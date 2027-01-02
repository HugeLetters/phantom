# How Phantom treats your files

Ten rules, settled with the user on 2026-12-03. The design behind them is
[ADR 0015](adr/0015-one-model-for-files.md). A fix that needs a rule not written here is a design
question for the user ([agent-workflow.md](agent-workflow.md), step 3c).

## The rules

1. **Phantom writes only into files it made, or that a Check found to be the torrent's.** It notes
   each such file (which file, its size, its modified time). Anything else at a torrent's path is
   yours. Phantom never writes into it, moves it or deletes it unless you tell it to.

2. **A Check sorts every piece of a file into three kinds:**
   - **matches:** the torrent's
   - **all zeros:** not downloaded yet, safe to download into
   - **any other bytes:** someone's data. The torrent stops at *Files don't match*, and nothing is
     written into that file.

   One exception: a file Phantom has no note of, where no piece matches and the rest is zeros (a
   blank disk image of yours), is *Files don't match*, so it's never downloaded into. An empty file
   (0 bytes) is still safe to download into.

   So a half-downloaded file you put back resumes, and a complete one seeds. A file edited in place
   stops at Files don't match. The cost: a half file from a client that fills unfinished space with
   junk instead of zeros stops at Files don't match too.

   A file of a size the torrent's can't have is *Files don't match* without a Check: longer than the
   torrent's file, or shorter than what Phantom had of it. Phantom doesn't guess whether a crash or
   you changed it, and nothing resumes into it by itself (#903). What it shares with a neighbour that doesn't
   match or is missing counts too: a file you cut short within it doesn't match either, and Replace names both (#1671). An
   edit within it that keeps the file's length, made after the torrent stopped and before you press Replace,
   isn't caught: Replace doesn't name that file and writes over those bytes, with no copy in the Trash. If
   Phantom restarts first, it finds the edit, and Replace names the file.

   **One kind of cut-short file can be written over** (#1532): one that starts with the torrent's bytes and
   ends, where you cut it, in bytes of your own. A Check reads the piece the new end cuts through as not
   downloaded yet, so Phantom downloads into the file: your bytes in that piece are written over, the file
   grows back to full size, and no copy goes to the Trash. Nothing asks first. It happens:
   - when you press Check, or Resume checks the torrent
   - when you set the file Normal again after Off, yourself or with ⌘Z
   - when you add the torrent again over the file
   - at any check, ⌘Z's after a Delete too, if Phantom never had any of the file (it didn't match from the
     start, say)

   Otherwise the torrent stays at Files don't match, and Replace sends the file to the Trash whole.

   **Resume looks for a change first.** At *Files don't match*, if a file that didn't match, or a
   missing one, changed since Phantom last read it and is now the torrent's full size, Resume checks
   the torrent instead of asking, and the Check decides as always. Nothing happens until you press
   Resume. A file Phantom hasn't read since it started has nothing to compare with, so Resume asks.
   The cost: a copy that gives the file its full size first and is still writing as you press is
   downloaded into, as after pressing Check.

   **Replace keeps every piece that still matches.** Before your file goes to the Trash, Phantom
   copies each of its pieces that still matches into the torrent's new file, and downloads only the
   rest:
   - **a line added at the end:** nothing is downloaded
   - **cut short:** only the tail is
   - **changed in the middle:** the pieces from the change on are

   A piece shared with another file is kept only if that file's part of it is right too. Your file
   always goes to the Trash whole, as you left it.

   Phantom writes a piece 16 KiB at a time, so a piece is other bytes only if every 16 KiB block of
   it holds a byte other than zero; one with a block of zeros, or past the file's end, is not
   downloaded yet. A piece that spans two files can't say whose bytes are whose:
   - **a file Phantom noted as the torrent's:** only its own part of each block counts, so it keeps
     downloading beside a neighbour that isn't downloaded yet
   - **a file it has no note of:** any file's bytes in a block count, so yours beside a neighbour that
     isn't downloaded yet, or is gone, are other bytes, and nothing is written into them (#858)
   - **a file that changed since Phantom noted it** (another file, or another size or modified time):
     a piece it shares that doesn't match is charged to it alone, and its neighbours read it as not
     downloaded yet, so a file that didn't change is never blamed for one that did (#912). A file you
     set Normal again from its stub (rule 6) counts as changed. With no note to compare, the reading
     above stays, whatever changed beside it: a file of yours that didn't match stays listed once you
     change its neighbour too, and Replace names both (#1914). The cost: a right copy you put back
     beside a neighbour changed in the piece they share is listed too, until a Check finds that piece
     right; Replace sends it to the Trash and keeps its matching pieces.

   The cost: a noted file edited in place while Phantom runs isn't caught by a Check until the next
   start, or a Resume of its paused torrent, compares it with its note (rule 10). An edit to a file
   that's still being downloaded can be missed there too (rule 10).

3. **When Phantom can't see or vouch for a file, it stops and says so:**
   - **Missing files:** a file it had is gone from its path.
   - **Files don't match:** what's there isn't its own, or is of a size its own can't have (rule 2).
   - **Destination unavailable:** the drive or folder is gone, or doesn't answer. A drive that stops
     answering without going away (a network volume whose server is paused, say) shows it after about
     10 s, as *Can't open the folder*; a shorter hang changes nothing you see, but at a start, which doesn't wait for a drive, its torrents show *Waiting for drive* meanwhile (#1267). Nothing is written to it
     meanwhile, and its torrents come back by themselves once it answers (#835). Pause waits at most 2 s for
     a write under way; one that still doesn't end keeps its drive unavailable until it does, and whatever
     moves, deletes or trashes the torrent's files waits for it first (#1116). A file Phantom can't look at
     (no permission to open its folder, a read error) isn't gone: the torrent shows this too, naming that
     folder, and goes on by itself once it can be opened (#1656).

   When one file is gone and another doesn't match, *Files don't match* wins: the pane shows both, and Replace handles both.
   A file of yours Phantom found in the torrent's place isn't one it had: if it goes, the torrent simply downloads its own.
   Neither is one of the torrent's that changed, once a Check finds it isn't the torrent's any more: it's
   yours from then on, whether or not a piece of it still matched (#1070).
   After a restart, a file that doesn't match is found again by the next Check; until then the
   torrent shows only what it can see without reading, such as a missing file.

   A halted torrent shows *which* files, and "—" instead of a percentage. A style is told "halted,
   no number, this status" and draws it its own way. In the Phantom style the bar is full, in the
   error colour. An Unchecked torrent isn't a problem, so its bar is empty.

4. **Resume is Check, then download.** On a halted or paused torrent, Resume checks it and downloads what's
   missing. At Files don't match, Resume asks: *"Some files aren't this torrent's. Replace
   your files with the torrent's? Yours go to the Trash."* That's the only way in. There's no menu
   item for it. It doesn't ask once a file changed since Phantom read it (rule 2): then it checks.

5. **A Check decides from what it reads now.** It remembers nothing per file from earlier checks.
   Cancelling a Check puts the torrent back as it was before, unless a file changed since Phantom
   noted it; then that file's pieces are checked again. If it was Unchecked before, it stays
   Unchecked, and Move is refused until a Check. For this the pieces from before the Check are held
   in memory (`before_check`): the Check replaces the saved ones, and notes hold none.

6. **Off means not downloaded.** (High and Low are Normal here and everywhere below: they only set which
   files download first.) Phantom never makes or writes a file at an Off file's path. Whenever
   the file there isn't the torrent's (it changed since Phantom noted it, it's gone, or it was never
   there), the torrent's file is a **stub** in Phantom's folder (`.phantom`, hidden, in the torrent's
   destination under its info hash, never in the torrent's own folder; on the same drive; named by the
   file's number in the torrent, so any drive holds the name and no two stubs clash):
   - **its part of a piece it shares with a Normal file** is downloaded into the stub, so the Normal
     file completes and seeds, and the torrent never stops for an Off file.
   - **a file that changed** is read first, piece by piece (only read, never written): Phantom keeps
     offering the pieces that still match, copied into the stub if it gets one, and stops offering
     only those that don't. One that still reads as the torrent's stays where it is, noted anew. A file
     whose time Phantom never learnt is read the same way if its drive doesn't answer as it's set Off.
     Files that changed together are let go of together, once each is read.
   - **a file that's gone:** Phantom stops offering its pieces. One it can't look at isn't gone: it stays as
     it was, and the torrent runs on (#1656).
   - **a part-downloaded file that's still the torrent's** gets no stub: its part of a shared piece,
     and what still arrives of it just after it's set Off (#1604), is kept in Phantom's own data until the
     file is set Normal again, or comes back from the Trash. Then Phantom writes those bytes into the
     file at once, even if the torrent is stopped, and downloads
     nothing again (#1640). Till they're in, a stopped torrent shows Paused, not Done, and a Remove
     waits for them: Done means every file it gets is whole on disk. If Phantom quits before they're in
     the file, the Remove isn't done: the torrent is still in the list at the next start (#1918).
     It writes only its own missing bytes, and only into the very file it noted, unchanged since. It doesn't write into one you
     edited, or that has another name too (a hard link), nor while the destination is away or the files
     are being checked or moved: the torrent stays Paused, or says what's wrong. If the write fails (a
     full disk, a file it may not write), the torrent shows the Error.

   Phantom stops offering pieces by taking the torrent out of librqbit and adding it back without
   them. Other commands on that torrent wait meanwhile. One that reads or moves its files (Delete,
   Move, Move to Trash, Rename, Replace, Resume, Check), or sets one Normal again (⌘Z of an Off too),
   also waits for the read of a file that changed,
   and goes on from what the read found: a Delete just after you put a big file back waits for its
   read. If a crash cuts this short, the torrent is added back fresh at the next start and checked. The
   Off file shows Off, with no error, and only what is kept.

   While a torrent's files move (Move to Trash, Delete, Move), Phantom puts off reading its other Off
   files until the move ends; the size check after the move reads them. A file a Move to Trash is
   taking counts as gone from the moment it's set Off, and is never read.

   A read doesn't vouch for a file written within half a second (`files::WRITE_LAG`, plus its file
   system's tick) before the read started: its time may be new with its bytes not all in. It's read
   again at the next pass (#961).

   **Known and accepted (the user, 30 December 2026, #1604):** on a drive that keeps file times only in
   steps (FAT32: 2 s), an edit made within a step of setting the file Off, that leaves its size as it was,
   can go unnoticed: Phantom tells a changed file by its size and time, and neither changed.

   Setting the file Normal again drops its stub and checks the torrent. A file missing is downloaded;
   one of yours there that changed is Files don't match, and Replace is offered (but for the cut-short file
   of rule 2).

7. **A Move decides file by file.** One that won't fit is refused before it copies anything. On a drive
   with no rename that never replaces (exFAT, FAT, some network drives) it needs twice the room of the
   files it moves, within the drive too, as does a Rename there: each is written twice, and the first
   copies stay till the end (#1932). File by file:
   - **the torrent's own file at the old place:** carried. One changed since Phantom noted it has its
     pieces checked again at the new place.
   - **a missing file:** nothing to carry. It stays missing at the new place.
   - **your own file at the old place:** left where it is
   - **a file already at the target:** the torrent's own is used as it is. Anything else brings the
     clash dialog, one file at a time: **Use Existing**, **Replace**, **Rename…** or **Cancel**.
     Nothing moves before the last answer. Rename… leaves the file there and puts the torrent's beside
     it under the new name; a name taken by then asks again about that file.

   Rename follows the same rule. The cost: a file missing only because a drive hiccuped stays
   behind at the old place.

8. **Nothing is erased.** Phantom only moves files to the Trash, and a Delete takes only the
   torrent's own files, its stubs among them. On a drive without a Trash, it refuses. There are two
   exceptions:
   - Phantom's folder holds only Phantom's own files: a Remove deletes the torrent's stubs, and
     setting a file Normal again or ⌘Z of its Move to Trash deletes its stub.
   - A torrent's folder (or a folder in it) left with nothing but Finder's `.DS_Store`, as a
     Delete or a Move leaves it, is removed, and that file is erased, not moved to the Trash
     (`trash::Folders`). A folder with anything else in it stays, a `._*` file too. A folder in it is the
     torrent's only on the way to one of its files: an empty folder of yours in there stays, and so
     does every folder it's in (#1448). So does one that a symbolic link leads to. The cost: Phantom doesn't
     keep which folders it made, so an empty folder of yours exactly where the torrent's goes counts as the torrent's.

9. **⌘Z undoes your last Remove, Delete, Move to Trash, Rename, priority change or setting, also after a restart.**
   The stack keeps the last 20. Running an undo is safe to repeat, file by file:
   - **in the Trash:** put back
   - **already at its path,** recognised as the torrent's own: left alone
   - **something else at its path:** that file stays in the Trash, and the undo says so. But for a
     Move to Trash: a file there that the torrent's note names (its own new download, rule 1) goes to
     the Trash first, and the old copy comes back. Nothing is erased (rule 8).

   The torrent is checked afterwards, except after a Remove's undo: it put nothing back from the
   Trash, and the torrent comes back as it was, by choice (GLOSSARY *Undo*).

   **A priority change** is an undo of its own, one per command. Its undo sets each file it changed
   back to the priority it had, as you would. It never sets a file back from Off over your own file at its
   path: then it's refused ("something changed since"), and nothing is set. While the torrent's
   destination is away Phantom can't see what's at the path, so the undo goes through; when the
   destination returns it checks what's there before using it (rule 10), and your file stays.

   **A crash in the middle of an action or an undo** drops, at the next start, the undo entries of
   the torrents it touched, and no others. Nothing of it is resumed or put back on the stack: what
   went back stays back, the rest stays in the Trash for Finder's Put Back, and a torrent a Delete
   took off the list is added again by hand. A `undo.json` that doesn't read whole is reset, and kept beside it as
   `undo.invalid.json`.

   An item emptied from the Trash stays gone, and the rest comes back. A folder whose path holds
   another folder now goes back file by file into it.

   **A torrent's undos are a chain, newest first:** each newer one is undone first and leaves the
   torrent as the older one expects it. Only a **Move of the whole torrent** and **Replace** drop the
   torrent's undos, all of them, as the command comes. A Rename, a Place of its files or a priority
   change drops nothing.

   **A Delete that fails partway** leaves its torrent listed, in Error (rule 10). Tried again, each
   Delete is undone on its own, newest first (#1032): the first ⌘Z puts back the files the second one
   moved, and the torrent is in Error again; the next puts back the rest, and it's as it was before. A
   crash while its undo runs leaves it listed, in Error: Phantom never finishes that Delete by itself. One exception, kept on purpose (#773): after a Delete tried again, a crash in the middle of the second one's undo has the next start put everything back, the first try's files too, and the torrent is whole.

   **⌘Z for single files moved to the Trash:**
   - **you set that file Normal again:** that's a priority change, undone first: the file is Off
     again, and Phantom's new download stays at its path (rule 6). The next ⌘Z sends the new download
     to the Trash and puts the old copy back (#1032)
   - **the torrent is moved, or replaced:** dropped. Renamed, or its files placed elsewhere: the
     newer undo goes first, so the files go back where they were. If that newer undo was refused,
     this one is refused too ("something changed since"), and the files stay in the Trash
   - **its priorities:** the undo restores the ones it remembered, also for a file the Move never
     moved; one that stays in the Trash keeps the priority it has. A priority change since is undone
     first
   - **more files trashed, or the torrent deleted:** undos run newest first
   - **still running:** ⌘Z waits for it to finish
   - **a crash while its files went:** dropped. Those that went stay in the Trash, set Off. Once each has
     gone, or was refused by the Trash, it's done, whatever Phantom still had to do: ⌘Z puts them back (#1502)
   - **the torrent's folder:** a Move to Trash never removes it, even with every file gone: the
     torrent stays listed, its files Off (a Delete tidies it, as the torrent goes). Setting a file
     Normal makes it again; you can delete it by hand. So ⌘Z has no folder to put back.

10. **Every start follows one rule, after a quit or a crash.** At start Phantom compares each file's
    size, modified time and identity with its note, without reading any bytes:
    - **a torrent with a file that differs** (edited, replaced or deleted while Phantom was off, or
      written after the last note when it crashed) gets a Check
    - **a torrent with a file of a size its own can't have** stops at Files don't match, with no
      Check (rule 2); a file that's gone is Missing files
    - **every other torrent** starts at once

    The cost: don't edit a file that's still being downloaded. Phantom is writing into it too, and can
    take an edit made in place for its own:
    - **after a quit, or a Pause and Resume:** it does. Nothing tells you, and the download goes on.
    - **after a crash:** it does if it had looked at the file since your edit, which it does every few
      seconds. Otherwise the torrent gets a Check.

    What you changed in a part not downloaded yet is then downloaded over, with no copy in the Trash. What
    you changed in a part Phantom already had usually stays: the torrent finishes and seeds with your edit
    in it, and shows *Files don't match* only at the next Check. In a small torrent the start mostly
    notices such an edit by itself, and checks (#1568).

    A drive or destination that comes back follows the same compare as a start. A torrent with a
    differing file gets a Check; the others resume at once.

    A check that ends while Phantom quits notes nothing, so a file it hadn't noted as the torrent's (one
    of yours beside the files an undone Delete puts back, say) stays yours until the next Check.

    Whenever Phantom adds a torrent back with its saved pieces, other than at a start (a cancelled
    Check, a Move, a Move to Trash, letting go of an Off file, a drive back, ⌘Z), the same compare
    runs first. A file that's still the one noted but changed since (edited in place) has only its
    pieces checked again: those that still match are kept, the rest are no longer offered, and the
    file is judged as a Check judges it (rule 2). Another file at its path still gets a Check. So does a
    file that changes again both times it's read for this: something is still writing it.

    So does a Resume of a paused torrent, or of one a seeding limit stopped (#1501): a file edited since its note, or that
    couldn't be noted as the torrent stopped (its drive didn't answer), has its pieces checked again before anything is
    written into it. Every other file stays as it is, unread.

    A note keeps a file as it was **before** the read it vouches for (a Check's, rule 6's, the re-check at
    an add-back), never as it was after. A file written while it was read differs from its note at the next
    compare, so a write that raced a read is seen at the next start (#961).

    Only two steps are crash-specific: a Move cut short is rolled back, or finished once every file
    is in place, and a Delete cut short is finished. A Move that needs a drive that's away waits for it: till
    then the torrent is used where it was, if that's there (#1157). Neither leaves anything to undo (rule 9). If it can't finish at start (its drive
    is away, or there's no Trash there), it fails like any failed Delete: *Error*, with what's left,
    and Delete again finishes it.

## What Phantom trusts

Phantom asks the operating system about a file: which file it is, its size, when it was modified, how
many names it has, and whether it's saved on the drive. It believes the answer, and doesn't read files
again or work around a system to make sure.

It asks the way each system means it to be asked. Where one tells by itself and another only when a
certain call is made, making that call is Phantom's part, and leaving it out is a fault of Phantom's. What
a system has no proper way to tell is its own limit.

So the rules hold as far as the system tells the truth. Where it doesn't, an edit can be missed, and then
written over or erased. Known cases:

- a file on a network drive that was changed on the server itself, or on Windows by another program too,
  while this computer still tells its old size and time (#1897)
- a file changed without a change of its size and modified time. A Move to another drive also asks when anything of an
  original last changed, unless a crash or a restart came in between
- a file with a second name on an SMB drive, where a Mac, or Windows with a Samba drive, doesn't say that it
  has one
- a new file on a Samba drive that was given the number of one just deleted there: on Windows such a drive
  says it's NTFS, which doesn't give a number twice

Phantom still does its own part: it asks before it writes, moves or deletes, and it acts on what it's told.

## What goes from today's model

- the "bar" (every piece that was had, plus one), `had_pieces`, and the bar's zero-piece rule
  (rule 2's exception stays: a piece of zeros that matches counts as zeros, or Phantom would download
  into your blank disk image)
- persistent `theirs` and `off_had`
- the let-go's step-by-step record and its resume at start
- undo progress written ahead, its resume after a crash, and the crash-only refusals (#722, #739)
- an undo cut short by a crash put back on the stack, and `undo.json` repaired entry by entry
  (#1032): a crash drops the entries of the torrents it touched, and a file that doesn't read is reset
- sending Phantom's new copy to the Trash before a Move to Trash undo (back since #1032, for a file
  the torrent's note names: rule 9)
- progress counting for halted torrents (#822's shared rule shrinks to running torrents)
- #633's "Check first" refusal of a Move or Rename with a file missing, and #517's "find it here"
- Replace in the menus and palette (it stays in the clash dialog and in Resume's ask)
- a Delete cut short by a crash left in Error for "Delete again", when it could have been finished

## What stays

- the notes (which files are the torrent's own), the gate's default deny, and the Trash-only rule
- the undo stack in `undo.json`, and ⌘Z for Move to Trash
- the clash dialog for a Move, and Move's write-ahead rollback
- `parts/` for Off and not-yet-granted files
- a held Delete stopping after the file in flight when ⌘Z comes

## What you lose

- a progress number on a halted torrent: "—" until a Check
- a Check at start for a torrent with a file changed since Phantom last saw it
- a half file from a client that doesn't leave zeros resumes only through Replace
- a file cut short by a crash stops at Files don't match too; Replace keeps what still matches
- a file missing only through a drive hiccup stays behind on a Move
