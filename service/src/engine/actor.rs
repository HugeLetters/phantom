//! The actor: one task that owns every torrent (its record, its lifecycle ([`State`]) and its
//! librqbit side ([`Lib`])) and librqbit's session, and handles one [`Message`] at a time: client commands
//! (each answered through its own reply channel), the end of an add, a regular poll of librqbit,
//! and a size check of the files on disk (every few seconds, at once when the watcher sees a path
//! go: `files.rs`, and before a command, so its answer doesn't depend on how soon the watcher
//! noticed). Each is an [`Event`] for [`decide`]; after it, [`lib::reconcile`] says what makes
//! librqbit match it and its record, one step at a time. The actor reports
//! facts (what librqbit is doing, what's on disk, how an add ended) and the machines (`machine/`)
//! decide what they mean. Slow work (fetching info, downloading a .torrent URL, moving files to
//! the Trash) runs in its own task and comes back as a message: the actor never waits on it.
//! After each, the actor publishes the [`Snapshot`] its state makes, if it changed, and only then
//! answers: an answer's effect is in what clients read next.
//!
//! Phantom's record of a torrent is the torrent (#45, `store.rs`): its .torrent, destination,
//! priorities and what's wanted. librqbit only runs it: the actor adds every torrent itself, at a
//! start too, from its record, and librqbit's session only keeps the pieces each has. librqbit
//! only runs a torrent when the actor starts it: every add is stopped, and a torrent wanted running
//! is started once it's Ready.
//!
//! Missing files: a size check reports the files a torrent is getting and what's at each path; the
//! machine decides which are missing, set Off or back. One missing is taken out of librqbit (so
//! nothing more is written into the deleted file). Resume and Check check it (add it again, which
//! opens the files afresh). A size check follows every change of a
//! torrent's phase, and a priority change, so what's on disk is judged in the phase it's now in:
//! e.g. the file a check just found isn't the one that went is recorded as it is.
//!
//! Destination unavailable: before its files, a torrent's destination is size-checked (every few
//! seconds, when the watcher sees a path go and before a command). One that can't be reached is
//! taken out of librqbit until it's back; then it's checked. librqbit creates a torrent's files
//! whenever it adds one: [`Factory`] gets each add's destination, and gives one that can't be reached
//! then storage that touches nothing, so no add makes folders where a drive isn't.
//!
//! What's wanted (run or stop) is saved in the record whenever it changes, so a start, after a stop
//! or a crash, makes librqbit match it. At stop, every torrent's missing files and what librqbit has
//! of each file are recorded too, and running ones are paused. At start, torrents whose
//! destination can't be reached are Destination unavailable; the others' files are size-checked
//! from their records before any is added to librqbit (which would make missing files again,
//! empty), and torrents missing some are Missing files, out of librqbit.
//!
//! Undo (`undo.rs` here, and the stack's machine in `../undo/`): a Remove, a Delete and a Move to
//! Trash are steps on the undo stack from the moment their command comes (`steps.rs`), each torrent's
//! work on a lane of its own, in order; an Undo takes the top step at once, and puts back what a
//! Delete moved, on a blocking task like the trashing, then adds the torrent again from what was
//! kept of it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use librqbit::api::TorrentIdOrHash;
use librqbit::storage::StorageFactoryExt;
use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, Session, TorrentStats, TorrentStatsState};
use proto::{
    AbsolutePath, Added, Content, Details, File, Kept, KeptWhy, Priority, Status, TorrentCommand, TorrentId, TorrentInfo, Unavailable,
};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tracing::{debug, warn};

use super::bitv;
use super::drive_watch::{DriveWatch, News};
use super::drives;
use super::files::{self, Expected, Factory, Watcher};
use super::found::{self, FoundFiles};
use super::held::Held;
use super::machine::add;
use super::machine::librqbit::{self as lib, Librqbit};
use super::names;
use super::notes;
use super::places;
#[cfg(test)]
use super::slots::{Granted, Granting};
use super::snapshot::{Published, Snapshot};
use super::space;
use super::store::{Gets, Info, Record, RecordPhase, Store};
use super::trash::{self, Trash, Trashed};
use super::undo::{self, Stash};
use super::{Failure, Prepared};
use crate::platform::Names;
use lifecycle::{Broke, Event, Observation, Phase, Refusal, State, Wants, seeding};
use lifecycle::{counting, gate};

mod claiming;
mod filetrash;
mod granting;
#[cfg(test)]
mod hooks;
#[cfg(test)]
pub(super) mod landing;
pub(super) mod letgo;
mod looking;
pub(super) mod moving;
mod noting;
mod opening;
mod over;
mod recheck;
mod steps;
mod streams;
mod work;
pub use steps::WaitingMoves;
mod undoing;

use looking::{Asking, Landed, Seen};
use work::{TaskEnd, Work};

#[cfg(test)]
use hooks::Hooks;

/// How an add reaches librqbit: [`add_into`], or in tests one whose waits the test controls.
pub(super) type AddInto = Arc<dyn Fn(Arc<Session>, TorrentId, AddTorrent<'static>, AbsolutePath, Factory) -> Adding + Send + Sync>;
pub(super) type Adding = Pin<Box<dyn Future<Output = Result<Fetched>> + Send>>;
/// What an add came to: librqbit's answer, and the torrent's files as they were before librqbit read any.
/// And where its files went, if not at the paths its info has.
pub(super) type Fetched = (AddTorrentResponse, notes::Before, Option<Placed>);

/// Where an add put its torrent's files, its drive having no room for the names they have: the record's
/// `on_disk` and `layout`, and which they are.
pub(super) type Placed = (Option<String>, BTreeMap<usize, proto::FilePath>, Vec<names::Renamed>);

pub(super) enum Message {
    Add {
        prepared: Prepared,
        paused: bool,
        reply: oneshot::Sender<Result<Added, Failure>>,
    },
    /// `command` for each of `ids`: answered with those that failed.
    Command {
        ids: Vec<TorrentId>,
        command: TorrentCommand,
        reply: oneshot::Sender<Vec<(TorrentId, Failure)>>,
    },
    /// `moves` into `to`, one step each, in order: answered with those that failed.
    Moves {
        to: AbsolutePath,
        moves: Vec<proto::MoveOf>,
        reply: oneshot::Sender<Vec<(TorrentId, Failure)>>,
    },
    /// Which of `ids` a Move into `to` would find files at (`proto::Request::Clashes`).
    Clashes {
        ids: Vec<TorrentId>,
        to: AbsolutePath,
        names: BTreeMap<TorrentId, proto::FileName>,
        reply: oneshot::Sender<Vec<proto::Clashing>>,
    },
    /// A free name for torrent `id` in `to` (`proto::Request::FreeName`).
    FreeName {
        id: TorrentId,
        to: AbsolutePath,
        reply: oneshot::Sender<Result<proto::FileName, Failure>>,
    },
    /// Torrent `id`'s own folder, for the folders in it (`proto::Request::Folders`).
    OwnFolder {
        id: TorrentId,
        reply: oneshot::Sender<Result<std::path::PathBuf, Failure>>,
    },
    /// File `file` of torrent `id`, to stream (`proto::Request::Stream`): none if it isn't one to stream now.
    Stream {
        id: TorrentId,
        file: usize,
        reply: oneshot::Sender<Result<Option<super::stream::Source>, Failure>>,
    },
    /// librqbit's add of torrent `id` ended.
    AddFinished {
        id: TorrentId,
        /// The task that ended: an id's torrent can be fetched by a later task than this (a Remove,
        /// then its undo), whose end this isn't.
        task: tokio::task::Id,
        added: Result<Fetched>,
    },
    /// The add task `task` of torrent `id` says where its `files` go ([`places::Claims::claim`]):
    /// answered once no undo is putting files back there.
    Claim {
        id: TorrentId,
        task: Option<tokio::task::Id>,
        files: Vec<PathBuf>,
        reply: oneshot::Sender<()>,
    },
    /// What the probe of an add's place found, off the actor ([`places::Probe::taken`]).
    Probed {
        probe: Arc<places::Probe>,
        taken: bool,
    },
    /// The watcher saw these paths removed or renamed, or lost events in these folders.
    FilesChanged(Vec<PathBuf>),
    /// A read of torrent `id`'s file `index`, set Off, ended (rule 6, `letgo.rs`): none if it changed
    /// meanwhile, or couldn't be read.
    OffRead {
        id: TorrentId,
        info_hash: String,
        index: usize,
        read: Option<letgo::OffRead>,
    },
    /// The pieces of torrent `id`'s files edited in place are checked again, by the job `ticket` is of
    /// (rules 5 and 10, `recheck.rs`): the torrent is added back with what it found.
    Rechecked {
        id: TorrentId,
        ticket: super::job::Ticket,
        rechecked: recheck::Rechecked,
    },
    /// Torrent `id`'s files are opened on, a slice of them opened by now, for the add `ticket` is of
    /// (`opening.rs`).
    GoOn {
        id: TorrentId,
        ticket: super::job::Ticket,
        opening: Box<opening::Opening>,
        went: Result<super::found::Slice>,
    },
    /// A slice of torrent `id`'s grant answered, `ticket` saying which, and came to `slice`: the grant goes on
    /// from it (`granting.rs`).
    GrantOn {
        id: TorrentId,
        ticket: super::job::Ticket,
        slice: Box<granting::Slice>,
    },
    /// librqbit is done reading torrent `id` as it was added (the pieces it saved, or a check): what
    /// was held for it goes on at once, not at the next poll, and the files a check read are noted.
    Initialized(TorrentId),
    /// What a probe of a destination's disk found (`space.rs`).
    Space(space::Report),
    /// The default destination is this folder now, or there's none (the settings); answered once
    /// what was found of the last one is no longer said.
    DefaultFolder(Option<AbsolutePath>, oneshot::Sender<()>),
    /// Whether a folder can be reached, as that changed (`drive_watch.rs`).
    Drive(News),
    /// Record what's missing, pause what runs, stop the session, answer and end: with the pieces
    /// each torrent has, and (a restart for new settings) the Moves it didn't start.
    Stop(Ending, oneshot::Sender<steps::WaitingMoves>),
    /// The Moves the engine before this one didn't start as it restarted for new settings: they
    /// arrive, in their order, each with its client. Answered once they're in.
    Resume(steps::WaitingMoves, oneshot::Sender<()>),
    /// New seeding limits, from the settings.
    Seeding(seeding::Limits),
    /// Why peers on the internet likely can't connect, if they can't (`reach.rs`).
    HardToReach(Option<proto::HardToReach>),
    /// Undo the top of the undo stack.
    Undo(oneshot::Sender<Result<proto::Undone, Failure>>),
    /// Lands what a background job came to, where a test does it by hand ([`landing`]).
    #[cfg(test)]
    Land(bool, oneshot::Sender<landing::Landed>),
    /// Ticks, where a test does it by hand, held at a size check of its own: [`Hooks::at_size_check`].
    #[cfg(test)]
    Tick(Option<(usize, Arc<files::Gate>)>, oneshot::Sender<()>),
    /// Runs the closure on the actor, for tests to look inside.
    #[cfg(test)]
    Inspect(Box<dyn FnOnce(&mut Actor) + Send>),
    /// Ends at once, as a crash would: nothing saved, nothing waited for.
    #[cfg(test)]
    Kill(oneshot::Sender<()>),
}

/// How long what torrents did in their seeding rounds (time and upload) may go unsaved: what a crash takes off a
/// seeding limit, at most. A stop, and any other change of a torrent, saves its round as it is then.
const ROUNDS_KEPT_WITHIN: Duration = Duration::from_secs(60);

/// A torrent that counts on its disk: its destination, and each file it's getting with its length.
type Counted<'a> = (TorrentId, &'a AbsolutePath, Vec<(PathBuf, u64)>);

/// What the actor works with, besides what's kept across restarts.
pub(super) struct Setup {
    pub session: Arc<Session>,
    pub data_dir: PathBuf,
    pub factory: Factory,
    pub size_check_every: Duration,
    /// How often librqbit is polled; the destinations' disks are probed every [`super::space_every`] of it.
    pub poll_every: Duration,
    pub trash: Trash,
    /// Counted up as a stop goes ([`super::Progress`]).
    pub progress: super::Progress,
    /// For add tasks and the watcher to report back.
    pub inbox: mpsc::WeakSender<Message>,
    pub add_into: AddInto,
    /// How a destination's disk is probed.
    pub probes: super::Probes,
    /// When a finished torrent stops seeding.
    pub seeding: seeding::Limits,
    /// The undo stack, as kept.
    pub undo: ::undo::State<undo::Running, undo::Entry>,
}

/// A test's hook, run on the actor.
#[cfg(test)]
pub(super) type Hook = Box<dyn FnMut(&mut Actor) + Send + Sync>;

/// An add waiting on a torrent something runs on: what to add, whether paused, and who hears how it went.
pub(super) type Waiting = (Prepared, bool, oneshot::Sender<Result<Added, Failure>>);

pub(super) struct Actor {
    pub(super) session: Arc<Session>,
    data_dir: PathBuf,
    /// Which torrents librqbit may create files for: not those whose destination is unavailable.
    pub(super) factory: Factory,
    /// The ids given so far, and where the records are kept.
    pub(super) store: Store,
    pub(super) torrents: BTreeMap<TorrentId, Torrent>,
    /// The snapshot clients read: the last one built, after the last event.
    pub(super) published: watch::Sender<Published>,
    /// For add tasks and the watcher to report back.
    inbox: mpsc::WeakSender<Message>,
    /// The looks at torrents' files that are over (`looking.rs`), and where each says so.
    looks: mpsc::UnboundedReceiver<Landed>,
    lands: mpsc::UnboundedSender<Landed>,
    /// `None` if it couldn't start: then only the regular size check finds missing ones.
    watcher: Option<Watcher>,
    size_check_every: Duration,
    poll_every: Duration,
    /// When the torrents' rounds are saved next; none: each is as saved.
    pub(super) rounds_due: Option<tokio::time::Instant>,
    /// Where Delete moves files.
    trash: Trash,
    /// Counted up as a stop goes: each turn of its loop.
    progress: super::Progress,
    /// Regular size checks of every torrent run so far, for tests to wait on one.
    pub(super) size_checks: u64,
    /// Polls of librqbit run so far, for tests to wait on one.
    pub(super) polls: u64,
    /// Size checks made so far, whoever asked ([`Actor::ask_look`], [`Actor::looked_now`]), for tests of what asks.
    #[cfg(test)]
    pub(super) looked: std::sync::atomic::AtomicU64,
    /// Reports of the watcher (or of a refused add) handled so far, for tests to wait on one.
    pub(super) changes_seen: u64,
    /// Reports of the probes of disks and the drive watch's news handled so far, for tests to wait on.
    pub(super) probes_reported: u64,
    /// Probes of the disks asked for at once so far ([`Actor::probe_space_now`]), for tests.
    #[cfg(test)]
    pub(super) space_asked: u64,
    add_into: AddInto,
    /// Each item a Move to Trash moves, by step, as it goes: written ahead into the step.
    /// The disk of each destination, as the last probe found it; not those that can't be reached.
    pub(super) disks: BTreeMap<AbsolutePath, space::Known>,
    /// The bytes allocated to each file of a torrent that counts on its disk, as the last probe
    /// found them; a file not probed yet isn't here.
    allocated: HashMap<PathBuf, u64>,
    /// The torrents librqbit last said had run out of space.
    full: BTreeSet<TorrentId>,
    /// The destinations and files to probe, for `space::watch`.
    space: watch::Sender<space::Wanted>,
    drive_watch: DriveWatch,
    /// Why each folder it watches can't be reached, as it last told: for what's said of the default one, and nothing else.
    told_unavailable: BTreeMap<AbsolutePath, Unavailable>,
    /// The default destination.
    default_folder: Option<AbsolutePath>,
    hard_to_reach: Option<proto::HardToReach>,
    /// The files saved under other names in this run, torrent by torrent.
    saved_as: Vec<proto::SavedAs>,
    /// When a finished torrent stops seeding.
    seeding: seeding::Limits,
    /// Undo's machine: the undo stack and each torrent's lane of steps, and the clients waiting on
    /// them (`steps.rs`, `undoing.rs`).
    pub(super) steps: steps::Steps,
    /// A stop has begun: an undo's part ends as its files are back, whatever its start, and no look is waited for long.
    ending: bool,
    /// The places undos are putting files back to, and where the adds under way have theirs
    /// ([`places`], `claiming.rs`).
    pub(super) places: places::Rules,
    /// The adds parked until an undo is over, by torrent: each one's reply.
    claims: BTreeMap<TorrentId, oneshot::Sender<()>>,
    /// The work under way off the actor's own turn, and what waits on it ([`Work`]).
    work: Work,
    /// What librqbit wrote before it was stopped, being noted (`noting.rs`).
    noting: tokio::task::JoinSet<noting::Noted>,
    /// The files being streamed (`streams.rs`).
    streams: Vec<streams::Open>,
    /// What tests hold and read in the actor ([`Hooks`]).
    #[cfg(test)]
    pub(super) hooks: Hooks,
    /// Adds of a torrent something runs on (an undo bringing it back, its Delete), until it's over.
    pub(super) adds_waiting: Vec<Waiting>,
    /// The Check a command orders now is Phantom's, not the person's (a Move to Trash's undo): it
    /// keeps the note of a file it finds gone, which is Missing files (#757, #688).
    pub(super) unasked: bool,
    /// How coarse the modified times of every destination are, for a test of a coarse file system;
    /// `None`: as each file system says ([`platform::tick`]).
    pub(super) coarse: Option<std::time::Duration>,
}

/// Why the engine stops: the service stops, or the engine starts again with new settings (the
/// listening port, UPnP) while the service carries on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ending {
    Shutdown,
    Restart,
}

/// A torrent's librqbit side, with librqbit's own torrent and the task of its first add.
pub(super) type Lib = lib::Lib<Held, JoinHandle<()>>;

/// How an undo's put-back went: what it did with each item ([`trash::put_back`]).
type PutBack = Vec<(Trashed, ::undo::Item)>;

/// A torrent as it was added to librqbit, whose check, if librqbit runs one, isn't noted yet (#374).
pub(super) struct Unnoted {
    /// The pieces file librqbit was given to resume from, held, if any: none, it checks every piece.
    saved: Option<bitv::Saved>,
    /// Its check is one the person asked for: a file a note names that it finds gone is got from
    /// nothing. Any other check keeps it missing: a file that went is a surprise, and stops the
    /// torrent (#757, #688, ADR 0014).
    asked: bool,
    /// Its files as they were when it was added, before librqbit read any: what the notes of the files
    /// the check ends up noting keep (rule 10).
    before: notes::Before,
    /// What was had of each file as it was added, by index: a check nobody asked for doesn't lower it for a file
    /// cut short (rule 2, #1599). Empty for one the person asked for, and an add's first.
    had: BTreeMap<usize, u64>,
}

/// How a torrent is added to librqbit ([`Actor::add_with`]).
struct AddAs {
    /// Nothing is saved of its pieces: librqbit checks them all.
    checks: bool,
    /// That's because a file it gets isn't the one noted, not because a check was due.
    replaced: bool,
    /// The files a re-check found not its own (rule 2), by index: they stop it.
    theirs: BTreeSet<usize>,
}

pub(super) struct Torrent {
    /// What Phantom knows of it, kept across restarts: librqbit gets it from here.
    pub(super) record: Record,
    pub(super) lifecycle: State,
    /// Its librqbit side.
    pub(super) lib: Lib,
    /// Its grant under way, a slice of its files asked of their drive (`granting.rs`). Memory only.
    granting: Option<granting::Grant>,
    /// A grant ended at files that a size check is to decide on, and none has looked since: no grant begins
    /// till one has. Memory only.
    look_owed: bool,
    /// What librqbit said of it at the last poll, which clients see until the next.
    polled: Polled,
    /// What was last seen of its files (`looking.rs`): the list and what's decided on read it.
    seen: Seen,
    /// The look at them under way.
    looking: Option<looking::Looking>,
    /// What librqbit wrote before it was stopped is being noted (`noting.rs`).
    noting: Option<super::job::Job>,
    /// How its drive takes names, as last asked.
    pub(super) names: Names,
    /// Its seeding round, counted at each poll.
    pub(super) meter: seeding::Meter,
    /// What librqbit reads of it since its last add, until that's over and the files a check read are
    /// noted ([`check_over`]).
    pub(super) unnoted: Option<Unnoted>,
    /// Each file (by index) as it was before the last read of it that was noted, a check's or a re-check's
    /// ([`notes::Before`]); `None`: nothing was there. What a size check tells a change by (rule 2,
    /// [`Found::changed`](files::Found::changed)). Memory only: none since a start has nothing to compare.
    last_read: BTreeMap<usize, Option<lifecycle::disk::Stamp>>,
    /// The check due or under way is one the person asked for, by Check or by Resume: each add for
    /// it is too ([`Unnoted::asked`]). Not kept across a restart.
    pub(super) asked: bool,
    /// The pieces librqbit saved of it when it was taken out because its destination went away, kept
    /// aside (as for a let-go): put back if its files are as noted once the destination is back, and
    /// gone as soon as it leaves Destination unavailable. Never stored: a start finds it again by the info hash
    /// ([`undo::found`]), unless it can't be trusted.
    pub(super) aside: Option<Stash>,
    /// The pieces librqbit had of it as the person's Check of it Ready took it out, for a Cancel check
    /// to put back (rule 5). Memory only: a crash during the Check leaves nothing saved, and the next
    /// start checks it in full (rule 10). Gone once its phase is past that Check.
    pub(super) before_check: Option<Vec<u8>>,
    /// What reads of its files set Off found, by index (rule 6, `letgo.rs`), until they're let go of.
    /// Memory only.
    pub(super) off_read: BTreeMap<usize, letgo::OffRead>,
    /// Its files set Normal again from their stubs, by index, until a check reads them: each counts as
    /// changed since noted (rule 2, #912), its note gone with its stub, and an add-back before that check
    /// reads its pieces again (`recheck_edited`): what the stub held went with it. Memory only: after a
    /// restart the strict reading applies.
    pub(super) unstubbed: BTreeSet<usize>,
    /// How many times the actor added it to librqbit, for tests.
    #[cfg(test)]
    pub(super) added: u32,
    /// How many times a file edited since it was noted had its pieces checked again (`recheck_edited`).
    #[cfg(test)]
    pub(super) rechecked: u32,
    /// How many times it was started in librqbit, for tests.
    #[cfg(test)]
    pub(super) started: u32,
    /// How many times librqbit was told which files to get while it ran it, for tests.
    #[cfg(test)]
    pub(super) chosen_running: u32,
}

