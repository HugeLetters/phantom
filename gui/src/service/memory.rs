//! An in-memory stand-in for the service, for headless runs and tests. Answers on the app clock:
//! a magnet or URL fetches info for `info_after` seconds after being added, then downloads at its
//! speed. Adds are de-duplicated by the magnet's info hash, as the real service does. Files
//! download in order, those set Off not at all, and leave the torrent's Size, as with the real one.
//!
//! Each torrent runs the real service's own lifecycle (the shared `lifecycle` crate): what's
//! wanted and its phase, from which its Status and the [`Action`](proto::Action)s that do something to it now
//! follow. The fake only pretends to be what's around it: librqbit (running, stopped, or checking,
//! which takes `CHECK_SECS` and recreates the files that aren't there, empty) and the disk (each
//! file there or not, and its destination reachable or not), which it reports as the engine does,
//! as facts for the machine to decide on. Commands the machine says do nothing now are ignored.
//!
//! An actor without a thread: commands wait in its mailbox, with their [`Done`], until the next
//! [`poll`](Service::poll) on the app clock, which handles them in order and hands over what
//! came of them.
//!
//! Its stream of snapshots keeps the real service's pace: a change at most one snapshot per
//! [`proto::SNAPSHOTS_EVERY`] of the app clock after the last, a change of the settings or of
//! what's watched at once, and each command's answer after a snapshot of its own.
//!
//! What happens on disk outside Phantom is a [`DiskChange`], at a time on the app clock
//! ([`at`](MemoryService::at)) or at once through a [`Disk`] handle.
//!
//! Adds go into the destination they name, or the default destination
//! ([`with_default_destination`](MemoryService::with_default_destination), [`DOWNLOADS`] unless
//! told otherwise); without either they're refused, as by the real service.
//!
//! Remove, Delete and Move to Trash can be undone, last first, on the service's own machine
//! ([`::undo`], #190, in `steps.rs`): every command is a step on its torrent's lane, those
//! three on the stack too, from the moment they come; ⌘Z takes the top one at once, aborting one
//! still running. The torrent comes back as it was before the command, under its id; refused while
//! one with its info hash is in the list.
//!
//! Its settings change by the real service's machine ([`settings_changes`]), answered by the
//! next poll: a default destination [`unreachable`](MemoryService::unreachable) is refused, and a
//! pinned port another program [`has taken`](MemoryService::port_taken) is listened on through a
//! temporary one.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lifecycle::disk::{Disk as Found, Expected, Stamp};
use lifecycle::seeding::Meter;
use lifecycle::{Do, Event, Librqbit, Observation, Phase, State, Wants, counting};
use proto::layout::Spelling;
use proto::{
    AbsolutePath, AddSource, Added, Content, Details, File, Kept, KeptWhy, ListenPort, Needs, Priority, Refusal, Setting, Settings,
    Snapshot, Status, TorrentCommand, TorrentId, TorrentInfo, TorrentRefusal, Unavailable, UndoAction, Undoable, Volume,
};
use settings_changes::{
    self as rules,
    port::{self, Listening},
};

use client::Failure;

use super::{AddError, AddRequest, Connection, Done, Incoming, Live, Service, answer};

#[cfg(test)]
mod files_back_tests;
mod moving;
mod placing;
mod renaming;
#[cfg(test)]
mod settings_tests;
mod steps;
#[cfg(test)]
mod streaming_tests;

/// How the fake's drive compares names: in no case apart, and with one Unicode form.
const DRIVE: crate::platform::names::Names = crate::platform::names::Names { tells_cases: false };

/// Whether the fake's drive takes `a` and `b` for one path.
fn one_path(a: &Path, b: &Path) -> bool {
    DRIVE.parts(a) == DRIVE.parts(b)
}

const MIB: u64 = 1024 * 1024;
const NEW_TORRENT_SIZE: u64 = 700 * MIB;
const DOWNLOAD_SPEED: u64 = 20 * MIB;
const SEED_SPEED: u64 = MIB;
/// How long a check takes.
const CHECK_SECS: f64 = 1.0;

/// What the fake last published: the torrents, the watched ones' details, the ones still waiting for
/// details, what Undo would undo, what was left, the default folder's trouble, the disk's room, and why
/// it's hard to reach.
type Published = (
    Vec<TorrentInfo>,
    Vec<Details>,
    BTreeSet<TorrentId>,
    Vec<Undoable>,
    Vec<proto::Left>,
    Option<Unavailable>,
    u64,
    Option<proto::HardToReach>,
);

/// A client waiting for an Undo, and what the action was when the Undo came.
type UndoReply = (Done<Result<proto::Undone, Failure>>, Option<Undoable>);

pub struct MemoryService {
    torrents: Vec<TorrentInfo>,
    /// Each torrent's files, once its info is in, with what the pretend librqbit has of each.
    files: BTreeMap<TorrentId, Vec<File>>,
    /// Each torrent's lifecycle, pretend librqbit and disk.
    machines: BTreeMap<TorrentId, Torrent>,
    /// Commands sent and not handled yet, in the order they came.
    mailbox: Vec<Message>,
    /// The last file made on the pretend disk, so each one is another file.
    made: u64,
    /// The person's files a Delete left at their paths (#374), by path: a torrent made at one finds
    /// theirs there.
    left_behind: BTreeMap<PathBuf, Stamp>,
    /// The torrents whose details the snapshots carry.
    watching: Vec<TorrentId>,
    /// Seconds from [`Service::watch_details`] naming a torrent until its details come, as from a
    /// busy service.
    details_after: f64,
    /// When each watched torrent's details were asked for, until they come; filled in by the
    /// first poll after the ask, as for [`Timing`].
    details_asked: BTreeMap<TorrentId, Option<f64>>,
    /// The service's run: a restart is the next.
    epoch: u64,
    /// Changes in the torrents (the list and every torrent's details) and what Undo would undo this
    /// run, as the engine counts them: what's watched isn't one. Neither is it in the real service, whose snapshots
    /// have every watched torrent's details at once; the fake's slow details are its own, so their
    /// coming, or a new wait for some, is a change too. Otherwise one `(epoch, version, watching)`
    /// would be sent with and without them, against the protocol (#148).
    version: u64,
    /// The torrents as of `version`, the watched ones whose details are still on their way, and
    /// what Undo would undo.
    published: Option<Published>,
    /// Seconds a command's own snapshot and answer take, in turn: as with the real service, whose
    /// commands each run on a connection of their own, so they can land after newer snapshots
    /// from the stream, and out of order.
    stale_answers: f64,
    /// How long Delete's and Move to Trash's trashing takes; the torrents (by name) whose files the
    /// Trash refuses.
    trash_secs: f64,
    trash_refusing: BTreeSet<String>,
    /// Torrents whose drive has no Trash: their Delete fails for that reason ([`MemoryService::no_trash`]).
    no_trash: BTreeSet<String>,
    /// How many of the next Undos find the connection lost ([`MemoryService::losing_undos`]).
    lost_undos: usize,
    lost_setting_undos: usize,
    /// The torrents whose Delete moves some of their files and not the rest.
    trash_partly: BTreeSet<String>,
    /// The torrents (by name) whose undo can't be carried out: emptied from the Trash, say.
    undo_refusing: BTreeSet<String>,
    /// Commands handled, to take the next of [`STALE`]'s delays.
    commands: usize,
    /// Commands' snapshots and answers on their way.
    late: Vec<Late>,
    /// What tests read of the latest snapshot streamed.
    probe: Probe,
    /// Every snapshot sent, by `(epoch, version, watching)`: the protocol says those fix it, as
    /// the real service's `for_client` does, and the app relies on it.
    #[cfg(test)]
    sent: BTreeMap<(u64, u64, Vec<TorrentId>), Snapshot>,
    /// The service's settings reset at its start, in every snapshot.
    reset: Vec<String>,
    /// Where the service kept the torrents' database aside at its start, in every snapshot.
    records_set_aside: Option<std::path::PathBuf>,
    /// The names of the torrents whose records the service couldn't read at its start, in every snapshot.
    records_unreadable: Vec<Option<String>>,
    /// The files whose parts the service couldn't keep, in every snapshot until changed.
    timings: Vec<Timing>,
    info_after: f64,
    /// Every add of a link fails, as one of a magnet nobody has would.
    rejecting_links: bool,
    /// Adds of these links fail.
    rejecting: BTreeSet<String>,
    v2_only: BTreeSet<String>,
    /// Seconds an add takes to be answered: of a magnet, info hash or file, and of a .torrent
    /// URL, which the real service downloads first.
    add_secs: f64,
    torrent_url_secs: f64,
    /// Adds sent and not done yet, in the order they came: each is done, and answered, once its
    /// time on the app clock has passed.
    adds: Vec<PendingAdd>,
    next_id: TorrentId,
    last_poll: Option<f64>,
    /// What the next poll hands over, after the listing: answers, in the order they were asked.
    incoming: Vec<Incoming>,
    changed: bool,
    /// The change is one the stream sends at once, as the real service's sends a change of the
    /// settings (a restart's new epoch with it) and a new subscription: not only after
    /// [`proto::SNAPSHOTS_EVERY`].
    at_once: bool,
    /// When on the app clock the stream last sent a snapshot: the next change waits for
    /// [`proto::SNAPSHOTS_EVERY`] after it, as the real service's stream does.
    streamed_at: Option<f64>,
    /// [`refusing_streams`](Self::refusing_streams)
    streams_refused: bool,
    /// [`unreadable_settings`](Self::unreadable_settings), until it's read once.
    settings_unreadable: Option<String>,
    /// The settings and their changes, as the service's machine decides them (#221), and what the
    /// pretend engine was last made to run with.
    settings: rules::State,
    running_with: rules::Settings,
    /// Folders a default destination can't be set to, and why.
    unreachable: BTreeMap<PathBuf, Unavailable>,
    /// Ports another program listens on.
    taken: BTreeSet<NonZeroU16>,
    /// A new port or UPnP fails, as when the torrents don't start again with them.
    restarts_fail: bool,
    /// Its count of changes of the settings ([`proto::Configured::at`]).
    settings_at: u64,
    /// Each torrent's destination, unless it's the default one.
    destinations: BTreeMap<TorrentId, PathBuf>,
    disk: Disk,
    /// What's free on the one disk every torrent downloads to.
    free_bytes: u64,
    /// Why peers on the internet likely can't connect ([`MemoryService::hard_to_reach`]).
    hard_to_reach: Option<proto::HardToReach>,
    saved_as: Vec<proto::SavedAs>,
    /// The app clock's 0, as an instant, for the seeding meters.
    epoch_instant: std::time::Instant,
    /// Undo's machine, the engine's own: the undo stack and each torrent's lane (`steps.rs`); the
    /// Undos asked for, handled at the next poll.
    undo: steps::Machine,
    world: ::undo::World,
    undos: Vec<Done<Result<proto::Undone, Failure>>>,
    /// An undo takes this long on the app clock to put back (instant by default), as the real
    /// service's does while it moves files.
    undo_secs: f64,
    /// Each command's steps and its answer, and each step's command.
    batches: BTreeMap<usize, steps::Batch>,
    batch_of: BTreeMap<(u64, TorrentId), usize>,
    next_batch: usize,
    /// The client waiting for each Undo, by the action it takes back, with what that action was when
    /// the Undo came.
    undo_replies: BTreeMap<u64, UndoReply>,
    /// How each part of an undo went so far, by the action it takes back.
    tallies: BTreeMap<u64, ::undo::Tally<Failure>>,
    /// Each step's part under way: when on the app clock it ends.
    due: BTreeMap<(u64, TorrentId), f64>,
    /// Answers to hand over at the next poll, each after its delay.
    ready: Vec<(Incoming, f64)>,
    /// How long a move takes on the app clock (`moving.rs`), the folders holding files of the
    /// torrents' already, those a move into fails, and the moves under way.
    move_secs: f64,
    /// How long the answer to which torrents of a Move clash takes on the app clock (none by default).
    clash_secs: f64,
    holding: BTreeSet<PathBuf>,
    /// Of those, the folders holding every file of each torrent, not only its first.
    holding_all: BTreeSet<PathBuf>,
    /// How many times the files of each folder holding them were written again.
    rewritten: BTreeMap<PathBuf, u64>,
    move_failing: BTreeMap<PathBuf, proto::NotMoved>,
    moving: BTreeMap<TorrentId, moving::Moving>,
    /// Paths something is at on the pretend disk, which a Rename never takes (`renaming.rs`).
    taken_on_disk: BTreeSet<PathBuf>,
    /// Torrents that are a folder holding one file ([`with_folder_of_one`](Self::with_folder_of_one)).
    folders_of_one: BTreeSet<TorrentId>,
    /// Folders the person made on the pretend disk ([`folder_on_disk`](MemoryService::folder_on_disk)).
    folders_on_disk: BTreeSet<PathBuf>,
    /// Places under way (`placing.rs`), by step and torrent: what undoes each, once its move's time
    /// is over.
    placing: BTreeMap<(u64, TorrentId), Left>,
}

/// A torrent that left the list, as it was before the command that took it off: what brings it
/// back.
#[derive(Clone)]
struct Left {
    action: UndoAction,
    info: TorrentInfo,
    files: Option<Vec<File>>,
    machine: Torrent,
    destination: Option<PathBuf>,
    timing: Option<Timing>,
    /// A Move to Trash (#151): the torrent never left the list, so `info` is only its id and name.
    trashed: Option<FilesTrashed>,
    /// A Rename (#331): the name it had on disk, which its undo gives back.
    renamed: Option<String>,
    /// A Place (#358): where each file it placed was, which its undo places it back at.
    placed: Option<BTreeMap<usize, proto::FilePath>>,
    /// A priority change (#1032): each file it changed with the priority it had, which its undo sets
    /// back.
    priorities: Option<Vec<(usize, Priority)>>,
}

