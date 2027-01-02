# Phantom

A BitTorrent client for macOS. These are the words the app uses for what it shows and does;
code, docs and issues use the same words.

This file holds the words more than one domain uses. A word only one domain uses is in that
domain's glossary, next to its code; read this one and the glossary of the domain you touch.

## Domains

- [GUI](gui/GLOSSARY.md): how the app looks (styles, themes, the App icon) and its Notices
- [Service](service/GLOSSARY.md): how the service runs a torrent: Wants, Phase, Step, Observation

`client/`, `cli/`, `lifecycle/`, `undo/`, `settings_changes/` and `proto/` have no words of their own: `client/` and `cli/` use the
words below, and `lifecycle/`, `undo/`, `settings_changes/` and `proto/` carry the service's.

## Running from source

**Build folder**:
Cargo's target directory (`target/`, a `CARGO_TARGET_DIR`) and everything under it, known by the
`CACHEDIR.TAG` Cargo writes at its root. A Phantom program run from there refuses to start, exit 2,
without `PHANTOM_DATA_DIR`: the person's own data is never opened by a build under test.
_Avoid_: dev build, debug build (a release build in `target/` is one too)

## Torrents

**Torrent**:
One thing in Phantom's list: a set of files shared over BitTorrent, which Phantom downloads and
then seeds. It's a torrent from the moment it's added, even before its info arrives.
"Downloading" is fine for the process.
_Avoid_: download (as a noun for the item), transfer, item, pending add

**Info**:
A torrent's description of its files: their names, sizes and how to verify them. A magnet link
doesn't contain it, so Phantom first fetches it from peers.
_Avoid_: metadata, metainfo

**Peer**:
Another BitTorrent client sharing the same torrent; Phantom downloads pieces from peers and
uploads to them.
_Avoid_: node, seed (as a noun for any peer)