impl Actor {
    /// Takes over the torrents in `records`, wanted running or stopped as each says, and adds those
    /// that belong in librqbit to it: those in `unavailable` (by info hash, with why their destination
    /// can't be reached) are Destination unavailable; those missing files, as a size check finds them
    /// now, are Missing files; neither is added. Those in `unreadable` (with why their .torrent can't
    /// be used) are an error, until a check reads it.
    pub(super) async fn new(
        setup: Setup,
        store: Store,
        records: Vec<Record>,
        mut unavailable: BTreeMap<String, Unavailable>,
        unreadable: BTreeMap<String, String>,
    ) -> Self {
        let Setup { session, data_dir, factory, size_check_every, poll_every, trash, progress, inbox, add_into, probes, seeding, undo } =
            setup;
        let mut torrents = BTreeMap::new();
        for mut record in records {
            let id = record.id;
            let away = unavailable.remove(&record.info_hash);
            // A Delete the service stopped in the middle of (a crash: a stop waits for it) is finished
            // at start (rule 10): it's Deleting again, and `run` goes on with it. With its drive away
            // it can't be: it waits, partly deleted, for a Delete again (Q4).
            if let (RecordPhase::Deleting { files, trashed, stash, unchecked }, Some(_)) = (&mut record.phase, &away)
                && !files.is_empty()
            {
                let kept = std::mem::take(files)
                    .into_iter()
                    .map(|path| Kept { path: AbsolutePath::new(path).expect("saved absolute"), why: KeptWhy::Interrupted })
                    .collect();
                let (trashed, stash, unchecked) = (std::mem::take(trashed), stash.take(), *unchecked);
                record.phase = RecordPhase::DeleteFailed { kept, trashed, stash, unchecked };
            }
            // A Delete cut short that moved nothing (every file gone already, its row not gone yet) leaves the
            // torrent as its files are (#1144): whole again, what it kept aside unnamed.
            if let RecordPhase::Deleting { files, trashed, unchecked, .. } = &record.phase
                && files.is_empty()
                && trashed.is_empty()
            {
                record.phase = RecordPhase::Whole { unchecked: *unchecked, letting_go: false, moving: None };
            }
            // Which files were missing isn't kept: the size check below finds those gone, and what's at
            // their paths is the gate's to judge, by its notes (ADR 0014).
            let phase = match (&record.phase, away) {
                // A Delete that ended with all of it gone but not off the list yet, a crash between: `run`
                // takes it off the list.
                (RecordPhase::Deleting { files, .. }, _) if files.is_empty() => Phase::Deleted,
                // Its files partly in the Trash on purpose, wherever its drive is.
                (RecordPhase::DeleteFailed { kept, unchecked, .. }, away) => {
                    Phase::DeleteFailed { kept: kept.clone(), away, unchecked: *unchecked }
                }
                (RecordPhase::Whole { .. } | RecordPhase::Deleting { .. }, Some(reason)) => {
                    Phase::DestinationUnavailable { reason, files: BTreeSet::new(), gone: BTreeMap::new() }
                }
                // Whatever files went meanwhile: only a check says.
                (phase @ (RecordPhase::Whole { .. } | RecordPhase::Deleting { .. }), None) if phase.unchecked() => Phase::Unchecked,
                (RecordPhase::Whole { .. } | RecordPhase::Deleting { .. }, None) => Phase::Ready,
            };
            // Its .torrent can't be used (it can't be read, or gives the torrent no place in its destination): an
            // error, for Check (or Resume) to read it again, or Remove. Without info, no path is its.
            let phase = match unreadable.get(&record.info_hash) {
                Some(why) if phase != Phase::Deleted => Phase::Error { failure: Broke::AddAgainFailed { detail: why.clone() } },
                Some(_) | None => phase,
            };
            let phase = match &record.phase {
                // A Delete a crash cut short, its drive there: as it was before it, Deleting again.
                RecordPhase::Deleting { files, .. } if !files.is_empty() => Phase::Deleting { was: Box::new(phase) },
                // A move a crash cut short: finished past the point where the record names the new
                // destination, else its files go back where they were. With a drive of it away, it waits
                // ([`Actor::move_goes_on`]).
                RecordPhase::Whole { moving: Some(m), .. } if !m.waits() => match AbsolutePath::new(m.plan.to.clone()) {
                    Ok(to) => Phase::Moving { to, stage: moving::at_start(m), was: Box::new(phase) },
                    Err(_) => phase,
                },
                RecordPhase::Whole { .. } | RecordPhase::Deleting { .. } | RecordPhase::DeleteFailed { .. } => phase,
            };
            // librqbit's saved pieces outlast a crash, and say more than the record of one downloading
            // since; they go as it's taken out, the record's doesn't (#370).
            let had = saved_progress(&super::session_folder(&data_dir), &record).unwrap_or_else(|| record.had.clone());
            // Away, or partly in the Trash: nothing is known of what it has until it's checked. A Delete cut
            // short, which the start finishes, keeps what it had: what it was before is judged by its files as
            // any start judges them (`seen_before_its_delete`), so one it had that's gone is Missing files if
            // nothing of it goes (rules 3 and 10).
            let polled = match phase {
                Phase::DestinationUnavailable { .. } | Phase::DeleteFailed { .. } => Polled::default(),
                Phase::Deleting { .. }
                | Phase::FetchingInfo
                | Phase::FetchFailed { .. }
                | Phase::CheckDue { .. }
                | Phase::Checking { .. }
                | Phase::Ready
                | Phase::Unchecked
                | Phase::FilesDontMatch { .. }
                | Phase::Error { .. }
                | Phase::Deleted
                | Phase::Moving { .. } => Polled::kept(&record, had),
            };
            let mut torrent = Torrent::new(record, phase);
            // Away at a start: the pieces kept while it went outlast the restart, found again by its
            // hash (rule 10: the drive coming back is judged as a start judges it).
            if matches!(torrent.lifecycle.phase, Phase::DestinationUnavailable { .. }) {
                torrent.aside = undo::found(&data_dir, &torrent.record.info_hash);
            }
            torrent.polled = polled;
            // Out of librqbit: what its record says it had.
            torrent.keep_had();
            torrents.insert(id, torrent);
        }
        let watcher_inbox = inbox.clone();
        let watcher = Watcher::start(move |paths| {
            // Waits for room in the inbox, on the watcher's own thread: news dropped would wait for the regular size check.
            if let Some(inbox) = watcher_inbox.upgrade() {
                let _ = inbox.blocking_send(Message::FilesChanged(paths));
            }
        });
        let watcher = watcher.inspect_err(|e| warn!(error = %e, "failed to start the file watcher")).ok();
        let (space, wanted) = watch::channel(space::Wanted::new());
        let space_inbox = inbox.clone();
        let space_every = super::space_every(poll_every);
        #[cfg(test)]
        let space_every = probes.space_every.unwrap_or(space_every);
        space::watch(probes.disks, wanted, space_every, move |report| {
            // A full inbox takes no reading; the next probe is soon.
            space_inbox.upgrade().is_some_and(|inbox| inbox.try_send(Message::Space(report)).is_ok())
        });
        let news_inbox = inbox.clone();
        #[cfg(test)]
        let by_hand = probes.landing.is_some();
        #[cfg(not(test))]
        let by_hand = false;
        let drive_watch = DriveWatch::start(poll_every, probes.mounts, move |news| {
            // A full inbox takes none; it's told again at the next poll. Where a test lands results by hand, it tells the news.
            by_hand || news_inbox.upgrade().is_some_and(|inbox| inbox.try_send(Message::Drive(news)).is_ok())
        });
        let work = Work::new();
        #[cfg(test)]
        let (landing, work) =
            (probes.landing.clone().map(|held| (held, probes.skips.clone())), work.landing_by_hand(probes.landing.is_some()));
        // Each start of the engine is a new epoch: a later one's is larger.
        let epoch = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        let published = watch::Sender::new(Published { epoch, ..Published::default() });
        let (lands, looks) = mpsc::unbounded_channel();
        let actor = Self {
            session,
            data_dir,
            factory,
            store,
            torrents,
            published,
            inbox,
            looks,
            lands,
            watcher,
            size_check_every,
            poll_every,
            rounds_due: None,
            trash,
            progress,
            size_checks: 0,
            polls: 0,
            #[cfg(test)]
            looked: std::sync::atomic::AtomicU64::new(0),
            changes_seen: 0,
            probes_reported: 0,
            #[cfg(test)]
            space_asked: 0,
            add_into,
            disks: BTreeMap::new(),
            allocated: HashMap::new(),
            space,
            full: BTreeSet::new(),
            drive_watch,
            told_unavailable: BTreeMap::new(),
            default_folder: None,
            hard_to_reach: None,
            saved_as: Vec::new(),
            seeding,
            steps: steps::Steps::new(undo),
            ending: false,
            places: places::Rules::default(),
            claims: BTreeMap::new(),
            work,
            noting: Default::default(),
            streams: Vec::new(),
            #[cfg(test)]
            hooks: Hooks {
                landing: landing.map(|(held, skips)| landing::Landing::new(held, skips)),
                checks_end_at_once: probes.checks_end_at_once,
                // Landed by hand, files are opened or granted in one go, the start's too: a slow machine would take another,
                // and one more result would land.
                slice: by_hand.then_some(std::time::Duration::from_secs(60)),
                ..Hooks::default()
            },
            adds_waiting: Vec::new(),
            unasked: false,
            coarse: None,
        };
        let mut actor = actor;
        actor.save();
        actor.save_undo();
        // librqbit restores nothing: each torrent that belongs there is added now, once its files
        // are size-checked as they are, so none missing is made again.
        let ids: Vec<TorrentId> = actor.torrents.keys().copied().collect();
        for &id in &ids {
            actor.seen_before_its_delete(id);
            actor.first_look(id).await;
        }
        actor.first_looks_land().await;
        for &id in &ids {
            if let Err(e) = actor.carry_out(id).await {
                warn!(id, error = ?e, "failed to add a torrent to librqbit at start");
            }
        }
        // Each resumes, listed as its record says: nothing waits for librqbit's sampling.
        for id in ids {
            actor.poll_torrent(id).await;
        }
        actor.publish();
        actor
    }

    /// Ends the file watcher, so a test sees only what the other ways of noticing do.
    #[cfg(test)]
    pub(super) fn stop_watching(&mut self) {
        self.watcher = None;
    }

    /// Torrent `id`'s Delete, if a crash cut one short: what the torrent was before is what its files say
    /// now, as any's is at a start: Missing files, say. If nothing of it goes, it's that again.
    fn seen_before_its_delete(&mut self, id: TorrentId) {
        let Some(Phase::Deleting { was }) = self.torrents.get(&id).map(|t| t.lifecycle.phase.clone()) else { return };
        let Some(seen @ Observation::Files(_)) = self.looked_now(id) else { return };
        let torrent = self.torrents.get_mut(&id).expect("just found");
        torrent.lifecycle.phase = *was;
        torrent.observed(seen);
        torrent.lifecycle.phase = Phase::Deleting { was: Box::new(torrent.lifecycle.phase.clone()) };
    }

    /// Runs till a stop, or till every handle to it is dropped. As it returns it's gone, its torrents, its
    /// session and the records' connection with it: what's still in its inbox is the caller's.
    pub(super) async fn run(mut self, inbox: &mut mpsc::Receiver<Message>) {
        // What waited for a step is gone with its client. What a crash cut short leaves nothing to
        // undo (rule 9): an undo under way goes, and so do the entries of the torrents it touched; the
        // actions it cut short are ended below, from their log (rule 10), with no entry of their own.
        let touched = self.leaving();
        self.report(steps::Fact::Restarted(touched));
        // A Delete that all went of, with only its torrent still listed, is ended.
        let deleted: Vec<TorrentId> =
            self.torrents.iter().filter(|(_, t)| t.lifecycle.phase == Phase::Deleted).map(|(id, _)| *id).collect();
        for id in &deleted {
            let seq = self.delete_cut_short(*id);
            let (ended, finished) = self.delete_ended(*id, true, seq, Vec::new()).await;
            if let Some(ended) = ended {
                self.steps.unanswered(ended);
            }
            if let Err(e) = finished {
                warn!(id, error = ?e, "failed to finish an interrupted Delete");
            }
        }
        // A Delete the crash cut short is finished on its own (rule 10); one a ⌘Z was stopping runs
        // again with its step, and is rolled back.
        let deleting: Vec<TorrentId> =
            self.torrents.iter().filter(|(_, t)| matches!(t.lifecycle.phase, Phase::Deleting { .. })).map(|(id, _)| *id).collect();
        for id in deleting {
            if self.delete_cut_short(id).is_none() {
                self.poll_torrent(id).await;
                self.delete(id, None).await;
            }
        }
        // The other actions the crash cut short end, with nothing to undo.
        self.end_cut_short();
        self.save_undo();
        self.run_steps().await;
        // Those wanted running start.
        self.poll_librqbit().await;
        self.publish();
        let mut poll = tokio::time::interval(self.poll_every);
        poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut size_checks = tokio::time::interval(self.size_check_every);
        size_checks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // Background jobs' results land as they come, and the ticks, but where a test lands them by hand.
        #[cfg(not(test))]
        let lands = true;
        #[cfg(test)]
        let lands = self.hooks.landing.is_none();
        let mut came = Vec::new();
        loop {
            let rounds_due = self.rounds_due;
            // Whether clients may see something else after this turn: all but a poll that found nothing new.
            let mut news = true;
            tokio::select! {
                // What a Delete under way moved is recorded before anything else is handled.
                message = inbox.recv() => match self.went_so_far(message) {
                    Some(Message::Stop(ending, reply)) => {
                        let carried = self.stop(ending, inbox).await;
                        // Its torrents and session go before the answer: nothing of it outlives the stop.
                        drop(self);
                        let _ = reply.send(carried);
                        return;
                    }
                    // As if the process died: nothing more is saved, and a Delete under way is
                    // left where it is.
                    #[cfg(test)]
                    Some(Message::Kill(reply)) => {
                        self.hooks.stopping.store(true, std::sync::atomic::Ordering::SeqCst);
                        self.work.crashed();
                        self.session.stop().await;
                        // Gone before the answer, the records' connection with it, as a process
                        // that died closed it: the next start opens them at once (#643).
                        drop(self);
                        let _ = reply.send(());
                        return;
                    }
                    // Publishes nothing, so what the engine fails to publish stays so: a setup that changes what's
                    // listed publishes it itself (#1723), as no poll that finds nothing new does.
                    #[cfg(test)]
                    Some(Message::Inspect(f)) => {
                        f(&mut self);
                        continue;
                    }
                    #[cfg(test)]
                    Some(Message::Land(last, reply)) => {
                        let landed = self.land(last, inbox).await;
                        let _ = reply.send(landed);
                    }
                    #[cfg(test)]
                    Some(Message::Tick(at_size_check, reply)) => {
                        self.tick_by_hand(at_size_check, inbox).await;
                        let _ = reply.send(());
                    }
                    Some(message) => {
                        #[cfg(test)]
                        let Some(message) = self.parked(message) else { continue };
                        self.handle(message).await
                    }
                    // The engine is gone without stopping: as if the service crashed.
                    None => return,
                },
                Some(done) = self.work.tasks.next(), if lands && !self.work.tasks.is_empty() => {
                    if !self.task_ended(done).await {
                        return;
                    }
                }
                Some((id, moved)) = self.work.went.recv() => self.went(id, moved),
                Some(copied) = self.work.copied.recv(), if lands => {
                    self.move_copied(copied).await;
                    self.run_steps().await;
                }
                _ = self.looks.recv_many(&mut came, looking::LAND_AT_ONCE), if lands => {
                    self.looks_landed(std::mem::take(&mut came)).await;
                    self.run_steps().await;
                }
                Some(noted) = self.noting.join_next(), if !self.noting.is_empty() => {
                    if let Ok(noted) = noted {
                        self.noted(noted);
                    }
                    self.run_steps().await;
                }
                _ = poll.tick(), if lands && self.polling() => news = self.poll_tick().await,
                () = async { tokio::time::sleep_until(rounds_due.expect("polled only then")).await }, if lands && rounds_due.is_some() => {
                    self.keep_rounds();
                }
                _ = size_checks.tick(), if lands => {
                    self.size_check_tick().await;
                    #[cfg(test)]
                    if self.hooks.killed {
                        return;
                    }
                }
            }
            // Gone before its inbox, whose end answers a kill, as that of one still running does:
            // the records are closed by then (#1066).
            #[cfg(test)]
            if self.hooks.killed {
                return;
            }
            // An undo's part held for its torrent's start is over once it has started.
            if self.work.starts_put_off() {
                self.end_started();
                self.run_steps().await;
                news = true;
            }
            self.end_streams_over();
            if news {
                self.publish();
                continue;
            }
            #[cfg(test)]
            {
                assert_eq!(self.published.borrow().snapshot, self.snapshot(), "a poll found nothing new, and there was");
                self.hooks.quiet_polls += 1;
            }
        }
    }

    /// The poll's tick: whether it found anything new, or did anything. If not, the snapshot is as it was, and none is built.
    async fn poll_tick(&mut self) -> bool {
        let found = self.poll_librqbit().await;
        // A torrent librqbit is done sampling: what was held for it goes on.
        let went_on = self.run_steps().await;
        self.polls += 1;
        found || went_on || self.work.holds_any()
    }

    /// The size checks' tick.
    async fn size_check_tick(&mut self) {
        self.watch_folders();
        self.size_check_all().await;
        self.keep_all_had();
    }

    /// Whether the poll has anything to follow: with no torrent listed it doesn't tick, and the
    /// actor sleeps.
    pub(super) fn polling(&self) -> bool {
        !self.torrents.is_empty() || self.work.holds_any()
    }

    /// The snapshots this actor publishes, from the last one.
    pub(super) fn subscribe(&self) -> watch::Receiver<Published> {
        self.published.subscribe()
    }

    /// Has every destination's disk probed now, not at the next tick (every [`super::space_every`]):
    /// what moves a disk's free space most is known to have happened, a write that failed for lack of
    /// space or a download that completed (#932). A probe still going is let finish.
    pub(super) fn probe_space_now(&mut self) {
        #[cfg(test)]
        {
            self.space_asked += 1;
        }
        // Finder's figures too, kept a moment otherwise.
        space::moved();
        // The same keys, sent again: `probes::watch` probes what it's told of at once.
        self.space.send_modify(|_| {});
    }

    /// Publishes the snapshot the state makes now, if it isn't the last one, and tells
    /// `space::watch` what to probe now, and the drive watch which folders to ask of.
    pub(super) fn publish(&self) {
        self.drive_watch.want(self.folders_to_reach());
        let counted = self.counted();
        let next = self.snapshot_of(&counted);
        let mut wanted = space::Wanted::new();
        for (_, destination, files) in counted {
            let wanted = wanted.entry(destination.clone()).or_default();
            for (path, len) in files {
                let longest = wanted.entry(path).or_default();
                *longest = len.max(*longest);
            }
        }
        self.space.send_if_modified(|last| {
            let changed = *last != wanted;
            if changed {
                *last = wanted;
            }
            changed
        });
        self.published.send_if_modified(|last| {
            let changed = last.snapshot != next;
            if changed {
                *last = Published { version: last.version + 1, snapshot: next, ..*last };
            }
            changed
        });
    }

    /// Answers a client, once its answer's effect is published.
    fn answer<T>(&self, reply: oneshot::Sender<T>, answer: T) {
        self.publish();
        let _ = reply.send(answer);
    }

    /// What clients see of the torrents now.
    #[cfg(test)]
    pub(super) fn snapshot(&self) -> Snapshot {
        self.snapshot_of(&self.counted())
    }

    /// What clients see of the torrents now, `counted` being those that count on their disks ([`Actor::counted`]).
    fn snapshot_of(&self, counted: &[Counted]) -> Snapshot {
        let details = self.watched().filter_map(|id| Some((id, self.details(id).ok()?))).collect();
        let torrents = self.listing();
        let needs = counted.iter().filter(|(id, ..)| self.shown(*id).is_some()).filter_map(|(id, destination, files)| {
            Some((*id, *destination, space::needs(files.iter().map(|(path, len)| (*len, self.allocated.get(path).copied())))?))
        });
        let volumes = space::volumes(needs, &self.disks);
        Snapshot {
            torrents,
            details,
            volumes,
            undo: self.steps.machine().stacked(),
            left: self.steps.machine().why_left().cloned().collect(),
            default_unavailable: self.default_folder.as_ref().and_then(|folder| self.told_unavailable.get(folder)).cloned(),
            hard_to_reach: self.hard_to_reach,
            saved_as: self.saved_as.clone(),
        }
    }