/// What a Move to Trash changed: each file asked about with the priority it had, and what was at the
/// path of each it moved, with what librqbit had of it then.
#[derive(Clone)]
struct FilesTrashed {
    previous: Vec<(usize, Priority)>,
    moved: Vec<(usize, Stamp, u64)>,
}

impl PartialEq for Left {
    fn eq(&self, other: &Self) -> bool {
        (self.action, self.info.id) == (other.action, other.info.id)
    }
}

impl ::undo::Holds for Left {
    fn named(&self) -> (UndoAction, proto::Named) {
        (self.action, proto::Named { id: self.info.id, name: self.info.display_name().to_owned() })
    }
}

impl Left {
    fn undoable(&self, seq: u64) -> Undoable {
        let (action, torrent) = ::undo::Holds::named(self);
        Undoable { seq, action, torrents: vec![torrent] }
    }
}

/// A command in the mailbox: for these torrents, answered through `done` with those that failed.
struct Message {
    ids: Vec<TorrentId>,
    command: TorrentCommand,
    /// Each torrent's own Move, of a `Moves` (#270): its clash's choice and its new name.
    moves: BTreeMap<TorrentId, proto::MoveOf>,
    done: Done<Vec<(TorrentId, Failure)>>,
}

/// A torrent as the fake runs it: the shared lifecycle, and what's around it.
#[derive(Clone)]
struct Torrent {
    state: State,
    librqbit: Pretend,
    /// What's at each file's path, by index: `None`, nothing. A file named here was made or given
    /// at its path, which the engine's note of it says (#374).
    on_disk: BTreeMap<usize, Option<Stamp>>,
    /// The files at their paths that are the person's, not the torrent's (#374): a check finds too
    /// little of each, and nothing writes into them, as the engine's gate.
    theirs: BTreeSet<usize>,
    /// Those of `theirs` replaced by hand since a check last read them: the engine's note still names the
    /// file that was there (rule 3, #1157). Once a check reads one, no note names it.
    replaced: BTreeSet<usize>,
    /// What was at each file's path as the last check of it read it, as the engine's `last_read` (rule 2):
    /// empty until one has.
    last_read: BTreeMap<usize, Option<Stamp>>,
    /// Why its destination can't be reached, while it can't.
    unavailable: Option<Unavailable>,
    /// Its seeding round, and the pretend librqbit's upload counter, which starts again with it.
    meter: Meter,
    live_uploaded: u64,
}

/// What the pretend librqbit is doing with a torrent that has info.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Pretend {
    Stopped,
    Running,
    /// Since when on the app clock, filled in by the first poll after it starts.
    Checking {
        since: Option<f64>,
    },
    Failed,
}

impl Pretend {
    fn lib(self) -> Librqbit {
        match self {
            Pretend::Stopped => Librqbit::Stopped,
            Pretend::Running => Librqbit::Running,
            Pretend::Checking { .. } => Librqbit::Checking,
            Pretend::Failed => Librqbit::Failed,
        }
    }
}

/// What happens to the fake's files outside Phantom. Files set Off and torrents fetching info are
/// left alone, as by the real service.
#[derive(Debug, Clone, PartialEq)]
pub enum DiskChange {
    /// These files of the torrent, by index, are deleted.
    FilesDeleted { id: TorrentId, files: Vec<usize> },
    /// These files deleted from the torrent are put back as they were.
    FilesPutBack { id: TorrentId, files: Vec<usize> },
    /// The person puts files of their own at the paths of these files of the torrent (#374): only a
    /// check tells they aren't its own, which one running gets at once (rule 3). Only tests do so now.
    #[cfg_attr(not(test), allow(dead_code))]
    FilesReplaced { id: TorrentId, files: Vec<usize> },
    /// The torrent's destination can't be reached, for `reason`.
    DestinationGone { id: TorrentId, reason: Unavailable },
    /// The torrent's destination can be reached again.
    DestinationBack { id: TorrentId },
    /// The default destination can't be reached, for `reason`, or can again (#209): the next
    /// snapshot says why, and setting it is refused for it while it can't, as any folder
    /// [`unreachable`](MemoryService::unreachable) is.
    #[cfg_attr(not(test), allow(dead_code))]
    DefaultGone { reason: Unavailable },
    #[cfg_attr(not(test), allow(dead_code))]
    DefaultBack,
    /// What's free on the disk the torrents download to is this now (space freed, or filled).
    #[cfg_attr(not(test), allow(dead_code))]
    FreeBytes(u64),
    /// Not the disk, but from outside too: the service restarts, with every torrent as it was.
    /// Its snapshots are a new epoch, counted afresh.
    #[cfg_attr(not(test), allow(dead_code))]
    Restarted,
    /// Another client (`phantom settings set …`) changes a setting, or undoes the newest settings
    /// change (`phantom settings undo`), as the real service has them (#221).
    #[cfg_attr(not(test), allow(dead_code))]
    SetByAnother(Setting),
    #[cfg_attr(not(test), allow(dead_code))]
    UndoneByAnother,
    /// Another client removes a torrent (`phantom remove`), or undoes the top of the undo stack
    /// (`phantom undo`), as the real service has them (#255).
    #[cfg_attr(not(test), allow(dead_code))]
    RemovedByAnother(TorrentId),
    #[cfg_attr(not(test), allow(dead_code))]
    TorrentUndoneByAnother,
    /// From now, a new port or UPnP fails, or doesn't, as [`MemoryService::failing_restarts`].
    #[cfg_attr(not(test), allow(dead_code))]
    RestartsFailing(bool),
    /// The files a folder [`holding`](MemoryService::holding) has of the torrents' are written
    /// again: what a clash found there isn't what's there any more (#270).
    #[cfg_attr(not(test), allow(dead_code))]
    Rewritten(PathBuf),
}

/// How much of [`MemoryService::stale_answers`] each command takes, in turn.
const STALE: [f64; 3] = [2.0, 0.0, 1.0];

/// A command's snapshot, taken as it was handled, and its answer, due `after` seconds from the
/// poll that handled it.
struct Late {
    snapshot: Snapshot,
    answer: Incoming,
    since: f64,
    after: f64,
}

/// A command the fake was sent: the torrents it was for, and what it was.
type Sent = (Vec<TorrentId>, TorrentCommand);

/// The newest snapshot the fake sent, on its stream or with a command's answer, the commands it was
/// sent, how often it was asked to try again, and what its stream did, for tests to compare the
/// app with.
#[derive(Clone, Default)]
pub struct Probe(Arc<Mutex<Option<Snapshot>>>, Arc<Mutex<Vec<Sent>>>, Arc<std::sync::atomic::AtomicUsize>, Arc<Mutex<Stream>>);

/// What the fake's stream did by the last poll.
#[derive(Clone, Copy, Default)]
struct Stream {
    /// It holds a change back, or one is on its way to it (a command or an Undo not handled yet).
    holding: bool,
    /// How many snapshots it sent.
    #[cfg_attr(not(test), allow(dead_code))]
    sent: u64,
}

impl Probe {
    /// Keeps the newest snapshot of those handed over, the last of equals, as the app applies them.
    fn saw(&self, incoming: &[Incoming]) {
        let mut latest = self.0.lock().unwrap();
        for incoming in incoming {
            if let Incoming::Live(Live::Snapshot(snapshot)) = incoming
                && latest.as_ref().is_none_or(|l| (l.epoch, l.version) <= (snapshot.epoch, snapshot.version))
            {
                *latest = Some(snapshot.clone());
            }
        }
    }

    #[cfg(test)]
    pub fn latest(&self) -> Option<Snapshot> {
        self.0.lock().unwrap().clone()
    }

    /// Whether the stream holds a change back after the last poll, for [`proto::SNAPSHOTS_EVERY`]
    /// to pass since its last snapshot, or has one on its way (a command not handled yet).
    #[cfg(test)]
    pub fn holding(&self) -> bool {
        self.3.lock().unwrap().holding
    }

    /// How many snapshots the stream sent.
    #[cfg(test)]
    pub fn streamed(&self) -> u64 {
        self.3.lock().unwrap().sent
    }

    /// Every command sent, with the torrents it was for, in order.
    #[cfg(test)]
    pub fn commands(&self) -> Vec<(Vec<TorrentId>, TorrentCommand)> {
        self.1.lock().unwrap().clone()
    }

    /// How often [`Service::retry`] was called.
    #[cfg(test)]
    pub fn retries(&self) -> usize {
        self.2.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// The changes to the fake's disk, each due at a time on the app clock; a test can hold a handle
/// and change it while the app has the service. They apply at the first poll that's due.
#[derive(Clone, Default)]
pub struct Disk(Arc<Mutex<Vec<(f64, DiskChange)>>>);

impl Disk {
    /// `change` happens at the next poll.
    #[cfg(test)]
    pub fn change(&self, change: DiskChange) {
        self.0.lock().unwrap().push((0.0, change));
    }

    /// The changes due by `now`, in time order.
    fn due(&self, now: f64) -> Vec<DiskChange> {
        let mut changes = self.0.lock().unwrap();
        changes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let due = changes.iter().take_while(|(at, _)| *at <= now).count();
        changes.drain(..due).map(|(_, c)| c).collect()
    }
}

/// When a torrent fetching info gets it. Actions don't see the app clock, so `added_at` is
/// filled in by the first poll after the add.
#[derive(Clone)]
struct Timing {
    id: TorrentId,
    added_at: Option<f64>,
    info_after: f64,
}

/// An add on its way. `sent_at` is filled in by the first poll after it, as for [`Timing`].
struct PendingAdd {
    sources: Vec<AddRequest>,
    destination: Option<AbsolutePath>,
    done: Done<Vec<Result<Added, AddError>>>,
    sent_at: Option<f64>,
    secs: f64,
}

impl Default for MemoryService {
    fn default() -> Self {
        Self {
            torrents: Vec::new(),
            files: BTreeMap::new(),
            machines: BTreeMap::new(),
            mailbox: Vec::new(),
            made: 0,
            left_behind: BTreeMap::new(),
            watching: Vec::new(),
            details_after: 0.0,
            details_asked: BTreeMap::new(),
            epoch: 1,
            version: 0,
            published: None,
            stale_answers: 0.0,
            trash_secs: 0.0,
            trash_refusing: BTreeSet::new(),
            no_trash: BTreeSet::new(),
            lost_undos: 0,
            lost_setting_undos: 0,
            trash_partly: BTreeSet::new(),
            undo_refusing: BTreeSet::new(),
            commands: 0,
            late: Vec::new(),
            probe: Probe::default(),
            #[cfg(test)]
            sent: BTreeMap::new(),
            reset: Vec::new(),
            records_set_aside: None,
            records_unreadable: Vec::new(),
            timings: Vec::new(),
            info_after: 2.0,
            rejecting_links: false,
            rejecting: BTreeSet::new(),
            v2_only: BTreeSet::new(),
            add_secs: 0.0,
            torrent_url_secs: 0.0,
            adds: Vec::new(),
            next_id: 0,
            last_poll: None,
            incoming: vec![Incoming::Live(Live::Connection(Connection::Connected { since: std::time::Instant::now() }))],
            changed: true,
            at_once: false,
            streamed_at: None,
            streams_refused: false,
            settings_unreadable: None,
            settings: rules::State::new(initial_settings(), 1),
            running_with: initial_settings(),
            unreachable: BTreeMap::new(),
            taken: BTreeSet::new(),
            restarts_fail: false,
            settings_at: 1,
            destinations: BTreeMap::new(),
            disk: Disk::default(),
            free_bytes: 500 << 30,
            hard_to_reach: None,
            saved_as: Vec::new(),
            epoch_instant: std::time::Instant::now(),
            undo: Default::default(),
            world: Default::default(),
            undos: Vec::new(),
            undo_secs: 0.0,
            batches: BTreeMap::new(),
            batch_of: BTreeMap::new(),
            next_batch: 0,
            undo_replies: BTreeMap::new(),
            tallies: BTreeMap::new(),
            due: BTreeMap::new(),
            ready: Vec::new(),
            move_secs: 0.0,
            clash_secs: 0.0,
            holding: BTreeSet::new(),
            holding_all: BTreeSet::new(),
            rewritten: BTreeMap::new(),
            move_failing: BTreeMap::new(),
            moving: BTreeMap::new(),
            taken_on_disk: BTreeSet::new(),
            folders_of_one: BTreeSet::new(),
            folders_on_disk: BTreeSet::new(),
            placing: BTreeMap::new(),
        }
    }
}

impl MemoryService {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every add of a link fails, as one of a magnet nobody has would.
    pub fn rejecting_links(mut self) -> Self {
        self.rejecting_links = true;
        self
    }

    /// Delete and Move to Trash take `secs` on the app clock to move a torrent's files to the Trash;
    /// the list shows them done at once, and the command is answered after.
    pub fn trash_takes(mut self, secs: f64) -> Self {
        self.trash_secs = secs;
        self
    }

    /// Each undo takes `secs` on the app clock to put back; the list shows it back at once, and other
    /// torrents' undos go on beside it.
    pub fn undo_takes(mut self, secs: f64) -> Self {
        self.undo_secs = secs;
        self
    }

    /// The Trash refuses the files of the torrent named `name`, as a locked file: its Delete
    /// moves nothing, and fails.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn trash_refusing(mut self, name: &str) -> Self {
        self.trash_refusing.insert(name.to_owned());
        self
    }

    /// The drive of the torrent named `name` has no Trash: its Delete moves nothing and fails for
    /// that, as the engine's does (`KeptWhy::NoTrash`).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn no_trash(mut self, name: &str) -> Self {
        self.no_trash.insert(name.to_owned());
        self.trash_refusing.insert(name.to_owned());
        self
    }