**Reachable**:
Whether peers on the internet can connect to Phantom, not only Phantom to them. A connection in from
one proves it. An hour with peers, a likely cause and none in makes Phantom **hard to reach** (#9). Otherwise
it isn't known.
_Avoid_: online, connectable, port open

**Tracker**:
A server that tells Phantom which peers have a torrent. Optional: without one, peers are found
through DHT, just more slowly. A magnet link can name trackers (`tr=`).

**Status**:
What a torrent is doing right now; exactly one of **Fetching info**, **Checking** (verifying
files already on disk), **Unchecked** (a check Phantom started was cancelled), **Downloading**, **Seeding**, **Paused** (incomplete), **Done**
(complete and paused, or stopped at a seeding limit), **Missing files** (files it had downloaded, or that Phantom made
or checked, are gone from disk, also when its destination comes back without them; resuming downloads them again; once a file is at each missing one's path, a check reads them: the torrent's own run again, and any other makes it **Files don't match**, as after a restart; never a file a check found isn't the torrent's: that's the person's, and once it's gone the torrent downloads its own), **Files don't match** (files at its paths aren't its own), **Destination unavailable** (its destination can't be reached, e.g. the
drive isn't connected, or hasn't answered for about 10 s, or a folder of its own can't be opened), **Waiting for drive** (as the service starts, its destination's drive hasn't answered yet: kept away from its files as at Destination unavailable, and neither a problem nor a number, "—" for its progress; once the drive answers it goes on as it was, with no check; one silent for about 10 s becomes Destination unavailable), **Moving** (its files are being moved to a new destination) or **Error**.
A torrent whose Delete is under way isn't listed: it has no status. While an undo has been putting
a torrent's files back for half a second, the app shows **Restoring** instead (#468): the app's
word, which it times, not a status the service lists.
_Avoid_: state, resolving, initializing, live

**Unchecked**:
A torrent whose check was cancelled; its status is **Unchecked**. Halted, with nothing known
of what's on disk (so "—" for its progress), and never Ready on its own: only Check, Resume, or its
destination coming back after it was unavailable, checks it again. Pause is remembered (it stays
Unchecked), a priority is held until the next check, and it stays so across a restart, and
through a Delete that moved only some of its files (no progress shown there either). Move and Rename are
refused, as they are during a check that came from Unchecked (rule 5, #843).
_Avoid_: cancelled, unverified

**Halted**:
A torrent Phantom halted on a problem it needs you for; it shows — and waits. One at **Unchecked**, **Missing files**, **Files don't match**, **Destination unavailable** or
**Error** (or moved or deleted from Unchecked) shows "—" for its progress and every file's, never a
number (ADR 0015, rule 3). A style is told it's halted and why (`proto::Halted`), and draws its bar
its own way: Phantom's is empty at Unchecked and at **Waiting for drive** (which waits for no one, so isn't halted on a problem), full in the error colour at the rest. In the Files list
under Files don't match or Missing files, the files not at fault show an empty bar, so only those marked "Doesn't match" or "Missing" are red. Sorted by
progress, below 0%. Not **Paused** or **Done**, which keep their number.
_Avoid_: stopped (that's Paused or Done), no progress, unknown, 0%

**Files don't match**:
A torrent halted because a file at one of its paths isn't its own: Phantom never made it there, and
the check that read it found other bytes in it, or, with no note naming it, zeros alone and no piece
that matches (a piece made of zero bytes alone proves nothing, as any file of zeros holds it; ADR
0015), or it's another file's too (a hard link) while the torrent hasn't all of it. Nothing writes into such a file; only an empty file with nothing known of it is downloaded
into. Its Status reads **Files don't match** while any file doesn't, else **Missing files** for
those gone; the details pane marks each file "Doesn't match" or "Missing". No notice is told, then
or at a launch: the row and the pane say it. **Check** checks it again, **Replace** puts
the torrent's own in their place, **Reveal in Finder** shows them, and **Resume** asks to Replace;
once one of those files, or a missing one, changed since it was last read and is its full size, it
checks instead. **Delete** moves to the Trash only
the files that are the torrent's, and leaves the others where they are; so does **Move to…**, or
**Rename…**, which takes only the torrent's own: the person's stay where they are, and at the new place
they're **Missing files**, which **Resume** checks and downloads. An add over files that don't match,
and a Move's Use existing of files it then finds too little of, end here too.
_Avoid_: mismatch, conflict, corrupt, foreign files

**Size**:
The total size of the files you're getting from a torrent, leaving out files whose priority is
Off.
_Avoid_: wanted size, selected size

**Full size**:
The total size of all of a torrent's files, whatever their priority.

**Needs**:
What the files a torrent is getting still have to take on its disk: their length, less what's
already allocated to them (a preallocated file needs nothing more). Only while it's wanted running
and its destination can be reached; a check never changes it. A disk's torrents' needs together
are compared with what's free on it: more, and the disk is short, and every torrent that still
needs space on it is warned of in its row (a ⚠, with the disk's whole picture on hover; a torrent
that alone needs more than is free says that of itself instead). A warning, never a block; nothing
is short while what's free is unknown.
_Avoid_: required space, remaining (as a noun)

**Destination**:
The folder a torrent's files go into. A torrent is a file or a folder, as its info says (a `length`, or a list of
`files`), however many files it has: a folder may hold only one. One that is a folder gets its own there,
named after it; one that is a file goes straight in.
_Avoid_: location, output folder, save path, download dir

**Path** (of a torrent or a file):
Where it is on disk: a torrent's own folder inside its destination (the file itself for a torrent that
is a file), what the details pane's header shows; a file's, its place in that folder. The row menu's and the
palette's Copy ▸ Path copies it; the destination is the folder it's in, and is only worded as such.
_Avoid_: location (for the person's words: it's `TorrentInfo::location` in the code)

**Default destination**:
The destination of every add, set in the settings. Without one, every add asks for a destination
first.