    /// The torrents that count on their disks ([`lifecycle::counts`]: wanted running, the destination
    /// not unavailable), with info. What each needs comes from what's allocated to its files, never from its
    /// progress, which is a check's while it's checked.
    fn counted(&self) -> Vec<Counted<'_>> {
        let counting = self.torrents.iter().filter(|(_, t)| lifecycle::counts(&t.lifecycle));
        counting
            .filter_map(|(&id, torrent)| {
                let record = &torrent.record;
                let folder = record.output_folder()?;
                let files = record.info.as_ref()?.files.iter().enumerate();
                let getting = files.filter(|(index, f)| !f.padding && record.priority(*index).gets());
                Some((id, &record.destination, getting.map(|(index, f)| (folder.join(record.file_path(index, f)), f.len)).collect()))
            })
            .collect()
    }

    /// The folders the drive watch asks of: each torrent's destination, and the default one.
    fn folders_to_reach(&self) -> BTreeSet<AbsolutePath> {
        let destinations = self.torrents.values().filter(|t| t.record.info.is_some()).map(|t| &t.record.destination);
        let folders: BTreeSet<&AbsolutePath> = destinations.chain(&self.default_folder).collect();
        folders.into_iter().cloned().collect()
    }

    /// The default destination is `folder` now: what was found of the last one is no longer said,
    /// in the snapshot the answer waits for.
    fn default_folder(&mut self, folder: Option<AbsolutePath>, reply: oneshot::Sender<()>) {
        // Of a folder not watched till now, whatever was told once is old: it's told anew.
        let watched = self.folders_to_reach();
        self.told_unavailable.retain(|folder, _| watched.contains(folder));
        self.default_folder = folder;
        self.answer(reply, ());
    }

    /// The drive watch's news (ADR 0017). It's kept for Settings to show, and the torrents there whose status says something
    /// else are looked at: the look asks the drive for itself, and decides.
    async fn drive_news(&mut self, News { folder, unavailable }: News) {
        let says = |t: &Torrent| {
            if let Phase::DestinationUnavailable { reason, .. } = &t.lifecycle.phase { Some(reason.clone()) } else { None }
        };
        let there = self.torrents.iter().filter(|(_, t)| t.record.destination == folder);
        let ids: Vec<TorrentId> = there.filter(|(_, t)| says(t) != unavailable).map(|(id, _)| *id).collect();
        match unavailable.filter(|_| self.folders_to_reach().contains(&folder)) {
            Some(reason) => self.told_unavailable.insert(folder, reason),
            None => self.told_unavailable.remove(&folder),
        };
        self.look_for_news(ids).await;
    }

    /// What a probe of a destination found: its disk, or that it stalled (what's free there is
    /// unknown, where it's mounted still known), and what's allocated to its files.
    fn space(&mut self, report: space::Report) {
        match report.found {
            space::Found::Stalled => {
                if let Some(known) = self.disks.get_mut(&report.destination) {
                    known.free_bytes = None;
                }
            }
            space::Found::Read(reading) => {
                match reading.disk {
                    Some(disk) => {
                        let known = space::Known { mount: disk.mount, name: disk.name, free_bytes: Some(disk.free_bytes) };
                        self.disks.insert(report.destination, known);
                    }
                    None => {
                        self.disks.remove(&report.destination);
                    }
                }
                self.allocated.extend(reading.allocated);
            }
        }
        // Only what's still probed: a torrent that counts again is unknown until probed.
        let wanted = self.space.borrow();
        self.allocated.retain(|path, _| wanted.values().any(|files| files.contains_key(path)));
        self.disks.retain(|destination, _| wanted.contains_key(destination));
    }

    /// The torrents whose details the snapshot carries: every one clients see as it is, as no
    /// client says which it shows yet. Those without info have none, nor those an undo is bringing
    /// back, until they're back.
    fn watched(&self) -> impl Iterator<Item = TorrentId> + '_ {
        self.torrents.keys().copied().filter(|id| self.shown(*id).is_some_and(|s| s.was.is_none()))
    }

    async fn handle(&mut self, message: Message) {
        match &message {
            Message::Command { ids, command, .. } => debug!(?ids, command = %kind(command), "engine: command"),
            Message::Moves { moves, .. } => debug!(count = moves.len(), "engine: moves"),
            Message::Add { .. }
            | Message::Clashes { .. }
            | Message::FreeName { .. }
            | Message::OwnFolder { .. }
            | Message::Stream { .. }
            | Message::AddFinished { .. }
            | Message::Claim { .. }
            | Message::Probed { .. }
            | Message::FilesChanged(_)
            | Message::OffRead { .. }
            | Message::Rechecked { .. }
            | Message::GoOn { .. }
            | Message::GrantOn { .. }
            | Message::Initialized(_)
            | Message::Space(_)
            | Message::DefaultFolder(..)
            | Message::Drive(_)
            | Message::Stop(..)
            | Message::Resume(..)
            | Message::Seeding(_)
            | Message::HardToReach(_)
            | Message::Undo(_) => {}
            #[cfg(test)]
            Message::Inspect(_) | Message::Kill(_) | Message::Land(..) | Message::Tick(..) => {}
        }
        match message {
            Message::Add { prepared, paused, reply } => self.add(prepared, paused, reply),
            Message::Command { ids, command, reply } => self.arrive(ids, command, reply).await,
            Message::Moves { to, moves, reply } => self.arrive_moves(to, moves, reply).await,
            Message::Clashes { ids, to, names, reply } => drop(reply.send(self.clashes(ids, to, names).await)),
            Message::FreeName { id, to, reply } => drop(reply.send(self.free_name(id, &to))),
            Message::OwnFolder { id, reply } => drop(reply.send(self.own_folder(id))),
            Message::Stream { id, file, reply } => drop(reply.send(self.stream(id, file))),
            Message::AddFinished { id, task, added } => self.add_finished(id, task, added).await,
            Message::Claim { id, task, files, reply } => self.claim(id, task, files, reply),
            Message::Probed { probe, taken } => self.probed(&probe, taken),
            Message::FilesChanged(paths) => {
                self.files_changed(&paths).await;
                #[cfg(test)]
                self.hooks.changed.extend(paths);
                self.changes_seen += 1;
            }
            Message::OffRead { id, info_hash, index, read } => {
                self.off_read(id, info_hash, index, read).await;
                self.run_steps().await;
            }
            Message::Rechecked { id, ticket, rechecked } => {
                self.rechecked(id, &ticket, rechecked).await;
                self.run_steps().await;
            }
            Message::GoOn { id, ticket, opening, went } => {
                self.go_on(id, &ticket, *opening, went).await;
                self.run_steps().await;
            }
            Message::GrantOn { id, ticket, slice } => {
                self.grant_on(id, &ticket, *slice).await;
                self.run_steps().await;
            }
            Message::Initialized(id) => {
                self.poll_torrent(id).await;
                self.run_steps().await;
            }
            Message::Space(report) => {
                self.space(report);
                self.probes_reported += 1;
            }
            Message::DefaultFolder(folder, reply) => self.default_folder(folder, reply),
            Message::Drive(news) => {
                #[cfg(test)]
                let away = self.away_as_told(&news);
                self.drive_news(news).await;
                #[cfg(test)]
                self.still_away(&away);
                self.probes_reported += 1;
            }
            // Applied at the next poll.
            Message::Seeding(limits) => self.seeding = limits,
            Message::HardToReach(cause) => self.hard_to_reach = cause,
            Message::Undo(reply) => self.undo(reply).await,
            Message::Stop(..) => unreachable!("handled by run"),
            Message::Resume(carried, reply) => {
                let answers = self.steps.resume(carried);
                self.save_undo();
                self.deliver(answers);
                self.publish();
                let _ = reply.send(());
                self.run_steps().await;
            }
            #[cfg(test)]
            Message::Inspect(_) | Message::Kill(_) | Message::Land(..) | Message::Tick(..) => unreachable!("handled by run"),
        }
    }

    /// Stops everything; returns the pieces each torrent (by info hash) has, for `Engine::stop`,
    /// and the Moves a restart for new settings didn't start.
    async fn stop(&mut self, ending: Ending, inbox: &mut mpsc::Receiver<Message>) -> steps::WaitingMoves {
        // At a shutdown, what waits on a lane doesn't start: its client hears the service is
        // stopping, and an action leaves the stack as one that never started. The undos, pressed,
        // still run: an Undo never waits. At a restart for new settings the service carries on, so
        // everything waiting runs first, as asked, but a Move waiting its turn: the restart waits
        // only for the one under way, and those waiting go on once the engine is back (ADR 0008).
        #[cfg(test)]
        self.hooks.stopping.store(true, std::sync::atomic::Ordering::SeqCst);
        // Its worker's other tasks and tokio's timers, which a test waits by, go on elsewhere meanwhile (#1778).
        #[cfg(test)]
        if self.hooks.stop_gate.is_held() {
            tokio::task::block_in_place(|| self.hooks.stop_gate.wait());
        }
        // They hold librqbit's torrents, which save the pieces they have as they go.
        self.end_streams().await;
        match ending {
            Ending::Shutdown => self.report(steps::Fact::Stopping),
            Ending::Restart => self.report(steps::Fact::Restarting),
        }
        // At a shutdown, a move whose files aren't in place yet goes back, as a start after a crash
        // would have it. At a restart for new settings it's long work under way: the restart waits
        // for it, as for a Delete (ADR 0008).
        if ending == Ending::Shutdown {
            self.interrupt_moves().await;
        }
        // What was held for librqbit's sampling runs now, and what's under way ends first, so how
        // it went is saved, and so do the undos after it. One whose files are back is over, started
        // or not.
        self.ending = true;
        self.end_started();
        self.start_held().await;
        #[cfg(test)]
        let mut dies = self.hooks.dies_while_stopping.take();
        #[cfg(not(test))]
        let mut dies: Option<oneshot::Receiver<()>> = None;
        loop {
            self.progress.made();
            tokio::select! {
                // As if the process died here (a test's): nothing more is saved.
                true = asked(&mut dies), if dies.is_some() => {
                    self.session.stop().await;
                    return Default::default();
                }
                // The runtime ending cancelled a task: nothing more is saved, as at a crash.
                Some(done) = self.work.tasks.next(), if !self.work.tasks.is_empty() => {
                    if !self.task_ended(done).await {
                        return Default::default();
                    }
                }
                // Each item a trashing moves is saved as it goes, as before the stop: a stop cut
                // short (past its deadline, a power cut) still knows where it went.
                Some((id, moved)) = self.work.went.recv(), if self.work.deleting() => self.went(id, moved),
                Some(noted) = self.noting.join_next(), if !self.noting.is_empty() => {
                    if let Ok(noted) = noted {
                        self.noted(noted);
                    }
                    self.run_steps().await;
                }
                // A restart waits for a move's copy: what it copied still shows.
                Some(copied) = self.work.copied.recv(), if !self.work.tasks.is_empty() => {
                    self.move_copied(copied).await;
                    self.publish();
                }
                // Cancel move takes a Move out of the queue meanwhile: the service sends it here
                // while it restarts. Nothing else is sent, but the actor's own news, which a stop
                // never needed. Only while a task runs, so the arm below still ends the stop.
                Some(message) = inbox.recv(), if ending == Ending::Restart && !self.work.tasks.is_empty() => {
                    if let Message::Command { ids, command: TorrentCommand::CancelMove, reply } = message {
                        self.arrive(ids, TorrentCommand::CancelMove, reply).await;
                    }
                }
                else => {
                    // A safety net: every arm above runs what its end let start already.
                    self.run_steps().await;
                    self.start_held().await;
                    if self.work.idle() && !self.moving() {
                        break;
                    }
                }
            }
        }
        // No grant goes on: what each made is noted, and saved with the rest.
        for id in self.torrents.keys().copied().collect::<Vec<_>>() {
            self.drop_grant(id);
        }
        // A slice at a file is let leave it, so it's noted as it is; not for longer than any drive is waited for.
        tokio::task::spawn_blocking(drives::finish).await.expect("it only waits");
        for id in self.torrents.keys().copied().collect::<Vec<_>>() {
            self.note_made(id);
        }
        // One back without the pieces it let go of, but for its files being opened: nothing of the let-go is left to do.
        let back = |t: &Torrent| matches!(t.lib, lib::Lib::Opening(_)) && t.record.phase.letting_go() && t.lifecycle.phase == Phase::Ready;
        for id in self.torrents.iter().filter(|(_, t)| back(t)).map(|(id, _)| *id).collect::<Vec<_>>() {
            self.let_go_ended(id);
        }
        let mut running = Vec::new();
        // The files librqbit may have written since their notes were kept: kept again once it's stopped.
        let wrote: Vec<(TorrentId, BTreeSet<usize>)> =
            self.torrents.iter().map(|(id, t)| (*id, t.written().files)).filter(|(_, files)| !files.is_empty()).collect();
        for torrent in self.torrents.values_mut() {
            torrent.keep_had();
            torrent.record.round = torrent.meter.round;
            match &torrent.lib {
                lib::Lib::In(handle) if matches!(handle.stats().state, TorrentStatsState::Live) => running.push(handle.clone()),
                lib::Lib::Adding(task) => task.abort(),
                // One whose files are checked again, or opened: compared with their notes at the next start (rule 10).
                lib::Lib::In(_) | lib::Lib::Resuming(_) | lib::Lib::Rechecking(_) | lib::Lib::Opening(_) | lib::Lib::Out => {}
            }
        }
        self.save();
        for handle in running {
            self.progress.made();
            if let Err(e) = self.session.pause(&handle).await {
                warn!(error = %e, "failed to pause a torrent while stopping");
            }
        }
        // An abort lands at the add's next wait: the stop waits for it, so nothing of the add (its
        // `.torrent` copy, say) is written after.
        for torrent in self.torrents.values_mut() {
            if let lib::Lib::Adding(task) = &mut torrent.lib {
                let _ = task.await;
            }
        }
        self.session.stop().await;
        // A slice given up on above can have recorded the file it had just made again since, once it has its first
        // byte (`slots.rs`): noted as it is now, or the next start takes it for a person's on exFAT and FAT.
        for id in self.torrents.keys().copied().collect::<Vec<_>>() {
            self.note_made(id);
        }
        // Its writes done, the notes of what it wrote keep each file as it is: the next start starts
        // each torrent nothing changed at once (rule 10).
        let mut refreshed = false;
        for (id, files) in &wrote {
            refreshed |= self.refresh_notes(*id, Notes::Of(files.clone()));
        }
        // On a file system with coarse times (HFS+, FAT), a file written within its tick isn't
        // settled: a start would check its torrent. The stop waits the tick out (at most 2 s, and
        // only then), and keeps it again.
        let unsettled = wrote.iter().map(|(id, _)| id).filter(|id| notes::unsettled(&self.torrents[*id].record.notes).next().is_some());
        let tick = unsettled.map(|id| self.coarse.unwrap_or_else(|| crate::platform::tick(&self.torrents[id].record.destination))).max();
        if let Some(tick) = tick.filter(|t| !t.is_zero()) {
            tokio::time::sleep(tick.min(std::time::Duration::from_secs(2))).await;
            for (id, _) in &wrote {
                refreshed |= self.refresh_notes(*id, Notes::Unsettled);
            }
        }
        if refreshed {
            self.save();
        }
        let carried = self.steps.carry();
        self.save_undo();
        carried
    }

    /// Whether a stop has begun.
    fn ending(&self) -> bool {
        self.ending
    }

    /// Handles the end of a task ([`Work::tasks`]), then starts what it lets start: whether it came to
    /// anything ([`came_to`]).
    async fn task_ended(&mut self, done: Result<TaskEnd, tokio::task::JoinError>) -> bool {
        let done = came_to(done);
        // What was seen of its files, or is being looked at, is of before they went or came.
        if let Some(torrent) = done.as_ref().and_then(|done| self.torrents.get_mut(&done.torrent())) {
            torrent.look_over();
        }
        match done {
            Some(TaskEnd::Trashed(id, carried, planned)) => self.trashed(id, carried, planned).await,
            Some(TaskEnd::FilesTrashed(ended)) => self.files_trashed(ended).await,
            Some(TaskEnd::Replaced(ended)) => self.over_ended(ended).await,
            Some(TaskEnd::PutBack(seq, id, put)) => self.put_back_ended(seq, id, put).await,
            Some(TaskEnd::Move(id, moved)) => self.move_task_ended(id, moved).await,
            None => return false,
        }
        self.run_steps().await;
        true
    }

    /// [`Torrent::decide`] of torrent `id`: its side effects (saving the record, the size check, `asked`) are
    /// [`Actor::event`]'s, or the caller's.
    fn decide(&mut self, id: TorrentId, event: &Event) -> Result<(Phase, bool), Failure> {
        let torrent = self.torrents.get_mut(&id).ok_or(Failure::torrent(id, Refusal::NotInList))?;
        let decided = torrent.decide(event);
        decided.map_err(|refusal| {
            // The lifecycle asks first without paths: the files are the engine's to name.
            let refusal = if matches!(refusal, Refusal::AsksFirst { .. }) { Refusal::AsksFirst { yours: self.yours(id) } } else { refusal };
            Failure::torrent(id, refusal)
        })
    }

    /// The person's files of torrent `id` that don't match, which a Replace sends to the Trash, each
    /// below the folder it was added into (it starts with the torrent's own folder or file name).
    pub(super) fn yours(&self, id: TorrentId) -> Vec<PathBuf> {
        let Ok(details) = self.details(id) else { return Vec::new() };
        let Some(name) = details.location.file_name() else { return Vec::new() };
        let below = |f: &proto::File| if details.is_file { PathBuf::from(name) } else { Path::new(name).join(&f.path) };
        details.files.iter().filter(|f| f.mismatched).map(below).collect()
    }

    /// Decides `event` for torrent `id` ([`Actor::decide`]), then makes librqbit match; once its phase changes, its files
    /// are size-checked, and that's decided too. A refused command fails with the reason.
    pub(super) async fn event(&mut self, id: TorrentId, mut event: Event) -> Result<(), Failure> {
        let session = self.session_folder();
        #[cfg(test)]
        let noting_held = self.hooks.noting_held;
        #[cfg(not(test))]
        let noting_held = false;
        let ending = self.ending();
        loop {
            let (before, wants_changed) = self.decide(id, &event)?;
            let torrent = self.torrents.get_mut(&id).expect("just decided");
            // A file that was missing has its bytes unreadable: what
            // librqbit said of it last (kept through a check, or saved as the service stopped) isn't
            // counted while it's shown, until its check ends (#290, #366). Only shown: what librqbit
            // said stays as it was, as it's saved and what's decided from (is a file there still
            // the torrent's own).
            track_uncounted(&mut torrent.polled.uncounted, &before, &torrent.lifecycle.phase);
            // Not what's missing of one whose check was cancelled: it's Missing files at start, as any is.
            let settled = torrent.record.phase.settle(&torrent.lifecycle.phase);
            // Back with a file that can't be its own: whatever makes it run again, the rest is checked
            // in full, as any that was away (one away at a start still has its pieces saved). Before
            // it's saved as missing: a crash between leaves one checked in full, not pieces trusted.
            if matches!((&before, &torrent.lifecycle.phase), (Phase::DestinationUnavailable { .. }, Phase::FilesDontMatch { .. })) {
                bitv::forget(&bitv::path(&session, &torrent.record.info_hash));
            }
            // Back, and no file differs from its note (rule 10): it resumes with the pieces kept aside. Any
            // other way out of Away lets them go (a Check forgets what's saved as it adds the torrent).
            let away = |p: &Phase| matches!(p, Phase::DestinationUnavailable { .. });
            if away(&before)
                && !away(&torrent.lifecycle.phase)
                && let Some(aside) = torrent.aside.take()
            {
                let saved = bitv::path(&session, &torrent.record.info_hash);
                if torrent.lifecycle.phase == Phase::Ready
                    && let Err(e) = aside.restore_pieces(&saved)
                {
                    warn!(id, error = %e, "couldn't put back the pieces kept while the destination was away: checked in full");
                    bitv::forget(&saved);
                }
                let _ = std::fs::remove_dir_all(&aside.dir);
            }
            let checks = |p: &Phase| matches!(p, Phase::CheckDue { .. } | Phase::Checking { .. });
            // The pieces kept for a Cancel check are the Check's from Ready alone, kept through a Delete
            // of it, which puts the Check back if it's refused (#1059).
            if !matches!(torrent.lifecycle.phase.was(), Phase::CheckDue { was } | Phase::Checking { was } if **was == Phase::Ready) {
                torrent.before_check = None;
            }
            // The person's Check or Resume: its check gets a file that went from nothing (#757). Asked
            // of none that isn't due any more, but one a Delete halts, which goes again if that's refused.
            let checked = |p: &Phase| checks(if let Phase::Deleting { was } = p { was } else { p });
            if checked(&torrent.lifecycle.phase) && !checked(&before) {
                torrent.asked = !self.unasked && matches!(event, Event::Command(proto::Action::Check | proto::Action::Resume));
            } else if !checked(&torrent.lifecycle.phase) {
                torrent.asked = false;
            }
            // librqbit's check since the torrent was added is over: the files it read are noted, those
            // it found enough of; those it didn't, at their paths, aren't the torrent's, and stop it
            // (#374). Saved with the phase. Told by librqbit, not by the phase: a small torrent's check
            // can be over before the actor sees it Checking, or sees the torrent at all (an add's
            // first). Once the phase is past its check too; one that ended elsewhere (Missing files,
            // Unchecked, away) notes nothing. Nor does one that ends while the engine stops (an
            // undo's, say): whether the actor sees it end before the stop does is a race, so each
            // file keeps the note it had, and one no note names stays the person's; the next start
            // compares them as rule 10 says (#773).
            let (mut theirs, mut cut) = (BTreeSet::new(), BTreeMap::new());
            if let Some(full) = check_over(torrent, &session)
                && !checks(&torrent.lifecycle.phase)
                && !noting_held
                && !ending
            {
                let added = torrent.unnoted.take().expect("just seen");
                if full && matches!(torrent.lifecycle.phase, Phase::Ready | Phase::FilesDontMatch { .. }) {
                    let found = found(&session, &torrent.record, &std::mem::take(&mut torrent.unstubbed), self.factory.storage());
                    (theirs, cut) = note_checked(torrent, self.factory.storage(), &found, &added);
                    // What it read is noted as it was before it read (rule 10): a write under way while it read
                    // then differs at the next compare.
                    keep_notes(torrent, self.coarse, Notes::All, &added.before);
                    let files = torrent.record.info.as_ref().map_or(0, |i| i.files.len());
                    torrent.last_read = (0..files).map(|i| (i, added.before.get(&i).copied())).collect();
                    #[cfg(test)]
                    if let Some(noted) = self.hooks.on_noted.take() {
                        noted();
                    }
                    torrent.observed(Observation::DontMatch { files: theirs.iter().chain(cut.keys()).copied().collect() });
                }
            }
            if !theirs.is_empty() {
                self.forget_had(id, &theirs).await;
            }
            if !cut.is_empty() {
                self.still_had(id, &cut).await?;
            }
            let torrent = self.torrents.get_mut(&id).expect("just decided");
            let (wants, round) = (torrent.lifecycle.wants, torrent.meter.round);
            // Before librqbit is made to match, which can drop the pieces it saved. Saved at every
            // change, not only when it learnt something: a save that failed then is made up for, as
            // the store writes what differs from its last successful one (#370).
            let phase_changed = torrent.lifecycle.phase != before;
            if phase_changed {
                torrent.keep_had();
            }
            let record = &mut torrent.record;
            if wants_changed || phase_changed || record.phase != settled {
                record.wants = wants;
                record.round = round;
                // Only lifted here: kept untouched by the Delete's trashing, off the actor, as
                // that waits for a disk write (see `delete`).
                let phase = &torrent.lifecycle.phase;
                let keeps =
                    matches!(phase, Phase::Deleting { .. }) || matches!(phase, Phase::DeleteFailed { kept, .. } if !kept.is_empty());
                if !keeps {
                    self.factory.keep_untouched(&record.info_hash, false);
                }
                record.phase = settled;
                self.save();
            }
            self.carry_out(id).await?;
            let moved = self.torrents.get(&id).is_some_and(|t| t.lifecycle.phase != before);
            // Ends: a size check decided on the files as they are leaves the phase as it is, so one
            // is made only if the phase moved (at every poll of every torrent, it would cost a
            // `read_dir` and a stat per file for nothing).
            if !moved {
                return Ok(());
            }
            event = match self.last_seen(id) {
                Some(seen) => Event::Observed(seen),
                None => match self.ask_look(id, true) {
                    Asking::Away(reason) => Event::Observed(Observation::DestinationGone { reason }),
                    Asking::Looks | Asking::None => return Ok(()),
                },
            };
        }
    }

    /// Makes librqbit match the torrent, its lifecycle and its record ([`lib::reconcile`]), step by
    /// step: one in librqbit to be checked is taken out, then added again.
    pub(super) async fn carry_out(&mut self, id: TorrentId) -> Result<(), Failure> {
        // Out, then in, its files' order set on the way: no more steps than that make it match.
        for _ in 0..4 {
            let Some(torrent) = self.torrents.get(&id) else { return Ok(()) };
            let todo = self.reconcile(id, torrent);
            // Stopped, with nothing else to do: what's kept aside of its files goes into them (#1640).
            let write_in = if todo.is_none() { self.to_write_in(id) } else { BTreeSet::new() };
            // Its grant under way is for a start, for files it's to get as it runs, or for what's kept aside: anything else
            // ends it.
            let waits = |why: lib::Why| matches!(why, lib::Why::Start(gate::Status::Waits) | lib::Why::Priorities(gate::Status::Waits));
            let grants = match todo {
                Some(lib::Do::Start | lib::Do::Priorities | lib::Do::Order) => true,
                Some(lib::Do::Hold(why)) => waits(why),
                Some(lib::Do::Resume | lib::Do::Check | lib::Do::TakeOut | lib::Do::Stop) => false,
                None => !write_in.is_empty(),
            };
            if !grants || torrent.granting.as_ref().is_some_and(|grant| grant.outdated(&torrent.gets_here())) {
                self.drop_grant(id);
            }
            let Some(torrent) = self.torrents.get(&id) else { return Ok(()) };
            let Some(todo) = todo else {
                return if write_in.is_empty() { Ok(()) } else { self.write_in(id, &write_in).await };
            };
            let handle = torrent.lib.torrent().cloned();
            match (todo, handle) {
                (lib::Do::Resume, _) => self.add_to_librqbit(id, false).await?,
                (lib::Do::Check, _) => self.add_to_librqbit(id, true).await?,
                (lib::Do::TakeOut, _) => self.take_out(id).await?,
                // Its start, or files to get as it runs, are held: meanwhile librqbit gets none of those set Off since,
                // which needs no file granted.
                (lib::Do::Hold(_), Some(handle)) => {
                    let (gets, normal) = (handle.gets(), torrent.gets_here());
                    if !gets.is_subset(&normal) {
                        self.session.update_only_files(&handle, &gets.intersection(&normal).copied().collect()).await?;
                    }
                    return Ok(());
                }
                (lib::Do::Hold(_), _) => return Ok(()),
                (lib::Do::Start, Some(handle)) => {
                    let normal = self.torrents[&id].gets_here();
                    if !self.grant(id, &handle, &normal).await? {
                        return Ok(());
                    }
                    self.ask_for_all_not_had(&handle).await?;
                    self.session.unpause(&handle).await?;
                    // librqbit's upload counter starts again with the torrent.
                    if let Some(torrent) = self.torrents.get_mut(&id) {
                        torrent.meter.librqbit_started();
                        #[cfg(test)]
                        {
                            torrent.started += 1;
                        }
                    }
                }
                (lib::Do::Stop, Some(handle)) => {
                    let wrote = torrent.written();
                    self.session.pause(&handle).await?;
                    self.note_stopped(id, wrote);
                    // For the list, as what it wrote is done. Out of reach, the next size check says so.
                    self.begin_anew(id);
                }
                (lib::Do::Priorities, Some(handle)) => {
                    // A file it's to get as it runs is let write first.
                    let gets = torrent.gets_here();
                    if handle.live().is_some() && !self.grant(id, &handle, &gets).await? {
                        return Ok(());
                    }
                    // Not running, it's handed them as they are: a grant for when it ran is over.
                    self.drop_grant(id);
                    let normal = self.torrents[&id].gets_here().into_iter().collect();
                    #[cfg(test)]
                    if handle.live().is_some() {
                        self.torrents.get_mut(&id).expect("just found").chosen_running += 1;
                    }
                    self.session.update_only_files(&handle, &normal).await?;
                }
                (lib::Do::Order, Some(handle)) => handle.set_file_order(torrent.record.file_order())?,
                (lib::Do::Start | lib::Do::Stop | lib::Do::Priorities | lib::Do::Order, None) => {
                    unreachable!("only on a torrent librqbit has")
                }
            }
        }
        Ok(())
    }

    /// Whether torrent `id` is to start but librqbit hasn't started it yet: added back to run, while
    /// librqbit adds it or reads the pieces it saved; or in librqbit, its start not carried out yet,
    /// or put off by a file busy (tried again at the next event). Not for what keeps it from
    /// starting until something else changes (a file to let go of, one of a size it can't have):
    /// those end as their own events come. Nor while its edited files are checked again: that takes as
    /// long as they take to read, so it's back, being checked, and its commands wait on its lane.
    pub(super) fn start_put_off(&self, id: TorrentId) -> bool {
        let Some(t) = self.torrents.get(&id) else { return false };
        let to_run = t.lifecycle.wants == Wants::Run && t.lifecycle.phase == Phase::Ready;
        match self.reconcile(id, t) {
            // Whether it can be is told as its files are opened.
            _ if matches!(t.lib, lib::Lib::Opening(_)) => to_run || self.opens_first(id),
            _ if matches!(t.lib, lib::Lib::Adding(_) | lib::Lib::Resuming(_)) => to_run,
            // Its start comes after.
            Some(lib::Do::Resume | lib::Do::Order) => to_run,
            Some(lib::Do::Start | lib::Do::Hold(lib::Why::Start(gate::Status::Waits))) => true,
            Some(lib::Do::Check | lib::Do::TakeOut | lib::Do::Stop | lib::Do::Priorities | lib::Do::Hold(_)) | None => false,
        }
    }

    /// Whether librqbit's check of torrent `id` since it was added is over, and what it read isn't
    /// noted yet ([`check_over`]).
    #[cfg(test)]
    pub(super) fn check_over_unnoted(&self, id: TorrentId) -> bool {
        self.torrents.get(&id).is_some_and(|t| check_over(t, &self.session_folder()) == Some(true))
    }

    /// Opens the test's gate on noting ([`Actor::noting_held`]): torrent `id`'s check is noted as the
    /// next message is handled, as librqbit's end of it would be, and `noted` runs right after.
    #[cfg(test)]
    pub(super) fn release_noting(&mut self, id: TorrentId, noted: impl FnOnce() + Send + Sync + 'static) {
        self.hooks.noting_held = false;
        self.hooks.on_noted = Some(Box::new(noted));
        if let Some(inbox) = self.inbox.upgrade() {
            inbox.try_send(Message::Initialized(id)).expect("room in the inbox");
        }
    }

    /// Grants torrent `id`'s files it gets now, on the actor, as its start does, noting what it made:
    /// whether every one was.
    #[cfg(test)]
    pub(super) fn grant_now(&mut self, id: TorrentId) -> bool {
        let Some(torrent) = self.torrents.get(&id) else { return false };
        let (Some(info), Some(handle)) = (&torrent.record.info, torrent.lib.torrent()) else { return false };
        let granting = Granting::of(info, handle.stats().file_progress, torrent.record.destination.to_path_buf(), &torrent.record.notes);
        let (files, mut so_far) = (torrent.record.normal(), Granted::default());
        self.factory.storage().wake(&torrent.record.info_hash);
        self.factory.storage().grant(&torrent.record.info_hash, &granting, &files, &BTreeMap::new(), &mut so_far, Duration::MAX);
        self.note_made(id);
        so_far.refused.is_empty()
    }

    /// Has librqbit, stopped, ask its peers for every piece it doesn't have of the files it gets.
    /// One whose hash it was checking as it was paused it neither has nor asks for again (#375,
    /// ikatson/rqbit#773), but a file it's told to get has all its missing pieces asked for: so it's
    /// told to get none, then the same files. No piece is had or lost by it. Both run before the
    /// actor polls again, so no client sees it getting none. Once librqbit queues such a
    /// piece itself, this can go.
    async fn ask_for_all_not_had(&self, handle: &Held) -> Result<()> {
        let stats = handle.stats();
        if !matches!(stats.state, TorrentStatsState::Paused) || stats.finished {
            return Ok(());
        }
        let files = handle.gets().into_iter().collect();
        self.session.update_only_files(handle, &HashSet::new()).await?;
        self.session.update_only_files(handle, &files).await?;
        Ok(())
    }

    /// Adds torrent `id` to librqbit from its record, stopped, its files where the record says and
    /// getting those it says; under its own id, so no two of librqbit's torrents share one. `checks`:
    /// with none of the pieces librqbit saved, so it checks them all; else with them, resuming
    /// ([`lib::Lib::Resuming`]). Not while its drive doesn't answer. On failure it's an Error, out of librqbit, until Resume or Check adds
    /// it again.
    async fn add_to_librqbit(&mut self, id: TorrentId, checks: bool) -> Result<(), Failure> {
        self.add_or_recheck(id, checks, false).await
    }

    /// [`Actor::add_to_librqbit`]; `again`: a file of it changed as its edited files were checked again, so
    /// they're read a second time, the last ([`Actor::rechecked`]).
    async fn add_or_recheck(&mut self, id: TorrentId, checks: bool, again: bool) -> Result<(), Failure> {
        // On a drive that doesn't answer it's added once it does, by a size check: a write into its
        // files may be under way still (#1116), and what's read of them now would be none of them.
        if self.away(id) {
            if checks && let Some(torrent) = self.torrents.get(&id) {
                bitv::forget(&bitv::path(&self.session_folder(), &torrent.record.info_hash));
            }
            return Ok(());
        }
        // One whose .torrent couldn't be read at the start: read again.
        let record = &self.torrents.get(&id).context("not in the list")?.record;
        if record.info.is_none() {
            let read = self.store.read_info(record);
            let torrent = self.torrents.get_mut(&id).expect("just found");
            match read {
                Ok(info) => torrent.record.info = Some(info),
                Err(detail) => {
                    torrent.observed(Observation::Failed(Broke::AddAgainFailed { detail: detail.clone() }));
                    return Err(proto::ServiceError::AddAgainFailed { id, detail }.into());
                }
            }
            self.save();
        }
        self.fit_names(id);
        let record = &self.torrents[&id].record;
        let saved = bitv::path(&self.session_folder(), &record.info_hash);
        // Added back with its saved pieces, but a file it gets at its path isn't the one noted
        // (replaced by hand, or put where none was): checked in full instead, as librqbit's own look
        // at a few pieces passes it (#393).
        let paths = record.paths();
        let (notes, normal) = (record.notes.clone(), record.normal());
        let differs = move || notes::differs(&notes, normal.into_iter().filter_map(|i| Some((i, paths.get(i)?.clone()))));
        let replaced = !checks
            && saved.exists()
            && match drives::ask(&record.destination, differs) {
                Ok(replaced) => replaced,
                // Added once its drive answers, as above.
                Err(_) => return Ok(()),
            };
        let checks = checks || replaced;
        if checks {
            bitv::forget(&saved);
            // Nothing saved, a let-go of it cut short before it was added back has nothing left to do.
            self.torrents.get_mut(&id).expect("just found").record.phase.let_go_ended();
        }
        // Added back with them, a file edited in place since it was noted has its pieces checked again
        // first (rules 5 and 10), and it's added once they are ([`Actor::rechecked`]): what it hands librqbit
        // holds no piece that doesn't hash.
        if !checks && saved.exists() {
            match self.recheck_edited(id, again) {
                Ok(true) => return Ok(()),
                Ok(false) => {}
                Err(e) => {
                    warn!(id, error = %e, "couldn't check again the pieces of a file edited since it was noted: checked in full");
                    bitv::forget(&saved);
                }
            }
        }
        self.add_with(id, AddAs { checks, replaced, theirs: BTreeSet::new() }).await
    }

    /// Adds torrent `id` to librqbit as `adding` says, what's saved of its pieces settled
    /// ([`Actor::add_to_librqbit`]), once its files are opened ([`Actor::open_files`]).
    async fn add_with(&mut self, id: TorrentId, adding: AddAs) -> Result<(), Failure> {
        let session = self.session_folder();
        let torrent = self.torrents.get_mut(&id).context("not in the list")?;
        // A file edited that its re-check found not its own stops it, as a check's end does: before its files are
        // opened, which can take a while.
        if !adding.theirs.is_empty() {
            torrent.observed(Observation::DontMatch { files: adding.theirs.clone() });
            torrent.keep_had();
            self.save();
        }
        let torrent = self.torrents.get_mut(&id).expect("just found");
        // A check the person asked for; not one in full for a file replaced by hand.
        let asked = adding.checks && !adding.replaced && torrent.asked;
        // Of one set Normal from its stub, it was the stub's.
        let had = expected(torrent).into_iter().filter(|f| !asked && !torrent.unstubbed.contains(&f.index));
        let had = had.map(|f| (f.index, f.progress_bytes)).collect();
        let record = &torrent.record;
        let unnoted =
            Unnoted { saved: bitv::Saved::at(&bitv::path(&session, &record.info_hash)), asked, before: notes::Before::new(), had };
        let info = record.info.as_ref().context("a torrent without info isn't added")?;
        let found = self.factory.found(&record.info_hash, &record.destination, info, record.paths());
        self.open_files(id, opening::Opening { adding, unnoted, found });
        Ok(())
    }

    /// Adds torrent `id` to librqbit, its files opened ([`Actor::open_files`]).
    async fn add_opened(&mut self, id: TorrentId, opening: opening::Opening) -> Result<(), Failure> {
        let opening::Opening { adding: AddAs { checks, theirs: _, replaced }, mut unnoted, mut found } = opening;
        unnoted.before = std::mem::take(&mut found.before);
        let record = &self.torrents.get(&id).context("not in the list")?.record;
        let saved = bitv::path(&self.session_folder(), &record.info_hash);
        // A file it gets that isn't there keeps its note: only the end of the person's check drops it
        // (`note_checked`), so one cancelled leaves it missing as it was (rule 5, #1673).
        // Nothing saved, librqbit checks it all: a check like any.
        let resumes = !checks && saved.exists();
        let added = self.add_from_record(record, found).await;
        #[cfg(test)]
        if let Ok(handle) = &added
            && self.hooks.checks_end_at_once
        {
            let _ = handle.wait_until_initialized().await;
        }
        // Once librqbit is done reading it (its saved pieces, or a check), that's followed at once,
        // not at the next poll.
        if let Ok(handle) = &added {
            self.tell_once_read(id, Arc::clone(handle));
        }
        let torrent = self.torrents.get_mut(&id).expect("being added");
        match added {
            Ok(handle) => {
                #[cfg(test)]
                {
                    torrent.added += 1;
                }
                torrent.meter.librqbit_started();
                torrent.unnoted = Some(unnoted);
                // Resuming, its row stays as it was until librqbit trusts its pieces.
                if resumes {
                    torrent.lib = lib::Lib::Resuming(handle);
                    return Ok(());
                }
                // A check decides from what it reads now (rule 5): what was seen of the files before it says nothing any
                // more, however soon it's over.
                torrent.look_over();
                torrent.polled = Polled::of(&handle.stats(), &torrent.polled);
                torrent.lib = lib::Lib::In(handle);
                // Added again, it checks. One checked as a file isn't the one noted hears it now, as
                // librqbit checking by itself: it isn't let run meanwhile. One with nothing saved hears
                // librqbit check it at the next poll; the files its check reads are noted all the same
                // ([`check_over`]).
                if replaced {
                    torrent.observed(Observation::Checking);
                } else if checks {
                    torrent.observed(Observation::AddedAgain);
                }
                Ok(())
            }
            Err(e) => self.add_failed(id, &e),
        }
    }

    /// Torrent `id` couldn't be added to librqbit, for `e`: an Error, out of it.
    fn add_failed(&mut self, id: TorrentId, e: &anyhow::Error) -> Result<(), Failure> {
        let detail = format!("{e:#}");
        let torrent = self.torrents.get_mut(&id).expect("being added");
        torrent.observed(Observation::Failed(Broke::AddAgainFailed { detail: detail.clone() }));
        torrent.lib = lib::Lib::Out;
        Err(proto::ServiceError::AddAgainFailed { id, detail }.into())
    }

    /// Gives each file of torrent `id` its drive has no room for a path it has (#1157): one that wasn't there to
    /// ask as it was added, say. A file noted at its path is there, so it stays.
    fn fit_names(&mut self, id: TorrentId) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        let noted = torrent.record.notes.keys().copied().collect();
        let renamed = names::fit_to_its_drive(&mut torrent.record, noted);
        let told = !renamed.is_empty();
        let too_big = self.drive_asked(id);
        self.tell_renamed(id, renamed, too_big);
        if told {
            self.save();
        }
    }

    /// Files of torrent `id` were saved under names its drive has room for: every client hears.
    /// Those too big for it, newly so, beside them.
    pub(super) fn tell_renamed(&mut self, id: TorrentId, renamed: Vec<names::Renamed>, too_big: Vec<PathBuf>) {
        if renamed.is_empty() && too_big.is_empty() {
            return;
        }
        let torrent = self.torrents.get(&id).and_then(Torrent::name).unwrap_or_default();
        self.saved_as.push(proto::SavedAs { torrent, files: renamed, too_big });
    }

    /// Asks torrent `id`'s drive how it takes names and files, on its thread, before librqbit is given the torrent:
    /// the paths of the files it gets that are too big for it now and weren't before.
    fn drive_asked(&mut self, id: TorrentId) -> Vec<PathBuf> {
        let Some(torrent) = self.torrents.get(&id) else { return Vec::new() };
        let before = torrent.too_big();
        let names = drives::names(&torrent.record.destination);
        let torrent = self.torrents.get_mut(&id).expect("just found");
        torrent.names = names;
        let (record, now) = (&torrent.record, torrent.too_big());
        let Some(info) = &record.info else { return Vec::new() };
        now.difference(&before).map(|&i| record.file_path(i, &info.files[i])).collect()
    }

    /// Tells the actor once librqbit is done reading torrent `id` as it was added, `reading` (its saved
    /// pieces, or a check): [`Message::Initialized`].
    fn tell_once_read(&self, id: TorrentId, reading: Arc<librqbit::ManagedTorrent>) {
        let inbox = self.inbox.clone();
        tokio::spawn(async move {
            let _ = reading.wait_until_initialized().await;
            if let Some(inbox) = inbox.upgrade() {
                let _ = inbox.send(Message::Initialized(id)).await;
            }
        });
    }

    /// librqbit's torrent for `record`, its files `found`, added stopped.
    async fn add_from_record(&self, record: &Record, found: FoundFiles) -> Result<Held> {
        let info = record.info.as_ref().context("a torrent without info isn't added")?;
        let folder = record.output_folder().context("a torrent with info has its folder")?;
        // Its folder and priorities known, the files set Off aren't made (#67).
        let normal: Vec<usize> =
            self.torrents.get(&record.id).map(Torrent::gets_here).unwrap_or_else(|| record.normal()).into_iter().collect();
        let storage = self.factory.for_add(record.destination.clone(), folder.clone(), record.paths(), record.stubs.clone(), found);
        self.factory.storage().gets(&record.info_hash, record.normal());
        let opts = AddTorrentOptions {
            paused: true,
            overwrite: true,
            only_files: Some(normal),
            output_folder: Some(folder.to_str().context("the destination isn't valid UTF-8")?.to_owned()),
            preferred_id: Some(record.id.try_into()?),
            storage_factory: Some(storage.boxed()),
            drive: Some(drives::name(&record.destination)),
            ..Default::default()
        };
        match self.session.add_torrent(AddTorrent::from_bytes(info.bytes.to_vec()), Some(opts)).await? {
            AddTorrentResponse::Added(_, t) => Ok(Held::new(t, &self.session)),
            AddTorrentResponse::AlreadyManaged(_, t) if t.info_hash().as_string() == record.info_hash => Ok(Held::new(t, &self.session)),
            AddTorrentResponse::AlreadyManaged(..) | AddTorrentResponse::ListOnly(_) => {
                Err(anyhow!("librqbit has another torrent under its id"))
            }
        }
    }

    /// Takes torrent `id` out of librqbit, keeping its files; what librqbit saved of its pieces goes
    /// with it.
    pub(super) async fn take_out(&mut self, id: TorrentId) -> Result<()> {
        // Its grant under way goes with librqbit's storage of its files, and so does a look one left owed: added
        // back, its files are read anew.
        self.drop_grant(id);
        if let Some(torrent) = self.torrents.get_mut(&id) {
            torrent.look_owed = false;
            torrent.look_over();
        }
        // Not in it yet: what its files are read again or opened for isn't wanted any more, and what's saved stays.
        if let Some(torrent) = self.torrents.get_mut(&id).filter(|t| matches!(t.lib, lib::Lib::Rechecking(_) | lib::Lib::Opening(_))) {
            torrent.lib = lib::Lib::Out;
            return Ok(());
        }
        let Some(handle) = self.torrents.get(&id).and_then(|t| t.lib.torrent()).cloned() else { return Ok(()) };
        let wrote = self.torrents[&id].written().files;
        // Out for the person's Check of it Ready: the pieces it has, for a Cancel check to put back.
        let before_check = match &self.torrents[&id].lifecycle.phase {
            Phase::CheckDue { was } if **was == Phase::Ready => handle.pieces(),
            Phase::FetchingInfo
            | Phase::FetchFailed { .. }
            | Phase::CheckDue { .. }
            | Phase::Checking { .. }
            | Phase::Ready
            | Phase::Unchecked
            | Phase::FilesDontMatch { .. }
            | Phase::DestinationUnavailable { .. }
            | Phase::Error { .. }
            | Phase::DeleteFailed { .. }
            | Phase::Deleting { .. }
            | Phase::Deleted
            | Phase::Moving { .. } => None,
        };
        // Out because its destination is away: its pieces are kept aside, as librqbit has them, for
        // when it's back and its files are as noted (rule 10). librqbit's last save lands in the stash,
        // which shares the file.
        let aside = if matches!(self.torrents[&id].lifecycle.phase, Phase::DestinationUnavailable { .. }) {
            let had = self.pieces(id);
            let stash = self.stash_of(id);
            self.session.delete(TorrentIdOrHash::Id(handle.id()), false).await?;
            if let Some(stash) = &stash {
                bitv::wait_for(&[(stash.bitv(), had)]).await;
            }
            stash
        } else {
            self.session.delete(TorrentIdOrHash::Id(handle.id()), false).await?;
            None
        };
        if let (Some(stash), Some(torrent)) = (aside, self.torrents.get_mut(&id))
            && let Some(old) = torrent.aside.replace(stash)
        {
            let _ = std::fs::remove_dir_all(&old.dir);
        }
        // What it wrote is done: their notes keep those files as they are (rule 10).
        if !wrote.is_empty() && self.refresh_notes(id, Notes::Of(wrote)) {
            self.save();
        }
        if let Some(torrent) = self.torrents.get_mut(&id) {
            torrent.lib = lib::Lib::Out;
            if before_check.is_some() {
                torrent.before_check = before_check;
            }
        }
        Ok(())
    }

    /// Counts the torrent's seeding round, librqbit's live counter at `uploaded`, and tells its lifecycle when that reached a
    /// seeding limit while it seeds: whether it did.
    async fn meter(&mut self, id: TorrentId, uploaded: u64) -> bool {
        let Some(torrent) = self.torrents.get(&id) else { return false };
        let (shown, info) = (torrent.shown(), torrent.record.info.as_ref());
        // As it's listed.
        let finished = info.is_some() && torrent.polled.finished && !self.lacks_kept(torrent, &shown);
        let Some(status) = shown.status(finished) else { return false };
        let gets = info.into_iter().flat_map(|info| info.files.iter().enumerate());
        let size = gets.filter(|(i, f)| !f.padding && torrent.record.priority(*i).gets()).map(|(_, f)| f.len).sum();
        let torrent = self.torrents.get_mut(&id).expect("just found");
        let reached = torrent.meter.poll(uploaded, &status, size, &self.seeding, std::time::Instant::now());
        if let Some(reached) = reached
            && let Err(e) = self.event(id, Event::Observed(Observation::LimitReached(reached))).await
        {
            warn!(id, error = ?e, "failed to stop at a seeding limit");
        }
        // The first change since they were saved says when they are next.
        if self.torrents.get(&id).is_some_and(|t| t.meter.round != t.record.round) {
            self.rounds_due.get_or_insert_with(|| tokio::time::Instant::now() + ROUNDS_KEPT_WITHIN);
        }
        reached.is_some()
    }

    /// Saves every torrent's round, once that's due.
    fn keep_rounds(&mut self) {
        self.rounds_due = None;
        for torrent in self.torrents.values_mut() {
            torrent.record.round = torrent.meter.round;
        }
        self.save();
    }

    /// Where a test holds the file watcher starting to watch a folder.
    #[cfg(test)]
    pub(super) fn watcher_gate(&self) -> Arc<files::Gate> {
        self.watcher.as_ref().expect("the watcher started").gate.clone()
    }

    /// The folders the file watcher has started watching.
    #[cfg(all(test, not(target_os = "macos")))]
    pub(super) fn watching_folders(&self) -> BTreeSet<PathBuf> {
        self.watcher.as_ref().expect("the watcher started").watched()
    }

    /// Whether the file watcher has had an event for `path`, of any kind.
    #[cfg(test)]
    pub(super) fn watcher_heard(&self, path: &Path) -> bool {
        self.watcher.as_ref().expect("the watcher started").heard(path)
    }

    /// The file watcher, for a test to tell of events.
    #[cfg(test)]
    pub(super) fn watcher(&self) -> &Watcher {
        self.watcher.as_ref().expect("the watcher started")
    }

    #[cfg(test)]
    pub(super) fn seeding(&self) -> seeding::Limits {
        self.seeding
    }

    /// Keeps in the store what each torrent it holds Ready has ([`Torrent::keep_had`]), at every size check: a file's size
    /// is compared with it after a crash (rule 2). The notes of its files are kept as each look lands
    /// (`Actor::keep_seen`). In any other phase what it has is kept as the phase changes only: away or
    /// missing a file, what librqbit last said isn't what's had (#366).
    fn keep_all_had(&mut self) {
        #[cfg(test)]
        if self.hooks.keeping_held {
            return;
        }
        let mut changed = false;
        for torrent in self.torrents.values_mut() {
            if torrent.lifecycle.phase == Phase::Ready && matches!(torrent.lib, lib::Lib::In(_)) {
                let was = torrent.record.had.clone();
                torrent.keep_had();
                changed |= torrent.record.had != was;
            }
        }
        if changed {
            self.save();
        }
    }

    /// Keeps anew what the notes of torrent `id` keep of their files: size and modified time, as
    /// they are now ([`notes::refresh`]): all, those of `Notes::Of`, or with `Notes::Unsettled` only those
    /// whose time isn't kept yet.
    /// Whether any changed; saved by the caller.
    pub(super) fn refresh_notes(&mut self, id: TorrentId, which: Notes) -> bool {
        self.refresh_notes_from(id, which, &notes::Before::new())
    }

    /// [`refresh_notes`] of files a read vouches for: each in `before` keeps what it was before that
    /// read, not what it is now (rules 6 and 10).
    pub(super) fn refresh_notes_from(&mut self, id: TorrentId, which: Notes, before: &notes::Before) -> bool {
        self.try_refresh_notes(id, which, before).unwrap_or(false)
    }

    /// [`refresh_notes_from`], or none if the drive didn't say how the files are.
    fn try_refresh_notes(&mut self, id: TorrentId, which: Notes, before: &notes::Before) -> Option<bool> {
        let torrent = self.torrents.get(&id)?;
        if torrent.record.notes.is_empty() {
            return Some(false);
        }
        let coarse = self.coarse;
        let record = &torrent.record;
        let (destination, paths, mut notes) = (record.destination.clone(), record.paths(), record.notes.clone());
        let (at, before) = (destination.clone(), before.clone());
        // On its drive's thread, waited for only so long (#835): kept as they were if it doesn't answer.
        let kept = drives::ask(&destination, move || {
            files::reachable(&at).is_none().then(|| (keep_notes_of(&mut notes, &paths, &at, coarse, which, &before), notes))
        });
        let (changed, notes) = kept.ok().flatten()?;
        self.torrents.get_mut(&id).expect("just found").record.notes = notes;
        Some(changed)
    }

    /// Watches the torrents with info for files going missing: each destination one level deep,
    /// each own folder recursively ([`files::to_watch`]).
    pub(super) fn watch_folders(&self) {
        let Some(watcher) = &self.watcher else { return };
        watcher.watch(self.folders_to_watch());
    }

    /// The folders the watcher is to watch, from the records as they are now: an add, a Remove,
    /// a Move or a Rename changes them.
    pub(super) fn folders_to_watch(&self) -> BTreeMap<PathBuf, files::Depth> {
        files::to_watch(self.torrents.values().filter(|t| t.record.info.is_some()).map(|t| (&*t.record.destination, t.record.own_folder())))
    }

    async fn size_check_all(&mut self) {
        let ids: Vec<TorrentId> = self.torrents.keys().copied().collect();
        for id in ids {
            self.size_check_regularly(id, false).await;
        }
        self.size_checks += 1;
    }

    /// Checks the files of the torrents whose files `changed` can touch.
    async fn files_changed(&mut self, changed: &[PathBuf]) {
        let ids: Vec<TorrentId> = self
            .torrents
            .iter()
            .filter(|(_, t)| t.record.location().is_some_and(|l| changed.iter().any(|c| files::touches(c, &l))))
            .map(|(id, _)| *id)
            .collect();
        self.look_for_news(ids).await;
    }

    /// Has the files of torrents `ids` looked at, as there's news of them.
    async fn look_for_news(&mut self, ids: Vec<TorrentId>) {
        for id in ids {
            // While its files are granted, those just made come back here too: the grant's end looks (#1407).
            if let Some(grant) = self.torrents.get_mut(&id).and_then(|t| t.granting.as_mut()).filter(|grant| grant.at_files()) {
                grant.news();
                continue;
            }
            self.size_check_regularly(id, true).await;
        }
    }

    /// Notes Made the files Phantom made of torrent `id` since it last asked ([`notes`]), and saves
    /// them: as it's granted its files, and before each size check, which a write into a file set
    /// Off that isn't there may have made one for. Each keeps how it was left, so no drive is asked. Whether it noted any:
    /// that can change what's shown had of a file (`shown_had`).
    fn note_made(&mut self, id: TorrentId) -> bool {
        let noted = !self.takes_made(id).is_empty();
        if noted {
            self.save();
        }
        noted
    }

    /// Notes Made the files Phantom made of torrent `id` since it last asked: which.
    fn takes_made(&mut self, id: TorrentId) -> BTreeSet<usize> {
        // With no info yet it has no file: what's recorded is of one of its hash removed before (`add_finished`).
        let Some(torrent) = self.torrents.get_mut(&id).filter(|t| t.record.info.is_some()) else { return BTreeSet::new() };
        let made = self.factory.storage().take_made(&torrent.record.info_hash);
        let files = made.keys().copied().collect();
        notes::made(&mut torrent.record.notes, made);
        files
    }

    /// Rule 10's facts for torrent `torrent` added back where its files are now (its destination back, a
    /// Move's end): whether no file differs from its note but by an edit in place, whose pieces alone are checked again
    /// as it's added ([`notes::edited`], [`Disk::as_kept`](files::Disk::as_kept)), and
    /// whether it has its pieces at hand ([`Disk::pieces`](files::Disk::pieces): kept aside, or saved;
    /// one away at a start isn't added). Reads no bytes.
    fn as_kept_and_pieces(&self, torrent: &Torrent) -> (bool, bool) {
        let record = &torrent.record;
        let as_kept = !notes::back_checks(&record.notes, &record.normal().into_iter().collect(), &record.paths());
        (as_kept, self.pieces_at_hand(torrent))
    }

    /// Whether torrent `torrent` has the pieces librqbit had at hand, in the data dir: kept aside, or saved.
    fn pieces_at_hand(&self, torrent: &Torrent) -> bool {
        torrent.aside.as_ref().is_some_and(|a| a.bitv().exists()) || bitv::path(&self.session_folder(), &torrent.record.info_hash).exists()
    }

    /// Whether the last look at its files, if it still says anything, found a file [that can't be the torrent's as it was](files::Disk::any_doesnt_match).
    fn any_doesnt_match(&self, id: TorrentId) -> bool {
        // What changed since is the grant's to find, as it opens each (`gate::Opened`).
        let torrent = self.torrents.get(&id);
        torrent.and_then(|t| t.looked().map(|look| look.disk(&t.record.normal()).any_doesnt_match())).unwrap_or(false)
    }

    /// Whether the gate lets torrent `id` (`torrent`) start ([`gate::may_start`]), decided once before its
    /// files are granted.
    fn may_start(&self, id: TorrentId, torrent: &Torrent) -> gate::May {
        if let Some(may) = self.may_grant(id, torrent) {
            return may;
        }
        gate::may_start(&gate::Starting {
            away: self.away(id),
            off_gone: !self.off_gone(id).is_empty() || self.off_takes_out(id),
            dont_match: self.any_doesnt_match(id),
            unnoted: check_over(torrent, &self.session_folder()).is_some(),
        })
    }

    /// What torrent `id`'s (`torrent`) grant says to a start, or to a file handed to it as it runs, if it says
    /// anything (`granting.rs`): not while a slice of it is asked, or the look at its end, nor, one having ended at files
    /// gone, before a size check has looked; a slice that has just answered goes on, the gate's facts read as its grant
    /// began, and read again after that look.
    fn may_grant(&self, id: TorrentId, torrent: &Torrent) -> Option<gate::May> {
        match &torrent.granting {
            Some(grant) if grant.waits() => Some(gate::May::Deny(gate::Status::Waits)),
            Some(grant) if grant.has_looked() => None,
            Some(_) => Some(gate::May::Allow),
            // Out of reach, that's why, as with no look owed.
            None if torrent.look_owed && !self.away(id) => Some(gate::May::Deny(gate::Status::Waits)),
            None => None,
        }
    }

    /// What makes librqbit match torrent `id` (`t`), given every fact: its lifecycle, its place in
    /// librqbit, its record and the gate's answers, asked only when its decision comes to
    /// them ([`lib::reconcile`]).
    fn reconcile(&self, id: TorrentId, t: &Torrent) -> Option<lib::Do> {
        if matches!(t.seen, Seen::NotSinceStart) {
            return Some(lib::Do::Hold(lib::Why::Start(gate::Status::Waits)));
        }
        lib::reconcile(&lib::Facts {
            state: &t.lifecycle,
            lib: &t.lib,
            normal: &t.gets_here(),
            in_order: t.lib.torrent().is_none_or(|h| t.record.is_file_order(&h.file_order().unwrap_or_default())),
            live: t.lib.torrent().is_some_and(|h| h.live().is_some()),
            may_start: &|| self.may_start(id, t),
            may_run: &|| self.may_run(id),
        })
    }

    /// Whether the gate lets a file of running torrent `id` be handed to it: only what's at its paths
    /// counts ([`gate::may_start`]).
    fn may_run(&self, id: TorrentId) -> gate::May {
        if let Some(may) = self.torrents.get(&id).and_then(|t| self.may_grant(id, t)) {
            return may;
        }
        // It runs already: a let-go is its lane's, and its check was noted before it started.
        let facts = gate::Starting { away: self.away(id), off_gone: false, dont_match: self.any_doesnt_match(id), unnoted: false };
        gate::may_start(&facts)
    }

    /// Whether torrent `id`'s drive is known not to answer: the gate's fact ([`gate::Starting::away`]), waited for by
    /// nobody. Whether its folder is there, what opens its files finds.
    fn away(&self, id: TorrentId) -> bool {
        self.torrents.get(&id).is_some_and(|t| drives::silent(&t.record.destination).is_some())
    }

    /// A command that isn't a step, on its torrent's lane.
    async fn command(&mut self, id: TorrentId, command: TorrentCommand) -> Result<(), Failure> {
        // Decided on what librqbit is doing now, not at the last poll. Its files were looked at for it, if it needs
        // them (`Actor::start`).
        self.poll_torrent(id).await;
        if command == TorrentCommand::CancelCheck {
            self.cancel_check(id).await?;
        }
        if command == TorrentCommand::Resume {
            self.out_if_edited(id).await?;
        }
        self.event(id, Event::Command(command.action())).await?;
        if matches!(command, TorrentCommand::Check) {
            // The user asked: what's free is read afresh at the next probe.
            space::moved();
        }
        match command {
            TorrentCommand::Remove
            | TorrentCommand::Delete
            | TorrentCommand::TrashFiles { .. }
            | TorrentCommand::Move { .. }
            | TorrentCommand::Rename { .. }
            | TorrentCommand::PlaceFiles { .. }
            | TorrentCommand::Replace { .. } => {
                unreachable!("a step is its lane's (`steps.rs`)")
            }
            TorrentCommand::CancelMove => unreachable!("answered as it comes, on no lane (`steps.rs`)"),
            TorrentCommand::SetPriority { files, priority } => {
                self.set_priority(id, &files, priority).await?;
                // Files set Off aren't missing any more, and those set Normal may be.
                self.size_check(id).await;
            }
            // Its lifecycle decided them, and `carry_out` stopped librqbit: a check under way ends.
            TorrentCommand::Pause | TorrentCommand::Resume | TorrentCommand::Check | TorrentCommand::CancelCheck => {}
        }
        // So the answer's effect shows in the next listing: e.g. every file Off is Seeding.
        if self.torrents.contains_key(&id) {
            self.poll_torrent(id).await;
        }
        Ok(())
    }

    /// Ends torrent `id`'s check under way for a Cancel check, before its lifecycle decides it: taken out
    /// of librqbit, which ends the check, nothing it read is noted, and one the person checked from Ready
    /// gets back the pieces it had then, so it's added back with them, resuming (rule 5). Taken out
    /// first, as Ready beside librqbit still checking reads as librqbit checking by itself.
    async fn cancel_check(&mut self, id: TorrentId) -> Result<(), Failure> {
        let Some(Phase::Checking { was }) = self.torrents.get(&id).map(|t| &t.lifecycle.phase) else { return Ok(()) };
        let ready = **was == Phase::Ready;
        self.take_out(id).await?;
        let session = self.session_folder();
        let Some(torrent) = self.torrents.get_mut(&id) else { return Ok(()) };
        torrent.unnoted = None;
        let (Some(mut had), true) = (torrent.before_check.take(), ready) else { return Ok(()) };
        // What it had of a file set Normal from its stub went with the stub, whose note is gone too, so a start
        // after a crash couldn't tell (rule 10). Those that hash at its own path are marked as they're checked
        // again (`recheck.rs`).
        if let Some(info) = &torrent.record.info {
            had = bitv::cleared(had, info.pieces_of(&torrent.unstubbed));
        }
        let saved = bitv::path(&session, &torrent.record.info_hash);
        if let Err(e) = bitv::put(&saved, &had) {
            warn!(id, error = %e, "couldn't put back the pieces it had before its check: checked in full");
            return Ok(());
        }
        // Its row shows what it had until librqbit trusts the pieces again.
        if let Some(info) = &torrent.record.info {
            let lens: Vec<u64> = info.files.iter().map(|f| f.len).collect();
            let kept = Polled::kept(&torrent.record, bitv::file_progress(&had, &lens, info.piece_length));
            (torrent.polled.file_progress, torrent.polled.finished) = (kept.file_progress, kept.finished);
        }
        Ok(())
    }

    /// A check found torrent `id`'s files `theirs` the person's (rule 3, #1070): what was had of them isn't
    /// any more, so one that goes isn't Missing files: the torrent downloads its own. librqbit can't
    /// withdraw a piece it has, so a torrent with a piece of one is taken out, and added back, with what's
    /// left saved, once it's Ready. Before its notes are saved: a crash meanwhile leaves the file noted as
    /// it was. Failing to, it stays Missing files once such a file goes.
    async fn forget_had(&mut self, id: TorrentId, theirs: &BTreeSet<usize>) {
        let Some(torrent) = self.torrents.get(&id) else { return };
        let (Some(info), Some(handle)) = (&torrent.record.info, torrent.lib.torrent()) else { return };
        let had = handle.stats().file_progress;
        if !theirs.iter().any(|i| had.get(*i).is_some_and(|had| *had > 0)) {
            return;
        }
        let (saved, pieces) = (bitv::path(&self.session_folder(), &torrent.record.info_hash), info.pieces_of(theirs));
        // None had: checked in full once it's added back.
        let left = handle.pieces().map(|had| bitv::cleared(had, pieces));
        if let Err(e) = self.take_out(id).await {
            warn!(id, error = %e, "couldn't take the torrent out of librqbit to forget what it had of a file not its own");
            return;
        }
        if let Some(left) = left
            && let Err(e) = bitv::put(&saved, &left)
        {
            warn!(id, error = %e, "couldn't put back the pieces it has of its own files: checked in full once it's added back");
        }
        self.polled_as_saved(id);
    }

    /// A check nobody asked for found torrent `id`'s files `cut` shorter than what was had of them: that stays what was had,
    /// so whatever comes next finds them too short as well (rule 2, #1599), and nothing is written into them till the
    /// person's Check or Replace. librqbit has less of them now, so it lets go of the torrent, and what it saved goes: at a
    /// start the record says what was had.
    async fn still_had(&mut self, id: TorrentId, cut: &BTreeMap<usize, u64>) -> Result<()> {
        self.take_out(id).await?;
        let session = self.session_folder();
        let Some(torrent) = self.torrents.get_mut(&id) else { return Ok(()) };
        bitv::forget(&bitv::path(&session, &torrent.record.info_hash));
        for (&i, &had) in cut {
            if let Some(now) = torrent.polled.file_progress.get_mut(i) {
                *now = had;
            }
        }
        torrent.keep_had();
        self.save();
        Ok(())
    }

    /// Polls each torrent: whether anything new was found of one.
    async fn poll_librqbit(&mut self) -> bool {
        let ids: Vec<TorrentId> = self.torrents.keys().copied().collect();
        let mut news = false;
        for id in ids {
            // A slice of its grant can be at one file for long: what it made by now is noted, or a crash would leave it a
            // person's.
            if self.torrents.get(&id).is_some_and(|t| t.granting.is_some()) {
                news |= self.note_made(id);
            }
            news |= match self.nothing_new(id) {
                Some(Quiet::Out) => false,
                // Its time seeding goes on.
                Some(Quiet::Same { uploaded_bytes }) => self.meter(id, uploaded_bytes).await,
                None => {
                    self.poll_torrent(id).await;
                    true
                }
            };
        }
        news
    }

    /// Whether [`Actor::poll_torrent`] of torrent `id` would change nothing now: librqbit, not checking it nor failing, says
    /// what it said at the last poll, and is as it should be. Whatever is left to do or to find out makes it `None`: what
    /// waits (a start for the gate, a silent drive, bytes kept aside) is tried again at every poll.
    fn nothing_new(&self, id: TorrentId) -> Option<Quiet> {
        let torrent = self.torrents.get(&id)?;
        let handle = match &torrent.lib {
            lib::Lib::In(handle) => handle,
            lib::Lib::Adding(_) | lib::Lib::Opening(_) | lib::Lib::Out => return Some(Quiet::Out),
            lib::Lib::Resuming(_) | lib::Lib::Rechecking(_) => return None,
        };
        let State { phase, .. } = &torrent.lifecycle;
        // What each of these is for ends at a poll, or is followed by it.
        let under_way = torrent.granting.is_some()
            || torrent.noting.is_some()
            || torrent.unnoted.is_some()
            || torrent.asked
            || torrent.before_check.is_some()
            || !torrent.polled.uncounted.is_empty()
            || self.full.contains(&id)
            || matches!(phase, Phase::Moving { .. } | Phase::DeleteFailed { .. });
        if under_way {
            return None;
        }
        handle.baseline();
        let stats = handle.stats();
        let seen = librqbit_seen(&stats);
        if !matches!(seen, Observation::Idle) {
            return None;
        }
        let mut polled = Polled::of(&stats, &torrent.polled);
        polled.finished &= torrent.has_all_not_handed(handle, &stats.file_progress);
        let same = polled == torrent.polled
            && lifecycle::decide(&torrent.lifecycle, &Event::Observed(seen)).is_ok_and(|next| next == torrent.lifecycle)
            && torrent.record.phase.settle(phase) == torrent.record.phase
            && self.kept_aside(torrent).is_empty()
            && self.reconcile(id, torrent).is_none();
        same.then_some(Quiet::Same { uploaded_bytes: stats.uploaded_bytes })
    }

    /// Tells the torrent's lifecycle what librqbit is doing, which makes librqbit match it.
    pub(super) async fn poll_torrent(&mut self, id: TorrentId) {
        // Out of librqbit, or being added: nothing to follow until librqbit has it.
        let handle = match self.torrents.get(&id).map(|t| &t.lib) {
            Some(lib::Lib::In(handle)) => handle.clone(),
            // Added with its pieces: its row stays as it was while librqbit samples them. One it
            // checks in full, having found one it can't trust (it drops what it saved then), is a
            // check like any.
            Some(lib::Lib::Resuming(handle)) => {
                let handle = handle.clone();
                let saved = bitv::path(&self.session_folder(), &handle.info_hash().as_string()).exists();
                if saved && matches!(handle.stats().state, TorrentStatsState::Initializing { .. }) {
                    return;
                }
                self.torrents.get_mut(&id).expect("just found").lib = lib::Lib::In(handle.clone());
                handle
            }
            // Its row changes only as it's published: what the job has read is looked at here, not as it's listed.
            Some(lib::Lib::Rechecking(job)) => {
                let checked = job.done();
                self.torrents.get_mut(&id).expect("just found").polled.checked_bytes = checked;
                return;
            }
            Some(lib::Lib::Adding(_) | lib::Lib::Opening(_) | lib::Lib::Out) | None => return,
        };
        // What it has once it's done reading what it had: what it may write is judged from (rule 10).
        handle.baseline();
        let stats = handle.stats();
        let torrent = self.torrents.get_mut(&id).expect("just found");
        let partly_deleted = matches!(torrent.lifecycle.phase, Phase::DeleteFailed { .. });
        let mut polled = Polled::of(&stats, &torrent.polled);
        polled.finished &= torrent.has_all_not_handed(&handle, &stats.file_progress);
        // Done downloading just now: what it wrote is on its disk.
        let completed = polled.finished && !torrent.polled.finished;
        // Partly deleted, librqbit still holds the stopped torrent and says it has a file that was
        // missing as the Delete began: what it said of each file stands as `event` left it, none
        // of a file whose bytes can't be read (#290, #297).
        torrent.polled = match partly_deleted {
            true => Polled { file_progress: std::mem::take(&mut torrent.polled.file_progress), ..polled },
            false => polled,
        };
        let seen = librqbit_seen(&stats);
        // A torrent that has just run out of space: its disk's free space is read afresh (once, not
        // at every poll of a torrent that stays failed).
        let full = matches!(seen, Observation::Failed(Broke::DiskFull));
        if full && self.full.insert(id) {
            self.probe_space_now();
        } else if !full {
            self.full.remove(&id);
        }
        if completed {
            self.probe_space_now();
        }
        // librqbit is stopped as it should be: that says nothing of why the bytes kept aside can't be written.
        let followed = if matches!(seen, Observation::Idle) && self.fails_to_write_in(id) {
            self.carry_out(id).await
        } else {
            self.event(id, Event::Observed(seen)).await
        };
        if let Err(e) = followed {
            warn!(id, error = ?e, "failed to follow librqbit");
        }
        // Read now, after the event, which may have started it again.
        self.meter(id, handle.stats().uploaded_bytes).await;
    }

    /// Answers at once: with the torrent already in the list with its info hash, or with a new one
    /// fetching info.
    pub(super) fn add(&mut self, prepared: Prepared, paused: bool, reply: oneshot::Sender<Result<Added, Failure>>) {
        self.ask(add::State::Asked, prepared, paused, reply);
    }

    /// An add that waited for its hash, asked again once nothing runs on it.
    pub(super) fn add_again(&mut self, prepared: Prepared, paused: bool, reply: oneshot::Sender<Result<Added, Failure>>) {
        self.ask(add::State::Held, prepared, paused, reply);
    }

    /// An add at `stage` (`Asked`, or `Held` asked again), its hash looked up: [`add::decide`] says
    /// what follows.
    fn ask(&mut self, stage: add::State, prepared: Prepared, paused: bool, reply: oneshot::Sender<Result<Added, Failure>>) {
        // One something runs on (an undo bringing it back, its Delete) is added once that's over:
        // it's in the list then, or it's new.
        let hash = match (self.hash_busy(&prepared.info_hash), self.by_hash(&prepared.info_hash)) {
            (true, _) => add::Hash::Busy,
            (false, Some(_)) => add::Hash::Listed,
            (false, None) => add::Hash::Free,
        };
        let Ok(stage) = add::decide(&stage, &add::Event::Observed(add::Observed::Seen(hash)));
        match stage {
            add::State::Held => self.adds_waiting.push((prepared, paused, reply)),
            add::State::Existing => {
                let torrent = self.by_hash(&prepared.info_hash).expect("it was listed");
                let answer = Added { id: torrent.record.id, name: torrent.name(), already_existed: true };
                self.answer(reply, Ok(answer));
            }
            add::State::Fetching => {
                let id = self.store.next_id();
                let wants = if paused { Wants::Stop } else { Wants::Run };
                let Prepared { add, info_hash, name, trackers, destination } = prepared;
                let added = Added { id, name: name.clone(), already_existed: false };
                self.fetch(Record::new(info_hash, id, name, destination, trackers, wants), add);
                self.save();
                self.answer(reply, Ok(added));
            }
            add::State::Asked | add::State::Done | add::State::Failed | add::State::Removed | add::State::Orphan => {
                unreachable!("a hash seen leaves {stage:?}")
            }
        }
    }

    /// The torrent in the list with `info_hash`, if one is.
    pub(super) fn by_hash(&self, info_hash: &str) -> Option<&Torrent> {
        self.torrents.values().find(|t| t.record.info_hash == info_hash)
    }

    /// Starts the add of `record`'s torrent, fetching its info: in the list at once.
    pub(super) fn fetch(&mut self, record: Record, add: AddTorrent<'static>) {
        let id = record.id;
        // Its own task: fetching info takes as long as it takes, and Remove can stop it.
        let factory = self.factory.clone().claiming(places::Claims::new(self.inbox.clone()));
        let adding = (self.add_into)(self.session.clone(), id, add, record.destination.clone(), factory);
        let inbox = self.inbox.clone();
        #[cfg(test)]
        let job = self.hooks.jobs.clone();
        let task = tokio::spawn(async move {
            #[cfg(test)]
            let _job = job;
            let added = adding.await;
            if let Some(inbox) = inbox.upgrade() {
                let _ = inbox.send(Message::AddFinished { id, task: tokio::task::id(), added }).await;
            }
        });
        let mut torrent = Torrent::new(record, Phase::FetchingInfo);
        torrent.lib = lib::Lib::Adding(task);
        // Its first check, librqbit's as it adds it.
        torrent.unnoted = Some(Unnoted { saved: None, asked: false, before: notes::Before::new(), had: BTreeMap::new() });
        self.torrents.insert(id, torrent);
    }

    /// An add of torrent `id` that isn't the one under way ends, as one taken off the list does.
    #[cfg(test)]
    pub(super) fn old_add_ends(&self, id: TorrentId) {
        let (task, added) = (tokio::spawn(async {}).id(), Err(anyhow!("cut short")));
        let inbox = self.inbox.upgrade().expect("it runs");
        // In the inbox as this returns: what's sent after comes after it.
        inbox.try_send(Message::AddFinished { id, task, added }).expect("room in the inbox");
    }

    /// Torrent `id`'s add task ended with `added`: [`add::decide`], from what the add was when it
    /// ended, says what it came to.
    async fn add_finished(&mut self, id: TorrentId, task: tokio::task::Id, added: Result<Fetched>) {
        let added = match added {
            Ok((AddTorrentResponse::Added(_, t) | AddTorrentResponse::AlreadyManaged(_, t), before, placed)) => Ok((t, before, placed)),
            Ok((AddTorrentResponse::ListOnly(_), ..)) => Err(anyhow!("unexpected list-only response")),
            Err(e) => Err(e),
        };
        // Fetching while its torrent is in the list with this task's add under way; else it was
        // taken off, and perhaps brought back by an undo, whose add is another task's.
        let stage = match self.torrents.get(&id).is_some_and(|t| matches!(&t.lib, lib::Lib::Adding(own) if own.id() == task)) {
            true => add::State::Fetching,
            false => add::State::Removed,
        };
        // Taken off, it said so then (`take_off_list`): what's said since is another task's.
        if stage == add::State::Fetching {
            self.add_ended(id);
        }
        let ended = if added.is_ok() { add::Ended::Added } else { add::Ended::Failed };
        let Ok(stage) = add::decide(&stage, &add::Event::Observed(add::Observed::Ended(ended)));
        let (handle, before, placed) = match (stage, added) {
            (add::State::Done, Ok(added)) => added,
            (add::State::Failed, Err(e)) => {
                let torrent = self.torrents.get_mut(&id).expect("it was fetching");
                torrent.lib = lib::Lib::Out;
                let _ = self.event(id, Event::Observed(Observation::FetchFailed(format!("{e:#}")))).await;
                return;
            }
            // Removed while the add finished: take it back out, if librqbit still has this very torrent
            // and none is listed under its id (a Remove's own delete is usually there first).
            (add::State::Orphan, Ok((handle, ..))) => {
                let held = self.session.get(TorrentIdOrHash::Id(handle.id())).is_some_and(|t| Arc::ptr_eq(&t, &handle));
                let world = add::World { running: false, listed: self.torrents.contains_key(&id), held };
                if add::next(&stage, &world) == Some(add::Do::TakeBackOut)
                    && let Err(e) = self.session.delete(TorrentIdOrHash::Id(handle.id()), false).await
                {
                    warn!(error = %e, "failed to take a removed torrent back out");
                }
                return;
            }
            // Removed, and its add failed: nothing's left of it.
            (add::State::Removed, _) => return,
            // `decide` of an end gives Done with a torrent, Failed with an error, Orphan with a
            // torrent or Removed: no other pair.
            (add::State::Done, Err(_)) | (add::State::Failed, Ok(_)) | (add::State::Orphan, Err(_)) => {
                unreachable!("{stage:?} doesn't follow an end as it was")
            }
            (add::State::Asked | add::State::Held | add::State::Fetching | add::State::Existing, _) => {
                unreachable!("an add that ended is never {stage:?}")
            }
        };
        // What a grant of a torrent of this hash left recorded once that was removed: its notes went with it, and the
        // file may have since.
        if let Some(torrent) = self.torrents.get(&id) {
            self.factory.storage().take_made(&torrent.record.info_hash);
        }
        let torrent = self.torrents.get_mut(&id).expect("it was fetching");
        if let Some(unnoted) = &mut torrent.unnoted {
            unnoted.before = before;
        }
        // Its info is the record's from now on: its .torrent is kept with it, in the same save.
        let info = handle.with_metadata(|m| Info::parse(&m.torrent_bytes)).and_then(|info| info);
        match info {
            Ok(info) => {
                torrent.record.name = handle.name().or(torrent.record.name.take());
                torrent.record.gets = Gets::Every;
                torrent.record.info = Some(info);
            }
            Err(e) => warn!(id, error = %e, "can't read the torrent's info"),
        }
        let checking = matches!(handle.stats().state, TorrentStatsState::Initializing { .. });
        let reading = checking.then(|| Arc::clone(&handle));
        torrent.lib = lib::Lib::In(Held::new(handle, &self.session));
        let renamed = match placed {
            Some((on_disk, layout, renamed)) => {
                (torrent.record.on_disk, torrent.record.layout) = (on_disk, layout);
                renamed
            }
            None => Vec::new(),
        };
        let too_big = self.drive_asked(id);
        self.tell_renamed(id, renamed, too_big);
        self.save();
        if let Some(reading) = reading {
            self.tell_once_read(id, reading);
        }
        let _ = self.event(id, Event::Observed(Observation::InfoArrived { checking })).await;
        self.poll_torrent(id).await;
    }

    /// Delete, step `seq`: the torrent's files go to the Trash first, every one that can, and only
    /// once all went is it taken out of librqbit. It's [`Phase::Deleting`] meanwhile, stopped, and
    /// not listed; the trashing runs on a blocking task, which comes back to [`Actor::trashed`]; the
    /// client's answer waits for it, nothing else does. One without info has no files: it's removed.
    ///
    /// One a crash cut short (it's already Deleting) is run again at start, on what's still at its
    /// paths; with no `seq` its step already ended.
    pub(super) async fn delete(&mut self, id: TorrentId, seq: Option<u64>) {
        self.drop_unrecorded_stubs(id);
        // Where its files are, from its record, librqbit having it or not.
        let goes = self.torrents.get(&id).and_then(|t| to_trash(&t.record));
        // Its files don't match, or the last check found some not its own (one may be under way since):
        // only those noted its own go; the person's stay where they are (#374).
        let (goes, noted) = match (goes, self.torrents.get(&id)) {
            (Some(goes), Some(t)) => {
                let (goes, only) = taken(&t.record, &t.lifecycle.phase, goes);
                (Some(goes), only)
            }
            (goes, _) => (goes, false),
        };
        let deleting = |actor: &Self| actor.torrents.get(&id).is_some_and(|t| matches!(t.lifecycle.phase, Phase::Deleting { .. }));
        let again = deleting(self);
        // Written ahead, in the save that says it's Deleting (#1058): a crash from here on comes back as
        // what's left of it, never as a torrent whose files librqbit makes again, nor as one all gone.
        let was = goes.as_ref().zip(self.torrents.get_mut(&id)).map(|(goes, t)| t.record.phase.delete(goes.files.clone()));
        if !again && let Err(e) = self.event(id, Event::Command(proto::Action::Delete)).await {
            // Deleting all the same, librqbit not stopped: it goes on, its files kept from librqbit below.
            if deleting(self) {
                warn!(id, error = ?e, "librqbit couldn't stop a torrent being deleted");
            } else {
                // Refused: nothing is deleted, now or at a start, and the Move still waits.
                if let (Some(torrent), Some(was)) = (self.torrents.get_mut(&id), was) {
                    torrent.record.phase = was;
                }
                if let Some(seq) = seq {
                    self.step_ended(seq, id, steps::Over::Action(None), Err(e));
                }
                return;
            }
        }
        // As if the process died here: Deleting, its trashing not begun.
        #[cfg(test)]
        if let Some(crashed) = self.hooks.crash_deleting.take() {
            self.session.stop().await;
            self.hooks.killed = true;
            crashed.store(true, std::sync::atomic::Ordering::SeqCst);
            return;
        }
        let (Some(goes), Some(torrent)) = (goes, self.torrents.get(&id).filter(|t| matches!(t.lifecycle.phase, Phase::Deleting { .. })))
        else {
            let Some(seq) = seq else { return };
            let (ended, removed) = self.remove(id, proto::UndoAction::Delete, seq).await;
            return self.answer_step(ended, steps::Outcome::Done(removed.map_err(Failure::from)));
        };
        // What a crash cut short moved before counts as moved by this run: its torrent isn't as it was,
        // and one undo covers all.
        let earlier = match &torrent.lifecycle.phase {
            Phase::Deleting { was } if !matches!(**was, Phase::DeleteFailed { .. }) => torrent.record.phase.trashed().len(),
            Phase::FetchingInfo
            | Phase::FetchFailed { .. }
            | Phase::CheckDue { .. }
            | Phase::Checking { .. }
            | Phase::Ready
            | Phase::Unchecked
            | Phase::FilesDontMatch { .. }
            | Phase::DestinationUnavailable { .. }
            | Phase::Error { .. }
            | Phase::DeleteFailed { .. }
            | Phase::Deleting { .. }
            | Phase::Deleted
            | Phase::Moving { .. } => 0,
        };
        let (hash, kept) = (torrent.record.info_hash.clone(), torrent.record.phase.stash().is_some());
        // Kept aside for Undo while it's whole: once, before its first Delete, with the pieces it has.
        let stash = if kept { None } else { self.stash_of(id) };
        if let Some(torrent) = self.torrents.get_mut(&id) {
            torrent.record.phase.keep_aside(stash);
            self.save();
        }
        let trash = self.trash.clone();
        let went = self.work.went_sender();
        let factory = self.factory.clone();
        let stop = self.work.delete(id, seq);
        // What goes is decided there too: it reads the folder, which may be slow to.
        self.work.tasks.spawn_blocking(move || {
            // First, nothing of librqbit's touches the files: this waits for a write under way,
            // which a stalled drive can make last, so here and not on the actor. Meanwhile the
            // torrent is Deleting, which no new storage of it is made in.
            factory.keep_untouched(&hash, true);
            // Nothing of Phantom's holds a file that goes, on any drive (#1157).
            factory.storage().let_go(&hash);
            let carried = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                // Of those noted only, never the folder, nor the file of a torrent of one.
                let plan = match noted {
                    true => trash::plan_files(&goes.location, &goes.files, goes.single),
                    false => trash::plan(&goes.location, &goes.files, goes.single, &goes.folders),
                };
                // Its stubs are in Phantom's folder, not in its own: each goes too, then the folder.
                let plan = trash::with_stubs(plan, &goes.phantoms, &goes.files);
                let carried = trash::carry_out_until(&plan, &goes.folders, &trash, |moved| drop(went.send((id, moved.clone()))), &stop);
                if !stop.load(std::sync::atomic::Ordering::SeqCst) {
                    tidy_stubs(&goes.phantoms);
                }
                (carried, plan.items.len() + earlier)
            }));
            let failed = |path: &PathBuf| (path.clone(), KeptWhy::Failed { detail: "trashing stopped".into() });
            let (carried, planned) = carried.unwrap_or_else(|_| {
                (trash::Carried { moved: Vec::new(), kept: goes.files.iter().map(failed).collect() }, goes.files.len())
            });
            TaskEnd::Trashed(id, carried, planned)
        });
    }

    /// How Delete's trashing of torrent `id` went, `kept` being what couldn't go of `planned`:
    /// decided by its lifecycle, which says it's deleted (it's taken off the list), back as it
    /// was, or waiting with what's left. Its step is done with what moved, or gone if nothing did.
    /// The client hears which; one an Undo aborted hears it was undone, and what moved is put back.
    async fn trashed(&mut self, id: TorrentId, carried: trash::Carried, planned: usize) {
        // Its reports come before its end: one handled later, the torrent back by an Undo, would say it's gone.
        self.went_so_far(());
        let Some(seq) = self.work.delete_ended(id) else { return };
        let trash::Carried { moved: went, kept } = carried;
        for item in went {
            self.went(id, item);
        }
        let moved = kept.len() < planned;
        let kept: Vec<Kept> = kept
            .into_iter()
            .map(|(path, why)| Kept { path: AbsolutePath::new(path).expect("librqbit's paths are absolute"), why })
            .collect();
        // What a Delete that failed before this one left: undone, this one leaves the torrent so again.
        let before = match self.torrents.get(&id).map(|t| t.lifecycle.phase.was()) {
            Some(Phase::DeleteFailed { kept, .. }) => kept.clone(),
            _ => Vec::new(),
        };
        let (ended, answer) = match self.event(id, Event::Observed(Observation::Trashed { kept: kept.clone(), moved })).await {
            Err(e) => (seq.map(|seq| self.end(seq, id, steps::Over::Action(None))), Err(e)),
            // Its step ends there, written ahead of its record going.
            Ok(()) => {
                let (ended, taken_off) = self.delete_ended(id, moved, seq, before).await;
                assert!(ended.is_some() == seq.is_some(), "a Delete with a step ends it");
                let answer = match (taken_off, self.torrents.get(&id)) {
                    (Err(e), _) => Err(e),
                    (Ok(()), None) => Ok(()),
                    (Ok(()), Some(t)) => {
                        let name = t.name().unwrap_or_else(|| format!("torrent {id}"));
                        Err(Failure::torrent(id, Refusal::NotTrashed { name, kept }))
                    }
                };
                (ended, answer)
            }
        };
        match (ended, answer) {
            (Some(ended), answer) => self.answer_step(ended, steps::Outcome::Done(answer)),
            (None, Err(e)) => warn!(id, error = ?e, "failed to finish a Delete a start ran again"),
            (None, Ok(())) => {}
        }
    }

    /// Takes the torrent off the list and out of librqbit, keeping its files. One fetching info
    /// stops first: an add cut short may have left it in librqbit too.
    async fn take_off_list(&mut self, id: TorrentId) -> Result<()> {
        // As if the process died here: nothing more is saved. Of several, the last to come here
        // dies; the others go on.
        #[cfg(test)]
        if let Some((at, _)) = &mut self.hooks.crash_before_forgetting
            && at.len() > 1
        {
            at.remove(&id);
        }
        #[cfg(test)]
        if let Some((_, crashed)) = self.hooks.crash_before_forgetting.take_if(|(at, _)| at.contains(&id)) {
            self.session.stop().await;
            self.hooks.killed = true;
            crashed.store(true, std::sync::atomic::Ordering::SeqCst);
            bail!("killed");
        }
        // What its grant under way made is noted before its record goes.
        self.drop_grant(id);
        let torrent = self.torrents.remove(&id).expect("decided on it");
        // The pieces kept while its destination was away go with it.
        if let Some(aside) = &torrent.aside {
            let _ = std::fs::remove_dir_all(&aside.dir);
        }
        let hash = super::id20(&torrent.record.info_hash)?;
        self.save();
        if let lib::Lib::Adding(task) = torrent.lib {
            let Ok(stage) = add::decide(&add::State::Fetching, &add::Event::Command(add::Command::Remove));
            let world = add::World { running: !task.is_finished(), listed: false, held: false };
            if add::next(&stage, &world) == Some(add::Do::Abort) {
                task.abort();
            }
            let _ = task.await;
            self.add_ended(id);
        }
        let taken_out = match self.session.get(TorrentIdOrHash::Hash(hash)) {
            Some(t) => self.session.delete(TorrentIdOrHash::Id(t.id()), false).await,
            None => Ok(()),
        };
        // What librqbit saved of its pieces goes with it, whether librqbit had it or not: an add of
        // it again is a new one, checked in full. What undoes this kept its own. So does its
        // .torrent, which a start would take for librqbit having that new one (#334).
        bitv::forget(&bitv::path(&self.session_folder(), &torrent.record.info_hash));
        super::store::forget_librqbits(&self.session_folder(), &torrent.record.info_hash);
        // Touched again, the storage librqbit had would be too, but librqbit's delete took its
        // files out of it and dropped them: a check still ending finds no file to set the length
        // of. A librqbit that kept them would bring back #186.
        self.factory.keep_untouched(&torrent.record.info_hash, false);
        taken_out
    }

    /// Torrent `id`'s record, for one with info. Its lifecycle refuses the commands that need one
    /// before: one without is an internal error.
    pub(super) fn with_info(&self, id: TorrentId) -> Result<&Record> {
        self.torrents.get(&id).map(|t| &t.record).filter(|r| r.info.is_some()).with_context(|| format!("torrent {id} has no info"))
    }

    /// Torrent `id`'s details, its files' priorities as clients see them.
    fn details(&self, id: TorrentId) -> Result<Details, Failure> {
        let record = self.with_info(id)?;
        let torrent = &self.torrents[&id];
        let mut files = files(record, &torrent.polled.file_progress, &torrent.lifecycle.phase.missing_files());
        let mismatched = torrent.lifecycle.phase.mismatched();
        let too_big = torrent.too_big();
        for f in &mut files {
            // A stubbed file's stub is Phantom's: the file isn't at its path.
            f.on_disk = torrent.on_disk(f.index) && !record.stubs.contains(&f.index);
            f.mismatched = mismatched.contains(&f.index);
            f.too_big = too_big.contains(&f.index).then(|| torrent.names.largest_file()).flatten();
        }
        let priorities = self.shown(id).map(|s| s.priorities).unwrap_or_default();
        shown_as(&mut files, &priorities);
        shown_had(torrent, &torrent.lifecycle, &mut files);
        let location = record.location().context("a torrent with info has a location")?;
        let location = AbsolutePath::new(location).map_err(|p| anyhow!("torrent {id} is at a relative path: {}", p.display()))?;
        // Clients number the files without padding (`Info::lib_index` undoes it): the last thing done.
        for (shown, f) in files.iter_mut().enumerate() {
            f.index = shown;
        }
        let is_file = record.info.as_ref().is_some_and(|i| i.is_file);
        Ok(Details { id, is_file, files, location, tells_cases: torrent.names.tells_cases() })
    }

    /// Files set Off aren't downloaded and drop out of the torrent's Size, down to none at all:
    /// it's then finished. The record says which it gets, from the moment it's asked; librqbit is
    /// told once it can take it (not during a check, nor before one of a torrent not checked).
    pub(super) async fn set_priority(&mut self, id: TorrentId, indices: &[usize], priority: Priority) -> Result<(), Failure> {
        self.set_priority_back(id, indices, priority, &BTreeSet::new()).await
    }

    /// [`Self::set_priority`], for files of which those in `back` were just put back at their paths:
    /// missing still to the torrent's phase (till it's checked or resumed), they aren't let go of.
    pub(super) async fn set_priority_back(
        &mut self,
        id: TorrentId,
        indices: &[usize],
        priority: Priority,
        back: &BTreeSet<usize>,
    ) -> Result<(), Failure> {
        let record = self.with_info(id)?;
        let files = files(record, &[], &BTreeSet::new());
        if let Some(bad) = indices.iter().find(|&&i| !files.iter().any(|f| f.index == i)) {
            return Err(Failure::torrent(id, Refusal::NoFile { index: *bad }));
        }
        if !priority.gets() {
            // From here nothing is written into them: they're noted as librqbit leaves them.
            let normal = record.normal().into_iter().filter(|i| !indices.contains(i)).collect();
            self.factory.storage().gets(&record.info_hash, normal);
            self.note_set_off(id, indices);
        }
        let torrent = self.torrents.get_mut(&id).expect("just found");
        let was_off: BTreeSet<usize> = indices.iter().copied().filter(|i| !torrent.record.gets(*i)).collect();
        torrent.record.set_priority(indices, priority);
        // One under way would note what a person changes of a file from now as librqbit's: the next tells it (rule 6).
        if !priority.gets() {
            torrent.looking = None;
        }
        self.factory.storage().gets(&torrent.record.info_hash, torrent.record.normal());
        // A stubbed one's stub goes (rule 6): it's its file at its own path again, whatever's there, and
        // librqbit's storage reads it there once it's added again, checked: one of the person's there
        // is a changed file, Files don't match. One just put back by an undo is checked by the undo.
        let unstubbed = if priority.gets() { self.unstub(id, &was_off) } else { BTreeSet::new() };
        let mut checks = priority.gets() && self.normal_again(id, &was_off, back);
        if !unstubbed.is_empty() {
            let torrent = self.torrents.get_mut(&id).expect("just found");
            torrent.unstubbed.extend(unstubbed.iter().copied());
            checks |= !unstubbed.is_subset(back);
        }
        self.save();
        // Rule 6: a file set Normal again that isn't at its path checks the torrent, which downloads
        // what's missing.
        let held = self.torrents.get(&id).and_then(|t| t.lib.torrent()).cloned();
        if checks && let Err(e) = self.event(id, Event::Command(proto::Action::Check)).await {
            warn!(id, error = ?e, "couldn't check the torrent once a file gone was set Normal again");
        }
        // Its stub gone, librqbit's storage reads the file at its own path once it's added again. The
        // Check's own take-out does that, keeping the pieces a Cancel check puts back (rule 5); still in
        // librqbit as it was, it's taken out now.
        let same = |t: &Torrent| t.lib.torrent().zip(held.as_ref()).is_some_and(|(now, was)| Arc::ptr_eq(now, was));
        if !unstubbed.is_empty() && self.torrents.get(&id).is_some_and(same) {
            self.take_out(id).await?;
        }
        self.carry_out(id).await
    }

    /// Torrent `id`'s files `was_off`, set Normal again from Off, that aren't at their paths (#276):
    /// each is downloaded from nothing, not Missing files, which is for a file it gets that vanished,
    /// so its note goes (#374). Not one just put `back` by an undo, nor one missing already: that one
    /// vanished while it was Normal. Whether there's any: the torrent is checked then (rule 6).
    fn normal_again(&mut self, id: TorrentId, was_off: &BTreeSet<usize>, back: &BTreeSet<usize>) -> bool {
        let Some(torrent) = self.torrents.get(&id) else { return false };
        let Some(info) = &torrent.record.info else { return false };
        let missing = torrent.lifecycle.phase.missing_files();
        let maybe: Vec<usize> = was_off
            .iter()
            .copied()
            .filter(|i| !back.contains(i) && !missing.contains(i) && info.files.get(*i).is_some_and(|f| !f.padding))
            .collect();
        // As the step's look found them; none, with none.
        let again: Vec<usize> = maybe.into_iter().filter(|i| torrent.last_look().is_some_and(|look| look.gone(*i))).collect();
        if again.is_empty() {
            return false;
        }
        self.torrents.get_mut(&id).expect("just found").record.notes.retain(|i, _| !again.contains(i));
        true
    }

    /// Torrent `id`'s stubs its record doesn't name go ([`drop_unrecorded_stubs`]), and so do the reads
    /// that made them: they're read again.
    pub(super) fn drop_unrecorded_stubs(&mut self, id: TorrentId) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        if files::unavailable(&torrent.record.destination).is_some() {
            return;
        }
        torrent.off_read.clear();
        drop_unrecorded_stubs(&torrent.record);
    }

    /// Drops torrent `id`'s stubs of `files` (rule 6): the file is its file at its own path again. Each
    /// stub its note names is deleted (Phantom's own), with Phantom's folder once it's empty, and its note
    /// goes. Those that were stubbed, by index.
    pub(super) fn unstub(&mut self, id: TorrentId, files: &BTreeSet<usize>) -> BTreeSet<usize> {
        // A stub made since it was last asked is noted first, so its note goes with it, not onto the
        // file's own path.
        self.note_made(id);
        let Some(torrent) = self.torrents.get_mut(&id) else { return BTreeSet::new() };
        let dropped: BTreeSet<usize> = torrent.record.stubs.intersection(files).copied().collect();
        if dropped.is_empty() {
            return dropped;
        }
        for &i in &dropped {
            delete_stub(&torrent.record, i);
            torrent.record.notes.remove(&i);
            torrent.record.stubs.remove(&i);
        }
        // Its destination away, what it kept aside of their pieces, and what it had of them, was their stubs':
        // it goes with them, so the file is got at its own path once it's back, not missing there (rule 6: a
        // file set Normal again that isn't there is downloaded; rule 3: Missing files is for one it had). No
        // Check can run till then; anywhere else the Check that follows forgets what's saved.
        if matches!(torrent.lifecycle.phase, Phase::DestinationUnavailable { .. })
            && let Some(info) = &torrent.record.info
        {
            for &i in &dropped {
                if let Some(had) = torrent.record.had.get_mut(i) {
                    *had = 0;
                }
            }
            let pieces: Vec<(u32, u32)> =
                dropped.iter().filter_map(|&i| info.files.get(i)).map(|f| (f.pieces.start, f.pieces.end)).collect();
            let saved = bitv::path(&super::session_folder(&self.data_dir), &torrent.record.info_hash);
            for at in torrent.aside.as_ref().map(|a| a.bitv()).into_iter().chain([saved]).filter(|at| at.exists()) {
                if let Err(e) = bitv::clear(&at, pieces.iter().copied()) {
                    warn!(id, error = %e, "couldn't drop the pieces of the stubs it dropped: checked in full once it's added");
                    bitv::forget(&at);
                }
            }
        }
        tidy_phantom_folder(&torrent.record);
        self.save();
        dropped
    }

    /// Torrent `id` as it is, its files' priorities as `priorities` says where it has them, its
    /// status and actions as `lifecycle` does (its own if none).
    fn listing_of(&self, id: TorrentId, priorities: &BTreeMap<usize, Priority>, lifecycle: Option<&State>) -> Option<TorrentInfo> {
        let t = self.torrents.get(&id)?;
        let own = t.shown();
        let lifecycle = lifecycle.unwrap_or(&own);
        match t.record.info {
            Some(_) => torrent_info(id, t, t.polled.finished && !self.lacks_kept(t, lifecycle), priorities, lifecycle),
            None => fetching_info(id, t, lifecycle),
        }
    }

    /// What torrent `id` shows it has of each file is what librqbit saved of it, as it's about to be
    /// added back with that: nothing, with nothing saved (it's checked in full then).
    pub(super) fn polled_as_saved(&mut self, id: TorrentId) {
        let session = self.session_folder();
        let Some(torrent) = self.torrents.get_mut(&id).filter(|t| t.record.info.is_some()) else { return };
        let had = saved_progress(&session, &torrent.record).unwrap_or_default();
        let kept = Polled::kept(&torrent.record, had);
        torrent.polled = Polled { finished: kept.finished, file_progress: kept.file_progress, ..std::mem::take(&mut torrent.polled) };
    }

    /// librqbit's session folder, where it saves the pieces of each torrent.
    pub(super) fn session_folder(&self) -> PathBuf {
        super::session_folder(&self.data_dir)
    }

    /// Keeps every torrent's record. Failing to is logged rather than failing the request: the
    /// torrents run on as they are.
    pub(super) fn save(&self) {
        if let Err(e) = self.try_save() {
            warn!(error = %e, "failed to save the engine's state");
        }
    }

    /// Saves the records, as [`Actor::save`]: an error if it can't, for a save something relies on.
    pub(super) fn try_save(&self) -> Result<()> {
        self.store.save(self.torrents.values().map(|t| &t.record))
    }
}

