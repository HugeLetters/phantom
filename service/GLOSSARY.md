# Service

The words of the service's own model of a torrent ([ADR 0006](../docs/adr/0006-torrent-lifecycle-as-an-actor.md)),
which the `lifecycle` crate (and `undo` for Undo) holds as pure rules and the engine runs; the GUI's in-memory fake runs
the same. Global words are in the [root glossary](../GLOSSARY.md).

## How a torrent runs

**Record**:
What Phantom keeps of a torrent across restarts: its .torrent, or the magnet link until its info arrived, its
destination, which files it gets, what's wanted and what's under way on it. It's the torrent: the
service adds it to librqbit from its record, at every start too, and librqbit only runs it and
keeps which pieces it has.
_Avoid_: librqbit's session (for what Phantom keeps), saved state

**File order**:
The order librqbit downloads a torrent's files in: its High ones, its Normal ones, then its Low ones,
by name within each (#10). The record keeps which are High or Low (`ranks`), and librqbit is
told the order whenever it has another. It changes neither the files the torrent gets nor what's
checked or written.
_Avoid_: queue, piece priority

**Wants**:
Whether the user wants a torrent running or stopped. Set when it's added and by Pause and
Resume, and by a seeding limit reached while it seeds, and by nothing else: a torrent wanted
running runs whenever it can, e.g. once its files or its destination are back.

**Phase**:
What a torrent is doing, whatever is wanted of it: fetching info, checking (due, or under way in librqbit), unchecked (a check Phantom started
was cancelled; a check due or under way keeps the phase a Cancel check puts back), ready (running or stopped as wanted), files don't match (some not its own, or gone:
missing files), destination unavailable or failed. Its
Status follows from its phase, what it wants, and whether it's complete.
_Avoid_: state

**Event**:
Something that happens to a torrent: a command or an observation.