    /// The connection is lost for the next `n` Undos: each is answered "lost" and touches nothing,
    /// so its entry stays on the stack.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn losing_undos(mut self, n: usize) -> Self {
        self.lost_undos = n;
        self
    }

    /// [`MemoryService::losing_undos`] for the next `n` settings undos: the change stays.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn losing_setting_undos(mut self, n: usize) -> Self {
        self.lost_setting_undos = n;
        self
    }

    /// The Trash moves some of the files of the torrent named `name` and refuses the rest: its
    /// Delete fails, and it stays partly deleted, as does a Move to Trash that moved its first file.
    /// What moved is on the undo stack, as the engine's (ADR 0008).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn trash_partly(mut self, name: &str) -> Self {
        self.trash_partly.insert(name.to_owned());
        self
    }

    /// The undo of the torrent named `name` can't be carried out: what it moved was emptied from the
    /// Trash.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn undo_refusing(mut self, name: &str) -> Self {
        self.undo_refusing.insert(name.to_owned());
        self
    }

    /// Adds of `link`, or of the file at that path, fail, as one of a magnet nobody has would.
    pub fn rejecting(mut self, link: &str) -> Self {
        self.rejecting.insert(link.to_owned());
        self
    }

    /// Adds of the file at the path `file` fail as one of a BitTorrent v2 only torrent would.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn v2_only(mut self, file: &str) -> Self {
        self.v2_only.insert(file.to_owned());
        self
    }

    /// Seconds an add takes to be answered (and to show in the list), as from a busy service:
    /// `secs` for a magnet, info hash or file, `torrent_url_secs` for a .torrent URL. 0: by the
    /// next poll.
    pub fn adds_after(mut self, secs: f64, torrent_url_secs: f64) -> Self {
        (self.add_secs, self.torrent_url_secs) = (secs, torrent_url_secs);
        self
    }

    /// Seconds from adding a magnet or URL until its info arrives; `f64::INFINITY` never.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn info_after(mut self, secs: f64) -> Self {
        self.info_after = secs;
        self
    }

    /// Seconds from watching a torrent until its details come; 0 by the next poll.
    pub fn details_after(mut self, secs: f64) -> Self {
        self.details_after = secs;
        self
    }

    /// A command's own snapshot and answer take `secs` times 2, 0 and 1 in turn, so they land late
    /// and out of order; 0: by the next poll.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn stale_answers(mut self, secs: f64) -> Self {
        self.stale_answers = secs;
        self
    }

    /// Every torrent seeded so far is wanted stopped: those running stop, so nothing changes until
    /// something is done to them.
    #[cfg(test)]
    pub fn paused(mut self) -> Self {
        let ids: Vec<TorrentId> = self.machines.keys().copied().collect();
        for id in ids {
            self.event(id, Event::Command(proto::Action::Pause));
            self.refresh(id);
        }
        self
    }

    /// Its torrents so far have no peers: one downloading gets nothing more until its status changes.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn stalled(mut self) -> Self {
        for t in &mut self.torrents {
            (t.download_bytes_per_sec, t.upload_bytes_per_sec, t.live_peers) = (0, 0, 0);
        }
        self
    }

    /// A handle to what the fake streamed last, for tests.
    #[cfg(test)]
    pub fn probe(&self) -> Probe {
        self.probe.clone()
    }

    /// The service reset these settings at its start, as `settings.json` had them invalid.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn with_reset(mut self, names: &[&str]) -> Self {
        self.reset = names.iter().map(|n| n.to_string()).collect();
        self
    }

    /// The service kept the torrents' database aside at `kept` at its start.
    pub fn with_records_set_aside(mut self, kept: &str) -> Self {
        self.records_set_aside = Some(kept.into());
        self
    }

    /// The service couldn't read these torrents' records at its start, by name.
    #[cfg(test)]
    pub fn with_records_unreadable(mut self, names: &[Option<&str>]) -> Self {
        self.records_unreadable = names.iter().map(|n| n.map(str::to_owned)).collect();
        self
    }

    /// The service saved files of torrents under other names.
    #[cfg(test)]
    pub fn with_saved_as(mut self, saved: proto::SavedAs) -> Self {
        self.saved_as.push(saved);
        self
    }

    /// Seeded torrents fetching info keep fetching, as in a screenshot of a slow magnet. The
    /// others are one file, named after the torrent, until [`with_files`](Self::with_files), and
    /// are in the phase their status says: Downloading, Seeding, Paused, Done, Checking,
    /// Destination unavailable or Error. Missing files come from [`with_missing`](Self::with_missing).
    pub fn with_torrents(mut self, torrents: Vec<TorrentInfo>) -> Self {
        self.next_id = torrents.iter().map(|t| t.id + 1).max().unwrap_or(0).max(self.next_id);
        for t in torrents {
            let (state, librqbit, unavailable) = seeded(&t.status);
            if let Some(content) = t.content {
                let name = t.name.clone().unwrap_or_default();
                let file = File {
                    original: None,
                    index: 0,
                    path: name.into(),
                    size_bytes: content.size_bytes,
                    progress_bytes: Some(content.progress_bytes.unwrap_or(0)),
                    priority: Priority::Normal,
                    missing: false,
                    mismatched: false,
                    on_disk: false,
                    too_big: None,
                };
                self.files.insert(t.id, vec![file]);
            }
            let on_disk = BTreeMap::new();
            self.machines.insert(
                t.id,
                Torrent {
                    state,
                    librqbit,
                    on_disk,
                    theirs: BTreeSet::new(),
                    replaced: BTreeSet::new(),
                    last_read: BTreeMap::new(),
                    unavailable,
                    meter: Meter::default(),
                    live_uploaded: 0,
                },
            );
            let id = t.id;
            self.torrents.push(t);
            self.make_files(id);
            self.refresh(id);
        }
        self
    }

    /// Gives torrent `id` these files, all on disk; its Size and progress follow from them.
    pub fn with_files(mut self, id: TorrentId, files: Vec<File>) -> Self {
        if self.torrents.iter().any(|t| t.id == id) {
            self.files.insert(id, files);
            if let Some(m) = self.machines.get_mut(&id) {
                m.on_disk.clear();
            }
            self.make_files(id);
            self.refresh(id);
        }
        self
    }

    /// Torrent `id` is a folder holding only `file` (#1426).
    #[cfg(test)]
    pub fn with_folder_of_one(mut self, id: TorrentId, file: File) -> Self {
        self.folders_of_one.insert(id);
        self.with_files(id, vec![file])
    }

    /// Torrent `id`'s files.
    #[cfg(test)]
    pub fn files_of(&self, id: TorrentId) -> Vec<File> {
        self.files.get(&id).cloned().unwrap_or_default()
    }

    /// Whether torrent `id` is a file, not a folder.
    fn is_file(&self, id: TorrentId) -> bool {
        self.files.get(&id).is_some_and(|files| self.are_file(id, files))
    }

    /// [`Self::is_file`], of a torrent with `files` that may be off the list: the one torrent with one file
    /// that's a folder is [`with_folder_of_one`](Self::with_folder_of_one)'s.
    fn are_file(&self, id: TorrentId, files: &[File]) -> bool {
        files.len() == 1 && !self.folders_of_one.contains(&id)
    }

    /// The files of torrent `id` at `indices` went missing from disk: it stops and is Missing
    /// files, and they show as missing with nothing downloaded, as with the real service.
    pub fn with_missing(mut self, id: TorrentId, indices: &[usize]) -> Self {
        self.change(DiskChange::FilesDeleted { id, files: indices.to_vec() });
        self
    }

    /// The person put their own files at the paths of torrent `id`'s files at `indices`, and a check that
    /// just ended found too little of them (#374): its files don't match, as with the real service.
    pub fn with_not_its_own(mut self, id: TorrentId, indices: &[usize]) -> Self {
        // Found so by a check, never seen running (where a size check would check it, rule 3).
        self.replaced(id, indices);
        self.keep_read(id);
        let judged = lifecycle::gate::judged(&self.read(id));
        self.event(id, Event::Observed(Observation::DontMatch { files: judged.dont_match }));
        self.refresh(id);
        self
    }

    /// `change` happens at `secs` on the app clock (0: at the first poll), e.g. files put back
    /// during a scene.
    pub fn at(self, secs: f64, change: DiskChange) -> Self {
        self.disk.0.lock().unwrap().push((secs, change));
        self
    }

    /// A handle to change the fake's disk once the app has it.
    #[cfg(test)]
    pub fn disk(&self) -> Disk {
        self.disk.clone()
    }

    fn change(&mut self, change: DiskChange) {
        let id = match change {
            DiskChange::Restarted => {
                self.started();
                // Nothing was read this run (rule 2).
                self.machines.values_mut().for_each(|m| m.last_read.clear());
                self.epoch += 1;
                (self.version, self.published) = (0, None);
                self.changed = true;
                // As the real service: a new epoch's first snapshot goes out at once.
                self.at_once = true;
                return;
            }
            DiskChange::SetByAnother(setting) => {
                let _ = self.change_setting(setting, None);
                return;
            }
            DiskChange::UndoneByAnother => {
                let _ = self.undo_setting_now();
                return;
            }
            // At once, as a change by hand is: in the same snapshot as another change made with it.
            DiskChange::RemovedByAnother(id) => {
                self.arrive_all(&[id], TorrentCommand::Remove, &BTreeMap::new(), Box::new(|_, _, _| {}));
                self.run_steps(self.last_poll.unwrap_or(0.0));
                return;
            }
            DiskChange::TorrentUndoneByAnother => {
                self.undos.push(Box::new(|_, _, _| {}));
                return;
            }
            DiskChange::RestartsFailing(failing) => {
                self.restarts_fail = failing;
                return;
            }
            DiskChange::Rewritten(folder) => {
                *self.rewritten.entry(folder).or_default() += 1;
                return;
            }
            DiskChange::DefaultGone { reason } => {
                self.unreachable.extend(self.stored().default_destination.clone().map(|folder| (folder.into_path_buf(), reason)));
                self.changed = true;
                return;
            }
            DiskChange::FreeBytes(bytes) => {
                self.free_bytes = bytes;
                self.changed = true;
                return;
            }
            DiskChange::DefaultBack => {
                if let Some(folder) = self.stored().default_destination.clone() {
                    self.unreachable.remove(&*folder);
                }
                self.changed = true;
                return;
            }
            DiskChange::FilesDeleted { id, files } => {
                self.on_disk(id, &files, |_| None);
                // One set Off is let go of, as the engine's (#276): librqbit has none of it.
                for f in self.files.get_mut(&id).into_iter().flatten().filter(|f| files.contains(&f.index) && f.priority == Priority::Off) {
                    f.progress_bytes = Some(0);
                }
                id
            }
            DiskChange::FilesPutBack { id, files } => {
                let mut made = self.made;
                self.on_disk(id, &files, |at| {
                    at.or_else(|| {
                        made += 1;
                        Some(made)
                    })
                });
                self.made = made;
                id
            }
            DiskChange::FilesReplaced { id, files } => {
                self.replaced(id, &files);
                if let Some(m) = self.machines.get_mut(&id) {
                    m.replaced.extend(&files);
                }
                id
            }
            DiskChange::DestinationGone { id, reason } => {
                self.reach(id, Some(reason));
                id
            }
            DiskChange::DestinationBack { id } => {
                self.reach(id, None);
                id
            }
        };
        self.size_check(id);
        self.changed = true;
    }

    /// The person's files put at torrent `id`'s `files`' paths.
    fn replaced(&mut self, id: TorrentId, files: &[usize]) {
        let mut made = self.made;
        self.on_disk(id, files, |_| {
            made += 1;
            Some(made)
        });
        self.made = made;
        if let Some(m) = self.machines.get_mut(&id) {
            m.theirs.extend(files);
        }
    }

    /// What's at the paths of torrent `id`'s files at `indices`: the file made (by number) that's
    /// there, from what was. A file put back is as it was: librqbit had what it holds.
    fn on_disk(&mut self, id: TorrentId, indices: &[usize], at: impl FnMut(Option<u64>) -> Option<u64>) {
        let (Some(m), Some(files)) = (self.machines.get_mut(&id), self.files.get(&id)) else { return };
        let mut at = at;
        for f in files.iter().filter(|f| indices.contains(&f.index)) {
            let now = at(m.on_disk.get(&f.index).copied().flatten().map(|s| s.inode));
            m.on_disk.insert(f.index, now.map(|n| file_stamp(n, f)));
        }
    }

    /// Torrent `id`'s destination can't be reached, for `reason`, or can again.
    fn reach(&mut self, id: TorrentId, reason: Option<Unavailable>) {
        if self.files.contains_key(&id)
            && let Some(m) = self.machines.get_mut(&id)
        {
            m.unavailable = reason;
        }
    }

    /// Every file of torrent `id` that isn't on disk is made, as librqbit does when it adds one.
    fn make_files(&mut self, id: TorrentId) {
        self.find_files(id);
        self.make(id, |_, at| at.is_none_or(Option::is_none));
    }

    /// The files at torrent `id`'s paths already, the person's, which a Delete left there: theirs, not made.
    /// Whether there are any.
    fn find_files(&mut self, id: TorrentId) -> bool {
        let destination = self.destinations.get(&id).cloned().unwrap_or_else(downloads);
        let (Some(m), Some(files)) = (self.machines.get_mut(&id), self.files.get(&id)) else { return false };
        let mut found = false;
        for f in files.iter() {
            if m.on_disk.get(&f.index).is_none_or(Option::is_none)
                && let Some(stamp) = self.left_behind.remove(&destination.join(&f.path))
            {
                m.on_disk.insert(f.index, Some(stamp));
                m.theirs.insert(f.index);
                found = true;
            }
        }
        found
    }

    /// Makes those of torrent `id`'s files that `which` says, by what's known to be at each one's path.
    fn make(&mut self, id: TorrentId, which: impl Fn(&File, Option<&Option<Stamp>>) -> bool) {
        let (Some(m), Some(files)) = (self.machines.get_mut(&id), self.files.get(&id)) else { return };
        for f in files {
            if which(f, m.on_disk.get(&f.index)) {
                self.made += 1;
                m.on_disk.insert(f.index, Some(file_stamp(self.made, f)));
            }
        }
    }

    /// Torrent `id` was added into `folder`.
    pub fn with_destination(mut self, id: TorrentId, folder: PathBuf) -> Self {
        self.destinations.insert(id, proto::platform::native(folder));
        for i in 0..self.torrents.len() {
            let location = self.location(&self.torrents[i]);
            self.torrents[i].location = location;
        }
        self
    }

    /// Where adds that name no destination go; `None`: they're refused, so the app asks first.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn with_default_destination(self, folder: Option<PathBuf>) -> Self {
        let folder = folder.map(|f| AbsolutePath::new(proto::platform::native(f)).expect("absolute"));
        self.configured(|settings| settings.default_destination = folder)
    }

    /// Settings as `settings.json` had them at the start: the engine runs with them.
    fn configured(mut self, set: impl FnOnce(&mut rules::Settings)) -> Self {
        set(&mut self.settings.settings);
        self.running_with = self.settings.settings.clone();
        self
    }

    /// The settings as kept.
    fn stored(&self) -> &rules::Settings {
        &self.settings.settings
    }

    /// `bytes` free on the disk every torrent downloads to (500 GiB unless said).
    pub fn with_free_space(mut self, bytes: u64) -> Self {
        self.free_bytes = bytes;
        self
    }

    /// Peers on the internet likely can't connect, for `cause`.
    pub fn hard_to_reach(mut self, cause: proto::HardToReach) -> Self {
        self.hard_to_reach = Some(cause);
        self
    }

    /// The one disk, as the service sends it: each torrent that counts there
    /// ([`lifecycle::counts`]: wanted running, its destination not unavailable), with info,
    /// needing what's left of the files it gets. Its files are taken to be sparse, as on APFS:
    /// what's left isn't on disk yet. A check keeps what each file has, so never raises it.
    fn volumes(&self) -> Vec<Volume> {
        let needs = self.torrents.iter().filter_map(|t| {
            self.machines.get(&t.id).filter(|m| lifecycle::counts(&m.state))?;
            let content = t.content?;
            let bytes = content.size_bytes.saturating_sub(content.progress_bytes.unwrap_or(0));
            (bytes > 0).then_some(Needs { id: t.id, bytes })
        });
        let needs: Vec<Needs> = needs.collect();
        if needs.is_empty() {
            return Vec::new();
        }
        vec![Volume {
            mount: proto::platform::test_path("/System/Volumes/Data"),
            name: "Macintosh HD".into(),
            free_bytes: Some(self.free_bytes),
            needs,
        }]
    }

    /// When a finished torrent stops seeding, as if set.
    pub fn with_seeding(self, limits: proto::SeedingLimits) -> Self {
        self.configured(|settings| settings.seeding = limits)
    }

    /// Setting `folder` as the default destination is refused, for `reason`; an undo back to it
    /// sets it all the same, and says why it can't be reached.
    pub fn unreachable(mut self, folder: impl Into<PathBuf>, reason: Unavailable) -> Self {
        self.unreachable.insert(proto::platform::native(folder.into()), reason);
        self
    }

    /// Another program listens on `port`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn port_taken(mut self, port: u16) -> Self {
        self.taken.extend(NonZeroU16::new(port));
        self
    }

    /// It refuses every file's URL to stream from.
    #[cfg(test)]
    pub fn refusing_streams(mut self) -> Self {
        self.streams_refused = true;
        self
    }

    /// The first read of its settings fails, saying `why`.
    #[cfg(test)]
    pub fn unreadable_settings(mut self, why: &str) -> Self {
        self.settings_unreadable = Some(why.to_owned());
        self
    }

    /// A new port or UPnP fails, changing nothing, as when the torrents don't start again with them.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn failing_restarts(mut self) -> Self {
        self.restarts_fail = true;
        self
    }

    /// Its settings as the real service answers them: the port it listens on is what the engine
    /// started with decided, on the port, or, while another program has a pinned one, on a
    /// temporary port.
    fn current_settings(&self) -> Settings {
        self.stored().for_clients(self.starting(self.running_with.listen_port), self.default_unavailable())
    }

    /// Why the default destination can't be reached, while there is one and it can't.
    fn default_unavailable(&self) -> Option<Unavailable> {
        self.stored().default_destination.as_ref().and_then(|folder| self.unreachable.get(&**folder).cloned())
    }

    /// What an engine starting with the port `saved` listens on: another program may have it, and
    /// the port the OS would give is the highest one free.
    fn starting(&self, saved: Option<ListenPort>) -> Listening {
        let free = saved.is_some_and(|p| !self.taken.contains(&p.port()));
        let fresh = (1..=u16::MAX).rev().filter_map(NonZeroU16::new).find(|p| !self.taken.contains(p)).expect("a free port");
        port::start(saved, free, fresh)
    }

    /// The engine started (again): its port decided, as the service's.
    fn started(&mut self) {
        let started = rules::Observed::Started(self.starting(self.stored().listen_port).port);
        self.settings = rules::decide(&self.settings, &rules::Event::Observed(started)).expect("never refused");
        self.running_with.listen_port = self.stored().listen_port;
    }

    /// Decides `event` for torrent `id`, then makes the pretend librqbit match; once its phase
    /// changes, it's size-checked, and that's decided too, as by the engine's actor.
    fn event(&mut self, id: TorrentId, event: Event) {
        let mut event = event;
        loop {
            let Some(m) = self.machines.get_mut(&id) else { return };
            let before = m.state.phase.clone();
            let Ok(next) = lifecycle::decide(&m.state, &event) else { return };
            m.meter.wants_changed(m.state.wants, next.wants);
            m.state = next;
            self.carry_out(id);
            self.changed = true;
            let moved = self.machines.get(&id).is_some_and(|m| m.state.phase != before);
            match self.size_checked(id) {
                Some(seen) if moved => event = Event::Observed(seen),
                _ => return,
            }
        }
    }

    /// Makes the pretend librqbit match the torrent, as the engine makes librqbit.
    fn carry_out(&mut self, id: TorrentId) {
        if !self.files.contains_key(&id) {
            return;
        }
        let Some(m) = self.machines.get_mut(&id) else { return };
        let todo = lifecycle::next(&m.state, m.librqbit.lib());
        if matches!(todo, Some(Do::Start | Do::AddAgain)) {
            m.live_uploaded = 0;
            m.meter.librqbit_started();
        }
        match todo {
            None => {}
            Some(Do::Start) => {
                m.librqbit = Pretend::Running;
                // The files it gets are made as it starts, as the engine's: one added paused has none till then.
                self.make(id, |f, at| f.priority.gets() && at.is_none());
            }
            Some(Do::Stop) => m.librqbit = Pretend::Stopped,
            Some(Do::AddAgain) => {
                // Added again it makes the files that aren't there, empty, and checks them.
                for f in self.files.get_mut(&id).into_iter().flatten() {
                    if m.on_disk.get(&f.index).is_none_or(Option::is_none) {
                        f.progress_bytes = Some(0);
                    }
                }
                self.make_files(id);
                let m = self.machines.get_mut(&id).expect("just found");
                m.librqbit = Pretend::Checking { since: None };
                m.state = lifecycle::decide(&m.state, &Event::Observed(Observation::AddedAgain)).expect("never refused");
            }
        }
    }

    /// Size-checks torrent `id` and decides what that finds.
    fn size_check(&mut self, id: TorrentId) {
        if let Some(seen) = self.size_checked(id) {
            self.event(id, Event::Observed(seen));
        }
    }

    /// What a size check finds, as the engine's: its destination out of reach, or the files it's
    /// getting and what's at each path; nothing while it's checked, or without info.
    fn size_checked(&self, id: TorrentId) -> Option<Observation> {
        let (m, files) = (self.machines.get(&id)?, self.files.get(&id)?);
        if let Some(reason) = &m.unavailable {
            return Some(Observation::DestinationGone { reason: reason.clone() });
        }
        if matches!(m.librqbit, Pretend::Checking { .. }) {
            return None;
        }
        let found = files.iter().filter(|f| f.priority.gets()).map(|f| {
            let file =
                Expected { index: f.index, path: f.path.clone(), size_bytes: f.size_bytes, progress_bytes: f.progress_bytes.unwrap_or(0) };
            // One the pretend disk had is the torrent's, open for writing as the engine's are.
            let found = lifecycle::disk::Found::of(file, m.on_disk.get(&f.index).copied().flatten());
            // A file it made or was given at its path is noted, as the engine's (#374): one noted and
            // gone is missing, whatever was had of it (#385).
            let noted = match m.on_disk.get(&f.index) {
                // The person's, put where the torrent's was: its note names the file that was, until a
                // check reads the one there and no note names it.
                Some(Some(_)) if m.replaced.contains(&f.index) => lifecycle::disk::Noted::Differs,
                Some(Some(_)) if m.theirs.contains(&f.index) => lifecycle::disk::Noted::None,
                None => lifecycle::disk::Noted::None,
                Some(Some(_)) => lifecycle::disk::Noted::Same,
                Some(None) => lifecycle::disk::Noted::Differs,
            };
            let changed = m.last_read.get(&f.index).is_some_and(|read| *read != found.at);
            (f.index, lifecycle::disk::Found { noted, changed, ..found })
        });
        // No edit in place while away, no pieces kept aside: a destination back is checked, as before.
        Some(Observation::Files(Found { files: found.collect(), as_kept: false, pieces: false }))
    }

    /// The snapshot of now, built for what's watched: the details of those watched that came
    /// (slow ones haven't). A change in the torrents, or in which details are on their way,
    /// counts up the version.
    fn snapshot(&mut self) -> Snapshot {
        let torrents = self.listing();
        let all = torrents.iter().filter_map(|t| self.details(t.id)).collect();
        let undo = self.undo.stacked();
        let left: Vec<proto::Left> = self.undo.why_left().cloned().collect();
        let unavailable = self.default_unavailable();
        let now = Some((
            torrents.clone(),
            all,
            self.details_asked.keys().copied().collect(),
            undo.clone(),
            left.clone(),
            unavailable.clone(),
            self.free_bytes,
            self.hard_to_reach,
        ));
        if self.published != now {
            self.version += 1;
            self.published = now;
        }
        let came = self.watching.iter().filter(|id| !self.details_asked.contains_key(id));
        let details = came.filter_map(|&id| self.details(id)).collect();
        let snapshot = Snapshot {
            epoch: self.epoch,
            version: self.version,
            watching: self.watching.clone(),
            torrents,
            details,
            start: proto::StartReport {
                reset: self.reset.clone(),
                records_set_aside: self.records_set_aside.clone(),
                records_unreadable: self.records_unreadable.clone(),
            },
            volumes: self.volumes(),
            undo,
            left,
            default_destination_unavailable: unavailable,
            hard_to_reach: self.hard_to_reach,
            saved_as: self.saved_as.clone(),
            settings: Some(proto::Configured {
                at: self.settings_at,
                settings: self.current_settings(),
                changes: self.settings.changes.listed(),
            }),
        };
        #[cfg(test)]
        self.keeps_the_protocol(&snapshot);
        snapshot
    }

    /// The protocol's promise: one snapshot per `(epoch, version, watching)`, but for its settings,
    /// which go by their own `at`. Two that differ under one key would let the app take an older
    /// one for the latest (#148).
    #[cfg(test)]
    fn keeps_the_protocol(&mut self, snapshot: &Snapshot) {
        let key = (snapshot.epoch, snapshot.version, snapshot.watching.clone());
        let torrents = Snapshot { settings: None, ..snapshot.clone() };
        let first = self.sent.entry(key).or_insert_with(|| torrents.clone());
        assert_eq!(*first, torrents, "two different snapshots for one (epoch, version, watching)");
    }

    /// `setting`, as `SetSetting` `by` the client's id, decided by the service's machine. The
    /// settings now.
    fn change_setting(&mut self, setting: Setting, by: Option<u64>) -> Result<proto::SettingSet, Failure> {
        let mut after = self.settings.clone();
        let change = after.set(setting, by, |folder| self.unreachable.get(&**folder).cloned()).map_err(Failure::Refused)?;
        self.run_with(after)?;
        Ok(proto::SettingSet { settings: self.current_settings(), change, at: self.settings_at })
    }

    /// Takes back the newest settings change, as `UndoSetting`: taken off first, so one whose
    /// restart fails is dropped all the same.
    fn undo_setting_now(&mut self) -> Result<proto::SettingUndone, Failure> {
        let mut after = self.settings.clone();
        let change = after.undo().map_err(Failure::Refused)?;
        if let Err(failed) = self.run_with(after.clone()) {
            self.settings.changes = after.changes;
            self.settings_changed(false);
            return Err(failed);
        }
        Ok(proto::SettingUndone { change, settings: self.current_settings() })
    }

    /// Carries out what the machine says makes the pretend engine run with `after`, which then
    /// are the settings. A restart fails while [`failing_restarts`](Self::failing_restarts), and
    /// leaves them as they were: the real service stops instead, which the fake doesn't.
    fn run_with(&mut self, after: rules::State) -> Result<(), Failure> {
        let mut world = self.running_with.clone();
        let on = self.starting(world.listen_port).on;
        let mut restarted = false;
        while let Some(todo) = rules::next(&after, &world, on) {
            if todo == rules::Do::Restart {
                if self.restarts_fail {
                    return Err(Failure::Failed(proto::ServiceError::NotRestarted { detail: "no room".into() }));
                }
                restarted = true;
            }
            world = rules::carried_out(&world, &todo, &after);
        }
        self.running_with = after.settings.clone();
        self.settings = after;
        self.settings_changed(restarted);
        Ok(())
    }

    /// The settings changed: every client hears of it; a new port or UPnP started the engine again,
    /// so its snapshots are a new epoch.
    fn settings_changed(&mut self, restarted: bool) {
        self.settings_at += 1;
        self.changed = true;
        self.at_once = true;
        if restarted {
            self.change(DiskChange::Restarted);
        }
    }

    /// A check of torrent `id` just read what's at each of its files' paths.
    fn keep_read(&mut self, id: TorrentId) {
        let (Some(m), Some(files)) = (self.machines.get_mut(&id), self.files.get(&id)) else { return };
        m.last_read = files.iter().map(|f| (f.index, m.on_disk.get(&f.index).copied().flatten())).collect();
        m.replaced.clear();
    }

    /// The files of torrent `id` it has found missing, by index.
    fn missing(&self, id: TorrentId) -> BTreeSet<usize> {
        self.machines.get(&id).map(|m| m.state.phase.missing_files()).unwrap_or_default()
    }

    /// The person's files of torrent `id` that don't match, each below the folder the torrent was added
    /// into: its own folder or, for a torrent that is a file, the file's name in front.
    fn yours(&self, id: TorrentId) -> Vec<PathBuf> {
        let (Some(files), Some(t)) = (self.files.get(&id), self.torrents.iter().find(|t| t.id == id)) else { return Vec::new() };
        let mismatched = self.mismatched(id);
        let named = |path: &Path| match self.is_file(id) {
            true => PathBuf::from(path),
            false => Path::new(t.display_name()).join(path),
        };
        files.iter().filter(|f| mismatched.contains(&f.index)).map(|f| named(&f.path)).collect()
    }

    /// The files of torrent `id` that aren't its own (#374), by index.
    fn mismatched(&self, id: TorrentId) -> BTreeSet<usize> {
        self.machines.get(&id).map(|m| m.state.phase.mismatched()).unwrap_or_default()
    }

    /// Each of torrent `id`'s files, by index, at whose path another torrent's own file is (the pretend
    /// disk's: one it has there that isn't the person's), with that torrent and the path.
    fn used_by_others(&self, id: TorrentId) -> BTreeMap<usize, (proto::Named, AbsolutePath)> {
        let at = |id: TorrentId, f: &File| self.place(id).join(&f.path);
        let Some(files) = self.files.get(&id) else { return BTreeMap::new() };
        let mut used = BTreeMap::new();
        for f in files {
            let path = at(id, f);
            let other = self.torrents.iter().filter(|t| t.id != id).find(|t| {
                let (Some(m), Some(theirs)) = (self.machines.get(&t.id), self.files.get(&t.id)) else { return false };
                theirs
                    .iter()
                    .any(|g| at(t.id, g) == path && m.on_disk.get(&g.index).is_some_and(Option::is_some) && !m.theirs.contains(&g.index))
            });
            if let (Some(other), Ok(path)) = (other, AbsolutePath::new(path)) {
                used.insert(f.index, (proto::Named { id: other.id, name: other.display_name().to_owned() }, path));
            }
        }
        used
    }

    /// What a check of torrent `id` ending now finds of each of its files, from the pretend disk: the
    /// torrent's own is the one noted, the person's holds none of its pieces.
    fn read(&self, id: TorrentId) -> BTreeMap<usize, lifecycle::gate::Read> {
        let (Some(m), Some(files)) = (self.machines.get(&id), self.files.get(&id)) else { return BTreeMap::new() };
        let missing = self.missing(id);
        files
            .iter()
            .map(|f| {
                let theirs = m.theirs.contains(&f.index);
                let at = match m.on_disk.get(&f.index) {
                    Some(Some(stamp)) => {
                        let noted = if theirs { lifecycle::disk::Noted::None } else { lifecycle::disk::Noted::Same };
                        lifecycle::gate::At::File { noted, empty: stamp.len == 0 }
                    }
                    Some(None) | None => lifecycle::gate::At::Nothing,
                };
                // The pretend disk has no pieces: a file had any of is had whole or not at all, as one
                // piece standing for them all. The torrent's own holds it; the person's holds other bytes.
                let found = lifecycle::gate::Found { matches: !theirs && f.progress_bytes > Some(0), other: theirs, shared: false };
                let read = lifecycle::gate::Read { gets: f.priority.gets(), missing: missing.contains(&f.index), at, found };
                (f.index, read)
            })
            .collect()
    }

    /// Torrent `id`'s Status and actions, from its lifecycle, and its sizes and progress, from its
    /// files; its speeds follow its Status when that changes.
    fn refresh(&mut self, id: TorrentId) {
        let files = self.files.get(&id).map(Vec::as_slice).unwrap_or_default();
        let shown = (!files.is_empty()).then(|| self.counted(id, files, None).1.bytes());
        let Some(idx) = self.torrents.iter().position(|t| t.id == id) else { return };
        let (t, Some(m)) = (&mut self.torrents[idx], self.machines.get(&id)) else { return };
        if let Some(progress) = shown {
            sync(t, files, progress);
        }
        let normal = || files.iter().filter(|f| f.priority.gets());
        let complete = normal().all(|f| f.progress_bytes == Some(f.size_bytes));
        // Not listed while it's leaving: as it was.
        let Some(status) = m.state.status(complete) else { return };
        if status != t.status {
            (t.download_bytes_per_sec, t.upload_bytes_per_sec, t.live_peers) = match status {
                Status::Downloading => (DOWNLOAD_SPEED, 0, 12),
                Status::Seeding => (0, SEED_SPEED, 12),
                _ => (0, 0, 0),
            };
            t.status = status;
        }
        t.actions = m.state.actions();
        let location = self.location(&self.torrents[idx]);
        self.torrents[idx].location = location;
    }

    /// Where torrent `t` is on disk: the file itself for a torrent that is a file, its own folder otherwise.
    fn location(&self, t: &TorrentInfo) -> Option<AbsolutePath> {
        let files = self.files.get(&t.id)?;
        let location = match self.is_file(t.id) {
            true => self.place(t.id).join(&files.first()?.path),
            false => self.place(t.id),
        };
        AbsolutePath::new(location).ok()
    }

    /// The folder torrent `id`'s files' paths are in: its destination for a torrent that is a file, its own
    /// folder there otherwise.
    fn place(&self, id: TorrentId) -> PathBuf {
        let destination = self.destinations.get(&id).cloned().unwrap_or_else(downloads);
        match self.torrents.iter().find(|t| t.id == id) {
            Some(t) if self.files.contains_key(&id) && !self.is_file(id) => destination.join(t.display_name()),
            _ => destination,
        }
    }

    /// Torrent `id`'s details as clients see them: none while an Undo brings it back, its files'
    /// priorities as the steps on its lane make them.
    fn details(&self, id: TorrentId) -> Option<Details> {
        let t = self.torrents.iter().find(|t| t.id == id)?;
        let ::undo::view::Shown { was: None, priorities, .. } = self.shown(id)? else { return None };
        let files: Vec<File> = self
            .files
            .get(&id)?
            .iter()
            .map(|f| File { priority: priorities.get(&f.index).copied().unwrap_or(f.priority), ..f.clone() })
            .collect();
        let (missing, theirs) = (self.missing(id), self.mismatched(id));
        let (shown, _) = self.counted(id, &files, None);
        let files = files
            .iter()
            .zip(shown)
            .map(|(f, progress_bytes)| {
                let (gone, mismatched) = (missing.contains(&f.index), theirs.contains(&f.index));
                File { missing: gone, mismatched, progress_bytes, on_disk: self.there(id, f.index), ..f.clone() }
            })
            .collect();
        // Its drive tells no case apart.
        Some(Details { id, is_file: self.is_file(id), files, location: self.location(t)?, tells_cases: false })
    }

    /// A pretend URL to stream file `file` of torrent `id` from, where the service gives one.
    fn stream_url(&self, id: TorrentId, file: usize) -> Result<Option<proto::StreamUrl>, TorrentRefusal> {
        let (Some(shown), Some(machine)) = (self.shown(id), self.machines.get(&id)) else { return Err(TorrentRefusal::NotInList) };
        let files = self.files.get(&id).ok_or(TorrentRefusal::NoInfoYet)?;
        let f = files.iter().find(|f| f.index == file).ok_or(TorrentRefusal::NoFile { index: file })?;
        let whole = f.progress_bytes.is_some_and(|had| had >= f.size_bytes);
        let opens = lifecycle::streaming::opens(&machine.state, &lifecycle::streaming::File { path: &f.path, priority: f.priority, whole });
        Ok((opens && shown.was.is_none()).then(|| proto::StreamUrl::new(format!("http://127.0.0.1:51414/{id}/{file}"))))
    }

    /// Whether file `index` of torrent `id` is on the pretend disk.
    fn there(&self, id: TorrentId, index: usize) -> bool {
        self.machines.get(&id).is_some_and(|m| m.on_disk.get(&index).is_some_and(Option::is_some))
    }

    /// What's shown had of each of torrent `id`'s `files` (with the priorities shown), and its bar, as
    /// [`lifecycle::counting`] decides from what the fake knows, its lifecycle `shown` as that if
    /// given: none of a halted one. It keeps no notes: none differs. Its pretend check reads at once
    /// what it has.
    pub(super) fn counted(&self, id: TorrentId, files: &[File], shown: Option<&State>) -> (Vec<Option<u64>>, counting::Shown) {
        let m = self.machines.get(&id);
        let state = shown.or(m.map(|m| &m.state));
        let (missing, theirs) = (self.missing(id), self.mismatched(id));
        let had = |f: &File| f.progress_bytes.unwrap_or(0);
        let normal: u64 = files.iter().filter(|f| f.priority.gets()).map(had).sum();
        let check = match (state, m.map(|m| m.librqbit)) {
            (Some(s), Some(Pretend::Checking { .. })) if s.status(false) == Some(Status::Checking) => {
                counting::Check::UnderWay { checked: normal }
            }
            (Some(s), _) if s.status(false) == Some(Status::Checking) => counting::Check::Due,
            (Some(_) | None, _) => counting::Check::Done,
        };
        let facts: Vec<counting::File> = files
            .iter()
            .map(|f| counting::File {
                size: f.size_bytes,
                had: had(f),
                wanted: f.priority,
                at: match () {
                    () if missing.contains(&f.index) => counting::At::Missing,
                    () if theirs.contains(&f.index) => counting::At::NotItsOwn,
                    // Set Off and gone (to the Trash for an undo, say): let go of, as the engine's.
                    () if f.priority == Priority::Off && !self.there(id, f.index) => counting::At::LetGo,
                    () => counting::At::Present,
                },
                note: counting::Note::Same,
            })
            .collect();
        let halted = state.is_some_and(|s| s.halted().is_some());
        let counted = counting::counted(&counting::Torrent { halted, check, librqbit: counting::Held::Holds, files: &facts });
        (counted.files, counted.progress)
    }

    fn torrent_mut(&mut self, id: TorrentId) -> Option<&mut TorrentInfo> {
        self.torrents.iter_mut().find(|t| t.id == id)
    }

    fn new_torrent(&mut self, name: Option<String>, info_hash: Option<String>) -> TorrentInfo {
        let id = self.next_id;
        self.next_id += 1;
        TorrentInfo {
            id,
            info_hash: info_hash.unwrap_or_else(|| format!("{id:040x}")),
            name,
            status: Status::FetchingInfo,
            actions: proto::Actions::default(),
            content: None,
            uploaded_bytes: 0,
            download_bytes_per_sec: 0,
            upload_bytes_per_sec: 0,
            live_peers: 0,
            original_name: None,
            trackers: Vec::new(),
            location: None,
        }
    }

    fn advance(&mut self, now: f64, dt: f64) {
        let ids: Vec<TorrentId> = self.torrents.iter().map(|t| t.id).collect();
        for &id in &ids {
            self.refresh(id);
        }
        for t in &mut self.torrents {
            if !matches!(t.status, Status::Downloading | Status::Seeding) {
                continue;
            }
            if t.status == Status::Downloading {
                let files = self.files.entry(t.id).or_default();
                let mut got = (t.download_bytes_per_sec as f64 * dt) as u64;
                for f in files.iter_mut().filter(|f| f.priority.gets()) {
                    let had = f.progress_bytes.get_or_insert(0);
                    let more = got.min(f.size_bytes - *had);
                    *had += more;
                    got -= more;
                }
            }
            t.uploaded_bytes += (t.upload_bytes_per_sec as f64 * dt) as u64;
            self.changed = true;
        }

        // Seeding is counted, and stops at a limit, as the engine does it.
        let limits = lifecycle::seeding::Limits::from(self.running_with.seeding);
        let mut reached = Vec::new();
        for t in &self.torrents {
            let Some(m) = self.machines.get_mut(&t.id) else { continue };
            m.live_uploaded += (t.upload_bytes_per_sec as f64 * dt) as u64;
            let size = t.content.map_or(0, |c| c.size_bytes);
            let at = self.epoch_instant + std::time::Duration::from_secs_f64(now);
            if let Some(limit) = m.meter.poll(m.live_uploaded, &t.status, size, &limits, at) {
                reached.push((t.id, limit));
            }
        }
        for (id, limit) in reached {
            self.event(id, Event::Observed(Observation::LimitReached(limit)));
            self.refresh(id);
        }

        // Checks that took long enough end: librqbit has what the files hold.
        let mut ended = Vec::new();
        for (&id, m) in &mut self.machines {
            if let Pretend::Checking { since } = &mut m.librqbit
                && now - *since.get_or_insert(now) >= CHECK_SECS
            {
                m.librqbit = Pretend::Stopped;
                ended.push(id);
            }
        }
        for id in ended {
            self.event(id, Event::Observed(Observation::Idle));
            self.keep_read(id);
            // As the engine's: what the check found other bytes in, or no piece of, at its path, isn't its own (#374).
            let judged = lifecycle::gate::judged(&self.read(id));
            self.event(id, Event::Observed(Observation::DontMatch { files: judged.dont_match }));
        }

        for timing in &mut self.timings {
            timing.added_at.get_or_insert(now);
        }
        let due: Vec<TorrentId> =
            self.timings.iter().filter(|t| t.added_at.is_some_and(|at| now - at >= t.info_after)).map(|t| t.id).collect();
        self.timings.retain(|t| !due.contains(&t.id));
        for id in due {
            self.info_arrived(id);
        }
        for &id in &ids {
            self.refresh(id);
        }
    }

    /// Torrent `id`'s info is in: one file, named after it, on disk; stopped until its lifecycle
    /// starts it, as wanted.
    fn info_arrived(&mut self, id: TorrentId) {
        let Some(t) = self.torrent_mut(id) else { return };
        let files = start_downloading(t);
        self.files.insert(id, files);
        if let Some(m) = self.machines.get_mut(&id) {
            m.librqbit = Pretend::Stopped;
        }
        // A file at one of its paths already, librqbit checks it as it adds it.
        let checking = self.find_files(id);
        if let (true, Some(m)) = (checking, self.machines.get_mut(&id)) {
            m.librqbit = Pretend::Checking { since: None };
        }
        self.event(id, Event::Observed(Observation::InfoArrived { checking }));
        self.refresh(id);
    }

    /// A command that's no step of the stack, for torrent `id`, carried out now; refused, as the
    /// engine's, for one not in the list or one its lifecycle refuses it for.
    fn command_now(&mut self, id: TorrentId, command: &TorrentCommand) -> Option<(TorrentId, Failure)> {
        let refused = |why| Some((id, Failure::Refused(Refusal::Torrent { id, why })));
        let Some(m) = self.machines.get(&id) else { return refused(TorrentRefusal::NotInList) };
        if let Err(why) = lifecycle::decide(&m.state, &Event::Command(command.action())) {
            // As the engine's: an Ask first names the person's files that go to the Trash.
            return refused(match why {
                TorrentRefusal::AsksFirst { .. } => TorrentRefusal::AsksFirst { yours: self.yours(id) },
                why => why,
            });
        }
        // Cancel check: the pretend check ends first, as the engine takes the torrent out of librqbit
        // before it's decided, and it's put back as it was (rule 5), with the numbers it had.
        if *command == TorrentCommand::CancelCheck
            && let Some(m) = self.machines.get_mut(&id)
            && matches!(m.librqbit, Pretend::Checking { .. })
        {
            m.librqbit = Pretend::Stopped;
        }
        // Replace (#374): the person's files go to the Trash, each made again empty for the
        // torrent, which has none of it, as the engine's; then it's checked. Refused if another
        // torrent's file is at one's path, as the engine's. Those the person keeps (#1332) are set
        // Off first, as Set priority does, and stay.
        if let TorrentCommand::Replace { keep, asked } = command {
            let phase = self.machines.get(&id).map(|m| m.state.phase.clone()).unwrap_or(Phase::Ready);
            let over = match lifecycle::gate::over(&phase, &self.used_by_others(id), keep) {
                Ok(over) => over,
                Err(why) => return refused(why),
            };
            let yours = self.yours(id);
            if asked.as_ref().is_some_and(|asked| yours.iter().any(|path| !asked.contains(path))) {
                return refused(TorrentRefusal::AsksFirst { yours });
            }
            let kept: Vec<usize> = over.off.into_iter().collect();
            if !kept.is_empty()
                && let Some(failed) = self.command_now(id, &TorrentCommand::SetPriority { files: kept, priority: proto::Priority::Off })
            {
                return Some(failed);
            }
            if let (Some(m), Some(files)) = (self.machines.get_mut(&id), self.files.get_mut(&id)) {
                for f in files.iter_mut().filter(|f| over.trash.contains(&f.index)) {
                    self.made += 1;
                    m.theirs.remove(&f.index);
                    m.on_disk.insert(f.index, Some(Stamp { len: 0, ..file_stamp(self.made, f) }));
                    f.progress_bytes = Some(0);
                }
            }
        }
        self.event(id, Event::Command(command.action()));
        match command {
            TorrentCommand::SetPriority { files, priority } => {
                // Normal again from Off, one not on disk is made there and downloaded from nothing (#276), as
                // the engine's; not one missing, which vanished while it was Normal.
                let missing = self.missing(id);
                if let (true, Some(m), Some(all)) = (priority.gets(), self.machines.get_mut(&id), self.files.get_mut(&id))
                    && m.unavailable.is_none()
                {
                    // One never made, of a torrent that isn't to run, is made as it starts.
                    let runs = m.state.wants == Wants::Run;
                    for f in all.iter_mut().filter(|f| files.contains(&f.index) && !f.priority.gets() && !missing.contains(&f.index)) {
                        if m.on_disk.get(&f.index).map_or(runs, Option::is_none) {
                            self.made += 1;
                            m.on_disk.insert(f.index, Some(file_stamp(self.made, f)));
                            f.progress_bytes = Some(0);
                        }
                    }
                }
                for f in self.files.get_mut(&id).into_iter().flatten().filter(|f| files.contains(&f.index)) {
                    f.priority = *priority;
                }
                // Files set Off aren't missing any more, and those set Normal may be.
                self.size_check(id);
            }
            TorrentCommand::Remove
            | TorrentCommand::Delete
            | TorrentCommand::TrashFiles { .. }
            | TorrentCommand::Move { .. }
            | TorrentCommand::Rename { .. }
            | TorrentCommand::PlaceFiles { .. }
            | TorrentCommand::CancelMove => {
                unreachable!("a step of its lane is `steps.rs`'s, or answered as it comes")
            }
            TorrentCommand::Pause
            | TorrentCommand::Resume
            | TorrentCommand::Check
            | TorrentCommand::CancelCheck
            | TorrentCommand::Replace { .. } => {}
        }
        self.refresh(id);
        self.changed = true;
        None
    }

    /// Move to Trash of torrent `id`, its files Off already: each asked for that's on disk is gone
    /// from it (unless the Trash refuses the torrent's files: then none moves and it fails). What
    /// moved undoes it, the priorities they had too.
    fn files_trashed(&mut self, id: TorrentId, run: &steps::Run) -> (Option<Left>, Option<(TorrentId, Failure)>) {
        let Some(name) = self.torrents.iter().find(|t| t.id == id).map(|t| t.display_name().to_owned()) else { return (None, None) };
        // Refused moves none; partly moves the first file and fails on the next, as a locked one would.
        let partly = self.trash_partly.contains(&name);
        let refused = partly || self.trash_refusing.contains(&name);
        let mut moved = Vec::new();
        let previous = steps::trashed_previous(run);
        if let (false, Some(machine)) = (self.trash_refusing.contains(&name), self.machines.get_mut(&id)) {
            for (index, _) in &previous {
                if let Some(stamp) = machine.on_disk.get_mut(index).and_then(Option::take) {
                    // Forgotten as it goes (ADR 0014): none of it is had any more.
                    let file = self.files.get_mut(&id).and_then(|fs| fs.iter_mut().find(|f| f.index == *index));
                    let had = file.map_or(0, |f| f.progress_bytes.replace(0).unwrap_or(0));
                    moved.push((*index, stamp, had));
                    if partly {
                        break;
                    }
                }
            }
        }
        self.size_check(id);
        self.refresh(id);
        self.changed = true;
        let left = (!moved.is_empty()).then(|| Left {
            action: UndoAction::TrashFiles { count: moved.len() },
            trashed: Some(FilesTrashed { previous, moved }),
            ..run.left.clone()
        });
        if !refused {
            return (left, None);
        }
        let failed = AbsolutePath::new(downloads().join(&name)).ok().map(|path| {
            let kept = vec![Kept { path, why: KeptWhy::Failed { detail: "it's locked".into() } }];
            (id, Failure::Refused(Refusal::Torrent { id, why: TorrentRefusal::FilesNotTrashed { name, kept } }))
        });
        (left, failed)
    }

    /// The pretend trashing of torrent `id` ends: all of its files moved, and it's off the list;
    /// or, refused, none, and it's as it was, the Delete failing with why.
    fn trashed(&mut self, id: TorrentId) -> Option<(TorrentId, Failure)> {
        let torrent = self.torrents.iter().find(|t| t.id == id)?;
        let name = torrent.display_name().to_owned();
        let partly = self.trash_partly.contains(&name);
        let refused = partly || self.trash_refusing.contains(&name);
        let location = self.location(torrent).or_else(|| AbsolutePath::new(downloads().join(torrent.display_name())).ok());
        let kept: Vec<Kept> = match location {
            Some(path) if self.no_trash.contains(&name) => vec![Kept { path, why: KeptWhy::NoTrash }],
            Some(path) if refused => vec![Kept { path, why: KeptWhy::Failed { detail: "it's locked".into() } }],
            _ => Vec::new(),
        };
        let behind = self.left_by_delete(id);
        self.event(id, Event::Observed(Observation::Trashed { kept: kept.clone(), moved: partly }));
        self.changed = true;
        if kept.is_empty() {
            self.left_behind.extend(behind);
            self.forget(&[id]);
            return None;
        }
        self.refresh(id);
        Some((id, Failure::Refused(Refusal::Torrent { id, why: TorrentRefusal::NotTrashed { name, kept } })))
    }

    /// The files a Delete of torrent `id`, under way, leaves at their paths, as the engine's decides
    /// (#374): the person's, by path. The rest go to the pretend Trash.
    fn left_by_delete(&self, id: TorrentId) -> Vec<(PathBuf, Stamp)> {
        let destination = self.destinations.get(&id).cloned().unwrap_or_else(downloads);
        let (Some(m), Some(files)) = (self.machines.get(&id), self.files.get(&id)) else { return Vec::new() };
        let present: BTreeSet<usize> = m.on_disk.iter().filter(|(_, at)| at.is_some()).map(|(i, _)| *i).collect();
        let noted: BTreeSet<usize> = present.iter().copied().filter(|i| !m.theirs.contains(i)).collect();
        let lifecycle::gate::Takes::Only(taken) = lifecycle::gate::takes(&m.state.phase, &present, &noted) else { return Vec::new() };
        let left = files.iter().filter(|f| !taken.contains(&f.index));
        left.filter_map(|f| Some((destination.join(&f.path), (*m.on_disk.get(&f.index)?)?))).collect()
    }

    /// Adds one torrent into `destination`, or the default destination.
    fn add_one(&mut self, source: AddRequest, destination: Option<AbsolutePath>) -> Result<Added, AddError> {
        let failed = |error: proto::ServiceError| AddError::Failed(Failure::Failed(error));
        // A .torrent file has its info at once.
        let (torrent, has_info) = match source {
            AddRequest::File(path) if self.v2_only.contains(&*path.to_string_lossy()) => {
                return Err(failed(proto::ServiceError::TorrentV2Only));
            }
            AddRequest::File(path) if self.rejecting.contains(&*path.to_string_lossy()) => {
                return Err(failed(proto::ServiceError::Internal { detail: "not a valid .torrent file".into() }));
            }
            AddRequest::File(path) => {
                let name = path.file_stem().map(|s| s.to_string_lossy().into_owned());
                (self.new_torrent(name, None), true)
            }
            AddRequest::Link { text, .. } if self.rejecting_links || self.rejecting.contains(&text) => {
                return Err(failed(proto::ServiceError::Internal { detail: "no peers have this torrent".into() }));
            }
            AddRequest::Link { source, .. } => {
                let (name, info_hash, trackers) = implied(&source);
                if let Some(t) = self.torrents.iter().find(|t| t.info_hash == info_hash) {
                    return Ok(Added { id: t.id, name: t.name.clone(), already_existed: true });
                }
                let mut torrent = self.new_torrent(name, Some(info_hash));
                torrent.trackers = trackers;
                self.timings.push(Timing { id: torrent.id, added_at: None, info_after: self.info_after });
                (torrent, false)
            }
        };
        let (id, added) = (torrent.id, Added { id: torrent.id, name: torrent.name.clone(), already_existed: false });
        if let Some(folder) = destination.or_else(|| self.stored().default_destination.clone()).map(AbsolutePath::into_path_buf) {
            self.destinations.insert(id, folder);
        }
        self.torrents.push(torrent);
        let wants = if self.stored().starts(false) { Wants::Run } else { Wants::Stop };
        let fetching = Torrent {
            state: State::new(wants, Phase::FetchingInfo),
            librqbit: Pretend::Stopped,
            on_disk: BTreeMap::new(),
            theirs: BTreeSet::new(),
            replaced: BTreeSet::new(),
            last_read: BTreeMap::new(),
            unavailable: None,
            meter: Meter::default(),
            live_uploaded: 0,
        };
        self.machines.insert(id, fetching);
        if has_info {
            self.info_arrived(id);
        }
        self.refresh(id);
        self.changed = true;
        Ok(added)
    }

    /// How long the add of `source` takes, as with the real service.
    fn add_takes(&self, source: &AddRequest) -> f64 {
        match source {
            AddRequest::Link { source: AddSource::TorrentUrl(_), .. } => self.torrent_url_secs,
            _ => self.add_secs,
        }
    }

    /// Does the adds whose time has come, in the order they came, and queues their answers.
    fn finish_adds(&mut self, now: f64) {
        for add in &mut self.adds {
            add.sent_at.get_or_insert(now);
        }
        let (due, waiting) = std::mem::take(&mut self.adds).into_iter().partition(|a| a.sent_at.is_some_and(|at| now - at >= a.secs));
        self.adds = waiting;
        for PendingAdd { sources, destination, done, .. } in due {
            let results = if destination.is_none() && self.stored().default_destination.is_none() {
                sources.into_iter().map(|source| Err(AddError::NoDestination(source))).collect()
            } else {
                sources.into_iter().map(|source| self.add_one(source, destination.clone())).collect()
            };
            self.incoming.push(answer(done, results));
        }
    }

    /// What brings torrent `id` back as it is now, once `action` takes it off the list. One moving
    /// (a Remove or a Delete cancels its move first) as it is once it's back where it was.
    fn keep(&self, id: TorrentId, action: UndoAction) -> Left {
        let mut info = self.torrents.iter().find(|t| t.id == id).cloned().unwrap_or_else(|| self.blank(id));
        let mut machine = self.machines.get(&id).cloned().unwrap_or_else(|| Torrent {
            state: State::new(Wants::Run, Phase::FetchingInfo),
            librqbit: Pretend::Stopped,
            on_disk: BTreeMap::new(),
            theirs: BTreeSet::new(),
            replaced: BTreeSet::new(),
            last_read: BTreeMap::new(),
            unavailable: None,
            meter: Meter::default(),
            live_uploaded: 0,
        });
        if let Phase::Moving { .. } = &machine.state.phase {
            machine.state = machine.state.as_it_was();
            info = ::undo::view::seen_as(info, Some(&machine.state));
        }
        Left {
            action,
            info,
            files: self.files.get(&id).cloned(),
            machine,
            destination: self.destinations.get(&id).cloned(),
            timing: self.timings.iter().find(|t| t.id == id).cloned(),
            trashed: None,
            renamed: None,
            placed: None,
            priorities: None,
        }
    }

    /// A torrent's info with nothing known of it but its id.
    fn blank(&self, id: TorrentId) -> TorrentInfo {
        TorrentInfo {
            id,
            info_hash: format!("{id:040x}"),
            name: None,
            status: Status::FetchingInfo,
            actions: proto::Actions::default(),
            content: None,
            uploaded_bytes: 0,
            download_bytes_per_sec: 0,
            upload_bytes_per_sec: 0,
            live_peers: 0,
            original_name: None,
            trackers: Vec::new(),
            location: None,
        }
    }

    /// Carries out the undo of action `of`, `left`: the torrent back as it was before it left, under its id.
    fn undone(&mut self, left: &Left, of: u64) -> Result<(Undoable, Vec<proto::InTrash>), Failure> {
        self.changed = true;
        if let (Some(trashed), UndoAction::Delete) = (&left.trashed, left.action) {
            return self.partial_delete_back(left, trashed, of);
        }
        if let Some(trashed) = &left.trashed {
            return self.files_back(left, trashed, of);
        }
        if let Some(previous) = &left.priorities {
            return self
                .priorities_back(left, previous)
                .map(|()| (left.undoable(of), Vec::new()))
                .map_err(|why| Failure::Refused(Refusal::Undo { undo: left.undoable(of), why }));
        }
        // A Rename's renames it back, as a Rename does, never over what's at the old name.
        if let Some(was) = &left.renamed {
            let id = left.info.id;
            let same = self.torrents.iter().any(|t| t.id == id && t.info_hash == left.info.info_hash);
            let renamed = if same { self.rename(id, was, None) } else { Err(TorrentRefusal::NotInList) };
            // The files it renamed on the way go back too (#1332), asking nothing, as a Place's undo.
            if let (Ok(_), Some(placed)) = (&renamed, &left.placed) {
                self.set_paths(id, placed);
            }
            return renamed.map(|_| (left.undoable(of), Vec::new())).map_err(|why| {
                let why = ::undo::rename_undo_refused(id, why);
                Failure::Refused(Refusal::Undo { undo: left.undoable(of), why })
            });
        }
        // A Place's places them back, as a Place does, never over what's at an old path (#358).
        if let Some(was) = &left.placed {
            let id = left.info.id;
            let same = self.torrents.iter().any(|t| t.id == id && t.info_hash == left.info.info_hash);
            let placed = if same { self.place_files(id, was, None) } else { Err(TorrentRefusal::NotInList) };
            return placed.map(|_| (left.undoable(of), Vec::new())).map_err(|why| {
                let why = ::undo::rename_undo_refused(id, why);
                Failure::Refused(Refusal::Undo { undo: left.undoable(of), why })
            });
        }
        if self.torrents.iter().any(|t| t.info_hash == left.info.info_hash) {
            return Err(Failure::Refused(Refusal::Undo { undo: left.undoable(of), why: proto::CantUndo::InList }));
        }
        // Another torrent has its files now (#371): the engine's rule, with the place the fake knows.
        if let Some((other, path)) = self.another_has(left) {
            let (other, magnet) = (proto::Named { id: other.id, name: other.display_name().to_owned() }, client::magnet_link(&left.info));
            let why = proto::CantUndo::AnotherHasFiles { other, path: AbsolutePath::new(path).expect("absolute"), magnet: Some(magnet) };
            return Err(Failure::Refused(Refusal::Undo { undo: left.undoable(of), why }));
        }
        if self.undo_refusing.contains(left.info.display_name()) {
            let path = AbsolutePath::new(downloads().join(left.info.display_name())).expect("absolute");
            let why = proto::CantUndo::NotInTrash { path };
            return Err(Failure::Refused(Refusal::Undo { undo: left.undoable(of), why }));
        }
        let Left { info, files, machine, destination, timing, .. } = left.clone();
        let id = info.id;
        self.torrents.push(info);
        self.torrents.sort_by_key(|t| t.id);
        self.files.extend(files.map(|f| (id, f)));
        self.machines.insert(id, machine);
        self.destinations.extend(destination.map(|d| (id, d)));
        self.timings.extend(timing);
        self.size_check(id);
        self.refresh(id);
        self.changed = true;
        Ok((left.undoable(of), Vec::new()))
    }

    /// A priority change's undo (#1032), as the engine's: each file `previous` names set back to the
    /// priority it had, those Off first, as the command does; refused as changed, before anything is
    /// set, when a file it sets Normal has the person's at its path.
    fn priorities_back(&mut self, left: &Left, previous: &[(usize, Priority)]) -> Result<(), proto::CantUndo> {
        let id = left.info.id;
        let same = self.torrents.iter().any(|t| t.id == id && t.info_hash == left.info.info_hash);
        let Some(m) = self.machines.get(&id).filter(|_| same) else { return Err(proto::CantUndo::NotInList) };
        let off = |i: usize| self.files.get(&id).into_iter().flatten().any(|f| f.index == i && f.priority == Priority::Off);
        let theirs = |i: usize| m.theirs.contains(&i) && m.on_disk.get(&i).is_some_and(Option::is_some);
        if previous.iter().any(|&(i, p)| p.gets() && off(i) && theirs(i)) {
            return Err(proto::CantUndo::Changed);
        }
        for priority in Priority::ALL.into_iter().rev() {
            let files: Vec<usize> = previous.iter().filter(|(_, p)| *p == priority).map(|(i, _)| *i).collect();
            if files.is_empty() {
                continue;
            }
            if let Some((_, failure)) = self.command_now(id, &TorrentCommand::SetPriority { files, priority }) {
                return Err(proto::CantUndo::PriorityFailed { detail: format!("{failure:#}") });
            }
        }
        Ok(())
    }

    /// Each file `moved` puts back of torrent `id`, as the engine's put-back does (`undo::item`,
    /// rule 9): the fake's Trash is never emptied, so each is where it went; at its path, nothing
    /// (put back), the same file (left alone) or another (it stays in the Trash), but the torrent's
    /// own, which goes to the Trash first (#1032). What came back, by index, and what stayed.
    fn items_back(
        &mut self,
        id: TorrentId,
        moved: &[(usize, Stamp, u64)],
        on_disk: &mut BTreeMap<usize, Option<Stamp>>,
    ) -> (Vec<usize>, Vec<proto::InTrash>) {
        let (mut back, mut stayed) = (Vec::new(), Vec::new());
        let theirs = self.machines.get(&id).map(|m| m.theirs.clone()).unwrap_or_default();
        for (index, stamp, _) in moved.iter().rev() {
            let at = match on_disk.get(index).copied().flatten() {
                None => undo::AtPath::Free,
                // The file that went, by its inode, whatever was written into it since.
                Some(s) if s.inode == stamp.inode => undo::AtPath::Same,
                // The torrent's own new copy goes to the Trash first: the path is free.
                Some(_) if !theirs.contains(index) => undo::AtPath::Free,
                Some(_) => undo::AtPath::Other,
            };
            match undo::item(undo::TrashSpot::AsItWent, at) {
                undo::Item::PutBack => {
                    on_disk.insert(*index, Some(*stamp));
                    back.push(*index);
                }
                undo::Item::LeftAlone | undo::Item::Merge => back.push(*index),
                undo::Item::Stays(why) => {
                    let name = self
                        .files
                        .get(&id)
                        .and_then(|fs| fs.iter().find(|f| f.index == *index))
                        .map(|f| f.path.clone())
                        .unwrap_or_default();
                    stayed.push(proto::InTrash { path: AbsolutePath::new(downloads().join(name)).expect("absolute"), why });
                }
            }
        }
        (back, stayed)
    }

    /// Undo of a Move to Trash: only for a torrent still in the list that moving files to the Trash would do
    /// something to now; its files are back where they were, each has the priority it had, and the
    /// torrent is checked (ADR 0014), which finds what it had of them.
    fn files_back(&mut self, left: &Left, trashed: &FilesTrashed, of: u64) -> Result<(Undoable, Vec<proto::InTrash>), Failure> {
        let id = left.info.id;
        let refuse = |why| Err(Failure::Refused(Refusal::Undo { undo: left.undoable(of), why }));
        let same = self.torrents.iter().any(|t| t.id == id && t.info_hash == left.info.info_hash);
        let Some(machine) = self.machines.get(&id).filter(|_| same) else { return refuse(proto::CantUndo::NotInList) };
        if let Err(why) = ::undo::files_back(Some(&machine.state)) {
            return refuse(why);
        }
        // Item by item (rule 9): a new copy at the path of one, set Normal and downloaded since, is
        // something else there, and the old one stays in the Trash.
        let mut on_disk = self.machines.get(&id).map(|m| m.on_disk.clone()).unwrap_or_default();
        let (back, stayed) = self.items_back(id, &trashed.moved, &mut on_disk);
        if let Some(m) = self.machines.get_mut(&id) {
            m.on_disk = on_disk;
        }
        for (index, _, had) in trashed.moved.iter().filter(|(i, _, _)| back.contains(i)) {
            if let Some(f) = self.files.get_mut(&id).and_then(|fs| fs.iter_mut().find(|f| f.index == *index)) {
                f.progress_bytes = Some(*had);
            }
        }
        // Each file it put back (or found back) has the priority it had, and each that never moved;
        // any other keeps the one it has now, as the engine's (`restore_order`, rule 9).
        for f in self.files.get_mut(&id).into_iter().flatten() {
            if let Some((_, priority)) = trashed.previous.iter().find(|(i, _)| *i == f.index)
                && (back.contains(&f.index) || !trashed.moved.iter().any(|(i, _, _)| *i == f.index))
            {
                f.priority = *priority;
            }
        }
        self.size_check(id);
        // A torrent Unchecked is left so, as the engine does.
        if !self.machines.get(&id).is_some_and(|m| m.state.phase.unchecked()) {
            self.command_now(id, &TorrentCommand::Check);
        }
        self.refresh(id);
        self.changed = true;
        Ok((left.undoable(of), stayed))
    }

    /// The undo of a partly done Delete: its torrent never left the list, and goes back to what it was
    /// before that Delete (in Error, if one before it failed too), with the file that moved where it was.
    fn partial_delete_back(&mut self, left: &Left, trashed: &FilesTrashed, of: u64) -> Result<(Undoable, Vec<proto::InTrash>), Failure> {
        let id = left.info.id;
        let refuse = |why| Err(Failure::Refused(Refusal::Undo { undo: left.undoable(of), why }));
        if !self.torrents.iter().any(|t| t.id == id && t.info_hash == left.info.info_hash) {
            return refuse(proto::CantUndo::NotInList);
        }
        // Item by item (rule 9), into what's on disk now.
        let mut machine = left.machine.clone();
        let mut on_disk = self.machines.get(&id).map_or_else(|| machine.on_disk.clone(), |m| m.on_disk.clone());
        let (_, stayed) = self.items_back(id, &trashed.moved, &mut on_disk);
        machine.on_disk = on_disk;
        self.machines.insert(id, machine);
        self.size_check(id);
        self.refresh(id);
        self.changed = true;
        Ok((left.undoable(of), stayed))
    }

    fn forget(&mut self, ids: &[TorrentId]) {
        self.destinations.retain(|id, _| !ids.contains(id));
        self.torrents.retain(|t| !ids.contains(&t.id));
        self.timings.retain(|t| !ids.contains(&t.id));
        self.machines.retain(|id, _| !ids.contains(id));
        self.files.retain(|id, _| !ids.contains(id));
        self.changed = true;
    }
}