**Seeding limit**:
When a finished torrent stops seeding by itself: at a share ratio (what it uploaded ÷ its Size)
or after a time seeding, whichever comes first; set for all torrents. It's then Done, saying
which. Each counts from the add, and again from a Resume after a limit, so it seeds another
round; a Resume after a Pause goes on with the round.
_Avoid_: share limit, seed goal

## Files

**File**:
One of the files inside a torrent.

**Priority**:
Whether a file is downloaded, and in what order among its torrent's: **High**, **Normal**, **Low** or
**Off**. High files download first and Low ones last, by name within each, and a piece two files share
goes with the first of them. It's an order, not a wait: a peer with none of the first files gives of
the next. It orders the files of one torrent, never one torrent against another. In all else High and
Low count as Normal, and "set Normal" in these docs means any of the three. A file set to Off isn't
downloaded, and nothing is ever made at its path. One set Off whose bytes aren't at its path (deleted
or moved away by hand, or in the Trash) shows none of it, and nothing of it is offered to peers; one
changed since Phantom noted it shows only the pieces of it that still match. Either way its part of a
piece it shares with a file set Normal goes into its **stub**. Set Normal again, its stub goes: one
not at its path is downloaded from nothing (not Missing files, which is for a file it gets that
vanished), and one of the person's there is checked, Files don't match.
_Avoid_: wanted, skipped, selected, included

**Phantom's folder**:
A hidden folder, `.phantom`, for Phantom's own files beside a torrent's, on the same drive: in the
torrent's destination, under its info hash (`<destination>/.phantom/<info hash>/`), whatever the number
of its files; never inside the torrent's own folder. A Move carries it to the new destination, a Delete
takes the torrent's to the Trash, a Remove deletes them, and it's removed once empty. It's never "a
file of yours", and no torrent may name it.
_Avoid_: hidden folder, cache, temp folder

**Stub**:
A file set Off whose own file isn't the torrent's (changed since Phantom noted it, gone, or never
there) has its torrent's file in Phantom's folder instead, named by its number in the torrent
(`stubs/<index>`), so any drive holds it and no two clash: the stub. It
holds only what the torrent needs of that file: its part of a piece it shares with a file set Normal
(downloaded into it), and the pieces of the person's file that still matched as it was made (copied,
the rest a hole). It's the torrent's own, noted as any: a Move carries it and a Delete takes it. The
person's file at the file's path is never touched (rule 6).
_Avoid_: placeholder, part file, sliver file

**Placed file**:
A torrent's file that Move to Folder… or Rename… put somewhere else inside the torrent's own folder
(#358). Phantom reads, writes, checks and lists it there, and peers still see the torrent's own layout.
Its place is relative to the torrent's own folder, so a Move or Rename of the torrent carries it along.
Its stub, if it has one, stays where it was in Phantom's folder.
_Avoid_: renamed file, mapped file
**Move to Trash**:
Set the chosen files of a torrent that are on disk to Off, then move them to the Trash (⌘⌫ with
the file list focused, or in the file menu, which offers it while a chosen file is on disk). Off
comes first, so the torrent never misses a file it gets; a chosen file that isn't on disk is left as
it is, nothing else moves, and nothing is ever erased. Files that couldn't move are still where they were,
Off all the same, and said so (on a drive with no Trash, as Delete has it, none move). A file that went is forgotten at once: nothing of it is read from
the Trash or offered to peers. It can be undone, as a Remove or a Delete is: one step of Undo per
Move to Trash, which puts back what's still in the Trash and each file's priority as it was, then
checks the torrent.
_Avoid_: delete (a file), discard

**Move to Folder…**:
Put the chosen files of a torrent that is a folder into a folder inside its own, each under its
name (the file menu and the palette; `phantom move-files`). It asks in Phantom's own folder browser:
it opens in the torrent's own folder, shows the folders in the one it's in (the torrent's, and the
real folders on disk inside its folder: no symlinks, nothing on another volume, #1331; a click goes in,
the path bar goes back), and Move moves into the folder it's in, with **New Folder…** for one inside it (made as
the files go there): files never leave the torrent's folder this way.
Done as a **Rename…** of the torrent is (rule 7): its own files are renamed, never copied, and it
keeps what it had, without a check; it's **Moving** meanwhile. A missing file stays missing at its
new path, the person's stays where it is, and the torrent's own already there (moved in Finder) is
used as it is. Another of its files at a new path, or a folder on the way to one, now or once
moved (a swap, a chain), refuses it before anything is sent, said under Move; anything else at a
new path brings the **clash dialog**, about each such file in turn: Use existing, Replace, Rename… or
Cancel, which moves nothing, not even files that didn't clash. The Place is sent again with the
**clash answer** once the last file is answered. A placed file shows its new path in the Files list, and its info's on hover ("Original:
Season 1/e01.mkv"). One step of Undo, which puts them back, asking nothing (anything at an old path
refuses it).
_Avoid_: organize, relocate (a file)