impl Torrent {
    /// The torrent of `record`, in `phase`, out of librqbit, with nothing known yet of its files.
    pub(super) fn new(record: Record, phase: Phase) -> Self {
        Self {
            lifecycle: State::new(record.wants, phase),
            meter: seeding::Meter::new(record.round),
            polled: Polled::default(),
            lib: lib::Lib::Out,
            granting: None,
            look_owed: false,
            seen: Seen::Nothing,
            looking: None,
            noting: None,
            names: Names::default(),
            unnoted: None,
            last_read: BTreeMap::new(),
            asked: false,
            aside: None,
            before_check: None,
            off_read: BTreeMap::new(),
            unstubbed: BTreeSet::new(),
            record,
            #[cfg(test)]
            added: 0,
            #[cfg(test)]
            rechecked: 0,
            #[cfg(test)]
            started: 0,
            #[cfg(test)]
            chosen_running: 0,
        }
    }

    /// The decision alone: the lifecycle machine says whether `event` may happen to it, and its lifecycle
    /// becomes what it decided. A refused command fails with the reason. The phase it was, and whether
    /// what's wanted changed.
    pub(super) fn decide(&mut self, event: &Event) -> Result<(Phase, bool), Refusal> {
        let next = lifecycle::decide(&self.lifecycle, event)?;
        let before = std::mem::replace(&mut self.lifecycle, next);
        self.meter.wants_changed(before.wants, self.lifecycle.wants);
        if kind(&before.phase) != kind(&self.lifecycle.phase) {
            debug!(id = self.record.id, from = %kind(&before.phase), to = %kind(&self.lifecycle.phase), "phase changed");
        }
        Ok((before.phase, before.wants != self.lifecycle.wants))
    }