/// The torrent's info is in: one file, named after it. Returns its files.
fn start_downloading(t: &mut TorrentInfo) -> Vec<File> {
    let name = t.display_name().to_owned();
    let files = vec![File {
        original: None,
        index: 0,
        path: name.into(),
        size_bytes: NEW_TORRENT_SIZE,
        progress_bytes: Some(0),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    }];
    sync(t, &files, Some(0));
    files
}

/// The lifecycle, pretend librqbit and destination of a torrent seeded with `status`.
fn seeded(status: &Status) -> (State, Pretend, Option<Unavailable>) {
    let state = |wants, phase| State::new(wants, phase);
    match status {
        Status::FetchingInfo => (state(Wants::Run, Phase::FetchingInfo), Pretend::Stopped, None),
        Status::Downloading | Status::Seeding => (state(Wants::Run, Phase::Ready), Pretend::Running, None),
        Status::Paused | Status::Done { reached: None } => (state(Wants::Stop, Phase::Ready), Pretend::Stopped, None),
        Status::Done { reached: Some(reached) } => (state(Wants::Seeded { reached: *reached }, Phase::Ready), Pretend::Stopped, None),
        Status::Checking => {
            (state(Wants::Run, Phase::Checking { was: Box::new(Phase::Unchecked) }), Pretend::Checking { since: None }, None)
        }
        Status::Unchecked => (state(Wants::Stop, Phase::Unchecked), Pretend::Stopped, None),
        Status::DestinationUnavailable { reason } => (
            state(Wants::Run, Phase::DestinationUnavailable { reason: reason.clone(), files: BTreeSet::new(), gone: BTreeMap::new() }),
            Pretend::Stopped,
            Some(reason.clone()),
        ),
        Status::WaitingForDrive => (
            state(
                Wants::Run,
                Phase::DestinationUnavailable { reason: Unavailable::WaitingForDrive, files: BTreeSet::new(), gone: BTreeMap::new() },
            ),
            Pretend::Stopped,
            Some(Unavailable::WaitingForDrive),
        ),
        Status::Error { failure } => {
            let phase = match failure.clone() {
                proto::TorrentFailure::FetchFailed { detail } => Phase::FetchFailed { detail },
                proto::TorrentFailure::AddAgainFailed { detail } => Phase::Error { failure: lifecycle::Broke::AddAgainFailed { detail } },
                proto::TorrentFailure::Librqbit { detail } => Phase::Error { failure: lifecycle::Broke::Librqbit { detail } },
                proto::TorrentFailure::DiskFull => Phase::Error { failure: lifecycle::Broke::DiskFull },
                proto::TorrentFailure::NotTrashed { kept } => Phase::DeleteFailed { kept, away: None, unchecked: false },
            };
            (state(Wants::Run, phase), Pretend::Failed, None)
        }
        Status::MissingFiles => panic!("seed it running and give it missing files with `with_missing`"),
        Status::FilesDontMatch => panic!("seed it running and give it files not its own with `with_not_its_own`"),
        Status::Moving { .. } | Status::WaitingToMove { .. } => panic!("seed it as it is, and move it with a Move"),
    }
}