## The app

**Service**:
Phantom's background process that runs the torrents. It keeps going when the window closes and
stops shortly after the last client quits.
_Avoid_: daemon, engine, backend

**Client**:
Something that shows and controls the service's torrents: the Phantom app or the `phantom`
command.

**Connection**:
A client's way to the service, as `client::connection` reaches it: connecting, replacing a
service of another build or one that's stopping, starting one, and losing it (`Lost`, with why).
The app's connection thread runs it for as long as the app does.
_Avoid_: link (a link is what Add takes: a magnet link or a .torrent URL)

## Actions

**Add**:
Put a torrent into Phantom's list, from a magnet link, a .torrent file or a .torrent URL. Adding
is always "add", whatever the source: a link, a file or a drop. It starts at once, or with the setting
**Start new torrents** off (or `phantom add --paused`) waits as **Paused**, a magnet once its info is in:
its files are listed, those already at its paths are checked, and nothing of it is made on disk until
**Resume**. The service decides, so every client's adds do the same; a torrent already in the list, or
one an Undo brings back, isn't a new one.

**Add file…**:
Pick a .torrent file and add it (⇧⌘A).
_Avoid_: Open… (for adding)

**Open**:
Open a torrent's content: its file in its default app, or its folder in Finder for a torrent of
several files (⌘O, Return, a double-click). Offered while that file or folder is on disk. Open acts on every
selected torrent, or file in the Files list, that's on disk, one by one; the others are skipped.
On the Mac and Linux, a video the torrent hasn't all of yet plays as it downloads (its default app **streams** it,
#126), where that app is IINA (the Mac) or declares the `http` scheme (VLC and mpv do); a paused torrent stays paused, so what it has plays.
_Avoid_: open (for adding a .torrent file)

**Reveal in Finder**:
Show a torrent's content in Finder, selected in its folder (⇧⌘O). Reveal acts on every selected
torrent or file, in one call, so Finder shows those in one folder in one window. Where a torrent's
own file or folder isn't on disk (any torrent with nothing on disk), it opens the torrent's
**destination** folder instead, where the files will go; with the destination gone too (a drive not
connected) that torrent is skipped, and with all skipped Reveal isn't offered. At Missing files it's
offered by the same rule, though Open isn't (#611). In the Files list a file that isn't on disk
shows its folder, else what the torrent's Reveal shows.
_Avoid_: show, locate

**Remove**:
Take a torrent off the list, keeping any files it downloaded; its stubs, Phantom's own, are deleted.
_Avoid_: cancel

**Check**:
Verify a torrent's files on disk against its info, keeping what's valid. A torrent that was
running downloads whatever is missing; a paused or done one stays so.
_Avoid_: recheck, verify, force recheck