    /// [`Torrent::decide`] of what was `seen` of it, which is never refused: the phase it was.
    pub(super) fn observed(&mut self, seen: Observation) -> Phase {
        self.decide(&Event::Observed(seen)).expect("never refused").0
    }

    /// Its lifecycle as clients see it: with a check due while its edited files are checked again before
    /// it's added back ([`lib::Lib::Rechecking`]), which nothing can cancel; Waiting for drive till its files are looked at for the first
    /// time since the start.
    pub(super) fn shown(&self) -> State {
        if matches!(self.seen, Seen::NotSinceStart) {
            let phase =
                Phase::DestinationUnavailable { reason: Unavailable::WaitingForDrive, files: BTreeSet::new(), gone: BTreeMap::new() };
            return State::new(self.lifecycle.wants, phase);
        }
        match (&self.lib, &self.lifecycle.phase) {
            (lib::Lib::Rechecking(_), Phase::Ready) => State::new(self.lifecycle.wants, Phase::CheckDue { was: Box::new(Phase::Ready) }),
            _ => self.lifecycle.clone(),
        }
    }

    /// Its name as clients see it: the one it has on disk (#331).
    pub(super) fn name(&self) -> Option<String> {
        self.record.shown_name()
    }

    /// Its record as it's kept, with what librqbit has of each file now: what brings it back
    /// shows that until librqbit has it again.
    /// The files it gets that its drive holds none as large as, as the drive last said (#1157): none is downloaded
    /// there, the rest of the torrent is. In memory only, from the drive.
    pub(super) fn too_big(&self) -> BTreeSet<usize> {
        let (Some(largest), Some(info)) = (self.names.largest_file(), &self.record.info) else { return BTreeSet::new() };
        let big = |i: &usize| info.files.get(*i).is_some_and(|f| !f.padding && f.len > largest);
        self.record.normal().into_iter().filter(big).collect()
    }