/// The file made `n`-th on the pretend disk, at `f`'s path: its full size, as librqbit makes it.
fn file_stamp(n: u64, f: &File) -> Stamp {
    Stamp { inode: n, len: f.size_bytes, modified: None }
}

/// The torrent's Size and Full size, from its files, and its `progress` as counted.
fn sync(t: &mut TorrentInfo, files: &[File], progress: Option<u64>) {
    let normal = || files.iter().filter(|f| f.priority.gets());
    t.content = Some(Content {
        size_bytes: normal().map(|f| f.size_bytes).sum(),
        progress_bytes: progress,
        full_size_bytes: files.iter().map(|f| f.size_bytes).sum(),
    });
}

/// The fake's default destination, unless told otherwise: the same on every Mac, so nothing a test
/// keeps (a shrunk failing case) names the person running it.
pub const DOWNLOADS: &str = "/Users/me/Downloads";

fn downloads() -> PathBuf {
    proto::platform::test_path(DOWNLOADS).to_path_buf()
}

/// The settings a fake starts with: its port picked, adds into [`DOWNLOADS`].
fn initial_settings() -> rules::Settings {
    rules::Settings {
        listen_port: Some(ListenPort::Picked(NonZeroU16::new(51413).unwrap())),
        default_destination: Some(AbsolutePath::new(downloads()).expect("absolute")),
        ..rules::Settings::default()
    }
}