**Clash answer** (#1332):
What a clash dialog sends with the command it asked about (`proto::Answered`): a choice for the
rest (Use existing, Replace, or Rename: each such file goes beside what's there under its name
numbered, ` (2)`), per-file choices by the torrent's file index that override it (Use existing,
Replace, or Rename under a given name in the same folder), and the files it was shown. The same for a
Move, a Rename and a Place; a file renamed so is placed on the way, its path in the record's map.

**Replace**:
One word for what a clash asks, and the only one: in a Move's or a Rename's clash dialog, and for a torrent whose **Files don't match** (no menu or palette item: the clash dialog asks it, and so does Resume). Its tooltip in a clash dialog (a Move's, a Rename's, a file's Place): "The file there goes to the Trash, and the torrent's own takes its place". For a torrent whose **Files don't match** (its question, for each of those files in turn: "Replace your poster.jpg with the torrent's? Yours goes to the Trash.", with **Keep yours** beside it, which leaves the file and sets it Off; the service names the files in the refusal, `AsksFirst { yours }`, and the Replace names them back: one that stopped matching since brings the question back, about that one, the answers given kept): each
file at its paths that isn't its own goes to the Trash (nothing is erased; Finder's Put Back brings it
back), an empty one is made in its place for the torrent, and the torrent is checked: wanted running,
it downloads them from nothing; paused, it stays paused. Refused, saying its files match, anywhere
else; and refused whole, naming it ("Used by …"), when one of those files is another torrent's own in
the list (its note names it): moving it to the Trash would take it from that one. Not undone by ⌘Z.
One that couldn't go to the Trash stays, and is named.
_Avoid_: overwrite, download over them, force download