    /// The files librqbit is to get: those it gets but [`Torrent::too_big`].
    pub(super) fn gets_here(&self) -> BTreeSet<usize> {
        let too_big = self.too_big();
        self.record.normal().into_iter().filter(|i| !too_big.contains(i)).collect()
    }

    /// Whether it has all of each file it gets that librqbit, which has `had` of each, isn't told to get yet: one set
    /// Normal as it runs is still being granted (#1407), say, and librqbit is finished without it. An empty one isn't
    /// had, as nothing but its grant makes it.
    fn has_all_not_handed(&self, handle: &Held, had: &[u64]) -> bool {
        let Some(info) = &self.record.info else { return true };
        let handed = handle.gets();
        let has = |i: &usize| info.files.get(*i).is_some_and(|f| f.len > 0 && had.get(*i).is_some_and(|had| *had >= f.len));
        self.gets_here().difference(&handed).all(has)
    }

    /// What's had of each file ([`progress`]), for its record: while a check nobody asked for isn't noted yet, no less than
    /// as it was added. That check's end says whether less of a file is right, or it was cut short (rule 2, #1599).
    pub(super) fn had(&self) -> Vec<u64> {
        let mut had = progress(self);
        let Some(added) = &self.unnoted else { return had };
        let files = self.record.info.as_ref().map_or(0, |info| info.files.len());
        if !added.had.is_empty() {
            had.resize(files, 0);
        }
        for (&i, &was) in &added.had {
            if let Some(now) = had.get_mut(i) {
                *now = was.max(*now);
            }
        }
        had
    }