impl Service for MemoryService {
    fn add(&mut self, sources: Vec<AddRequest>, destination: Option<AbsolutePath>, done: Done<Vec<Result<Added, AddError>>>) {
        // Together, one batch is answered when its slowest add is.
        let secs = sources.iter().map(|source| self.add_takes(source)).fold(0.0, f64::max);
        self.adds.push(PendingAdd { sources, destination, done, sent_at: None, secs });
    }

    /// Sent to the mailbox, handled at the next poll.
    fn command(&mut self, ids: &[TorrentId], command: TorrentCommand, done: Done<Vec<(TorrentId, Failure)>>) {
        self.mailbox.push(Message { ids: ids.to_vec(), command, moves: BTreeMap::new(), done });
        self.probe.3.lock().unwrap().holding = true;
    }

    /// Sent to the mailbox, handled at the next poll: a Move each, in order, with its own clash choice.
    fn moves(&mut self, to: AbsolutePath, moves: Vec<proto::MoveOf>, done: Done<Vec<(TorrentId, Failure)>>) {
        let ids = moves.iter().map(|m| m.id).collect();
        let moves = moves.into_iter().map(|m| (m.id, m)).collect();
        self.mailbox.push(Message { ids, command: TorrentCommand::Move { to, clash: None, name: None }, moves, done });
        self.probe.3.lock().unwrap().holding = true;
    }