**Cancel check**:
Stop a check that's running (in the row menu, only while the torrent is Checking). Its work is
lost, and the torrent is as it was before (rule 5): the person's Check or Resume (or a gone file set Normal again, rule 6) of a torrent Ready puts it back with the
pieces it had (kept in memory only), and one of Missing files, Files don't match or Error puts that back. Any other check
(one Phantom started: a new torrent's first, a destination back, a Move's end, Replace) leaves it **Unchecked** until it's checked again.
_Avoid_: stop, abort, pause (Pause only changes what's wanted)

**Delete**:
Remove a torrent and move the files it downloaded to the Trash, so they can still be put back.
Nothing else in its destination moves, and nothing is ever erased. The torrent leaves the list at
once, and its files go to the Trash meanwhile. On a drive with no Trash nothing moves, the Delete
is refused, and the torrent comes back. On Linux a drive has no Trash too when the only trash
Phantom may use for it is the home trash on another drive: going there would copy the files and
then delete them, and nothing is moved across drives; if only some could go, it comes back halted, with an error
naming what's left, and Delete can be tried again, or the torrent removed; nothing else, as
resuming or checking it would make the trashed files again. It
stays so after a restart, and while its drive is away. A Delete under way when Phantom stops is
finished first; one cut short by a crash is finished at the next start, with nothing to undo. Of a torrent whose files
don't match, only the files that are its own go; the others stay where they are.

**Undo**:
Take back the newest change: a Remove, Delete, Move to Trash, Rename, Move to Folder… or priority change, or a **Settings change**, whoever
made it, in the order the app learned of them, its own as it makes them (⌘Z and Edit ▸ Undo, in the main window or in
Settings; Edit ▸ Undo names it: "Undo Remove", "Undo Priority Change", "Undo Port Change": never a torrent's name, the notice of the action has it). `phantom undo` takes
the last of them, `phantom settings undo` the newest change of a service
setting; the Undo in the notice of an action takes that action while it's the last of them (⌘Z
shows beside it while ⌘Z would take it too). A
setting's undo opens Settings at it (see **Settings change**); an action's undo brings it back in
the list, whichever window is in front. Of a Remove, Delete or Move to Trash, whether it's done or
still running: Undo never waits. One still running stops after the file in flight, and what it moved goes back; one that
hasn't started is dropped. Either way the list shows it undone at once: a torrent is back in its
old place and status, and starts once its files are back; meanwhile its commands are off (greyed
in menus, not in the palette, refused by `phantom`), and they work as soon as it's back, even
while the undo still puts back another torrent of the same selection. Of a Move to Trash: the files come back from the
Trash to where they were (those still there: one emptied from the Trash stays Off) and each file
asked about has the priority it had, then the torrent is checked. Of a Remove or Delete: the torrent comes back as
it was, with its id, its destination, its priorities and what it had downloaded, and a Delete's
files come back from the Trash to where they were; of a selection's, every torrent in it, each on
its own. A Delete that failed partway undoes what it moved; tried again, each Delete is undone on its
own, newest first: the first ⌘Z leaves the torrent in Error, as the Delete before it did, the last
one whole. Every undo goes item by item: one in the Trash is put back, one already at
its path (put back by hand) is left alone, and one whose path holds something
else stays in the Trash, as does one emptied from it, and the
undo says so; but of a Move to Trash, a file at the path that the torrent's note names (Phantom's own
new download there, or one a Check vouched for) goes to the Trash first, and the old copy comes back; a folder whose path holds another folder goes back into it file by file. Then the
torrent is checked (a Remove's isn't, as nothing was put back). A crash in the middle of an action or
an undo leaves nothing of them to undo: at the next start the entries of the torrents it touched
are gone, and no others (a Move to Trash is over, for this, once each of its files is in the Trash or was refused by it). Of a Rename: it's renamed back from whatever name it has, as a Rename is (never
over something at its old name, nor while it's Unchecked: "Check
first". A file of it that's missing is nothing to carry, not a refusal). Of a priority change (one
command, a selection's files together): each file it changed gets the priority it had, as the command
sets it, but never Normal over the person's file at its path ("something changed since"); one that
changed nothing isn't on the stack. A torrent's undos are a
chain, newest first: each finds the torrent as the newer ones' undos left it. Only a Move of the whole
torrent and Replace end it: as either comes, every undo of the torrent is dropped ("Something changed since"),
and a Move cancelled later brings none back. The last
20 of them can be undone, last first; Pause, Resume, Add
and Check aren't undone, and there's no redo. Refused, with why, when
it can't be done now (nothing of it is in the Trash any more, the drive isn't connected, the torrent
was added again); a refused undo is gone, the next one is under it.
_Avoid_: revert, restore, put back (for the action)