**Step**:
Something done to torrents, in the order it was asked: a Remove, a Delete or a Move to Trash, the
undo of one, or any other command. One press is one step: a Remove or Delete of a selection is one,
on every torrent in it, and one Undo brings all of it back. Each torrent's steps run one at a time,
in that order; different torrents' run side by side. Remove, Delete and Move to Trash are on
Undo's stack from the moment they're asked, in that order too. librqbit reading the pieces it saved
of a torrent added back (at a start, by an undo) counts as running on its lane: a step meanwhile
shows done at once and runs right after. Only a stop never shows before what was written is noted (rule 10).
Nothing waits behind a put-back (#468): while an undo
puts a torrent back (its files, or an aborted Delete's rollback), each of its commands is refused,
as **being put back**, until its part of the undo is over (and, for one to run, until it has
started). Then it's free, whatever the undo's other torrents do, and what follows (the Check, say)
is a torrent's like any. A Move is a step that runs
until its files are moved, or back where they were; what comes meanwhile waits behind it, but a
Remove or a Delete cancels it first.
Moves of any torrents run one at a time, in the order they came: a Move not started waits for
every older one, whichever torrent's, and shows Waiting to move. It joins its torrent's lane only at
its turn, so it holds none meanwhile: the torrent's other commands run as they come. Cancel move, a
Remove or a Delete takes it out of the queue; a stop drops it with the rest that wait, and a restart
for new settings hands it to the engine that starts next.
A Rename is a Move within its destination under a new name, on Undo's stack as a Move to Trash is
(#331). A priority change is on the stack too, a step of its own per command (#1032). A Move of the
whole torrent drops every undo entry of its torrent as it comes (#1032); a Rename or a priority
change drops none.
_Avoid_: job, task, transaction (for the thing itself)

**Action**:
A step that goes on Undo's stack: a Remove, a Delete, a Move to Trash, a Rename, a Place or a priority
change. Any other step is a command, on no stack.
_Avoid_: undoable command, operation

**Part**:
A step's work on one of its torrents: a Remove of three torrents is one step with three parts, each of
which runs and ends on its own.
_Avoid_: subtask, item (what a Delete or an undo moves)

**Lane**:
A torrent's steps that aren't over, in the order they were asked: the first runs. A step of several
torrents is in each one's lane, and runs once it's first in all of them.
_Avoid_: queue (the Moves waiting their turn)

**Step phase**:
How far a step has got: queued, running, or aborting (an action running whose ⌘Z came, rolled
back after the item in flight; a Move to Trash, once it ends). Not a torrent's **Phase**.
_Avoid_: phase (alone, for a step's)

**Observation**:
What the service sees of a torrent, as a fact: what librqbit is doing with it, or what a size
check finds (the files it's getting and what's on disk at each, or its destination out of reach).
What it means (files missing, set Off or put back) is the torrent's rules' to decide. It changes
only the phase and is never refused.

**Note**:
Phantom's record of which file at a path is a torrent's own, and why: Phantom made it, a check
read it and found it the torrent's (no other bytes, and a piece that matches; a piece made of zero
bytes alone counts for nothing, as any file of zeros holds it, nor does one read from what Phantom
kept aside of the file where the file itself holds other bytes or none (past its end); ADR 0015), or
the person chose
**Replace**. It names the file (its disk, inode and when it was made), not what's in it,
and keeps its size and modified time as last seen with what the torrent has (a time within its file
system's tick isn't kept). A torrent's file noted and gone is missing, whatever was had of it; one at
its path that isn't the noted file makes the torrent checked in full before it resumes from the
pieces librqbit saved, and at a start so does one not of the size and time its note keeps (rule 10). A file moved
to the Trash, or set Off and gone, has none; a stubbed one's note names its stub. A file changed since
noted is another one than its note names, or the one it names of another size or settled modified time:
a piece that doesn't match, shared with such a file, is charged to it alone (rule 2, #912).
_Avoid_: mark, stamp (a size check's), fingerprint

**Gate**:
The one place a write to a torrent's file is allowed (#374), closed by default: a file is opened for
writing only if its note names it, or nothing is at its path and it's made now, or it's empty with
no note. Anything else is the person's: the torrent's **Files don't match**.
_Avoid_: lock, guard (for this rule)

**Storage**:
The gate's state (#530): every torrent's open files, and what librqbit's storage of them has read
and written since it opened them (what a check found of each file's own bytes, the pieces read from
what's kept aside, the files Phantom made). One `Storage` is shared by the actor and every librqbit
storage; the actor alone grants, closes and notes through it, and librqbit's threads only read and
write through the storage they were given. Not the gate (the rule), and not a torrent's destination.
_Avoid_: trashed (its old name, from a Move to Trash's hold, which is now `hold.rs`)

**Disk probe**:
A timed read of a disk (its free space, a file's size or allocation) made off the actor, so it
never blocks it; one that takes too long is stalled, and its answer is unknown.
_Avoid_: look

**Drive watch**:
The one place that asks over and over whether the destinations, and the default destination, can be reached
(`drive_watch.rs`, [ADR 0017](../docs/adr/0017-drive-news-is-never-leave-to-act.md)). It tells the engine when an answer
changes. Its news asks for a size check and decides nothing.
_Avoid_: watcher (the file watcher), disk probe (free space)

**Silent drive**:
A drive (what's mounted where a destination is, or on the system's own disk the destination itself) that hasn't answered a stat or read
within 2 s (#835). Each drive's stats and reads run on a thread of its own, and the actor waits at
most that long for one (it waits for none of a torrent's files being opened or granted, #1407); then it asks the drive nothing more, every question answered "silent" at
once, until the stuck one returns. A size check holds what it last found meanwhile; silent for 10 s,
its torrents' destination is unavailable (*Can't open the folder*). Nothing is written to it or
started on it while it's silent. The start looks at each destination for only an eighth of that wait
(`Patience::glance`) and doesn't wait for more: a torrent whose drive hasn't answered by then is
**Waiting for drive** (`Unavailable::WaitingForDrive`, held as Destination unavailable is, shown as `Status::WaitingForDrive`)
until the drive answers (the drive watch tells the actor then, so the torrent doesn't wait for the next size check) or it has been
silent for 10 s (#1267). A command to a running drive in its first 10 s of silence is refused with the same reason.
_Avoid_: hung, stalled (a disk probe's)

**Saved as**: a file of a torrent at a path other than its info's because its drive can't hold the name
(`names::fit`, #1157): two names the drive takes for one, or one too long or with a character it has no place
for. Its place is the record's `layout` (or `on_disk` for the torrent's own name), as a placed file's; clients
are told once. _Avoid_: renamed (the person's Rename).

**Stream**:
A player reading a file of a torrent from the service while it downloads (#126), one per range it asks for.
Its **URL** names the file, and opens a stream at each request.
_Avoid_: play (the player's), download

**Size check**:
Phantom's cheap, automatic look at a torrent's files: does each file it's getting still exist,
with a plausible size? Reads no data; the file watcher, a regular sweep and a command about to act on
them run it. It takes as long as the drive needs and holds up only that torrent's commands. It's how
Missing files is noticed, and a file put at each missing one's path: that one is checked, and the
gate judges whose it is, as at a start. A Check (a hash check, reading every piece) is the expensive one.
In the code, one pass over the files is a look.
_Avoid_: scan, quick check

## The service itself

**Lifetime**:
What the service process is doing as a whole, apart from any torrent: starting, idle (no client
connected), serving clients, restarting the engine with new settings, stopping, exiting. It decides
whether a request is answered now, waits for the engine or is refused (once stopping). One loop in
`run` owns it (`lifetime.rs`).
_Avoid_: machine (for this; four things in `service` are machines), state (alone)