    fn clashes(
        &mut self,
        ids: Vec<TorrentId>,
        to: AbsolutePath,
        names: BTreeMap<TorrentId, proto::FileName>,
        done: Done<Result<Vec<proto::Clashing>, Failure>>,
    ) {
        // What an earlier torrent of the selection would put at its place in `to`, as the engine counts it.
        let mut earlier: Vec<(TorrentId, String)> = Vec::new();
        let mut found = Vec::new();
        for id in ids {
            if !self.listed(id).is_some_and(|t| t.actions.does(proto::Action::Move)) {
                continue;
            }
            // Under a name (#1019): what's at it, or another torrent's place there, is the clash.
            if let Some(name) = names.get(&id) {
                let at = AbsolutePath::new(to.join(name.as_str())).expect("absolute");
                let there = proto::Found { index: 0, path: at.clone(), dev: 1, ino: id, len: 0, secs: 0, nanos: 0 };
                if let Some(other) = self.anothers(id, &to, Some(name.as_str())) {
                    found.push(proto::Clashing { id, files: vec![there], other: Some(other) });
                } else if self.taken_on_disk.iter().any(|p| one_path(p, &at)) {
                    found.push(proto::Clashing { id, files: vec![there], other: None });
                }
                continue;
            }
            if let Some(other) = self.anothers(id, &to, None) {
                found.push(proto::Clashing { id, files: self.clash_files(id, &to).unwrap_or_default(), other: Some(other) });
                continue;
            }
            let Some(name) = self.torrents.iter().find(|t| t.id == id).map(|t| DRIVE.key(t.display_name())) else { continue };
            let files = self.clash_files(id, &to);
            if files.is_none() && self.destinations.get(&id).cloned().unwrap_or_else(downloads) == *to {
                continue;
            }
            if let Some((other, _)) = earlier.iter().find(|(_, n)| *n == name) {
                found.push(proto::Clashing { id, files: files.unwrap_or_default(), other: Some(*other) });
                continue;
            }
            earlier.push((id, name));
            if let Some(files) = files {
                found.push(proto::Clashing { id, files, other: None });
            }
        }
        if self.clash_secs > 0.0 {
            self.ready.push((answer(done, Ok(found)), self.clash_secs));
        } else {
            self.incoming.push(answer(done, Ok(found)));
        }
    }

