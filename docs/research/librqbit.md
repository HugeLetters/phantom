# What we know about librqbit

Everything Phantom has learnt about [librqbit](https://github.com/ikatson/rqbit), in one file, so nobody
rediscovers it. Only the service's engine talks to librqbit ([ARCHITECTURE.md](../../ARCHITECTURE.md),
[ADR 0002](../adr/0002-librqbit-in-our-own-service.md)).

**Keeping it true:** whoever learns something new about librqbit, or changes the fork or its pin,
updates this file in the same PR. Drop a fact when its workaround goes.

## Which librqbit

librqbit **9.1.0** plus twenty-six commits, from our fork [HugeLetters/rqbit](https://github.com/HugeLetters/rqbit),
branch `bitv-on-pause`, which carries them all, rev `9193794d04872da8da66a87e1fe1aef2c97b27ae`. The root `Cargo.toml`
pins it in `[patch.crates-io]`, and `service/Cargo.toml` pins the same rev twice for `sha1w` (change all three); `service/Cargo.toml` asks for `librqbit = "9.1"` with default features
off (macOS: `default-tls`; Linux: `rust-tls`, so the build needs no OpenSSL headers). The fork is
upstream's `v9.1.0` tag (`4309d387`) and twenty-six commits. Cargo takes librqbit's sibling crates (core, dht,
peer-protocol, tracker-comms, lsd, upnp, bencode, …) from the same rev.

Upstream `main` was at [`f23bacdd`](https://github.com/ikatson/rqbit/commit/f23bacdddcc5318caa813418b8eb1b1d7307faaa)
(3 November 2026), five commits after `v9.1.0`, on 28 December. The issues and PRs named below were all open then.

**Why the fork**, one reason per commit. **`Session::stop`** (Phantom PR #503, `84fd7ea9`): upstream's
`Session::stop` sleeps a fixed second after cancelling its tasks
([rqbit#780](https://github.com/ikatson/rqbit/issues/780)), so every engine stop, quit, settings restart
and engine test paid it. The fork waits for the tasks instead. **Drop it** when rqbit#780 is fixed
upstream: bump `librqbit` in `service/Cargo.toml` to the fixed release and remove the line from
`[patch.crates-io]`.

**A sampled piece that doesn't match** (#765, `d4ccae1f`): upstream keeps the saved pieces when a piece
it samples as a torrent resumes has the wrong hash (see *Fastresume* below). The fork checks every
piece then. No upstream issue reports it; [rqbit PR #670](https://github.com/ikatson/rqbit/pull/670) and
[#770](https://github.com/ikatson/rqbit/pull/770) fix it inside larger changes. Offering it there needs the user's OK.
**Drop it** when upstream treats a mismatch as broken data.

**`<info hash>.torrent` written whole or not at all** (#847, `df1a8529`): upstream truncates it in
place, then writes it, so a stop aborting an add, or a crash, left it empty (see *The session and
persistence* below). [rqbit PR #787](https://github.com/ikatson/rqbit/pull/787) does the same. **Drop it** when
upstream writes it atomically.

**The `<hash>.torrent` write is over once its add is** (#773, `2174f59b`): #847's version wrote it on a detached
`spawn_blocking`, which ends even after its add was aborted. The copy could land after a Remove had dropped it, or
after the stop returned, and the next start took a torrent of that hash still fetching its info for one librqbit had.
`2d8aae5a` had the session's stop wait for it, which a Remove doesn't; that commit is reverted. The write now runs in
place (`block_in_place`), with no await in it: once the add is gone, as a Remove and a stop wait for
(`Actor::take_off_list`, `Actor::stop`), the copy is on disk or never will be. Not offered upstream. **Drop it** with
#847's, when upstream's write can't outlive its add.

**A torrent's speed sampled only while it can change** (#928, `a7d2a5e1`): upstream's
`speed_estimator_updater` snapshots each live torrent's counters every 100 ms for as long as it lives,
peers or not: 10 wakeups a second per idle torrent ([footprint](footprint.md), finding 2). The fork
stops once both speed windows read 0 from equal snapshots and waits for `fetched_bytes` or
`uploaded_bytes` to grow (a `Notify` told where they're added), then restamps the windows as if it
had sampled all along. The speeds and time remaining read the same as before at every moment, up to
the 100 ms grid's phase; the period and window (5 snapshots, so a speed is the average over the last
0.5 s) are unchanged. Not offered upstream; that needs the user's OK.
[rqbit PR #785](https://github.com/ikatson/rqbit/pull/785) only quiets a log line there. **Drop it** when upstream stops
sampling idle torrents.

**A settable file order** (#10, `8eb1b3d6`): upstream downloads a torrent's files in name order, a list
`TorrentStateLive::new` makes at each start (its `TODO: make it configurable`). The fork adds
`ManagedTorrent::set_file_order` and `file_order`: the order is settable in any state (checking too),
kept over pause and resume, and replaced at once on a live torrent; a file it doesn't list follows,
by name, so it orders files and never selects them. Proposed upstream as
[rqbit#759](https://github.com/ikatson/rqbit/issues/759); someone else's
[rqbit PR #762](https://github.com/ikatson/rqbit/pull/762) implements it. **Drop it** when upstream has one.

**Ports forwarded to the Mac's address now** (#9, `1ba5be69`): upstream's UPnP forwarder finds the Mac's
address once for each router, so once DHCP gives it another, the router forwards to the old one until a restart.
The fork asks for it again at each renewal (30 s), and times a request to the router out after 10 s, so one
cut off by a change of network can't hold up the renewals. Not reported upstream.
[rqbit PR #741](https://github.com/ikatson/rqbit/pull/741) maps again for a new address, inside a large rewrite (from reading
its diff). **Drop it** when upstream does it.

**Signals that tell whether peers can connect** (#9, `2a221717`): `ListenerOptions::signals` is told each
connection accepted, with its address, and once per search (60 s) what came of it: a router forwards the port (and
the address it says it has on the internet, `GetExternalIPAddress`), refused, no router answered, or the
search couldn't be sent, with the error's kind. Upstream only logs them. Not offered upstream.

**Streams that can be relied on** (#126, three commits, and #1134, one). None reported upstream; offering one there needs the
user's OK. **Drop each** when upstream fixes it.

- **A fault reported privately** (`4693cba3`): its details stay out of here until upstream has fixed it.
- **A permit per read** (`5cec3d79`): upstream's open stream keeps one of the session's blocking permits (8), which
  every chunk written needs. Eight streams stopped every download.
  [rqbit PR #777](https://github.com/ikatson/rqbit/pull/777) fixes it too.
- **A read with the state unlocked** (`63859715`): upstream reads the disk under the torrent's state lock, so a disk
  slow to answer held up a pause, and then `stats()`. Found by the oracle.
- **A piece that couldn't be read for its hash is got again, and a pause loses no stream's wake** (`96bc7bd7`):
  upstream leaves such a piece marked as all there, so no peer completes it until a pause and a resume
  (without a stream, nobody is asked for it). And a pause between a piece being had and
  `on_piece_completed` ends that before it wakes the streams waiting for the piece.

**A speed limit waits on tokio's timer** (#933, `98f21d10`): upstream asks `governor` for every 16 KiB
chunk's bytes. It sleeps on `futures-timer`'s own thread, and wakes all that wait at once for one to go
([footprint](footprint.md), finding 6). In the fork's token bucket (`limits.rs`), once it runs out, they
queue behind one tokio timer, so peers take turns. The same as before: a burst of one second, and a full
bucket each time a limit is set. A changed limit reaches what already waits too, and one below a chunk a
second is slow rather than an error. Not offered upstream; that needs the user's OK.
[rqbit PR #745](https://github.com/ikatson/rqbit/pull/745) also takes turns, handles small limits and wakes waiters on a
change, but keeps `governor` (from reading its diff). **Drop it** when upstream waits on tokio.

**A check that ends late saves nothing** (#1116, `4a684ce2`): upstream's check, its last read ending only
after its torrent was removed, saves what it found at the same info hash, over the pieces of that
torrent added again since; and a sampling that then fails deletes them. Phantom waits for no read a drive
doesn't answer, so that can be any time later. The fork's check looks first whether it was asked to stop.
Not offered upstream; that needs the user's OK. [rqbit PR #770](https://github.com/ikatson/rqbit/pull/770) adds stop
checks, but none right before the save (from reading its diff). **Drop it** when upstream looks too.

**Choosing a piece doesn't walk the file** (#935, `5d59721d`): each time a peer asks for a piece, upstream
collects every queued piece of every file, testing each piece of each file
([footprint](footprint.md), finding 8). The fork stops at the first the peer has, and skips eight
pieces at a time where none is queued. Same pieces, same order: a test compares it with the walk on random
files, orders, selections and peers. Not offered upstream; that needs the user's OK.
[rqbit PR #768](https://github.com/ikatson/rqbit/pull/768) stops at the first match too; ours also skips eight at a time
(from reading its diff). **Drop it** when upstream stops walking.

**Limits for each drive** (#1135, `498efc79`): upstream does 8 reads and writes at once, and 3
checks, for all torrents together, and one that a drive never answers keeps its place. Eight on one
drive stopped every torrent's transfers. The fork's `AddTorrentOptions::drive` names a torrent's
drive, which has 8 and 3 of its own (`Drives` in `spawn_utils.rs`), up to 8 drives, so at most 72
threads: any more drives share the ones of the torrents that name none. A check takes one of its drive's 3 and, to
read, one of its 8. *Phantom:* names
`drives::name`, the drive a destination is on (`platform::drive_at`), else the destination. Not offered upstream; that
needs the user's OK. **Drop it** when upstream has the like.

**An add takes no place** (#1407, `656f215a`): upstream's `add_torrent` waits for one of the 8 before it makes the
storage and holds it until it returns. Eight reads stuck on a drive that still answers a `stat` kept them all, so no
torrent could be added there, and Phantom's actor, which awaits an add-back, hung with every torrent. The fork's add
waits for none. A storage whose `init` reads the disk is then limited by nothing as it's added; Phantom's reads none,
as it opens the files before the add (`service/src/engine/found.rs`). Not offered upstream; that needs the user's
OK. [rqbit PR #777](https://github.com/ikatson/rqbit/pull/777) mentions it for streams only. **Drop it** with #1135's.

**A pause and a stop save the pieces** (#90, four commits: tests `c05dfd9f` and `212200ea`, fixes `56477ae8` and `18f97118`): upstream saves the
`.bitv` every 16 MiB, on completion and when it drops a torrent, not on a pause, and `Session::stop` only pauses
([rqbit#735](https://github.com/ikatson/rqbit/issues/735)). In the fork a pause queues a save and returns without waiting for the disk (Phantom pauses on its actor:
#1136), and `Session::stop` saves every live or paused torrent again and returns once the flusher has written
each (within its 5 s): `BitV::flush_waitable`, whose request the flusher drops once it has written it or a later one. A `DiskBackedBitV` dropped with nothing changed since its last
save writes nothing, so no late save of a stopped session lands after it. Upstream's proposed fix,
[rqbit PR #754](https://github.com/ikatson/rqbit/pull/754), flushes on pause too, but only queues the write:
`pause` returns before it's on disk. **Drop it** when upstream saves on pause and waits for the write.

**A fault reported privately** (#1475, `c86ca284`): its details stay out of here until upstream has fixed it, and then the
fork's commit goes too.

**A torrent taken out has its check's save behind it** (#1510, `91f87962`): `4a684ce2` (#1116) had a check ask "was I told to
stop?" before it saved, but it then wrote `<hash>.bitv.tmp` and renamed it with waits in between. A `Session::delete` in the
middle returned, and Phantom added the torrent back: the old save landed over the new one's pieces, or took the temp file from under
it, an Error ("error storing initial check bitfield"). Phantom's own `bitv::put` uses that temp file too. In the fork the
question and the save are one step with no wait in it, under a lock (`CheckStop` in `bitv_factory.rs`), and
`Session::delete` waits for that step. *What a silent disk holds up:* that save is on the data folder's disk, never the torrent's own, so a
destination that doesn't answer delays no stop. If the data folder's doesn't answer, a delete waits as long as it does; it
already waited there to save `session.json`. A pause doesn't wait for the save, and `Session::stop` still gives up after 5 s: a save stuck longer can land
after it. Tests: `engine/tests/overlap.rs`. Not offered upstream; that needs the user's OK. **Drop it**
with #1116's, when upstream's delete waits for its check's save.

**A task isn't woken to trace that it runs** (#478, `cd7ee865`): upstream's `spawn` (`librqbit_core/src/spawn_utils.rs`), which
starts nearly every task, gives each an interval of 5 s whose only work is `trace!("still running")`. The fork awaits the task and
traces how it ended. The tick also polled each task again, which would have hidden a wake that got lost; none is known: read for it, the
tasks wait on tokio's own primitives, or hand their waker on to them. Its test: `test_waiting_task_is_not_woken`. Not offered upstream; that needs
the user's OK. **Drop it** when upstream stops ticking.

**A peer isn't lost as files are selected** (#1809, `9193794d`): when the last selected piece arrives, upstream disconnects
every peer that has the whole torrent, and a selection of more files connects them again. With the two at once, a peer was lost
for good in either order: still connected as the selection looked, then let go of; or connected again, and its new entry taken out by
its old connection's end. With no other peer the download stood still until a pause and a resume. The fork asks again, with each
peer locked, whether the torrent is finished, and a connection ends only its own entry in the peer table. Its tests:
`select_more_as_it_finishes` in `tests/stream_faults.rs`. A peer kept this way asks for the new files' pieces within 5 s, as any
connected peer with nothing to ask for does: a selection doesn't wake it. Not looked for in upstream's `main`; not offered upstream, which needs
the user's OK. **Drop it** when upstream does the like.
Source paths below are under `crates/librqbit/src/` at that rev (in
`~/.cargo/git/checkouts/rqbit-*/9193794/` after a build). **Unverified** marks what we couldn't check
there. The state of upstream issues and PRs is as of when we last looked, and may have changed.

## Adding and checking

- **librqbit numbers torrents itself, unless the add names an id.** With a persistence store it takes
  the highest saved id plus one, so two adds at once get the same number and the second comes back as
  `AlreadyManaged`; `AddTorrentOptions::preferred_id` overrides it (`session.rs:1350-1356`,
  `session_persistence/json.rs:244`, `session.rs:1370`). *Phantom:* gives every add its own id
  (`add_into` in `service/src/engine/actor.rs`; ids are owned in `engine/mod.rs`).
- **A torrent already managed, by hash or id, is not added again**: `add_torrent` returns
  `AlreadyManaged` (`session.rs:1363-1371`). *Phantom:* decides duplicates itself, by info hash, before
  librqbit sees an add (`engine/machine/add.rs`).
- **With no `output_folder`, files go into the session's folder plus a subfolder named after the
  torrent; with one, straight into it** (`session.rs:1321-1331`). To put a torrent that is a folder in its
  own folder inside a chosen destination, Phantom first fetches the info without adding (`list_only`),
  then adds with the peers found meanwhile. *Phantom:* `add_into` in `engine/actor.rs`. The session's
  own folder (`download_dir()` in `service/src/run.rs`) never holds a file.
- **A folder of one file gets no subfolder**, nor is its name checked for `..`
  (`get_default_subfolder_for_torrent` counts the files, not whether the info has a list of them).
  Of several files it refuses any name with a `..`, a root or a leading `./`, even as it only lists the info, unless it's
  given an `output_folder`.
  *Phantom:* lists with one, names every torrent's own folder itself, and refuses one with no name, or a name leading out of the
  destination (`Info::place`, #1426). librqbit lets through no name at all in two places: an empty magnet name, and
  a folder's file called `.`.
- **Initialising a torrent's storage creates every file.** With `allow_overwrite` it opens each file
  read/write without truncating, making it if absent; without it, an existing file is an error
  (`storage/filesystem/fs.rs:125-165`). So an add makes a missing file again, empty, and a torrent
  resumed into files that exist needs `overwrite`. *Phantom:* size-checks the files from its record
  before adding, and does not add a torrent missing files (`engine/files.rs`); its own storage opens
  files read-only and grants writing later (`engine/slots.rs`, #374, #430).
- **Fastresume trusts the `.bitv` after sampling a few pieces.** With `fastresume: true` librqbit loads
  the saved bitfield, hashes the first had piece of each file plus a random sample of at most 64 more,
  and trusts the rest (`torrent_state/initializing.rs:24`, `:86-186`). A sample that doesn't match, or
  that it can't read, makes it delete the `.bitv` and check in full (`:157`). That's the fork's:
  upstream's `validate_fastresume` tests only `check_piece(..).is_err()`, and `check_piece` answers a
  hash that doesn't match with `Ok(false)`, so upstream keeps a sampled piece that doesn't match with
  the rest and only logs it (#765). A torrent that errored before skips the sample (`:198`). *Phantom:* a torrent added back with its pieces is
  `Lib::Resuming` while librqbit samples (`engine/machine/librqbit.rs`), and a resume notes nothing
  (ADR 0014); one whose files may have changed is added with its `.bitv` deleted (`bitv::forget`), so
  librqbit checks it in full. The sample is random, so a `.bitv` with one piece that doesn't hash is
  checked in full or trusted by chance (#910): added back other than at a start, a file edited in place
  has its pieces hashed by Phantom first (`reuse::Layout::recheck`), and the `.bitv` it hands over has
  only pieces that hash, so the sample always passes.
- **A check of every piece saves a new `.bitv`; a resume writes into the one it loaded.**
  `store_initial_check` writes it aside and renames it in (`session_persistence/json.rs:213-239`);
  `DiskBackedBitV` opens the file once and its flusher task `pwrite`s every later save into that
  handle, in place (`bitv.rs:46-100`). *Phantom:* tells a check from a resume by the file at the path
  being another than the one librqbit was given, which it holds open meanwhile so no new file takes
  its inode (`bitv::Saved`, #374, #765); never by its change time, which an in-place save moves.
- **A check ends by setting each selected file to its full length**, through the file it opened
  (`torrent_state/initializing.rs:~275`; `ensure_file_length` is `fs.rs:94`). That moves the file's
  modification time. *Phantom:* a file already in the Trash must stay as it went, so
  `Factory::keep_untouched` stops the storage librqbit already has touching files once a Delete begins
  (`engine/files.rs`, #186).
- **librqbit counts what a torrent has of each file in `per_file_bytes`, apart from the have bits, and
  can get it wrong.** A pause between a piece's hash passing and its per-file update leaves the piece
  out for good; upstream, a piece got twice (its file deselected and reselected while it's hashed) is added
  twice, so a file counts more than its size, which the fork prevents (#126) (`chunk_tracker.rs:395-407`,
  `torrent_state/live/mod.rs:~1937-1973`). The queue skips a file whose count equals its length
  (`chunk_tracker.rs:244`), so an overcount could stall a download one piece short (from reading, not
  run). Upstream: [rqbit PR #656](https://github.com/ikatson/rqbit/pull/656) fixes the count (open
  when last looked; **unverified** now). *Phantom:* `Held::stats` recounts each file from the saved
  pieces (`engine/held.rs`, #414, #416); remove it when librqbit counts right.
- **A torrent paused while a piece's hash is being checked never asks for that piece again.** The piece
  is neither in flight, nor had, nor queued, so `into_chunks` doesn't requeue it, and its hash result
  then fails with `ChunkTrackerEmpty` (`torrent_state/live/mod.rs:144-152`, `:780-793`). Pausing,
  deselecting and reselecting the files, then unpausing heals it. Upstream:
  [rqbit#773](https://github.com/ikatson/rqbit/issues/773), open when last looked (**unverified** now).
  *Phantom:* `ask_for_all_not_had` does the deselect and reselect after a pause (`engine/actor.rs`,
  #375, #390).
- **A failed check or write reaches us as text**, so a full disk is told by its message ("No space
  left on device", "(os error 28)"). *Phantom:* `broke` in `engine/actor.rs` (#142, #154). Not checked
  against librqbit's error types: **unverified**.

## Files and storage

- **librqbit opens each file once, in `init`, and keeps it open**, so it never notices a file deleted,
  renamed or replaced by hand: it keeps writing into the old file and reports the torrent complete
  (`fs.rs:125-165`; nothing re-opens). *Phantom:* size-checks every torrent's files by name and size,
  every few seconds and on file-watcher events; the result decides Missing files
  (`engine/files.rs`, `machine/`, #15).
- **Storage is a seam**: `StorageFactory` and `TorrentStorage` (`init`, `pread_exact`, `pwrite_all`,
  `ensure_file_length`, `remove_file`, `take`), set per session (`default_storage_factory`) or per
  add. *Phantom:* its own storage, `Factory` and `Slots`, is the gate every write to a torrent's files
  passes through (`engine/files.rs`, `engine/slots.rs`, #374,
  [ADR 0014](../adr/0014-surprises-stop-check-decides.md)). What librqbit writes into a file the gate
  has closed is kept aside and written in at the grant (`engine/parts.rs`).
- **An add makes the storage with the whole session locked**: `add_torrent` holds the session's `db`
  write lock across `create_and_init` (`session.rs`), so an `init` that waits for a disk holds up every
  other call that needs the session's torrents, such as `delete`. *Phantom:* opens the files before the
  add, and its `init` asks no disk (`engine/found.rs`, #1407).
- **The JSON persistence saves only torrents whose storage factory is `FilesystemStorageFactory`**
  (`session_persistence/json.rs:135`, checked by `is_type_id`). *Phantom:* its `Factory` answers
  `is_type_id` as if it were that factory (`engine/files.rs`), so librqbit keeps saving the `.bitv`.
- **Selected or not (`only_files`; `update_only_files`, `session.rs:1654`), and an order, the fork's
  (`set_file_order`)**, are all the file priorities there are. The picker (`iter_queued_pieces` in
  `chunk_tracker.rs`) walks the files in order, and in each its first piece, its last, then the rest,
  and gives a peer the first queued one it has: a peer with none of the first files' pieces gets one of
  the next, and pieces in flight aren't given up for a new order. Before that, a peer 10 times faster
  takes over a slow one's piece, whatever its file. It walks the files not selected too, which have queued only the
  pieces they share with a selected one: the storage decides where their part goes, never the order.
  *Phantom:* Off is not selected; High, Normal and Low make the order (`Record::file_order`,
  `Do::Order`, #10).

## Streaming

- **A `FileStream` has the next 32 MiB from where it reads downloaded first**, before every file whatever its
  priority, and several streams' pieces in turn (`torrent_state/streaming.rs`). It ignores what's selected: a
  file set Off would be downloaded. *Phantom:* never streams one (`lifecycle::streaming`).
- **A read that waits is woken only by its piece**: not by a check, an error, or the torrent being deleted from
  the session. It also keeps the `ManagedTorrent`, which keeps its pieces and open files until `Session::delete` empties it. *Phantom:* ends its streams itself
  (`engine/actor/streams.rs`). A pause and a resume are fine: the stream goes on.

## Pausing

- **`Session::pause` queues a save of the `.bitv` and returns without waiting for it** (the fork's, #90;
  `torrent_state/live/mod.rs` `pause`, `session.rs` `pause`), so a disk that doesn't answer holds up no pause
  on the actor (#1136). Upstream's pauses with no save.
- **Pieces in flight at a pause are requeued** (`PieceTracker::into_chunks`), except the one being
  hashed, above.
- **A paused or checked torrent hands its storage on through `take`**, so reads and writes under way
  may still use the old one. *Phantom:* `Handle::hand_on` waits for them (`engine/slots.rs`).
- **The upload counter starts again with the torrent.** *Phantom:* keeps a seeding round's own count
  (`engine/actor.rs`, `lifecycle::seeding`). Not checked in the source: **unverified**.

## Deleting and taking out

- **`Session::delete(id, delete_files)` removes the torrent from librqbit's list, pauses it and, with
  `false`, leaves the files** (`session.rs:1460-1540`). It also deletes the persistence row, and with
  it the saved `.torrent` and `.bitv` of that hash (`session_persistence/json.rs:257-280`). *Phantom:*
  always passes `false`; its own Delete moves files to the Trash and only then takes the torrent out
  (`take_out` in `engine/actor.rs`, `engine/trash.rs`). Undo needs the `.bitv`, so it is hard-linked
  into a folder kept aside before librqbit deletes it ([ADR 0008](../adr/0008-undo-is-inverse-commands-in-the-service.md),
  `engine/undo.rs`).
- **With librqbit's own storage, `delete` waits for a read in progress**: it takes the files from the
  torrent, which locks each one (`take_clone` in `storage/filesystem/opened_file.rs`). A check's later
  reads then fail, so it ends at about the time of the delete (from reading; upstream `main` too). A
  storage of one's own, such as Phantom's, decides this for itself.
- **librqbit's delete drops a `.torrent` copy only for a torrent it has.** One a crash leaves behind
  would pass, at a start, for librqbit having had the next torrent of that hash. *Phantom:*
  `store::forget_librqbits` removes it when a torrent leaves the list (`engine/store.rs`, #334, #336).
- **Taking a torrent out clears its saved pieces**, so adding it back checks it in full. *Phantom* uses
  that on purpose for a torrent that must be checked, and keeps the `.bitv` aside when it must come
  back with its pieces (Move, Undo, let-go: `engine/moving.rs`, `engine/actor/letgo.rs`; a destination going away: `Torrent::aside`, put back if rule 10's compare passes once it's back).
- **librqbit can't withdraw a piece it has.** To let go of a file's pieces (a file moved to the Trash,
  or deleted while Off), Phantom clears their bits in the saved `.bitv` and adds the torrent back
  (`engine/actor/letgo.rs`, `bitv::clear`, #234, #276). A piece shared with a neighbour counts toward
  both files' `file_progress`: only a piece wholly inside the gone file (more than
  `Info::shared_bytes`) makes a let-go due, or a neighbour downloading the shared piece again would
  bring the let-go back at every size check.
- **librqbit's sample of the pieces it saved catches a gone file.** Added back with pieces of a file
  it can't read, the fork's sample fails and checks every piece: a let-go that kept a gone file's
  pieces ends the same, one Check later. Tests tell the two apart by counting reads.

## The session and persistence

- **Persistence is JSON in a folder**: `session.json` (the torrent list), and per torrent
  `<info hash>.torrent` and `<info hash>.bitv`, one bit per piece, most significant bit first
  (`session_persistence/json.rs:44`, `:116-121`; `bitv.rs`). *Phantom:* sets
  `persistence: Json { folder: <data dir>/session }` only for the `.bitv` files, because the torrents
  are Phantom's own record (`records.db`, [ADR 0012](../adr/0012-the-record-in-a-database.md)). It
  deletes `session.json` at every start so librqbit restores nothing (`forget_librqbits_list` in
  `engine/mod.rs`) and adds each torrent from its record. A record missing its `.torrent` takes
  librqbit's copy from that folder (`engine/store.rs`). Only `engine/bitv.rs` knows the layout.
- **Upstream writes `<info hash>.torrent` in place**: it opens it truncating, then writes, unsynced,
  each a wait of its own. An add cut short between them (a stop aborts one under way) or a crash left
  it empty, and the next start listed the torrent as an error, "its .torrent can't be read: eof"
  (#847). The fork writes it in one go through a synced temp file renamed into place, so
  it's whole or not there (`write_atomically` in `session_persistence/json.rs`). The test:
  `an_add_cut_short_anywhere_leaves_librqbits_torrent_whole_or_not_there` (`engine/tests/cut_add.rs`).
- **`fastresume: true`** is what makes librqbit save and use the `.bitv` (`session.rs:443`, `:663`).
- **A running session can't change its listener.** A new listening port or UPnP setting restarts the
  engine (`service/src/run.rs`, `Engine::stop_as` in `engine/mod.rs`). **Unverified** in the source.
- **The DHT keeps its state, port included, in a folder shared by every librqbit program.** *Phantom:*
  sets `dht.json` in its own data dir, so two services, or the rqbit CLI, never fight over it
  (`engine/mod.rs`). **Unverified** in the source.
- **librqbit listens on `[::]`** (IPv4 and IPv6), so the service tests a port on the same address
  (`port_is_free` in `service/src/settings.rs`). **Unverified** in the source.
- **UPnP is a task of the session** (`enable_upnp_port_forwarding`, `session.rs:862`), from the
  `librqbit-upnp` crate (`crates/upnp/src/lib.rs`): an SSDP search on `239.255.255.250:1900` every
  60 s (10 s for answers), then `AddPortMapping` for each router's `WANIPConnection` every 30 s
  (60 s leases). Upstream, nothing typed comes out; the fork's `ListenerSignal`
  does. A failed search or mapping is a `warn!`, each time, so one that keeps failing logs every minute. What it found is a `debug!`: `discovered N endpoints` per
  search (0: no router answered) and `successfully port forwarded` per mapping. *Phantom:* lets
  `librqbit_upnp` log at debug (`log::DEFAULT_FILTER`), and `log::Repeats` logs each of its lines
  once, and again when it says something else, so the log says whether UPnP works (#818).
  On macOS 15+ an `EHOSTUNREACH` (`No route to host`, os error 65) on the search's send is Local
  Network privacy blocking the service. The app spawns it as its own responsible process, signed with
  a fixed identifier, so its Allow is its own, listed as "phantom-service"
  ([launch-agent.md](launch-agent.md#disclaimed-spawn), #818).
- **Speed limits swap at once through the session's limiter**, no restart (`Engine::set_limits`,
  `engine/mod.rs`, #124), for what already waits too (the fork, `limits.rs`). Downloading, the limit
  holds back the *requests* for chunks, so what was asked for before still arrives; uploading, the chunks
  themselves, one queue per torrent.

## Shutdown

- **The `.bitv` is saved every 16 MiB of verified pieces, when the torrent finishes, on a pause
  and on a stop (the fork's, #90), and when its bitfield drops with changes since its last save**
  (`torrent_state/live/mod.rs`; `bitv.rs`, `Drop for DiskBackedBitV`, which only queues the write on a
  flusher task and logs "error flushing bitv on drop" if that task is dead). That task keeps the file
  it opened and writes in place. Before the fork saved on pause, a session stopped and another started
  in the same process could see the old one's last save land after the new one loaded the file (#765).
- **`Session::stop` pauses every torrent, cancels the session's tasks and returns once each paused
  torrent's `.bitv` is written** (the fork's, #90; upstream saves none: [rqbit#735](https://github.com/ikatson/rqbit/issues/735)).
  It drops no torrent. *Phantom:* the actor's stop pauses each live torrent, then stops the session;
  `Engine::stop` waits for nothing more (#90 removed the drop-and-poll of #62 and #94). The test that
  progress survives a stop stays (`what_was_downloaded_is_kept_when_the_service_stops`).
- **The fork's `Session::stop`** closes a `TaskTracker` and waits up to 5 s for it, instead of
  sleeping 1 s (`session.rs:1098-1107`). Tasks the DHT, LSD, UDP-tracker and uTP crates spawn with
  the token themselves aren't tracked, only cancelled. A task stuck in blocking code (a hash check)
  can make a stop take up to 5 s. The same 5 s cover the `.bitv` saves (#90).

## Quirks and bugs we work around

Each is described above; this is the list to scan, with what removes it.

| Quirk | Workaround | Goes when |
|---|---|---|
| `Session::stop` sleeps 1 s | the fork | rqbit#780 fixed |
| `.bitv` not saved on pause or stop | the fork (#90) | rqbit#735 fixed |
| a piece hashing at a pause is never asked for again | `ask_for_all_not_had` | rqbit#773 fixed |
| `per_file_bytes` drifts from the have bits | `Held::stats` recounts | rqbit PR #656 or an equivalent is released |
| files kept open, never re-checked | size checks, file watcher | not expected |
| an add makes missing files again, empty | check first, never add a torrent missing files; read-only storage | not expected |
| a check sets each file to full length | `keep_untouched` | not expected |
| a late write through an old storage | `Slots` and the gate refuse it; `parts.rs` keeps it aside | not expected |
| ids come from saved torrents | `preferred_id` from Phantom's ids | not expected |
| a sampled piece that doesn't match is kept | the fork checks in full; a resume notes nothing | upstream treats a mismatch as broken |
| `<info hash>.torrent` written in place, an add cut short leaves it empty | the fork writes it atomically | upstream does |
| a speed limit waits on a thread of its own, all waiters racing | the fork queues them on tokio's timer | upstream waits on tokio |
| each torrent's speed sampled every 100 ms, idle or not | the fork waits while the counters can't move | upstream stops sampling idle torrents |
| each task woken every 5 s to trace that it runs | the fork only awaits it (#478) | upstream stops |
| a peer is lost as files are selected just as the torrent finishes | the fork (#1809) | upstream does the like |
| one piece can't be withdrawn | clear its bits in the `.bitv`, add back | not expected |
| files download in name order only | the fork's `set_file_order` | rqbit#759 |
| the UPnP forwarder keeps the address it first had | the fork asks again at each renewal | upstream does |
| whether peers can connect isn't told | the fork's `ListenerOptions::signals` | upstream has the like |
| a fault reported privately | the fork's commit (#1475) | upstream fixes it |
| a check that ends after its torrent went saves over its successor's pieces | the fork looks whether it was asked to stop, in one step with the save, which a delete waits for (#1116, #1510) | upstream does |
| a fault reported privately; a stream keeps a permit; reads hold the state lock; a piece not read for its hash never completes; a pause can lose a stream's wake | the fork's commits (#126, #1134) | upstream fixes each |
| choosing a piece walks every piece of every file | the fork skips those not queued | upstream does |
| a stream's waiting read never ends, and reads files set Off | `actor/streams.rs` ends it; `lifecycle::streaming` | not expected |
| reads, writes and checks stuck on one drive use up those of every drive | the fork's `AddTorrentOptions::drive` (#1135) | upstream limits each drive |
| an add waits for one of the places that stuck reads keep | the fork's add takes none (#1407) | upstream's add takes none |
| errors arrive as text | `broke` matches the message | typed errors upstream |
| `session.json` restores torrents on its own | delete it at each start | not expected |
| UPnP warns every minute while it fails | `log::Repeats` | the fork's forwarder logs only changes |

## Upstream reports

Filed: [rqbit#735](https://github.com/ikatson/rqbit/issues/735) (pieces lost at stop),
[#759](https://github.com/ikatson/rqbit/issues/759) (file order),
[#773](https://github.com/ikatson/rqbit/issues/773) (pause during a hash check) and
[#780](https://github.com/ikatson/rqbit/issues/780) (the stop sleep). All four are open, and the fork is our
fix for #735, #759 and #780. Upstream PRs that cover one of our fixes, in whole or in part, are named beside
it above. The `per_file_bytes` races have a reproduction drafted for rqbit PR #656, which already fixes
both; it hasn't been posted. Post nothing upstream without the user's approval: upstream's
[AI_POLICY.md](https://github.com/ikatson/rqbit/blob/main/AI_POLICY.md) wants AI use disclosed and the text
reviewed and edited by a person.
- **Names are decoded by a guessed encoding.** librqbit guesses one for the whole torrent (chardetng) and decodes the folder and file names with it (`validate().name()`, `filename.to_pathbuf()`); a name read as UTF-8 by Phantom named another folder (#1157, item 6). Ask the validated info, never decode the bytes ourselves. A record made before that kept its files in the folder librqbit named at the first add, and in the lossy one after a restart.
- **On Windows a name like `a:b.txt` loses its folders.** `to_pathbuf` pushes the names one by one, and Rust's `PathBuf::push` takes one letter and a colon for another drive's path: `sub/a:b.txt` is `a:b.txt`. So two such names in two folders are one to `validate`, which refuses the torrent (`BadTorrentDuplicateFilenames`). Phantom joins the names itself (`inside::joined`, #1924), and its storage never uses librqbit's path. The fix there would be to join them with the separator, or to compare lists of names in `validate`; not made.