    pub(super) fn kept(&self) -> super::store::Saved {
        let mut saved = self.record.saved();
        // The store's may be a while behind ([`ROUNDS_KEPT_WITHIN`]).
        saved.round = self.meter.round;
        saved.had = if self.lifecycle.phase.unchecked() { Vec::new() } else { self.had() };
        saved
    }

    /// The files librqbit may have written into since their notes were last kept, judged file by file
    /// by librqbit's own count since it was added ([`Held::written`]), never by its record: a file
    /// edited meanwhile, one it had whole as it was, isn't taken for the torrent's, and a start checks
    /// it (rule 10, #859). Once their notes are kept anew, [`Held::kept`] says so.
    pub(super) fn written(&self) -> super::held::Written {
        let Some(handle) = self.lib.torrent() else { return Default::default() };
        // A stub is written as a file it gets is, a part of it at a time.
        let writes: BTreeSet<usize> = self.record.normal().into_iter().chain(self.record.stubs.iter().copied()).collect();
        handle.written(&writes)
    }

    /// Puts what librqbit has of each file in its record, in bytes, if it says. Saved as it's learnt, not
    /// only at a stop, as taking it out of librqbit drops the pieces it saved (#370).
    pub(super) fn keep_had(&mut self) {
        let had = match &self.lifecycle.phase {
            // Nothing while the person's Check is to say (rule 5). Any other lowers nothing of a file cut short till its end
            // is noted: a crash or a quit in it leaves the next start what was had (rule 2, #1649). But a stub's, which
            // went with it (rule 6).
            Phase::CheckDue { .. } | Phase::Checking { .. } if self.asked || self.unnoted.as_ref().is_some_and(|added| added.asked) => {
                Vec::new()
            }
            Phase::CheckDue { .. } | Phase::Checking { .. } => {
                let had = self.had().into_iter().enumerate();
                had.map(|(i, had)| if self.unstubbed.contains(&i) { 0 } else { had }).collect()
            }
            phase if phase.unchecked() => Vec::new(),
            // librqbit says nothing while it checks, nor the last poll of one away at a start.
            Phase::FetchingInfo
            | Phase::FetchFailed { .. }
            | Phase::Ready
            | Phase::Unchecked
            | Phase::FilesDontMatch { .. }
            | Phase::DestinationUnavailable { .. }
            | Phase::Error { .. }
            | Phase::DeleteFailed { .. }
            | Phase::Deleting { .. }
            | Phase::Deleted
            | Phase::Moving { .. } => Some(self.had()).filter(|p| !p.is_empty()).unwrap_or_else(|| self.record.had.clone()),
        };
        self.record.had = had;
    }
}

/// Rule 10 at a start, before librqbit's session does (so nothing it restores or saves late reads the
/// pieces first): each torrent with a file at its path that isn't as its note keeps it
/// ([`notes::start_checks`]) has the pieces librqbit saved forgotten, so it's checked in full as it's
/// added; every other one resumes from them. Reads no bytes. Not one whose crash-specific step comes
/// first (a Move rolled back, a Delete), nor one Unchecked or partly deleted (not added till a Check),
/// nor one away (`unavailable`, by info hash), nor one without its .torrent.
///
/// One whose let-go a crash cut short (rule 6, its `letting_go` flag) is checked in full whatever else
/// holds, and its flag cleared: what librqbit saved may have the pieces of a file that's gone.
pub(super) fn checks_at_start(records: &mut [Record], session: &Path, unavailable: &BTreeMap<String, Unavailable>) {
    for record in records {
        if !unavailable.contains_key(&record.info_hash) {
            drop_unrecorded_stubs(record);
        }
        if record.phase.let_go_ended() {
            bitv::forget(&bitv::path(session, &record.info_hash));
        }
        let skips = match &record.phase {
            RecordPhase::Whole { unchecked, moving, .. } => *unchecked || moving.as_ref().is_some_and(|m| !m.waits()),
            // Finished, or taken off the list, at this start.
            RecordPhase::Deleting { .. } | RecordPhase::DeleteFailed { .. } => true,
        };
        if record.info.is_none() || skips || unavailable.contains_key(&record.info_hash) {
            continue;
        }
        let (gets, notes, paths): (BTreeSet<usize>, _, _) = (record.normal().into_iter().collect(), record.notes.clone(), record.paths());
        // On its drive's thread, waited for only so long (#835): one that doesn't answer is checked.
        let checks = drives::ask(&record.destination, move || notes::start_checks(&notes, &gets, &paths)).unwrap_or(true);
        let pieces = bitv::path(session, &record.info_hash);
        if !gate::resumes(!checks, pieces.exists()) {
            bitv::forget(&pieces);
        }
    }
}

/// Which of a torrent's notes are kept anew.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Notes {
    All,
    /// These, by index: those librqbit may have written into ([`Torrent::written`]), or made.
    Of(BTreeSet<usize>),
    /// Those whose time isn't kept yet (within its file system's tick): the rest as they were, so a file
    /// edited since isn't taken for the torrent's.
    Unsettled,
}

/// Keeps anew what `torrent`'s notes keep of their files, `which` ([`notes::refresh`]), on a file
/// system whose times are as coarse as [`platform::tick`] says, or `coarse` (a test's). Whether any changed.
fn keep_notes(torrent: &mut Torrent, coarse: Option<std::time::Duration>, which: Notes, before: &notes::Before) -> bool {
    let paths = torrent.record.paths();
    keep_notes_of(&mut torrent.record.notes, &paths, &torrent.record.destination, coarse, which, before)
}

/// [`keep_notes`] of `notes`, of files at `paths` in `destination`.
fn keep_notes_of(
    notes: &mut BTreeMap<usize, notes::Note>,
    paths: &[PathBuf],
    destination: &Path,
    coarse: Option<std::time::Duration>,
    which: Notes,
    before: &notes::Before,
) -> bool {
    let tick = coarse.unwrap_or_else(|| crate::platform::tick(destination));
    let unsettled: BTreeSet<usize> = notes::unsettled(notes).collect();
    let which = |i: usize| match &which {
        Notes::All => true,
        Notes::Of(files) => files.contains(&i),
        Notes::Unsettled => unsettled.contains(&i),
    };
    let at = |i: usize| super::look::At::of(paths.get(i)?).ok()?.file;
    notes::refresh(notes, which, at, std::time::SystemTime::now(), tick, before)
}

/// What's at a file's path as a check ends ([`note_checked`]).
struct AtPath {
    /// The regular file there.
    file: Option<notes::Identity>,
    /// How it is.
    stamp: Option<files::Stamp>,
    /// Something without a byte is there.
    empty: bool,
    /// Nothing is there, in a destination that can be reached.
    gone: bool,
}

impl AtPath {
    /// At `path`, in a destination that's `reached`: asked of the disk itself.
    fn of(path: &Path, reached: bool) -> Self {
        let there = std::fs::symlink_metadata(path);
        Self {
            file: notes::Identity::at(path),
            stamp: files::stamp(path),
            empty: there.as_ref().is_ok_and(|m| m.len() == 0),
            gone: reached && there.is_err(),
        }
    }
}

/// Notes the files a check of `torrent` just read, as it ends, from its storage in `storage`, as
/// [`gate::judged`] decides, finding `found` of each (ADR 0015): each the torrent's is noted
/// ([`notes::checked`]); one found not its own, or found none at (by the person's check), has no note,
/// set Off too. Those it gets that aren't its own are returned, by index: they stop it. So are those that are, but
/// shorter than what was had of them as the torrent was `added`, each with that (rule 2, #1599).
fn note_checked(
    torrent: &mut Torrent,
    storage: &super::storage::Storage,
    found: &[gate::Found],
    added: &Unnoted,
) -> (BTreeSet<usize>, BTreeMap<usize, u64>) {
    let asked = added.asked;
    let identities = storage.identities(&torrent.record.info_hash);
    let missing = torrent.lifecycle.phase.missing_files();
    let normal = torrent.record.normal();
    let paths = torrent.record.paths();
    let record = &torrent.record;
    // What's at their paths now: none known if its drive doesn't answer, and then no note goes for it.
    let looked: Vec<usize> =
        normal.iter().chain(identities.keys()).chain(record.notes.keys()).copied().collect::<BTreeSet<_>>().into_iter().collect();
    let (at, looked_at) = (record.destination.clone(), paths.clone());
    let now: Option<BTreeMap<usize, AtPath>> = drives::ask(&record.destination, move || {
        let reached = files::reachable(&at).is_none();
        looked.into_iter().filter_map(|i| Some((i, AtPath::of(looked_at.get(i)?, reached)))).collect()
    })
    .ok();
    let now_at = |i: usize| now.as_ref().and_then(|now| now.get(&i));
    let empty = |i: usize| now_at(i).is_some_and(|at| at.empty);
    // One librqbit holds busy just now can't be looked at through its storage, and the file at its
    // path may not be the one the check read: it's judged by none of it (`At::Busy`). The grant finds
    // the file at its path isn't the one noted (`Refused::Changed`).
    let facts: BTreeMap<usize, gate::Read> = normal
        .iter()
        .copied()
        .chain(identities.keys().copied())
        .map(|i| {
            let at = match identities.get(&i) {
                Some(Some(file)) => gate::At::File { noted: notes::noted(record.notes.get(&i), Some(file)), empty: empty(i) },
                Some(None) => gate::At::Nothing,
                None => gate::At::Busy,
            };
            let read = gate::Read {
                gets: normal.contains(&i),
                missing: missing.contains(&i),
                at,
                found: found.get(i).copied().unwrap_or_default(),
            };
            (i, read)
        })
        .collect();
    let judged = gate::judged(&facts);
    // Short as Phantom left it, a grant stopped midway: what's kept aside needn't be in it, as in `Look::disk`.
    let parts = storage.torrent(&record.info_hash).slots.clone();
    let shared = record.info.as_ref().map(|info| info.shared_bytes()).unwrap_or_default();
    let cut = |i: usize, had: u64| {
        let AtPath { file, stamp, .. } = now_at(i)?;
        let stamp = stamp.as_ref()?;
        let note = record.notes.get(&i);
        let noted = notes::noted(note, file.as_ref());
        // Another file there, empty, is no one's yet (rule 2).
        if stamp.len == 0 && noted != lifecycle::disk::Noted::Same {
            return None;
        }
        let must = notes::must_hold(note, noted, stamp, had, shared.get(i).copied().unwrap_or(0), || parts.parts().bytes(i));
        (stamp.len < must).then_some((i, had.max(must)))
    };
    let own = added.had.iter().filter(|(i, _)| normal.contains(i) && !judged.dont_match.contains(i));
    let cut: BTreeMap<usize, u64> = own.filter_map(|(&i, &had)| cut(i, had)).collect();
    let read = |gets: bool| -> BTreeMap<usize, notes::Identity> {
        identities.iter().filter(|(i, _)| normal.contains(i) == gets).filter_map(|(&i, at)| Some((i, (*at)?))).collect()
    };
    // One it found none at loses its note, by the person's check (`asked`): got from nothing. Any
    // other check keeps it, missing (#757). Nor if the file noted is at its path as it ends: put back
    // meanwhile (an undo of a Move to Trash, while the check of another's ran), it's the one that
    // went, and the next check reads it.
    let noted_there = |i: usize| {
        now.is_none() || now_at(i).is_some_and(|at| notes::noted(record.notes.get(&i), at.file.as_ref()) == lifecycle::disk::Noted::Same)
    };
    let mut absent: BTreeSet<usize> =
        identities.iter().filter(|(i, at)| asked && at.is_none() && normal.contains(i) && !noted_there(**i)).map(|(i, _)| *i).collect();
    // One set Off that's gone from its path loses its note by any check (rule 6): no file there
    // answers to it, and the check leaves none of its pieces, so no let-go would drop it, and rule 10
    // would check the torrent at every start.
    absent.extend(record.notes.keys().copied().filter(|i| !normal.contains(i) && now_at(*i).is_some_and(|at| at.gone)));
    notes::checked(&mut torrent.record.notes, &read(true), &judged.own, &absent);
    // A file set Off that it read and found its own is noted too, so it's the torrent's once it's set
    // Normal again (one put back by hand meanwhile, say). One it found not its own loses its note
    // (ADR 0015, rule 1).
    notes::checked(&mut torrent.record.notes, &read(false), &judged.own, &BTreeSet::new());
    (judged.dont_match, cut)
}

/// What a check that just ended found of each of `record`'s files, from what librqbit saved of its
/// pieces (its pieces file in its `session` folder, written anew as the check ended) and what its storage
/// `marks` read of each file's own bytes (ADR 0015, rule 2): a piece that hashes and holds a byte other
/// than zero matches (one made of zeros alone proves nothing of whose a file is: any file of zeros
/// holds it); a piece that doesn't hash and has a byte other than zero in every block of the file's
/// bytes of it is other bytes (one with a block of zeros, or short of the file's end, isn't downloaded
/// yet). Both readings of Q1 go to the gate: each file's own bytes in a block (`Marks::filled`), and
/// any file's (`Marks::held`), which [`gate::judge`] reads for a file no note names (#858). A piece
/// whose bytes of a file were read from what's kept aside of it, the file holding others
/// (the person's, put at its path since), doesn't hash for that file (#621). A file that couldn't be
/// read is other bytes, which the gate denies by default. Nothing saved: no piece hashes. A piece that
/// doesn't hash, shared with a file that changed since noted, counts against that file alone
/// ([`gate::charged`], #912).
fn found(session: &Path, record: &Record, unstubbed: &BTreeSet<usize>, storage: &super::storage::Storage) -> Vec<gate::Found> {
    let Some(info) = record.info.as_ref() else { return Vec::new() };
    let lens: Vec<u64> = info.files.iter().map(|f| f.len).collect();
    let saved = std::fs::read(bitv::path(session, &record.info_hash)).unwrap_or_default();
    let hashes = bitv::file_pieces(&saved, &lens, info.piece_length);
    let (marks, lent) = (storage.marks(&record.info_hash), storage.lent(&record.info_hash));
    let paths = record.paths();
    let changed: Vec<bool> = (0..info.files.len())
        .map(|i| {
            let Some(path) = paths.get(i) else { return false };
            let now = files::stamp(path);
            let note = record.notes.get(&i);
            let noted = notes::noted(note, notes::Identity::at(path).as_ref());
            lifecycle::disk::changed_since_noted(noted, note.and_then(|n| n.kept), now.as_ref())
                || (note.is_none() && now.is_some() && unstubbed.contains(&i))
        })
        .collect();
    let any_changed = |p: u32| info.files.iter().enumerate().any(|(j, f)| changed[j] && f.pieces.contains(&p));
    info.files
        .iter()
        .enumerate()
        .map(|(i, file)| {
            let lent_here =
                |p: u32| lent.get(&i).and_then(|bits| bits.get((p / 8) as usize)).is_some_and(|byte| byte & (0x80 >> (p % 8)) != 0);
            let mut found = gate::Found { matches: false, other: !file.padding && marks.is_unreadable(i), shared: false };
            for p in file.pieces.clone().filter(|_| !file.padding) {
                found.add(if hashes.get(i).is_some_and(|h| h.contains(&p)) && !lent_here(p) {
                    gate::Piece::Hashes { nonzero: marks.holds(i, u64::from(p)) }
                } else if gate::charged(changed[i], any_changed(p)) {
                    gate::Piece::Fails { filled: marks.filled(i, u64::from(p)), held: marks.held(i, u64::from(p)) }
                } else {
                    gate::Piece::Fails { filled: false, held: false }
                });
            }
            found
        })
        .collect()
}

/// Whether librqbit is done with what it reads of `torrent` as it was last added (its saved pieces, or
/// a check of every piece), not noted yet: and if so, whether it checked every piece. That's what
/// saves a new file of its pieces in its `session` folder (librqbit writes it aside and renames it
/// in), where reading the pieces saved leaves the one it had (#374). None while it reads, and with
/// nothing to note.
///
/// A resume is never a check, so it notes nothing (ADR 0014): librqbit read only a few of the pieces
/// saved, and keeps them all even when one doesn't match. Told only by the file at the path being
/// another than the one it was given ([`bitv::Saved`]): what's written into that one in place, by
/// librqbit as it runs or by the flusher of a session stopped before, late (#765), leaves a resume.
fn check_over(torrent: &Torrent, session: &Path) -> Option<bool> {
    let added = torrent.unnoted.as_ref()?;
    let handle = torrent.lib.torrent()?;
    if matches!(handle.stats().state, TorrentStatsState::Initializing { .. }) {
        return None;
    }
    let path = bitv::path(session, &torrent.record.info_hash);
    let written = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
    Some(match &added.saved {
        // Nothing to resume from: it checked every piece, and saved what it found, if anything.
        None => written,
        // Resumed, unless it dropped what it was given and checked every piece, saving a new file.
        Some(given) => written && !given.is_at(&path),
    })
}

/// What librqbit's saved pieces, in its `session` folder, say it has of each of `record`'s files.
fn saved_progress(session: &Path, record: &Record) -> Option<Vec<u64>> {
    let info = record.info.as_ref()?;
    let saved = std::fs::read(bitv::path(session, &record.info_hash)).ok()?;
    let lens: Vec<u64> = info.files.iter().map(|f| f.len).collect();
    Some(bitv::file_progress(&saved, &lens, info.piece_length))
}

impl Librqbit for Held {
    fn doing(&self) -> lifecycle::Librqbit {
        // librqbit's own: no piece is counted for it.
        match (**self).stats().state {
            TorrentStatsState::Initializing { .. } => lifecycle::Librqbit::Checking,
            TorrentStatsState::Live => lifecycle::Librqbit::Running,
            TorrentStatsState::Paused => lifecycle::Librqbit::Stopped,
            TorrentStatsState::Error => lifecycle::Librqbit::Failed,
        }
    }

    fn gets(&self) -> BTreeSet<usize> {
        match self.only_files() {
            Some(files) => files.into_iter().collect(),
            None => self.with_metadata(|m| (0..m.file_infos.len()).collect()).unwrap_or_default(),
        }
    }
}

/// Adds a new torrent to librqbit with its files in `destination`: a torrent that is a folder in
/// its own there ([`Info::place`]), which its info says, so it first fetches the info without
/// adding, then adds it with the peers it found meanwhile. `overwrite` lets a torrent resume into files that already exist. Stopped:
/// the actor starts it if it's wanted running. Under Phantom's id `id`: librqbit numbers a torrent
/// from the ones it has saved, so two adds at once would otherwise get the same number, and the
/// second the first's torrent. Every later add is the actor's, from the torrent's record.
pub(super) async fn add_into(
    session: Arc<Session>,
    id: TorrentId,
    add: AddTorrent<'static>,
    destination: AbsolutePath,
    factory: Factory,
) -> Result<Fetched> {
    add_from(session, id, add, destination, factory, Vec::new()).await
}

/// [`add_into`], fetching the info from `peers` too, as a test's local seeder.
pub(super) async fn add_from(
    session: Arc<Session>,
    id: TorrentId,
    add: AddTorrent<'static>,
    destination: AbsolutePath,
    factory: Factory,
    peers: Vec<std::net::SocketAddr>,
) -> Result<Fetched> {
    let list = AddTorrentOptions {
        list_only: true,
        paused: true,
        initial_peers: Some(peers).filter(|p| !p.is_empty()),
        // Listing puts nothing there. Without one librqbit names the folder itself, and refuses `./a` of several files (#1426).
        output_folder: Some(String::new()),
        ..Default::default()
    };
    // It names the folder of an info with no name.
    let magnet_name = match &add {
        AddTorrent::Url(url) => librqbit::Magnet::parse(url).ok().and_then(|m| m.name),
        AddTorrent::TorrentFileBytes(_) => None,
    };
    let listed = session.add_torrent(add, Some(list)).await?;
    let AddTorrentResponse::ListOnly(listed) = listed else { bail!("unexpected response to a list-only add") };
    let info = Info::parse(&listed.torrent_bytes)?;
    // A magnet's info is only in now: it's refused before any of its files is made, as a .torrent file is at its add.
    info.addable(magnet_name.as_deref()).map_err(|why| anyhow!(why))?;
    let mut record = Record::new(listed.info_hash.as_string(), id, magnet_name, destination.clone(), Vec::new(), Wants::Stop);
    record.info = Some(info);
    let renamed = names::fit_to_its_drive(&mut record, BTreeSet::new());
    let placed = (!renamed.is_empty()).then(|| (record.on_disk.clone(), record.layout.clone(), renamed));
    let (output_folder, paths) = (record.output_folder().context("it has its place")?, record.paths());
    // Never into a place an undo is putting files back to (#371): it waits till that's over.
    factory.claim(id, paths.clone()).await?;
    // Before librqbit's add, which holds up its whole session, and starts its check: `before` is what the notes
    // of the files it ends up noting keep (rule 10).
    let (hash, info) = (listed.info_hash.as_string(), record.info.as_ref().context("it has its info")?);
    let mut found = found::all(|| factory.found(&hash, &destination, info, paths.clone())).await?;
    let before = std::mem::take(&mut found.before);
    let all = (0..listed.info.iter_file_lengths().count()).collect();
    factory.storage().gets(&hash, all);
    // Phantom's own storage, which knows its folder, as every add's: it never writes to a file moved
    // from its path.
    let drive = drives::name(&destination);
    let storage = factory.for_add(destination, output_folder.clone(), paths, BTreeSet::new(), found);
    let output_folder = output_folder.to_str().context("the destination isn't valid UTF-8")?.to_owned();
    let opts = AddTorrentOptions {
        paused: true,
        overwrite: true,
        initial_peers: Some(listed.seen_peers),
        preferred_id: Some(id.try_into()?),
        storage_factory: Some(storage.boxed()),
        output_folder: Some(output_folder),
        drive: Some(drive),
        ..Default::default()
    };
    let added = session.add_torrent(AddTorrent::from_bytes(listed.torrent_bytes), Some(opts)).await?;
    Ok((added, before, placed))
}