    fn free_name(&mut self, id: TorrentId, to: AbsolutePath, done: Done<Result<proto::FileName, Failure>>) {
        let name = self.free_name_for(id, &to);
        self.incoming.push(answer(done, name));
    }

    fn folders(&mut self, id: TorrentId, done: Done<Result<Vec<proto::FolderOnDisk>, Failure>>) {
        let folders = self.folders_for(id).map_err(|why| Failure::Refused(Refusal::Torrent { id, why }));
        self.incoming.push(answer(done, folders));
    }

    fn stream(&mut self, id: TorrentId, file: usize, done: Done<Result<Option<proto::StreamUrl>, Failure>>) {
        let url = if self.streams_refused { Err(TorrentRefusal::NotInList) } else { self.stream_url(id, file) };
        let url = url.map_err(|why| Failure::Refused(Refusal::Torrent { id, why }));
        self.incoming.push(answer(done, url));
    }

    /// Sent to the mailbox, handled at the next poll.
    fn undo(&mut self, done: Done<Result<proto::Undone, Failure>>) {
        self.undos.push(done);
        self.probe.3.lock().unwrap().holding = true;
    }

    fn settings(&mut self, done: Done<Result<Settings, Failure>>) {
        let result = match self.settings_unreadable.take() {
            Some(why) => Err(Failure::Error(anyhow::anyhow!(why))),
            None => Ok(self.current_settings()),
        };
        self.incoming.push(answer(done, result));
    }

    fn set_setting(&mut self, setting: Setting, by: Option<u64>, done: Done<Result<proto::SettingSet, Failure>>) {
        let result = self.change_setting(setting, by);
        self.incoming.push(answer(done, result));
    }

    fn undo_setting(&mut self, done: Done<Result<proto::SettingUndone, Failure>>) {
        let result = if self.lost_setting_undos > 0 {
            self.lost_setting_undos -= 1;
            Err(Failure::Lost(client::connection::Lost::StoppedEarly))
        } else {
            self.undo_setting_now()
        };
        self.incoming.push(answer(done, result));
    }

    /// Always connected: nothing to try again, but the probe counts it.
    fn retry(&mut self) {
        self.probe.2.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// Those newly watched come after `details_after`; the others go on coming.
    fn watch_details(&mut self, ids: Vec<TorrentId>) {
        for &id in ids.iter().filter(|id| !self.watching.contains(id)) {
            self.details_asked.insert(id, None);
        }
        self.details_asked.retain(|id, _| ids.contains(id));
        self.watching = ids;
        self.changed = true;
        self.at_once = true;
    }

    fn poll(&mut self, now: f64) -> Vec<Incoming> {
        // Each command's own snapshot is taken once the poll has done all it does, as the real
        // service's command takes one once the engine has published the command's effect.
        // Commands and Undos in the order they came: each a step at once (`steps.rs`).
        for Message { ids, command, moves, done } in std::mem::take(&mut self.mailbox) {
            self.arrive_all(&ids, command, &moves, done);
            self.run_steps(now);
        }
        for done in std::mem::take(&mut self.undos) {
            self.undo(done);
            self.run_steps(now);
        }
        self.steps_due(now);
        // A move that's over ends its step: what waited behind it starts.
        self.moves_go_on(now);
        self.run_steps(now);
        let answered = self.take_ready();
        let outside = self.disk.due(now);
        // Answered before what changes from outside now (another client's setting, say): their
        // snapshot, then them, then the change's, as the real service sends them, so no answer
        // reaches the app after a snapshot newer than it.
        let mut fresh_at = 0;
        if !outside.is_empty() && !self.incoming.is_empty() && std::mem::take(&mut self.changed) {
            let snapshot = self.snapshot();
            self.incoming.insert(0, Incoming::Live(Live::Snapshot(snapshot)));
            fresh_at = self.incoming.len();
        }
        outside.into_iter().for_each(|c| self.change(c));
        let dt = self.last_poll.map_or(0.0, |last| (now - last).max(0.0));
        self.last_poll = Some(now);
        self.advance(now, dt);
        self.finish_adds(now);
        let details_after = self.details_after;
        let before = self.details_asked.len();
        self.details_asked.retain(|_, asked| now - *asked.get_or_insert(now) < details_after);
        self.changed |= self.details_asked.len() != before;
        for (answer, after) in answered {
            let snapshot = self.snapshot();
            self.late.push(Late { snapshot, answer, since: now, after });
        }
        // The stream's, at most one per `SNAPSHOTS_EVERY` but for a change it sends at once.
        // Less a rounding's worth: the app clock adds up frames, so 0.3 - 0.2 falls short of 0.1.
        let every = proto::SNAPSHOTS_EVERY.as_secs_f64() - 1e-9;
        let streams = self.changed && (self.at_once || self.streamed_at.is_none_or(|at| now - at >= every));
        // An answer comes after its command's own snapshot, taken on its connection, as the real
        // service's do, so the torrents it names are in the list; the stream still sends the
        // change once it's due.
        let answers = self.incoming.len() > fresh_at;
        if streams || (self.changed && answers) {
            // Before the answers (those after the change from outside).
            let snapshot = self.snapshot();
            self.incoming.insert(fresh_at, Incoming::Live(Live::Snapshot(snapshot)));
        }
        if streams {
            (self.changed, self.at_once, self.streamed_at) = (false, false, Some(now));
            self.probe.3.lock().unwrap().sent += 1;
        }
        // Commands' own, after the stream's: each its snapshot, then its answer.
        let (due, waiting) = std::mem::take(&mut self.late).into_iter().partition(|l: &Late| now - l.since >= l.after);
        self.late = waiting;
        for Late { snapshot, answer, .. } in due {
            self.incoming.extend([Incoming::Live(Live::Snapshot(snapshot)), answer]);
        }
        let incoming = std::mem::take(&mut self.incoming);
        self.probe.saw(&incoming);
        self.probe.3.lock().unwrap().holding = self.changed || !self.mailbox.is_empty() || !self.undos.is_empty();
        incoming
    }

    fn next_wake(&self) -> Option<Duration> {
        let active = !self.details_asked.is_empty()
            || !self.adds.is_empty()
            || !self.mailbox.is_empty()
            || !self.undos.is_empty()
            || !self.due.is_empty()
            || !self.moving.is_empty()
            || !self.late.is_empty()
            || !self.timings.is_empty()
            || self.machines.values().any(|m| matches!(m.librqbit, Pretend::Checking { .. }))
            || !self.disk.0.lock().unwrap().is_empty()
            || self.torrents.iter().any(|t| matches!(t.status, Status::Downloading | Status::Seeding));
        // A change the stream holds back goes out once `SNAPSHOTS_EVERY` has passed.
        let held = self.changed.then(|| {
            if self.at_once {
                return Duration::ZERO;
            }
            let Some((now, at)) = self.last_poll.zip(self.streamed_at) else { return Duration::ZERO };
            proto::SNAPSHOTS_EVERY.saturating_sub(Duration::from_secs_f64((now - at).max(0.0)))
        });
        let active = active.then_some(Duration::from_millis(500));
        held.into_iter().chain(active).min()
    }
}

/// The display name, info hash and trackers an add's source implies, as the real service reports
/// them: a magnet's; for a .torrent URL, whose file the fake doesn't download, its file name and a
/// hash made from the URL.
fn implied(source: &AddSource) -> (Option<String>, String, Vec<String>) {
    match source {
        AddSource::Magnet(magnet) => match client::parse_link(magnet) {
            Ok(client::Link::Magnet { info_hash, name, trackers }) => (name, info_hash.to_ascii_lowercase(), trackers),
            other => panic!("the client sends a magnet link as one, not {other:?}"),
        },
        AddSource::TorrentUrl(url) => {
            let file = url.split(['?', '#']).next().and_then(|u| u.rsplit('/').next()).filter(|f| !f.is_empty());
            let hash = url.bytes().fold(0u64, |h, b| h.wrapping_mul(31).wrapping_add(b.into()));
            (file.map(|f| f.trim_end_matches(".torrent").to_owned()), format!("{hash:040x}"), Vec::new())
        }
        AddSource::TorrentFile(_) => panic!("a file is added by its path here"),
    }
}