**Settings change**:
A change of one setting that took effect: Return in a field, a switch, a folder, an App icon, a
style setting (of the current theme, or of a saved theme in its sheet: "Accent color (Dark) of
Evening undone", its undo opening the sheet again), or an Apply, a save, a replace or a delete of a
saved theme (Edit ▸ Undo "Undo Apply Evening", and the status bar "Apply Evening undone"),
from the app or from `phantom settings`. ⌘Z (and Edit ▸ Undo, which names it: "Undo
Port Change") takes back the newest, whoever made it, when it's the newest change of all (see
**Undo**), in Settings or in the main window: its setting goes back to what it was, Settings opens
(if it was closed) in front, at its tab with its control focused, and the status bar says what it went back to
("Port undone" in the line and "40001 → 40000" in the list; the CLI prints "Port is back to 40000", "Light Tone is back to Dark" for a style setting split by Appearance, "Port is back to automatic (now 51413)" for a port the service picks). `phantom settings undo`
takes back the newest of a service setting. While a field is being edited, ⌘Z is the field's
own. The last 20, in memory only (the app's go when it quits, the service's when it stops), no
redo; one that fails opens nothing and the status bar says why. It stays the newest, with **Try again** in
the app's notice (and ⌘Z, or `phantom settings undo`, does the same), unless it can never be done:
nothing left to undo, or the torrents didn't start again once the setting was back. The app's 20 are its own and the service's changes together: a
service change pushed out of the app's 20 by app changes is still the service's, which `phantom
settings undo` takes. A default folder that can't be reached any more goes back all the same.

**Move to…**:
Change the destination of the selected torrents (the row menu's **Move to ▸**, or `phantom move`), downloading or after: its
files go into the new folder, renamed on the same drive or copied to another, then the originals
go; it keeps what it had, without a full check, its id and its row. Refused while it's Unchecked ("Its
files haven't been checked: Check first", as nothing says which files are its own) or during a check from
Unchecked ("Its files are being checked: Try again once it's done"). A file of it that's missing
is nothing to carry: it stays missing at the new place, and never refuses the Move. It's **Moving** meanwhile,
with how much is copied. Where files of the torrent's are already, it asks first: **Use existing**
(they're kept and checked; the torrent's own copies of them go to the Trash), **Replace** (those go
to the Trash and the torrent's take their place; other files there stay), **Cancel**; each
path it shows also has a **Reveal in Finder** icon button for that file. A folder is the folder on disk, however it's spelled: into the one it's in already,
nothing moves, and it says so. One that fails (the disk is full, a drive goes, something put where
a file goes while it copied, a file of it deleted or replaced by hand where it was) is back where it
was, always, with nothing left of what was copied, and says why; a file of it deleted by hand
meanwhile stays deleted (what was copied of it goes to the Trash), and the torrent is Missing files.
A drive that leaves while it moves leaves it **Destination unavailable**, checked once it's back. A torrent whose **Files don't match** (or whose last
check found a file not its own) takes only its own files: the person's stay where they are, and the
torrent is Missing files at the new place. A Remove or Delete meanwhile cancels it first; Pause
and Resume, and a priority, apply once it's moved. With files of the torrent in the Trash for an
undo it moves all the same: those Moves to Trash can't be undone any more (their undo would put
the files back in the old folder), and the files stay in the Trash. Quitting puts back a move
under way; a restart for new settings waits for it. It isn't undone. **Move to ▸** offers the
default folder, then the last 5 folders torrents were moved to (newest first, kept in `gui.json`; a
folder counts once a Move into it is sent, so one cancelled in its clash dialog doesn't),
then **Other…**, macOS's folder picker; it opens on a click, Return, or the pointer resting on it
a moment, and closes when the pointer goes to another item. The palette lists the same as "Move
to Films", beside Move to….

Of several torrents it's one folder for all, each torrent in it as it would be on its own. It's
offered when at least one selected torrent can move; those that can't are skipped, and the notice
says how many moved and lists each that didn't, with why. The moves run **one after another**, in the
list's order, and a torrent waiting its turn is **Waiting to move**: its Move is refused, **Cancel
move** takes it out of the queue (a Remove or a Delete does too); meanwhile it runs as before, and
what's asked of it (Pause, a priority) is done at once. Quitting puts back only the move under way:
those not started don't happen; a restart for new settings waits only for the move under way, and
the others still wait. Each clashing file is asked about before anything moves, one dialog after
another, the torrents in the list's order ("· 3 of 18" counts the files of all of them): Use existing,
Replace, Rename… (the default: it only opens a name field) or Cancel, which skips the whole torrent,
whatever was answered for its files, with **Apply to the remaining N** giving the answer to every file
left, of every torrent, and **Show all N** unfolding a list of the files with the answers so far. A Move started
while another is asked about (its folder picker, its clash check or its dialogs) waits its turn:
Moves are asked about one at a time, first in, first out. Another overlay (a menu, the palette, the
notices popover) opening over the dialog only hides it: the Move waits with the answers given so
far, and the dialog is back once that overlay closes. A dialog whose answer comes closes the
popover, a menu or the palette (a Move's question beats what's open to look at), and waits only
behind another question (the dialog of an Open of many). Only Cancel (or Escape) cancels. Rename… puts the
file beside the one there under a name typed in the dialog (a Rename's rules), which opens with the file's
own numbered (`name (2)`, `(3)`… before the extension); the files it's applied to are numbered by the
service. A name something is at by then asks again about that file alone, the answers already given kept.
A clash with another listed torrent's files offers only **Show in list**, Cancel and Rename…,
and says where it keeps its files ("Album can't go into Films", "Another torrent in the list keeps its files there:" and the path); Rename… there moves the whole torrent in under another name (a free one offered, `Request::FreeName`), checked again before anything is sent (#1019: `Request::Clashes` with the `names` given); Show in list skips this torrent, as Cancel does, and selects that one in the list; that torrent can be an earlier torrent of the same selection with the same paths; an answer
given to the rest passes over those, which are still asked about. An answer holds for the
files the dialog showed, as they were: a torrent whose new folder changed by its turn (a file put
there, an earlier move's files at its paths) isn't moved, and the notice lists it: "Its new folder
changed while it waited", with the path. A file another torrent in the list has (where it is, or
where its Move takes it) is never replaced nor used by another's Move, whatever the answer, even
one taken over unchanged: that torrent isn't moved, and the notice says "Another torrent has its
files there", with the path; only a new name moves it there. What Use existing keeps must still be as the dialog showed once the
rest is copied, or the Move goes back.
_Avoid_: relocate, change folder, set location

**Rename…**:
Give a torrent a new name on disk where it is (in the row menu and the palette, for one torrent;
`phantom rename`): a torrent that is a file the file's, one that is a folder the folder's (the files
in it keep theirs). The details pane's header name becomes a field with its name, the part before
the extension selected (all of a folder's), the text where the name was, as wide as the name may be there (short
of the size; a long name scrolls inside it), in a box of its own that grows outward round the text, so the text, the header and the pane stay where they were; the list's row shows the new name once done.
Return or a click away renames it; only Escape doesn't. A name a file can't have (empty, with `/`
or `:`, `.` or `..`, too long) keeps the field open, said in a tooltip under it until the next
keystroke. Its files are renamed as a Move on the same drive does,
and it keeps what it had, without a check. What's at the new name is decided file by file, as for
**Move to…** (rule 7): a folder there is merged into, the torrent's own files there are used as they
are, and anything else at one of its files' paths brings Move's **clash dialog**, asking about the
new name ("Live is already in Downloads"), file by file: Use existing, Replace, Rename… (another name)
or Cancel (`phantom rename --clash`). Another torrent in the list keeping its files
there refuses it, and so does a file or link at the name of a torrent that is a folder (no folder to
merge into). A Rename waits its turn behind a Move being asked
about. Its undo asks nothing: anything at its paths under the old name refuses it (the path is
taken), and nothing moves.
The list, search and sort go by the new name; its details show its info's own as **Original
name**. A file's Rename… (the file menu, for one file; `phantom rename-file`) gives it a new name in
its folder, as **Move to Folder…** places it: the name in its row becomes a field, its folder before
it, and another of its files' path refuses it under the field, as a name a file can't have does. The
file of a torrent that is a file is the torrent: its Rename… is the torrent's. One step of Undo. Cut short by quitting or a crash, it's finished or put back at the next
start; after a crash, with nothing of it to undo, as for its undo cut short.
_Avoid_: move (for a rename), retitle

**Command**:
What a client asks of a torrent: Pause, Resume, Check, Cancel check, a priority, Move to Trash (of files), Move to…, Cancel move, Rename…, Replace, Remove or Delete. Refused,
with a reason, when it can't apply. A torrent's **actions** are its commands (and Open and Reveal
in Finder), each with its **answer**: it does something now, it does nothing (and why: already
paused, say), or it's refused (and why). Clients offer those that do something, and a disabled
button clicked says why it's off.