/// How librqbit's error for a torrent breaks it. librqbit hands over only the text, so a full disk
/// (ENOSPC) or a quota (EDQUOT) is told by its message: the OS's "No space left on device" or "Disk
/// quota exceeded", or "(os error 28)" where the text is wrapped (`fs::says_full`).
fn broke(detail: &str) -> Broke {
    if crate::platform::fs::says_full(detail) { Broke::DiskFull } else { Broke::Librqbit { detail: detail.to_owned() } }
}

/// A value's variant name, for a debug line: nothing of what it carries (paths, file lists).
fn kind(value: &impl std::fmt::Debug) -> String {
    let shown = format!("{value:?}");
    shown.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or_default().to_string()
}

/// What librqbit is doing with a torrent it has.
fn librqbit_seen(stats: &TorrentStats) -> Observation {
    match stats.state {
        TorrentStatsState::Initializing { .. } => Observation::Checking,
        TorrentStatsState::Live | TorrentStatsState::Paused => Observation::Idle,
        TorrentStatsState::Error => Observation::Failed(broke(stats.error.as_deref().unwrap_or("unknown error"))),
    }
}

/// What a task of the actor's (a trashing, a put-back, a move's) came to, or `None` once its runtime
/// ends: tokio then cancels a blocking task not started yet, and one spawned after (#442). Each task
/// catches its own panic, so that's the only error. The actor ends then too, as at a crash, and the
/// next start finishes what the task was doing: each step is written ahead.
/// Whether `asked` was sent; it's gone once it was, or once its sender is. Never with none.
async fn asked(asked: &mut Option<oneshot::Receiver<()>>) -> bool {
    let Some(receiver) = asked else { return std::future::pending().await };
    let sent = receiver.await.is_ok();
    *asked = None;
    sent
}

fn came_to<T>(done: Result<T, tokio::task::JoinError>) -> Option<T> {
    match done {
        Ok(came) => Some(came),
        Err(e) if e.is_cancelled() => None,
        Err(e) => std::panic::resume_unwind(e.into_panic()),
    }
}

/// Updates `uncounted` as a torrent's phase goes from `before` to `next`: files that can't be read
/// are added as it's set aside, kept while a check is yet to end, forgotten once none is.
pub(super) fn track_uncounted(uncounted: &mut BTreeSet<usize>, before: &Phase, next: &Phase) {
    match next {
        Phase::CheckDue { .. } | Phase::DeleteFailed { .. } | Phase::DestinationUnavailable { .. } => {
            uncounted.extend(before.missing_files())
        }
        // An Error is no check's end: a file's bytes are as unreadable as they were.
        Phase::Checking { .. } | Phase::Unchecked | Phase::Deleting { .. } | Phase::Moving { .. } | Phase::Error { .. } => {}
        Phase::FetchingInfo | Phase::FetchFailed { .. } | Phase::Ready | Phase::FilesDontMatch { .. } | Phase::Deleted => uncounted.clear(),
    }
}

/// `files` of torrent `t` (as listed, with the priorities shown) with what's shown had of each, as
/// [`counting`] decides from what the engine knows, and the bar: of `t` shown with `lifecycle` (the
/// one commands waiting for it will leave it in, #190), its own lifecycle telling a check under way.
/// Halted as `lifecycle` is, it shows no number (ADR 0015, rule 3).
fn shown_had(t: &Torrent, lifecycle: &State, files: &mut [File]) -> counting::Shown {
    let phase = &t.lifecycle.phase;
    let (missing, theirs) = (phase.missing_files(), phase.mismatched());
    let check = match (lifecycle.status(t.polled.finished), &t.lib) {
        (Some(Status::Checking), lib::Lib::Rechecking(_)) => counting::Check::UnderWay { checked: t.polled.checked_bytes },
        (Some(Status::Checking), _) if t.lifecycle.status(t.polled.finished) == Some(Status::Checking) => {
            counting::Check::UnderWay { checked: t.polled.checked_bytes }
        }
        // None yet of a check that waits to start.
        (Some(Status::Checking), _) => counting::Check::Due,
        _ => counting::Check::Done,
    };
    // Out of librqbit, but not as a Move takes it out, which adds it back with its pieces.
    let librqbit = match phase {
        Phase::Moving { .. } => counting::Held::Holds,
        Phase::FetchingInfo
        | Phase::FetchFailed { .. }
        | Phase::CheckDue { .. }
        | Phase::Checking { .. }
        | Phase::Ready
        | Phase::Unchecked
        | Phase::FilesDontMatch { .. }
        | Phase::DestinationUnavailable { .. }
        | Phase::Error { .. }
        | Phase::DeleteFailed { .. }
        | Phase::Deleting { .. }
        | Phase::Deleted => {
            if matches!(t.lib, lib::Lib::Out | lib::Lib::Rechecking(_) | lib::Lib::Opening(_)) {
                counting::Held::Out
            } else {
                counting::Held::Holds
            }
        }
    };
    let at = |i: usize| match () {
        () if missing.contains(&i) => counting::At::Missing,
        () if theirs.contains(&i) => counting::At::NotItsOwn,
        () if t.polled.uncounted.contains(&i) => counting::At::Unreadable,
        // Set Off and not at its path: its pieces go once it's let go of, whatever librqbit says till
        // then (rule 6).
        () if !t.record.gets(i) && t.gone(i) => counting::At::LetGo,
        () => counting::At::Present,
    };
    let facts: Vec<counting::File> = files
        .iter()
        .map(|f| counting::File {
            size: f.size_bytes,
            had: t.polled.file_progress.get(f.index).copied().unwrap_or(0),
            wanted: f.priority,
            at: at(f.index),
            note: if t.replaced(f.index) { counting::Note::Differs } else { counting::Note::Same },
        })
        .collect();
    let counted = counting::counted(&counting::Torrent { halted: lifecycle.halted().is_some(), check, librqbit, files: &facts });
    for (f, had) in files.iter_mut().zip(counted.files) {
        f.progress_bytes = had;
    }
    counted.progress
}

/// The torrent's files (as [`files`]) with `had` of each, by index, as counted with nothing else
/// known of them.
fn had_of(record: &Record, had: &[u64]) -> Vec<File> {
    let mut files = files(record, had, &BTreeSet::new());
    let facts: Vec<counting::File> = files
        .iter()
        .map(|f| counting::File {
            size: f.size_bytes,
            had: f.progress_bytes.unwrap_or(0),
            wanted: f.priority,
            at: counting::At::Present,
            note: counting::Note::Same,
        })
        .collect();
    let running = counting::Torrent { halted: false, check: counting::Check::Done, librqbit: counting::Held::Holds, files: &facts };
    let counted = counting::counted(&running);
    for (f, had) in files.iter_mut().zip(counted.files) {
        f.progress_bytes = had;
    }
    files
}

/// What [`trash::plan`] decides from, for the torrent: from its record alone, without the disk.
pub(super) struct ToTrash {
    pub(super) location: PathBuf,
    pub(super) files: Vec<PathBuf>,
    pub(super) single: bool,
    /// Those of its folders that go with them.
    pub(super) folders: trash::Folders,
    /// The torrent's Phantom's folder, where its stubs are (not in `location`).
    pub(super) phantoms: PathBuf,
}

/// The files of `record`, by index, at whose path is the file its note names.
pub(super) fn noted_now(record: &Record) -> BTreeSet<usize> {
    let paths = record.paths();
    let at = |i: &usize| paths.get(*i).and_then(|p| notes::Identity::at(p));
    let file = |i: &usize| {
        let at = at(i);
        let there = if at.is_some() { gate::There::FILE } else { gate::There::Nothing };
        gate::File { note: notes::noted(record.notes.get(i), at.as_ref()), at: there, gone: false }
    };
    record.notes.keys().copied().filter(|i| gate::may(gate::Act::TrashOrRemove, &file(i)) == gate::May::Allow).collect()
}

/// The files of `record`, by index, that are at their paths now: whatever they are.
pub(super) fn present_now(record: &Record) -> BTreeSet<usize> {
    record.paths().iter().enumerate().filter(|(_, p)| std::fs::symlink_metadata(p).is_ok()).map(|(i, _)| i).collect()
}

/// What a Delete of a torrent in `phase` takes of its files, `goes`, as [`gate::takes`] decides: those
/// at which the file `record`'s note names is, if some aren't its own; else every one, its folder whole.
/// And whether only some go.
fn taken(record: &Record, phase: &Phase, goes: ToTrash) -> (ToTrash, bool) {
    match gate::takes(phase, &present_now(record), &noted_now(record)) {
        gate::Takes::All => (goes, false),
        gate::Takes::Only(only) => {
            let files = goes.files.into_iter().enumerate().filter(|(i, _)| only.contains(i)).map(|(_, p)| p).collect();
            (ToTrash { files, ..goes }, true)
        }
    }
}

/// Where the torrent's files are, once it has info.
pub(super) fn to_trash(record: &Record) -> Option<ToTrash> {
    Some(ToTrash {
        location: record.location()?,
        files: record.paths(),
        single: record.info.as_ref()?.is_file,
        folders: record.folders(),
        phantoms: record.phantom_folder()?,
    })
}

/// What librqbit has of each of the torrent's files, by index: what it says now if it has the
/// torrent (nothing while it checks), else what it said last.
pub(super) fn progress(torrent: &Torrent) -> Vec<u64> {
    match torrent.lib.torrent() {
        Some(handle) => handle.stats().file_progress,
        None => torrent.polled.file_progress.clone(),
    }
}

/// The torrent's files but padding, as they must be on disk: of one that was away,
/// by its record, which says what was had as it went, or before a start with it away, and nothing
/// while a check was to say.
fn expected(torrent: &Torrent) -> Vec<Expected> {
    let paths = torrent.record.paths();
    let had = match torrent.lifecycle.phase {
        Phase::DestinationUnavailable { .. } => torrent.record.had.clone(),
        Phase::FetchingInfo
        | Phase::FetchFailed { .. }
        | Phase::CheckDue { .. }
        | Phase::Checking { .. }
        | Phase::Ready
        | Phase::Unchecked
        | Phase::FilesDontMatch { .. }
        | Phase::Error { .. }
        | Phase::DeleteFailed { .. }
        | Phase::Deleting { .. }
        | Phase::Deleted
        | Phase::Moving { .. } => progress(torrent),
    };
    had_of(&torrent.record, &had)
        .into_iter()
        .map(|f| Expected {
            index: f.index,
            path: paths[f.index].clone(),
            size_bytes: f.size_bytes,
            progress_bytes: f.progress_bytes.unwrap_or(0),
        })
        .collect()
}

/// Its files with the priorities clients see: `priorities` where it says.
fn shown_as(files: &mut [File], priorities: &BTreeMap<usize, Priority>) {
    for f in files {
        if let Some(p) = priorities.get(&f.index) {
            f.priority = *p;
        }
    }
}

fn fetching_info(id: TorrentId, t: &Torrent, lifecycle: &State) -> Option<TorrentInfo> {
    Some(TorrentInfo {
        id,
        info_hash: t.record.info_hash.clone(),
        name: t.name(),
        status: lifecycle.status(false)?,
        content: None,
        uploaded_bytes: 0,
        download_bytes_per_sec: 0,
        upload_bytes_per_sec: 0,
        live_peers: 0,
        original_name: None,
        trackers: t.record.trackers.clone(),
        location: None,
        actions: lifecycle.actions(),
    })
}

/// The torrent's files, without BEP 47 padding (which only aligns the others and is never written),
/// with the priorities its record says. `progress` is librqbit's bytes per file, empty while
/// checking, as it says it: what's shown of each is [`shown_had`]'s. `missing` files are marked so.
pub(super) fn files(record: &Record, progress: &[u64], missing: &BTreeSet<usize>) -> Vec<File> {
    let Some(info) = &record.info else { return Vec::new() };
    info.files
        .iter()
        .enumerate()
        .filter(|(_, f)| !f.padding)
        .map(|(index, f)| File {
            original: record.layout.contains_key(&index).then(|| record.info_path(f)),
            index,
            path: record.file_path(index, f),
            size_bytes: f.len,
            progress_bytes: Some(progress.get(index).copied().unwrap_or(0)),
            priority: record.priority(index),
            missing: missing.contains(&index),
            mismatched: false,
            on_disk: false,
            too_big: None,
        })
        .collect()
}

/// Torrent `t` as listed, its files' priorities as `priorities` says where it has them; none while
/// it's leaving the list.
fn torrent_info(
    id: TorrentId,
    t: &Torrent,
    finished: bool,
    priorities: &BTreeMap<usize, Priority>,
    lifecycle: &State,
) -> Option<TorrentInfo> {
    let stats = &t.polled;
    // Size and progress from the files you're getting: librqbit counts whole pieces, which
    // spill into neighbouring files that may be Off.
    let mut files = files(&t.record, &stats.file_progress, &t.lifecycle.phase.missing_files());
    shown_as(&mut files, priorities);
    let size_bytes = files.iter().filter(|f| f.priority.gets()).map(|f| f.size_bytes).sum();
    let status = lifecycle.status(finished)?;
    // Shown as commands waiting for it will leave it (#190): its rates and progress are of that too.
    let progress_bytes = shown_had(t, lifecycle, &mut files).bytes();
    let same = t.lifecycle.status(finished).as_ref() == Some(&status);
    Some(TorrentInfo {
        id,
        info_hash: t.record.info_hash.clone(),
        name: t.name(),
        status,
        content: Some(Content { size_bytes, full_size_bytes: files.iter().map(|f| f.size_bytes).sum(), progress_bytes }),
        uploaded_bytes: stats.uploaded_bytes,
        // Never "Paused · 2 MB/s": a status that isn't librqbit's yet has no rates.
        download_bytes_per_sec: if same { stats.download_bytes_per_sec } else { 0 },
        upload_bytes_per_sec: if same { stats.upload_bytes_per_sec } else { 0 },
        live_peers: if same { stats.live_peers } else { 0 },
        original_name: t.record.on_disk.as_ref().and(t.record.name.clone()),
        trackers: t.record.trackers.clone(),
        location: t.record.location().and_then(|path| AbsolutePath::new(path).ok()),
        actions: lifecycle.actions(),
    })
}

/// A torrent a poll finds nothing new of ([`Actor::nothing_new`]).
enum Quiet {
    /// librqbit doesn't have it, or not yet: there's nothing to poll.
    Out,
    /// librqbit says what it said at the last poll.
    Same { uploaded_bytes: u64 },
}

/// What clients see of librqbit's stats of a torrent.
#[derive(Default, PartialEq)]
struct Polled {
    finished: bool,
    /// While librqbit checks it, how much it has checked, or its edited files are checked again, how much of
    /// them is read; otherwise what it has.
    checked_bytes: u64,
    /// What librqbit last said it has of each file, by index: kept through a check, during which
    /// it says nothing per file.
    file_progress: Vec<u64>,
    /// Files whose bytes can't be read now (missing as their destination went, or as a delete
    /// failed): shown with none counted, whatever `file_progress` says of them. Never saved as what
    /// librqbit has (`undo.json` holds the row as shown, which only draws the step), nor decided
    /// from: `file_progress` is what librqbit said (#366).
    uncounted: BTreeSet<usize>,
    uploaded_bytes: u64,
    download_bytes_per_sec: u64,
    upload_bytes_per_sec: u64,
    live_peers: u32,
}

impl Polled {
    /// What librqbit last said of `record`'s torrent, before it has it again: it `had` this of each
    /// file (as the service stopped), and is finished once it has every file it gets.
    fn kept(record: &Record, had: Vec<u64>) -> Self {
        let finished = !had.is_empty() && had_of(record, &had).iter().all(|f| !f.priority.gets() || f.progress_bytes >= Some(f.size_bytes));
        Self { finished, file_progress: had, ..Self::default() }
    }

    /// The stats, keeping what `last` said of each file while librqbit says nothing of them.
    fn of(stats: &TorrentStats, last: &Polled) -> Self {
        let live = stats.live.as_ref();
        let file_progress = if stats.file_progress.is_empty() { &last.file_progress } else { &stats.file_progress };
        Self {
            finished: stats.finished,
            checked_bytes: stats.progress_bytes,
            file_progress: file_progress.clone(),
            uncounted: last.uncounted.clone(),
            uploaded_bytes: stats.uploaded_bytes,
            download_bytes_per_sec: live.map_or(0, |l| l.download_speed.as_bytes()),
            upload_bytes_per_sec: live.map_or(0, |l| l.upload_speed.as_bytes()),
            live_peers: live.map_or(0, |l| l.snapshot.peer_stats.live),
        }
    }
}

#[cfg(test)]
impl Actor {
    /// Whether torrent `id`'s lifecycle has a check under way, whatever clients are shown.
    pub(super) fn checking(&self, id: TorrentId) -> bool {
        self.torrents.get(&id).is_some_and(|t| t.lifecycle.status(false) == Some(Status::Checking))
    }

    /// Torrent `id` as if librqbit had a peer sending and taking `rate` bytes a second, till the next
    /// poll: the rates and peers it's listed with then.
    pub(super) fn fake_rates(&mut self, id: TorrentId, rate: u64) -> Option<(u64, u64, u32)> {
        let t = self.torrents.get_mut(&id)?;
        (t.polled.download_bytes_per_sec, t.polled.upload_bytes_per_sec, t.polled.live_peers) = (rate, rate, 1);
        self.listed(id).map(|t| (t.download_bytes_per_sec, t.upload_bytes_per_sec, t.live_peers))
    }
}

#[cfg(test)]
mod uncounted_tests {
    use super::*;

    /// A missing file whose check fails (librqbit erroring as the drive goes) and whose destination
    /// then goes: it stays uncounted, as no check ended (#366's review).
    #[test]
    fn an_error_without_a_check_ending_keeps_the_files_uncounted() {
        let dir = tempfile::tempdir().unwrap();
        let expected = files::Expected { index: 0, path: dir.path().join("b.bin"), size_bytes: 10, progress_bytes: 10 };
        let gone = BTreeMap::from([(
            1,
            lifecycle::disk::Gone::found(&crate::engine::look::tests::disk_of(&[expected], BTreeMap::new(), 0).files[&0]),
        )]);
        let error = Phase::Error { failure: Broke::Librqbit { detail: "drive gone".into() } };
        let away = Phase::DestinationUnavailable {
            reason: proto::Unavailable::FolderMissing { path: proto::platform::test_path("/away") },
            files: Default::default(),
            gone: Default::default(),
        };
        let mut uncounted = BTreeSet::new();
        let was = || Box::new(Phase::Unchecked);
        let mut steps = vec![(Phase::missing(gone), Phase::CheckDue { was: was() })];
        steps.push((steps[0].1.clone(), Phase::Checking { was: was() }));
        steps.push((steps[1].1.clone(), error.clone()));
        steps.push((error, away));
        for (before, next) in &steps {
            track_uncounted(&mut uncounted, before, next);
        }
        assert_eq!(uncounted, BTreeSet::from([1]));
    }
}

#[cfg(test)]
mod classify_tests {
    use proptest::prelude::*;

    use super::*;

    /// What each system says: Windows' words are in the person's language, so only its codes are told by.
    const SHAPES: &[&str] = if cfg!(windows) {
        &[
            "There is not enough space on the disk. (os error 112)",
            "(os error 112)",
            "Недостаточно места на диске. (os error 112)",
            "(os error 39)",
        ]
    } else {
        &[
            "No space left on device (os error 28)",
            "no space left on device",
            "NO SPACE LEFT ON DEVICE",
            "(os error 28)",
            "Disk quota exceeded (os error 122)",
            "disk quota exceeded",
        ]
    };

    proptest! {
        /// ENOSPC in any shape librqbit words it (bare, after a path or a context, in a chain,
        /// the OS's text alone or its code alone) is a full disk.
        #[test]
        fn enospc_in_any_shape_is_disk_full(
            before in "[a-zA-Z0-9 /._-]{0,30}",
            after in "[a-zA-Z0-9 /._-]{0,30}",
            shape in prop::sample::select(SHAPES),
            glue in prop::sample::select(vec![": ", " - ", "\ncaused by: "]),
        ) {
            prop_assert_eq!(broke(&format!("{before}{glue}{shape}{glue}{after}")), Broke::DiskFull);
            prop_assert_eq!(broke(shape), Broke::DiskFull);
        }

        /// Any other error, including other OS errors, stays librqbit's text.
        #[test]
        fn any_other_error_is_librqbit_s(text in "[a-zA-Z0-9 /._:()-]{0,60}", code in (0u32..400).prop_filter("not a full disk", |c| ![28, 39, 112, 1295].contains(c))) {
            for detail in [text.clone(), format!("{text}: Permission denied (os error {code})")] {
                let lower = detail.to_lowercase();
                prop_assume!(!lower.contains("no space left") && !lower.contains("quota exceeded") && !lower.contains("os error 28)"));
                prop_assert_eq!(broke(&detail), Broke::Librqbit { detail });
            }
        }
    }
}

#[cfg(test)]
mod runtime_end_tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::super::{Config, Engine, POLL_EVERY, trash};
    use super::{Actor, Message};

    /// #442: as its runtime ends, tokio cancels what's spawned on its blocking pool from then on:
    /// here a put-back, spawned by the actor still running then, as when an undo a crash cut short
    /// resumes at a start and the service's `main` fails and returns. The actor ends with the
    /// runtime, as at a crash, without a panic.
    #[test]
    fn a_put_back_the_ending_runtime_cancels_ends_the_actor_without_a_panic() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let engine = rt
            .block_on(Engine::start(Config {
                data_dir: dir.path().join("data"),
                download_dir: dir.path().join("downloads"),
                listen_port: 0,
                upnp: false,
                offline: true,
                size_check_every: POLL_EVERY,
                poll_every: POLL_EVERY,
                trash: trash::into(dir.path().join("trash"), Default::default(), Default::default()),
                speed_limits: Default::default(),
                seeding: Default::default(),
            }))
            .unwrap();
        let (inside, entered) = std::sync::mpsc::channel();
        let put_back_as_it_ends = move |actor: &mut Actor| {
            inside.send(()).unwrap();
            // Till the runtime's blocking pool is shut down: a probe spawned from then on never runs.
            loop {
                let ran = Arc::new(AtomicBool::new(false));
                let probe = tokio::task::spawn_blocking({
                    let ran = ran.clone();
                    move || ran.store(true, Ordering::SeqCst)
                });
                while !probe.is_finished() {
                    std::hint::spin_loop();
                }
                if !ran.load(Ordering::SeqCst) {
                    break;
                }
            }
            actor.work.tasks.spawn_blocking(|| unreachable!("cancelled before it starts"));
        };
        engine.actor.try_send(Message::Inspect(Box::new(put_back_as_it_ends))).unwrap();
        entered.recv().unwrap();
        drop(rt);
        let ended = tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(engine.ran);
        assert!(!ended.as_ref().is_err_and(|e| e.is_panic()), "the actor panicked: {ended:?}");
    }
}

/// Deletes `record`'s stub of file `index` if its note names the file there: Phantom's own, so it's
/// deleted, not moved to the Trash.
pub(super) fn delete_stub(record: &Record, index: usize) {
    let Some(path) = record.stub_path(index) else { return };
    let at = notes::Identity::at(&path);
    if at.is_some() && notes::noted(record.notes.get(&index), at.as_ref()) == lifecycle::disk::Noted::Same {
        let _ = std::fs::remove_file(&path);
    }
}

/// Removes `record`'s Phantom's folder, and the folders in it, once they hold nothing; then the
/// destination's `.phantom` if no other torrent's is in it.
pub(super) fn tidy_phantom_folder(record: &Record) {
    if let Some(folder) = record.phantom_folder() {
        tidy_stubs(&folder);
    }
}

/// [`tidy_phantom_folder`] of the torrent whose Phantom's folder is `folder`.
fn tidy_stubs(folder: &Path) {
    super::trash::tidy(folder);
    if let Some(parent) = folder.parent() {
        let _ = super::trash::remove_empty(parent, false);
    }
}

/// Deletes `record`'s stubs that it doesn't name (rule 6): made by a read of a file set Off whose
/// let-go never came (the torrent wasn't free, or a crash came first). Phantom's folder holds only
/// Phantom's own, so they're deleted, then the folder if it's empty. Before a start, a Delete, a Move or
/// a Remove, so none is left behind, nor taken for a file of the person's.
pub(super) fn drop_unrecorded_stubs(record: &Record) {
    let count = record.info.as_ref().map_or(0, |info| info.files.len());
    for i in (0..count).filter(|i| !record.stubs.contains(i)) {
        if let Some(path) = record.stub_path(i)
            && std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
        {
            let _ = std::fs::remove_file(&path);
        }
    }
    tidy_phantom_folder(record);
}
