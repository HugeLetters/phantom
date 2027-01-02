//! The engine against a reference model: generated sequences of client commands and of what
//! happens around it (files deleted, put back or changed by hand, destinations gone and back,
//! restarts), each case on a real
//! librqbit session in its own temp dir, offline. After every step the engine must settle where
//! the model says: the same torrents with the same ids and statuses, files and progress, what each
//! still needs on its disk (#127), and the same files on disk. And at once: the snapshot clients read is the one the actor's state makes,
//! and lists the model's torrents. librqbit is taken to be correct; the model is what Phantom
//! promises.
//!
//! The torrents are two packs, folders of three files or, in half the cases, the second of one (#1426: nothing may
//! treat it another way for that) or with an odd name (`./pack1/.`, which is `pack1`), each already complete in
//! its own destination, folders that have no place of their own in one (nameless, or named out of it: their adds are
//! refused and touch nothing), and a
//! magnet whose info never arrives. A step writes a file of the user's, `mine.txt`, or Finder's
//! `.DS_Store` into a pack's folder: nothing may move the user's, and a folder of only the
//! torrent's files and litter goes whole. Delete moves files to a trash of the case's own, which a
//! step makes refuse one file or a pack's folder, as a locked one: what's in the trash, and which
//! folders are left, are compared too. A step holds the trash at a gate, which it waits at after
//! each item: a Delete then waits, off the list and on the undo stack as it came (#190), having moved
//! its first, while the other steps run (other torrents' commands are answered, other torrents'
//! Deletes wait at the gate beside it, the snapshot follows), until a step opens it and the Delete
//! is answered, or the service stops (which waits for it) or is killed (which leaves the rest where
//! it is). ⌘Z on one waiting aborts it: its torrent is listed again at once, and once the gate opens
//! the Delete stops after the item in flight and what it moved goes back. The whole stack is compared. Throughout, no file a Delete moved comes back at its path, unless written
//! there by hand or its torrent is added again: the model asserts it of itself, and the engine
//! must agree with the model. Nothing downloads (no peers), so a torrent's progress is what
//! its checks found on disk.
//!
//! A step holds the checks at a gate of their own, which a check in full waits at before it reads
//! its first piece (librqbit's sampling of the pieces it saved, as a let-go adds a torrent back,
//! doesn't: it's no check): a torrent added or checked meanwhile is Checking until a step opens it, and
//! Cancel check ends one (#88): the torrent is Unchecked, whatever the gate does then, and stays so across a restart. While a torrent is checked the files on disk and the destinations stay as they
//! are, and the service isn't stopped.
//!
//! Undo (#150): a Remove, and a Delete that moved something or took its torrent off the list, can be undone, last first, from a
//! stack the model keeps too. An undo puts back what Delete moved, the same bytes at the same paths,
//! and adds the torrent again under its id, with what librqbit had of it: as at a restart, librqbit
//! trusts what it saved while it can read each file it says it has, and checks them all when one
//! had to be made again, and only while no file it gets is another than the one noted:
//! one put there by hand since makes it check them all, and one edited in place, or set Off and not as
//! noted, has only its pieces checked again (#910, #942). It's refused, and dropped, when something is
//! at a path it would put back, the trash was emptied, its destination is unavailable, or its
//! torrent is in the list again. What's on top of the stack is compared too. One removed or
//! deleted while checked is checked again in full; one Unchecked comes back so. No undo is asked while checks
//! are held (see `preconditions`).
//!
//! Move (#24): a pack's torrent moves between the pack's destination and its other one,
//! `elsewhere<pack>`, file by file (rule 7): its own carried (renamed: both are on the case's drive), a
//! missing one still missing there, the person's left where it is and downloaded at the new place, its
//! own already at a new path (a folder moved in Finder, #517) used as it is, anything else there a clash
//! (refused: no answer is given). It's back in librqbit there as at a start (rule 10). Refused while
//! Unchecked (rule 5). The model keeps both places' files (`disk`, `away`), swapped by a Move; no file
//! of the person's is ever moved by one. A pack moves only while nothing but files is in its folder and
//! nothing of it is in the trash or on the stack.
//!
//! Place (#358, Move to Folder… and Rename… of files): any of a pack's files goes to its other path in
//! the pack's folder, `S/<name>`, or back to its name, decided file by file as a Move's are (rule 7). What's
//! at each file's other path is kept too (`aside`), as a Move's other place is (`away`), and a Place swaps
//! them; the person's file put there asks (each answer), the torrent's own moved there in Finder is used
//! as it is (Q2). Its undo places them back, asking nothing; a crash at either point the Place writes ahead
//! is put back or finished at the start. A torrent added afresh has none placed, and one an undo brings
//! back has the places it had (`orient`). A pack is placed otherwise only where the model can follow it:
//! nothing at its paths at the other place, nothing of it in the trash but an undo's own (`reorientable`).
//!
//! When the engine looks, and hears what its jobs came to, is a case's too (#1097): a tick may come within
//! any step (`Step::Ticked`), the last result may land first (`Step::LastFirst`), and steps may come before
//! what they lead to lands, a crash among them (`Step::AtOnce`). Each must leave the engine where the model
//! says, as if it came at the step's end. So must the drive watch's news of a destination, which may come at any moment
//! and say anything (`Step::Told`, ADR 0017): it asks for a look at most.
//!
//! 16 cases per `cargo test`; `PROPTEST_CASES=256 cargo test -p service model` runs more.
//! Failing sequences, shrunk, are saved to `service/proptest-regressions/` and run first after.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::{Duration, Instant};

use lifecycle::counting;
use proptest::prelude::*;
use proptest::test_runner::Config;
use proptest_state_machine::{ReferenceStateMachine, StateMachineTest};
use proto::{AbsolutePath, AddSource, Added, Priority, Status, TorrentCommand, TorrentId, TorrentRefusal, Unavailable};
use tempfile::TempDir;

use super::actor::landing::Landed;
use super::machine::librqbit::Lib;
use super::odd;
use super::store::Rank;
use super::{Config as EngineConfig, Destination, Engine, Failure};

const PACKS: usize = 2;
/// A pack's files, at most: one with fewer ([`Model::count`]) never has the rest, which the model keeps as
/// files set Off that were never there.
const FILES: usize = 3;
const NAMES: [&str; FILES] = ["a.bin", "b.bin", "c.bin"];
const PIECE: usize = 16384;
/// A file's size: two pieces.
const FULL: u64 = 2 * PIECE as u64;
const MAGNET: &str = "magnet:?xt=urn:btih:00000000000000000000000000000000000000aa&tr=http://127.0.0.1:1/announce";
/// It has no name: it goes by its info hash.
const MAGNET_HASH: &str = "00000000000000000000000000000000000000aa";
/// How long a step may go on settling without a job landing.
const SETTLE: Duration = Duration::from_secs(10);
/// How long the actor may take over one message: only a hang takes it all. A save can take over a second on a loaded
/// machine (#833), and a command can make nine.
const HANGS: Duration = Duration::from_secs(60);

/// What the actor `answers`, unless it hangs.
async fn or_stuck<T>(answers: impl Future<Output = T>) -> T {
    tokio::time::timeout(HANGS, answers).await.unwrap_or_else(|_| panic!("the actor is stuck: no answer in {HANGS:?}"))
}

/// What's at a file's path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OnDisk {
    /// The file the torrent was made from.
    Valid,
    Absent,
    /// A file of its size with other bytes, changed by hand: it takes its space on disk.
    Other,
    /// One librqbit created: of its length, but sparse (the cases run on APFS), so it takes no
    /// space yet.
    Sparse,
    /// Piece 0 the torrent's, piece 1 zeros: a download put back half done (ADR 0015).
    Half,
    /// Piece 0 the torrent's, piece 1 other bytes.
    Junk,
    /// Zeros of its length, written (a blank file of the person's): allocated, unlike `Sparse`.
    Zeros,
    /// Nothing in it (0 bytes).
    Empty,
}

impl OnDisk {
    /// What a check reads of the bytes (ADR 0015, rule 2): whether a piece matches, whether another holds
    /// other bytes, and whether the file is empty. The torrent's pieces hold a byte other than zero.
    fn read(self) -> (bool, bool, bool) {
        match self {
            OnDisk::Valid | OnDisk::Half => (true, false, false),
            OnDisk::Junk => (true, true, false),
            OnDisk::Other => (false, true, false),
            OnDisk::Sparse | OnDisk::Zeros | OnDisk::Absent => (false, false, false),
            OnDisk::Empty => (false, false, true),
        }
    }

    /// What librqbit has of a file with these bytes once it checked it.
    fn held(self) -> Held {
        match self {
            OnDisk::Valid => Held::Whole,
            OnDisk::Half | OnDisk::Junk => Held::Half,
            OnDisk::Other | OnDisk::Sparse | OnDisk::Zeros | OnDisk::Empty | OnDisk::Absent => Held::No,
        }
    }
}

/// What librqbit has of a file: its pieces are two, the first the torrent's own where `Half`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Held {
    No,
    Half,
    Whole,
}

impl Held {
    fn any(self) -> bool {
        self != Held::No
    }
}

/// A clash dialog's answer as the model draws it (#1332): Use existing or Replace for every clashing
/// file, but those `files` names (by the pack's file), which take the other. Rename, for the rest or a
/// file, is the oracle's and `tests/clash_per_file.rs`'s, not the model's: the model keeps each file at
/// its name or `S/<name>`, at one of two places, and a renamed file is at a third path from then on (every
/// Move, Place, Delete and undo after it follows it there), with the person's file at its name, which
/// nothing tracks. Following both is a model of paths per file, not a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Chose {
    pub rest: proto::Clash,
    pub files: BTreeSet<usize>,
}

impl From<proto::Clash> for Chose {
    fn from(rest: proto::Clash) -> Self {
        Chose { rest, files: BTreeSet::new() }
    }
}

impl Chose {
    /// What it does with what's at file `f`'s new path.
    fn of(&self, f: usize) -> proto::Clash {
        match (self.rest, self.files.contains(&f)) {
            (rest, false) => rest,
            (proto::Clash::Replace, true) => proto::Clash::UseExisting,
            (proto::Clash::UseExisting | proto::Clash::Rename, true) => proto::Clash::Replace,
        }
    }

    /// As the dialog sends it, for what was `found`.
    fn answered(&self, found: Vec<proto::Found>) -> proto::Answered {
        let choice = |f: usize| match self.of(f) {
            proto::Clash::Replace => proto::Choice::Replace,
            proto::Clash::UseExisting | proto::Clash::Rename => proto::Choice::UseExisting,
        };
        proto::Answered { rest: self.rest, files: self.files.iter().map(|&f| (f, choice(f))).collect(), found }
    }
}

#[derive(Debug, Clone)]
enum Step {
    /// `pack`: one of the packs, else the magnet.
    Add {
        pack: Option<usize>,
        paused: bool,
    },
    /// Of the `which`th of [`odd::REFUSED`], a folder with no place of its own, into the pack's destination.
    AddRefused {
        pack: usize,
        which: usize,
    },
    Pause(TorrentId),
    Resume(TorrentId),
    Check(TorrentId),
    /// Ends a check under way.
    CancelCheck(TorrentId),
    Remove(TorrentId),
    Delete(TorrentId),
    /// A Remove (or, `delete`, a Delete) of several torrents in one press: one step, one entry on
    /// the stack, which one Undo takes back whole (#235).
    Selection {
        delete: bool,
        ids: Vec<TorrentId>,
    },
    SetPriority {
        id: TorrentId,
        file: usize,
        priority: Priority,
    },
    /// By hand, outside Phantom.
    DeleteFile {
        pack: usize,
        file: usize,
    },
    /// The file it was, written back by hand.
    PutBack {
        pack: usize,
        file: usize,
    },
    /// Other bytes of the same size, written by hand.
    Overwrite {
        pack: usize,
        file: usize,
    },
    /// A file written back by hand with `what` in it: a half downloaded one (`Half`), the torrent's first
    /// piece and other bytes (`Junk`), zeros (`Zeros`), or nothing (`Empty`) (ADR 0015).
    Put {
        pack: usize,
        file: usize,
        what: OnDisk,
    },
    /// A file of the person's written by hand at the pack's other place, where a Move would put the
    /// torrent's: a copy of the torrent's (`Valid`) or other bytes (`Other`).
    PutAway {
        pack: usize,
        file: usize,
        what: OnDisk,
    },
    /// The pack's folder moved in Finder to its other place (#517): the same files, gone from its paths.
    Relocate {
        pack: usize,
    },
    /// The file's second piece rewritten in place, other bytes: the same file, so its note still names it.
    Edit {
        pack: usize,
        file: usize,
    },
    /// The pack's destination folder is moved unavailable, as a drive is disconnected.
    DestinationGone {
        pack: usize,
    },
    /// And moved back.
    DestinationBack {
        pack: usize,
    },
    /// The service stops and starts again.
    Restart,
    /// The service is killed, at any step (a Delete waiting at the gate, say), and starts again.
    Kill,
    /// The trash refuses the pack's file (`None`: its folder) from now on, or nothing (`None`).
    Refuse(Option<(usize, Option<usize>)>),
    /// Checks wait at a gate from now on (before they read), until it opens.
    HoldChecks,
    /// The checks' gate opens: those waiting go on and end.
    ReleaseChecks,
    /// The trash waits at a gate from now on: a Delete is answered once it's opened.
    HoldTrash,
    /// The gate opens: a Delete waiting goes on, and is answered.
    ReleaseTrash,
    /// These, one after another, each as on its own: ⌘Z on a Delete waiting at the gate and what's
    /// asked of its torrent next (#217's third review), a path too rare one step at a time.
    Burst(Vec<Step>),
    /// `step`, with one more of the engine's regular ticks within it (#1097). A change made by hand comes
    /// in the middle of the tick, after `at` more of its looks at the disk (after the tick, if it makes no
    /// more than that). Anything else: the tick comes once `at` results have landed, if as many do.
    Ticked {
        at: usize,
        step: Box<Step>,
    },
    /// `step`, what the engine's jobs come to in it landing the last first (#1097).
    LastFirst(Box<Step>),
    /// `step`, the drive watch telling of the pack's destination within it (ADR 0017), true or not: that it can be
    /// reached, or why it can't. Before anything of the step if `at` is 0, else once so many results less one have landed,
    /// if as many do.
    Told {
        at: usize,
        pack: usize,
        unavailable: Option<Unavailable>,
        step: Box<Step>,
    },
    /// A burst whose steps come at once: what each leads to lands only with the last (#1097). Before a Kill
    /// as the last, one regular tick: what that starts is over, and the engine never heard. A command that
    /// waits for the read of a changed file comes while the check it leads to runs (`Model::holds_checks_for`).
    /// One after a file deleted by hand that Phantom makes again comes once it's made.
    AtOnce(Vec<Step>),
    /// Set the files Off, then move those on disk to the Trash (#151).
    TrashFiles {
        id: TorrentId,
        files: Vec<usize>,
    },
    /// Undo the last Remove, Delete or Move to Trash.
    Undo,
    /// The trash is emptied: nothing Delete moved can be put back.
    EmptyTrash,
    /// One file the trash holds is taken out of it (by hand, in Finder): the rest of what an Undo of
    /// its Move to Trash moved still goes back.
    EmptyOne {
        pack: usize,
        file: usize,
    },
    /// A file of the user's, `mine.txt`, is written into the pack's folder.
    WriteMine {
        pack: usize,
    },
    /// Finder leaves a `.DS_Store` in the pack's folder.
    WriteLitter {
        pack: usize,
    },
    /// Moves the torrent to its pack's other destination.
    Move(TorrentId),
    /// The same Move, sent with `choice` for whatever's at its new paths that isn't the torrent's own,
    /// as `Clashes` finds it just before: the clash dialog answered (rule 7), per file (#1332).
    MoveAnswered {
        id: TorrentId,
        choice: Chose,
    },
    /// ⌘Z, held at the trash's gate once its first item is back, and the service killed then: the
    /// undo is cut short, and dropped with its torrent's entries (rule 9).
    UndoCutShort,
    /// Finder's Put Back, by hand: the newest item in the trash of the pack's file (`None`: its
    /// folder) goes back to its path, which is free, as the file (or folder) that went.
    PutBackByHand {
        pack: usize,
        file: Option<usize>,
    },
    /// Move to Folder… and Rename… of files (#358): each of `files` placed at its other path in the
    /// pack's folder, `S/<name>` or back at its name, as one Place; `choice` for whatever's at a new
    /// path that isn't the torrent's own, as the clash dialog answered it (rule 7).
    Place {
        id: TorrentId,
        files: Vec<usize>,
        choice: Option<Chose>,
    },
    /// The same Place, the service crashing at a point it writes ahead: before the torrent is taken out
    /// of librqbit (nothing moved: put back at the start), or once every file is in place and the old
    /// is gone (`once_moved`: finished at the start). Either way, its torrent's entries go (rule 9).
    PlaceCrashed {
        id: TorrentId,
        files: Vec<usize>,
        once_moved: bool,
    },
    /// A Move to Trash, the service crashing once every file is in the Trash, before they're looked at again: it's
    /// undone as one that ended (#1502).
    TrashCrashed {
        id: TorrentId,
        files: Vec<usize>,
    },
    /// A file of the person's written by hand at the file's other path in the pack's folder: a copy of
    /// the torrent's (`Valid`) or other bytes (`Other`).
    PutAside {
        pack: usize,
        file: usize,
        what: OnDisk,
    },
    /// The file at the file's path moved in Finder to its other path in the pack's folder (#358's
    /// reconciliation: a Place there then finds it by its note).
    MoveAside {
        pack: usize,
        file: usize,
    },
}

/// How many looks at the disk a tick makes of both torrents, at least.
const LOOKS: usize = 6;

impl Step {
    /// Changes files outside Phantom, and no more.
    fn by_hand(&self) -> bool {
        matches!(
            self,
            Step::DeleteFile { .. }
                | Step::PutBack { .. }
                | Step::Overwrite { .. }
                | Step::Put { .. }
                | Step::PutAway { .. }
                | Step::Relocate { .. }
                | Step::Edit { .. }
                | Step::DestinationGone { .. }
                | Step::DestinationBack { .. }
                | Step::EmptyTrash
                | Step::EmptyOne { .. }
                | Step::WriteMine { .. }
                | Step::WriteLitter { .. }
                | Step::PutBackByHand { .. }
                | Step::PutAside { .. }
                | Step::MoveAside { .. }
        )
    }

    /// Whether what its `n`th step leads to is never heard: a Kill is its last, at once after it.
    fn unheard(&self, n: usize) -> bool {
        matches!(self, Step::AtOnce(steps) if n + 1 < steps.len() && matches!(steps.last(), Some(Step::Kill)))
    }

    /// Whether what its `n`th step, a change by hand, has read of a file set Off lands only after the next, a
    /// Remove, which doesn't wait for it (rule 6 names the commands that do): it finds the torrent gone.
    fn reads_after(&self, n: usize) -> bool {
        matches!(self, Step::AtOnce(steps) if steps[n].by_hand()
            && matches!(steps.get(n + 1), Some(Step::Remove(_) | Step::Selection { delete: false, .. })))
    }

    /// Whether its `n`th step, a change by hand, leads to nothing till the next has come: a change by hand
    /// too, at once after it (#1097). The engine looks at the disk only once both are there.
    fn defers(&self, n: usize) -> bool {
        matches!(self, Step::AtOnce(steps) if steps[n].by_hand() && steps.get(n + 1).is_some_and(Step::by_hand))
    }

    /// Whether it ends in a command that waits, after a change by hand, for the read of a file set Off (rule 6)
    /// and for its let-go, but not for the check that may start.
    fn asks_behind_a_read(&self) -> bool {
        matches!(self, Step::AtOnce(steps) if matches!(&steps[..], [change, command] if change.by_hand()
            && matches!(command, Step::Resume(_) | Step::Check(_) | Step::Move(_) | Step::Delete(_) | Step::TrashFiles { .. }
                | Step::SetPriority { priority: Priority::Normal, .. })))
    }

    /// Which of a pack's files it changes by hand.
    fn file(&self) -> Option<(usize, usize)> {
        match self {
            Step::Edit { pack, file } | Step::PutBack { pack, file } | Step::DeleteFile { pack, file } => Some((*pack, *file)),
            _ => None,
        }
    }

    /// This step, as the first of `hows` says: ticked within it, the last result landing first, told of a drive, or
    /// several of them. A burst's, each as its own says.
    fn timed(self, hows: &[How]) -> Step {
        let How { tick, last_first, told } = hows.first().cloned().unwrap_or_default();
        match self {
            Step::Burst(steps) => {
                let hows = hows.iter().cloned().chain(std::iter::repeat(How::default()));
                Step::Burst(steps.into_iter().zip(hows).map(|(step, how)| step.timed(&[how])).collect())
            }
            // The service ends in it, or nothing is asked of the engine nor lands.
            Step::Kill | Step::UndoCutShort | Step::PlaceCrashed { .. } | Step::TrashCrashed { .. } | Step::Refuse(_) => self,
            mut step => {
                if let Some(at) = tick {
                    // Few results land in a step.
                    let at = if step.by_hand() { at } else { at % 3 };
                    step = Step::Ticked { at, step: Box::new(step) };
                }
                if last_first {
                    step = Step::LastFirst(Box::new(step));
                }
                match told {
                    Some((at, pack, unavailable)) => Step::Told { at, pack, unavailable, step: Box::new(step) },
                    None => step,
                }
            }
        }
    }
}

/// How a step comes ([`Step::timed`]): a tick within it, its last result landing first, and news of a drive.
#[derive(Debug, Clone, Default)]
struct How {
    tick: Option<usize>,
    last_first: bool,
    told: Option<(usize, usize, Option<Unavailable>)>,
}

/// What the drive watch may tell of a folder, whatever is there.
fn told() -> impl Strategy<Value = (usize, usize, Option<Unavailable>)> {
    let folder = || proto::platform::test_path("/told/of");
    let why = vec![
        Unavailable::FolderMissing { path: folder() },
        Unavailable::CantOpen { path: folder() },
        Unavailable::DriveNotConnected { name: "Disk".into() },
    ];
    (0..4usize, 0..PACKS, proptest::option::of(proptest::sample::select(why)))
}

#[derive(Debug, Clone)]
struct Model {
    /// How many files each pack has.
    count: [usize; PACKS],
    /// The second pack's .torrent calls it `./pack1/.`: the same folder.
    dotted: bool,
    disk: [[OnDisk; FILES]; PACKS],
    /// Each pack's destination is unavailable.
    unavailable: [bool; PACKS],
    torrents: BTreeMap<TorrentId, Torrent>,
    next_id: TorrentId,
    /// What the last step's command answers.
    answer: Answer,
    /// What Delete moved to the trash and is still there, each with a number of its own.
    in_trash: Vec<Trashed>,
    /// The next item's number.
    next_item: usize,
    /// What Undo undoes, oldest first: an entry of the engine's stack is the parts of one press
    /// (`Undo::press`), side by side.
    undo: Vec<Undo>,
    /// The last press given.
    presses: u64,
    /// What the trash refuses: a pack's file, or its folder (`None`).
    refusing: Option<(usize, Option<usize>)>,
    /// Checks are held at their gate.
    checks_held: bool,
    /// The trash is held at its gate; the Deletes waiting there, each of its own pack, in the order
    /// they came.
    held: bool,
    pending: Vec<Pending>,
    /// The torrents of the Deletes that waited, in the order they came, and of those an Undo
    /// aborted, in the order the Undos came: their answers come so.
    came: Vec<TorrentId>,
    aborts: Vec<TorrentId>,
    /// What the engine reads of files set Off it won't hear: it's killed next (`Step::AtOnce`).
    unheard: bool,
    /// A Remove comes at once after this step ([`Step::reads_after`]): no look comes before it, so no note keeps what
    /// was changed by hand.
    removed_next: bool,
    /// A change by hand within [`Step::AtOnce`] with another next: the engine reacts to neither till the
    /// last has come, so nothing follows from it yet.
    deferred: bool,
    /// After a `Step::Burst`, the model after each of its steps, which the engine is held to.
    trail: Vec<Model>,
    /// The files Delete moved to the Trash, by pack: none may come back at its path until it's
    /// written there by hand, or its torrent is added again.
    moved: BTreeSet<(usize, usize)>,
    /// Each pack's folder is on disk; holds `mine.txt`; holds `.DS_Store`.
    folder: [bool; PACKS],
    mine: [bool; PACKS],
    litter: [bool; PACKS],
    /// Each pack's destination is its other one, `elsewhere<pack>`: where its torrent moved, and
    /// where its files are, and where an add of it goes.
    elsewhere: [bool; PACKS],
    /// What's at each pack's file paths at its other place, and which file each is: the person's put
    /// there, what a Move left where it was, or a folder moved in Finder (rule 7, #517). A Move swaps
    /// them with `disk` and `inodes`.
    away: [[OnDisk; FILES]; PACKS],
    away_inodes: [[u32; FILES]; PACKS],
    /// Which of each pack's files are at their other path in its folder, `S/<name>` (#358), as its
    /// torrent placed them: `disk` is what's at that path, `aside` what's at the other, its name.
    /// Per pack, as the files stay where they are when its torrent leaves the list: one added afresh
    /// has none placed, an undo brings back the places it had.
    placed: [[bool; FILES]; PACKS],
    aside: [[OnDisk; FILES]; PACKS],
    aside_inodes: [[u32; FILES]; PACKS],
    /// Which file is at each path: a number of its own each, given as it's made.
    inodes: [[u32; FILES]; PACKS],
    /// How many times each file (by number) was written, by hand or by Phantom: what stands for its
    /// modified time (rule 10). A file's own, so it goes to the Trash and back with it.
    stamps: BTreeMap<u32, u32>,
    /// The numbers given, and which of them are files Phantom made.
    made: Made,
    /// What each item took, kept after it leaves the trash, by item.
    went: BTreeMap<usize, Went>,
    /// The number of each pack's folder (`Made`'s), given as it's made: one put back from the trash
    /// is the one that went (`folder_back`, during the step).
    folder_ids: [u32; PACKS],
    folder_back: [bool; PACKS],
    /// The items a Move's Use Existing took to the Trash from the place it left: Finder's Put Back
    /// would put them there, which the model's one place per pack in `disk` can't follow.
    left_place: BTreeSet<usize>,
    /// The files put back from the Trash during the step under way, by pack and index: each is the file
    /// that went, not one made (an undo's, or a rollback's that the Trash's gate opening or a stop
    /// lets finish); and those a Move put at the new place, carried or used as they are.
    put_back: BTreeSet<(usize, usize)>,
    /// The note the torrent had of each file a Move to Trash took, by item: its undo notes it again,
    /// put back as the file it was (#374).
    trashed_notes: BTreeMap<usize, Note>,
}

/// An item in the trash: the pack's folder whole, or one of its files, with what each of its files
/// was on disk, and whether Finder's litter went with the folder.
#[derive(Debug, Clone)]
struct Trashed {
    n: usize,
    pack: usize,
    item: Item,
    files: Vec<(usize, OnDisk)>,
    litter: bool,
}

/// What an item took: which files (by number, `Model::inodes`) and, a folder item, which folder. An
/// undo knows the item at its path again by them (rule 9's "already at its path").
#[derive(Debug, Clone)]
struct Went {
    pack: usize,
    item: Item,
    files: Vec<(usize, u32)>,
    folder: u32,
}

/// What an undo did with an item (ADR 0015, rule 9).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Did {
    PutBack,
    LeftAlone,
    /// A folder item merged into the folder at its path, file by file: whether any moved.
    Merged(bool),
    Stays,
}

/// What undoes a Remove or a Delete: the torrent `id` as it comes back, after the items numbered
/// `items` go back from the trash. `in_list`: a failed Delete, whose torrent is still listed.
/// `running`: the step of a Delete waiting at the gate, in its place on the stack since its command
/// came (#190), and only that: what undoes it is known once it ends.
#[derive(Debug, Clone)]
struct Undo {
    /// The press it's of: the parts of a selection's have the same one (none yet: 0).
    press: u64,
    running: bool,
    id: TorrentId,
    delete: bool,
    back: Torrent,
    items: Vec<usize>,
    in_list: bool,
    /// A Move to Trash: each file it was asked for, with the priority it had and the number of the item
    /// that moved it (none: it wasn't moved). The torrent never left the list, so `back` isn't used.
    files: Option<Vec<(usize, Priority, Option<usize>)>>,
    /// A Place (#358): the files it placed, and where each is once placed (`true`: its other path).
    /// Its undo places those not back yet back, from where they are, asking nothing: refused if
    /// something is at an old path.
    place: Option<(Vec<usize>, [bool; FILES])>,
    /// A priority change (#1032): the file it set, and the priority it had. Its undo sets it back, as the
    /// command does: refused when it would have it downloaded over the person's file at its path.
    priority: Option<(usize, Priority)>,
}

/// What a pack's Deletes are doing or left of it, as the engine's record keeps it (`RecordPhase`, #528):
/// one state, with what each kept for Undo.
#[derive(Debug, Clone, Default)]
enum Deletion {
    /// Nothing of it in the trash.
    #[default]
    Whole,
    /// A Delete under way (one waiting at the trash's gate refuses every command), `again` after one that
    /// failed partway.
    Under { again: bool, stash: Option<Stash>, trashed: Vec<usize> },
    /// Delete moved some of its files to the Trash but not all: an error, stopped, until it's deleted
    /// again or removed; resuming, checking and priorities are refused. Kept across the drive going and
    /// coming back, and restarts.
    Failed { stash: Option<Stash>, trashed: Vec<usize> },
}

impl Deletion {
    /// What its first Delete kept for Undo.
    fn stash(&self) -> Option<Stash> {
        match self {
            Deletion::Whole => None,
            Deletion::Under { stash, .. } | Deletion::Failed { stash, .. } => *stash,
        }
    }

    /// The numbers of the items its Deletes moved to the trash.
    fn trashed(&self) -> &[usize] {
        match self {
            Deletion::Whole => &[],
            Deletion::Under { trashed, .. } | Deletion::Failed { trashed, .. } => trashed,
        }
    }

    /// A Delete begins, `stash` kept for Undo unless one before it kept one.
    fn begin(&self, stash: Stash) -> Self {
        let again = matches!(self, Deletion::Failed { .. });
        Deletion::Under { again, stash: self.stash().or(Some(stash)), trashed: self.trashed().to_vec() }
    }

    /// The Delete under way is over, `failed` if it moved some: partly deleted, if it or one before it
    /// moved some; else whole.
    fn ended(&self, failed: bool) -> Self {
        match self {
            Deletion::Under { again, stash, trashed } if failed || *again => Deletion::Failed { stash: *stash, trashed: trashed.clone() },
            Deletion::Under { .. } | Deletion::Whole => Deletion::Whole,
            Deletion::Failed { .. } => self.clone(),
        }
    }
}

/// A Delete waiting at the trash's gate: torrent `id` of `pack`, what it plans, how far it got.
#[derive(Debug, Clone)]
struct Pending {
    id: TorrentId,
    pack: usize,
    items: Vec<Item>,
    done: usize,
    kept: Vec<Item>,
    /// It moved something.
    moved: bool,
    /// An Undo took its step while it waited (#190): once the gate opens it stops after the item in
    /// flight, and what it moved goes back. A Move to Trash's goes on to its end first (ADR 0015).
    aborted: bool,
    /// A Move to Trash's, not a Delete's.
    trash: Option<TrashRun>,
}

/// A Move to Trash under way: each file asked for with the priority it had, those still to go, what
/// went (by item number, and each file's), and how many the trash refused.
#[derive(Debug, Clone)]
struct TrashRun {
    /// The files as asked, which clients see Off while it runs.
    asked: Vec<usize>,
    previous: Vec<(usize, Priority)>,
    left: Vec<usize>,
    items: Vec<usize>,
    moved_as: BTreeMap<usize, usize>,
    kept: usize,
    /// The torrent's files set Off before it, those it takes too, read before it started (it waits for those
    /// reads) and found to take the torrent out: each with the file read (inode, writes). Such a read stands
    /// while the file stays at its path as read; none is made while it runs (rule 6).
    read: Vec<(usize, u32, u32)>,
}

/// The pack torrent `id` is.
fn p_of(torrents: &BTreeMap<TorrentId, Torrent>, id: TorrentId) -> &Pack {
    match torrents.get(&id) {
        Some(Torrent::Pack(p)) => p,
        _ => unreachable!("a pack's torrent"),
    }
}

/// What Delete trashes of a pack: its folder whole, or a file of it, or a file's stub in Phantom's
/// folder (rule 6: the torrent's own, which the model keeps no bytes of and the trash's view skips).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Item {
    Folder,
    File(usize),
    Stub(usize),
}

#[derive(Debug, Clone, PartialEq)]
enum Answer {
    None,
    Ok,
    Err,
    /// Refused as its torrent is being put back (#468).
    PutBack,
    Added(Added),
    /// Not answered yet: a Delete waiting at the trash's gate, or an Undo aborting one.
    Pending,
    /// A selection's: whether each torrent did as asked.
    Each(Vec<(TorrentId, bool)>),
    /// The gate opened: the answers of the Deletes that waited, and of the Undos that aborted them,
    /// each in the order they came.
    Released {
        deletes: Vec<Answer>,
        undos: Vec<Answer>,
    },
}

#[derive(Debug, Clone)]
enum Torrent {
    Magnet,
    Pack(Pack),
}

#[derive(Debug, Clone)]
struct Pack {
    pack: usize,
    /// Wanted running, rather than stopped: set by the add, Pause and Resume only.
    running: bool,
    off: [bool; FILES],
    /// The files it gets set High or Low (#10): the others are Normal. Nothing but their order hangs on it.
    ranks: BTreeMap<usize, Rank>,
    /// Whether librqbit has the file: what its last check found.
    have: [Held; FILES],
    /// The files found missing; it's Missing files while there are any.
    missing: BTreeSet<usize>,
    /// Files whose bytes can't be read now (their destination went while they were missing, or a
    /// restart came while it was away): shown with none counted, though librqbit's `have` is what it
    /// was (#366).
    uncounted: BTreeSet<usize>,
    /// Its destination is unavailable: it's Destination unavailable, and `running` says whether it runs
    /// again once it's back.
    unavailable: bool,
    /// What its Deletes are doing or left of it, as its record keeps it: one state (#528).
    deletion: Deletion,
    /// A check is under way, held at its gate.
    checking: bool,
    /// Its check was cancelled: it's Unchecked until it's checked again.
    unchecked: bool,
    /// Where its check under way comes from, which a Cancel check puts back (rule 5).
    was: Was,
    /// The file librqbit has open of each (`Model::inodes`): one that's no longer at its path was replaced
    /// by hand, and a Move to Trash lets go of it (#268).
    open: [Option<u32>; FILES],
    /// Added to librqbit in this step, which opens its files afresh.
    reopens: bool,
    /// Out of librqbit since a restart, a Move or its destination going (one partly deleted stays in
    /// it), or while its files don't match (#646), until it's checked or added again: a file at its path that isn't the one noted (replaced by
    /// hand since) shows none of what was had of it until a check reads it (the engine's
    /// `Torrent::replaced`, ADR 0014: nothing records which files were missing). Back with files
    /// missing, it stays out (#716). So does one whose destination is away (`unavailable`), partly
    /// deleted too, even if the file is deleted while it's away, as nothing looks at its path then (#694, #707, #724).
    out: bool,
    /// The files Phantom let librqbit write as it let it run (#374), made then if they weren't there:
    /// one gone from its path since went. None until it runs after it was added (again).
    granted: [bool; FILES],
    /// Phantom's note of each file (#374): which file at its path is the torrent's. One noted that's
    /// gone is missing, whatever was had of it (#385); one at its path that isn't the one noted makes
    /// an add back with saved pieces check in full (#393).
    noted: [Note; FILES],
    /// Its destination went while it was checked: nothing is known of what it had while it's away, so
    /// only a note tells a file it had once it's back. Not after a cancelled check: what librqbit last
    /// said it had stays, and a file of it that went is Missing files once it's back (#688).
    had_unknown: bool,
    /// What librqbit saved of its pieces is dropped (a destination back with files missing or not its own:
    /// ADR 0014, the rest is checked in full whatever makes it run again): once it's added again it's
    /// checked in full, until a check has.
    unsaved: bool,
    /// The files replaced by hand at their paths as its destination went (there, not the one noted): the
    /// last look that reached them, which the engine's `Torrent::replaced` keeps while it's away. One
    /// deleted before it went isn't among them (#734), one deleted since still is (#707).
    went_replaced: [bool; FILES],
    /// The files at their paths that aren't its own (#374): the last check read other bytes in each, or a
    /// piece of none and no note names it (ADR 0015, rule 2). Its files don't match while there are any;
    /// nothing writes into them.
    dont_match: BTreeSet<usize>,
    /// The check due or under way is the person's, by Check or by Resume: one it finds gone that a
    /// note names is got from nothing. Any other keeps the note, and the file is Missing files: a file
    /// that went is a surprise (#757, #688's decision, ADR 0014).
    asked: bool,
    /// Its files set Off whose torrent's file is a stub in Phantom's folder (rule 6): the file at its own
    /// path isn't the torrent's (gone, never there, or read and found another's). A check reads the stub,
    /// and nothing is ever written at its own path.
    stubbed: [bool; FILES],
    /// What each stub holds: the pieces of the person's file that still hashed as it was stubbed,
    /// copied in (the model's files share no piece, so nothing else is ever written into one).
    stub: [Held; FILES],
    /// What the last poll of this run had of each file (the engine's `Polled::file_progress`): none is made while it's
    /// checked or its destination is away ([`Pack::counts_as_polled`]).
    polled: Option<[Held; FILES]>,
    /// What its record says it had of each file, where its looks count none of it: missing files as its destination
    /// came back, with no poll since the start.
    recorded: Option<[Held; FILES]>,
    /// What the last check of each file found at its path, this run (rule 2, #974).
    last_read: [LastRead; FILES],
    /// The files its record places at their other path (#358).
    placed: [bool; FILES],
}

/// A file as the last check of it read it, for Resume at Files don't match (rule 2).
#[derive(Debug, Clone, Copy, PartialEq)]
enum LastRead {
    /// Not read since the service started.
    Never,
    /// Nothing there, or an empty file Phantom has given its length since: whatever is there now differs.
    Nothing,
    /// Just read: the file there once the step settles.
    Now,
    /// This file (`Model::inodes`), with its stamp then (`Model::stamps`).
    Of(u32, u32),
}

/// Where a check comes from (rule 5, written out, not `lifecycle::check_from`): the person's Check or
/// Resume keeps what it was; every check Phantom starts itself, or librqbit does, is from Unchecked.
#[derive(Debug, Clone, Default, PartialEq)]
enum Was {
    #[default]
    Unchecked,
    /// Ready: a Cancel check adds it back with the pieces it had.
    Ready,
    /// Missing files, or files that don't match: those again.
    Stopped { missing: BTreeSet<usize>, dont_match: BTreeSet<usize> },
}

/// Phantom's note of a file, as the model has it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Note {
    None,
    /// A check just read the file at its path: noted as the one there once the step settles.
    Read,
    /// This file (`Model::inodes`), with its stamp as its note last kept it (`Model::stamps`): which
    /// file, and when it last changed (rule 10).
    Of(u32, u32),
}

impl Note {
    /// Whether it names file `inode`, whatever its stamp.
    fn names(self, inode: u32) -> bool {
        matches!(self, Note::Of(i, _) if i == inode)
    }
}

/// The numbers given to the files and folders at the packs' paths (`Model::inodes`,
/// `Model::folder_ids`), each its own.
#[derive(Debug, Clone, Default)]
struct Made {
    last: u32,
}

impl Made {
    /// A number for a file Phantom makes.
    fn one(&mut self) -> u32 {
        self.other()
    }

    /// A number for any other file: put there by hand, or librqbit's.
    fn other(&mut self) -> u32 {
        self.last += 1;
        self.last
    }
}

/// A pack as its first Delete found it, which its Undo brings back.
#[derive(Debug, Clone, Copy)]
struct Stash {
    /// What librqbit had of each file.
    have: [Held; FILES],
    /// Its files as they were.
    kept: [OnDisk; FILES],
    /// A check was under way: librqbit saved nothing of what it found, so the Undo checks it in
    /// full (#195).
    checking: bool,
}

/// What the model knows of a pack, as [`counting::counted`] decides from it.
struct Facts {
    halted: bool,
    check: counting::Check,
    librqbit: counting::Held,
    files: Vec<counting::File>,
}

impl Pack {
    /// Its Delete is under way: one waiting at the trash's gate refuses every command.
    fn deleting(&self) -> bool {
        matches!(self.deletion, Deletion::Under { .. })
    }

    /// Delete moved some of its files to the Trash but not all ([`Deletion::Failed`]), tried again or not.
    fn delete_failed(&self) -> bool {
        matches!(self.deletion, Deletion::Failed { .. } | Deletion::Under { again: true, .. })
    }

    /// What it knows of the pack, for [`counting`] to decide what's shown had: its own facts, worked
    /// out as the model does, never what's counted.
    fn counting(&self, disk: &[OnDisk; FILES], inodes: &[u32; FILES]) -> Facts {
        // Halted, it shows no number (ADR 0015, rule 3); nor while nothing is known of what it has.
        let halted = self.unchecked || self.status().halted().is_some();
        let check = match self.status() {
            Status::Checking => counting::Check::UnderWay { checked: 0 },
            _ => counting::Check::Done,
        };
        // Out of librqbit since a restart or a Move.
        let librqbit = if self.out { counting::Held::Out } else { counting::Held::Holds };
        // One whose files don't match: a file not its own.
        let theirs = |f: usize| matches!(self.status(), Status::FilesDontMatch) && self.dont_match.contains(&f);
        // The file at its path isn't the one noted. Away, nothing looks at its paths: those replaced as
        // it went stay so, deleted since or not (#707, #734). While its Delete waits, it's listed as it
        // was (#706). Only those it gets are size-checked, as the engine's (`Torrent::replaced`).
        let differs = |f: usize| {
            !self.off[f]
                && match self.unavailable {
                    true => self.went_replaced[f],
                    false => (disk[f] != OnDisk::Absent || self.deleting()) && matches!(self.noted[f], Note::Of(i, _) if i != inodes[f]),
                }
        };
        let files = (0..FILES)
            .map(|f| counting::File {
                size: FULL,
                had: match self.have[f] {
                    Held::No => 0,
                    Held::Half => FULL / 2,
                    Held::Whole => FULL,
                },
                wanted: self.priority(f),
                at: match () {
                    () if self.missing.contains(&f) => counting::At::Missing,
                    () if theirs(f) => counting::At::NotItsOwn,
                    () if self.uncounted.contains(&f) => counting::At::Unreadable,
                    // One let go of has none of it had already (`lets_go`).
                    () => counting::At::Present,
                },
                note: if differs(f) { counting::Note::Differs } else { counting::Note::Same },
            })
            .collect();
        Facts { halted, check, librqbit, files }
    }

    /// File `f`'s priority.
    fn priority(&self, f: usize) -> Priority {
        match (self.off[f], self.ranks.get(&f)) {
            (true, _) => Priority::Off,
            (false, Some(Rank::High)) => Priority::High,
            (false, None) => Priority::Normal,
            (false, Some(Rank::Low)) => Priority::Low,
        }
    }

    fn set_priority(&mut self, f: usize, priority: Priority) {
        self.off[f] = !priority.gets();
        self.ranks.remove(&f);
        match priority {
            Priority::High => drop(self.ranks.insert(f, Rank::High)),
            Priority::Low => drop(self.ranks.insert(f, Rank::Low)),
            Priority::Normal | Priority::Off => {}
        }
    }

    /// File `f` is let go of (rule 6): librqbit's handle is closed, none of its pieces are had, and its
    /// note goes. The torrent is added back ([`Model::let_go_off_and_gone`]).
    fn lets_go(&mut self, f: usize) {
        self.have[f] = Held::No;
        self.open[f] = None;
        self.granted[f] = false;
        self.noted[f] = Note::None;
    }

    /// Its file `f`'s stub goes (rule 6: set Normal again, or put back by an undo): the file is its file
    /// at its own path again, with no note (the stub's goes with it). Whether it was stubbed.
    fn unstub(&mut self, f: usize) -> bool {
        let was = std::mem::take(&mut self.stubbed[f]);
        if was {
            // What was had of it was the stub's.
            (self.stub[f], self.have[f]) = (Held::No, Held::No);
            self.noted[f] = Note::None;
        }
        was
    }

    /// What the last poll had counts again, a file's whose stub went while its destination was away too: gone from its
    /// path, that file is Missing files, though the torrent never had it there. The engine stays so, by decision (#1532).
    fn counts_as_polled(&mut self, polled: [Held; FILES]) {
        self.have = polled;
        // Not of a check cut short: it's still checked in full.
        self.unsaved |= std::mem::take(&mut self.had_unknown);
    }

    /// A start, and the first look once its destination is back, go by its record.
    fn counts_as_recorded(&mut self) {
        if let Some(recorded) = self.recorded.take() {
            self.have = recorded;
        }
    }

    fn complete(&self) -> bool {
        (0..FILES).all(|f| self.off[f] || self.have[f] == Held::Whole)
    }

    /// Rule 2 (#974), written out (not a call to `Found::changed_to_full_size`): a file not its own, or
    /// missing, is at its path at its full size, and isn't as the last check read it: Resume checks it
    /// instead of asking.
    fn resume_checks(&self, disk: &[OnDisk; FILES], inodes: &[u32; FILES], stamps: &BTreeMap<u32, u32>) -> bool {
        (0..FILES).any(|f| {
            (self.dont_match.contains(&f) || self.missing.contains(&f))
                && !self.off[f]
                && !matches!(disk[f], OnDisk::Absent | OnDisk::Empty)
                && match self.last_read[f] {
                    LastRead::Never | LastRead::Now => false,
                    LastRead::Nothing => true,
                    LastRead::Of(i, then) => i != inodes[f] || then != stamp(stamps, i),
                }
        })
    }

    /// What it still needs on its disk: while it's wanted running and its destination can be
    /// reached and no Delete under way or failed, the files it gets (not those Off) that take no space there yet, whatever it has
    /// of them; `None` when that's nothing. Checks don't change it.
    fn needs(&self, disk: &[OnDisk; FILES]) -> Option<u64> {
        let getting = (0..FILES).filter(|&f| !self.off[f]);
        let left = getting.filter(|&f| matches!(disk[f], OnDisk::Absent | OnDisk::Sparse | OnDisk::Empty)).count() as u64 * FULL;
        (self.running && !self.unavailable && !self.deleting() && !self.delete_failed() && left > 0).then_some(left)
    }

    /// Its status, but while its Delete waits, when it isn't listed (one aborted is, as it was).
    fn status(&self) -> Status {
        if self.unavailable {
            return Status::DestinationUnavailable { reason: folder_missing(self.pack) };
        }
        if self.delete_failed() {
            return Status::Error { failure: proto::TorrentFailure::Librqbit { detail: String::new() } };
        }
        if self.checking {
            return Status::Checking;
        }
        if self.unchecked {
            return Status::Unchecked;
        }
        // Not one Unchecked, which says nothing of its files: Missing files, if any are gone.
        if !self.dont_match.is_empty() && !self.unchecked {
            return Status::FilesDontMatch;
        }
        match (self.missing.is_empty(), self.running, self.complete()) {
            (false, ..) => Status::MissingFiles,
            (true, true, true) => Status::Seeding,
            (true, true, false) => Status::Downloading,
            (true, false, true) => Status::Done { reached: None },
            (true, false, false) => Status::Paused,
        }
    }

    /// Taken out of librqbit and added again: it checks them all, making nothing (#374), once the checks' gate is open, `held` or not.
    /// Nothing is read in the Trash (ADR 0014).
    fn check(&mut self, disk: &mut [OnDisk; FILES], folder: &mut bool, inodes: &[u32; FILES], held: bool) {
        let _ = folder;
        // Added again: every file closed until it's let run, and one it gets that isn't there is got
        // from nothing (#374).
        self.granted = [false; FILES];
        self.recorded = None;
        self.unsaved = false;
        // Phantom's own, unless the person's Check or Resume says otherwise (`asked_from`).
        self.was = Was::Unchecked;
        self.dont_match.clear();
        self.reopens = true;
        self.out = false;
        self.unchecked = false;
        self.uncounted.extend(std::mem::take(&mut self.missing));
        if held {
            self.checking = true;
            return;
        }
        self.checked(disk, inodes);
    }

    /// A check ends: what librqbit has is what's on disk, and the gate judges whose each file is:
    /// one put at a missing file's path too, whether a restart came between or not.
    fn checked(&mut self, disk: &[OnDisk; FILES], inodes: &[u32; FILES]) {
        self.checking = false;
        let asked = std::mem::take(&mut self.asked);
        self.uncounted.clear();
        self.have = read(disk);
        // A stubbed file's torrent's file is its stub: what it holds is had.
        (0..FILES).filter(|&f| self.stubbed[f]).for_each(|f| self.have[f] = self.stub[f]);
        self.judge(disk, inodes, asked);
    }

    /// What a check that reads `disk` makes of each file at its path, by rule 2 of ADR 0015 written out
    /// (not a call to `gate::judged`): one with other bytes is the person's; else it's the torrent's if
    /// its note names it, a piece of it matches, or it's empty (zeros alone make none a file's own). Each
    /// the torrent's is noted as read; one it gets that isn't stops it, and nothing names it. One set
    /// Off is judged as any and loses its note if it isn't the torrent's. One gone keeps its note, but by
    /// the person's check (`asked`): it's Missing files (#757, #688). One set Off and gone loses it by any
    /// check (rule 6).
    fn judge(&mut self, disk: &[OnDisk; FILES], inodes: &[u32; FILES], asked: bool) {
        let noted = self.noted;
        self.dont_match.clear();
        for f in 0..FILES {
            self.last_read[f] = if disk[f] == OnDisk::Absent { LastRead::Nothing } else { LastRead::Now };
            // The check reads its stub, Phantom's own: its note, if any, stays.
            if self.stubbed[f] {
                continue;
            }
            if disk[f] == OnDisk::Absent {
                if self.off[f] || asked {
                    self.noted[f] = Note::None;
                }
                continue;
            }
            let (matches, other, empty) = disk[f].read();
            // A read earlier in the step (`Note::Read`) names the file at its path, as the note it becomes.
            let named = noted[f] == Note::Read || noted[f].names(inodes[f]);
            let own = !other && (named || matches || empty);
            self.noted[f] = if own { Note::Read } else { Note::None };
            if !own && !self.off[f] {
                self.dont_match.insert(f);
                // The person's: none of it is had, and what was had of it is let go of, which takes the
                // torrent out of librqbit till it's Ready again (rule 3, #1070).
                if self.have[f].any() {
                    self.have[f] = Held::No;
                    (self.out, self.reopens) = (true, false);
                }
            }
        }
    }

    /// The files at their paths that no note names: a Delete or a Move leaves them where they are
    /// (rule 8, `gate::takes`): the person's, or not read by a check yet.
    fn leaves(&self, disk: &[OnDisk; FILES], inodes: &[u32; FILES]) -> BTreeSet<usize> {
        let noted = |f: usize| matches!(self.noted[f], Note::Read) || self.noted[f].names(inodes[f]);
        (0..FILES).filter(|&f| disk[f] != OnDisk::Absent && !noted(f)).collect()
    }

    /// Whether a file it gets is at its path that isn't the one noted (`inodes`): a Ready torrent's
    /// cancelled check adds it back with the pieces it had, but checks it in full instead for such a
    /// file (#393). An edit in place has only its pieces checked again ([`Pack::recheck`]). One a check
    /// read during this step (`Note::Read`) is the one there. Wherever a torrent is added back with the
    /// pieces librqbit saved but at a start (`actor::add_to_librqbit`'s `notes::differs`).
    fn replaced(&self, disk: &[OnDisk; FILES], inodes: &[u32; FILES]) -> bool {
        (0..FILES)
            .any(|f| !self.off[f] && disk[f] != OnDisk::Absent && !matches!(self.noted[f], Note::Read) && !self.noted[f].names(inodes[f]))
    }

    /// Rules 5 and 10 written out (not a call to `notes::edited`): the files at their paths that are the
    /// file noted, written since its note last kept it (its stamp): edited in place.
    fn edited(&self, disk: &[OnDisk; FILES], inodes: &[u32; FILES], stamps: &BTreeMap<u32, u32>) -> Vec<usize> {
        (0..FILES)
            .filter(|&f| {
                disk[f] != OnDisk::Absent && matches!(self.noted[f], Note::Of(i, kept) if i == inodes[f] && kept != stamp(stamps, i))
            })
            .collect()
    }

    /// Added back with the pieces librqbit saved, but at a start, each file edited in place has only its
    /// pieces checked again (rules 5 and 10): librqbit has of it what hashes now, and it's judged as a
    /// check's end judges a file its note names (rule 2): its own unless it holds other bytes, noted as
    /// read; else no note, and one it gets stops it.
    fn recheck(&mut self, disk: &[OnDisk; FILES], inodes: &[u32; FILES], stamps: &BTreeMap<u32, u32>) {
        for f in self.edited(disk, inodes, stamps) {
            self.last_read[f] = LastRead::Now;
            self.have[f] = disk[f].held();
            let (_, other, _) = disk[f].read();
            self.noted[f] = if other { Note::None } else { Note::Read };
            if other && !self.off[f] {
                self.dont_match.insert(f);
                self.have[f] = Held::No;
            }
        }
        // One set Off and not as noted is read too (rule 6, #942): what hashes of it is had.
        for f in (0..FILES).filter(|&f| self.off[f] && !self.stubbed[f]) {
            if let OffFile::Read { .. } = off_file(self.noted[f], disk[f], inodes[f], stamps) {
                self.have[f] = disk[f].held();
            }
        }
    }

    /// [`Pack::differs_at_start`] for a torrent added back with the pieces librqbit saved, but at a start
    /// (`notes::back_checks`): a file edited in place doesn't make it a Check, as only its pieces are
    /// checked again ([`Pack::recheck`]).
    fn differs_back(&self, disk: &[OnDisk; FILES], inodes: &[u32; FILES]) -> bool {
        (0..FILES).any(|f| {
            (disk[f] == OnDisk::Absent && self.off[f] && matches!(self.noted[f], Note::Of(..)))
                || disk[f] != OnDisk::Absent
                    && match self.noted[f] {
                        Note::None => !self.off[f],
                        Note::Read => false,
                        Note::Of(i, _) => i != inodes[f],
                    }
        })
    }

    /// Rule 10 written out (not a call to `notes::start_checks`): a file at its path that its note doesn't
    /// keep as it is (another file, or the same one written since: its stamp), set Off or not, or one
    /// it gets with no note, makes a start a Check; so does one set Off and noted that's gone (deleted
    /// while Phantom was off, or before its let-go, rule 6). Reads no bytes.
    fn differs_at_start(&self, disk: &[OnDisk; FILES], inodes: &[u32; FILES], stamps: &BTreeMap<u32, u32>) -> bool {
        // A stubbed file's own path isn't the torrent's: its stub is, as kept, unless what it held is gone
        // (a Remove deleted it).
        (0..FILES).any(|f| self.stubbed[f] && self.have[f] > self.stub[f])
            || (0..FILES).filter(|&f| !self.stubbed[f]).any(|f| {
                (disk[f] == OnDisk::Absent && self.off[f] && matches!(self.noted[f], Note::Of(..)))
                    || disk[f] != OnDisk::Absent
                        && match self.noted[f] {
                            Note::None => !self.off[f],
                            Note::Read => false,
                            Note::Of(i, kept) => i != inodes[f] || kept != stamp(stamps, i),
                        }
            })
    }

    /// Back from away with its pieces and nothing differing from its notes: added again with them, so
    /// it isn't checked, and what it had counts again.
    fn resumes(&mut self) {
        self.granted = [false; FILES];
        self.reopens = true;
        self.out = false;
        self.uncounted.clear();
    }

    /// Where the person's Check or Resume of it now comes from (rule 5).
    fn asked_from(&self) -> Was {
        match () {
            () if self.unchecked => Was::Unchecked,
            () if self.missing.is_empty() && self.dont_match.is_empty() => Was::Ready,
            () => Was::Stopped { missing: self.missing.clone(), dont_match: self.dont_match.clone() },
        }
    }

    /// Cancel check: a check under way ends, its work lost, and it's as it was before (rule 5): Unchecked
    /// from a check Phantom started; Ready with the pieces it had, added back with them (a file at its path
    /// that isn't the one noted makes that a check in full, #393; one edited in place has its pieces
    /// checked again, #910); or missing the same files, or with the same files not its own, out of
    /// librqbit with nothing saved (#897).
    fn cancel(&mut self, disk: &mut [OnDisk; FILES], folder: &mut bool, inodes: &[u32; FILES], stamps: &BTreeMap<u32, u32>, held: bool) {
        self.asked = false;
        if !std::mem::take(&mut self.checking) {
            return;
        }
        match std::mem::take(&mut self.was) {
            Was::Ready if self.replaced(disk, inodes) => self.check(disk, folder, inodes, held),
            Was::Ready => {
                self.uncounted.clear();
                self.recheck(disk, inodes, stamps);
            }
            // The check's add dropped what librqbit had saved of its pieces, and nothing puts it back:
            // once it's added again it's checked in full (#897).
            Was::Stopped { mut missing, dont_match } => {
                // One set Off meanwhile isn't missing (rule 6).
                missing.retain(|&f| !self.off[f]);
                self.missing = missing;
                self.dont_match = dont_match;
                // A file set Normal from its stub counts what the last poll had of the stub, as at a quit (#1532).
                if let Some(polled) = self.polled {
                    self.counts_as_polled(polled);
                }
                self.out = true;
                self.unsaved = true;
            }
            Was::Unchecked => self.unchecked = true,
        }
    }

    /// Let run, Phantom grants every file it gets, making each that isn't there, empty, never one set
    /// Off (#67, #158, #374): which it made.
    fn make_absent(&mut self, disk: &mut [OnDisk; FILES], folder: &mut bool) -> Vec<usize> {
        let mut made = Vec::new();
        for (f, on_disk) in disk.iter_mut().enumerate().filter(|(f, _)| !self.off[*f]) {
            self.granted[f] = true;
            // An empty file the torrent got is given its length as librqbit's check ends (it's still the
            // file noted): it takes no space yet, as one made.
            if *on_disk == OnDisk::Empty {
                *on_disk = OnDisk::Sparse;
            }
            if *on_disk == OnDisk::Absent {
                *on_disk = OnDisk::Sparse;
                // Made with its folders, if a Move to Trash took them (#212).
                *folder = true;
                made.push(f);
            }
        }
        made
    }

    /// Its grant, which finds a file replaced by hand isn't the one its check read: it's checked
    /// again (#374, #438). The grant goes file by file (`Slots::grant`), so each file it gets that
    /// nothing is at is made first, empty, at its path (#720): nothing was there as it was added, or the
    /// person's was, gone since (#983).
    fn regrant(
        &mut self,
        disk: &mut [OnDisk; FILES],
        folder: &mut bool,
        inodes: &mut [u32; FILES],
        stamps: &BTreeMap<u32, u32>,
        made: &mut Made,
        held: bool,
    ) {
        for f in 0..FILES {
            // An empty file it gets is opened for librqbit to write, which gives it its length: it takes no
            // space yet, as one made. It's the torrent's to download into (rule 2): with no note naming it,
            // the grant adopts it, noted Made at its length (`Slots::grant`, #1273); a note naming it has
            // the same stamp, as nothing wrote it since. Only the file librqbit has open: one put there since
            // isn't the file its check read, which the grant refuses, and the check reads it first (#1343).
            if !self.off[f] && disk[f] == OnDisk::Empty && self.open[f] == Some(inodes[f]) {
                disk[f] = OnDisk::Sparse;
                self.open[f] = Some(inodes[f]);
                self.noted[f] = Note::Of(inodes[f], stamp(stamps, inodes[f]));
            }
            // Nor one a note names: gone, it's Missing files (#757).
            if self.off[f] || disk[f] != OnDisk::Absent || self.noted[f] != Note::None {
                continue;
            }
            disk[f] = OnDisk::Sparse;
            *folder = true;
            inodes[f] = made.one();
            // Open, so `open_files` keeps its number: the file the note names (rule 1).
            self.open[f] = Some(inodes[f]);
            self.noted[f] = Note::Of(inodes[f], 0);
        }
        self.check(disk, folder, inodes, held);
    }

    /// Whether it's let run: its files are granted.
    fn runs(&self) -> bool {
        matches!(self.status(), Status::Seeding | Status::Downloading) && !self.deleting() && !self.delete_failed()
    }

    /// Whether it's let run with a file it gets edited in place while it was stopped: it's taken out and added back as any
    /// is (`reopen`) before anything is written, so that file's pieces are checked again, or all of it beside a file
    /// replaced by hand (rule 10, #1501, #1929).
    fn reads_first(&self, disk: &[OnDisk; FILES], inodes: &[u32; FILES], stamps: &BTreeMap<u32, u32>) -> bool {
        self.runs() && !self.out && self.edited(disk, inodes, stamps).iter().any(|&f| !self.off[f])
    }

    /// Whether a Move of it is refused: while it's Unchecked (rule 5). A file missing, or the
    /// person's, never refuses it (rule 7). Nothing moves.
    fn refuses_a_move(&self, _disk: &[OnDisk; FILES]) -> bool {
        self.unchecked || (self.checking && self.was == Was::Unchecked)
    }

    /// Whether a file set Off that it had is gone: let go of before anything is granted (the gate's `Start`).
    fn off_gone(&self, disk: &[OnDisk; FILES]) -> bool {
        (0..FILES).any(|f| self.off[f] && !self.stubbed[f] && self.have[f].any() && disk[f] == OnDisk::Absent)
    }

    /// Whether file `f`, which it gets, is gone: had or noted, and not at its path.
    fn gone(&self, disk: &[OnDisk; FILES], f: usize) -> bool {
        !self.off[f] && disk[f] == OnDisk::Absent && (self.have[f].any() || self.noted[f] != Note::None)
    }

    /// The engine's size check: a file it gets that's gone makes it Missing files; once a file is at
    /// every missing one's path it's checked, and the gate judges whose each is.
    fn size_check(
        &mut self,
        disk: &mut [OnDisk; FILES],
        folder: &mut bool,
        inodes: &mut [u32; FILES],
        stamps: &BTreeMap<u32, u32>,
        made: &mut Made,
        held: bool,
    ) {
        // Nothing is known of its files while they're checked, or until they are.
        if self.checking || self.unchecked {
            return;
        }
        // Those not its own stay so while they're there (#374); one gone, or set Off, is judged as any.
        let off = self.off;
        let stopped = !self.dont_match.is_empty();
        self.dont_match.retain(|&f| !off[f] && disk[f] != OnDisk::Absent);
        // The last one gone or set Off, it's Ready in librqbit, as the engine keeps it (#993); it starts,
        // and its grant finds a file replaced by hand isn't the one its check read (#374, #438), making those
        // that aren't there first (#720, #1064).
        let freed = stopped && self.dont_match.is_empty() && self.runs() && !self.out;
        if freed && !self.off_gone(disk) && !(0..FILES).any(|f| self.gone(disk, f)) && self.reads_first(disk, inodes, stamps) {
            self.out = true;
            return;
        }
        if freed && (0..FILES).any(|f| !self.off[f] && disk[f] != OnDisk::Absent && self.open[f] != Some(inodes[f])) {
            match self.off_gone(disk) {
                // Let go of first, which adds it back with a check: nothing is granted.
                true => self.check(disk, folder, inodes, held),
                false => self.regrant(disk, folder, inodes, stamps, made, held),
            }
            return;
        }
        // One never had nor noted isn't missing: it's made as it's let run (#374, #385).
        let gone: Vec<usize> = (0..FILES).filter(|&f| self.gone(disk, f)).collect();
        // Rule 3 (#1157): a file it gets, replaced by hand while it runs, is checked, as its grant would find.
        let replaced = |f: usize| !self.off[f] && disk[f] != OnDisk::Absent && matches!(self.noted[f], Note::Of(i, _) if i != inodes[f]);
        if gone.is_empty() && self.missing.is_empty() && self.runs() && !self.out && (0..FILES).any(replaced) {
            self.check(disk, folder, inodes, held);
            return;
        }
        if self.missing.is_empty() {
            self.missing.extend(gone);
            return;
        }
        self.missing.extend(gone);
        // Its files don't match while any isn't its own: those back aren't checked till then.
        if self.missing.iter().any(|&f| disk[f] == OnDisk::Absent) || !self.dont_match.is_empty() {
            return;
        }
        self.check(disk, folder, inodes, held);
    }
}

impl Model {
    fn pack_torrent_ref(&self, pack: usize) -> Option<&Pack> {
        self.torrents.values().find_map(|t| match t {
            Torrent::Pack(p) if p.pack == pack => Some(p),
            _ => None,
        })
    }

    fn pack_torrent(&mut self, pack: usize) -> Option<&mut Pack> {
        self.torrents.values_mut().find_map(|t| match t {
            Torrent::Pack(p) if p.pack == pack => Some(p),
            _ => None,
        })
    }

    /// What the torrent added is called: none of the magnet, which has no name.
    fn name(&self, pack: Option<usize>) -> Option<String> {
        pack.map(|k| named(k, self.dotted))
    }

    fn add(&mut self, pack: Option<usize>, paused: bool) -> Answer {
        // Refused before it's looked up.
        if pack.is_some_and(|k| self.unavailable[k]) {
            return Answer::Err;
        }
        let existing = self.torrents.iter().find(|(_, t)| match (t, pack) {
            (Torrent::Magnet, None) => true,
            (Torrent::Pack(p), Some(pack)) => p.pack == pack,
            _ => false,
        });
        if let Some((&id, _)) = existing {
            return Answer::Added(Added { id, name: self.name(pack), already_existed: true });
        }
        let id = self.next_id;
        self.next_id += 1;
        // Added afresh, none of its files is placed (#358).
        if let Some(pack) = pack {
            self.orient(pack, [false; FILES]);
        }
        let torrent = match pack {
            None => Torrent::Magnet,
            Some(pack) => {
                let mut p = Pack {
                    pack,
                    running: !paused,
                    off: std::array::from_fn(|f| f >= self.count[pack]),
                    ranks: BTreeMap::new(),
                    have: [Held::No; FILES],
                    missing: BTreeSet::new(),
                    uncounted: BTreeSet::new(),
                    unavailable: false,
                    deletion: Deletion::Whole,
                    checking: false,
                    unchecked: false,
                    was: Was::Unchecked,
                    open: [None; FILES],
                    reopens: false,
                    out: false,
                    granted: [false; FILES],
                    noted: [Note::None; FILES],
                    had_unknown: false,
                    unsaved: false,
                    went_replaced: [false; FILES],
                    dont_match: BTreeSet::new(),
                    asked: false,
                    stubbed: [false; FILES],
                    stub: [Held::No; FILES],
                    polled: None,
                    recorded: None,
                    last_read: [LastRead::Never; FILES],
                    placed: [false; FILES],
                };
                // Its folder is made with its files, once it's let run (#374).
                p.check(&mut self.disk[pack], &mut self.folder[pack], &self.inodes[pack], self.checks_held);
                Torrent::Pack(p)
            }
        };
        self.torrents.insert(id, torrent);
        Answer::Added(Added { id, name: self.name(pack), already_existed: false })
    }

    /// A command to torrent `id`: what it answers, and what it does.
    fn command(&mut self, id: TorrentId, step: &Step) -> Answer {
        if let Some(Torrent::Pack(p)) = self.torrents.get_mut(&id) {
            if p.deleting() {
                return Answer::Err;
            }
            if matches!(step, Step::Delete(_)) && !p.unavailable {
                let pack = p.pack;
                return self.delete(id, pack);
            }
            // Each would have librqbit make the trashed files again.
            if p.delete_failed() && matches!(step, Step::Resume(_) | Step::Check(_) | Step::SetPriority { .. }) {
                return Answer::Err;
            }
        }
        // Remove and Delete of a torrent without files can be undone; one with files, its Remove.
        let removed = self.torrents.get(&id).filter(|t| matches!(step, Step::Remove(_)) || matches!(t, Torrent::Magnet)).cloned();
        // The files that another file replaced at their path since librqbit opened them.
        let replaced: [bool; FILES] = match self.torrents.get(&id) {
            Some(Torrent::Pack(p)) => {
                std::array::from_fn(|f| self.disk[p.pack][f] != OnDisk::Absent && p.open[f] != Some(self.inodes[p.pack][f]))
            }
            _ => [false; FILES],
        };
        let (disk, folder, inodes, held, made) = (&mut self.disk, &mut self.folder, &mut self.inodes, self.checks_held, &mut self.made);
        let stamps = &self.stamps;
        let Some(torrent) = self.torrents.get_mut(&id) else { return Answer::Err };
        let p = match torrent {
            Torrent::Magnet if matches!(step, Step::Remove(_) | Step::Delete(_)) => {
                self.torrents.remove(&id);
                self.undo.push(Undo {
                    press: 0,
                    running: false,
                    id,
                    delete: matches!(step, Step::Delete(_)),
                    back: Torrent::Magnet,
                    items: Vec::new(),
                    in_list: false,
                    files: None,
                    place: None,
                    priority: None,
                });
                return Answer::Ok;
            }
            // Pause and Resume are remembered for when its info arrives, which a magnet's never does.
            Torrent::Magnet if matches!(step, Step::Pause(_) | Step::Resume(_)) => return Answer::Ok,
            // No info yet.
            Torrent::Magnet => return Answer::Err,
            Torrent::Pack(p) => p,
        };
        let pack = p.pack;
        let missing = !p.missing.is_empty();
        match step {
            // Its files are out of reach.
            Step::Resume(_) | Step::Check(_) | Step::Delete(_) if p.unavailable => return Answer::Err,
            // Files that don't match: Resume asks first (rule 4), so a bare one is refused, unless a file
            // changed since it was read (rule 2).
            Step::Resume(_) if matches!(p.status(), Status::FilesDontMatch) && !p.resume_checks(&disk[pack], &inodes[pack], stamps) => {
                return Answer::Err;
            }
            // Only a check under way is cancelled.
            Step::CancelCheck(_) if !p.checking => return Answer::Err,
            Step::CancelCheck(_) => p.cancel(&mut disk[pack], &mut folder[pack], &inodes[pack], stamps, held),
            Step::Pause(_) => p.running = false,
            Step::Resume(_) => {
                let started = !p.running && !p.checking;
                p.running = true;
                // Missing files, files that don't match, or Unchecked, are checked first; as is one a file
                // replaced by hand while it was stopped, which its start's grant finds isn't the file it read
                // (#374, #438).
                if missing || !p.dont_match.is_empty() || p.unchecked {
                    p.asked = true;
                    let was = p.asked_from();
                    p.check(&mut disk[pack], &mut folder[pack], &inodes[pack], held);
                    p.was = was;
                } else if started && p.reads_first(&disk[pack], &inodes[pack], stamps) {
                    p.out = true;
                } else if started && (0..FILES).any(|f| !p.off[f] && replaced[f]) {
                    p.regrant(&mut disk[pack], &mut folder[pack], &mut inodes[pack], stamps, made, held);
                }
            }
            // One being checked already goes on.
            Step::Check(_) if p.checking => {}
            Step::Check(_) => {
                p.asked = true;
                let was = p.asked_from();
                p.check(&mut disk[pack], &mut folder[pack], &inodes[pack], held);
                p.was = was;
            }
            Step::SetPriority { file, priority, .. } => {
                let live = matches!(p.status(), Status::Seeding | Status::Downloading);
                let changed = p.off[*file] == priority.gets();
                let stopped = !p.dont_match.is_empty() || missing;
                p.set_priority(*file, *priority);
                if !priority.gets() {
                    // Missing, set Off: no longer missing. Its pieces are let go of once the torrent is
                    // free (rule 6, `let_go_off_and_gone`).
                    p.missing.remove(file);
                    // Not its own, set Off: it doesn't get it, so that file no longer stops it (the
                    // engine's next size check); a Delete still leaves it where it is (`left`). The last
                    // one, it's Ready in librqbit (#993). Away, no size check looks till it's back (#773 `9283e7c9`).
                    if !p.unavailable {
                        p.dont_match.remove(file);
                    }
                } else {
                    // Its stub goes (rule 6): the file at its own path is its file again.
                    let unstubbed = changed && p.unstub(*file);
                    // Asked for again after a Move to Trash took it: made afresh.
                    self.moved.remove(&(pack, *file));
                    // Rule 6: set Normal again from Off and not at its path, it's downloaded from nothing
                    // (#276), not Missing files, which is for a file it gets that vanished: its note goes,
                    // and the torrent is checked, as the person's check is.
                    if changed && disk[pack][*file] == OnDisk::Absent && !p.unavailable && !p.missing.contains(file) {
                        p.noted[*file] = Note::None;
                        if !p.checking {
                            p.asked = true;
                            let was = p.asked_from();
                            p.check(&mut disk[pack], &mut folder[pack], &inodes[pack], held);
                            p.was = was;
                        }
                        return Answer::Ok;
                    }
                    // One of the person's there is read where it is: the torrent is checked, as by the
                    // person's Check (one under way goes on, reading it there).
                    if unstubbed && !p.unavailable {
                        if !p.checking {
                            p.asked = true;
                            let was = p.asked_from();
                            p.check(&mut disk[pack], &mut folder[pack], &inodes[pack], held);
                            p.was = was;
                        }
                        return Answer::Ok;
                    }
                }
                // Running, its new choice is handed to librqbit once its files are granted: one a file
                // replaced by hand isn't the one its check read, so it's checked again (#374, #438).
                // So is one this frees from Files don't match or Missing files as it runs: its grant comes before rule 6's read of
                // the file that frees it, whatever was had of it (#1054). Paused, nothing is granted, and the read comes first.
                // Nor is anything while another file set Off is to be taken out, gone and had, or still to read: it's let go
                // of first, the gate's `Start` row (#1233).
                let waits = (0..FILES).any(|g| {
                    g != *file
                        && p.off[g]
                        && !p.stubbed[g]
                        && matches!(off_file(p.noted[g], disk[pack][g], inodes[pack][g], stamps), OffFile::Read { .. })
                });
                let freed = stopped && p.runs() && !p.out && !p.off_gone(&disk[pack]) && !waits;
                if freed && p.reads_first(&disk[pack], &inodes[pack], stamps) {
                    p.out = true;
                } else if (live || freed) && changed && (0..FILES).any(|f| !p.off[f] && replaced[f]) {
                    p.regrant(&mut disk[pack], &mut folder[pack], &mut inodes[pack], stamps, made, held);
                }
            }
            Step::Remove(_) => {
                self.torrents.remove(&id);
                let mut back = removed.expect("listed");
                // A Remove deletes its stubs (rule 6): what they held is gone with them.
                if let Torrent::Pack(p) = &mut back {
                    p.stub = [Held::No; FILES];
                }
                self.undo.push(Undo {
                    press: 0,
                    running: false,
                    id,
                    delete: false,
                    back,
                    items: Vec::new(),
                    in_list: false,
                    files: None,
                    place: None,
                    priority: None,
                });
            }
            _ => unreachable!("not a command: {step:?}"),
        }
        Answer::Ok
    }

    /// A Move of torrent `id` to its pack's other place: refused without info, while it's deleted or
    /// partly, its destination is unavailable, or it's Unchecked (rule 5). Rule 7's table (step 5's
    /// sketch, §3) written out file by file, from its notes and what's at each path (not a call to
    /// `kinds`): its own at the old place is carried (renamed: one drive); a missing one has nothing
    /// to carry and stays missing; the person's stays where it is, and is downloaded at the new place,
    /// never had (#857). Its own at a new path (#517) is used as it is. Anything else at a new path is
    /// a clash, which a Move with no answer is refused for: nothing moves. Answered Replace, what's
    /// there goes to the Trash and the row's first column applies; Use Existing, it's taken as it is
    /// (no note, nothing had), the torrent's own at the old place goes to the Trash, the person's
    /// there stays, and the torrent is checked at the new place.
    fn move_torrent(&mut self, id: TorrentId, answer: Option<&Chose>) -> Answer {
        self.relocate(id, None, answer)
    }

    /// A Place of torrent `id`'s `files` (#358): each to its other path in its pack's folder, decided
    /// file by file as a Move's are (rule 7), within the folder: what's at each one's other path
    /// (`aside`) is what a Move finds at the new place. Every placed file's new path is judged, a
    /// stubbed or an Off one's too: the person's file there asks.
    fn place_files(&mut self, id: TorrentId, files: &[usize], answer: Option<&Chose>) -> Answer {
        self.relocate(id, Some(std::array::from_fn(|f| files.contains(&f))), answer)
    }

    /// A Move of torrent `id` to its pack's other place (`chosen` none), or a Place of its files
    /// `chosen` to their other paths in its folder.
    fn relocate(&mut self, id: TorrentId, chosen: Option<[bool; FILES]>, answer: Option<&Chose>) -> Answer {
        self.relocate_as(id, chosen, answer, false)
    }

    /// [`Model::relocate`]; `cut`: a Place a crash cut short once its files were in place, which the next start
    /// finishes: it ends with the start's compare (rule 10), not the move's end, so a file gone then is Missing
    /// files, though no note names it (#1228).
    fn relocate_as(&mut self, id: TorrentId, chosen: Option<[bool; FILES]>, answer: Option<&Chose>, cut: bool) -> Answer {
        let Some(Torrent::Pack(p)) = self.torrents.get(&id) else { return Answer::Err };
        if p.deleting() || p.delete_failed() || p.unavailable || p.refuses_a_move(&self.disk[p.pack]) {
            return Answer::Err;
        }
        let pack = p.pack;
        let (placing, all) = (chosen.is_some(), chosen.unwrap_or([true; FILES]));
        let (at, at_inodes) = if placing { (self.aside[pack], self.aside_inodes[pack]) } else { (self.away[pack], self.away_inodes[pack]) };
        let (old, old_inodes) = (self.disk[pack], self.inodes[pack]);
        // Which file each note names: one a check just read names the file at its path (`Note::Read`).
        let noted = |f: usize| match p.noted[f] {
            Note::Read => (old[f] != OnDisk::Absent).then_some(old_inodes[f]),
            Note::Of(inode, _) => Some(inode),
            Note::None => None,
        };
        let names = |f: usize, inode: u32| noted(f) == Some(inode);
        let own_at_target = |f: usize| at[f] != OnDisk::Absent && names(f, at_inodes[f]);
        // A stubbed file's own paths aren't the torrent's (rule 6): its stub moves with the torrent, and
        // whatever is at its own path, at either place, stays where it is. A Place judges its own new
        // path all the same.
        let stubbed = p.stubbed;
        let clash: [bool; FILES] =
            std::array::from_fn(|f| all[f] && (placing || !stubbed[f]) && at[f] != OnDisk::Absent && !own_at_target(f));
        // Each file's own answer, else the rest's (#1332).
        let replace = |f: usize| answer.is_some_and(|a| a.of(f) == proto::Clash::Replace);
        let use_existing = |f: usize| answer.is_some_and(|a| a.of(f) == proto::Clash::UseExisting);
        if clash.iter().any(|c| *c) && answer.is_none() {
            return Answer::Err;
        }
        // Replace sends theirs to the Trash first, once the torrent is out of librqbit: one it refuses, and nothing
        // moves (rule 8). The move ends all the same (`move_ended`), as a Place of no file: it's added back as at a
        // start, after rule 10's compare, so a file replaced by hand since its note gets a Check (#1275). One that
        // stays at Files don't match, not added back, forgets its saved pieces, so what frees it later checks it in
        // full (#1227, decided: the extra Check is accepted).
        if (0..FILES).any(|f| clash[f] && replace(f) && self.refuses(pack, Item::File(f))) {
            self.relocate_as(id, Some([false; FILES]), None, false);
            return Answer::Err;
        }
        let own_old: [bool; FILES] = std::array::from_fn(|f| all[f] && old[f] != OnDisk::Absent && names(f, old_inodes[f]));
        let taken: [bool; FILES] = std::array::from_fn(|f| clash[f] && use_existing(f));
        let carried: [bool; FILES] = std::array::from_fn(|f| own_old[f] && !taken[f]);
        // The person's at the old place, and not its own at the new one: left where it is.
        let left: Vec<usize> = (0..FILES)
            .filter(|&f| all[f] && !stubbed[f] && !own_old[f] && old[f] != OnDisk::Absent && !own_at_target(f) && !taken[f])
            .collect();
        for f in (0..FILES).filter(|&f| all[f]) {
            // Replace: what's there goes to the Trash first. Use Existing: the torrent's own at the old
            // place does, once the one there is taken.
            let at_f = if clash[f] && replace(f) {
                let n = self.send_to_trash(pack, Item::File(f), &[(f, at[f], at_inodes[f])], false).expect("refused above, if at all");
                // Finder would put it back at its other path, which the model's `disk` doesn't follow.
                if placing {
                    self.left_place.insert(n);
                }
                (OnDisk::Absent, 0)
            } else {
                (at[f], at_inodes[f])
            };
            // The trash refusing the file leaves it at the old place, as a warning (`remove_old`).
            let old_f = if taken[f]
                && own_old[f]
                && let Some(n) = self.send_to_trash(pack, Item::File(f), &[(f, old[f], old_inodes[f])], false)
            {
                self.left_place.insert(n);
                (OnDisk::Absent, 0)
            } else {
                (old[f], old_inodes[f])
            };
            let (to, stays) = if carried[f] { (old_f, (OnDisk::Absent, 0)) } else { (at_f, old_f) };
            (self.disk[pack][f], self.inodes[pack][f]) = to;
            match placing {
                true => (self.aside[pack][f], self.aside_inodes[pack][f]) = stays,
                false => (self.away[pack][f], self.away_inodes[pack][f]) = stays,
            }
        }
        match placing {
            // The folder stays: its files are in it, or in a folder in it.
            true => (0..FILES).filter(|&f| all[f]).for_each(|f| self.placed[pack][f] = !self.placed[pack][f]),
            false => {
                self.elsewhere[pack] = !self.elsewhere[pack];
                // A folder at the new place stays, though Replace emptied it: Phantom takes files to the
                // Trash, never the person's folder they were in (rule 8).
                self.folder[pack] = self.disk[pack].iter().chain(&at).any(|d| *d != OnDisk::Absent);
            }
        }
        // What's at the new place is a file that was (carried, or used as it is), none made: a Sparse one
        // there after a Relocate keeps its number (`open_files`).
        self.put_back.extend((0..FILES).filter(|&f| all[f] && self.disk[pack][f] != OnDisk::Absent).map(|f| (pack, f)));
        // What Delete moved to the Trash was at the old place's paths.
        self.moved.retain(|&(k, f)| k != pack || !all[f]);
        let placed = self.placed[pack];
        let (disk, inodes) = (self.disk[pack], self.inodes[pack]);
        let stamps = &self.stamps;
        let Some(Torrent::Pack(p)) = self.torrents.get_mut(&id) else { unreachable!() };
        p.placed = placed;
        for f in left.iter().copied().chain((0..FILES).filter(|&f| taken[f])) {
            p.noted[f] = Note::None;
            p.have[f] = Held::No;
        }
        // One left at the old place is never had at the new one (#857): downloaded, not missing.
        for f in &left {
            p.missing.remove(f);
        }
        // One whose files didn't match is checked at the new place: the person's stayed at the old one
        // (`lifecycle::moved`); so is one that took a file there (Use Existing).
        // A Place's (#358) moves only its files: another that doesn't match still doesn't, where it is.
        let due = p.dont_match.iter().any(|&f| all[f]) || taken.iter().any(|t| *t);
        // Checked there, a missing one no note names was the person's (#900): never the torrent's own copy,
        // so never had at the new place (rule 3, as #857): downloaded there, not missing.
        if due && !cut {
            for f in (0..FILES).filter(|&f| p.noted[f] == Note::None) {
                if p.missing.remove(&f) {
                    p.have[f] = Held::No;
                }
            }
        }
        p.dont_match.retain(|&f| !all[f]);
        // Still at Files don't match for a file the move didn't take, and not checked at the new place: it isn't
        // added back (#1227). One checked there is librqbit's check, which keeps the pieces it finds.
        let stays = !due && !p.dont_match.is_empty();
        p.open = [None; FILES];
        p.out = true;
        if cut {
            return Answer::Ok;
        }
        // A missing file found where it is now, the one its note names, isn't missing (rule 3; #517, #358 Q2,
        // #1126); one not there still is, and so is another file there, which waits for a check (`size_check`).
        let noted = p.noted;
        let own_there = |f: usize| disk[f] != OnDisk::Absent && (matches!(noted[f], Note::Read) || noted[f].names(inodes[f]));
        p.missing.retain(|&f| !own_there(f));
        // Missing a file, it isn't added back: the size check that follows says where it is.
        let missing = !p.missing.is_empty() || (0..FILES).any(|f| p.gone(&disk, f));
        p.reopens = !missing;
        // Checked in full once it is, as it would be now.
        p.unsaved |= missing && (!left.is_empty() || p.differs_back(&disk, &inodes));
        // Added back as at a start (rule 10): checked in full if a file isn't the one its note names, or
        // it left one; else with the pieces it had, a file edited in place, carried, checked again (#910).
        if !missing && (due || !left.is_empty() || p.differs_back(&disk, &inodes)) {
            p.have = read(&disk);
            (0..FILES).filter(|&f| p.stubbed[f]).for_each(|f| p.have[f] = p.stub[f]);
            p.judge(&disk, &inodes, false);
            // Stopped at Files don't match, it isn't added back, but the compare's result stuck: the saved pieces
            // are forgotten, so what frees it later checks it in full (#1227, decided: the extra Check is accepted).
            // Not one checked at the new place: its check saved what it found, and back with nothing differing it
            // resumes (rule 10, #1294).
            p.unsaved |= stays && !p.dont_match.is_empty();
        } else if !missing {
            p.recheck(&disk, &inodes, stamps);
        }
        Answer::Ok
    }

    /// The person's files at pack `pack`'s paths, at either place (`true`: `elsewhere<pack>`), by file
    /// and number: those no note of its torrent names.
    fn persons(&self, pack: usize) -> Vec<(bool, usize, u32)> {
        let noted = self.pack_torrent_ref(pack).map(|p| p.noted);
        let theirs = |f: usize, inode: u32| noted.is_none_or(|n| !(matches!(n[f], Note::Read) || n[f].names(inode)));
        let mut found = Vec::new();
        for f in 0..FILES {
            if self.disk[pack][f] != OnDisk::Absent && theirs(f, self.inodes[pack][f]) {
                found.push((self.elsewhere[pack], f, self.inodes[pack][f]));
            }
            if self.away[pack][f] != OnDisk::Absent && theirs(f, self.away_inodes[pack][f]) {
                found.push((!self.elsewhere[pack], f, self.away_inodes[pack][f]));
            }
        }
        found
    }

    /// The file at pack `pack`'s path of `f` at a place (`true`: `elsewhere<pack>`), by number.
    fn at_place(&self, pack: usize, place: bool, f: usize) -> Option<u32> {
        let (disk, inodes) = if place == self.elsewhere[pack] { (&self.disk, &self.inodes) } else { (&self.away, &self.away_inodes) };
        (disk[pack][f] != OnDisk::Absent).then_some(inodes[pack][f])
    }

    /// Whether pack `pack`'s torrent can place its files as the model has it (#358): nothing of it in the
    /// trash (Finder's Put Back would put it at the path it went from), and nothing at its paths at the
    /// other place (which follow where its files are placed).
    fn placeable(&self, pack: usize) -> bool {
        self.reorientable(pack, &[])
    }

    /// Whether pack `pack`'s files can be placed otherwise, as the model follows it (#358): nothing at
    /// their paths at the other place, and nothing of it in the trash but `own` items, which go back
    /// where they went (Finder's Put Back would put any other at the path it went from).
    fn reorientable(&self, pack: usize, own: &[usize]) -> bool {
        self.in_trash.iter().all(|t| t.pack != pack || own.contains(&t.n)) && self.away[pack].iter().all(|d| *d == OnDisk::Absent)
    }

    /// Whether the next ⌘Z places a pack's files otherwise only where the model can follow it: a Place's
    /// undo, or one bringing back a torrent that placed them otherwise than they are.
    fn undo_reorients_followably(&self) -> bool {
        let Some(press) = self.undo.last().map(|u| u.press) else { return true };
        let top: Vec<&Undo> = match self.undo.last() {
            Some(u) if u.running => vec![u],
            _ => self.undo.iter().rev().take_while(|u| u.press == press).collect(),
        };
        top.iter().all(|u| match &u.back {
            Torrent::Pack(p) if u.place.is_some() => self.placeable(p.pack),
            Torrent::Pack(p) if u.files.is_none() && p.placed != self.placed[p.pack] => self.reorientable(p.pack, &u.items),
            Torrent::Pack(_) | Torrent::Magnet => true,
        })
    }

    /// Pack `pack`'s files as a torrent placing them at `placed` has them (#358): `disk` follows each one's
    /// path, `aside` its other one. A torrent added afresh has none placed; one an undo brings back has
    /// the places it had.
    fn orient(&mut self, pack: usize, placed: [bool; FILES]) {
        for f in (0..FILES).filter(|&f| self.placed[pack][f] != placed[f]) {
            std::mem::swap(&mut self.disk[pack][f], &mut self.aside[pack][f]);
            std::mem::swap(&mut self.inodes[pack][f], &mut self.aside_inodes[pack][f]);
        }
        self.placed[pack] = placed;
    }

    /// The person's files in pack `pack`'s folder, at its files' paths and their other ones, by whether
    /// at `S/<name>`, file and number: those no note of its torrent names.
    fn persons_in_folder(&self, pack: usize) -> Vec<(bool, usize, u32)> {
        let noted = self.pack_torrent_ref(pack).map(|p| p.noted);
        let theirs = |f: usize, inode: u32| noted.is_none_or(|n| !(matches!(n[f], Note::Read) || n[f].names(inode)));
        let mut found = Vec::new();
        for f in 0..FILES {
            let placed = self.placed[pack][f];
            if self.disk[pack][f] != OnDisk::Absent && theirs(f, self.inodes[pack][f]) {
                found.push((placed, f, self.inodes[pack][f]));
            }
            if self.aside[pack][f] != OnDisk::Absent && theirs(f, self.aside_inodes[pack][f]) {
                found.push((!placed, f, self.aside_inodes[pack][f]));
            }
        }
        found
    }

    /// The file at pack `pack`'s path of `f` in its folder (`true`: `S/<name>`), by number.
    fn at_path(&self, pack: usize, other: bool, f: usize) -> Option<u32> {
        let (disk, inodes) = if other == self.placed[pack][f] { (&self.disk, &self.inodes) } else { (&self.aside, &self.aside_inodes) };
        (disk[pack][f] != OnDisk::Absent).then_some(inodes[pack][f])
    }

    /// Whether pack `pack` can move as the model has it: nothing of the person's beside its files in its
    /// folder (`mine.txt`, litter), and nothing of it in the trash nor on the stack. Its files, whoever's
    /// and wherever, are rule 7's.
    fn movable(&self, pack: usize) -> bool {
        // Nothing at its files' other paths in its folder either (#358): the model keeps them at one place.
        let clean = !self.mine[pack] && !self.litter[pack] && self.aside[pack].iter().all(|d| *d == OnDisk::Absent);
        // A Place's entry, and a priority change's, is dropped as the Move comes (#1032).
        let unstacked = self.in_trash.iter().all(|t| t.pack != pack)
            && self
                .undo
                .iter()
                .all(|u| u.place.is_some() || u.priority.is_some() || !matches!(&u.back, Torrent::Pack(b) if b.pack == pack));
        clean && unstacked
    }
    /// A Move of torrent `id` comes (#1032): one the engine takes in (listed, not being put back) ends
    /// its chain, every entry of it off the stack, whatever the Move does then.
    fn end_chain(&mut self, id: TorrentId) {
        if self.torrents.contains_key(&id) && !self.putting_back(id) {
            self.undo.retain(|u| u.id != id);
        }
    }

    /// A Remove (or, `delete`, a Delete) of each of `ids` in one press: each as on its own, every part
    /// on the stack one entry. Answered with how each went.
    fn selection(&mut self, delete: bool, ids: &[TorrentId]) -> Answer {
        let each = ids
            .iter()
            .map(|&id| {
                let step = if delete { Step::Delete(id) } else { Step::Remove(id) };
                (id, self.command(id, &step) == Answer::Ok)
            })
            .collect();
        Answer::Each(each)
    }

    /// Delete of pack `pack`'s torrent `id`: its folder whole to the Trash when nothing of the
    /// user's is in it, else each of its files on disk; then the folders left empty go. What the
    /// trash refuses stays: if nothing went, the torrent is as it was; if some did, it waits with
    /// an error. Either way it's refused. With the trash held, the first item goes, and the rest
    /// wait for the gate.
    fn delete(&mut self, id: TorrentId, pack: usize) -> Answer {
        // What ran before it on the lane has started.
        self.grant_running(None);
        // Some file at its path isn't noted: only those noted go, each, never the folder (#374, rule 8).
        let theirs = self.torrents.get(&id).and_then(|t| match t {
            Torrent::Pack(p) if !p.leaves(&self.disk[pack], &self.inodes[pack]).is_empty() => Some(p.noted),
            _ => None,
        });
        // A stub that holds something is at its torrent's path in place of its file (rule 6).
        let stubs: [bool; FILES] = match self.torrents.get(&id) {
            Some(Torrent::Pack(p)) => std::array::from_fn(|f| p.stubbed[f] && p.stub[f] != Held::No),
            _ => [false; FILES],
        };
        let each = |taken: &dyn Fn(usize) -> bool| -> Vec<Item> {
            (0..FILES).filter_map(|f| if stubs[f] { Some(Item::Stub(f)) } else { taken(f).then_some(Item::File(f)) }).collect()
        };
        // A folder that isn't there has nothing to go; its stubs, outside it, go still.
        let items: Vec<Item> = if !self.folder[pack] {
            each(&|_| false)
        } else if let Some(noted) = theirs {
            let inodes = self.inodes[pack];
            each(&|f| self.disk[pack][f] != OnDisk::Absent && (noted[f] == Note::Read || noted[f].names(inodes[f])))
        } else if !self.mine[pack] && self.aside[pack].iter().all(|d| *d == OnDisk::Absent) {
            // Its stubs aren't in it: each goes after. (Nor the person's file at a file's other path, #358.)
            std::iter::once(Item::Folder).chain((0..FILES).filter(|&f| stubs[f]).map(Item::Stub)).collect()
        } else {
            each(&|f| self.disk[pack][f] != OnDisk::Absent)
        };
        let kept = self.disk[pack];
        if let Some(Torrent::Pack(p)) = self.torrents.get_mut(&id) {
            p.deletion = p.deletion.begin(Stash { have: p.have, kept, checking: p.checking });
        }
        let mut pending = Pending { id, pack, items, done: 0, kept: Vec::new(), moved: false, aborted: false, trash: None };
        if self.held && !pending.items.is_empty() {
            self.take(&mut pending);
            let Some(Torrent::Pack(p)) = self.torrents.get(&id) else { unreachable!() };
            // On the stack as it came, running.
            let back = Torrent::Pack(p.clone());
            self.undo.push(Undo {
                press: 0,
                running: true,
                id,
                delete: true,
                back,
                items: Vec::new(),
                in_list: false,
                files: None,
                place: None,
                priority: None,
            });
            self.pending.push(pending);
            self.came.push(id);
            return Answer::Pending;
        }
        while pending.done < pending.items.len() {
            self.take(&mut pending);
        }
        self.finish(pending).0
    }

    /// Whether the trash refuses `item` of pack `k`: a file or the pack's folder, never a stub.
    fn refuses(&self, k: usize, item: Item) -> bool {
        match (item, self.refusing) {
            (Item::Folder, Some((r, None))) => r == k,
            (Item::File(f), Some((r, Some(g)))) => r == k && g == f,
            _ => false,
        }
    }

    /// The one way into the trash: `item` of pack `k`, with each file it takes (its bytes and number),
    /// is the trash's from now on, unless the trash refuses it (`None`, and nothing changes). What
    /// leaving its path does is the caller's.
    fn send_to_trash(&mut self, k: usize, item: Item, files: &[(usize, OnDisk, u32)], litter: bool) -> Option<usize> {
        if self.refuses(k, item) {
            return None;
        }
        let n = self.next_item;
        self.next_item += 1;
        self.in_trash.push(Trashed { n, pack: k, item, files: files.iter().map(|&(f, on_disk, _)| (f, on_disk)).collect(), litter });
        let inodes = files.iter().map(|&(f, _, inode)| (f, inode)).collect();
        self.went.insert(n, Went { pack: k, item, files: inodes, folder: self.folder_ids[k] });
        Some(n)
    }

    /// The trash takes the Delete's next item, or refuses it.
    fn take(&mut self, pending: &mut Pending) {
        let (pack, item) = (pending.pack, pending.items[pending.done]);
        pending.done += 1;
        let files: Vec<usize> = match item {
            Item::Folder => (0..FILES).filter(|&f| self.disk[pack][f] != OnDisk::Absent).collect(),
            Item::File(f) => vec![f],
            Item::Stub(_) => Vec::new(),
        };
        let litter = item == Item::Folder && self.litter[pack];
        let taking: Vec<_> = files.iter().map(|&f| (f, self.disk[pack][f], self.inodes[pack][f])).collect();
        let Some(n) = self.send_to_trash(pack, item, &taking, litter) else {
            pending.kept.push(item);
            return;
        };
        if let Some(Torrent::Pack(p)) = self.torrents.get_mut(&pending.id) {
            if let Deletion::Under { trashed, .. } | Deletion::Failed { trashed, .. } = &mut p.deletion {
                trashed.push(n);
            }
            // Its stub is in the Trash: a Delete again has none to take.
            if let Item::Stub(f) = item {
                p.stub[f] = Held::No;
            }
        }
        pending.moved = true;
        for f in files {
            self.moved.insert((pack, f));
            self.disk[pack][f] = OnDisk::Absent;
        }
        if item == Item::Folder {
            (self.folder[pack], self.litter[pack]) = (false, false);
        }
    }

    /// How the Delete went: all of it, and it's off the list; nothing, and it's as it was; some,
    /// and it waits with an error. Its step is done in its place (or gone, if nothing moved). One
    /// aborted is answered as undone instead, and what it moved goes back at once: the Undo's
    /// answer, second.
    fn finish(&mut self, pending: Pending) -> (Answer, Option<Answer>) {
        let Pending { id, pack, items, kept, moved, aborted, .. } = pending;
        let held = self.checks_held;
        // What it took, file by file (its last check found files not its own), left its folder with
        // nothing of the person's: the folder goes too, as the trash tidies what it leaves empty (#652).
        if moved && self.folder[pack] && !self.mine[pack] && self.disk[pack].iter().chain(&self.aside[pack]).all(|d| *d == OnDisk::Absent) {
            (self.folder[pack], self.litter[pack]) = (false, false);
        }
        let Some(Torrent::Pack(p)) = self.torrents.get_mut(&id) else { unreachable!() };
        let failed = kept.len() < items.len();
        p.deletion = p.deletion.ended(failed);
        if failed {
            // A file it was missing can't be read: none of it is counted, though librqbit still
            // holds the stopped torrent and says it has it (#297).
            p.uncounted.extend(std::mem::take(&mut p.missing));
            // Its check was halted with it, and nobody asked for a new one.
            p.checking = false;
        } else if std::mem::take(&mut p.checking) {
            // Nothing moved: its check, halted, goes again, added again, which applies the
            // priorities held (#185) and so makes a file set back to Normal meanwhile (#210).
            // With the gate open it ends; held, it waits there, from where it came (rule 5, #1059).
            let was = std::mem::take(&mut p.was);
            p.check(&mut self.disk[p.pack], &mut self.folder[p.pack], &self.inodes[p.pack], held);
            p.was = was;
        } else if !kept.is_empty()
            && p.running
            && !p.delete_failed()
            && p.missing.is_empty()
            && p.dont_match.is_empty()
            && !p.unchecked
            && (0..FILES).any(|f| !p.off[f] && self.disk[p.pack][f] != OnDisk::Absent && p.open[f] != Some(self.inodes[p.pack][f]))
        {
            // Nothing moved, and it was stopped for the Delete: started again, its grant finds that a
            // file replaced by hand isn't the one its check read, and it's checked again (#374, #438).
            // Not one partly deleted already: it stays so, stopped, as it was (#642).
            p.check(&mut self.disk[p.pack], &mut self.folder[p.pack], &self.inodes[p.pack], held);
        }
        // Gone file by file, its folder is tidied: left with nothing of the person's, but maybe
        // Finder's litter, it goes (#702).
        let pack = p.pack;
        if !aborted
            && self.folder[pack]
            && !self.mine[pack]
            && self.disk[pack].iter().chain(&self.aside[pack]).all(|d| *d == OnDisk::Absent)
        {
            (self.folder[pack], self.litter[pack]) = (false, false);
        }
        let gone = kept.is_empty();
        let entry = if moved || gone { self.deleted(id, gone) } else { None };
        if gone {
            self.torrents.remove(&id);
        }
        if aborted {
            let undone = entry.map_or(Answer::Ok, |entry| self.undo_entry(entry));
            return (Answer::Err, Some(undone));
        }
        self.place(id, entry);
        (if gone { Answer::Ok } else { Answer::Err }, None)
    }

    /// Torrent `id`'s Delete ended: `entry` takes the place of its step, running since it came, or
    /// (none was) goes on top; nothing to undo, the step goes.
    fn place(&mut self, id: TorrentId, entry: Option<Undo>) {
        let at = self.undo.iter().position(|u| u.running && u.id == id);
        match (at, entry) {
            (Some(at), Some(entry)) => self.undo[at] = Undo { press: self.undo[at].press, ..entry },
            (Some(at), None) => drop(self.undo.remove(at)),
            (None, Some(entry)) => self.undo.push(entry),
            (None, None) => {}
        }
    }

    /// What undoes torrent `id`'s Delete, which moved something (or, `gone`, all of it): every item
    /// its Deletes moved, but what an older one's entry still puts back as it's undone (#1032).
    fn deleted(&mut self, id: TorrentId, gone: bool) -> Option<Undo> {
        let Some(Torrent::Pack(p)) = self.torrents.get(&id) else { unreachable!() };
        // Off the list it changed something, with nothing moved too (#190).
        if p.deletion.trashed().is_empty() && !gone {
            return None;
        }
        let undo = Undo {
            press: 0,
            running: false,
            id,
            delete: true,
            back: Torrent::Pack(p.clone()),
            items: p.deletion.trashed().to_vec(),
            in_list: !gone,
            files: None,
            place: None,
            priority: None,
        };
        Some(undo)
    }

    /// Move to Trash of `files` of torrent `id` (#151): they're set Off first, which is what keeps the
    /// torrent from Missing files, then each that's on disk goes to the trash, unless the trash
    /// refuses it (the torrent is Off all the same, and the others went); then its folder goes if
    /// nothing of the torrent's or the user's is left in it. Refused as a priority is, and while
    /// its destination is unavailable. What moved is one entry on the undo stack.
    fn trash_files(&mut self, id: TorrentId, files: &[usize]) -> Answer {
        let Some(Torrent::Pack(p)) = self.torrents.get_mut(&id) else { return Answer::Err };
        if p.deleting() || p.delete_failed() || p.unavailable {
            return Answer::Err;
        }
        let (pack, asked) = (p.pack, files.to_vec());
        // Nothing for a file that isn't at its path (#276): it isn't set Off, nor asked about.
        // Nor one stubbed: its own path isn't the torrent's.
        let files: Vec<usize> = files.iter().copied().filter(|&f| self.disk[pack][f] != OnDisk::Absent && !p.stubbed[f]).collect();
        let files = &files[..];
        let previous: Vec<(usize, Priority)> = files.iter().map(|&f| (f, p.priority(f))).collect();
        let live = matches!(p.status(), Status::Seeding | Status::Downloading);
        let stopped = !p.dont_match.is_empty();
        let changed = files.iter().any(|&f| !p.off[f]);
        let replaced: [bool; FILES] =
            std::array::from_fn(|f| self.disk[pack][f] != OnDisk::Absent && p.open[f] != Some(self.inodes[pack][f]));
        let (disk, inodes) = (&self.disk[pack], &self.inodes[pack]);
        let read: Vec<(usize, u32, u32)> = (0..FILES)
            .filter(|&f| p.off[f] && !p.stubbed[f] && takes_out(p, f, disk, inodes, &self.stamps))
            .map(|f| (f, inodes[f], stamp(&self.stamps, inodes[f])))
            .collect();
        for &f in files {
            p.set_priority(f, Priority::Off);
            // Missing, set Off: no longer missing, as by a priority.
            p.missing.remove(&f);
            // Not its own, set Off: it no longer stops the torrent, as by a priority (#973). The last
            // one, it's Ready in librqbit (#993).
            p.dont_match.remove(&f);
        }
        // Set Off as a priority is (#477): running, the new choice is handed to librqbit once its files
        // are granted, and one a file replaced by hand isn't the one its check read, so it's checked again.
        // So is one this frees from Files don't match while the Trash is held, if none of the files going
        // had pieces: no let-go to wait for (rule 6, as in `grant_running`), it starts at once, and its
        // grant refuses the file (#773 `05d99391`), making those that aren't there first (#720, `4cf70961`).
        // Paused, nothing is granted (`1c96e1a9`).
        let freed = stopped && p.dont_match.is_empty() && p.runs() && !p.out && !files.iter().any(|&f| p.have[f].any());
        let regrants = (live || freed) && changed && (0..FILES).any(|f| !p.off[f] && replaced[f]);
        if freed && read.is_empty() && p.reads_first(&self.disk[pack], &self.inodes[pack], &self.stamps) {
            p.out = true;
        } else if regrants {
            p.regrant(&mut self.disk[pack], &mut self.folder[pack], &mut self.inodes[pack], &self.stamps, &mut self.made, self.checks_held);
        }
        let mut run =
            TrashRun { asked: asked.clone(), previous, left: files.to_vec(), items: Vec::new(), moved_as: BTreeMap::new(), kept: 0, read };
        // Into a held trash, the first file goes and the rest wait for the gate; ⌘Z meanwhile waits
        // for it (ADR 0015), and a crash drops it.
        if self.held && !run.left.is_empty() {
            self.trash_next(id, pack, &mut run);
            self.undo.push(Undo {
                press: 0,
                running: true,
                id,
                delete: false,
                back: Torrent::Pack(whole(p_of(&self.torrents, id))),
                items: Vec::new(),
                in_list: true,
                // Told, while it runs, as asked: one per file.
                files: Some(vec![(0, Priority::Normal, None); asked.len()]),
                place: None,
                priority: None,
            });
            self.pending.push(Pending {
                id,
                pack,
                items: Vec::new(),
                done: 0,
                kept: Vec::new(),
                moved: true,
                aborted: false,
                trash: Some(run),
            });
            self.came.push(id);
            return Answer::Pending;
        }
        while !run.left.is_empty() {
            self.trash_next(id, pack, &mut run);
        }
        let (answer, entry) = self.trashed_files(id, run);
        if let Some(entry) = entry {
            self.undo.push(entry);
        }
        // Its step lets go of them before that grant refuses the replaced file, which would put it off: stubs from now (rule 6).
        if let (true, Some(Torrent::Pack(p))) = (regrants, self.torrents.get_mut(&id)) {
            for &f in files.iter().filter(|&&f| self.disk[pack][f] == OnDisk::Absent) {
                p.lets_go(f);
                p.stubbed[f] = true;
            }
        }
        answer
    }

    /// A Move to Trash's next file goes to the trash, unless the trash refuses it.
    fn trash_next(&mut self, id: TorrentId, pack: usize, run: &mut TrashRun) {
        let f = run.left.remove(0);
        if self.disk[pack][f] == OnDisk::Absent {
            return;
        }
        let Some(n) = self.send_to_trash(pack, Item::File(f), &[(f, self.disk[pack][f], self.inodes[pack][f])], false) else {
            run.kept += 1;
            return;
        };
        if let Some(Torrent::Pack(p)) = self.torrents.get(&id) {
            // One a check read earlier in the step (a replaced file's, as this one was set Off) names it.
            let inode = self.inodes[pack][f];
            let note = if p.noted[f] == Note::Read { Note::Of(inode, stamp(&self.stamps, inode)) } else { p.noted[f] };
            self.trashed_notes.insert(n, note);
        }
        self.moved.insert((pack, f));
        self.disk[pack][f] = OnDisk::Absent;
        run.items.push(n);
        run.moved_as.insert(f, n);
        // Closed as it goes: nothing reads it in the Trash. Its pieces are let go of before the step
        // ends, once the torrent is free (rule 6, `let_go_off_and_gone`).
        if let Some(Torrent::Pack(p)) = self.torrents.get_mut(&id) {
            p.open[f] = None;
        }
    }

    /// A Move to Trash's end: its folder stays (#993), how it's answered, and what undoes it, if it moved
    /// anything.
    fn trashed_files(&mut self, id: TorrentId, run: TrashRun) -> (Answer, Option<Undo>) {
        let TrashRun { previous, items, moved_as, kept, .. } = run;
        // The torrent stays listed, its files Off: its folder stays too, empty or not (#993).
        let entry = (!items.is_empty()).then(|| {
            let back = Torrent::Pack(whole(p_of(&self.torrents, id)));
            let files = previous.into_iter().map(|(f, had)| (f, had, moved_as.get(&f).copied())).collect();
            Undo {
                press: 0,
                running: false,
                id,
                delete: false,
                back,
                items,
                in_list: true,
                files: Some(files),
                place: None,
                priority: None,
            }
        });
        (if kept > 0 { Answer::Err } else { Answer::Ok }, entry)
    }

    /// Undo: the top step, at once (#190): a Delete waiting at the gate is aborted, and answered once
    /// it opens; else the last Remove or Delete reversed, or refused (and dropped) as nothing moves.
    /// A selection's comes back whole, each part on its own: done if any part came back (#235).
    fn undo(&mut self) -> Answer {
        let Some(undo) = self.undo.pop() else { return Answer::Err };
        let mut parts = vec![undo];
        while !parts[0].running && self.undo.last().is_some_and(|u| u.press == parts[0].press) {
            parts.push(self.undo.pop().expect("just found"));
        }
        if parts.len() > 1 {
            let back: Vec<Answer> = parts.into_iter().map(|part| self.undo_entry(part)).collect();
            return if back.contains(&Answer::Ok) { Answer::Ok } else { Answer::Err };
        }
        let undo = parts.pop().expect("one");
        if undo.running {
            let pending = self.pending.iter_mut().find(|p| p.id == undo.id).expect("a running step waits at the gate");
            pending.aborted = true;
            self.aborts.push(undo.id);
            return Answer::Pending;
        }
        self.undo_entry(undo)
    }

    /// `undo` carried out, file by file (ADR 0015, rule 9), or refused as nothing of it is in the
    /// Trash or back, or as it can't bring its torrent back. Running it again does only what's left.
    fn undo_entry(&mut self, undo: Undo) -> Answer {
        if let Some(previous) = &undo.files {
            return self.undo_files(&undo, previous);
        }
        // A priority change's (#1032), as the command: never downloaded over the person's file at its path.
        // While its destination is away the engine can't see a file there, so it sets it, and the
        // destination's return judges what's there (rule 10; #773).
        if let Some((f, priority)) = undo.priority {
            let Some(Torrent::Pack(p)) = self.torrents.get(&undo.id) else { return Answer::Err };
            let k = p.pack;
            let theirs = !self.unavailable[k]
                && self.disk[k][f] != OnDisk::Absent
                && !(matches!(p.noted[f], Note::Read) || p.noted[f].names(self.inodes[k][f]));
            if priority.gets() && p.off[f] && theirs {
                return Answer::Err;
            }
            return self.command(undo.id, &Step::SetPriority { id: undo.id, file: f, priority });
        }
        // A Place's (#358), judged on where its torrent has its files: back already, it's done; else
        // each not back is placed back from where it is (#1032), asking nothing.
        if let Some((files, now)) = &undo.place {
            let Some(Torrent::Pack(p)) = self.torrents.get(&undo.id) else { return Answer::Err };
            let away: Vec<usize> = files.iter().copied().filter(|&f| p.placed[f] == now[f]).collect();
            if away.is_empty() {
                return Answer::Ok;
            }
            return self.place_files(undo.id, &away, None);
        }
        let pack = match &undo.back {
            Torrent::Pack(p) => Some(p.pack),
            Torrent::Magnet => None,
        };
        let listed = self.torrents.iter().find(|(_, t)| match (t, pack) {
            (Torrent::Magnet, None) => true,
            (Torrent::Pack(p), Some(k)) => p.pack == k,
            _ => false,
        });
        let back = match (undo.in_list, listed) {
            (false, None) => undo.back.clone(),
            // A failed Delete's, still in the list, with its record as it is now: a Pause since its Delete
            // holds, as the newest thing asked of it.
            (true, Some((&id, Torrent::Pack(p)))) if id == undo.id && p.delete_failed() => Torrent::Pack(p.clone()),
            // Another torrent with its hash, or a failed Delete's gone from the list.
            _ => return Answer::Err,
        };
        let available = pack.is_none_or(|k| !self.unavailable[k]);
        // Refused only when nothing is in the Trash nor back (Q1).
        let any = undo.items.is_empty() || undo.items.iter().any(|&n| self.in_trash_or_back(n));
        if !available || !any {
            return Answer::Err;
        }
        // A Delete's: whole again, or partly deleted as one that failed before it, not undone yet, left it.
        let items = self.items(&undo);
        let back = match back {
            Torrent::Pack(p) if undo.delete && p.deletion.trashed().iter().any(|n| !items.contains(n)) => {
                let trashed = p.deletion.trashed().iter().copied().filter(|n| !items.contains(n)).collect();
                Torrent::Pack(Pack { deletion: Deletion::Failed { stash: p.deletion.stash(), trashed }, ..p })
            }
            Torrent::Pack(p) if undo.delete => Torrent::Pack(before_delete(&p)),
            back => back,
        };
        self.torrents.remove(&undo.id);
        // Back with the places it had (#358): what it puts back goes there.
        if let Torrent::Pack(p) = &back {
            self.orient(p.pack, p.placed);
        }
        // A stub it took is the torrent's own: back with it (rule 8), whether its torrent is listed now or
        // comes back below, from what it was before the Delete took the stub.
        let mut stubs_back = Vec::new();
        for &n in items.iter().rev() {
            if self.put_back_item(n) == Did::PutBack
                && let Item::Stub(f) = self.went[&n].item
            {
                stubs_back.push(f);
            }
        }
        // Every undo with items is checked afterwards (rule 9, Q4); a Remove's follows the start's rule.
        let checked = !undo.items.is_empty();
        let held = self.checks_held;
        let back = match back {
            Torrent::Magnet => Torrent::Magnet,
            Torrent::Pack(mut p) => {
                // Back as `put_back_item` puts it: only a file edited to `Junk` leaves a stub with something in it.
                for &f in &stubs_back {
                    p.stub[f] = Held::Half;
                }
                // Still listed, still in Error: nothing else of it changes.
                if undo.in_list && p.delete_failed() {
                    self.torrents.insert(undo.id, Torrent::Pack(p));
                    return Answer::Ok;
                }
                let disk = &mut self.disk[p.pack];
                // A check under way when it went is over: it's checked again in full, not as one asked for.
                let checking = std::mem::take(&mut p.checking);
                p.asked = false;
                p.reopens = true;
                if !undo.in_list {
                    p.last_read = [LastRead::Never; FILES];
                }
                // Added again, it has no file open. One it had made or noted, gone since, is Missing
                // files: an undo isn't the person's check, and a file that went is a surprise (#757,
                // #688's decision). It was made again as it started (#374).
                p.granted = [false; FILES];
                // The destination is available now (else the Undo was refused above): one removed
                // while it was gone is added again with it back, and runs if it was running (#202).
                let was_unavailable = std::mem::take(&mut p.unavailable);
                if p.delete_failed() {
                    // Its storage touches nothing: librqbit has nothing of it, as after a restart.
                    p.have = [Held::No; FILES];
                } else {
                    // As at a restart: what librqbit saved holds unless a file it had is made again.
                    // Its folder and priorities known, as an add again's, it makes only the files
                    // it gets that aren't there (#67, #158).
                    let made_again = (0..FILES).any(|f| p.have[f].any() && disk[f] == OnDisk::Absent);
                    self.moved.retain(|(k, _)| *k != p.pack);
                    // Unchecked, as at a restart: it comes back so, whatever librqbit samples; but
                    // one that said Missing files comes back as any torrent does.
                    p.unchecked &= p.missing.is_empty();
                    p.missing.clear();
                    // A file it gets that isn't the one noted is checked in full, as at a restart (#393, #374).
                    let differs = p.replaced(disk, &self.inodes[p.pack]);
                    if checking || was_unavailable || ((checked || made_again || differs) && !p.unchecked) {
                        p.check(disk, &mut self.folder[p.pack], &self.inodes[p.pack], held);
                    } else if !p.unchecked {
                        // Added back with them, a file edited in place has its pieces checked again (#910).
                        p.recheck(disk, &self.inodes[p.pack], &self.stamps);
                    }
                }
                Torrent::Pack(p)
            }
        };
        self.torrents.insert(undo.id, back);
        Answer::Ok
    }

    /// The items `undo` puts back: a Delete's, every one its torrent's Deletes moved, but those an older
    /// one's entry still does (#1032).
    fn items(&self, undo: &Undo) -> Vec<usize> {
        if !undo.delete {
            return undo.items.clone();
        }
        let moved = match self.torrents.get(&undo.id) {
            Some(Torrent::Pack(p)) if undo.in_list => p.deletion.trashed(),
            _ => &undo.items,
        };
        let older = |n: &usize| self.undo.iter().any(|u| u.delete && u.id == undo.id && u.items.contains(n));
        moved.iter().copied().filter(|n| !older(n)).collect()
    }

    /// Undo of a Move to Trash, file by file (rule 9): its torrent must still be the one listed, with
    /// its files as a priority can be set. The files it puts back or finds back have the priority
    /// they had and their notes again, as does one that never moved; one that stays in the Trash keeps the
    /// priority it has now.
    fn undo_files(&mut self, undo: &Undo, previous: &[(usize, Priority, Option<usize>)]) -> Answer {
        let listed = matches!(self.torrents.get(&undo.id), Some(Torrent::Pack(p)) if !p.deleting() && !p.delete_failed() && !p.unavailable);
        if !listed || !undo.items.iter().any(|&n| self.in_trash_or_back(n)) {
            return Answer::Err;
        }
        let mut back = BTreeSet::new();
        for &n in undo.items.iter().rev() {
            let _ = self.clear_for(undo.id, n);
            if self.put_back_item(n) != Did::Stays {
                back.insert(n);
            }
        }
        // Back as the file it was: noted again as it was (#374).
        let renoted: Vec<(usize, Note)> = back
            .iter()
            .filter_map(|n| {
                let (f, inode) = self.went[n].files[0];
                self.trashed_notes.get(n).filter(|note| note.names(inode)).map(|note| (f, *note))
            })
            .collect();
        let Some(Torrent::Pack(p)) = self.torrents.get_mut(&undo.id) else { unreachable!() };
        // Back at its own path from the Trash: its stub goes (rule 6).
        for &(f, _, moved_as) in previous {
            if moved_as.is_some_and(|n| back.contains(&n)) {
                p.unstub(f);
            }
        }
        for (f, note) in renoted {
            p.noted[f] = note;
        }
        for &(f, had, moved_as) in previous {
            // A file it put back (or found back) has its priority again, and one that never moved
            // (the Trash refused it, or the Move was cut short); one that stays in the Trash keeps
            // the one it has now.
            if !moved_as.is_none_or(|n| back.contains(&n)) {
                continue;
            }
            p.set_priority(f, had);
            match had.gets() {
                // Normal again, one that never moved too: its stub goes (rule 6).
                true => drop(p.unstub(f)),
                false => drop(p.missing.remove(&f)),
            }
        }
        // It let go of their pieces as they went (ADR 0014): it's checked, which reads them, but one
        // Unchecked, of which nothing is known either way.
        if !p.unchecked {
            let pack = p.pack;
            p.asked = false;
            p.check(&mut self.disk[pack], &mut self.folder[pack], &self.inodes[pack], self.checks_held);
        }
        Answer::Ok
    }

    /// A Move to Trash's undo of torrent `id`, item `n` in the Trash and its path taken by a file the
    /// torrent's note names (its new copy, #1032): that file goes to the Trash first, closed as it goes,
    /// so the item goes back. The person's file there stays (rule 1), as does one the Trash refuses.
    /// Whether it asked the Trash, refused or not: a held gate holds the undo after that.
    fn clear_for(&mut self, id: TorrentId, n: usize) -> bool {
        let went = &self.went[&n];
        let (k, Item::File(f)) = (went.pack, went.item) else { return false };
        if !self.in_trash.iter().any(|t| t.n == n) || self.disk[k][f] == OnDisk::Absent || self.at_its_path(n) {
            return false;
        }
        let Some(Torrent::Pack(p)) = self.torrents.get(&id) else { return false };
        if !p.noted[f].names(self.inodes[k][f]) {
            return false;
        }
        if self.send_to_trash(k, Item::File(f), &[(f, self.disk[k][f], self.inodes[k][f])], false).is_none() {
            return true;
        }
        if let Some(Torrent::Pack(p)) = self.torrents.get_mut(&id) {
            p.open[f] = None;
        }
        self.disk[k][f] = OnDisk::Absent;
        true
    }

    /// Whether item `n` is in the Trash as it went, or at its path already.
    fn in_trash_or_back(&self, n: usize) -> bool {
        self.in_trash.iter().any(|t| t.n == n) || self.at_its_path(n)
    }

    /// Whether what item `n` took is at its path: the file, or the folder, that went.
    fn at_its_path(&self, n: usize) -> bool {
        let went = &self.went[&n];
        let k = went.pack;
        match went.item {
            Item::File(f) => self.disk[k][f] != OnDisk::Absent && self.inodes[k][f] == went.files[0].1,
            Item::Folder => self.folder[k] && self.folder_ids[k] == went.folder,
            // Nothing else is ever put at a stub's path: it's back only once put back.
            Item::Stub(_) => false,
        }
    }

    /// What an undo does with item `n` (rule 9), written out, and done: in the Trash with its path
    /// free, put back; at its path already, left alone; a folder whose path holds another, merged
    /// into it file by file; else it stays (another file at its path, or it's gone from the Trash).
    /// Never anything over what's at a path.
    fn put_back_item(&mut self, n: usize) -> Did {
        if self.at_its_path(n) {
            return Did::LeftAlone;
        }
        let went = self.went[&n].clone();
        let k = went.pack;
        let Some(at) = self.in_trash.iter().position(|t| t.n == n) else { return Did::Stays };
        let inode = |f: usize| went.files.iter().find(|(g, _)| *g == f).expect("a file it took").1;
        match went.item {
            Item::File(f) if self.disk[k][f] == OnDisk::Absent => {
                let t = self.in_trash.remove(at);
                self.restore(k, f, t.files[0].1, inode(f));
                self.folder[k] = true;
                Did::PutBack
            }
            Item::File(_) => Did::Stays,
            Item::Stub(f) => {
                self.in_trash.remove(at);
                // Back as it went: only a file edited to `Junk` leaves a stub with something in it.
                if let Some(p) = self.pack_torrent(k) {
                    p.stub[f] = Held::Half;
                }
                Did::PutBack
            }
            Item::Folder if !self.folder[k] => {
                let t = self.in_trash.remove(at);
                for &(f, on_disk) in &t.files {
                    self.restore(k, f, on_disk, inode(f));
                }
                (self.folder[k], self.folder_back[k], self.folder_ids[k]) = (true, true, went.folder);
                self.litter[k] |= t.litter;
                Did::PutBack
            }
            Item::Folder => {
                let mut moved = false;
                let files = std::mem::take(&mut self.in_trash[at].files);
                for (f, on_disk) in files {
                    if self.disk[k][f] == OnDisk::Absent {
                        self.restore(k, f, on_disk, inode(f));
                        moved = true;
                    } else {
                        self.in_trash[at].files.push((f, on_disk));
                    }
                }
                if self.in_trash[at].litter && !self.litter[k] {
                    (self.in_trash[at].litter, self.litter[k]) = (false, true);
                }
                Did::Merged(moved)
            }
        }
    }

    /// File `f` of pack `k` put back from the Trash: `on_disk`, the file `inode` that went. The
    /// oracle: never over a file.
    fn restore(&mut self, k: usize, f: usize, on_disk: OnDisk, inode: u32) {
        assert_eq!(self.disk[k][f], OnDisk::Absent, "an undo put file {f} of pack {k} back over one");
        self.disk[k][f] = on_disk;
        self.inodes[k][f] = inode;
        self.put_back.insert((k, f));
        self.moved.remove(&(k, f));
    }

    /// ⌘Z, held at the trash's gate once its first item is back, then killed: the items before it are
    /// done, and the undo is gone with every entry of its torrent (rule 9). A failed Delete's torrent
    /// stays listed, in Error. Whether it gets there: one refused, a selection's (its parts side by
    /// side), or one with nothing to move waits nowhere.
    fn undo_cut_short(&mut self) -> bool {
        let Some(top) = self.undo.last().cloned() else { return false };
        if top.running || self.undo.iter().rev().nth(1).is_some_and(|u| u.press == top.press) {
            return false;
        }
        if self.clone().undo_entry(top.clone()) == Answer::Err {
            return false;
        }
        let undo = self.undo.pop().expect("just found");
        let mut waits = false;
        for &n in self.items(&undo).iter().rev() {
            // Of a Move to Trash, the torrent's new copy at the path goes to the Trash first (rule 9, #1032):
            // that's its first item, refused or not, and the gate holds the next.
            if undo.files.is_some() && self.clear_for(undo.id, n) {
                waits = true;
                break;
            }
            match self.put_back_item(n) {
                Did::PutBack => {
                    waits = true;
                    break;
                }
                // Cut short within a merge: not the model's to follow.
                Did::Merged(true) => return false,
                Did::Merged(false) | Did::LeftAlone | Did::Stays => {}
            }
        }
        self.undo.retain(|u| u.id != undo.id);
        waits
    }

    /// The gate opens: each Delete waiting goes on to its end; one aborted stops after the item in
    /// flight (the rest is kept, interrupted), and what it moved goes back.
    fn release(&mut self) -> Answer {
        self.held = false;
        if self.pending.is_empty() {
            return Answer::None;
        }
        let (mut deletes, mut undos) = (Vec::new(), Vec::new());
        // The Undos are answered in the order they were asked.
        let mut pending = std::mem::take(&mut self.pending);
        let asked: Vec<TorrentId> = std::mem::take(&mut self.aborts);
        pending.sort_by_key(|p| asked.iter().position(|id| *id == p.id).unwrap_or(usize::MAX));
        let came = self.came.clone();
        for mut pending in pending {
            // A Move to Trash goes on to its end, ⌘Z or not (ADR 0015); then one ⌘Z took is undone.
            if let Some(mut run) = pending.trash.take() {
                let (id, pack) = (pending.id, pending.pack);
                while !run.left.is_empty() {
                    self.trash_next(id, pack, &mut run);
                }
                let (answer, entry) = self.trashed_files(id, run);
                match pending.aborted {
                    true => {
                        // It ends first, as any step on its torrent's lane: what it took is let go of, and
                        // the torrent starts (rule 6); then the undo runs.
                        self.reopen(Some(id));
                        self.let_go_off_and_gone(Some(id));
                        self.grant_running(Some(id));
                        deletes.push((came.iter().position(|c| *c == id), Answer::Err));
                        undos.push(entry.map_or(Answer::Ok, |entry| self.undo_entry(entry)));
                    }
                    false => {
                        self.place(id, entry);
                        deletes.push((came.iter().position(|c| *c == id), answer));
                    }
                }
                continue;
            }
            match pending.aborted {
                true => pending.kept.extend(pending.items[pending.done..].iter().copied()),
                false => {
                    while pending.done < pending.items.len() {
                        self.take(&mut pending);
                    }
                }
            }
            let id = pending.id;
            let (deleted, undone) = self.finish(pending);
            deletes.push((came.iter().position(|c| *c == id), deleted));
            undos.extend(undone);
        }
        // The Deletes, in the order they came.
        deletes.sort_by_key(|(at, _)| *at);
        self.came.clear();
        Answer::Released { deletes: deletes.into_iter().map(|(_, d)| d).collect(), undos }
    }

    /// Whether torrent `id` is being put back (#468): its aborted Delete waits at the gate to be
    /// rolled back. Every command for it is refused meanwhile, as the engine refuses them: nothing
    /// waits behind a put-back.
    fn putting_back(&self, id: TorrentId) -> bool {
        self.pending.iter().any(|w| w.id == id && w.aborted)
    }

    /// Killed with Deletes waiting: at the next start each is finished (rule 10): the rest of its
    /// files go to the Trash. One aborted isn't: the rest stays, and what undoes it is returned: its
    /// rollback goes on at the start, once librqbit has restored its torrents (#190). Either way, and
    /// for a Move to Trash cut short too, every entry of its torrent goes (rule 9).
    fn kill(&mut self) -> Vec<Undo> {
        self.held = false;
        (self.came, self.aborts) = (Vec::new(), Vec::new());
        let mut aborted = Vec::new();
        let touched: BTreeSet<TorrentId> = self.pending.iter().map(|p| p.id).collect();
        for mut pending in std::mem::take(&mut self.pending) {
            // A Move to Trash cut short is dropped (ADR 0015): what went stays in the trash, and the
            // files it set Off stay so; the start judges the torrent (rule 10). The item in flight
            // ends and nothing more is taken. The folder stays: the torrent is still listed (#993).
            if pending.trash.is_some() {
                self.undo.retain(|u| !(u.running && u.id == pending.id));
                continue;
            }
            if !pending.aborted {
                while pending.done < pending.items.len() {
                    self.take(&mut pending);
                }
                self.finish(pending);
                continue;
            }
            // Undone before it moved anything: it's as it was, as when the gate opens (`release`).
            if !pending.moved {
                // Tried again after a Delete that failed partway, the start puts back what the undo's
                // rollback was and the first try's files too: the torrent is whole (#773, settled).
                let Some(Torrent::Pack(p)) = self.torrents.get(&pending.id) else { unreachable!() };
                if p.delete_failed()
                    && let Some(i) = self.undo.iter().rposition(|u| u.id == pending.id && u.delete && u.in_list && !u.running)
                {
                    let first = self.undo.remove(i);
                    self.undo_entry(first);
                }
                let Some(Torrent::Pack(p)) = self.torrents.get_mut(&pending.id) else { unreachable!() };
                p.deletion = p.deletion.ended(false);
                continue;
            }
            // What it was taking that's still there: not the person's files it leaves (#374).
            let disk = self.disk[pending.pack];
            let left = pending.items.iter().any(|item| match item {
                Item::Folder => disk.iter().any(|d| *d != OnDisk::Absent),
                Item::File(f) => disk[*f] != OnDisk::Absent,
                Item::Stub(_) => false,
            });
            let Some(Torrent::Pack(p)) = self.torrents.get_mut(&pending.id) else { unreachable!() };
            p.deletion = p.deletion.ended(true);
            p.missing.clear();
            // What it moved can be undone, as recorded while it went.
            let entry = self.deleted(pending.id, !left);
            if !left {
                self.torrents.remove(&pending.id);
            }
            if let Some(entry) = entry {
                aborted.push(entry);
            }
        }
        self.cut_short(&touched);
        aborted
    }

    /// A crash cut short what ran on the torrents `touched`: each of their entries goes (rule 9).
    fn cut_short(&mut self, touched: &BTreeSet<TorrentId>) {
        self.undo.retain(|u| !touched.contains(&u.id));
    }

    /// Whether torrent `id` is listed: not while its Delete waits, unless an Undo aborted it.
    fn listed(&self, id: TorrentId) -> bool {
        match self.torrents.get(&id) {
            Some(Torrent::Pack(p)) if p.deleting() => self.putting_back(id),
            Some(_) => true,
            None => false,
        }
    }

    /// With its destination unavailable, it's stopped in librqbit, remembering whether it was running; none of its
    /// missing files is shown counted, as before it went (#366). It remembers them, to judge once it's back (#464).
    fn destination_gone(&mut self, pack: usize) {
        self.unavailable[pack] = true;
        let (disk, inodes) = (self.disk[pack], self.inodes[pack]);
        if let Some(p) = self.pack_torrent(pack) {
            p.unavailable = true;
            p.counts_as_recorded();
            p.went_replaced = std::array::from_fn(|f| disk[f] != OnDisk::Absent && matches!(p.noted[f], Note::Of(i, _) if i != inodes[f]));
            // Taken out of librqbit, which a partly deleted one isn't: it's stopped there.
            p.out |= !p.delete_failed();
            // What it had of a missing file stays (shown uncounted): some of it was had, so it's still
            // Missing files once back, as the engine's record keeps it (#767, `lifecycle::disk`).
            p.had_unknown = p.checking;
            p.checking = false;
            // Partly deleted, it stays unchecked while away, and once back (#645). Any other has no pieces saved:
            // it's checked once back.
            if !p.delete_failed() {
                p.unsaved |= std::mem::take(&mut p.unchecked);
            }
        }
    }

    /// The checks' gate opens: every check held goes on, and ends.
    fn release_checks(&mut self) {
        self.checks_held = false;
        let Model { disk, torrents, inodes, .. } = self;
        for t in torrents.values_mut() {
            // One being deleted has its check halted: it's due again once the Delete says how it went.
            if let Torrent::Pack(p) = t
                && !p.deleting()
                && std::mem::take(&mut p.checking)
            {
                p.checked(&disk[p.pack], &inodes[p.pack]);
            }
        }
    }

    /// Back, it's judged as a start is (rule 10): it resumes with the pieces it had, and runs if it was
    /// running, unless a file differs from its note, or the pieces weren't saved (a check or none was
    /// under way, or it wasn't checked): then it's checked. One partly deleted only says so.
    fn destination_back(&mut self, pack: usize) {
        self.unavailable[pack] = false;
        let (disk, folder, inodes, held, stamps) =
            (&mut self.disk[pack], &mut self.folder[pack], &mut self.inodes[pack], self.checks_held, &self.stamps);
        let made = &mut self.made;
        if let Some(p) = self.torrents.values_mut().find_map(|t| match t {
            Torrent::Pack(p) if p.pack == pack => Some(p),
            _ => None,
        }) {
            p.unavailable = false;
            // Set Off while it was away, one not its own no longer stops it.
            let off = p.off;
            p.dont_match.retain(|&f| !off[f]);
            // Those known missing as it went are judged as a size check judges them (#464).
            // So is a file it had or noted that isn't there (#385).
            let pieces_lost = std::mem::take(&mut p.had_unknown);
            if pieces_lost {
                (0..FILES).filter(|&f| disk[f] == OnDisk::Absent).for_each(|f| p.have[f] = Held::No);
            }
            if p.delete_failed() {
            } else if p.missing.is_empty() && !(0..FILES).any(|f| p.gone(disk, f)) {
                if pieces_lost || p.unsaved || p.unchecked || p.differs_back(disk, inodes) {
                    p.check(disk, folder, inodes, held);
                } else {
                    // One still not its own went with nothing had of it: it's downloaded (rule 3).
                    p.dont_match.clear();
                    p.resumes();
                    p.recheck(disk, inodes, stamps);
                }
            } else {
                p.size_check(disk, folder, inodes, stamps, made, held);
                // Missing files or not its own: what was saved of its pieces goes (the engine forgets it).
                if !p.missing.is_empty() || !p.dont_match.is_empty() {
                    p.unsaved = true;
                    // Not added back, each later look goes by what the last poll had.
                    match p.polled {
                        Some(polled) => p.counts_as_polled(polled),
                        None => p.recorded = Some(std::mem::replace(&mut p.have, [Held::No; FILES])),
                    }
                }
            }
        }
    }

    fn restart(&mut self) {
        // Torrents fetching info don't survive it.
        self.torrents.retain(|_, t| matches!(t, Torrent::Pack(_)));
        for t in self.torrents.values_mut() {
            let Torrent::Pack(p) = t else { continue };
            p.uncounted.clear();
            p.polled = None;
            p.counts_as_recorded();
            p.last_read = [LastRead::Never; FILES];
            // What the person asked of a check isn't kept (#757).
            p.asked = false;
            p.open = [None; FILES];
            p.out = true;
            p.granted = [false; FILES];
            // Which files were missing isn't kept (ADR 0014, #372's record gone): away, it learns of them
            // once it's back; else the start's size check finds those gone, had or noted, and what's at
            // the others' paths is the gate's to judge.
            p.missing.clear();
            // Partly in the Trash (its error comes back with it): nothing is known of what it has until
            // it's checked.
            if p.delete_failed() {
                p.reopens = false;
                p.have = [Held::No; FILES];
                continue;
            }
            // Away: none is counted till it's back, but what it had is kept: one gone is still Missing
            // files (#767), and it resumes with its pieces once it's back (rule 10), an Off file's too. Those that weren't its own aren't kept
            // either: the next Check finds them again (rule 3, #884).
            if p.unavailable {
                p.reopens = false;
                p.dont_match.clear();
                p.uncounted = (0..FILES).collect();
                continue;
            }
            // Unchecked, it stays so: nothing is known of its files till a check, which a start's size
            // check isn't, so none is missing (the glossary's Unchecked, across a restart too). Nor had:
            // its record keeps none of what librqbit said of it (`had`), so once its destination goes
            // it shows none (#689).
            let disk = self.disk[p.pack];
            if p.unchecked {
                p.have = [Held::No; FILES];
            }
            if !p.unchecked {
                let gone: Vec<usize> = (0..FILES).filter(|&f| p.gone(&disk, f)).collect();
                p.missing.extend(gone);
            }
            // Not in librqbit while it's Missing files or not checked.
            p.reopens = p.missing.is_empty() && !p.unchecked;
            // Missing files or not checked, it isn't given to librqbit at the start (#45) until it's
            // checked or Ready again: nothing makes a missing file again.
            {
                let read = read(&self.disk[p.pack]);
                // Rule 10: a file at its path that isn't as its note keeps it (another file, or written
                // since), or one it gets with no note, and it's checked in full as it's added, which notes
                // what it reads; every other one resumes with what it has. One missing a file or not
                // checked isn't added, so nothing compares it: what it has stays as it was (a file not the
                // one noted shows none of it, by its note).
                let replaced = p.unsaved || p.differs_at_start(&self.disk[p.pack], &self.inodes[p.pack], &self.stamps);
                let checked = replaced && !p.unchecked && p.missing.is_empty();
                // Not added now, it has nothing saved all the same (the start forgets it): once it's added,
                // it's checked in full.
                if replaced && !checked && !p.unchecked {
                    p.unsaved = true;
                }
                // Checked in full, its pieces are saved again.
                p.unsaved &= !checked;
                // Its files that weren't its own are found again by the check, if there's one (#374).
                p.dont_match.clear();
                // Not of a file missing: it isn't added, and what it had of it keeps it Missing files (#767).
                // A stubbed file's torrent's file is its stub, which the check reads: what it holds is had (rule 6).
                if checked {
                    let missing = &p.missing;
                    p.have = std::array::from_fn(|f| match (missing.contains(&f), p.stubbed[f]) {
                        (true, _) => p.have[f],
                        (false, true) => p.stub[f],
                        (false, false) => read[f],
                    });
                }
                // Missing files, or Unchecked, it isn't checked nor added at the start: nothing is found of
                // its own, and every note stays, that of a file replaced by hand (#663) and that of a missing
                // one (#701), which only an add drops: it's missing again at the next start.
                if replaced && p.missing.is_empty() && !p.unchecked {
                    // Of what it reads, rule 2 of ADR 0015 judges each file (#374).
                    let (disk, inodes) = (self.disk[p.pack], self.inodes[p.pack]);
                    p.judge(&disk, &inodes, false);
                }
            }
        }
    }

    /// What the engine must show once it has settled.
    fn view(&self) -> View {
        let needs = self
            .torrents
            .iter()
            .filter_map(|(&id, t)| match t {
                Torrent::Pack(p) => p.needs(&self.disk[p.pack]).map(|bytes| (id, bytes)),
                Torrent::Magnet => None,
            })
            .collect();
        let torrents = self
            .torrents
            .iter()
            .filter(|(id, _)| self.listed(**id))
            .map(|(&id, t)| match t {
                Torrent::Magnet => Listed {
                    id,
                    status: Status::FetchingInfo,
                    progress_bytes: None,
                    files: Vec::new(),
                    numbered: Vec::new(),
                    leaves: BTreeSet::new(),
                },
                Torrent::Pack(p) => {
                    // A Move to Trash held at the gate shows its files as clients see a step's effect:
                    // those asked Off while it runs; once a ⌘Z waits for it (ADR 0015), the priorities
                    // its undo gives back, none of a file counted till it's back.
                    let mut shown = p.clone();
                    for w in self.pending.iter().filter(|w| w.id == id) {
                        let Some(run) = &w.trash else { continue };
                        match w.aborted {
                            false => run.asked.iter().for_each(|&f| shown.set_priority(f, Priority::Off)),
                            true => {
                                for &(f, had) in &run.previous {
                                    shown.set_priority(f, had);
                                    if self.disk[p.pack][f] == OnDisk::Absent {
                                        shown.have[f] = Held::No;
                                    }
                                }
                            }
                        }
                    }
                    // Its status is the lifecycle's own, which the projection leaves alone.
                    let status = p.status();
                    let p = &shown;
                    let (disk, inodes) = (&self.disk[p.pack], &self.inodes[p.pack]);
                    let facts = p.counting(disk, inodes);
                    let torrent =
                        counting::Torrent { halted: facts.halted, check: facts.check, librqbit: facts.librqbit, files: &facts.files };
                    let counted = counting::counted(&torrent);
                    // How far a check has got isn't the model's to say (it passes none read).
                    let progress_bytes = counted.progress.bytes();
                    // Listed again as it was while its aborted Delete is undone: its details come once it's back.
                    let files = match p.deleting() {
                        true => Vec::new(),
                        false => (0..self.count[p.pack])
                            .map(|f| {
                                (
                                    p.priority(f),
                                    !p.unavailable && p.missing.contains(&f),
                                    !self.unavailable[p.pack] && self.disk[p.pack][f] != OnDisk::Absent && !p.stubbed[f],
                                )
                            })
                            .collect(),
                    };
                    Listed {
                        id,
                        status,
                        progress_bytes,
                        files,
                        numbered: if p.deleting() { Vec::new() } else { vec![!facts.halted; self.count[p.pack]] },
                        // Not while its files are away, its Delete waits (no details are listed), or a check is due, under way
                        // or cancelled: what each note names then is a race with the check no status shows (the SUT's side says the same).
                        leaves: if self.unavailable[p.pack] || p.checking || p.unchecked || p.deleting() {
                            BTreeSet::new()
                        } else {
                            p.leaves(disk, inodes).into_iter().filter(|&f| !p.off[f]).collect()
                        },
                    }
                }
            })
            .collect();
        let mut trashed: Vec<(usize, usize)> = self.in_trash.iter().flat_map(|t| t.files.iter().map(|&(f, _)| (t.pack, f))).collect();
        trashed.sort();
        let parts = self.undo.iter().map(|u| {
            let id = u.id;
            let action = match (u.delete, &u.files) {
                _ if u.place.is_some() => proto::UndoAction::PlaceFiles { count: u.place.as_ref().map_or(0, |(files, _)| files.len()) },
                _ if u.priority.is_some() => proto::UndoAction::SetPriority { count: 1 },
                (_, Some(files)) if u.running => proto::UndoAction::TrashFiles { count: files.len() },
                (_, Some(_)) => proto::UndoAction::TrashFiles { count: u.items.len() },
                (true, None) => proto::UndoAction::Delete,
                (false, None) => proto::UndoAction::Remove,
            };
            let name = match &u.back {
                Torrent::Pack(p) => named(p.pack, self.dotted),
                Torrent::Magnet => MAGNET_HASH.to_owned(),
            };
            (u.press, proto::Undoable { seq: 0, action, torrents: vec![proto::Named { id, name }] })
        });
        // A press's parts are one entry, by torrent id; a Delete if any part is one.
        let mut undo: Vec<(u64, proto::Undoable)> = Vec::new();
        for (press, part) in parts {
            match undo.last_mut() {
                Some((last, entry)) if *last == press => {
                    if part.action == proto::UndoAction::Delete {
                        entry.action = part.action;
                    }
                    entry.torrents.extend(part.torrents);
                    entry.torrents.sort_by_key(|t| t.id);
                }
                Some(_) | None => undo.push((press, part)),
            }
        }
        let undo = undo.into_iter().map(|(_, u)| u).collect();
        // Nothing of a pack is staged by a move in either place.
        let (away, staged) = (self.away, [false; PACKS]);
        View {
            torrents,
            needs,
            disk: self.disk,
            trashed,
            folder: self.folder,
            mine: self.mine,
            litter: self.litter,
            undo,
            away,
            staged,
            aside: self.aside,
        }
    }
}

/// What librqbit reads of a pack's files: each at its path, as `disk` says; nothing in the Trash.
fn read(disk: &[OnDisk; FILES]) -> [Held; FILES] {
    std::array::from_fn(|f| disk[f].held())
}

/// The pack as it was before its first Delete: nothing of it in the trash.
fn whole(p: &Pack) -> Pack {
    Pack { deletion: Deletion::Whole, ..p.clone() }
}

/// What brings back the pack its Deletes moved files of: whole again, with what librqbit had when
/// the first started (checking, if it was then), and its record (what's wanted, its priorities) as
/// it is.
fn before_delete(p: &Pack) -> Pack {
    // Partly deleted or deleted, it's never being checked now: only the stash says it was.
    let have = p.deletion.stash().map_or(p.have, |stash| stash.have);
    let checking = p.deletion.stash().is_some_and(|stash| stash.checking);
    Pack { have, checking, missing: BTreeSet::new(), unavailable: false, ..whole(p) }
}

/// Why the pack's destination can't be reached while it's unavailable, with the case's dir as `/`.
fn folder_missing(pack: usize) -> Unavailable {
    Unavailable::FolderMissing { path: AbsolutePath::new(destination(&proto::platform::test_path("/"), pack)).unwrap() }
}

/// What the pack's .torrent calls it.
fn named(pack: usize, dotted: bool) -> String {
    if dotted && pack == 1 { "./pack1/.".into() } else { format!("pack{pack}") }
}

/// The pack whose .torrent calls it `name`.
fn pack_named(name: &str) -> Option<usize> {
    name.trim_start_matches("./").trim_end_matches("/.").strip_prefix("pack")?.parse().ok()
}

/// What's compared after every step.
#[derive(Debug, PartialEq)]
struct View {
    torrents: Vec<Listed>,
    /// What each torrent still needs on its disk, by id: those that need something.
    needs: BTreeMap<TorrentId, u64>,
    disk: [[OnDisk; FILES]; PACKS],
    trashed: Vec<(usize, usize)>,
    /// Each pack's folder, its `mine.txt` and its `.DS_Store` are there (wherever its destination
    /// is).
    folder: [bool; PACKS],
    mine: [bool; PACKS],
    litter: [bool; PACKS],
    /// The undo stack, oldest first: running steps and done ones.
    undo: Vec<proto::Undoable>,
    /// What's at each pack's file paths at its other place.
    away: [[OnDisk; FILES]; PACKS],
    /// Something of each pack is staged by a move in either place: never, outside a move.
    staged: [bool; PACKS],
    /// What's at each pack's files' other paths in its folder (#358).
    aside: [[OnDisk; FILES]; PACKS],
}

impl View {
    /// As far as this system's drives tell: on NTFS a file with a byte written takes 64 KiB at least, more than a file
    /// here is long, so one of zeros takes all its room whether they were written or not.
    fn told(mut self) -> Self {
        if cfg!(windows) {
            self.needs.clear();
            let all = [&mut self.disk, &mut self.away, &mut self.aside];
            all.into_iter().flatten().flatten().filter(|on| **on == OnDisk::Zeros).for_each(|on| *on = OnDisk::Sparse);
        }
        self
    }
}

#[derive(Debug, PartialEq)]
struct Listed {
    id: TorrentId,
    status: Status,
    /// None while it's halted (ADR 0015, rule 3): never a number.
    progress_bytes: Option<u64>,
    /// Each file's priority, whether it's marked missing, and whether it's on disk, by index.
    files: Vec<(Priority, bool, bool)>,
    /// Whether the pane shows a number for each file, by index: none of any while it's halted (Q1 of
    /// ADR 0015 step 6).
    numbered: Vec<bool>,
    /// The files a Delete leaves where they are, as its last check (or a grant since) found them not
    /// its own (the record's `theirs`): compared so a step waits for a check no status shows, such as
    /// one a grant starts once the torrent runs again (#691). Not one whose note names the file at its
    /// path now, which a Delete takes all the same: Phantom's own, made where the person's was deleted
    /// by hand, is left in `theirs` or not as a check does or doesn't run since, which a race decides
    /// (#725).
    leaves: BTreeSet<usize>,
}

struct EngineModel;

impl ReferenceStateMachine for EngineModel {
    type State = Model;
    type Transition = Step;

    fn init_state() -> BoxedStrategy<Model> {
        let count = prop_oneof![Just([FILES; PACKS]), Just([FILES, 1])];
        (count, proptest::bool::weighted(0.3)).prop_map(|(count, dotted)| Model { dotted, ..Model::start(count) }).boxed()
    }

    fn transitions(model: &Model) -> BoxedStrategy<Step> {
        // The torrents listed, and an id no torrent has.
        let ids: Vec<TorrentId> = model.torrents.keys().copied().chain([model.next_id]).collect();
        let id = proptest::sample::select(ids);
        let pack = 0..PACKS;
        let file = 0..FILES;
        let priority = any_priority();
        // Two listed torrents make a selection possible: adds come more often until then.
        let few = model.torrents.keys().filter(|id| model.listed(**id)).count() < 2;
        let mut steps: Vec<(u32, BoxedStrategy<Step>)> = vec![
            (
                if few { 12 } else { 3 },
                (proptest::option::weighted(0.85, pack.clone()), any::<bool>())
                    .prop_map(|(pack, paused)| Step::Add { pack, paused })
                    .boxed(),
            ),
            (1, (pack.clone(), 0..odd::REFUSED.len()).prop_map(|(pack, which)| Step::AddRefused { pack, which }).boxed()),
            (2, id.clone().prop_map(Step::Pause).boxed()),
            (2, id.clone().prop_map(Step::Resume).boxed()),
            (2, id.clone().prop_map(Step::Check).boxed()),
            (2, id.clone().prop_map(Step::Move).boxed()),
            (1, id.clone().prop_map(Step::CancelCheck).boxed()),
            (1, id.clone().prop_map(Step::Remove).boxed()),
            (2, id.clone().prop_map(Step::Delete).boxed()),
            (3, (id.clone(), file.clone(), priority).prop_map(|(id, file, priority)| Step::SetPriority { id, file, priority }).boxed()),
            (
                3,
                (id.clone(), proptest::sample::subsequence((0..FILES).collect::<Vec<_>>(), 1..=FILES))
                    .prop_map(|(id, files)| Step::TrashFiles { id, files })
                    .boxed(),
            ),
            (3, (pack.clone(), file.clone()).prop_map(|(pack, file)| Step::DeleteFile { pack, file }).boxed()),
            (3, (pack.clone(), file.clone()).prop_map(|(pack, file)| Step::PutBack { pack, file }).boxed()),
            (1, (pack.clone(), file.clone()).prop_map(|(pack, file)| Step::Overwrite { pack, file }).boxed()),
            (
                3,
                (pack.clone(), file.clone(), prop_oneof![Just(OnDisk::Half), Just(OnDisk::Junk), Just(OnDisk::Zeros), Just(OnDisk::Empty)])
                    .prop_map(|(pack, file, what)| Step::Put { pack, file, what })
                    .boxed(),
            ),
            (
                1,
                (pack.clone(), file.clone(), prop_oneof![Just(OnDisk::Valid), Just(OnDisk::Other)])
                    .prop_map(|(pack, file, what)| Step::PutAway { pack, file, what })
                    .boxed(),
            ),
            (1, pack.clone().prop_map(|pack| Step::Relocate { pack }).boxed()),
            // An edit in place is told by nothing but a check: what librqbit trusts of the file until one is its
            // own to say (a Move, a Delete's undo, a restart each trust the pieces saved). So it comes with its
            // check (ADR 0015's scenario: a noted file edited in place, then Check).
            (1, pack.clone().prop_map(|pack| Step::DestinationGone { pack }).boxed()),
            (2, pack.clone().prop_map(|pack| Step::DestinationBack { pack }).boxed()),
            (1, Just(Step::Restart).boxed()),
            (2, proptest::option::of((pack.clone(), proptest::option::of(0..FILES))).prop_map(Step::Refuse).boxed()),
            (2, pack.clone().prop_map(|pack| Step::WriteMine { pack }).boxed()),
            (1, pack.clone().prop_map(|pack| Step::WriteLitter { pack }).boxed()),
            (1, Just(Step::HoldChecks).boxed()),
            (2, Just(Step::ReleaseChecks).boxed()),
            (1, Just(Step::HoldTrash).boxed()),
            (2, Just(Step::ReleaseTrash).boxed()),
            (1, Just(Step::EmptyTrash).boxed()),
        ];
        // A selection's Remove or Delete (#235): two torrents or more, one press.
        let listed: Vec<TorrentId> = model.torrents.keys().copied().filter(|id| model.listed(*id)).collect();
        if listed.len() >= 2 {
            let n = listed.len();
            steps.push((
                8,
                (proptest::sample::subsequence(listed, 2..=n), any::<bool>())
                    .prop_map(|(ids, delete)| Step::Selection { delete, ids })
                    .boxed(),
            ));
        }
        // A file taken out of the trash by hand, in the trash's turn.
        let in_trash: Vec<(usize, usize)> =
            model.in_trash.iter().filter_map(|t| if let Item::File(f) = t.item { Some((t.pack, f)) } else { None }).collect();
        if !in_trash.is_empty() {
            steps.push((2, proptest::sample::select(in_trash).prop_map(|(pack, file)| Step::EmptyOne { pack, file }).boxed()));
        }
        // Undo, more often once there's something to undo; and one a crash cuts short.
        steps.push((if model.undo.is_empty() { 1 } else { 5 }, Just(Step::Undo).boxed()));
        if !model.undo.is_empty() {
            steps.push((6, Just(Step::UndoCutShort).boxed()));
        }
        // What's at the path of an item in the trash: Finder's Put Back (the item at its path already),
        // or a file written there by hand (FillPath: something else at its path).
        let at_paths: Vec<(usize, Option<usize>)> = model
            .in_trash
            .iter()
            .filter_map(|t| match t.item {
                Item::File(f) => Some((t.pack, Some(f))),
                Item::Folder => Some((t.pack, None)),
                Item::Stub(_) => None,
            })
            .collect();
        if !at_paths.is_empty() {
            let by_hand = proptest::sample::select(at_paths.clone()).prop_map(|(pack, file)| Step::PutBackByHand { pack, file });
            steps.push((3, by_hand.boxed()));
            let files: Vec<(usize, usize)> = at_paths.iter().filter_map(|&(k, f)| Some((k, f?))).collect();
            if !files.is_empty() {
                let fill = (proptest::sample::select(files), any::<bool>()).prop_map(|((pack, file), valid)| match valid {
                    true => Step::PutBack { pack, file },
                    false => Step::Overwrite { pack, file },
                });
                steps.push((3, fill.boxed()));
            }
            // And ⌘Z right after, or a crash cutting it short, so each of rule 9's rows is reached.
            let then = prop_oneof![Just(Step::Undo), Just(Step::UndoCutShort)];
            let paired = (proptest::sample::select(at_paths), any::<bool>(), then).prop_map(|((pack, file), by_hand, then)| {
                let first = match (file, by_hand) {
                    (Some(file), false) => Step::Overwrite { pack, file },
                    // Another folder at a folder item's path: the undo merges into it.
                    (None, false) => Step::Overwrite { pack, file: 0 },
                    (file, true) => Step::PutBackByHand { pack, file },
                };
                Step::Burst(vec![first, then])
            });
            steps.push((10, paired.boxed()));
        }
        // The rarer states, reached more often: a Delete into a held trash, a stop or a crash
        // while one waits, and a partial Delete's drive going and coming back.
        let packs: Vec<(TorrentId, &Pack)> = model
            .torrents
            .iter()
            .filter_map(|(id, t)| match t {
                Torrent::Pack(p) => Some((*id, p)),
                Torrent::Magnet => None,
            })
            .collect();
        // The trash held, on the way to all of these.
        if !model.held && !packs.is_empty() {
            steps.push((6, Just(Step::HoldTrash).boxed()));
        }
        // A held Delete that moves nothing: the trash refusing a pack's folder whole.
        if model.held && model.pending.is_empty() {
            steps.push((2, pack.clone().prop_map(|pack| Step::Refuse(Some((pack, None)))).boxed()));
        }
        // A Delete into a held trash going file by file, so one aborted or cut short is partial.
        let whole: Vec<usize> = packs.iter().map(|(_, p)| p.pack).filter(|&k| !model.mine[k] && !model.unavailable[k]).collect();
        if model.held && !whole.is_empty() {
            steps.push((4, proptest::sample::select(whole).prop_map(|pack| Step::WriteMine { pack }).boxed()));
        }
        // Into a held trash, one Delete or several, each of its own torrent (#190).
        // The check is of the torrent whose pack is edited: one of another pack says nothing of it.
        let editable: Vec<(TorrentId, usize)> =
            packs.iter().filter(|(_, p)| !p.deleting() && !p.unavailable).map(|(id, p)| (*id, p.pack)).collect();
        if !editable.is_empty() {
            steps.push((
                2,
                (proptest::sample::select(editable), 0..FILES)
                    .prop_map(|((id, pack), file)| Step::Burst(vec![Step::Edit { pack, file }, Step::Check(id)]))
                    .boxed(),
            ));
        }
        // Rule 10: a file edited in place while librqbit isn't writing its torrent (stopped, or seeding
        // as it was), then a stop or a crash: the start checks it, as nothing noted it since.
        let still: Vec<usize> =
            packs.iter().filter(|(_, p)| !p.deleting() && !p.unavailable && (!p.runs() || p.complete())).map(|(_, p)| p.pack).collect();
        if !still.is_empty() {
            steps.push((
                3,
                (proptest::sample::select(still.clone()), 0..FILES, any::<bool>())
                    .prop_map(|(pack, file, crash)| {
                        Step::Burst(vec![Step::Edit { pack, file }, if crash { Step::Kill } else { Step::Restart }])
                    })
                    .boxed(),
            ));
        }
        // Or the destination going after it (rule 10 for a destination that's back): its files differ from
        // their notes once it's back, and it's checked.
        if !still.is_empty() {
            steps.push((
                3,
                (proptest::sample::select(still.clone()), 0..FILES)
                    .prop_map(|(pack, file)| Step::Burst(vec![Step::Edit { pack, file }, Step::DestinationGone { pack }]))
                    .boxed(),
            ));
        }
        // Or a Move or a Remove after it (rules 5 and 10, #910): added back with its pieces at the Move's end
        // or the Remove's ⌘Z, only the edited file's pieces are checked again.
        let still_ids: Vec<(TorrentId, usize)> = packs
            .iter()
            .filter(|(_, p)| !p.deleting() && !p.delete_failed() && !p.unavailable && (!p.runs() || p.complete()) && model.movable(p.pack))
            .map(|(id, p)| (*id, p.pack))
            .collect();
        if !still_ids.is_empty() {
            steps.push((
                3,
                (proptest::sample::select(still_ids), 0..FILES, any::<bool>())
                    .prop_map(|((id, pack), file, moves)| {
                        Step::Burst(vec![Step::Edit { pack, file }, if moves { Step::Move(id) } else { Step::Remove(id) }])
                    })
                    .boxed(),
            ));
        }
        // Or a Resume after it, its torrent stopped (rule 10, #1501): the edited file's pieces are checked again before
        // librqbit runs it.
        let stopped: Vec<(TorrentId, usize)> = packs
            .iter()
            .filter(|(_, p)| !p.deleting() && !p.delete_failed() && !p.unavailable && !p.running && !p.checking)
            .map(|(id, p)| (*id, p.pack))
            .collect();
        if !stopped.is_empty() {
            steps.push((
                3,
                (proptest::sample::select(stopped), 0..FILES)
                    .prop_map(|((id, pack), file)| Step::Burst(vec![Step::Edit { pack, file }, Step::Resume(id)]))
                    .boxed(),
            ));
        }
        // Or the file that stopped it set Off after it (#1929): it starts, its edited file checked again first.
        let stopping: Vec<(TorrentId, usize, usize)> = packs
            .iter()
            .filter(|(_, p)| !p.deleting() && !p.delete_failed() && !p.unavailable && !p.checking)
            .flat_map(|(id, p)| p.dont_match.iter().chain(&p.missing).map(|&f| (*id, p.pack, f)))
            .collect();
        if !stopping.is_empty() {
            steps.push((
                3,
                (proptest::sample::select(stopping), 0..FILES)
                    .prop_map(|((id, pack, stops), file)| {
                        Step::Burst(vec![Step::Edit { pack, file }, Step::SetPriority { id, file: stops, priority: Priority::Off }])
                    })
                    .boxed(),
            ));
        }
        // A crash at any step.
        steps.push((2, Just(Step::Kill).boxed()));
        let listed_packs: Vec<TorrentId> = packs.iter().filter(|(_, p)| !p.deleting()).map(|(id, _)| *id).collect();
        if model.held && !listed_packs.is_empty() {
            steps.push((10, proptest::sample::select(listed_packs.clone()).prop_map(Step::Delete).boxed()));
        }
        // Or a Move to Trash, which ⌘Z waits for and a crash drops (ADR 0015).
        if model.held && model.pending.is_empty() && !listed_packs.is_empty() {
            steps.push((
                4,
                (proptest::sample::select(listed_packs.clone()), proptest::sample::subsequence((0..FILES).collect::<Vec<_>>(), 1..=FILES))
                    .prop_map(|(id, files)| Step::TrashFiles { id, files })
                    .boxed(),
            ));
        }
        // One that crashes once its files went (#1502).
        if !model.held && model.pending.is_empty() && !listed_packs.is_empty() {
            let files = proptest::sample::subsequence((0..FILES).collect::<Vec<_>>(), 1..=FILES);
            let crashed = (proptest::sample::select(listed_packs.clone()), files).prop_map(|(id, files)| Step::TrashCrashed { id, files });
            steps.push((4, crashed.boxed()));
        }
        // Less often once one is aborted: what's asked of it next is the rarer case.
        if !model.pending.is_empty() {
            let often = if model.pending.iter().any(|p| p.aborted) { 2 } else { 4 };
            steps.push((often, Just(Step::Kill).boxed()));
            steps.push((often, Just(Step::Restart).boxed()));
        } else if missing_any(model) {
            // A crash while a file is missing: nothing of which was missing is kept (ADR 0014), and the
            // start judges what's at its path then by the gate. Often with the person's file put there
            // just before, which no size check has seen.
            steps.push((4, Just(Step::Kill).boxed()));
            let missing: Vec<(usize, usize)> = packs.iter().flat_map(|(_, p)| p.missing.iter().map(|&f| (p.pack, f))).collect();
            steps.push((
                4,
                proptest::sample::select(missing)
                    .prop_map(|(pack, file)| Step::Burst(vec![Step::Overwrite { pack, file }, Step::Kill]))
                    .boxed(),
            ));
        }
        // A Move once a Check or a Resume of a torrent missing a file has begun (CheckDue, Checking,
        // held at the checks' gate), or been cancelled (Unchecked): those phases don't list what's
        // missing, and the Move must still not go on without it (ADR 0014, #633). Often with a file
        // deleted by hand just before, so the torrent is missing it, and sometimes another put back
        // first, so the check is of a file put back while one is still gone.
        let movable: Vec<(TorrentId, usize)> = packs
            .iter()
            .filter(|(_, p)| !p.deleting() && !p.delete_failed() && !p.unavailable && model.movable(p.pack))
            .map(|(id, p)| (*id, p.pack))
            .collect();
        // #517: the folder moved in Finder, then the torrent moved there. Sometimes a file of the person's
        // put at the old place between, which is then left where it is.
        if !movable.is_empty() && !model.checks_held && model.pending.is_empty() {
            let relocate = (proptest::sample::select(movable.clone()), proptest::option::of(0..FILES)).prop_map(|((id, pack), file)| {
                let put = file.map(|file| Step::Put { pack, file, what: OnDisk::Junk });
                Step::Burst([vec![Step::Relocate { pack }], put.into_iter().collect(), vec![Step::Move(id)]].concat())
            });
            steps.push((3, relocate.boxed()));
        }
        // The clash dialog answered: a file of the person's put at the new place first, or not (then
        // the answer has nothing to answer, or whatever earlier steps put there).
        if !movable.is_empty() && !model.checks_held && model.pending.is_empty() {
            let answered = (
                proptest::sample::select(movable.clone()),
                proptest::option::of((0..FILES, prop_oneof![Just(OnDisk::Valid), Just(OnDisk::Other)])),
                any::<bool>(),
                proptest::sample::subsequence((0..FILES).collect::<Vec<_>>(), 0..=FILES),
            )
                .prop_map(|((id, pack), put, replace, other)| {
                    let rest = if replace { proto::Clash::Replace } else { proto::Clash::UseExisting };
                    let choice = Chose { rest, files: other.into_iter().collect() };
                    let put = put.map(|(file, what)| Step::PutAway { pack, file, what });
                    Step::Burst(put.into_iter().chain([Step::MoveAnswered { id, choice }]).collect())
                });
            steps.push((3, answered.boxed()));
        }
        if !movable.is_empty() && !model.checks_held && model.pending.is_empty() {
            let then_move = (proptest::sample::select(movable), proptest::option::of(0..FILES), any::<bool>(), 0..8usize).prop_map(
                |((id, pack), file, put_back, how)| {
                    let begin = if how % 2 == 0 { Step::Check(id) } else { Step::Resume(id) };
                    let mut burst: Vec<Step> = Vec::new();
                    if let Some(file) = file {
                        let other = (file + 1) % FILES;
                        burst.push(Step::DeleteFile { pack, file });
                        if put_back {
                            burst.extend([Step::DeleteFile { pack, file: other }, Step::PutBack { pack, file: other }]);
                        }
                    }
                    burst.extend(match how / 2 {
                        0 => vec![begin, Step::Move(id)],
                        1 => vec![Step::HoldChecks, begin, Step::CancelCheck(id), Step::ReleaseChecks, Step::Move(id)],
                        // Missing files, moved: the missing one stays missing at the new place (rule 7).
                        3 => vec![Step::Move(id)],
                        _ => vec![Step::HoldChecks, begin, Step::Move(id), Step::ReleaseChecks],
                    });
                    Step::Burst(burst)
                },
            );
            steps.push((6, then_move.boxed()));
        }
        // #358: files placed at their other paths in their folder, file by file (rule 7). Sometimes the
        // person's file put at a new path first (a clash: asked, or answered), or the torrent's own moved
        // there in Finder first (found by its note, Q2); or a crash at a point the Place writes ahead.
        let placeable: Vec<(TorrentId, usize)> = packs
            .iter()
            .filter(|(_, p)| !p.deleting() && !p.delete_failed() && !p.unavailable && model.placeable(p.pack))
            .map(|(id, p)| (*id, p.pack))
            .collect();
        if !placeable.is_empty() && !model.checks_held && model.pending.is_empty() && !model.held {
            let files = || proptest::sample::subsequence((0..FILES).collect::<Vec<_>>(), 1..=FILES);
            let place = (
                proptest::sample::select(placeable.clone()),
                files(),
                proptest::option::of((0..FILES, prop_oneof![Just(OnDisk::Valid), Just(OnDisk::Other)])),
                proptest::option::of(0..FILES),
                proptest::option::of((any::<bool>(), proptest::sample::subsequence((0..FILES).collect::<Vec<_>>(), 0..=FILES))),
            )
                .prop_map(|((id, pack), files, put, moved, replace)| {
                    let mut burst = Vec::new();
                    burst.extend(moved.map(|file| Step::MoveAside { pack, file }));
                    burst.extend(put.map(|(file, what)| Step::PutAside { pack, file, what }));
                    let choice = replace.map(|(r, other)| Chose {
                        rest: if r { proto::Clash::Replace } else { proto::Clash::UseExisting },
                        files: other.into_iter().collect(),
                    });
                    burst.push(Step::Place { id, files, choice });
                    Step::Burst(burst)
                });
            steps.push((10, place.boxed()));
            let crashed = (proptest::sample::select(placeable), files(), any::<bool>())
                .prop_map(|((id, _), files, once_moved)| Step::PlaceCrashed { id, files, once_moved });
            steps.push((4, crashed.boxed()));
        }
        // And its ⌘Z, sometimes with the person's file put at an old path first, which refuses it.
        if let Some(Torrent::Pack(p)) = model.undo.last().filter(|u| u.place.is_some()).map(|u| &u.back)
            && !model.held
            && model.pending.is_empty()
            && !model.checks_held
        {
            let pack = p.pack;
            let undo =
                proptest::option::weighted(0.25, (0..FILES, prop_oneof![Just(OnDisk::Valid), Just(OnDisk::Other)])).prop_map(move |put| {
                    Step::Burst(put.map(|(file, what)| Step::PutAside { pack, file, what }).into_iter().chain([Step::Undo]).collect())
                });
            steps.push((8, undo.boxed()));
        }
        // ⌘Z while the Delete on top waits: it's aborted (#190).
        if model.undo.last().is_some_and(|u| u.running) && !model.checks_held {
            steps.push((30, Just(Step::Undo).boxed()));
        }
        // The way there: the trash held, and a Delete into it.
        if !model.held && model.pending.is_empty() && !listed_packs.is_empty() {
            let hold_and_delete =
                proptest::sample::select(listed_packs.clone()).prop_map(|id| Step::Burst(vec![Step::HoldTrash, Step::Delete(id)]));
            steps.push((6, hold_and_delete.boxed()));
        }
        // ⌘Z on it, and at once what's asked of its torrent next, which is refused while it's put
        // back (#468): nothing waits behind a put-back.
        if let Some(u) = model.undo.last()
            && u.running
            && !model.checks_held
        {
            let burst = proptest::collection::vec(asked_of(u.id), 1..=3).prop_map(|asked| Step::Burst([vec![Step::Undo], asked].concat()));
            steps.push((30, burst.boxed()));
        }
        // And what's asked of its torrent meanwhile, refused too.
        let aborted: Vec<TorrentId> = model.pending.iter().filter(|p| p.aborted).map(|p| p.id).collect();
        if !aborted.is_empty() {
            steps.push((20, proptest::sample::select(aborted).prop_flat_map(asked_of).boxed()));
            // And the gate opening on its rollback.
            steps.push((15, Just(Step::ReleaseTrash).boxed()));
        }
        // On the way to a partial Delete: a file of the user's beside a torrent's (so its files go
        // one by one), and one of them refused.
        let listed: Vec<usize> = packs.iter().map(|(_, p)| p.pack).collect();
        let bare: Vec<usize> = listed.iter().copied().filter(|&k| !model.mine[k] && !model.unavailable[k]).collect();
        if !bare.is_empty() {
            steps.push((2, proptest::sample::select(bare).prop_map(|pack| Step::WriteMine { pack }).boxed()));
        }
        let beside: Vec<usize> =
            listed.iter().copied().filter(|&k| model.mine[k] && !matches!(model.refusing, Some((r, Some(_))) if r == k)).collect();
        if !beside.is_empty() && model.pending.is_empty() {
            let refuse = (proptest::sample::select(beside), 0..FILES).prop_map(|(pack, f)| Step::Refuse(Some((pack, Some(f)))));
            steps.push((3, refuse.boxed()));
        }
        // A destination that went comes back, which checks the torrent again, one not checked too.
        let away: Vec<usize> = (0..PACKS).filter(|&k| model.unavailable[k]).collect();
        if !away.is_empty() {
            steps.push((5, proptest::sample::select(away).prop_map(|pack| Step::DestinationBack { pack }).boxed()));
        }
        // Then its Delete.
        let primed: Vec<TorrentId> = packs
            .iter()
            .filter(|(_, p)| model.mine[p.pack] && !p.delete_failed() && matches!(model.refusing, Some((r, Some(_))) if r == p.pack))
            .map(|(id, _)| *id)
            .collect();
        if !primed.is_empty() && model.pending.is_empty() {
            steps.push((6, proptest::sample::select(primed).prop_map(Step::Delete).boxed()));
        }
        // A check held, cancelled, or one cancelled checked again, and a restart that finds it
        // Unchecked.
        let checking: Vec<TorrentId> = packs.iter().filter(|(_, p)| p.checking).map(|(id, _)| *id).collect();
        if !checking.is_empty() {
            steps.push((10, proptest::sample::select(checking.clone()).prop_map(Step::CancelCheck).boxed()));
            // A Delete halts the check, and moves nothing when the trash refuses a pack's folder
            // whole (held at its gate, or not): the check is due again, never Ready.
            let checking_packs: Vec<usize> = packs.iter().filter(|(_, p)| p.checking).map(|(_, p)| p.pack).collect();
            steps.push((10, proptest::sample::select(checking_packs).prop_map(|pack| Step::Refuse(Some((pack, None)))).boxed()));
            let refused: Vec<TorrentId> = packs
                .iter()
                .filter(|(_, p)| p.checking && !model.mine[p.pack] && model.refusing == Some((p.pack, None)))
                .map(|(id, _)| *id)
                .collect();
            if !refused.is_empty() {
                steps.push((24, proptest::sample::select(refused).prop_map(Step::Delete).boxed()));
            }
            steps.push((3, proptest::sample::select(checking).prop_map(Step::Delete).boxed()));
        }
        let unchecked: Vec<TorrentId> = packs.iter().filter(|(_, p)| p.unchecked).map(|(id, _)| *id).collect();
        if !unchecked.is_empty() {
            let one = proptest::sample::select(unchecked);
            steps.push((3, one.clone().prop_map(Step::Check).boxed()));
            steps.push((3, one.clone().prop_map(Step::Resume).boxed()));
            steps.push((3, one.clone().prop_map(Step::Pause).boxed()));
            steps.push((2, one.clone().prop_map(Step::Delete).boxed()));
            let priority = any_priority();
            steps.push((
                4,
                (one.clone(), 0..FILES, priority).prop_map(|(id, file, priority)| Step::SetPriority { id, file, priority }).boxed(),
            ));
            // Its destination going and coming back checks it again.
            let packs_unchecked: Vec<usize> = packs.iter().filter(|(_, p)| p.unchecked && !p.unavailable).map(|(_, p)| p.pack).collect();
            if !packs_unchecked.is_empty() {
                steps.push((3, proptest::sample::select(packs_unchecked).prop_map(|pack| Step::DestinationGone { pack }).boxed()));
            }
            steps.push((12, Just(Step::ReleaseChecks).boxed()));
            steps.push((12, Just(Step::Restart).boxed()));
        }
        if packs.is_empty() {
            steps.push((4, (0..PACKS, any::<bool>()).prop_map(|(pack, paused)| Step::Add { pack: Some(pack), paused }).boxed()));
        }
        // A file set Off, deleted by hand or not, its torrent checked, which mustn't make it again
        // nor lose it, and set Normal again (#67).
        let ids: Vec<TorrentId> = packs.iter().map(|(id, _)| *id).collect();
        if !ids.is_empty() {
            let off =
                (proptest::sample::select(ids), 0..FILES).prop_map(|(id, file)| Step::SetPriority { id, file, priority: Priority::Off });
            steps.push((3, off.boxed()));
        }
        let off: Vec<(TorrentId, usize)> =
            packs.iter().flat_map(|(id, p)| (0..FILES).filter(|&f| p.off[f]).map(move |f| (*id, f))).collect();
        if !off.is_empty() {
            let normal = proptest::sample::select(off).prop_map(|(id, file)| Step::SetPriority { id, file, priority: Priority::Normal });
            steps.push((3, normal.boxed()));
        }
        let off_on_disk: Vec<(usize, usize)> = packs
            .iter()
            .map(|(_, p)| *p)
            .filter(|p| !model.unavailable[p.pack])
            .flat_map(|p| (0..FILES).filter(|&f| p.off[f] && model.disk[p.pack][f] != OnDisk::Absent).map(move |f| (p.pack, f)))
            .collect();
        if !off_on_disk.is_empty() {
            steps.push((3, proptest::sample::select(off_on_disk).prop_map(|(pack, file)| Step::DeleteFile { pack, file }).boxed()));
        }
        let with_off: Vec<TorrentId> = packs.iter().filter(|(_, p)| !p.unavailable && p.off.contains(&true)).map(|(id, _)| *id).collect();
        if !with_off.is_empty() {
            steps.push((3, proptest::sample::select(with_off).prop_map(Step::Check).boxed()));
        }
        // Or a restart, which mustn't make it again either (#158).
        if !off_and_gone(model).is_empty() {
            steps.push((3, Just(Step::Restart).boxed()));
        }
        // Or a Remove of its torrent, to be undone: the undo mustn't make it again either.
        let with_off_gone: Vec<TorrentId> = packs
            .iter()
            .filter(|(_, p)| (0..FILES).any(|f| p.off[f] && model.disk[p.pack][f] == OnDisk::Absent))
            .map(|(id, _)| *id)
            .collect();
        if !with_off_gone.is_empty() {
            steps.push((8, proptest::sample::select(with_off_gone).prop_map(Step::Remove).boxed()));
        }
        if !coming_back_off_and_gone(model).is_empty() && !model.held && model.pending.is_empty() && !model.checks_held {
            steps.push((8, Just(Step::Undo).boxed()));
        }
        let partly: Vec<(TorrentId, usize)> = packs.iter().filter(|(_, p)| p.delete_failed()).map(|(id, p)| (*id, p.pack)).collect();
        if !partly.is_empty() {
            let one = proptest::sample::select(partly);
            steps.push((2, one.clone().prop_map(|(id, _)| Step::Resume(id)).boxed()));
            steps.push((2, one.clone().prop_map(|(id, _)| Step::Check(id)).boxed()));
            let priority = any_priority();
            steps.push((
                1,
                (one.clone(), 0..FILES, priority).prop_map(|((id, _), file, priority)| Step::SetPriority { id, file, priority }).boxed(),
            ));
            steps.push((3, one.clone().prop_map(|(_, pack)| Step::DestinationGone { pack }).boxed()));
            steps.push((3, one.clone().prop_map(|(_, pack)| Step::DestinationBack { pack }).boxed()));
            steps.push((2, one.prop_map(|(id, _)| Step::Delete(id)).boxed()));
            steps.push((3, Just(Step::Restart).boxed()));
        }
        // A file set Off changed by hand, and at once a crash, before the engine heard what's in it; another such
        // file changed; or a command that waits for its read (rule 6).
        let off: Vec<(TorrentId, usize, usize)> = packs
            .iter()
            .filter(|(_, p)| !p.deleting() && !p.delete_failed() && !p.unavailable)
            .flat_map(|(id, p)| (0..FILES).filter(|&f| p.off[f]).map(move |f| (*id, p.pack, f)))
            .collect();
        if !off.is_empty() {
            let change = || {
                (proptest::sample::select(off.clone()), 0..4usize).prop_map(|((id, pack, file), what)| {
                    let change = match what {
                        0 | 1 => Step::Edit { pack, file },
                        2 => Step::PutBack { pack, file },
                        _ => Step::DeleteFile { pack, file },
                    };
                    (id, change)
                })
            };
            let crash = change().prop_map(|(_, change)| Step::AtOnce(vec![change, Step::Kill]));
            // Two other files: of one changed twice at once, the engine sees only the last.
            let both = (change(), change()).prop_map(|((_, one), (_, two))| match one.file() == two.file() {
                true => Step::AtOnce(vec![one]),
                false => Step::AtOnce(vec![one, two]),
            });
            let asked = (change(), 0..7usize).prop_map(|((id, change), what)| {
                let command = match what {
                    0 => Step::Delete(id),
                    1 => Step::Move(id),
                    2 => Step::TrashFiles { id, files: vec![0] },
                    3 => Step::Check(id),
                    4 => Step::Resume(id),
                    // The file changed, before it's read (#1604).
                    5 => match change.file() {
                        Some((_, file)) => Step::SetPriority { id, file, priority: Priority::Normal },
                        None => Step::Resume(id),
                    },
                    _ => Step::Remove(id),
                };
                Step::AtOnce(vec![change, command])
            });
            steps.push((6, crash.boxed()));
            steps.push((4, both.boxed()));
            steps.push((4, asked.boxed()));
        }
        // The way there.
        let idle: Vec<(TorrentId, usize)> = packs
            .iter()
            .filter(|(_, p)| !p.deleting() && !p.delete_failed() && !p.unavailable && !p.checking && !p.unchecked)
            .map(|(id, p)| (*id, p.pack))
            .collect();
        if !idle.is_empty() {
            let edits =
                (proptest::sample::select(idle), proptest::sample::subsequence((0..FILES).collect::<Vec<_>>(), 1..=2), any::<bool>());
            let edited_off = edits.prop_map(|((id, pack), files, crash)| {
                let edits = files.iter().map(|&file| Step::Edit { pack, file });
                let at_once = Step::AtOnce(edits.chain(crash.then_some(Step::Kill)).collect());
                let off = files.iter().map(|&file| Step::SetPriority { id, file, priority: Priority::Off });
                Step::Burst(off.chain([at_once]).collect())
            });
            steps.push((6, edited_off.boxed()));
        }
        // The engine's tick within a step, at any point of it (#1097).
        let how = (proptest::option::weighted(0.3, 0..LOOKS), proptest::bool::weighted(0.3), proptest::option::weighted(0.3, told()))
            .prop_map(|(tick, last_first, told)| How { tick, last_first, told });
        let hows = proptest::collection::vec(how, 5);
        let model = model.clone();
        (proptest::strategy::Union::new_weighted(steps), hows).prop_map(move |(step, hows)| model.within(step).timed(&hows)).boxed()
    }

    /// A restart only when what librqbit has is what's on disk (but for missing files, which
    /// are checked anyway): restoring a torrent, librqbit trusts what it saved while the files'
    /// sizes fit and checks them again otherwise, which is its business rather than Phantom's.
    /// Files are only changed by hand, and destinations only go and come back, when they can.
    fn preconditions(model: &Model, step: &Step) -> bool {
        // The pack whose Delete waits at the gate: nothing changes its files meanwhile.
        let touches = |pack: usize| model.pending.iter().any(|p| p.pack == pack);
        // A check held reads the files when it goes on: they and the destinations stay as they
        // are meanwhile (but for what a Delete takes, which halts the check), and the service isn't
        // stopped.
        let checking = model.torrents.values().any(|t| matches!(t, Torrent::Pack(p) if p.checking));
        if let Step::Ticked { step, .. } = step {
            return <Self as ReferenceStateMachine>::preconditions(model, step);
        }
        if let Step::LastFirst(step) | Step::Told { step, .. } = step {
            return <Self as ReferenceStateMachine>::preconditions(model, step);
        }
        // Of one file changed twice at once the engine sees only the last, unless its tick comes between.
        if let Step::AtOnce(steps) = step
            && steps.windows(2).any(|two| two[0].file().is_some() && two[0].file() == two[1].file())
        {
            return false;
        }
        if let Step::Burst(steps) | Step::AtOnce(steps) = step {
            let mut model = model.clone();
            model.checks_held |= model.holds_checks_for(step);
            return steps.iter().enumerate().all(|(n, next)| {
                model.removed_next = step.reads_after(n);
                model.unheard = step.unheard(n) || model.removed_next;
                model.deferred = step.defers(n);
                let ok = <Self as ReferenceStateMachine>::preconditions(&model, next);
                if ok {
                    model = <Self as ReferenceStateMachine>::apply(model.clone(), next);
                }
                ok
            });
        }
        // A Move to Trash held at the gate: ⌘Z on it (which waits for it), the gate opening, or a crash.
        if model.pending.iter().any(|p| p.trash.is_some()) {
            return match step {
                Step::Undo => model.undo.last().is_some_and(|u| u.running) && !model.checks_held,
                Step::ReleaseTrash => true,
                Step::Kill => !checking && !model.checks_held && restorable(model),
                _ => false,
            };
        }
        match step {
            Step::DeleteFile { .. }
            | Step::PutBack { .. }
            | Step::Overwrite { .. }
            | Step::Put { .. }
            | Step::Edit { .. }
            | Step::DestinationBack { .. }
            | Step::Restart
            | Step::Kill
            | Step::UndoCutShort
            | Step::PutBackByHand { .. }
                if checking || (model.checks_held && matches!(step, Step::Restart | Step::Kill | Step::UndoCutShort)) =>
            {
                false
            }
            // Nor while an aborted Delete waits to be rolled back: its rollback adds the torrent back
            // as an Undo does (see Undo below).
            Step::HoldChecks => !model.checks_held && !model.pending.iter().any(|p| p.aborted),
            Step::ReleaseChecks => model.checks_held,
            Step::DeleteFile { pack, .. }
            | Step::PutBack { pack, .. }
            | Step::Overwrite { pack, .. }
            | Step::Put { pack, .. }
            | Step::Edit { pack, .. }
            | Step::DestinationGone { pack }
            | Step::DestinationBack { pack }
            | Step::WriteMine { pack }
            | Step::WriteLitter { pack }
            | Step::Relocate { pack }
                if touches(*pack) =>
            {
                false
            }
            Step::Refuse(_) if !model.pending.is_empty() => false,
            // A torrent whose aborted Delete waits at the gate is listed again, and every command for it
            // is refused until it's back (#468): nothing waits behind a put-back.
            Step::Pause(id)
            | Step::Resume(id)
            | Step::Check(id)
            | Step::CancelCheck(id)
            | Step::Remove(id)
            | Step::Delete(id)
            | Step::SetPriority { id, .. }
            | Step::TrashFiles { id, .. }
            | Step::Move(id)
            | Step::MoveAnswered { id, .. }
                if model.putting_back(*id) =>
            {
                true
            }
            // An add of a torrent whose Delete waits waits for it too.
            Step::Add { pack: Some(k), .. } if touches(*k) => false,
            // Added afresh, none of its files is placed (#358): only where the model can follow that.
            Step::Add { pack: Some(k), .. }
                if model.placed[*k] != [false; FILES] && model.pack_torrent_ref(*k).is_none() && !model.reorientable(*k, &[]) =>
            {
                false
            }
            // The trash's gate would hold it half done, with its torrent's other commands waiting (a
            // race test covers that).
            // Into a held trash, alone at the gate, its first file taken (none the trash refuses).
            Step::TrashFiles { id, .. } => {
                !model.held
                    || (model.pending.is_empty()
                        && !model.checks_held
                        && !checking
                        && model
                            .torrents
                            .get(id)
                            .is_some_and(|t| matches!(t, Torrent::Pack(p) if model.refusing.is_none_or(|(k, _)| k != p.pack))))
            }
            // The put-back passes the trash's gate too: with it held, only the Delete waiting on top
            // is undone, aborted. And not while checks are held: librqbit reads a piece of each
            // file it says it has of the torrent it adds back, through their gate, and what that
            // finds once the gate opens isn't the model's to follow.
            Step::Undo if model.undo.last().is_some_and(|u| u.running) => !model.checks_held,
            // A selection when nothing waits (the trash's gate, a rollback): each part goes at once.
            Step::Selection { ids, .. } => {
                !model.held
                    && model.pending.is_empty()
                    && ids.iter().all(|id| model.listed(*id))
                    && ids.iter().collect::<BTreeSet<_>>().len() == ids.len()
            }
            Step::Undo => !model.held && model.pending.is_empty() && !model.checks_held && model.undo_reorients_followably(),
            Step::UndoCutShort => !model.held && model.pending.is_empty() && restorable(model) && model.clone().undo_cut_short(),
            Step::PutBackByHand { pack, file } => {
                let item = file.map_or(Item::Folder, Item::File);
                !model.held
                    && model.pending.is_empty()
                    && !model.unavailable[*pack]
                    && match file {
                        Some(f) => model.disk[*pack][*f] == OnDisk::Absent,
                        None => !model.folder[*pack],
                    }
                    && model.in_trash.iter().any(|t| t.pack == *pack && t.item == item && !model.left_place.contains(&t.n))
            }
            // Nothing waits (the trash's gate, a rollback), and the pack is one the model's single disk
            // per pack can follow (`movable`). With checks held, only one refused: the model can't follow
            // a Move racing a check, but one refused before anything moves races nothing (ADR 0014).
            Step::Move(id) => {
                !model.held
                    && model.pending.is_empty()
                    && match model.torrents.get(id) {
                        Some(Torrent::Pack(p)) if model.checks_held => p.refuses_a_move(&model.disk[p.pack]),
                        Some(Torrent::Pack(p)) => model.movable(p.pack),
                        Some(Torrent::Magnet) | None => !model.checks_held,
                    }
            }
            // As a Move, and not with checks held, nor missing a file: Use Existing checks it at the new
            // place, which the model follows only with every file there.
            Step::MoveAnswered { id, .. } => {
                !model.held
                    && model.pending.is_empty()
                    && !model.checks_held
                    && match model.torrents.get(id) {
                        Some(Torrent::Pack(p)) => {
                            model.movable(p.pack) && p.missing.is_empty() && (0..FILES).all(|f| !p.gone(&model.disk[p.pack], f))
                        }
                        Some(Torrent::Magnet) | None => true,
                    }
            }
            Step::EmptyTrash => !model.held && model.pending.is_empty(),
            Step::EmptyOne { pack, file } => {
                !model.held && model.pending.is_empty() && model.in_trash.iter().any(|t| t.pack == *pack && t.item == Item::File(*file))
            }
            Step::HoldTrash => !model.held,
            Step::ReleaseTrash => model.held,
            // A file can be deleted while its destination is away: it's absent when it's back (#385).
            Step::DeleteFile { .. } => true,
            Step::PutBack { pack, .. } | Step::Overwrite { pack, .. } => !model.unavailable[*pack],
            // An empty file where the torrent had the file or noted it is a file that went, which the size
            // check calls Missing files: only where it had and noted nothing.
            Step::Put { pack, file, what } => {
                !model.unavailable[*pack]
                    && (*what != OnDisk::Empty
                        || model.pack_torrent_ref(*pack).is_none_or(|p| {
                            !p.have[*file].any() && p.recorded.is_none_or(|had| !had[*file].any()) && p.noted[*file] == Note::None
                        }))
            }
            // Only a file the torrent's first piece is in is edited in place: the others have no piece to keep.
            Step::Edit { pack, file } => {
                !model.unavailable[*pack] && matches!(model.disk[*pack][*file], OnDisk::Valid | OnDisk::Half | OnDisk::Junk)
            }
            Step::DestinationGone { pack } => !model.unavailable[*pack],
            // By hand, in the pack's folder, while nothing reads it (#358).
            Step::PutAside { pack, .. } => !model.unavailable[*pack] && !touches(*pack) && !model.checks_held,
            Step::MoveAside { pack, file } => {
                !model.unavailable[*pack]
                    && !touches(*pack)
                    && !model.checks_held
                    && model.disk[*pack][*file] != OnDisk::Absent
                    && model.aside[*pack][*file] == OnDisk::Absent
            }
            // As a Move: nothing waits, and the pack is one the model can follow (`placeable`). An answered
            // one with every file there, as Use Existing checks it then.
            Step::Place { id, choice, .. } => {
                !model.held
                    && model.pending.is_empty()
                    && !model.checks_held
                    && match model.torrents.get(id) {
                        Some(Torrent::Pack(p)) => {
                            model.placeable(p.pack)
                                && (choice.is_none() || (p.missing.is_empty() && (0..FILES).all(|f| !p.gone(&model.disk[p.pack], f))))
                        }
                        Some(Torrent::Magnet) | None => true,
                    }
            }
            // One that moves, as a Kill.
            Step::PlaceCrashed { id, files, .. } => {
                !model.held
                    && model.pending.is_empty()
                    && !model.checks_held
                    && restorable(model)
                    && match model.torrents.get(id) {
                        Some(Torrent::Pack(p)) => model.placeable(p.pack) && model.clone().place_files(*id, files, None) == Answer::Ok,
                        Some(Torrent::Magnet) | None => false,
                    }
            }
            // One that moves all it was asked to, as a Kill.
            Step::TrashCrashed { id, files } => {
                !model.held
                    && model.pending.is_empty()
                    && !model.checks_held
                    && restorable(model)
                    && model.clone().trash_files(*id, files) == Answer::Ok
            }
            // The folder whole, of the torrent's files alone, onto nothing at the other place, while nothing
            // reads it (a check held) and nothing of it is in the Trash or on the stack. Never on Windows, which
            // renames no folder with a file open in it (docs/platform-parity.md).
            Step::Relocate { pack } => {
                !cfg!(windows)
                    && !model.unavailable[*pack]
                    && !model.held
                    && !model.checks_held
                    && model.folder[*pack]
                    // An empty folder at the other place isn't kept track of.
                    && model.disk[*pack].iter().any(|d| *d != OnDisk::Absent)
                    && model.movable(*pack)
                    && model.away[*pack].iter().all(|d| *d == OnDisk::Absent)
            }
            Step::WriteMine { pack } => !model.unavailable[*pack] && !model.mine[*pack],
            Step::WriteLitter { pack } => !model.unavailable[*pack] && !model.litter[*pack],
            Step::DestinationBack { pack } => model.unavailable[*pack],
            Step::Restart => restorable(model),
            // Nothing of what was missing is kept, after a stop or a crash alike (ADR 0014).
            // A crash may come at any step: rule 10 decides at the start, whatever was under way.
            Step::Kill => restorable(model),
            _ => true,
        }
    }

    fn apply(mut model: Model, step: &Step) -> Model {
        model.trail.clear();
        // A tick finds what the one at a step's end would, whenever it comes.
        if let Step::Ticked { step, .. } = step {
            return <Self as ReferenceStateMachine>::apply(model, step);
        }
        // Whichever lands first, and whatever is told of a drive, it comes to the same.
        if let Step::LastFirst(step) | Step::Told { step, .. } = step {
            return <Self as ReferenceStateMachine>::apply(model, step);
        }
        let disk_before = model.disk;
        let (placed_before, undoes_a_place) = (model.placed, model.undo.last().is_some_and(|u| u.place.is_some()));
        let (folders_before, inodes_before) = (model.folder, model.inodes);
        // The files at a pack's paths its torrent's notes name: its own (rule 1).
        let own_before: BTreeSet<(usize, usize)> = (0..PACKS)
            .flat_map(|k| (0..FILES).map(move |f| (k, f)))
            .filter(|&(k, f)| model.disk[k][f] != OnDisk::Absent)
            .filter(|&(k, f)| model.pack_torrent_ref(k).is_some_and(|p| p.noted[f].names(model.inodes[k][f])))
            .collect();
        if let Step::Burst(steps) | Step::AtOnce(steps) = step {
            let mut trail = Vec::new();
            let holds_checks = model.holds_checks_for(step);
            model.checks_held |= holds_checks;
            for (n, next) in steps.iter().enumerate() {
                model.removed_next = step.reads_after(n);
                model.unheard = step.unheard(n) || model.removed_next;
                model.deferred = step.defers(n);
                model = <Self as ReferenceStateMachine>::apply(model, next);
                trail.push(model.clone());
            }
            model.deferred = false;
            if holds_checks {
                model = <Self as ReferenceStateMachine>::apply(model, &Step::ReleaseChecks);
                trail.push(model.clone());
            }
            model.trail = trail;
            return model;
        }
        // What an aborted Delete's rollback puts back from the Trash, at a stop or a crash.
        let rolled_back: Vec<(usize, usize)> = model
            .pending
            .iter()
            .filter(|p| p.aborted)
            .flat_map(|p| {
                p.items[..p.done].iter().flat_map(move |item| match item {
                    Item::Folder => (0..FILES).map(|f| (p.pack, f)).collect::<Vec<_>>(),
                    Item::File(f) => vec![(p.pack, *f)],
                    Item::Stub(_) => Vec::new(),
                })
            })
            .collect();
        let off_and_gone: Vec<(usize, usize)> = off_and_gone(&model).into_iter().filter(|g| !rolled_back.contains(g)).collect();
        let coming_back_off_and_gone = match step {
            Step::Undo => coming_back_off_and_gone(&model),
            _ => Vec::new(),
        };
        // Refused while it's put back (#468).
        let put_back = match step {
            Step::Pause(id)
            | Step::Resume(id)
            | Step::Check(id)
            | Step::CancelCheck(id)
            | Step::Remove(id)
            | Step::Delete(id)
            | Step::SetPriority { id, .. }
            | Step::TrashFiles { id, .. }
            | Step::Move(id)
            | Step::MoveAnswered { id, .. }
            | Step::Place { id, .. } => model.putting_back(*id),
            _ => false,
        };
        model.answer = if put_back {
            Answer::PutBack
        } else {
            match step {
                // A new torrent: its files may be made again.
                Step::Add { pack: Some(k), paused } => {
                    let answer = model.add(Some(*k), *paused);
                    if matches!(&answer, Answer::Added(a) if !a.already_existed) {
                        model.moved.retain(|(p, _)| p != k);
                    }
                    answer
                }
                Step::Add { pack, paused } => model.add(*pack, *paused),
                Step::AddRefused { .. } => Answer::Err,
                Step::Pause(id) | Step::Resume(id) | Step::Check(id) | Step::CancelCheck(id) | Step::Remove(id) | Step::Delete(id) => {
                    model.command(*id, step)
                }
                Step::HoldChecks => {
                    model.checks_held = true;
                    Answer::None
                }
                Step::ReleaseChecks => {
                    model.release_checks();
                    Answer::None
                }
                // A step of its own on the stack, when it changes the file's priority (#1032).
                Step::SetPriority { id, file, priority } => {
                    let was = match model.torrents.get(id) {
                        Some(Torrent::Pack(p)) => Some(p.priority(*file)),
                        Some(Torrent::Magnet) | None => None,
                    };
                    let answer = model.command(*id, step);
                    if let (Answer::Ok, Some(was)) = (&answer, was)
                        && was != *priority
                    {
                        let back = model.torrents[id].clone();
                        model.undo.push(Undo {
                            press: 0,
                            running: false,
                            id: *id,
                            delete: false,
                            back,
                            items: Vec::new(),
                            in_list: true,
                            files: None,
                            place: None,
                            priority: Some((*file, was)),
                        });
                    }
                    answer
                }
                Step::Selection { delete, ids } => model.selection(*delete, ids),
                Step::TrashFiles { id, files } => model.trash_files(*id, files),
                Step::DeleteFile { pack, file } => {
                    model.disk[*pack][*file] = OnDisk::Absent;
                    Answer::None
                }
                // Written by hand, into its folder, made again if it went.
                Step::PutBack { pack, file } => {
                    model.moved.remove(&(*pack, *file));
                    model.disk[*pack][*file] = OnDisk::Valid;
                    model.new_inode(*pack, *file);
                    model.written(*pack, *file);
                    model.folder[*pack] = true;
                    Answer::None
                }
                Step::Overwrite { pack, file } => {
                    model.moved.remove(&(*pack, *file));
                    model.disk[*pack][*file] = OnDisk::Other;
                    model.new_inode(*pack, *file);
                    model.written(*pack, *file);
                    model.folder[*pack] = true;
                    Answer::None
                }
                Step::Put { pack, file, what } => {
                    model.moved.remove(&(*pack, *file));
                    model.disk[*pack][*file] = *what;
                    model.new_inode(*pack, *file);
                    model.written(*pack, *file);
                    model.folder[*pack] = true;
                    Answer::None
                }
                // The same file, so a note naming it still does.
                Step::Edit { pack, file } => {
                    model.disk[*pack][*file] = OnDisk::Junk;
                    model.written(*pack, *file);
                    Answer::None
                }
                Step::DestinationGone { pack } => {
                    model.destination_gone(*pack);
                    Answer::None
                }
                Step::DestinationBack { pack } => {
                    model.destination_back(*pack);
                    Answer::None
                }
                // The stop waits for a Delete under way, the gate opened.
                Step::Restart => {
                    if !model.pending.is_empty() {
                        // A rollback's check is only due as the service stops: it reads and notes nothing, so each file
                        // keeps its note and what was had of it (rule 10). Nothing is saved of its pieces either: whatever
                        // adds the torrent next checks it in full.
                        model.checks_held = true;
                        model.release();
                        model.checks_held = false;
                        for t in model.torrents.values_mut() {
                            if let Torrent::Pack(p) = t {
                                p.unsaved |= std::mem::take(&mut p.checking);
                            }
                        }
                    }
                    // A quit saves what the last poll had, of one whose destination is away too; a crash doesn't.
                    for t in model.torrents.values_mut() {
                        if let Torrent::Pack(p) = t
                            && p.unavailable
                            && let Some(polled) = p.polled
                        {
                            p.counts_as_polled(polled);
                        }
                    }
                    model.restart();
                    Answer::None
                }
                Step::Refuse(refusing) => {
                    model.refusing = *refusing;
                    Answer::None
                }
                Step::WriteMine { pack } => {
                    (model.mine[*pack], model.folder[*pack]) = (true, true);
                    Answer::None
                }
                Step::PutAway { pack, file, what } => {
                    model.away[*pack][*file] = *what;
                    model.away_inodes[*pack][*file] = model.made.other();
                    Answer::None
                }
                Step::PutAside { pack, file, what } => {
                    model.aside[*pack][*file] = *what;
                    model.aside_inodes[*pack][*file] = model.made.other();
                    Answer::None
                }
                Step::MoveAside { pack, file } => {
                    let (k, f) = (*pack, *file);
                    (model.aside[k][f], model.aside_inodes[k][f]) = (model.disk[k][f], model.inodes[k][f]);
                    model.disk[k][f] = OnDisk::Absent;
                    model.moved.retain(|&m| m != (k, f));
                    Answer::None
                }
                Step::Place { id, files, choice } => {
                    let pack = match model.torrents.get(id) {
                        Some(Torrent::Pack(p)) => Some(p.pack),
                        Some(Torrent::Magnet) | None => None,
                    };
                    let theirs = pack.map(|k| model.persons_in_folder(k)).unwrap_or_default();
                    let before = pack.map(|k| model.placed[k]);
                    let answer = model.place_files(*id, files, choice.as_ref());
                    if let (Answer::Ok, Some(k)) = (&answer, pack) {
                        let back = model.torrents[id].clone();
                        let place = Some((files.clone(), model.placed[k]));
                        let entry = Undo {
                            press: 0,
                            running: false,
                            id: *id,
                            delete: false,
                            back,
                            items: Vec::new(),
                            in_list: true,
                            files: None,
                            place,
                            priority: None,
                        };
                        model.undo.push(entry);
                    }
                    // What Phantom promises of a Place (rule 7), as of a Move: no file of the person's is moved,
                    // written or trashed, but by a clash's Replace, at a new path.
                    for (other, f, inode) in theirs {
                        let k = pack.unwrap();
                        let target = before.is_some_and(|b| files.contains(&f) && other != b[f]);
                        if answer == Answer::Ok && choice.as_ref().is_some_and(|c| c.of(f) == proto::Clash::Replace) && target {
                            continue;
                        }
                        assert_eq!(model.at_path(k, other, f), Some(inode), "the person's file {f} of pack {k} moved by {step:?}");
                    }
                    answer
                }
                // Written ahead, the Place is put back at the start, or (`once_moved`) finished there; either
                // way its torrent's entries go (rule 9).
                Step::PlaceCrashed { id, files, once_moved } => {
                    if *once_moved {
                        let all = Some(std::array::from_fn(|f| files.contains(&f)));
                        assert_eq!(model.relocate_as(*id, all, None, true), Answer::Ok, "a Place that crashes is one that moves");
                    }
                    model.cut_short(&BTreeSet::from([*id]));
                    let aborted = model.kill();
                    model.restart();
                    for entry in aborted {
                        model.undo_entry(entry);
                    }
                    Answer::None
                }
                Step::TrashCrashed { id, files } => {
                    assert_eq!(model.trash_files(*id, files), Answer::Ok, "one that crashes is one that moves");
                    let aborted = model.kill();
                    model.restart();
                    assert!(aborted.is_empty(), "nothing waits at the gate");
                    Answer::None
                }
                Step::Relocate { pack } => {
                    let k = *pack;
                    (model.away[k], model.away_inodes[k]) = (model.disk[k], model.inodes[k]);
                    model.disk[k] = [OnDisk::Absent; FILES];
                    model.folder[k] = false;
                    model.moved.retain(|&(p, _)| p != k);
                    Answer::None
                }
                Step::HoldTrash => {
                    model.held = true;
                    Answer::None
                }
                Step::ReleaseTrash => model.release(),
                Step::Burst(_) | Step::Ticked { .. } | Step::LastFirst(_) | Step::Told { .. } | Step::AtOnce(_) => {
                    unreachable!("applied step by step above")
                }
                Step::Kill => {
                    let aborted = model.kill();
                    model.restart();
                    for entry in aborted {
                        model.undo_entry(entry);
                    }
                    Answer::None
                }
                Step::WriteLitter { pack } => {
                    (model.litter[*pack], model.folder[*pack]) = (true, true);
                    Answer::None
                }
                Step::Undo => model.undo(),
                Step::UndoCutShort => {
                    assert!(model.undo_cut_short(), "an undo cut short only where it waits at the gate");
                    let aborted = model.kill();
                    model.restart();
                    for entry in aborted {
                        model.undo_entry(entry);
                    }
                    Answer::None
                }
                // As the file (or folder) that went, not one written: nothing changes it.
                Step::PutBackByHand { pack, file } => {
                    let item = file.map_or(Item::Folder, Item::File);
                    let n = model
                        .in_trash
                        .iter()
                        .rev()
                        .find(|t| t.pack == *pack && t.item == item && !model.left_place.contains(&t.n))
                        .expect("one in the trash")
                        .n;
                    assert_eq!(model.put_back_item(n), Did::PutBack, "Finder puts it back where its path is free");
                    Answer::None
                }
                Step::Move(id) => {
                    let pack = match model.torrents.get(id) {
                        Some(Torrent::Pack(p)) => Some(p.pack),
                        Some(Torrent::Magnet) | None => None,
                    };
                    let theirs = pack.map(|k| model.persons(k)).unwrap_or_default();
                    model.end_chain(*id);
                    let answer = model.move_torrent(*id, None);
                    // What Phantom promises of a Move (rule 7): no file of the person's is moved, written or
                    // trashed, at either place, but by a clash's answer.
                    for (place, f, inode) in theirs {
                        let k = pack.unwrap();
                        assert_eq!(model.at_place(k, place, f), Some(inode), "the person's file {f} of pack {k} moved by {step:?}");
                    }
                    answer
                }
                Step::MoveAnswered { id, choice } => {
                    let pack = match model.torrents.get(id) {
                        Some(Torrent::Pack(p)) => Some(p.pack),
                        Some(Torrent::Magnet) | None => None,
                    };
                    let theirs = pack.map(|k| model.persons(k)).unwrap_or_default();
                    let target = pack.map(|k| !model.elsewhere[k]);
                    model.end_chain(*id);
                    let answer = model.move_torrent(*id, Some(choice));
                    // The same promise, but for what Replace sends to the Trash: the person's at the new
                    // paths, as they answered. Use Existing moves nothing of theirs.
                    for (place, f, inode) in theirs {
                        let k = pack.unwrap();
                        if answer == Answer::Ok && choice.of(f) == proto::Clash::Replace && Some(place) == target {
                            continue;
                        }
                        assert_eq!(model.at_place(k, place, f), Some(inode), "the person's file {f} of pack {k} moved by {step:?}");
                    }
                    answer
                }
                // Nothing of the torrents changes: none reads what's in the Trash (ADR 0014).
                Step::EmptyTrash => {
                    model.in_trash.clear();
                    Answer::None
                }
                Step::EmptyOne { pack, file } => {
                    model.in_trash.retain(|t| !(t.pack == *pack && t.item == Item::File(*file)));
                    Answer::None
                }
            }
        };
        // A folder made during the step is another than any before, but one put back from the Trash.
        #[allow(clippy::needless_range_loop, reason = "k indexes four arrays")]
        for k in 0..PACKS {
            if model.folder[k] && !folders_before[k] && !model.folder_back[k] {
                model.folder_ids[k] = model.made.other();
            }
        }
        model.folder_back = [false; PACKS];
        // The person's file at a file's other path keeps the folder it's in (#358).
        for k in (0..PACKS).filter(|&k| model.aside[k].iter().any(|d| *d != OnDisk::Absent)) {
            model.folder[k] = true;
        }
        // What Phantom promises of an undo: it never moves a file at a path it didn't take from the
        // Trash (rule 9), but its torrent's own, which a Move to Trash's undo sends to the Trash (#1032).
        // (A rollback, of a Delete ⌘Z aborted, is the Delete's.)
        // A Place's undo places files back, as a Place does (#358); a path is followed where an undo bringing
        // a torrent back places its files.
        if matches!(step, Step::Undo | Step::UndoCutShort) && model.answer != Answer::Pending && !undoes_a_place {
            for (k, f) in (0..PACKS).flat_map(|k| (0..FILES).map(move |f| (k, f))) {
                let (disk, inodes) =
                    if model.placed[k][f] == placed_before[k][f] { (model.disk, model.inodes) } else { (model.aside, model.aside_inodes) };
                let trashed = |inode: u32| {
                    model.in_trash.iter().any(|t| t.pack == k && model.went[&t.n].files.iter().any(|&(g, i)| g == f && i == inode))
                };
                if own_before.contains(&(k, f))
                    && (inodes[k][f] != inodes_before[k][f] || (disk_before[k][f] != OnDisk::Absent && disk[k][f] == OnDisk::Absent))
                {
                    assert!(trashed(inodes_before[k][f]), "file {f} of pack {k}, the torrent's own, went to the Trash by {step:?}");
                } else if disk_before[k][f] != OnDisk::Absent && !rolled_back.contains(&(k, f)) {
                    assert_eq!(
                        (disk[k][f] != OnDisk::Absent, inodes[k][f]),
                        (true, inodes_before[k][f]),
                        "file {f} of pack {k} moved by {step:?}"
                    );
                }
            }
        }
        // Each entry a step put on the stack is a press of its own; a selection's parts are one.
        let selection = matches!(step, Step::Selection { .. });
        let mut press = None;
        for i in 0..model.undo.len() {
            if model.undo[i].press == 0 {
                let given = match (selection, press) {
                    (true, Some(given)) => given,
                    (true, None) | (false, _) => {
                        model.presses += 1;
                        model.presses
                    }
                };
                press = Some(given);
                model.undo[i].press = given;
            }
        }
        // What Phantom promises of Delete: nothing it moved is made again.
        for &(k, f) in &model.moved {
            assert_eq!(model.disk[k][f], OnDisk::Absent, "file {f} of pack {k}, moved to the Trash, is back after {step:?}");
        }
        // And of a check, any add again, or a restart (#67, #158): a file set Off that isn't there
        // stays gone.
        if matches!(step, Step::Check(_) | Step::Resume(_) | Step::DestinationBack { .. } | Step::Restart | Step::Kill) {
            for (k, f) in off_and_gone {
                assert_eq!(model.disk[k][f], OnDisk::Absent, "file {f} of pack {k}, set Off and gone, is back after {step:?}");
            }
        }
        // Nor of an undo, for the torrent it brings back: but for what it puts back from the trash.
        for (k, placed, f) in coming_back_off_and_gone {
            assert_eq!(model.at_path(k, placed, f), None, "file {f} of pack {k}, set Off and gone, is back after an undo");
        }
        // Another change comes at once: the engine looks once both are there.
        if model.deferred {
            return model;
        }
        let folders_mid = model.folder;
        let Model { disk, folder, torrents, checks_held, inodes, stamps, made, .. } = &mut model;
        for t in torrents.values_mut() {
            if let Torrent::Pack(p) = t
                && !p.unavailable
                && !p.delete_failed()
                && !p.deleting()
            {
                p.size_check(&mut disk[p.pack], &mut folder[p.pack], &mut inodes[p.pack], stamps, made, *checks_held);
            }
        }
        // Added back first, then let go of once Ready (#993).
        model.reopen(None);
        model.let_go_off_and_gone(None);
        model.open_files(disk_before);
        for t in model.torrents.values_mut() {
            if let Torrent::Pack(p) = t
                && !p.unavailable
                && !p.checking
                && p.recorded.is_none()
            {
                p.polled = Some(p.have);
            }
        }
        // A folder its grant made, as it made a file in it, is another than any before (#212).
        for k in (0..PACKS).filter(|&k| model.folder[k] && !folders_mid[k]) {
            model.folder_ids[k] = model.made.other();
        }
        model
    }
}

impl Model {
    /// Every pack complete in its destination, of `count` files each, nothing listed.
    fn start(count: [usize; PACKS]) -> Model {
        let disk = std::array::from_fn(|k| std::array::from_fn(|f| if f < count[k] { OnDisk::Valid } else { OnDisk::Absent }));
        Model {
            count,
            dotted: false,
            disk,
            unavailable: [false; PACKS],
            torrents: BTreeMap::new(),
            next_id: 0,
            answer: Answer::None,
            in_trash: Vec::new(),
            next_item: 0,
            undo: Vec::new(),
            presses: 0,
            refusing: None,
            checks_held: false,
            held: false,
            pending: Vec::new(),
            came: Vec::new(),
            aborts: Vec::new(),
            trail: Vec::new(),
            unheard: false,
            removed_next: false,
            deferred: false,
            moved: BTreeSet::new(),
            folder: [true; PACKS],
            mine: [false; PACKS],
            litter: [false; PACKS],
            elsewhere: [false; PACKS],
            away: [[OnDisk::Absent; FILES]; PACKS],
            away_inodes: [[0; FILES]; PACKS],
            placed: [[false; FILES]; PACKS],
            aside: [[OnDisk::Absent; FILES]; PACKS],
            aside_inodes: [[0; FILES]; PACKS],
            // Each file its own: an edit of one changes no other's stamp (rule 10).
            inodes: std::array::from_fn(|k| std::array::from_fn(|f| (k * FILES + f + 1) as u32)),
            stamps: BTreeMap::new(),
            made: Made { last: (PACKS * FILES) as u32 },
            went: BTreeMap::new(),
            folder_ids: [0; PACKS],
            folder_back: [false; PACKS],
            left_place: BTreeSet::new(),
            put_back: BTreeSet::new(),
            trashed_notes: BTreeMap::new(),
        }
    }

    /// `step` with each file it names one its pack has.
    fn within(&self, step: Step) -> Step {
        let count = |pack: usize| self.count[pack];
        // A magnet's, or no torrent's: any is refused.
        let of =
            |id: TorrentId| self.torrents.get(&id).map_or(FILES, |t| if let Torrent::Pack(p) = t { self.count[p.pack] } else { FILES });
        let some = |files: Vec<usize>, count: usize| files.into_iter().map(|f| f % count).collect::<BTreeSet<_>>().into_iter().collect();
        let chose = |choice: Chose, count: usize| Chose { files: choice.files.into_iter().filter(|&f| f < count).collect(), ..choice };
        match step {
            Step::SetPriority { id, file, priority } => Step::SetPriority { id, file: file % of(id), priority },
            Step::TrashFiles { id, files } => Step::TrashFiles { id, files: some(files, of(id)) },
            Step::Place { id, files, choice } => {
                Step::Place { id, files: some(files, of(id)), choice: choice.map(|choice| chose(choice, of(id))) }
            }
            Step::PlaceCrashed { id, files, once_moved } => Step::PlaceCrashed { id, files: some(files, of(id)), once_moved },
            Step::TrashCrashed { id, files } => Step::TrashCrashed { id, files: some(files, of(id)) },
            Step::MoveAnswered { id, choice } => Step::MoveAnswered { id, choice: chose(choice, of(id)) },
            Step::DeleteFile { pack, file } => Step::DeleteFile { pack, file: file % count(pack) },
            Step::PutBack { pack, file } => Step::PutBack { pack, file: file % count(pack) },
            Step::Overwrite { pack, file } => Step::Overwrite { pack, file: file % count(pack) },
            Step::Put { pack, file, what } => Step::Put { pack, file: file % count(pack), what },
            Step::PutAway { pack, file, what } => Step::PutAway { pack, file: file % count(pack), what },
            Step::Edit { pack, file } => Step::Edit { pack, file: file % count(pack) },
            Step::PutAside { pack, file, what } => Step::PutAside { pack, file: file % count(pack), what },
            Step::MoveAside { pack, file } => Step::MoveAside { pack, file: file % count(pack) },
            Step::EmptyOne { pack, file } => Step::EmptyOne { pack, file: file % count(pack) },
            Step::PutBackByHand { pack, file } => Step::PutBackByHand { pack, file: file.map(|f| f % count(pack)) },
            Step::Refuse(what) => Step::Refuse(what.map(|(pack, file)| (pack, file.map(|f| f % count(pack))))),
            Step::Burst(steps) => Step::Burst(steps.into_iter().map(|step| self.within(step)).collect()),
            Step::AtOnce(steps) => Step::AtOnce(steps.into_iter().map(|step| self.within(step)).collect()),
            Step::Ticked { at, step } => Step::Ticked { at, step: Box::new(self.within(*step)) },
            Step::LastFirst(step) => Step::LastFirst(Box::new(self.within(*step))),
            Step::Told { at, pack, unavailable, step } => Step::Told { at, pack, unavailable, step: Box::new(self.within(*step)) },
            Step::Add { .. }
            | Step::AddRefused { .. }
            | Step::Pause(_)
            | Step::Resume(_)
            | Step::Check(_)
            | Step::CancelCheck(_)
            | Step::Remove(_)
            | Step::Delete(_)
            | Step::Selection { .. }
            | Step::Relocate { .. }
            | Step::DestinationGone { .. }
            | Step::DestinationBack { .. }
            | Step::Restart
            | Step::Kill
            | Step::HoldChecks
            | Step::ReleaseChecks
            | Step::HoldTrash
            | Step::ReleaseTrash
            | Step::Undo
            | Step::EmptyTrash
            | Step::WriteMine { .. }
            | Step::WriteLitter { .. }
            | Step::Move(_)
            | Step::UndoCutShort => step,
        }
    }

    /// Whether the checks `step` leads to are held till its command is answered: librqbit runs a check by
    /// itself, so whether one is over as the command behind it is decided is a race, and either answer is right
    /// (a check under way takes a Resume and refuses a Move, #1414). The other order is the two steps one by one.
    /// Not where `preconditions` lets no check be held, or released: a Move to Trash that waits at the gate.
    fn holds_checks_for(&self, step: &Step) -> bool {
        let waits = self.held && matches!(step, Step::AtOnce(steps) if matches!(steps.last(), Some(Step::TrashFiles { .. })));
        step.asks_behind_a_read() && !waits && !self.checks_held
    }

    /// Another file is at the path of `file`.
    fn new_inode(&mut self, pack: usize, file: usize) {
        self.inodes[pack][file] = self.made.other();
    }

    /// What librqbit has open once a step settled: a torrent added again, or added back as it let go of
    /// pieces, has its files as they are now, and one missing is closed. A file made during the step is
    /// another than any before, but one the step put back from the Trash ([`Model::put_back`]): the
    /// file that went.
    fn open_files(&mut self, disk_before: [[OnDisk; FILES]; PACKS]) {
        let put_back = std::mem::take(&mut self.put_back);
        for (k, f) in (0..PACKS).flat_map(|k| (0..FILES).map(move |f| (k, f))) {
            // Not one a grant made during the step: that one has its inode, and is open.
            let granted =
                self.torrents.values().any(|t| matches!(t, Torrent::Pack(p) if p.pack == k && p.open[f] == Some(self.inodes[k][f])));
            if !put_back.contains(&(k, f)) && !granted && disk_before[k][f] == OnDisk::Absent && self.disk[k][f] == OnDisk::Sparse {
                self.new_inode(k, f);
            }
        }
        self.reopen(None);
        self.grant_running(None);
        self.note_read();
        self.keep_notes();
    }

    /// The files a check read, noted as the ones at their paths now.
    fn note_read(&mut self) {
        let Model { torrents, inodes, stamps, .. } = self;
        for t in torrents.values_mut() {
            let Torrent::Pack(p) = t else { continue };
            #[allow(clippy::needless_range_loop, reason = "f indexes two arrays")]
            for f in 0..FILES {
                if p.last_read[f] == LastRead::Now {
                    let inode = inodes[p.pack][f];
                    p.last_read[f] = LastRead::Of(inode, stamp(stamps, inode));
                }
                if p.noted[f] == Note::Read {
                    let inode = inodes[p.pack][f];
                    p.noted[f] = Note::Of(inode, stamp(stamps, inode));
                }
            }
        }
    }

    /// The notes of each file librqbit may be writing (a torrent let run, a file it gets and hasn't
    /// whole) keep it as it is: the engine's regular tick, and its stop and take-out after it
    /// (`Torrent::written`, rule 10). Every other keeps it as it was, so a file edited since is checked
    /// at a start. (Offline, librqbit never gets more of a file, so none grows.) A Remove keeps none: a file edited just
    /// before it has its pieces checked again as ⌘Z adds the torrent back.
    fn keep_notes(&mut self) {
        if self.removed_next {
            return;
        }
        let Model { torrents, inodes, stamps, .. } = self;
        for t in torrents.values_mut() {
            let Torrent::Pack(p) = t else { continue };
            if !p.runs() {
                continue;
            }
            for f in (0..FILES).filter(|&f| !p.off[f] && p.have[f] != Held::Whole) {
                if let Note::Of(i, _) = p.noted[f]
                    && i == inodes[p.pack][f]
                {
                    p.noted[f] = Note::Of(i, stamp(stamps, i));
                }
            }
        }
    }

    /// File `file` of `pack` is written: by hand, or by Phantom.
    fn written(&mut self, pack: usize, file: usize) {
        *self.stamps.entry(self.inodes[pack][file]).or_default() += 1;
    }

    /// A torrent added again, or added back as it let go of pieces, has its files open as they are
    /// now; one missing is closed. One whose files don't match stays out: stopped till Check or
    /// Resume (ADR 0014, #646, #691).
    fn reopen(&mut self, only: Option<TorrentId>) {
        // A held Move to Trash: its torrent is added back by the let-go at its end (rule 6, #973).
        // None of the files going had pieces, or it's out of librqbit already (a cancelled check): no
        // let-go to wait for, it's added back at once (#993).
        let trashing: BTreeSet<TorrentId> = self
            .pending
            .iter()
            .filter(|w| {
                let Some(run) = &w.trash else { return false };
                let Some(Torrent::Pack(p)) = self.torrents.get(&w.id) else { return true };
                !p.out && run.previous.iter().any(|(f, _)| p.have[*f].any())
            })
            .map(|w| w.id)
            .collect();
        for (id, t) in &mut self.torrents {
            let Torrent::Pack(p) = t else { continue };
            if only.is_some_and(|only| only != *id) || trashing.contains(id) {
                continue;
            }
            let k = p.pack;
            let ready = p.missing.is_empty()
                && !p.unchecked
                && !p.checking
                && !p.unavailable
                && !p.delete_failed()
                && !p.deleting()
                && p.dont_match.is_empty();
            if p.out && ready && (p.unsaved || p.replaced(&self.disk[k], &self.inodes[k])) {
                // Out of librqbit since a restart, Ready again (a missing file set Off): added, checked in
                // full as a file it gets isn't the one noted (#393, #663).
                p.check(&mut self.disk[k], &mut self.folder[k], &self.inodes[k], self.checks_held);
            } else if p.out && ready {
                p.reopens = true;
                // Added back with them, a file edited in place has its pieces checked again (#910).
                p.recheck(&self.disk[k], &self.inodes[k], &self.stamps);
            }
            let disk = &self.disk[k];
            if std::mem::take(&mut p.reopens) {
                p.out = false;
                p.granted = [false; FILES];
                p.open = std::array::from_fn(|f| match disk[f] {
                    OnDisk::Absent => None,
                    _ => Some(self.inodes[p.pack][f]),
                });
            }
            for f in p.missing.iter().copied().filter(|&f| disk[f] == OnDisk::Absent) {
                p.open[f] = None;
            }
        }
    }

    /// Each torrent let run has its files granted, those not there made (#374): as it starts, before
    /// anything after it on its lane. One at its path that no note names, the file librqbit has open
    /// (none of it found by the check that read it, set Normal again since), is refused: it isn't the
    /// torrent's own, and its files don't match (gate PR 6, default deny).
    fn grant_running(&mut self, only: Option<TorrentId>) {
        let held = self.checks_held;
        // The files a held Move to Trash takes, by torrent: gone for rule 6 till it ends, those still
        // to go as well as the one it took (#773 `be22d24f`).
        let going: BTreeSet<(TorrentId, usize)> = self
            .pending
            .iter()
            .filter_map(|w| Some((w.id, w.trash.as_ref()?)))
            .flat_map(|(id, run)| run.previous.iter().map(move |(f, _)| (id, *f)))
            .collect();
        // Those whose files go to the Trash (a Delete, a Move to Trash; a Move is never held here): none of
        // their Off files is read till that ends (rule 6, `letgo::files_on_the_way`), but what was read before
        // stands, by torrent.
        let on_the_way: BTreeMap<TorrentId, Vec<(usize, u32, u32)>> =
            self.pending.iter().map(|w| (w.id, w.trash.as_ref().map(|run| run.read.clone()).unwrap_or_default())).collect();
        for (id, t) in &mut self.torrents {
            let Torrent::Pack(p) = t else { continue };
            if only.is_some_and(|only| only != *id) {
                continue;
            }
            if !p.runs() {
                continue;
            }
            // Rule 6, the gate's `Start` row (`off_gone(id) || off_takes_out(id)`): not while a file set Off
            // is to be let go of first, once the torrent is free (`let_go_off_and_gone`).
            // - `off_gone`: one librqbit has that's gone (to the Trash, say) or being taken there: after a
            //   Move to Trash, once it ends (#918). A stubbed one's file is its stub: gone only once it's lost
            //   what it held.
            // - `off_takes_out`: one that changed since noted, read and found not the torrent's, or with less
            //   of it hashing (`letgo::takes_out`). None is read while its torrent's files are on the way: one
            //   read before stands while it's as read.
            let gone = |f: usize| {
                let lost = match p.stubbed[f] {
                    true => p.have[f] > p.stub[f],
                    false => self.disk[p.pack][f] == OnDisk::Absent,
                };
                lost || going.contains(&(*id, f))
            };
            let (disk, inodes, stamps) = (&self.disk[p.pack], &self.inodes[p.pack], &self.stamps);
            let off_gone = (0..FILES).any(|f| p.off[f] && p.have[f].any() && gone(f));
            let off_takes_out = !self.unheard
                && match on_the_way.get(id) {
                    None => (0..FILES).any(|f| p.off[f] && !p.stubbed[f] && takes_out(p, f, disk, inodes, stamps)),
                    Some(read) => read.iter().any(|&(f, inode, writes)| {
                        p.off[f] && !p.stubbed[f] && disk[f] != OnDisk::Absent && inodes[f] == inode && stamp(stamps, inode) == writes
                    }),
                };
            if off_gone || off_takes_out {
                continue;
            }
            // One a note names that's gone isn't made: the grant refuses it, and a size check finds it
            // Missing files (#757).
            if (0..FILES).any(|f| !p.off[f] && self.disk[p.pack][f] == OnDisk::Absent && p.noted[f] != Note::None) {
                p.size_check(
                    &mut self.disk[p.pack],
                    &mut self.folder[p.pack],
                    &mut self.inodes[p.pack],
                    &self.stamps,
                    &mut self.made,
                    held,
                );
                continue;
            }
            let (disk, inodes) = (&self.disk[p.pack], &self.inodes[p.pack]);
            let theirs: Vec<usize> = (0..FILES)
                .filter(|&f| !p.off[f] && !p.granted[f] && disk[f] != OnDisk::Absent && p.open[f] == Some(inodes[f]))
                .filter(|&f| p.noted[f] != Note::Read && !p.noted[f].names(inodes[f]))
                .collect();
            // An empty file it gets is given its length: Phantom's own write.
            let emptied: Vec<usize> = (0..FILES).filter(|&f| !p.off[f] && self.disk[p.pack][f] == OnDisk::Empty).collect();
            for f in p.make_absent(&mut self.disk[p.pack], &mut self.folder[p.pack]) {
                let inode = self.made.one();
                self.inodes[p.pack][f] = inode;
                p.open[f] = Some(inode);
                p.noted[f] = Note::Of(inode, 0);
            }
            for f in emptied {
                *self.stamps.entry(self.inodes[p.pack][f]).or_default() += 1;
                if p.last_read[f] == LastRead::Now {
                    p.last_read[f] = LastRead::Nothing;
                }
            }
            for f in theirs {
                p.granted[f] = false;
                p.dont_match.insert(f);
            }
        }
    }

    /// Rule 6: a file set Off that librqbit has, and that isn't at its path (deleted or moved by
    /// hand, or to the Trash), is let go of once its torrent is free: Ready, in librqbit, with
    /// nothing on its lane (#276). It's taken out and added back without its pieces, at once: a
    /// let-go is never under way between two steps. Added back with its saved pieces, but a file it
    /// gets isn't the one noted: checked in full instead (#393). Not while files don't match: it's
    /// out of librqbit until a check (#646).
    fn let_go_off_and_gone(&mut self, only: Option<TorrentId>) {
        let (unheard, removed_next) = (self.unheard, self.removed_next);
        let busy: BTreeSet<TorrentId> = self.pending.iter().map(|w| w.id).collect();
        for (id, t) in &mut self.torrents {
            let Torrent::Pack(p) = t else { continue };
            if only.is_some_and(|only| only != *id) || busy.contains(id) {
                continue;
            }
            // Its files set Off all go together, once each that changed is read, whichever read lands first.
            if p.unavailable
                || p.delete_failed()
                || p.deleting()
                || p.unchecked
                || p.checking
                || !p.missing.is_empty()
                || !p.dont_match.is_empty()
            {
                continue;
            }
            let k = p.pack;
            let (disk, inodes) = (&self.disk[k], &self.inodes[k]);
            let mut out = false;
            // A stubbed one's file is its stub: what that held is gone with it (a Remove deleted it).
            for f in 0..FILES {
                if p.stubbed[f] && p.have[f] > p.stub[f] {
                    p.have[f] = p.stub[f];
                    out = true;
                }
            }
            for f in (0..FILES).filter(|&f| p.off[f] && !p.stubbed[f]).collect::<Vec<_>>() {
                match off_file(p.noted[f], disk[f], inodes[f], &self.stamps) {
                    OffFile::Kept => {}
                    OffFile::Read { .. } if unheard => {}
                    // Gone, or never there: its torrent's file is a stub from now on.
                    OffFile::Gone => {
                        out |= p.have[f].any();
                        p.lets_go(f);
                        p.stubbed[f] = true;
                    }
                    // Read: what hashes stays had; the torrent's still, noted where it is, else a stub
                    // holding what hashed.
                    OffFile::Read { own } => {
                        // Of what it had, what still hashes: added back without the rest, if it had any of
                        // that; a stub always, which librqbit then reads.
                        let kept = p.have[f].min(disk[f].held());
                        out |= !own || kept != p.have[f];
                        p.have[f] = kept;
                        if own {
                            p.noted[f] = Note::Read;
                        } else {
                            p.noted[f] = Note::None;
                            p.stubbed[f] = true;
                            // Every piece that hashes is copied in, had or not.
                            p.stub[f] = disk[f].held();
                            p.open[f] = None;
                            p.granted[f] = false;
                        }
                    }
                }
            }
            if !out {
                continue;
            }
            // Killed next, its let-go is cut short: the start checks it in full (rule 6).
            p.unsaved |= unheard && !removed_next;
            // Out of librqbit since a restart or a Move, `reopen` adds it, as it would have.
            match p.replaced(&self.disk[k], &self.inodes[k]) {
                _ if p.out => {}
                true => p.check(&mut self.disk[k], &mut self.folder[k], &self.inodes[k], self.checks_held),
                // Added back with the rest, a file edited in place has its pieces checked again (#910).
                false => {
                    p.reopens = true;
                    p.recheck(&self.disk[k], &self.inodes[k], &self.stamps);
                }
            }
        }
    }
}

/// What becomes of a file set Off, not stubbed, by rule 6 written out (not a call to `gate::off`).
enum OffFile {
    /// The torrent's file as noted: as it is.
    Kept,
    /// Nothing at its path.
    Gone,
    /// Changed since noted, or never noted: read, and `own` if a check would take it for the torrent's.
    Read { own: bool },
}

/// Rule 6 for a file set Off: `disk` at its path, file `inode`, as its note `noted` and the `stamps`
/// say. A file a check just read (`Note::Read`) is as noted.
fn off_file(noted: Note, disk: OnDisk, inode: u32, stamps: &BTreeMap<u32, u32>) -> OffFile {
    if disk == OnDisk::Absent {
        return OffFile::Gone;
    }
    let same = match noted {
        Note::Read => return OffFile::Kept,
        Note::Of(i, kept) if i == inode && kept == stamp(stamps, i) => return OffFile::Kept,
        Note::Of(i, _) => i == inode,
        Note::None => false,
    };
    let (matches, other, empty) = disk.read();
    OffFile::Read { own: !other && (same || matches || empty) }
}

/// The files set Off and not on disk of the torrent the next undo brings back, but those it puts
/// back from the trash. Each by its pack, whether that torrent has it at `S/<name>`, and its number.
fn coming_back_off_and_gone(model: &Model) -> Vec<(usize, bool, usize)> {
    let Some(press) = model.undo.last().map(|u| u.press) else { return Vec::new() };
    let top = model.undo.iter().rev().take_while(|u| u.press == press);
    top.flat_map(|u| {
        // (A Move to Trash's undo brings back no torrent.)
        let Undo { back: Torrent::Pack(p), items, files: None, place: None, priority: None, .. } = u else { return Vec::new() };
        let put_back: BTreeSet<usize> =
            items.iter().filter_map(|n| model.in_trash.iter().find(|t| t.n == *n)).flat_map(|t| t.files.iter().map(|(f, _)| *f)).collect();
        let off = (0..FILES).filter(|&f| p.off[f] && !put_back.contains(&f)).map(|f| (p.pack, p.placed[f], f));
        off.filter(|&(k, placed, f)| model.at_path(k, placed, f).is_none()).collect()
    })
    .collect()
}

/// The files of the torrents' packs that are set Off and not on disk.
fn off_and_gone(model: &Model) -> Vec<(usize, usize)> {
    let packs = model.torrents.values().filter_map(|t| match t {
        Torrent::Pack(p) => Some(p),
        Torrent::Magnet => None,
    });
    packs.flat_map(|p| (0..FILES).filter(|&f| p.off[f] && model.disk[p.pack][f] == OnDisk::Absent).map(move |f| (p.pack, f))).collect()
}

/// File `inode`'s stamp: how many times it was written (`Model::stamps`).
fn stamp(stamps: &BTreeMap<u32, u32>, inode: u32) -> u32 {
    stamps.get(&inode).copied().unwrap_or(0)
}

/// Whether `p`'s file `f`, set Off, is to be taken out once read (`letgo::takes_out`): it changed since
/// noted, and its read finds it not the torrent's, or with less of it hashing.
fn takes_out(p: &Pack, f: usize, disk: &[OnDisk; FILES], inodes: &[u32; FILES], stamps: &BTreeMap<u32, u32>) -> bool {
    matches!(off_file(p.noted[f], disk[f], inodes[f], stamps), OffFile::Read { own } if !own || disk[f].held() < p.have[f])
}

/// Whether a torrent is missing files: a crash then forgets which (ADR 0014).
fn missing_any(model: &Model) -> bool {
    model.torrents.values().any(|t| matches!(t, Torrent::Pack(p) if !p.missing.is_empty()))
}

/// Whether a restart may come: rule 10 decides each torrent's start, in any state, but one whose
/// Delete an Undo aborted, which comes back as an undo adds it.
fn restorable(model: &Model) -> bool {
    let aborted = |id: &TorrentId| model.pending.iter().any(|w| w.id == *id && w.aborted);
    model.torrents.iter().all(|(id, t)| match t {
        Torrent::Magnet => true,
        // Its Delete aborted, it comes back after the restart from what librqbit had of it then: as
        // for any, what it had must be what its files were (as they were kept aside, before any went),
        // a file Off too unless it was gone: librqbit's sampling reads none of a file it doesn't get,
        // so it never finds one Off changed by hand (#244's long run).
        Torrent::Pack(p) if p.deleting() && aborted(id) => p.deletion.stash().is_none_or(|stash| {
            let off_and_gone = |f: usize| p.off[f] && stash.kept[f] == OnDisk::Absent;
            // Nor of one that's the person's: none of it is had (#1070).
            (0..FILES)
                .filter(|&f| !p.missing.contains(&f) && !p.dont_match.contains(&f) && !off_and_gone(f))
                .all(|f| p.have[f] == stash.kept[f].held())
        }),
        Torrent::Pack(_) => true,
    })
}

/// A real engine in its own temp dir, driven one step at a time.
struct Sut {
    rt: tokio::runtime::Runtime,
    dir: TempDir,
    /// Its drives, waited for however long they take: `PATIENCE`'s clock would put off what a tick finds of one
    /// slow to answer to a later tick, and the same steps would land in another order (#1298).
    _patient: super::drives::Silence,
    engine: Option<Engine>,
    /// Each pack's .torrent.
    sources: Vec<Vec<u8>>,
    /// Each pack's file names, by index: the order the .torrent lists them in, then those it doesn't have.
    names: Vec<Vec<&'static str>>,
    /// The paths the trash refuses.
    refusing: Arc<Mutex<Vec<PathBuf>>>,
    /// The trash's gate, and the Delete waiting there.
    gate: super::trash::Gate,
    /// The checks' gate: closed, a check waits before its next read.
    checks: Arc<super::files::Gate>,
    /// The Deletes waiting at the gate, and the Undos aborting them, in the order they came.
    pending: Vec<tokio::task::JoinHandle<Result<(), super::Failure>>>,
    undos: Vec<tokio::task::JoinHandle<Result<proto::Undone, super::Failure>>>,
    /// Each pack's destination is its other one, as its torrent moved.
    elsewhere: [bool; PACKS],
    /// Which of each pack's files are at `S/<name>` in its folder (#358), as the model has it.
    placed: [[bool; FILES]; PACKS],
    /// Whether every pieces file is written again in place, with the bits it holds, as librqbit
    /// makes a torrent's storage: as the flusher of a session stopped before does, late (#765).
    late_saves: Arc<std::sync::atomic::AtomicBool>,
    /// The results landed, in their order.
    landed: std::cell::RefCell<Vec<(u8, TorrentId, usize)>>,
    /// What every start of the engine skipped as results landed ([`Skipped`](super::actor::landing::Skipped)).
    skips: super::actor::landing::Skips,
    /// A tick to come in this step, and how long till then ([`Step::Ticked`]).
    tick: std::cell::Cell<Option<usize>>,
    /// Within [`Step::LastFirst`].
    last_first: std::cell::Cell<bool>,
    /// The news to come in this step, and how many results land before it ([`Step::Told`]).
    told: std::cell::RefCell<Option<(usize, usize, Option<Unavailable>)>>,
    /// Within [`Step::AtOnce`], before its last step, or at its Kill.
    unheard: bool,
    /// Whether each check is over before the engine does anything else, from its next start on.
    checks_end_at_once: std::cell::Cell<bool>,
}

/// A step that fails with the gate held still ends: the runtime waits for the trash's thread.
impl Drop for Sut {
    fn drop(&mut self) {
        super::trash::hold(&self.gate, false);
        self.checks.hold(false);
    }
}

/// A tick's gate, open once dropped: a step that fails with the tick held still ends.
struct Opens(Arc<super::files::Gate>);

impl Drop for Opens {
    fn drop(&mut self) {
        self.0.hold(false);
    }
}

/// The model's disks: each destination that's there on a disk of its own with room to spare, its files' allocation read
/// as the engine reads it. The model has no free space, and the figure Finder shows, which the real probe
/// asks for, can take tens of seconds on a Mac while many engines write to its disk at once: the disk
/// stayed unknown past a step's settling, and with it what a torrent needs (#1218).
fn roomy_disks() -> super::space::Probe {
    Arc::new(|destination, files| super::space::Reading {
        // Like statfs, none where the destination can't be reached.
        disk: destination.exists().then(|| crate::platform::Disk {
            mount: AbsolutePath::new(destination).unwrap(),
            name: "Disk".into(),
            free_bytes: 1 << 50,
        }),
        allocated: files.keys().map(|f| (f.clone(), super::space::allocated(f))).collect(),
    })
}

/// What torrent `id` needs in `snapshot`: nothing when no disk lists it.
fn needs_of(snapshot: &super::snapshot::Snapshot, id: TorrentId) -> u64 {
    snapshot.volumes.iter().flat_map(|v| &v.needs).find(|n| n.id == id).map_or(0, |n| n.bytes)
}

impl Sut {
    /// Records the most torrent `id` needs in every snapshot published from now, until aborted.
    fn most_needed(&self, id: TorrentId) -> (std::sync::Arc<std::sync::Mutex<u64>>, tokio::task::JoinHandle<()>) {
        let most = std::sync::Arc::new(std::sync::Mutex::new(0));
        let mut published = self.engine().subscribe();
        let recorded = most.clone();
        let recording = self.rt.spawn(async move {
            loop {
                let needs = needs_of(&published.borrow_and_update().snapshot, id);
                {
                    let mut most = recorded.lock().unwrap();
                    *most = (*most).max(needs);
                }
                if published.changed().await.is_err() {
                    return;
                }
            }
        });
        (most, recording)
    }

    fn engine(&self) -> &Engine {
        self.engine.as_ref().expect("running")
    }

    /// Where the file is, its destination unavailable or not.
    fn file(&self, pack: usize, file: usize) -> PathBuf {
        self.folder(pack).join(self.rel(pack, file, self.placed[pack][file]))
    }

    /// A Place of torrent `id`'s `files` (#358), each to its other path in its pack's folder (`model`'s
    /// pack of it, or any for a torrent that has none).
    fn place_command(&self, model: &Model, id: TorrentId, files: &[usize]) -> TorrentCommand {
        let pack = match model.torrents.get(&id) {
            Some(Torrent::Pack(p)) => Some(p.pack),
            Some(Torrent::Magnet) | None => None,
        };
        let to = files
            .iter()
            .map(|&f| {
                let path = match pack {
                    Some(k) => self.rel(k, f, !self.placed[k][f]),
                    None => Path::new("S").join(NAMES[f]),
                };
                (f, proto::FilePath::of(&path).unwrap())
            })
            .collect();
        TorrentCommand::PlaceFiles { to, clash: None }
    }

    /// The person removes each pack's `S` left empty. Rule 8 keeps one on the way to none of its torrent's files (#1448),
    /// such as one an earlier torrent of it placed files in, and the pack's folder with it. The model has no folder in
    /// a pack's, so it's gone before what takes the pack's folder.
    fn clear_other_folders(&self) {
        for folder in (0..PACKS).map(|pack| self.folder(pack).join("S")) {
            if std::fs::read_dir(&folder).is_ok_and(|mut entries| entries.next().is_none()) {
                let _ = std::fs::remove_dir(folder);
            }
        }
    }

    /// The file's other path in its pack's folder (#358): where a Place takes it.
    fn aside(&self, pack: usize, file: usize) -> PathBuf {
        self.folder(pack).join(self.rel(pack, file, !self.placed[pack][file]))
    }

    /// The file's path in its pack's folder: its name, or (`other`) `S/<name>`.
    fn rel(&self, pack: usize, file: usize, other: bool) -> PathBuf {
        let name = self.names[pack][file];
        if other { Path::new("S").join(name) } else { PathBuf::from(name) }
    }

    /// The pack's folder, its destination unavailable or not.
    fn folder(&self, pack: usize) -> PathBuf {
        let moved = moved_away(self.dir.path(), pack);
        if moved.exists() { moved.join(format!("pack{pack}")) } else { self.here(pack).join(format!("pack{pack}")) }
    }

    /// The pack's destination now, and its other one.
    fn here(&self, pack: usize) -> PathBuf {
        if self.elsewhere[pack] { elsewhere(self.dir.path(), pack) } else { destination(self.dir.path(), pack) }
    }

    fn other(&self, pack: usize) -> PathBuf {
        if self.elsewhere[pack] { destination(self.dir.path(), pack) } else { elsewhere(self.dir.path(), pack) }
    }

    /// What's in the case's trash, by pack and file: each item is named after the path it had, a
    /// file of a pack or a pack's folder whole.
    fn trashed(&self) -> Vec<(usize, usize)> {
        let mut trashed = Vec::new();
        for entry in std::fs::read_dir(self.dir.path().join("trash")).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let parts: Vec<&str> = name.split('%').collect();
            let Some(at) = parts.iter().position(|p| p.starts_with("destination") || p.starts_with("elsewhere")) else {
                panic!("{name} isn't a pack's")
            };
            let pack: usize = parts[at].trim_start_matches("destination").trim_start_matches("elsewhere").parse().unwrap();
            let file_of =
                |n: &str| self.names[pack].iter().position(|x| *x == n).unwrap_or_else(|| panic!("{n} isn't a file of pack {pack}"));
            match &parts[at + 1..] {
                // A stub in Phantom's folder: not a file at a pack's path (the model keeps what it holds).
                [phantom, _hash, stubs, _] if *phantom == ".phantom" && *stubs == "stubs" => {}
                // A folder whole, with Finder's litter in it, which isn't the torrent's to count.
                [_folder] => {
                    // Its files, those placed in a folder in it too (#358).
                    let mut dirs = vec![entry.path()];
                    while let Some(dir) = dirs.pop() {
                        for f in std::fs::read_dir(dir).unwrap().flatten() {
                            match f.file_type().is_ok_and(|t| t.is_dir()) {
                                true => dirs.push(f.path()),
                                false if f.file_name() != ".DS_Store" => trashed.push((pack, file_of(&f.file_name().to_string_lossy()))),
                                false => {}
                            }
                        }
                    }
                }
                [_folder, file] | [_folder, _, file] => trashed.push((pack, file_of(file))),
                other => panic!("{other:?} in the trash"),
            }
        }
        trashed.sort();
        trashed
    }

    fn content(&self, pack: usize, file: usize) -> Vec<u8> {
        content(pack, self.names[pack][file])
    }

    /// Each file at a pack's paths (the torrent's, the person's, Finder's litter), by its device
    /// and inode.
    fn files_at_paths(&self) -> BTreeMap<PathBuf, (u64, u64)> {
        use crate::platform::fs::MetadataExt;
        let mut files = BTreeMap::new();
        for pack in 0..PACKS {
            let folder = self.folder(pack);
            let names = self.names[pack].iter().copied().chain(["mine.txt", ".DS_Store"]);
            for path in names.map(|n| folder.join(n)) {
                if let Ok(m) = crate::platform::fs::symlink_metadata(&path) {
                    files.insert(path, (m.dev(), m.ino()));
                }
            }
        }
        files
    }

    /// Finder's Put Back: the newest item in the trash of the pack's `file` (none: its folder) goes
    /// back to its path, its folder made if it went.
    fn put_back_by_hand(&self, pack: usize, file: Option<usize>) {
        let (in_pack, name) = ([format!("destination{pack}"), format!("elsewhere{pack}")], file.map(|f| self.names[pack][f]));
        let mut items: Vec<(usize, PathBuf)> = Vec::new();
        for entry in std::fs::read_dir(self.dir.path().join("trash")).into_iter().flatten().flatten() {
            let shown = entry.file_name().to_string_lossy().into_owned();
            let parts: Vec<&str> = shown.split('%').collect();
            let at = parts.iter().position(|p| in_pack.iter().any(|k| k == p));
            let ours = match (at, name) {
                // A file placed in `S` in its folder (#358) is one level further down.
                (Some(at), Some(name)) => matches!(parts.len() - at, 3 | 4) && parts[parts.len() - 1] == name,
                (Some(at), None) => parts.len() == at + 2,
                (None, _) => false,
            };
            if ours {
                items.push((parts[0].parse().unwrap(), entry.path()));
            }
        }
        let (_, from) = items.into_iter().max_by_key(|(n, _)| *n).expect("one in the trash");
        let to = match file {
            Some(f) => self.file(pack, f),
            None => self.folder(pack),
        };
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::rename(from, to).unwrap();
    }

    /// Killed: the actor ends first, so what was under way is never heard; then what it hasn't
    /// taken stays. A gate of its own for the next start.
    fn kill(&mut self) {
        self.rt.block_on(self.engine().kill());
        self.engine = None;
        super::trash::abandon(&self.gate);
        for waiting in std::mem::take(&mut self.pending) {
            let _ = self.rt.block_on(waiting);
        }
        for waiting in std::mem::take(&mut self.undos) {
            let _ = self.rt.block_on(waiting);
        }
        self.gate = Arc::default();
        // A Delete ⌘Z was stopping runs again at the start, and is stopped again (rule 10). Whether it has tidied the
        // torrent's empty folder by then is a race, and either is right (rule 8): held, the stop comes first.
        super::trash::hold(&self.gate, true);
        self.start();
        self.rt.block_on(self.engine().inspect(|_| ()));
        super::trash::hold(&self.gate, false);
        self.start_deletes_ended();
    }

    fn start(&mut self) {
        let config = EngineConfig {
            data_dir: self.dir.path().join("data"),
            download_dir: self.dir.path().join("downloads"),
            listen_port: 0,
            upnp: false,
            offline: true,
            // Often, so a step settles as soon as the engine has looked: the service's are 5 s and
            // `POLL_EVERY`.
            size_check_every: Duration::from_millis(50),
            poll_every: Duration::from_millis(50),
            trash: super::trash::into(self.dir.path().join("trash"), self.refusing.clone(), self.gate.clone()),
            speed_limits: Default::default(),
            seeding: Default::default(),
        };
        // A check in full waits; librqbit's sampling of what it saved, as a let-go adds a torrent
        // back, doesn't (#273): it's no check, and what's held behind it would wait for the gate.
        let session = super::session_folder(&config.data_dir);
        let late_saves = (self.late_saves.clone(), session.clone());
        let init_in: super::files::InitIn = Arc::new(move |destination, init| {
            if late_saves.0.load(std::sync::atomic::Ordering::SeqCst) {
                write_saves_again(&late_saves.1);
            }
            super::files::init_in(destination, init)
        });
        let factory = super::files::Factory::new(init_in).holding_full_checks(self.checks.clone(), session.clone());
        // Nothing waits for what's held at a gate, nor for the magnet's info, which never comes.
        let (gate, checks) = (self.gate.clone(), self.checks.clone());
        let held: super::actor::landing::Held = Arc::new(move |actor| {
            let held = |t: &super::actor::Torrent| match &t.lib {
                Lib::Adding(_) => MAGNET.contains(&t.record.info_hash),
                Lib::In(h) | Lib::Resuming(h) => {
                    let initializing = matches!(h.stats().state, librqbit::TorrentStatsState::Initializing { .. });
                    checks.is_held() && initializing && !super::bitv::path(&session, &t.record.info_hash).exists()
                }
                Lib::Rechecking(_) | Lib::Opening(_) | Lib::Out => false,
            };
            super::trash::held_at(&gate) + actor.torrents.values().filter(|t| held(t)).count()
        });
        let probes = super::Probes {
            disks: roomy_disks(),
            landing: Some(held),
            skips: self.skips.clone(),
            checks_end_at_once: self.checks_end_at_once.get(),
            ..super::Probes::real()
        };
        let add_into: super::actor::AddInto =
            Arc::new(|session, id, add, destination, factory| Box::pin(super::actor::add_into(session, id, add, destination, factory)));
        self.engine = Some(self.rt.block_on(Engine::start_with(config, add_into, factory, probes)).unwrap());
    }

    /// Starts a tick, and waits until it's held after `at` looks at the disk, or over: how it ends, and the
    /// gate it's held at.
    fn hold_tick(&self, at: usize) -> (tokio::task::JoinHandle<()>, Opens) {
        let gate = Opens(Arc::default());
        gate.0.hold(true);
        let tick = self.rt.spawn(self.engine().tick(Some((at, gate.0.clone()))));
        let deadline = Instant::now() + SETTLE;
        while !gate.0.waiting() && !tick.is_finished() {
            assert!(Instant::now() < deadline, "the tick didn't end in {SETTLE:?}");
            std::thread::sleep(Duration::from_millis(1));
        }
        (tick, gate)
    }

    /// The drive watch tells the engine of the pack's destination, if it's due ([`Step::Told`]). That it starts nothing by
    /// itself, the actor holds in every test (`Actor::away_as_told`).
    async fn tell_due(&self) {
        let Some((_, pack, unavailable)) = self.told.borrow_mut().take_if(|(at, ..)| *at == 0) else { return };
        let folder = AbsolutePath::new(self.here(pack)).unwrap();
        or_stuck(self.engine().tell(super::drive_watch::News { folder, unavailable })).await;
    }

    /// Lands what a job came to, after [`Step::Ticked`]'s tick or [`Step::Told`]'s news if it's due; with none left, the
    /// landing ticks.
    async fn land(&self) -> Result<Landed, Failure> {
        self.tell_due().await;
        let due = self.tick.take();
        if due == Some(0) {
            self.engine().tick(None).await;
        }
        let landed = self.engine().land(self.last_first.get()).await?;
        if let Landed::One(what) = landed {
            self.landed.borrow_mut().push(what);
            self.tick.set(due.and_then(|n| n.checked_sub(1)));
            if let Some((at, ..)) = &mut *self.told.borrow_mut() {
                *at -= 1;
            }
        }
        Ok(landed)
    }

    /// Runs a client call, which must be answered: what it waits for of the engine's jobs lands, and no more.
    fn call<T, E>(&self, call: impl Future<Output = Result<T, E>>) -> Result<T, E> {
        self.rt.block_on(async {
            let mut call = std::pin::pin!(call);
            // SETTLE passes with nothing left to land, as in `land_all`: a loaded machine slows every save and job (#1401).
            let (mut landed, mut idle) = (0, None);
            loop {
                // Sent as it's polled, then handled: what's answered by then, nothing lands for.
                if let Poll::Ready(answer) = std::future::poll_fn(|cx| Poll::Ready(call.as_mut().poll(cx))).await {
                    return answer;
                }
                let _ = or_stuck(self.engine().try_inspect(|_| ())).await;
                if let Poll::Ready(answer) = std::future::poll_fn(|cx| Poll::Ready(call.as_mut().poll(cx))).await {
                    return answer;
                }
                let came = or_stuck(self.land()).await;
                if let Ok(Landed::One(_)) = came {
                    (landed, idle) = (landed + 1, None);
                    continue;
                }
                let since = *idle.get_or_insert_with(Instant::now);
                assert!(
                    since.elapsed() < SETTLE,
                    "a command isn't answered, {landed} jobs landed for it and none in {SETTLE:?} since; the last tick: {came:?}"
                );
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
    }

    fn view(&self) -> View {
        let engine = self.engine();
        let listing = self.rt.block_on(engine.listing());
        let theirs: BTreeMap<TorrentId, BTreeSet<usize>> = self.rt.block_on(engine.inspect(|actor| {
            actor
                .torrents
                .iter()
                .map(|(id, t)| {
                    let (there, noted) = (crate::engine::actor::present_now(&t.record), crate::engine::actor::noted_now(&t.record));
                    (*id, there.difference(&noted).copied().collect())
                })
                .collect()
        }));
        let torrents = listing
            .into_iter()
            .map(|t| {
                let details = self.rt.block_on(engine.details(t.id));
                let files = match &details {
                    Ok(details) => details.files.iter().map(|f| (f.priority, f.missing, f.on_disk)).collect(),
                    Err(_) => Vec::new(),
                };
                let numbered = match &details {
                    Ok(details) => details.files.iter().map(|f| f.progress_bytes.is_some()).collect(),
                    Err(_) => Vec::new(),
                };
                // How far a check has got isn't the model's to say.
                let progress = match t.status {
                    Status::Checking => Some(0),
                    _ => t.content.and_then(|c| c.progress_bytes),
                };
                // The reason's path with the case's dir as `/`, and the pack's other destination as
                // its own, as in the model.
                let status = match t.status {
                    Status::DestinationUnavailable { reason: Unavailable::FolderMissing { path } } => {
                        let path = proto::platform::test_path("/").join(path.strip_prefix(self.dir.path()).unwrap_or(&path));
                        let path = PathBuf::from(path.to_string_lossy().replace("elsewhere", "destination"));
                        let path = AbsolutePath::new(path).unwrap();
                        Status::DestinationUnavailable { reason: Unavailable::FolderMissing { path } }
                    }
                    // What's wrong is the model's to say, not how it's worded.
                    Status::Error { .. } => Status::Error { failure: proto::TorrentFailure::Librqbit { detail: String::new() } },
                    status => status,
                };
                // Of the files it gets: the note of one set Off goes as it's let go of, and comes back with its
                // file from the Trash, which the model doesn't follow.
                let gets = |f: &usize| files.get(*f).is_some_and(|(priority, ..)| priority.gets());
                let leaves: BTreeSet<usize> = match status {
                    Status::Checking | Status::Unchecked => BTreeSet::new(),
                    _ => theirs.get(&t.id).map(|l| l.iter().copied().filter(gets).collect()).unwrap_or_default(),
                };
                Listed { id: t.id, status, progress_bytes: progress, files, numbered, leaves }
            })
            .collect();
        let disk = std::array::from_fn(|k| std::array::from_fn(|f| on_disk(&self.file(k, f), &self.content(k, f))));
        let volumes = self.rt.block_on(engine.inspect(|actor| actor.published.borrow().snapshot.volumes.clone()));
        let needs = volumes.iter().flat_map(|v| v.needs.iter().map(|n| (n.id, n.bytes))).collect();
        let in_folder = |k: usize, name: &str| self.folder(k).join(name).exists();
        let folder = std::array::from_fn(|k| self.folder(k).is_dir());
        View {
            torrents,
            needs,
            disk,
            trashed: self.trashed(),
            folder,
            mine: std::array::from_fn(|k| in_folder(k, "mine.txt")),
            litter: std::array::from_fn(|k| in_folder(k, ".DS_Store")),
            undo: engine.subscribe().borrow().snapshot.undo.iter().map(|u| proto::Undoable { seq: 0, ..u.clone() }).collect(),
            away: std::array::from_fn(|k| {
                std::array::from_fn(|f| {
                    on_disk(&self.other(k).join(format!("pack{k}")).join(self.rel(k, f, self.placed[k][f])), &self.content(k, f))
                })
            }),
            aside: std::array::from_fn(|k| std::array::from_fn(|f| on_disk(&self.aside(k, f), &self.content(k, f)))),
            staged: std::array::from_fn(|k| {
                let staged = |root: PathBuf| {
                    std::fs::read_dir(root)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .any(|e| e.file_name().to_string_lossy().starts_with(".phantom-moving"))
                };
                staged(self.here(k)) || staged(self.other(k))
            }),
        }
    }

    /// The snapshot clients read is the one the actor's state makes now: nothing it changed went
    /// unpublished.
    fn published_is_current(&self) {
        let (published, current) =
            self.rt.block_on(self.engine().inspect(|actor| (actor.published.borrow().snapshot.clone(), actor.snapshot())));
        assert_eq!(published, current, "the published snapshot isn't the actor's state");
    }

    /// Lands what every job of the engine comes to, until a tick starts nothing more (`actor/landing.rs`):
    /// the engine has then looked at librqbit and at the disk as they are.
    fn land_all(&self) {
        // SETTLE passes with nothing landing, not in all: a loaded machine slows every job, and many
        // engines side by side (#1097) take long in all, while a stuck one lands nothing.
        let mut deadline = Instant::now() + SETTLE;
        let mut ticks = 0; // Since anything landed.
        while let Ok(landed) = self.rt.block_on(self.land()) {
            match landed {
                Landed::One(_) => (deadline, ticks) = (Instant::now() + SETTLE, 0),
                Landed::Ticked(left) => {
                    ticks += 1;
                    let late = Instant::now() >= deadline;
                    assert!(!late, "the engine's jobs didn't settle in {SETTLE:?}: {ticks} ticks, the last left {left:?}");
                    std::thread::sleep(Duration::from_millis(1));
                }
                Landed::Settled => return,
            }
        }
    }

    /// Rule 6, read from the engine, not predicted by the model: the files set Off and not at their
    /// paths of which librqbit has a piece wholly inside (more than the pieces shared with a neighbour
    /// hold), of each torrent free to let go (in librqbit and not checking it, Ready, nothing on its
    /// lane). Settled, there are none.
    fn offered_off_gone(&self) -> Vec<(TorrentId, usize)> {
        self.rt.block_on(self.engine().inspect(|actor| {
            let mut offered = Vec::new();
            for (&id, t) in &actor.torrents {
                let (Some(info), crate::engine::machine::librqbit::Lib::In(handle)) = (&t.record.info, &t.lib) else { continue };
                let stats = handle.stats();
                let idle = actor.steps.machine().idle(id);
                if !idle
                    || !matches!(t.lifecycle.phase, lifecycle::Phase::Ready)
                    || matches!(stats.state, librqbit::TorrentStatsState::Initializing { .. })
                {
                    continue;
                }
                let (paths, shared) = (t.record.paths(), info.shared_bytes());
                for (i, had) in stats.file_progress.iter().enumerate() {
                    if !t.record.gets(i) && paths.get(i).is_some_and(|p| !p.exists()) && shared.get(i).is_some_and(|s| had > s) {
                        offered.push((id, i));
                    }
                }
            }
            offered
        }))
    }

    /// Waits for the Deletes a start finishes (rule 10) to end: no client waits on one, and its
    /// torrent is off the list while it runs, as any Delete's is. The model finishes each at once.
    fn start_deletes_ended(&self) {
        let deadline = Instant::now() + SETTLE;
        let deleting = || {
            self.rt.block_on(
                self.engine()
                    .inspect(|actor| actor.torrents.values().any(|t| matches!(t.lifecycle.phase, lifecycle::Phase::Deleting { .. }))),
            )
        };
        while deleting() {
            self.land_all();
            assert!(Instant::now() < deadline, "a Delete the start finishes didn't end in {SETTLE:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits for the engine to show what the model says, and fails with the difference if it
    /// doesn't in time. Not while librqbit still reads the saved pieces of a torrent added back with
    /// them (`Lib::Resuming`, whose row stays as it was), nor while its edited files are checked again before
    /// that (`Lib::Rechecking`, #1407): the step is over only once that read is,
    /// with checks held too, as their gate never holds it. A file changed after it is the next step's
    /// (#773 `cc 16bcbbc3…`, #950).
    fn settle(&self, model: &Model) {
        let deadline = Instant::now() + SETTLE;
        let resuming =
            || {
                self.rt.block_on(self.engine().inspect(|actor| {
                    actor.torrents.values().any(|t| matches!(t.lib, Lib::Resuming(_) | Lib::Rechecking(_) | Lib::Opening(_)))
                }))
            };
        loop {
            self.land_all();
            let seen = self.view().told();
            let want = model.view().told();
            if seen == want && !resuming() {
                self.published_is_current();
                return;
            }
            if Instant::now() > deadline {
                assert_eq!(seen, want, "the engine didn't settle where the model says in {SETTLE:?}");
                panic!("librqbit still reads a torrent's saved pieces after {SETTLE:?}");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// The pack's destination: it's in its own folder there.
fn destination(dir: &Path, pack: usize) -> PathBuf {
    dir.join(format!("destination{pack}"))
}

/// Where the pack's destination is while it's unavailable.
fn moved_away(dir: &Path, pack: usize) -> PathBuf {
    dir.join(format!("away{pack}"))
}

/// The pack's other destination, which its torrent moves to and back from.
fn elsewhere(dir: &Path, pack: usize) -> PathBuf {
    dir.join(format!("elsewhere{pack}"))
}

fn pack_dir(dir: &Path, pack: usize) -> PathBuf {
    destination(dir, pack).join(format!("pack{pack}"))
}

/// The bytes of the pack's file, different for every file.
fn content(pack: usize, name: &str) -> Vec<u8> {
    let file = NAMES.iter().position(|n| *n == name).unwrap();
    (0..FULL as usize).map(|n| (n * 7 + file * 31 + pack * 101) as u8).collect()
}

fn on_disk(path: &Path, valid: &[u8]) -> OnDisk {
    let Ok(bytes) = std::fs::read(path) else { return OnDisk::Absent };
    let zeros = |bytes: &[u8]| bytes.iter().all(|b| *b == 0);
    match () {
        () if bytes == valid => OnDisk::Valid,
        () if bytes.is_empty() => OnDisk::Empty,
        () if zeros(&bytes) && super::space::allocated(path) < valid.len() as u64 => OnDisk::Sparse,
        () if zeros(&bytes) => OnDisk::Zeros,
        () if bytes.len() == valid.len() && bytes[..PIECE] == valid[..PIECE] && zeros(&bytes[PIECE..]) => OnDisk::Half,
        () if bytes.len() == valid.len() && bytes[..PIECE] == valid[..PIECE] => OnDisk::Junk,
        () => OnDisk::Other,
    }
}

/// What a `Put` writes into a file of `valid` bytes: piece 0 the torrent's, then piece 1 zeros (`Half`) or other bytes
/// (`Junk`), or zeros throughout, or nothing.
fn put_bytes(what: OnDisk, valid: &[u8]) -> Vec<u8> {
    match what {
        OnDisk::Half => [&valid[..PIECE], &vec![0; PIECE][..]].concat(),
        OnDisk::Junk => [&valid[..PIECE], &vec![0xa5; PIECE][..]].concat(),
        OnDisk::Zeros => vec![0; valid.len()],
        OnDisk::Empty => Vec::new(),
        OnDisk::Valid | OnDisk::Absent | OnDisk::Other | OnDisk::Sparse => unreachable!("not put: {what:?}"),
    }
}

impl StateMachineTest for EngineModel {
    type SystemUnderTest = Sut;
    type Reference = EngineModel;

    fn init_test(model: &Model) -> Sut {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("data")).unwrap();
        std::fs::create_dir_all(dir.path().join("downloads")).unwrap();
        let sources: Vec<Vec<u8>> = (0..PACKS)
            .map(|k| {
                crate::platform::removable(&destination(dir.path(), k));
                crate::platform::removable(&elsewhere(dir.path(), k));
                let folder = pack_dir(dir.path(), k);
                std::fs::create_dir_all(&folder).unwrap();
                std::fs::create_dir_all(elsewhere(dir.path(), k)).unwrap();
                for name in &NAMES[..model.count[k]] {
                    std::fs::write(folder.join(name), content(k, name)).unwrap();
                }
                let called = named(k, model.dotted);
                let options = librqbit::CreateTorrentOptions {
                    name: Some(&called),
                    trackers: vec!["http://127.0.0.1:1/announce".into()],
                    piece_length: Some(PIECE as u32),
                };
                let created = rt.block_on(async {
                    let spawner = librqbit::spawn_utils::BlockingSpawner::new(1);
                    librqbit::create_torrent(&folder, options, &spawner).await.unwrap()
                });
                created.as_bytes().unwrap().to_vec()
            })
            .collect();
        let names = sources
            .iter()
            .map(|bytes| {
                let files = librqbit::torrent_from_bytes(bytes).unwrap().info.data.files.unwrap();
                let name = |path: &[_]| NAMES.into_iter().find(|n| n.as_bytes() == path).unwrap();
                let listed: Vec<&str> = files.iter().map(|f| name(f.path[0].as_ref())).collect();
                // Then those it doesn't have, never at their paths.
                let not = NAMES.into_iter().filter(|n| !listed.contains(n));
                listed.iter().copied().chain(not).collect()
            })
            .collect();
        let hour = Duration::from_secs(3600);
        let patient = super::drives::silence(dir.path(), super::drives::Patience { wait: hour, unavailable_after: hour });
        patient.answers(true);
        let mut sut = Sut {
            rt,
            dir,
            _patient: patient,
            engine: None,
            sources,
            names,
            refusing: Arc::default(),
            gate: Arc::default(),
            checks: Arc::default(),
            pending: Vec::new(),
            undos: Vec::new(),
            elsewhere: [false; PACKS],
            placed: [[false; FILES]; PACKS],
            late_saves: Arc::default(),
            landed: Default::default(),
            skips: Default::default(),
            tick: Default::default(),
            last_first: Default::default(),
            told: Default::default(),
            unheard: false,
            checks_end_at_once: Default::default(),
        };
        sut.start();
        sut
    }

    fn apply(mut sut: Sut, model: &Model, step: Step) -> Sut {
        if let Step::LastFirst(step) = step {
            sut.last_first.set(true);
            sut = <Self as StateMachineTest>::apply(sut, model, *step);
            sut.last_first.set(false);
            return sut;
        }
        if let Step::Told { at, pack, unavailable, step } = step {
            sut.told.replace(Some((at, pack, unavailable)));
            sut.rt.block_on(sut.tell_due());
            sut = <Self as StateMachineTest>::apply(sut, model, *step);
            sut.told.replace(None);
            return sut;
        }
        if let Step::Ticked { at, step } = step {
            sut.tick.set(Some(at));
            sut = <Self as StateMachineTest>::apply(sut, model, *step);
            sut.tick.set(None);
            return sut;
        }
        if let Step::AtOnce(steps) = step {
            let last = steps.len() - 1;
            // A state more than its steps: its checks are held till it's answered (`Model::holds_checks_for`).
            let released = model.trail.get(steps.len());
            if released.is_some() {
                sut.checks.hold(true);
            }
            for (n, (step, model)) in steps.into_iter().zip(&model.trail).enumerate() {
                // A file deleted by hand that Phantom makes again: whether it's made before the command is decided is
                // a race (the watcher's look against the command), and either is right. The look comes first here,
                // and settles; the model has it so (#773 `0b3d99e3`).
                let made_again = matches!(step, Step::DeleteFile { pack, file } if model.disk[pack][file] != OnDisk::Absent);
                sut.unheard = (n < last && !made_again) || matches!(step, Step::Kill);
                sut = <Self as StateMachineTest>::apply(sut, model, step);
            }
            if let Some(released) = released {
                sut = <Self as StateMachineTest>::apply(sut, released, Step::ReleaseChecks);
            }
            return sut;
        }
        if let Step::Burst(steps) = step {
            for (step, model) in steps.into_iter().zip(&model.trail) {
                sut = <Self as StateMachineTest>::apply(sut, model, step);
            }
            return sut;
        }
        let engine = sut.engine();
        // A check never raises what a torrent needs (#127): no snapshot from its start until it's
        // settled has it needing more than before, however far the check has got. A file deleted just
        // before it (`AtOnce`) isn't in the snapshot yet: what it needs then is the model's.
        let checked = match &step {
            Step::Check(id) => {
                let shown = needs_of(&engine.subscribe().borrow().snapshot, *id);
                let needs = match model.torrents.get(id) {
                    Some(Torrent::Pack(p)) => p.needs(&model.disk[p.pack]).unwrap_or(0),
                    Some(Torrent::Magnet) | None => 0,
                };
                Some((*id, shown.max(needs), sut.most_needed(*id)))
            }
            _ => None,
        };
        // The oracle: no undo moves a file at a path it didn't take from the Trash (rule 9).
        // But a Place's (#358): it places files back, as a Place does.
        let placing =
            engine.subscribe().borrow().snapshot.undo.last().is_some_and(|u| matches!(u.action, proto::UndoAction::PlaceFiles { .. }));
        let files_before = match step {
            Step::Undo | Step::UndoCutShort if model.answer != Answer::Pending && !placing => Some(sut.files_at_paths()),
            _ => None,
        };
        // Held at a look of its tick while the files change.
        let ticking = sut.tick.take().filter(|&at| {
            let by_hand = step.by_hand();
            sut.tick.set((!by_hand).then_some(at));
            by_hand
        });
        let ticking = ticking.map(|at| sut.hold_tick(at));
        if matches!(step, Step::Delete(_) | Step::Selection { delete: true, .. } | Step::Move(_)) {
            sut.clear_other_folders();
        }
        let answer = match &step {
            Step::Add { pack, paused } => {
                let (source, destination) = match pack {
                    Some(k) => (AddSource::TorrentFile(sut.sources[*k].clone()), sut.here(*k)),
                    None => (AddSource::Magnet(MAGNET.into()), sut.dir.path().join("downloads")),
                };
                // Parsed at the edge, as the service does: one unavailable is refused there.
                match Destination::parse(AbsolutePath::new(destination).unwrap()) {
                    Ok(destination) => match sut.call(engine.add(super::Fetched::local(source), *paused, destination)) {
                        Ok(added) => Answer::Added(added),
                        Err(e) => panic!("adding failed: {e:?}"),
                    },
                    Err(_) => Answer::Err,
                }
            }
            Step::AddRefused { pack, which } => {
                let (name, files) = odd::REFUSED[*which];
                let source = super::Fetched::local(AddSource::TorrentFile(odd::torrent(name, files)));
                // Paused or not, it's never listed: what comes next would find it.
                match Destination::parse(AbsolutePath::new(sut.here(*pack)).unwrap()) {
                    Ok(destination) => ok(sut.call(engine.add(source, false, destination)).map(drop)),
                    Err(_) => Answer::Err,
                }
            }
            Step::Pause(id) => ok(sut.call(engine.command(*id, TorrentCommand::Pause))),
            Step::Resume(id) => ok(sut.call(engine.command(*id, TorrentCommand::Resume))),
            Step::Check(id) => ok(sut.call(engine.command(*id, TorrentCommand::Check))),
            Step::CancelCheck(id) => ok(sut.call(engine.command(*id, TorrentCommand::CancelCheck))),
            Step::HoldChecks => {
                sut.checks.hold(true);
                Answer::None
            }
            Step::ReleaseChecks => {
                sut.checks.hold(false);
                Answer::None
            }
            Step::Remove(id) => ok(sut.call(engine.command(*id, TorrentCommand::Remove))),
            Step::Selection { delete, ids } => {
                let command = if *delete { TorrentCommand::Delete } else { TorrentCommand::Remove };
                let failed = sut.call(engine.commands(ids.clone(), command)).expect("answered");
                Answer::Each(ids.iter().map(|id| (*id, failed.iter().all(|(f, _)| f != id))).collect())
            }
            // Waits at the gate, while the next steps run. Only once its first item is taken, as the
            // model has it: an Undo sooner stops it before it takes any, and it's back at once (#752).
            Step::Delete(id) if model.answer == Answer::Pending => {
                let waiting = super::trash::waiters(&sut.gate);
                let later = sut.rt.block_on(engine.sent(*id, TorrentCommand::Delete));
                sut.pending.push(sut.rt.spawn(later));
                sut.land_all();
                let deadline = Instant::now() + SETTLE;
                while super::trash::waiters(&sut.gate) <= waiting {
                    assert!(Instant::now() < deadline, "the Delete of torrent {id} didn't reach the trash's gate in {SETTLE:?}");
                    std::thread::sleep(Duration::from_millis(5));
                }
                Answer::Pending
            }
            Step::Delete(id) => ok(sut.call(engine.command(*id, TorrentCommand::Delete))),
            Step::SetPriority { id, file, priority } => {
                ok(sut.call(engine.command(*id, TorrentCommand::SetPriority { files: vec![*file], priority: *priority })))
            }
            // Waits at the gate after its first file, as a Delete does.
            Step::TrashFiles { id, files } if model.answer == Answer::Pending => {
                let waiting = super::trash::waiters(&sut.gate);
                let later = sut.rt.block_on(engine.sent(*id, TorrentCommand::TrashFiles { files: files.clone() }));
                sut.pending.push(sut.rt.spawn(later));
                sut.land_all();
                let deadline = Instant::now() + SETTLE;
                while super::trash::waiters(&sut.gate) <= waiting {
                    assert!(Instant::now() < deadline, "the Move to Trash of torrent {id} didn't reach the trash's gate in {SETTLE:?}");
                    std::thread::sleep(Duration::from_millis(5));
                }
                Answer::Pending
            }
            Step::TrashFiles { id, files } => ok(sut.call(engine.command(*id, TorrentCommand::TrashFiles { files: files.clone() }))),
            Step::DeleteFile { pack, file } => {
                let _ = std::fs::remove_file(sut.file(*pack, *file));
                Answer::None
            }
            Step::PutBack { pack, file } => {
                write(sut.dir.path(), &sut.file(*pack, *file), &sut.content(*pack, *file));
                Answer::None
            }
            Step::Overwrite { pack, file } => {
                write(sut.dir.path(), &sut.file(*pack, *file), &vec![0xee; FULL as usize]);
                Answer::None
            }
            Step::Put { pack, file, what } => {
                write(sut.dir.path(), &sut.file(*pack, *file), &put_bytes(*what, &sut.content(*pack, *file)));
                Answer::None
            }
            Step::Edit { pack, file } => {
                use crate::platform::fs::FileExt;
                let file = std::fs::OpenOptions::new().write(true).open(sut.file(*pack, *file)).unwrap();
                file.write_all_at(&vec![0xa5; PIECE], PIECE as u64).unwrap();
                Answer::None
            }
            Step::DestinationGone { pack } => {
                std::fs::rename(sut.here(*pack), moved_away(sut.dir.path(), *pack)).unwrap();
                Answer::None
            }
            Step::DestinationBack { pack } => {
                std::fs::rename(moved_away(sut.dir.path(), *pack), sut.here(*pack)).unwrap();
                Answer::None
            }
            Step::Move(id) => {
                let pack = sut.rt.block_on(engine.listing()).iter().find(|t| t.id == *id).and_then(|t| t.name.clone());
                let pack = pack.and_then(|n| pack_named(&n));
                let to = match pack {
                    Some(k) => sut.other(k),
                    None => elsewhere(sut.dir.path(), 0),
                };
                let answer =
                    ok(sut.call(engine.command(*id, TorrentCommand::Move { to: AbsolutePath::new(to).unwrap(), clash: None, name: None })));
                sut.elsewhere = model.elsewhere;
                answer
            }
            Step::MoveAnswered { id, choice } => {
                let pack = sut.rt.block_on(engine.listing()).iter().find(|t| t.id == *id).and_then(|t| t.name.clone());
                let pack = pack.and_then(|n| pack_named(&n));
                let to = AbsolutePath::new(match pack {
                    Some(k) => sut.other(k),
                    None => elsewhere(sut.dir.path(), 0),
                })
                .unwrap();
                // What the dialog was shown: the files there as `Clashes` finds them now.
                let found = sut.rt.block_on(engine.clashes(vec![*id], to.clone(), Default::default())).unwrap_or_default();
                let found = found.into_iter().find(|c| c.id == *id).map(|c| c.files).unwrap_or_default();
                let clash = Some(choice.answered(found));
                let answer = ok(sut.call(engine.command(*id, TorrentCommand::Move { to, clash, name: None })));
                sut.elsewhere = model.elsewhere;
                answer
            }
            // Asked first, as the clash dialog is: refused for a clash, it's sent again with the answer, for
            // the files the refusal named. Anything else is its answer: one with nothing to ask does as an
            // answered one would.
            Step::Place { id, files, choice } => {
                let TorrentCommand::PlaceFiles { to, .. } = sut.place_command(model, *id, files) else { unreachable!() };
                let asked = sut.call(engine.command(*id, TorrentCommand::PlaceFiles { to: to.clone(), clash: None }));
                match (asked, choice) {
                    (Err(Failure::Refused(proto::Refusal::Torrent { why: TorrentRefusal::Clash { files: found }, .. })), Some(choice)) => {
                        let clash = Some(choice.answered(found));
                        ok(sut.call(engine.command(*id, TorrentCommand::PlaceFiles { to, clash })))
                    }
                    (asked, _) => ok(asked),
                }
            }
            Step::PlaceCrashed { id, files, once_moved } => {
                let command = sut.place_command(model, *id, files);
                let crashed = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let hold = crashed.clone();
                let once_moved = *once_moved;
                sut.rt.block_on(engine.inspect(move |a| match once_moved {
                    false => a.hooks.move_hold.crash_before_take_out = Some(hold),
                    true => a.hooks.move_hold.crash_once_moved = Some(hold),
                }));
                let later = sut.rt.block_on(engine.sent(*id, command));
                let answer = sut.rt.spawn(later);
                let start = Instant::now();
                sut.land_all();
                while !crashed.load(std::sync::atomic::Ordering::SeqCst) {
                    assert!(start.elapsed() < 3 * SETTLE, "the Place never got to its crash");
                    std::thread::sleep(Duration::from_millis(5));
                }
                answer.abort();
                sut.kill();
                Answer::None
            }
            Step::TrashCrashed { id, files } => {
                let crashed = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let went = crashed.clone();
                sut.rt.block_on(engine.inspect(move |a| a.hooks.crash_letting_go = Some((super::actor::letgo::CrashAt::Went, went))));
                let later = sut.rt.block_on(engine.sent(*id, TorrentCommand::TrashFiles { files: files.clone() }));
                let answer = sut.rt.spawn(later);
                let start = Instant::now();
                while !crashed.load(std::sync::atomic::Ordering::SeqCst) {
                    assert!(start.elapsed() < 3 * SETTLE, "the Move to Trash never got to its crash");
                    drop(sut.rt.block_on(sut.land()));
                }
                answer.abort();
                sut.kill();
                Answer::None
            }
            Step::PutAside { pack, file, what } => {
                let bytes = match what {
                    OnDisk::Valid => sut.content(*pack, *file),
                    _ => vec![0xee; FULL as usize],
                };
                write(sut.dir.path(), &sut.aside(*pack, *file), &bytes);
                Answer::None
            }
            Step::MoveAside { pack, file } => {
                let to = sut.aside(*pack, *file);
                std::fs::create_dir_all(to.parent().unwrap()).unwrap();
                std::fs::rename(sut.file(*pack, *file), to).unwrap();
                Answer::None
            }
            Step::Refuse(refusing) => {
                let sut = &sut;
                // Refused wherever the destination is: a locked file stays locked as a drive is
                // disconnected and connected again (#207), and as its torrent moves.
                let paths = refusing.iter().flat_map(|&(k, file)| {
                    let dir = sut.dir.path();
                    // A file at either of its paths in its folder (#358).
                    [destination(dir, k), elsewhere(dir, k), moved_away(dir, k)].into_iter().flat_map(move |dir| match file {
                        Some(f) => [false, true].map(|other| dir.join(format!("pack{k}")).join(sut.rel(k, f, other))).to_vec(),
                        None => vec![dir.join(format!("pack{k}"))],
                    })
                });
                *sut.refusing.lock().unwrap() = paths.collect();
                Answer::None
            }
            Step::WriteMine { pack } => {
                write(sut.dir.path(), &sut.folder(*pack).join("mine.txt"), b"mine");
                Answer::None
            }
            Step::PutAway { pack, file, what } => {
                let bytes = match what {
                    OnDisk::Valid => sut.content(*pack, *file),
                    _ => vec![0xee; FULL as usize],
                };
                write(
                    sut.dir.path(),
                    &sut.other(*pack).join(format!("pack{pack}")).join(sut.rel(*pack, *file, sut.placed[*pack][*file])),
                    &bytes,
                );
                Answer::None
            }
            Step::Relocate { pack } => {
                let to = sut.other(*pack).join(format!("pack{pack}"));
                if to.exists() {
                    std::fs::remove_dir(&to).unwrap();
                }
                std::fs::create_dir_all(sut.other(*pack)).unwrap();
                std::fs::rename(sut.here(*pack).join(format!("pack{pack}")), to).unwrap();
                Answer::None
            }
            Step::HoldTrash => {
                super::trash::hold(&sut.gate, true);
                Answer::None
            }
            Step::Burst(_) | Step::Ticked { .. } | Step::LastFirst(_) | Step::Told { .. } | Step::AtOnce(_) => {
                unreachable!("carried out step by step above")
            }
            Step::ReleaseTrash => {
                super::trash::hold(&sut.gate, false);
                if sut.pending.is_empty() {
                    Answer::None
                } else {
                    let deletes = std::mem::take(&mut sut.pending)
                        .into_iter()
                        .map(|waiting| ok(sut.call(async { waiting.await.expect("the Delete's task") })))
                        .collect();
                    let undos = std::mem::take(&mut sut.undos)
                        .into_iter()
                        .map(|waiting| ok(sut.call(async { waiting.await.expect("the Undo's task") }).map(drop)))
                        .collect();
                    Answer::Released { deletes, undos }
                }
            }
            Step::WriteLitter { pack } => {
                write(sut.dir.path(), &sut.folder(*pack).join(".DS_Store"), b"finder");
                Answer::None
            }
            // Aborting a Delete at the gate: answered once it opens.
            Step::Undo if model.answer == Answer::Pending => {
                let later = sut.rt.block_on(engine.undo_sent());
                sut.undos.push(sut.rt.spawn(later));
                Answer::Pending
            }
            Step::Undo => ok(sut.call(engine.undo()).map(drop)),
            Step::EmptyTrash => {
                let _ = std::fs::remove_dir_all(sut.dir.path().join("trash"));
                Answer::None
            }
            Step::EmptyOne { pack, file } => {
                // Under either of the pack's folders: a moved pack's files went from the other one.
                let (in_pack, name) = ([format!("destination{pack}"), format!("elsewhere{pack}")], sut.names[*pack][*file]);
                for entry in std::fs::read_dir(sut.dir.path().join("trash")).into_iter().flatten().flatten() {
                    let shown = entry.file_name().to_string_lossy().into_owned();
                    let parts: Vec<&str> = shown.split('%').collect();
                    // A file's own item, not a folder with it inside: each, as the model takes every one
                    // (two Deletes of the same pack trash a file twice).
                    // A file placed in `S` in its folder (#358) is one level further down.
                    let at = parts.iter().position(|p| in_pack.iter().any(|k| k == p));
                    let file_of_pack = at.is_some_and(|at| matches!(parts.len() - at, 3 | 4));
                    if file_of_pack && parts[parts.len() - 1] == name {
                        std::fs::remove_file(entry.path()).unwrap();
                    }
                }
                Answer::None
            }
            // With a Delete waiting, the stop is asked first, and the gate opened only then: the
            // stop must wait for the trashing, whose outcome is saved.
            Step::Restart => {
                let gate = sut.gate.clone();
                // Nothing waits at the gate: nothing for the stop to wait for. Else the gate opens
                // once the stop has begun, so what the Delete moved comes back within it.
                let waiting = !sut.pending.is_empty();
                sut.rt.block_on(async {
                    let stopping = engine.stop();
                    tokio::pin!(stopping);
                    let start = Instant::now();
                    let mut stopped = false;
                    while waiting && !engine.stopping() {
                        assert!(start.elapsed() < SETTLE, "the engine never began to stop");
                        tokio::select! {
                            () = &mut stopping => {
                                stopped = true;
                                break;
                            }
                            () = tokio::time::sleep(Duration::from_millis(5)) => {}
                        }
                    }
                    super::trash::hold(&gate, false);
                    if !stopped {
                        stopping.await;
                    }
                });
                for waiting in std::mem::take(&mut sut.pending) {
                    let _ = sut.rt.block_on(waiting);
                }
                for waiting in std::mem::take(&mut sut.undos) {
                    let _ = sut.rt.block_on(waiting);
                }
                if model.held {
                    super::trash::hold(&sut.gate, true);
                }
                sut.start();
                Answer::None
            }
            // The actor ends first, so the trashing's outcome is never heard; then what it hasn't
            // taken stays. A gate of its own for the next start.
            // After a regular tick, which keeps the notes of what librqbit may be writing, as the
            // model has them once a step settles: a crash then is as likely after one as before. Unheard, two: a look
            // that a tick within the step began (`Step::Ticked`) may have seen the files before they changed, and the
            // first ends it.
            Step::Kill => {
                match std::mem::take(&mut sut.unheard) {
                    true => (0..2).for_each(|_| sut.rt.block_on(sut.engine().tick(None))),
                    false => sut.land_all(),
                }
                sut.kill();
                Answer::None
            }
            Step::UndoCutShort => {
                super::trash::hold(&sut.gate, true);
                let later = sut.rt.block_on(engine.undo_sent());
                sut.undos.push(sut.rt.spawn(later));
                sut.land_all();
                let start = Instant::now();
                while !super::trash::waiting(&sut.gate) {
                    assert!(start.elapsed() < SETTLE, "the undo never got to the trash's gate");
                    std::thread::sleep(Duration::from_millis(5));
                }
                sut.kill();
                Answer::None
            }
            Step::PutBackByHand { pack, file } => {
                sut.put_back_by_hand(*pack, *file);
                Answer::None
            }
        };
        if let Some((tick, gate)) = ticking {
            drop(gate);
            sut.rt.block_on(tick).expect("the tick");
        }
        // Where each pack's files are now: a Place, its undo, an add afresh or an undo bringing a torrent back
        // changes it (#358).
        sut.placed = model.placed;
        if let Some(before) = files_before {
            let after = sut.files_at_paths();
            // A Move to Trash's undo sends its torrent's own file at a path to the Trash (#1032): the
            // model says it was the torrent's; here, it's in the Trash, nothing erased.
            let trashed: BTreeSet<(u64, u64)> = {
                use crate::platform::fs::MetadataExt;
                let entries = std::fs::read_dir(sut.dir.path().join("trash")).into_iter().flatten().flatten();
                entries.filter_map(|e| crate::platform::fs::symlink_metadata(e.path()).ok()).map(|m| (m.dev(), m.ino())).collect()
            };
            for (path, file) in before {
                if after.get(&path) != Some(&file) && trashed.contains(&file) {
                    continue;
                }
                assert_eq!(after.get(&path), Some(&file), "{} moved by {step:?}", path.display());
            }
        }
        assert_eq!(answer, model.answer, "the answer to {step:?}");
        if sut.unheard {
            return sut;
        }
        sut.published_is_current();
        // An answer's effect is in what clients read next: which torrents there are, at once.
        let listed: Vec<TorrentId> = sut.rt.block_on(sut.engine().listing()).iter().map(|t| t.id).collect();
        let want: Vec<TorrentId> = model.torrents.keys().copied().filter(|id| model.listed(*id)).collect();
        assert_eq!(listed, want, "the list right after {step:?}");
        sut.settle(model);
        assert_eq!(sut.offered_off_gone(), [], "rule 6: librqbit offers no piece of a file set Off and gone, after {step:?}");
        // The record's priorities are the torrent's (#45): librqbit, whenever it has the torrent and
        // isn't checking it, gets the files the model says; a priority set while it couldn't take
        // one is applied, never dropped. One not checked or away isn't in librqbit: nothing applies
        // a priority to it, nor writes there, until it's checked.
        for (&id, t) in &model.torrents {
            if let Torrent::Pack(p) = t
                && !p.deleting()
                && !p.delete_failed()
            {
                let normal: BTreeSet<usize> = (0..FILES).filter(|&f| !p.off[f]).collect();
                let librqbit = sut.rt.block_on(sut.engine().inspect(move |actor| {
                    use super::machine::librqbit::Librqbit;
                    let handle = actor.torrents[&id].lib.torrent()?;
                    let checking = matches!(handle.stats().state, librqbit::TorrentStatsState::Initializing { .. });
                    Some((handle.gets(), checking))
                }));
                // The order it downloads them in (#10), as librqbit has it whatever it's doing with it, but
                // reading the pieces it saved, when nothing is done to it.
                let order = sut.rt.block_on(sut.engine().inspect(move |actor| {
                    let t = &actor.torrents[&id];
                    let in_order = match &t.lib {
                        Lib::In(h) => h.file_order().unwrap_or_default() == t.record.file_order(),
                        Lib::Adding(_) | Lib::Resuming(_) | Lib::Rechecking(_) | Lib::Opening(_) | Lib::Out => true,
                    };
                    (t.record.ranks.clone(), in_order)
                }));
                assert_eq!(order, (p.ranks.clone(), true), "torrent {id}: the order its files download in after {step:?}");
                let out = matches!(p.status(), Status::Unchecked | Status::DestinationUnavailable { .. });
                // Out of librqbit only away or not checked, missing files since a start (it isn't added
                // until it's checked or Ready again), its files not matching once it was out (a Move:
                // out until it's checked, `machine/librqbit.rs`), or as a check takes it out to add it again.
                let may_be_out = out || !p.missing.is_empty() || !p.dont_match.is_empty() || p.checking;
                match librqbit {
                    Some(_) if out => panic!("torrent {id} is {:?}, yet in librqbit after {step:?}", p.status()),
                    Some((gets, false)) => assert_eq!(gets, normal, "torrent {id}: the files librqbit gets after {step:?}"),
                    Some((_, true)) => {}
                    None if may_be_out => {}
                    None => panic!("torrent {id} is {:?}, yet out of librqbit after {step:?}", p.status()),
                }
            }
        }
        if let Some((id, before, (most, recording))) = checked {
            recording.abort();
            let most = *most.lock().unwrap();
            assert!(most <= before, "torrent {id} needed {before} before its check and {most} during it");
        }
        sut
    }

    /// Dropped, not stopped: the case is over, and a stop (librqbit's waits a second) is what
    /// Restart checks. A Delete waiting at the gate ends, and the checks held, so the runtime can
    /// end; it ends the engine's tasks with it.
    fn teardown(sut: Sut, _: Model) {
        super::trash::hold(&sut.gate, false);
        sut.checks.hold(false);
        drop(sut);
    }
}

fn ok(result: Result<(), Failure>) -> Answer {
    match result {
        Ok(()) => Answer::Ok,
        Err(Failure::Refused(proto::Refusal::Torrent { why: TorrentRefusal::BeingPutBack, .. })) => Answer::PutBack,
        Err(_) => Answer::Err,
    }
}

/// Writes a file by hand, as a person putting one back would: a new file moved into place in one
/// go, so the engine never sees the path empty in between.
fn write(dir: &Path, path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let new = dir.join("new.bin");
    std::fs::write(&new, bytes).unwrap();
    std::fs::rename(&new, path).unwrap();
}

/// Writes every pieces file in `session` again in place, with the bits it holds: what the flusher of
/// a session stopped before does when its last save lands late (#765).
fn write_saves_again(session: &Path) {
    use crate::platform::fs::FileExt;
    for entry in std::fs::read_dir(session).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "bitv")
            && let Ok(bits) = std::fs::read(&path)
            && let Ok(file) = std::fs::OpenOptions::new().write(true).open(&path)
        {
            file.write_all_at(&bits, 0).unwrap();
        }
    }
}

/// 16 cases, or `PROPTEST_CASES`; shrinking is bounded, since every step runs a real engine.
fn config() -> Config {
    let cases = std::env::var("PROPTEST_CASES").ok().and_then(|c| c.parse().ok()).unwrap_or(16);
    Config { cases, max_shrink_iters: 256, ..Config::default() }
}

cases::prop_state_machine! {
    #![proptest_config(config())]

    #[test]
    fn the_engine_follows_the_model(sequential 1..20 => EngineModel);
}

/// Runs `steps` against the model and the engine, as a generated case does, each step meeting
/// its preconditions.
fn replay(steps: &[Step]) {
    replay_with(steps, |_, _| ());
}

/// `cc 4158836f…`: the generator's two other files were one in a one-file pack, so with a tick between
/// them the engine saw both changes, where the model sees only the last.
#[test]
fn one_file_isnt_changed_twice_at_once() {
    let delete = Step::DeleteFile { pack: 1, file: 0 };
    let twice = Step::AtOnce(vec![delete.clone(), delete]);
    assert!(!EngineModel::preconditions(&Model::start([FILES, 1]), &twice));
}

/// Any priority, Off and Normal most often: High and Low only order what's downloaded.
fn any_priority() -> impl Strategy<Value = Priority> + Clone {
    prop_oneof![3 => Just(Priority::Normal), 3 => Just(Priority::Off), 1 => Just(Priority::High), 1 => Just(Priority::Low)]
}

/// What's asked of torrent `id`, any of its commands: while it's put back, each is refused (#468).
fn asked_of(id: TorrentId) -> impl Strategy<Value = Step> {
    (0..12usize, 0..FILES).prop_map(move |(n, file)| match n {
        0..=1 => Step::Pause(id),
        2..=3 => Step::SetPriority { id, file, priority: Priority::Off },
        4..=5 => Step::TrashFiles { id, files: vec![file] },
        6 => Step::Resume(id),
        7 => Step::Check(id),
        8 => Step::CancelCheck(id),
        9 => Step::Move(id),
        _ => [Step::Remove(id), Step::Delete(id)][file % 2].clone(),
    })
}

/// [`replay`], with `before(n, sut)` run before step `n`.
fn replay_with(steps: &[Step], before: impl Fn(usize, &Sut)) {
    let mut model = Model::start([FILES; PACKS]);
    let mut sut = <EngineModel as StateMachineTest>::init_test(&model);
    for (n, step) in steps.iter().enumerate() {
        assert!(EngineModel::preconditions(&model, step), "{step:?} can't be taken here");
        before(n, &sut);
        model = <EngineModel as ReferenceStateMachine>::apply(model, step);
        sut = <EngineModel as StateMachineTest>::apply(sut, &model, step.clone());
    }
    <EngineModel as StateMachineTest>::teardown(sut, model);
}

/// The same steps land what the engine's jobs come to in the same order, every time (#1097): here 20 times
/// side by side, so each on a loaded machine, with both packs' jobs racing.
#[test]
fn the_same_steps_land_their_results_in_the_same_order() {
    use Step::*;
    let off = |id| SetPriority { id, file: 0, priority: Priority::Off };
    let edit = |pack| Edit { pack, file: 0 };
    let steps = [
        Burst(vec![Add { pack: Some(0), paused: false }, Add { pack: Some(1), paused: false }]),
        Burst(vec![edit(0), edit(1), off(0), off(1)]),
        Selection { delete: true, ids: vec![0, 1] },
        Undo,
        SetPriority { id: 0, file: 2, priority: Priority::Off },
        SetPriority { id: 1, file: 2, priority: Priority::Off },
        LastFirst(Box::new(AtOnce(vec![Edit { pack: 0, file: 2 }, Edit { pack: 1, file: 2 }]))),
        Ticked { at: 1, step: Box::new(DeleteFile { pack: 0, file: 1 }) },
        AtOnce(vec![Edit { pack: 1, file: 1 }, Kill]),
        Restart,
        HoldTrash,
        Delete(0),
        Delete(1),
        ReleaseTrash,
        // Never taken: where the results are looked at.
        HoldTrash,
    ];
    // What landed, and what was skipped as it did, by step: (step, torrent, why). A read a tick late in one
    // replay is one of these (#1298).
    let case = |stalls: bool| {
        let (landed, skipped) = (std::cell::RefCell::default(), std::cell::RefCell::new(Vec::new()));
        replay_with(&steps, |n, sut| {
            // One replay's drive takes longer to answer than `PATIENCE` waits, as on a loaded machine (#1298).
            if stalls && matches!(steps[n], LastFirst(_)) {
                let stall = super::drives::PATIENCE.wait + Duration::from_millis(500);
                super::drives::tell(&sut.here(1), move || std::thread::sleep(stall));
            }
            let mut skips = sut.skips.lock().unwrap();
            skipped.borrow_mut().extend(skips.drain(..).map(|(id, why)| (n.saturating_sub(1), id, why)));
            if n + 1 == steps.len() {
                landed.replace(sut.landed.take());
            }
        });
        (landed.into_inner(), skipped.into_inner())
    };
    let all: Vec<(Vec<_>, Vec<_>)> = std::thread::scope(|scope| {
        let cases: Vec<_> = (0..20).map(|n| scope.spawn(move || case(n == 19))).collect();
        cases.into_iter().map(|case| case.join().unwrap()).collect()
    });
    let (first, first_skipped) = &all[0];
    let kinds: BTreeSet<u8> = first.iter().map(|(kind, ..)| *kind).collect();
    assert!(kinds.len() > 3, "jobs of several kinds: {first:?}");
    // `LastFirst`: the second torrent's read before the first's.
    assert!(first.windows(2).any(|two| two == [(8, 1, 2), (8, 0, 2)]), "{first:?}\nskipped (step, torrent, why): {first_skipped:?}");
    for (other, skipped) in &all {
        assert_eq!(other, first, "skipped (step, torrent, why), here: {skipped:?}\nin the first replay: {first_skipped:?}");
    }
}

/// Rule 9 cut short: the undo of a Move to Trash first sends the torrent's new copy at a path to the Trash
/// (#1032). That's the first thing it moves, and a crash at the gate after it leaves the old copy in the
/// Trash. Here the new copy is a file put back by hand, which rule 6's read noted as the torrent's at the
/// start (#773 `4936b2c1`).
#[test]
fn an_undo_of_a_move_to_trash_cut_short_after_it_trashed_the_new_copy_puts_nothing_back() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        Burst(vec![Edit { pack: 1, file: 1 }, Check(0)]),
        TrashFiles { id: 0, files: vec![0, 2] },
        Burst(vec![PutBack { pack: 1, file: 2 }, Kill]),
        UndoCutShort,
    ]);
}

/// A crash once a file set Off that changed is read, but before the engine heard (#1097). The start's Check
/// decides (rule 10): it counts a file put back since as the torrent's, and while another file doesn't match,
/// the one set Off isn't read again (rule 6). Heard, the one put back had nothing the torrent had, and the
/// one edited was stubbed.
#[test]
fn a_crash_before_the_engine_heard_what_is_in_an_off_file_leaves_it_to_the_start() {
    use Step::*;
    let off = |file| SetPriority { id: 0, file, priority: Priority::Off };
    replay(&[
        Put { pack: 0, file: 2, what: OnDisk::Empty },
        Add { pack: Some(0), paused: false },
        off(2),
        AtOnce(vec![PutBack { pack: 0, file: 2 }, Kill]),
        Undo,
    ]);
    replay(&[
        Add { pack: Some(0), paused: true },
        Overwrite { pack: 0, file: 1 },
        off(0),
        off(2),
        AtOnce(vec![Edit { pack: 0, file: 0 }, Edit { pack: 0, file: 2 }, Kill]),
    ]);
}

/// #773 (`cc af755086…`), settled by the user: a Delete that failed partway, tried again, and its undo
/// cut short by a crash. The start puts everything back, the first try's files too, and the torrent
/// is whole (rule 9 has an exception for it, in how-phantom-treats-your-files.md).
#[test]
fn a_crash_in_the_undo_of_a_delete_tried_again_puts_back_the_first_tries_files_too() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        WriteMine { pack: 1 },
        Refuse(Some((1, Some(0)))),
        Delete(0),
        HoldTrash,
        Delete(0),
        Undo,
        Kill,
    ]);
}

/// Rule 6 against a Remove sent at once: a file set Off and edited just before is read off the actor, and a
/// Remove doesn't wait for that read, which finds the torrent gone. Its undo brings it back and the file is
/// read then: its stub holds what still hashes, which a Delete then takes first (#773 `6c21b3a7`).
#[test]
fn an_off_file_edited_at_once_with_a_remove_is_read_after_its_undo() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        HoldTrash,
        Ticked { at: 0, step: Box::new(TrashFiles { id: 0, files: vec![0, 1, 2] }) },
        Kill,
        LastFirst(Box::new(Ticked { at: 2, step: Box::new(AtOnce(vec![Edit { pack: 1, file: 1 }, Remove(0)])) })),
        Undo,
        Burst(vec![HoldTrash, Delete(0)]),
    ]);
}

/// #1604, rule 6: a file the torrent has whole, set Off, edited, and set Normal again at once, before Phantom has read it. It's
/// read first, so the edit is told at once and nothing of it is offered as the torrent's.
#[test]
fn a_file_edited_while_off_is_told_as_its_set_normal_again_at_once() {
    use Step::*;
    let off = SetPriority { id: 0, file: 0, priority: Priority::Off };
    let normal = SetPriority { id: 0, file: 0, priority: Priority::Normal };
    let at_once = AtOnce(vec![Edit { pack: 0, file: 0 }, normal]);
    ends(&[Add { pack: Some(0), paused: false }, off, at_once], &Status::FilesDontMatch);
}

/// A Resume or a Move at once after an edit of a file set Off, beside a file replaced by hand (#1414,
/// `5c24fa9f`): it waits for the edited file's read and its let-go (rule 6), which adds the torrent back to a
/// check, not for that check. Checking, a Resume is taken and a Move refused; the check then stops the torrent
/// at Files don't match (rule 2). 20 times each, as whether that check was over was a race.
#[test]
fn a_command_at_once_after_an_edit_of_an_off_file_comes_while_its_check_runs() {
    use Step::*;
    let case = |command: Step| {
        replay(&[
            Add { pack: Some(0), paused: true },
            Overwrite { pack: 0, file: 2 },
            SetPriority { id: 0, file: 0, priority: Priority::Off },
            AtOnce(vec![Edit { pack: 0, file: 0 }, command]),
        ]);
    };
    std::thread::scope(|scope| {
        for command in &[Resume(0), Move(0)] {
            (0..20).for_each(|_| drop(scope.spawn(|| case(command.clone()))));
        }
    });
}

/// #1735: a file replaced by hand is checked, and a Move to Trash of `files` comes while that check runs. The start
/// is held till the trashed files are let go of (rule 6), and librqbit no longer gets the ones set Off meanwhile,
/// so the torrent isn't shown short of them. 20 times side by side, as how far the check had read is a race.
fn trash_as_a_replaced_file_is_checked(files: &[usize]) {
    use Step::*;
    let case = || {
        replay(&[
            Add { pack: Some(0), paused: false },
            HoldTrash,
            AtOnce(vec![PutBack { pack: 0, file: 0 }, TrashFiles { id: 0, files: files.to_vec() }]),
            ReleaseTrash,
            Undo,
        ]);
    };
    std::thread::scope(|scope| (0..20).for_each(|_| drop(scope.spawn(case))));
}

#[test]
fn a_replaced_file_trashed_while_its_checked_leaves_librqbits_list() {
    trash_as_a_replaced_file_is_checked(&[0]);
}

#[test]
fn all_files_trashed_while_a_replaced_one_is_checked_leave_librqbits_list() {
    trash_as_a_replaced_file_is_checked(&[0, 1, 2]);
}

/// #983 (`cc d9d40c5d…`): a file of the person's taken as it was at a Move's target (Use existing)
/// doesn't match, and the person deletes it: the torrent is free to download its own (rule 3). Resumed,
/// it starts and makes the file again. The grant took the file its check had read, now gone, for another
/// file at the path and checked the torrent in full, which the held checks kept at Checking.
#[test]
fn a_resume_after_the_persons_file_taken_at_a_move_went_downloads_without_a_check() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: true },
        Burst(vec![PutAway { pack: 0, file: 0, what: OnDisk::Other }, MoveAnswered { id: 0, choice: proto::Clash::UseExisting.into() }]),
        Burst(vec![DeleteFile { pack: 0, file: 0 }, HoldChecks, Resume(0)]),
    ]);
}

/// The grant at a Resume that finds a file replaced by hand opens an empty file the torrent gets for
/// librqbit to write, which gives it its length, before the check it starts. Cancelling that check
/// leaves the file at its length (#773 `9d8a0bbf`).
#[test]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
fn an_empty_file_granted_at_a_resume_keeps_its_length_after_a_cancelled_check() {
    use Step::*;
    replay(&[
        Relocate { pack: 1 },
        Put { pack: 1, file: 1, what: OnDisk::Empty },
        Add { pack: Some(1), paused: true },
        Burst(vec![
            DeleteFile { pack: 1, file: 2 },
            DeleteFile { pack: 1, file: 0 },
            PutBack { pack: 1, file: 0 },
            HoldChecks,
            Resume(0),
            CancelCheck(0),
            ReleaseChecks,
            Move(0),
        ]),
    ]);
}

/// An empty file put by hand where the torrent's file was gone, nothing noting it, isn't the file librqbit
/// has open: the grant at a Resume refuses it and checks the torrent first, and writes nothing into it, so
/// a cancelled check leaves it empty. Only the file the check read is given its length (#1343, seed
/// `3fd12b88`).
#[test]
fn an_empty_file_put_since_the_check_read_its_path_keeps_no_length_after_a_cancelled_check() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: true },
        DeleteFile { pack: 0, file: 1 },
        Check(0),
        Put { pack: 0, file: 1, what: OnDisk::Empty },
        Burst(vec![HoldChecks, Resume(0), CancelCheck(0), ReleaseChecks]),
    ]);
}

/// The same grant, the empty file the person's with no note: it adopts it, noted Made, so the check it starts
/// finds it the torrent's and downloads into it (rule 2: an empty file is safe to download into), not a
/// blank file of the person's (#1273, #773 `7d9fb1c1`).
#[test]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
fn an_empty_file_with_no_note_granted_at_a_resume_is_downloaded_into() {
    use Step::*;
    replay(&[
        Ticked { at: 0, step: Box::new(Relocate { pack: 0 }) },
        Add { pack: Some(0), paused: true },
        Put { pack: 0, file: 0, what: OnDisk::Empty },
        Resume(0),
    ]);
}

/// #773 (`cc d4a6d4cc…`): a seeding torrent's file found not its own is set Off, which stubs it, then
/// Normal again, which checks the torrent as the person's Check does. Cancelled, that check puts it back
/// as it was before (rule 5): Seeding, whose add-back checks it in full for the file no note names
/// (#393). The model had it Unchecked, as for a check Phantom starts itself.
#[test]
fn a_cancelled_check_of_a_file_set_normal_again_from_its_stub_puts_back_what_it_was() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![Edit { pack: 0, file: 1 }, Check(0)]),
        HoldChecks,
        SetPriority { id: 0, file: 1, priority: Priority::Off },
        SetPriority { id: 0, file: 1, priority: Priority::Normal },
        CancelCheck(0),
    ]);
}

/// Rule 6 and the gate's `Start` row: a torrent freed from Files don't match by a held Move to Trash,
/// with a file set Off and edited just before, isn't granted (so no file is made) while that file
/// waits to be let go of, which waits for the Move to Trash (#773 `52447cf6`).
#[test]
fn a_torrent_with_an_off_file_to_let_go_of_isnt_granted_while_it_waits() {
    use Step::*;
    replay(&[
        Ticked { at: 1, step: Box::new(Add { pack: Some(0), paused: false }) },
        Burst(vec![
            MoveAside { pack: 0, file: 0 },
            LastFirst(Box::new(PutAside { pack: 0, file: 1, what: OnDisk::Other })),
            LastFirst(Box::new(Place { id: 0, files: vec![1], choice: None })),
        ]),
        Burst(vec![Edit { pack: 0, file: 2 }, Restart]),
        Remove(0),
        HoldTrash,
        LastFirst(Box::new(Add { pack: Some(1), paused: true })),
        Add { pack: Some(0), paused: false },
        Burst(vec![SetPriority { id: 2, file: 1, priority: Priority::Off }, AtOnce(vec![Edit { pack: 0, file: 1 }])]),
        TrashFiles { id: 2, files: vec![2] },
    ]);
}

/// #773 (`cc 4124ef04…`, before it was shrunk): an Off file's stub holds its first piece, copied from the
/// person's file. They delete theirs and, during a Check, set it Normal again: the stub goes, and the
/// piece with it (rule 6). Cancelled, the check leaves a torrent with none of that file had, to be
/// downloaded; the model still counted the stub's piece, so it had Missing files.
#[test]
fn a_cancelled_check_of_a_file_set_normal_again_once_gone_has_none_of_its_stub() {
    use Step::*;
    replay(&[
        Put { pack: 0, file: 1, what: OnDisk::Junk },
        Add { pack: Some(0), paused: true },
        SetPriority { id: 0, file: 1, priority: Priority::Off },
        HoldChecks,
        DeleteFile { pack: 0, file: 1 },
        Check(0),
        SetPriority { id: 0, file: 1, priority: Priority::Normal },
        CancelCheck(0),
        ReleaseChecks,
    ]);
}

/// A folder the grant makes, as an add makes its files where the folder had gone to the Trash, is
/// another than the one in the Trash. An undo of the Delete that took the old one merges it into the new
/// one file by file (rule 9), and doesn't take the new one for the old one, back already
/// (#773 `b2f10160`, also `19d7bc7c`).
#[test]
fn a_folder_made_again_by_a_grant_isnt_the_one_in_the_trash() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Add { pack: Some(1), paused: true },
        Kill,
        Selection { delete: true, ids: vec![0, 1] },
        Add { pack: Some(0), paused: false },
        LastFirst(Box::new(Overwrite { pack: 0, file: 0 })),
        Ticked { at: 0, step: Box::new(HoldTrash) },
        Delete(2),
        Kill,
        Burst(vec![Overwrite { pack: 0, file: 0 }, Undo]),
    ]);
}

/// #773 (`cc 4124ef04…`): a file deleted by hand just before a Check, the engine not having looked yet:
/// the torrent needs its space again for that, not for the check (#127).
#[test]
fn a_check_just_after_a_file_is_deleted_needs_no_more_than_the_file() {
    use Step::*;
    replay(&[Add { pack: Some(0), paused: false }, AtOnce(vec![DeleteFile { pack: 0, file: 1 }, Check(0)])]);
}

/// A file no note names, deleted by hand, and a command at once (#773): Phantom makes the file again, before or
/// after the command is decided, a race whose either end is right. The harness has it made first.
mod a_command_at_once_after_a_file_made_again {
    use super::Step::*;
    use super::*;

    /// `0b3d99e3`: a Check, the only file that didn't match gone.
    #[test]
    fn checks_it() {
        replay(&[
            Put { pack: 1, file: 0, what: OnDisk::Junk },
            Add { pack: None, paused: false },
            Add { pack: Some(1), paused: false },
            AtOnce(vec![DeleteFile { pack: 1, file: 0 }, Check(1)]),
        ]);
    }

    /// `61cea3bd`: a Move to Trash. Decided before it's made, it would move nothing (#276).
    #[test]
    fn moves_it_to_the_trash() {
        replay(&[
            Add { pack: Some(1), paused: false },
            AtOnce(vec![Edit { pack: 1, file: 0 }, Kill]),
            AtOnce(vec![DeleteFile { pack: 1, file: 0 }, TrashFiles { id: 0, files: vec![0] }]),
        ]);
    }

    /// `2bb0c777`: the same, a tick within the step.
    #[test]
    fn moves_it_to_the_trash_with_a_tick_within() {
        let at_once = AtOnce(vec![DeleteFile { pack: 1, file: 0 }, TrashFiles { id: 0, files: vec![0] }]);
        replay(&[
            Add { pack: Some(1), paused: false },
            AtOnce(vec![Edit { pack: 1, file: 0 }, Kill]),
            LastFirst(Box::new(Ticked { at: 0, step: Box::new(at_once) })),
        ]);
    }

    /// `8a93848d`: a Delete. Decided before it's made, it would take the two others.
    #[test]
    fn deletes_it_with_the_others() {
        replay(&[
            Add { pack: Some(1), paused: false },
            Burst(vec![Edit { pack: 1, file: 0 }, Check(0)]),
            AtOnce(vec![DeleteFile { pack: 1, file: 0 }, Delete(0)]),
        ]);
    }
}

/// #973 (`cc 770a5be3…`): a torrent at Files don't match for file 0, edited in place while its
/// destination was away, has file 1 replaced by hand, then file 0 moved to a held Trash. Set Off,
/// file 0 no longer stops it, as with a priority set Off: it waits for the let-go that adds it back,
/// whose compare then checks it in full for file 1 (rule 10). The model kept it at Files
/// don't match till the trash ended.
#[test]
fn a_move_to_trash_of_the_file_that_didnt_match_frees_the_torrent_before_the_trash_ends() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![Edit { pack: 0, file: 0 }, DestinationGone { pack: 0 }]),
        Burst(vec![HoldTrash, Delete(0)]),
        DestinationBack { pack: 0 },
        Overwrite { pack: 0, file: 1 },
        TrashFiles { id: 0, files: vec![0] },
    ]);
}

/// Rule 10: a file of a seeding torrent edited in place, then a crash: nothing noted the edit, so the
/// start checks it, and it's Files don't match.
#[test]
fn a_seeding_torrents_file_edited_then_a_crash_is_checked_at_the_start() {
    use Step::*;
    replay(&[Add { pack: Some(0), paused: false }, Burst(vec![Edit { pack: 0, file: 2 }, Kill])]);
}

/// #773 (`cc f3d1b1c5…`, #961): a file set Off and edited in place, then a restart: rule 6's read must
/// not vouch for a file written just before it, or note the time the edit left (rules 6 and 10), so the
/// edit is seen and the file is stubbed, not left as the torrent's.
#[test]
fn an_off_file_edited_in_place_then_a_restart_is_seen_by_rule_6() {
    use Step::*;
    replay(&[
        Put { pack: 0, file: 0, what: OnDisk::Zeros },
        Move(0),
        Resume(0),
        Kill,
        Add { pack: Some(1), paused: true },
        WriteMine { pack: 1 },
        SetPriority { id: 0, file: 0, priority: Priority::Off },
        Kill,
        Burst(vec![Edit { pack: 1, file: 0 }, Restart]),
    ]);
}

/// #1054 (`cc 3b1a785a…`): the last file that didn't match is set Off, another since replaced by hand. A
/// running torrent's grant finds that one first (#993), so its files don't match, and the file set Off
/// isn't read nor stubbed till it's Ready again (rule 6). A paused torrent's is read and stubbed first, as
/// is that of one that can't start yet, another file set Off gone (#1071).
/// Rule 6, in one go: of two files set Off and edited at once, neither is let go of before both are read,
/// whichever read lands first (#773 `c8785b26`, `bb283040`, `e8c6f0fd`), nor before the second is looked at,
/// where a tick's look comes between the edits and has only the first read. Let go of alone, the first adds the
/// torrent back to a check, which stops it at Files don't match (the person's file beside them), and the other
/// stays at its path.
#[test]
fn two_off_files_edited_at_once_are_let_go_of_together_whichever_read_lands_first() {
    use Step::*;
    let edited_off = |pack: usize, files: [usize; 2], timed: fn(Step) -> Step| {
        let off = files.map(|file| SetPriority { id: 0, file, priority: Priority::Off });
        let edits = AtOnce(files.iter().map(|&file| Edit { pack, file }).collect());
        Burst(off.into_iter().chain([timed(edits)]).collect())
    };
    let last_first = |step| LastFirst(Box::new(step));
    let ticked = |step| Ticked { at: 0, step: Box::new(step) };
    let ticked_last_first = |step| LastFirst(Box::new(Ticked { at: 0, step: Box::new(step) }));
    replay(&[Add { pack: Some(0), paused: true }, Put { pack: 0, file: 0, what: OnDisk::Junk }, edited_off(0, [1, 2], last_first)]);
    for timed in [ticked, ticked_last_first] {
        for files in [[1, 2], [2, 1]] {
            replay(&[
                Add { pack: Some(0), paused: true },
                Put { pack: 0, file: 0, what: OnDisk::Junk },
                edited_off(0, files, timed),
                MoveAnswered { id: 0, choice: proto::Clash::UseExisting.into() },
            ]);
        }
    }
    // The undo of the last priority change sets back a file let go of.
    replay(&[Add { pack: Some(1), paused: true }, Put { pack: 1, file: 2, what: OnDisk::Zeros }, edited_off(1, [0, 1], |s| s), Undo]);
}

/// Rule 6, in one go (#773 `1b1ad756`): the torrent runs with a file edited in place, which its add-back
/// finds not its own.
#[test]
fn two_off_files_edited_at_once_beside_an_edited_file_are_let_go_of_together() {
    use Step::*;
    let off = |file| SetPriority { id: 0, file, priority: Priority::Off };
    let edits = || AtOnce(vec![Edit { pack: 1, file: 1 }, Edit { pack: 1, file: 2 }]);
    let ticked = || Ticked { at: 0, step: Box::new(edits()) };
    for edits in [edits(), LastFirst(Box::new(edits())), ticked(), LastFirst(Box::new(ticked()))] {
        replay(&[Add { pack: Some(1), paused: false }, Edit { pack: 1, file: 0 }, Burst(vec![off(1), off(2), edits])]);
    }
}

/// Rules 6 and 3: an Off file's stub dropped while its destination is away (by ⌘Z of the priority change,
/// or by setting it Normal) takes its pieces with it. Once the destination is back, a file that isn't at
/// its path is downloaded there, not Missing files, which is for a file the torrent had (#773 `ea525963`,
/// also `2fca9790`, `9ad42b42`, and a step list from master `17109ccd`).
#[test]
fn an_off_files_stub_dropped_while_away_leaves_none_of_its_pieces_had() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![SetPriority { id: 0, file: 0, priority: Priority::Off }, AtOnce(vec![Edit { pack: 0, file: 0 }])]),
        Burst(vec![Ticked { at: 1, step: Box::new(Edit { pack: 0, file: 0 }) }, DestinationGone { pack: 0 }]),
        DeleteFile { pack: 0, file: 0 },
        Undo,
        DestinationBack { pack: 0 },
    ]);
    // With a file it gets edited as it went: that one doesn't match, and the other is downloaded.
    replay(&[
        Add { pack: Some(1), paused: false },
        Burst(vec![SetPriority { id: 0, file: 0, priority: Priority::Off }, AtOnce(vec![Edit { pack: 1, file: 0 }])]),
        AtOnce(vec![DeleteFile { pack: 1, file: 0 }]),
        Burst(vec![Ticked { at: 0, step: Box::new(Edit { pack: 1, file: 1 }) }, DestinationGone { pack: 1 }]),
        Undo,
        DestinationBack { pack: 1 },
    ]);
}

/// Rules 8 and 6: a Remove deletes an Off file's stub, so ⌘Z brings the torrent back without the pieces it
/// held. They're let go of once the torrent is Ready, and then it starts and makes the files it gets. The
/// model never let go of them, so it had the torrent wait for ever, no file made (#1388, macOS CI).
#[test]
fn an_off_files_stub_a_remove_deleted_is_let_go_of_before_the_torrent_starts() {
    use Step::*;
    let edited_off = |pack: usize, file: usize| [SetPriority { id: 0, file, priority: Priority::Off }, Edit { pack, file }];
    // Paused, then resumed: with a file placed meanwhile, where CI's case ended.
    let [off, edit] = edited_off(1, 1);
    replay(&[
        DeleteFile { pack: 1, file: 2 },
        Add { pack: Some(1), paused: true },
        off,
        edit,
        Remove(0),
        Undo,
        Burst(vec![PutAside { pack: 1, file: 2, what: OnDisk::Other }, Place { id: 0, files: vec![1], choice: None }]),
        Resume(0),
    ]);
    // Running, at Files don't match for another file till that one goes.
    let [off, edit] = edited_off(0, 1);
    replay(&[Add { pack: Some(0), paused: false }, off, edit, Edit { pack: 0, file: 2 }, Remove(0), Undo, MoveAside { pack: 0, file: 2 }]);
}

/// Rule 6 at a start: a check there reads a stubbed file's stub, not what's at its own path. Here the Off
/// file is put back by hand just before a crash. The model took what it put back for had, so it never
/// granted the file the person deleted, where the engine makes it (#773 `74457e63`, also `6c89dbd9`,
/// `7aa9306e`, `951937d9`).
#[test]
fn a_check_at_the_start_reads_an_off_files_stub_not_its_own_path() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        Burst(vec![SetPriority { id: 0, file: 2, priority: Priority::Off }, AtOnce(vec![Edit { pack: 1, file: 2 }])]),
        Burst(vec![Ticked { at: 4, step: Box::new(Edit { pack: 1, file: 0 }) }, DestinationGone { pack: 1 }]),
        LastFirst(Box::new(DestinationBack { pack: 1 })),
        AtOnce(vec![PutBack { pack: 1, file: 2 }, Kill]),
        DeleteFile { pack: 1, file: 0 },
    ]);
}

#[test]
fn a_file_set_off_beside_one_replaced_by_hand_is_read_after_the_grant() {
    use Step::*;
    for (paused, change) in [(false, Edit { pack: 1, file: 2 }), (true, Overwrite { pack: 1, file: 2 })] {
        replay(&[
            Add { pack: Some(1), paused },
            Burst(vec![change, Restart]),
            Overwrite { pack: 1, file: 0 },
            SetPriority { id: 0, file: 2, priority: Priority::Off },
        ]);
    }
    replay(&[
        Add { pack: Some(1), paused: false },
        Burst(vec![Overwrite { pack: 1, file: 2 }, Check(0)]),
        SetPriority { id: 0, file: 1, priority: Priority::Off },
        DeleteFile { pack: 1, file: 1 },
        Overwrite { pack: 1, file: 0 },
        SetPriority { id: 0, file: 2, priority: Priority::Off },
    ]);
}

/// #773 (`cc 1d06e288…`): the undo of a priority change, its torrent's destination away with the person's
/// file at the path. The engine can't see the file, so it sets Normal (the decision of 2026-12-10); the
/// destination's return judges it (rule 10), and leaves the person's file as it is (rules 1, 8).
#[test]
fn the_undo_of_a_priority_change_is_allowed_while_the_destination_is_away() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        SetPriority { id: 0, file: 1, priority: Priority::Off },
        Burst(vec![Edit { pack: 1, file: 1 }, DestinationGone { pack: 1 }]),
        Undo,
        DestinationBack { pack: 1 },
    ]);
}

/// #773 (`cc c02e4df0…`): a file put back by hand, set Off, then Normal at once. Rule 6's read doesn't
/// vouch for a file written within `files::WRITE_LAG` and reads it at a later pass; a Normal before that
/// pass leaves the person's file unnoted (rule 1), and a Delete leaves it (rule 8). The model reads it as
/// it's set Off, and so does the engine here, where no clock decides (`actor/landing.rs`). Also a file put
/// back while Off.
#[test]
fn a_file_put_back_then_set_off_and_normal_at_once_is_read_while_off() {
    use Step::*;
    let (off, normal) =
        (SetPriority { id: 0, file: 2, priority: Priority::Off }, SetPriority { id: 0, file: 2, priority: Priority::Normal });
    let put_back = PutBack { pack: 1, file: 2 };
    let add = Add { pack: Some(1), paused: true };
    replay(&[add.clone(), put_back.clone(), off.clone(), normal.clone()]);
    replay(&[add, off, put_back, normal]);
}

/// #1000 (`cc ecaae06c…`): a file put back by hand, set Off, then its folder moved in Finder and the
/// torrent moved after it. The model reads the file as it's set Off and finds it the torrent's (rule 6),
/// so the Move uses it as it is at the target (rule 7). The engine reads it at a later pass, which the
/// Relocate came before: unread, it was the person's file at the target, a clash. Here every read lands
/// before the step ends (`Sut::land_all`), as for a Normal (#773 `c02e4df0`).
#[test]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
fn an_off_file_put_back_is_read_before_its_folder_moves() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        PutBack { pack: 1, file: 2 },
        SetPriority { id: 0, file: 2, priority: Priority::Off },
        Burst(vec![Relocate { pack: 1 }, Move(0)]),
    ]);
}

/// #773 (`cc 1a74d07a…`): a Delete of a torrent with a file of the person's set Off, cut short by a
/// crash, is finished at the next start (rule 10). Its step waits for the reads of the torrent's files set
/// Off, as any step that touches its files does, but a read that comes back while the torrent is Deleting
/// is dropped, so the file was read again, and the step waited again, for ever: the Delete never ended.
#[test]
fn a_delete_cut_short_with_the_persons_file_set_off_is_finished_at_start() {
    use Step::*;
    replay(&[
        Put { pack: 0, file: 0, what: OnDisk::Junk },
        Add { pack: Some(0), paused: false },
        Burst(vec![Edit { pack: 0, file: 1 }, DestinationGone { pack: 0 }]),
        HoldTrash,
        SetPriority { id: 0, file: 0, priority: Priority::Off },
        DestinationBack { pack: 0 },
        Delete(0),
        Kill,
    ]);
}

/// Rule 10 for a destination that comes back: nothing differs from the notes, so the torrent resumes from
/// the pieces kept aside while it was away, though a Check would hold at its gate.
#[test]
fn a_destination_back_with_every_file_as_noted_resumes_without_a_check() {
    use Step::*;
    replay(&[Add { pack: Some(0), paused: false }, HoldChecks, DestinationGone { pack: 0 }, DestinationBack { pack: 0 }]);
}

/// Rule 10 for a destination that comes back after a restart while it was away (#993, #773's
/// `54b07fcf`): the pieces kept aside outlast the restart, so the torrent resumes, with no Check.
#[test]
fn a_destination_back_after_a_restart_while_away_resumes_without_a_check() {
    use Step::*;
    replay(&[Add { pack: Some(0), paused: false }, DestinationGone { pack: 0 }, Restart, HoldChecks, DestinationBack { pack: 0 }]);
}

/// Rule 10 for a destination that comes back: a file edited in place before it went differs from its
/// note, and only its pieces are checked again (#910), with no check in full (which would hold at its
/// gate): its edit is other bytes, Files don't match.
#[test]
fn a_destination_back_with_a_file_edited_before_it_went_has_its_pieces_checked_again() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        HoldChecks,
        Burst(vec![Edit { pack: 0, file: 2 }, DestinationGone { pack: 0 }]),
        DestinationBack { pack: 0 },
    ]);
}

/// #910: a Check of a seeding torrent with a file edited in place, held and cancelled. Rule 5 puts it
/// back as it was, but for that file, whose pieces are checked again: its edit is other bytes, Files
/// don't match. The engine handed librqbit every piece it had, and librqbit's sample read the edited
/// one or not: Checking in full, or Seeding, by chance. Each file, as the sample reached each by chance.
#[test]
fn a_cancelled_check_of_a_seeding_torrent_checks_again_a_file_edited_in_place() {
    use Step::*;
    for file in 0..FILES {
        replay(&[Add { pack: Some(0), paused: false }, HoldChecks, Burst(vec![Edit { pack: 0, file }, Check(0)]), CancelCheck(0)]);
    }
}

/// #910 for the other ways a torrent is added back with its pieces: a Move, and ⌘Z of a Remove, after a
/// file was edited in place: Files don't match. (No Move or Undo is taken while checks are held; the
/// engine's `tests::edited` holds them, to tell a check in full apart.)
#[test]
fn a_move_or_an_undone_remove_checks_again_a_file_edited_in_place() {
    use Step::*;
    let add = Add { pack: Some(0), paused: false };
    replay(&[add.clone(), Burst(vec![Edit { pack: 0, file: 1 }, Move(0)])]);
    replay(&[add, Burst(vec![Edit { pack: 0, file: 1 }, Remove(0)]), Undo]);
}

/// #773: a file of a paused torrent put back by hand, then Resume with checks held: the grant makes the
/// files that aren't there, and notes them as made (rule 1), so the check that ends finds them Phantom's
/// own, zeros to download into (rule 2). The model gave them other numbers once the step ended, and its
/// notes named none: Files don't match.
#[test]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
fn files_a_resume_makes_while_its_check_is_held_are_its_own() {
    use Step::*;
    replay(&[
        Relocate { pack: 0 },
        Add { pack: Some(0), paused: true },
        Burst(vec![
            DeleteFile { pack: 0, file: 0 },
            DeleteFile { pack: 0, file: 1 },
            PutBack { pack: 0, file: 1 },
            HoldChecks,
            Resume(0),
            ReleaseChecks,
        ]),
    ]);
}

/// #773 (`cc ac56b30a…`): a file moved to the Trash, put back by an undo cut short (still Off, no note),
/// then edited, and a restart: only the edited file changed, and an Off file with no note starts no
/// Check (rule 10), so it counts nothing of it once set Normal. The model's files all had one number,
/// so the edit changed every note's stamp, and its start checked.
#[test]
fn an_edit_of_an_off_file_with_no_note_starts_no_check() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: true },
        TrashFiles { id: 0, files: vec![1] },
        UndoCutShort,
        Burst(vec![Edit { pack: 0, file: 1 }, Restart]),
        SetPriority { id: 0, file: 1, priority: Priority::Normal },
    ]);
}

/// #773 (`cc 00552fc4…`, `168c37b7…`): a file edited in place, then a crash, while a file is gone: its
/// gone file set Off, the torrent is Ready again and added back, and its edited file isn't as its note
/// keeps it (rule 10), so it's checked: Files don't match. The model compared only which file is there,
/// not its stamp, and seeded the edited file.
#[test]
fn an_edited_file_is_checked_when_a_torrent_out_of_librqbit_is_added_back() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![DeleteFile { pack: 0, file: 0 }, HoldChecks, Resume(0), CancelCheck(0), ReleaseChecks, Move(0)]),
        Burst(vec![Edit { pack: 0, file: 2 }, Kill]),
        SetPriority { id: 0, file: 0, priority: Priority::Off },
    ]);
}

/// #773 cause 9 (`cc 4e675401…`): a destination back with checks held, its gone file set Off after: the
/// Check the return started is still under way, held; the model dropped it with the file's let-go.
#[test]
fn a_check_held_after_a_destination_back_survives_the_gone_file_set_off() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        HoldChecks,
        DeleteFile { pack: 1, file: 0 },
        DestinationGone { pack: 1 },
        DestinationBack { pack: 1 },
        SetPriority { id: 0, file: 0, priority: Priority::Off },
    ]);
}

/// Rule 10: a file of a paused torrent edited in place, then a restart: the start checks it.
#[test]
fn a_paused_torrents_file_edited_then_a_restart_is_checked_at_the_start() {
    use Step::*;
    replay(&[Add { pack: None, paused: false }, Add { pack: Some(0), paused: true }, Burst(vec![Edit { pack: 0, file: 2 }, Restart])]);
}

/// Rule 10: a seeding torrent checked again by the person, a file of it edited, then a restart: the
/// start checks it.
#[test]
fn a_rechecked_torrents_file_edited_then_a_restart_is_checked_at_the_start() {
    use Step::*;
    replay(&[Add { pack: Some(1), paused: false }, Check(0), Burst(vec![Edit { pack: 1, file: 1 }, Restart])]);
}

/// Rule 10 after a let-go (rule 6): a file set Off and gone is let go of, then another file of the
/// seeding torrent is edited in place and the service crashes. The let-go leaves librqbit with fewer
/// pieces than the record had, which isn't librqbit writing: the edit isn't noted as the torrent's,
/// and the start checks it (#855).
#[test]
fn a_file_edited_after_a_let_go_then_a_crash_is_checked_at_the_start() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        SetPriority { id: 0, file: 0, priority: Priority::Normal },
        HoldTrash,
        WriteMine { pack: 1 },
        DeleteFile { pack: 1, file: 1 },
        SetPriority { id: 0, file: 1, priority: Priority::Off },
        Burst(vec![Edit { pack: 1, file: 2 }, Kill]),
    ]);
}

/// Rule 10 after an undo of a Delete (#859, `cc bc80afaf…`): the undo adds the torrent back with
/// its record's `had` taken, and in #859's run no keep filled it in before a file of it was edited and
/// the service restarted. Adding it back isn't librqbit writing: the edit isn't noted as the
/// torrent's, and the start checks it. The regular keep is held from the undo on, and the record's
/// `had` is left as the undo left it in that run (`[]`), which the timing of a loaded machine did.
#[test]
fn a_file_edited_after_an_undone_delete_then_a_restart_is_checked_at_the_start() {
    use Step::*;
    let steps = [
        Add { pack: Some(1), paused: true },
        Add { pack: Some(0), paused: false },
        // Before the Delete: a priority change is on the stack, and the ⌘Z is the Delete's (#1032).
        SetPriority { id: 0, file: 0, priority: Priority::Off },
        Burst(vec![HoldTrash, Delete(1)]),
        Burst(vec![Undo, TrashFiles { id: 1, files: vec![0] }]),
        ReleaseTrash,
        Burst(vec![Edit { pack: 0, file: 1 }, Restart]),
    ];
    replay_with(&steps, |n, sut| match n {
        4 => sut.rt.block_on(sut.engine().inspect(|actor| actor.hooks.keeping_held = true)),
        6 => sut.rt.block_on(sut.engine().inspect(|actor| actor.torrents.get_mut(&1).expect("back").record.had.clear())),
        _ => {}
    });
}

/// Rule 10 runs only for a torrent that's added: one Missing files at a start keeps what it had, though
/// another file of it differs from its note (PR #845's Long runs).
#[test]
fn a_torrent_missing_a_file_at_a_start_keeps_what_it_had() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: true },
        DestinationGone { pack: 0 },
        Burst(vec![HoldTrash, Delete(0)]),
        DestinationBack { pack: 0 },
        Add { pack: Some(0), paused: false },
        DeleteFile { pack: 0, file: 1 },
        Delete(1),
        Undo,
        ReleaseTrash,
        Burst(vec![Edit { pack: 0, file: 0 }, Restart]),
    ]);
}

/// #563: the case the model failed on under load, shrunk. A Delete held at the gate is undone while
/// its torrent is missing a file, and the engine restarts. Before #561 the torrent came back
/// Missing files on some interleavings and checked in full (Paused) on others, which the model caught
/// only on a loaded machine (about 4 runs in 10 there). Checked in full, it's Missing files since
/// #757: the undo's check isn't the person's, and keeps the note of the file deleted by hand (#688's
/// decision).
#[test]
fn an_undone_delete_of_a_torrent_missing_a_file_is_checked_in_full_however_the_restart_races_it() {
    use Step::*;
    replay(&[
        PutBack { pack: 1, file: 2 },
        Add { pack: Some(0), paused: false },
        Pause(0),
        Pause(1),
        DeleteFile { pack: 0, file: 0 },
        HoldTrash,
        Delete(0),
        CancelCheck(1),
        Undo,
        Restart,
    ]);
}

/// #752, found by master's long run: a Delete with the trash held, undone, and its torrent paused at
/// once. Its Undo came before the trashing took its first item, which then took none, so the torrent
/// was back with its files at once while the model, its first item taken, waited for the gate. A
/// Delete step now goes on only once the trashing waits at the gate, as the model has it.
#[test]
fn a_delete_undone_and_paused_at_once_keeps_its_torrents_files() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: true },
        Add { pack: Some(0), paused: false },
        Add { pack: None, paused: true },
        Check(2),
        Refuse(Some((0, Some(0)))),
        HoldTrash,
        SetPriority { id: 2, file: 1, priority: Priority::Off },
        SetPriority { id: 0, file: 0, priority: Priority::Off },
        WriteMine { pack: 1 },
        WriteMine { pack: 0 },
        SetPriority { id: 0, file: 1, priority: Priority::Off },
        CancelCheck(2),
        Delete(0),
        Burst(vec![Undo, Pause(0)]),
    ]);
}

/// #468: every command for a torrent whose aborted Delete waits at the gate is refused while it's
/// put back, as nothing waits behind a put-back; once it's back each works: a Move to Trash among
/// them, undone in its turn.
#[test]
fn commands_for_a_torrent_being_put_back_are_refused_and_work_once_it_is_back() {
    use Step::*;
    let asked = |id| {
        [
            Pause(id),
            Resume(id),
            Check(id),
            CancelCheck(id),
            SetPriority { id, file: 0, priority: Priority::Off },
            TrashFiles { id, files: vec![1] },
            Move(id),
            Remove(id),
            Delete(id),
        ]
    };
    let mut steps = vec![Add { pack: Some(0), paused: true }, HoldTrash, Delete(0), Undo];
    steps.extend(asked(0));
    steps.push(ReleaseTrash);
    steps.extend([Resume(0), TrashFiles { id: 0, files: vec![1] }, SetPriority { id: 0, file: 0, priority: Priority::Off }, Undo]);
    replay(&steps);
}

/// B1 of #217's fourth review: a Move to Trash during a check held moves at once, and librqbit's
/// check, going on, never resizes the file it moved (it sets each file's length as it ends), so its
/// undo finds the file as it went.
#[test]
fn a_move_to_trash_during_a_check_is_undone_once_the_check_ends() {
    for restart in [false, true] {
        let mut steps = vec![
            Step::Add { pack: Some(0), paused: false },
            Step::HoldChecks,
            Step::Check(0),
            Step::TrashFiles { id: 0, files: vec![1] },
            Step::ReleaseChecks,
        ];
        // What the move recorded is in the undo log, so a restart changes nothing of it.
        if restart {
            steps.push(Step::Restart);
        }
        steps.push(Step::Undo);
        replay(&steps);
    }
}

/// ⌘Z on a Move to Trash held at the trash's gate waits for it (ADR 0015): it shows the priorities
/// its undo gives back at once, takes every file once the gate opens, then puts them back.
#[test]
fn cmd_z_waits_for_a_held_move_to_trash_of_a_paused_torrent() {
    replay(&[
        Step::HoldTrash,
        Step::Add { pack: Some(0), paused: true },
        Step::TrashFiles { id: 0, files: vec![0, 1, 2] },
        Step::Undo,
        Step::ReleaseTrash,
    ]);
}

/// And an action asked meanwhile, refused, is never on the stack: the next ⌘Z finds nothing.
#[test]
fn an_action_asked_while_its_torrent_is_put_back_is_not_on_the_stack() {
    replay(&[
        Step::Add { pack: Some(0), paused: true },
        Step::HoldTrash,
        Step::Delete(0),
        Step::Undo,
        Step::TrashFiles { id: 0, files: vec![0] },
        Step::Remove(0),
        Step::ReleaseTrash,
        Step::Undo,
    ]);
}

/// A crash or a stop while a torrent is put back, its commands refused meanwhile: it comes back.
#[test]
fn a_stop_or_a_crash_while_a_torrent_is_put_back_brings_it_back() {
    for end in [Step::Kill, Step::Restart] {
        replay(&[
            Step::Add { pack: Some(0), paused: true },
            Step::WriteMine { pack: 0 },
            Step::HoldTrash,
            Step::Delete(0),
            Step::Undo,
            Step::Pause(0),
            Step::Delete(0),
            end,
        ]);
    }
}

/// Two Deletes of the same pack trash its file twice; emptying it from the Trash by hand takes both.
#[test]
fn a_file_trashed_twice_and_emptied_by_hand_is_gone_from_the_trash_both_times() {
    replay(&[
        Step::WriteMine { pack: 1 },
        Step::Add { pack: Some(1), paused: false },
        Step::Delete(0),
        Step::Add { pack: Some(1), paused: false },
        Step::Delete(1),
        Step::EmptyOne { pack: 1, file: 0 },
    ]);
}

/// A Delete aborted after it moved a file set Off, then a crash: the rollback puts the file back from
/// the Trash, as any undo does; nothing else of it is made again.
#[test]
fn a_file_set_off_that_an_aborted_delete_moved_is_put_back_after_a_crash() {
    replay(&[
        Step::Add { pack: Some(1), paused: true },
        Step::SetPriority { id: 0, file: 0, priority: Priority::Off },
        Step::HoldTrash,
        Step::WriteMine { pack: 1 },
        Step::Delete(0),
        Step::Undo,
        Step::Kill,
    ]);
}

/// #185: a refused Delete halts the check under way, which goes again: added again, with the
/// priority held during it applied, so nothing is held once that check is cancelled.
#[test]
fn a_check_a_refused_delete_halted_goes_again_with_the_held_priority() {
    replay(&[
        Step::HoldChecks,
        Step::Add { pack: Some(1), paused: false },
        Step::Check(0),
        Step::Refuse(Some((1, None))),
        Step::SetPriority { id: 0, file: 0, priority: Priority::Off },
        Step::Delete(0),
        Step::CancelCheck(0),
    ]);
}

/// #1059 (master's Long runs, `cc 00f130e2…`): a Delete refused while the person's check runs moves
/// nothing, so a Cancel check still puts back what was before that check (rule 5), not another check
/// (the engine) or Unchecked (the model).
#[test]
fn a_check_cancelled_after_a_refused_delete_puts_back_what_was_before_it() {
    use Step::*;
    let after = |begin: Vec<Step>| {
        let refused = [Refuse(Some((1, None))), Delete(0), CancelCheck(0)];
        replay(&[vec![Add { pack: Some(1), paused: false }], begin, refused.into()].concat());
    };
    after(vec![TrashFiles { id: 0, files: vec![1] }, Kill, HoldChecks, SetPriority { id: 0, file: 1, priority: Priority::Normal }]);
    after(vec![HoldChecks, Check(0)]);
    after(vec![DeleteFile { pack: 1, file: 1 }, HoldChecks, Check(0)]);
}

/// #195: a Delete halts the check under way, before librqbit saved any pieces; its Undo checks it
/// in full, as one removed while checked.
#[test]
fn the_undo_of_a_delete_made_while_checking_checks_it_in_full() {
    replay(&[Step::HoldChecks, Step::Add { pack: Some(0), paused: false }, Step::Delete(0), Step::ReleaseChecks, Step::Undo]);
}

/// #195: partly deleted while Unchecked, nothing is known of its progress still.
#[test]
fn a_torrent_partly_deleted_while_unchecked_shows_no_progress() {
    replay(&[
        Step::HoldChecks,
        Step::Add { pack: Some(0), paused: false },
        Step::CancelCheck(0),
        Step::WriteMine { pack: 0 },
        Step::Refuse(Some((0, Some(0)))),
        Step::Delete(0),
    ]);
}

/// #195: the same after a restart, which librqbit checks it at: what it found isn't shown either.
#[test]
fn a_torrent_partly_deleted_while_unchecked_after_a_restart_shows_no_progress() {
    replay(&[
        Step::HoldChecks,
        Step::Add { pack: Some(0), paused: false },
        Step::CancelCheck(0),
        Step::ReleaseChecks,
        Step::Restart,
        Step::WriteMine { pack: 0 },
        Step::Refuse(Some((0, Some(0)))),
        Step::Delete(0),
    ]);
}

/// #195: and it stays so across a restart, and comes back Unchecked by Undo.
#[test]
fn a_torrent_partly_deleted_while_unchecked_stays_so_across_a_restart() {
    replay(&[
        Step::HoldChecks,
        Step::Add { pack: Some(0), paused: false },
        Step::CancelCheck(0),
        Step::ReleaseChecks,
        Step::WriteMine { pack: 0 },
        Step::Refuse(Some((0, Some(0)))),
        Step::Delete(0),
        Step::Restart,
        Step::Undo,
    ]);
}

/// #195: removed while partly deleted and Unchecked, its Undo brings it back so.
#[test]
fn the_undo_of_a_remove_of_a_torrent_partly_deleted_while_unchecked_keeps_it_unchecked() {
    replay(&[
        Step::HoldChecks,
        Step::Add { pack: Some(0), paused: false },
        Step::CancelCheck(0),
        Step::ReleaseChecks,
        Step::WriteMine { pack: 0 },
        Step::Refuse(Some((0, Some(0)))),
        Step::Delete(0),
        Step::Remove(0),
        Step::Undo,
    ]);
}

/// #202: removed while its destination was gone, and undone after it came back: the destination
/// is available when the Undo runs, so it comes back as one added again, not Destination unavailable.
#[test]
fn the_undo_of_a_remove_made_while_the_destination_was_gone_after_it_came_back_is_not_unavailable() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::DestinationGone { pack: 0 },
        Step::Remove(0),
        Step::DestinationBack { pack: 0 },
        Step::Undo,
    ]);
}

/// #199: a file set Off while Unchecked (the priority held) and deleted by hand stays gone when
/// the torrent's Delete is undone (#67, #158). Stands for the issue's sequence, without the
/// fetching-info torrent and `WriteMine` (neither affects the bug).
#[test]
fn the_undo_of_a_delete_never_makes_a_file_set_off_while_unchecked() {
    replay(&[
        Step::HoldChecks,
        Step::Add { pack: Some(0), paused: false },
        Step::CancelCheck(0),
        Step::SetPriority { id: 0, file: 0, priority: Priority::Off },
        Step::DeleteFile { pack: 0, file: 0 },
        Step::ReleaseChecks,
        Step::Delete(0),
        Step::Undo,
    ]);
}

/// #199: the held priorities win over librqbit's own once it has some file set Off. Stands for the
/// review's replay of #201: librqbit already has `b.bin` Off, `a.bin` is only held Off, and Undo
/// must not make `a.bin` (taking librqbit's over the record's would).
#[test]
fn the_undo_of_a_delete_takes_the_held_priorities_over_librqbits() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::SetPriority { id: 0, file: 1, priority: Priority::Off },
        Step::HoldChecks,
        Step::Check(0),
        Step::CancelCheck(0),
        Step::SetPriority { id: 0, file: 0, priority: Priority::Off },
        Step::DeleteFile { pack: 0, file: 0 },
        Step::ReleaseChecks,
        Step::Delete(0),
        Step::Undo,
    ]);
}

/// #207: not an engine bug: the harness armed the refusal by the file's path while the destination
/// was gone (moved away), so once it was back the trash no longer refused it, as the model
/// expected. The refusal now holds at both paths.
#[test]
fn a_delete_after_the_destination_came_back_is_answered_as_the_model_says() {
    replay(&[
        Step::WriteMine { pack: 1 },
        Step::Add { pack: Some(1), paused: false },
        Step::DestinationGone { pack: 1 },
        Step::HoldTrash,
        Step::ReleaseTrash,
        Step::Refuse(Some((1, Some(0)))),
        Step::DestinationBack { pack: 1 },
        Step::Delete(0),
    ]);
}

/// The model's sequence found by review (#179): a file moved to the Trash, set Normal again (it's
/// missing now), then the Move to Trash undone: the file is back, so the torrent isn't missing it.
#[test]
fn a_file_moved_to_the_trash_then_set_normal_is_found_again_by_its_undo() {
    replay(&[
        Step::Add { pack: None, paused: false },
        Step::Add { pack: Some(0), paused: false },
        Step::TrashFiles { id: 1, files: vec![0] },
        Step::SetPriority { id: 1, file: 0, priority: Priority::Normal },
        Step::Undo,
    ]);
}

/// Found by a longer run: every file moved to the Trash, the torrent removed and brought back: it
/// gets no file, so its folder isn't made again.
#[test]
fn a_torrent_with_every_file_in_the_trash_comes_back_without_its_folder() {
    replay(&[Step::Add { pack: Some(0), paused: false }, Step::TrashFiles { id: 0, files: vec![0, 1, 2] }, Step::Remove(0), Step::Undo]);
}

/// #887: a crash while the last Move to Trash waits after its last file: what it took stays in the
/// Trash, and the folder it left with nothing in it stays (#993: the torrent is still listed).
#[test]
fn a_crash_after_the_last_file_went_to_the_trash_leaves_the_folder() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::TrashFiles { id: 0, files: vec![0, 1] },
        Step::HoldTrash,
        Step::TrashFiles { id: 0, files: vec![2] },
        Step::Kill,
    ]);
}

/// Found by a longer run: every file moved to the Trash (which takes the folder), then the torrent
/// deleted: nothing is left to move, but it's off the list, so its undo brings it back (#190, which
/// the engine's restore property found).
#[test]
fn a_delete_after_every_file_went_to_the_trash_has_nothing_to_move() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::TrashFiles { id: 0, files: vec![0, 1, 2] },
        Step::Delete(0),
        Step::Undo,
        Step::Undo,
    ]);
}

/// #212: every file moved to the Trash (which takes the folder), then file 0 set Normal again and
/// the torrent resumed: the engine makes file 0, empty, and its folder with it.
#[test]
fn a_file_set_normal_after_every_file_went_to_the_trash_brings_the_folder_back() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::TrashFiles { id: 0, files: vec![0, 1, 2] },
        Step::SetPriority { id: 0, file: 0, priority: Priority::Normal },
        Step::Resume(0),
    ]);
}

/// #210: file 0, Off and deleted, is set Normal again while a check waits at the gate, so that
/// priority is held; a refused Delete halts the check, which goes again: added again, with the
/// held priorities applied, so file 0 is made, empty. The last Check, nothing to the model, has
/// the engine hear librqbit first, so its halt is heard before the views are compared.
#[test]
fn a_check_a_refused_delete_halted_makes_a_file_set_normal_while_it_was_held() {
    replay(&[
        Step::Add { pack: Some(1), paused: true },
        Step::SetPriority { id: 0, file: 0, priority: Priority::Off },
        Step::HoldChecks,
        Step::DeleteFile { pack: 1, file: 0 },
        Step::Check(0),
        Step::SetPriority { id: 0, file: 0, priority: Priority::Normal },
        Step::Refuse(Some((1, None))),
        Step::Delete(0),
        Step::Check(0),
    ]);
}

/// The user's sequence pressed quickly (#190): Delete A, Delete B, ⌘Z, ⌘Z while both wait at the
/// trash's gate. Each leaves the list as it comes and is back as its ⌘Z comes; once the gate opens
/// both Deletes are answered as undone, and what each moved is back.
#[test]
fn delete_a_delete_b_undo_undo_while_they_wait_brings_both_back() {
    replay(&[
        Step::Add { pack: Some(0), paused: true },
        Step::Add { pack: Some(1), paused: true },
        Step::HoldTrash,
        Step::Delete(0),
        Step::Delete(1),
        Step::Undo,
        Step::Undo,
        Step::ReleaseTrash,
    ]);
}

/// A Delete going file by file (a file of the user's beside them), aborted after its first: that
/// one is back, the rest never moved, and the torrent is as it was.
#[test]
fn an_undo_of_a_delete_going_file_by_file_puts_back_the_one_that_went() {
    replay(&[
        Step::Add { pack: Some(0), paused: true },
        Step::WriteMine { pack: 0 },
        Step::HoldTrash,
        Step::Delete(0),
        Step::Undo,
        Step::ReleaseTrash,
    ]);
}

/// A Delete aborted while it waits, then the service stops (which lets the undo finish) or is
/// killed (the undo goes on at the next start).
#[test]
fn a_delete_aborted_while_it_waits_is_undone_across_a_stop_or_a_crash() {
    for end in [Step::Restart, Step::Kill] {
        replay(&[
            Step::Add { pack: Some(0), paused: true },
            Step::Add { pack: Some(1), paused: true },
            Step::WriteMine { pack: 0 },
            Step::HoldTrash,
            Step::Delete(0),
            Step::Delete(1),
            Step::Undo,
            end,
        ]);
    }
}

/// #677: a Delete going file by file (a file of the person's beside them) left partial, the trash
/// refusing b.bin (a crash used to leave it so; now a start finishes it); the person writes their own a.bin there, Deletes again, and takes that Delete
/// back while it runs. Its rollback puts back the person's a.bin, and the next ⌘Z the first Delete's
/// (#1032), which would go back over it, so it stays in the Trash. The torrent is checked and its a.bin
/// doesn't match. The engine recorded one item per path, so it put the old
/// copy back and left the person's in the Trash.
#[test]
fn an_undo_of_a_delete_again_puts_back_the_file_written_by_hand_and_leaves_the_partial_ones_in_the_trash() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        Add { pack: Some(0), paused: true },
        WriteMine { pack: 0 },
        Refuse(Some((0, Some(1)))),
        Delete(1),
        Refuse(None),
        HoldTrash,
        Overwrite { pack: 0, file: 0 },
        Delete(1),
        Undo,
        ReleaseTrash,
        Undo,
    ]);
}

/// #1032: a Delete that failed on two files, tried again: it finishes, fails again, or is cut short by ⌘Z,
/// or by a crash with ⌘Z waiting. Each ⌘Z undoes one, across a restart too.
#[test]
fn a_failed_delete_tried_again_is_undone_one_at_a_time() {
    use Step::*;
    let failed = [Add { pack: Some(0), paused: false }, WriteMine { pack: 0 }, Refuse(Some((0, Some(1)))), Delete(0)];
    let with = |rest: &[Step]| replay(&[&failed[..], rest].concat());
    with(&[Refuse(None), Delete(0), Undo, Undo]);
    with(&[Refuse(None), Delete(0), Undo, Restart, Undo, Restart]);
    with(&[Refuse(None), HoldTrash, Delete(0), Undo, ReleaseTrash, Delete(0), Undo, Undo]);
    with(&[Refuse(None), HoldTrash, Delete(0), Undo, Kill, Undo]);
    // Files of the person's where the first one's went from.
    with(&[Put { pack: 0, file: 0, what: OnDisk::Junk }, Refuse(None), Delete(0), Undo, Undo]);
    with(&[PutBack { pack: 0, file: 0 }, PutBack { pack: 0, file: 2 }, Delete(0), Undo, Restart, Undo]);
    with(&[PutBack { pack: 0, file: 0 }, Delete(0), Delete(0), Undo, Pause(0), Delete(0), Undo, Undo]);
}

/// #691: a Delete held, taken back, finds the person's b.bin (other bytes) not its own: Files don't
/// match. The person writes the torrent's own b.bin back, and moves a.bin to the Trash. The torrent
/// stays as it is till Check or Resume (ADR 0014): it doesn't let go of a.bin's pieces, which would
/// have it added back and checked. So the next Delete leaves b.bin, as the last check found it, and
/// takes c.bin alone. The model let it go and checked, so it took b.bin and c.bin, the folder whole.
#[test]
fn a_move_to_trash_while_files_dont_match_checks_nothing_so_a_delete_still_leaves_the_file_written_by_hand() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        Overwrite { pack: 1, file: 1 },
        Burst(vec![HoldTrash, Delete(0)]),
        Undo,
        ReleaseTrash,
        PutBack { pack: 1, file: 1 },
        TrashFiles { id: 0, files: vec![0] },
        Burst(vec![HoldTrash, Delete(0)]),
    ]);
}

/// #691: as above, with a.bin the person's. Moved to the Trash, it no longer stops the torrent, which
/// runs again: its grant finds c.bin, written back by hand while it was stopped, isn't the file its
/// check read, and checks it (#438), which finds every file there its own. So the next Delete takes
/// the folder whole. The model didn't check, kept a.bin as one to leave, and left c.bin; the engine
/// took the folder once its check ended, and left c.bin when the Delete came first.
#[test]
fn a_torrent_running_again_once_the_persons_file_went_to_the_trash_is_checked_for_a_file_written_by_hand() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        Overwrite { pack: 1, file: 0 },
        Burst(vec![HoldTrash, Delete(0)]),
        Burst(vec![Undo, TrashFiles { id: 0, files: vec![1] }]),
        ReleaseTrash,
        PutBack { pack: 1, file: 2 },
        TrashFiles { id: 0, files: vec![0] },
        Burst(vec![HoldTrash, Delete(0)]),
    ]);
}

/// #773 (`cc c2abe3ae…`): a torrent at Files don't match (file 2 the person's), its file 0, which a
/// Delete took, put back from the Trash by hand (not the file noted, refused as changed); then file 2
/// is moved to the Trash. Out of librqbit while its files didn't match, it's added back with its
/// saved pieces, and rule 10's compare finds file 0 isn't the one noted: a check in full (#393),
/// which finds it the torrent's own and downloads the rest. The model let it run unchecked, file 0
/// left as the person's.
#[test]
fn a_move_to_trash_while_files_dont_match_checks_a_file_put_back_by_hand() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: true },
        Add { pack: None, paused: false },
        Overwrite { pack: 1, file: 2 },
        Delete(0),
        Add { pack: Some(1), paused: false },
        PutBackByHand { pack: 1, file: Some(0) },
        TrashFiles { id: 2, files: vec![2] },
    ]);
}

/// #773 (`cc 05d99391…`): `c2abe3ae`'s shape with the Trash held. A torrent at Files don't match
/// (file 2 the person's), its file 0, which Phantom made, written back by hand (not the file the check
/// read); then file 2 is moved to a held Trash. Set Off, it had none of it, so no let-go adds the
/// torrent back: it starts, the grant refuses file 0 as changed, and it's checked again, which finds
/// file 0 the torrent's (rule 2). The model let it run unchecked, file 0 left as the person's.
#[test]
fn a_held_move_to_trash_while_files_dont_match_checks_a_file_put_back_by_hand() {
    use Step::*;
    replay(&[
        HoldTrash,
        Overwrite { pack: 0, file: 2 },
        Add { pack: Some(0), paused: false },
        PutBack { pack: 0, file: 0 },
        TrashFiles { id: 0, files: vec![2] },
    ]);
}

/// #773 item 3, #993 (`cc 67b37b6e…`): a torrent freed from Files don't match by its last such file set Off
/// is Ready in librqbit, as in the engine, not out of it. The model stubbed Off file 1 before an
/// add-back's check found file 2; the engine never frees it.
#[test]
fn a_torrent_freed_from_files_dont_match_by_a_file_set_off_stays_in_librqbit_67b37b6e() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Overwrite { pack: 0, file: 1 },
        Add { pack: None, paused: false },
        Selection { delete: true, ids: vec![0, 1] },
        Burst(vec![PutBackByHand { pack: 0, file: Some(0) }, Undo]),
        Overwrite { pack: 0, file: 2 },
        SetPriority { id: 0, file: 1, priority: Priority::Off },
    ]);
}

/// #773 item 3, #993 (`cc ef986a55…`): freed by a held Trash's last file, a torrent isn't added back
/// with a check at that moment: it waits Ready in librqbit, and the let-go and the start's grant act.
#[test]
fn a_torrent_freed_from_files_dont_match_by_a_held_trash_waits_ready_ef986a55() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        Burst(vec![Edit { pack: 1, file: 2 }, Check(0)]),
        DestinationGone { pack: 0 },
        HoldChecks,
        Burst(vec![HoldTrash, Delete(1)]),
        Burst(vec![Edit { pack: 1, file: 0 }, Check(0)]),
        CancelCheck(0),
        ReleaseChecks,
        TrashFiles { id: 0, files: vec![2] },
    ]);
}

/// #773 item 3, #993 (`cc 497fe444…`): paused, the person's file 0 goes. The torrent stays Paused, in
/// librqbit, until a Resume's grant; it isn't added back and checked.
#[test]
fn a_paused_torrent_freed_from_files_dont_match_stays_paused_in_librqbit_497fe444() {
    use Step::*;
    replay(&[
        Overwrite { pack: 0, file: 0 },
        Add { pack: None, paused: false },
        Add { pack: None, paused: false },
        PutBack { pack: 0, file: 1 },
        Add { pack: Some(0), paused: true },
        HoldTrash,
        Delete(1),
        Undo,
        ReleaseTrash,
        Overwrite { pack: 0, file: 1 },
        DeleteFile { pack: 0, file: 0 },
    ]);
}

/// Long runs on #987's first try (`cc f1dcfc76…`): a downloading torrent's file 1 put back by hand,
/// then file 0 moved to a held Trash. Set Off, the torrent is checked again for file 1 once (#477),
/// before file 0 goes; nothing checks it a second time.
#[test]
fn a_held_move_to_trash_of_a_running_torrent_checks_a_file_put_back_by_hand_once() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: true },
        Add { pack: None, paused: false },
        Delete(0),
        Add { pack: Some(0), paused: false },
        PutBack { pack: 0, file: 1 },
        HoldTrash,
        TrashFiles { id: 2, files: vec![0] },
    ]);
}

/// B1 of #217's review: a Delete going file by file, aborted after its first file, then a crash:
/// at the start its rollback is a new undo, checked and taken out as any, not one resumed, and the
/// torrent comes back whole.
#[test]
fn a_partial_delete_aborted_then_killed_comes_back() {
    replay(&[
        Step::Add { pack: Some(0), paused: true },
        Step::WriteMine { pack: 0 },
        Step::HoldTrash,
        Step::Delete(0),
        Step::Undo,
        Step::Kill,
    ]);
}

/// Found by the 256-case run (#242): a Delete killed at the trash's gate, the pack added again, its
/// file 2 put back by hand while the torrent doesn't have it (nothing checks it), then moved to the
/// Trash, then a restart. librqbit trusts the pieces it saved, as it can read each file it says it
/// has: it still doesn't have file 2, let go of as it went. A model that read every file again at a
/// restart says it does.
#[test]
fn a_file_put_back_by_hand_then_moved_to_the_trash_isnt_had_after_a_restart() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::HoldTrash,
        Step::Delete(0),
        Step::Kill,
        Step::Add { pack: Some(0), paused: false },
        Step::PutBack { pack: 0, file: 2 },
        Step::TrashFiles { id: 1, files: vec![2] },
        Step::Restart,
    ]);
}

/// Found at 256 cases (#374). #468: a Resume and a Delete while a Delete is rolled back are refused,
/// so nothing starts the torrent before it's back, and the file that wasn't there isn't made.
#[test]
fn a_resume_and_a_delete_while_a_rollback_runs_are_refused() {
    replay(&[
        Step::DeleteFile { pack: 0, file: 0 },
        Step::Add { pack: Some(0), paused: true },
        Step::Burst(vec![Step::HoldTrash, Step::Delete(0)]),
        Step::Burst(vec![Step::Undo, Step::Resume(0)]),
        Step::Delete(0),
        Step::ReleaseTrash,
    ]);
}

/// #385: a file deleted while its destination is away is absent when it's back: Missing files, not
/// made again by the check and downloaded, as Phantom noted it; nor one let run with nothing had,
/// whose files Phantom made.
#[test]
fn a_file_deleted_while_the_destination_is_away_makes_its_torrent_missing_files_when_it_is_back() {
    for paused in [false, true] {
        replay(&[
            Step::Add { pack: Some(0), paused },
            Step::DestinationGone { pack: 0 },
            Step::DeleteFile { pack: 0, file: 1 },
            Step::DestinationBack { pack: 0 },
            Step::Resume(0),
        ]);
    }
}

/// #45's long run: a Delete aborted by Undo, its torrent missing a file, put back and checked, a
/// restart cutting that check short: nothing is recorded of what librqbit had while it checked. The
/// undo's check isn't the person's, so it keeps the note of the file it finds none of, and the file
/// is Missing files at the next start, not made again (#757, #688's decision).
#[test]
fn an_undo_whose_check_a_restart_cuts_short_is_checked_after_it() {
    replay(&[
        Step::Add { pack: None, paused: false },
        Step::HoldTrash,
        Step::Add { pack: Some(1), paused: false },
        Step::DeleteFile { pack: 1, file: 0 },
        Step::Delete(1),
        Step::Undo,
        Step::Restart,
    ]);
}

/// #45's long run: a Move to Trash of a missing file, while the service runs or after a restart,
/// does nothing for it (#276): it's not set Off, and nothing is on the stack. The torrent stays
/// Missing files.
#[test]
fn a_move_to_trash_of_a_missing_file_does_nothing_for_it() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::DeleteFile { pack: 0, file: 2 },
        Step::TrashFiles { id: 0, files: vec![2] },
    ]);
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::DeleteFile { pack: 0, file: 2 },
        Step::Add { pack: None, paused: false },
        Step::Check(1),
        Step::Restart,
        Step::TrashFiles { id: 0, files: vec![2] },
    ]);
}

/// #244's long run: the undo of a Move to Trash sets a file it put back Off while the torrent is
/// still Missing files from when it was asked for in the Trash. It's back, so it's not let go of.
#[test]
fn a_file_an_undo_puts_back_and_sets_off_keeps_its_pieces() {
    replay(&[
        Step::Add { pack: Some(0), paused: true },
        Step::Undo,
        Step::SetPriority { id: 0, file: 2, priority: Priority::Off },
        Step::TrashFiles { id: 1, files: vec![1] },
        Step::TrashFiles { id: 1, files: vec![0, 1] },
        Step::EmptyTrash,
        Step::DeleteFile { pack: 0, file: 1 },
        Step::Add { pack: Some(1), paused: false },
        Step::Check(0),
        Step::TrashFiles { id: 0, files: vec![1, 2] },
        Step::Remove(0),
        Step::Undo,
        Step::SetPriority { id: 0, file: 2, priority: Priority::Normal },
        Step::Undo,
    ]);
}

/// #244's long run (as on master): a file a Move to Trash took, with another written at its path by
/// hand, is that one to a check: librqbit, added again, opens it there.
#[test]
fn a_file_in_the_trash_with_another_at_its_path_is_checked_as_that_one() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::TrashFiles { id: 0, files: vec![2] },
        Step::Overwrite { pack: 0, file: 2 },
        Step::Check(0),
    ]);
}

/// Found at 256 cases (ADR 0014). #468: a Move to Trash, a file set Normal and a Pause while an
/// aborted Delete is rolled back are refused; once it's back, the same: the file moved is let go of,
/// isn't made again as the Normal applies, and once the torrent is paused it isn't made at all.
#[test]
fn a_move_to_trash_a_priority_and_a_pause_wait_for_no_rollback() {
    use Step::*;
    let asked = [TrashFiles { id: 0, files: vec![2] }, SetPriority { id: 0, file: 2, priority: Priority::Normal }, Pause(0)];
    let mut steps = vec![Add { pack: Some(0), paused: false }, Burst(vec![HoldTrash, Delete(0)]), Undo];
    steps.extend(asked.clone());
    steps.push(ReleaseTrash);
    steps.extend(asked);
    replay(&steps);
}

/// #244's long run: a file in the Trash for an undo, with another written at its path and deleted
/// by hand: it was let go of as it went (ADR 0014), and what's written there changes nothing more.
#[test]
fn a_file_written_and_deleted_at_the_path_of_one_in_the_trash() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::Burst(vec![Step::HoldTrash, Step::Delete(0)]),
        Step::Undo,
        Step::ReleaseTrash,
        Step::TrashFiles { id: 0, files: vec![2] },
        Step::Remove(0),
        Step::Undo,
        Step::Overwrite { pack: 0, file: 2 },
        Step::DeleteFile { pack: 0, file: 2 },
    ]);
}

/// #24, found by the generated steps: a file set Off and deleted by hand, which librqbit read
/// through the file it had open, is gone for good once a move takes the torrent out and back: its
/// pieces with it, as after a restart.
#[test]
fn a_move_lets_go_of_a_file_set_off_and_deleted_by_hand() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: true },
        EmptyTrash,
        SetPriority { id: 0, file: 1, priority: Priority::Off },
        Burst(vec![HoldTrash, Delete(0)]),
        Burst(vec![Undo, SetPriority { id: 0, file: 2, priority: Priority::Off }]),
        SetPriority { id: 0, file: 2, priority: Priority::Off },
        ReleaseTrash,
        Restart,
        DeleteFile { pack: 0, file: 2 },
        Move(0),
    ]);
}

/// Found by the generated steps once moves joined them: a file set Off, in the Trash with other
/// bytes than the torrent's, and the torrent removed and brought back: librqbit's sampling reads
/// none of a file it doesn't get, so nothing is checked, and it still has that file's pieces.
#[test]
fn an_undo_of_a_torrent_with_a_changed_file_off_in_the_trash_checks_nothing() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        HoldTrash,
        Overwrite { pack: 0, file: 2 },
        Delete(0),
        Burst(vec![Undo, TrashFiles { id: 0, files: vec![2] }, Remove(0)]),
        ReleaseTrash,
        Undo,
    ]);
}

/// Found by #264's 256-case run: a Delete aborted at the Trash's gate and killed, the pack moved,
/// all its files moved to the Trash, then one emptied from it by hand. The file went to the Trash
/// from the new folder, which the harness's emptying has to look under too.
#[test]
fn a_file_emptied_from_the_trash_after_its_torrent_moved_is_let_go_of() {
    replay(&[
        Step::Add { pack: Some(1), paused: false },
        Step::Burst(vec![Step::HoldTrash, Step::Delete(0)]),
        Step::Undo,
        Step::Kill,
        Step::Move(0),
        Step::TrashFiles { id: 0, files: vec![0, 1, 2] },
        Step::EmptyOne { pack: 1, file: 0 },
    ]);
}

/// #273, found by #264's 256-case run: a file deleted by hand while checks are held, then set Off,
/// is let go of. librqbit's sampling of what it's added back with waits at the gate meanwhile, and
/// its row shows those pieces gone already, not what librqbit had before; once the gate opens,
/// librqbit has none of them either.
#[test]
fn a_missing_file_set_off_while_checks_are_held_is_let_go_of() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::HoldChecks,
        Step::DeleteFile { pack: 0, file: 0 },
        Step::SetPriority { id: 0, file: 0, priority: Priority::Off },
        Step::ReleaseChecks,
    ]);
}

/// ADR 0015's Q3, amended (#1032): a file moved to the Trash and set Normal again is made at its path
/// and downloaded there. ⌘Z sets it Off again, which leaves that new copy where it is (rule 6); ⌘Z again
/// sends the new copy, the torrent's own, to the Trash, puts the old copy back with its priority, and
/// the torrent is checked. Set Off before the move, or every file moved (the folder taken, made again).
#[test]
fn the_undo_of_a_move_to_trash_sends_a_new_download_to_the_trash_and_puts_the_old_copy_back() {
    use Step::*;
    let normal = |file| SetPriority { id: 0, file, priority: Priority::Normal };
    replay(&[Add { pack: Some(0), paused: false }, TrashFiles { id: 0, files: vec![1] }, normal(1), Undo, Undo]);
    replay(&[
        Add { pack: Some(0), paused: false },
        SetPriority { id: 0, file: 1, priority: Priority::Off },
        TrashFiles { id: 0, files: vec![1] },
        normal(1),
        Undo,
        Undo,
    ]);
    replay(&[Add { pack: Some(0), paused: false }, TrashFiles { id: 0, files: vec![0, 1, 2] }, normal(2), Undo, Undo]);
}

/// #268: a file overwritten by hand, then sent to the Trash with Move to Trash, isn't had after a
/// restart: its pieces were of the file librqbit had open, which isn't the one that went. The
/// model's rows hide it (a file Off in the Trash shows nothing), so the librqbit-level replay is
/// `a_file_replaced_by_hand_then_moved_to_the_trash_has_none_of_its_pieces_counted_by_librqbit`.
#[test]
fn a_file_overwritten_by_hand_then_moved_to_the_trash_has_none_of_its_pieces_after_a_restart() {
    use Step::*;
    replay(&[Add { pack: Some(0), paused: false }, Overwrite { pack: 0, file: 0 }, TrashFiles { id: 0, files: vec![0, 1, 2] }, Restart]);
}

/// #290, found by a 256-case run: a file deleted by hand, then a restart, which leaves the torrent
/// Missing files and out of librqbit, then a Delete the trash refuses part of (the user's own file
/// beside it makes it go file by file). The deleted file's bytes can't be read: none of it is
/// counted once it's partly deleted, whatever was saved of it as the service stopped.
#[test]
fn a_file_deleted_by_hand_isnt_counted_once_its_torrent_is_partly_deleted_after_a_restart() {
    use Step::*;
    for (pack, paused, refused) in [(0, false, 0), (1, true, 2)] {
        replay(&[
            Add { pack: Some(pack), paused },
            WriteMine { pack },
            DeleteFile { pack, file: 1 },
            Restart,
            Refuse(Some((pack, Some(refused)))),
            Delete(0),
        ]);
    }
}

/// Found by #290's 256-case run: the trash refuses a torrent's folder, then the torrent moves.
/// The model refuses its Delete wherever its folder is; the test's trash refused only the path the
/// folder had when the refusal came.
#[test]
fn a_folder_the_trash_refuses_is_refused_after_its_torrent_moves() {
    use Step::*;
    replay(&[Add { pack: Some(0), paused: false }, Refuse(Some((0, None))), Move(0), Delete(0)]);
}

/// #297: the same without the restart. librqbit still holds the stopped torrent and says the
/// deleted file is had; it isn't counted once the torrent is partly deleted, as its bytes can't be read.
#[test]
fn a_file_deleted_by_hand_isnt_counted_once_its_torrent_is_partly_deleted() {
    use Step::*;
    for (pack, paused, refused) in [(0, false, 0), (1, true, 2)] {
        replay(&[
            Add { pack: Some(pack), paused },
            WriteMine { pack },
            DeleteFile { pack, file: 1 },
            Refuse(Some((pack, Some(refused)))),
            Delete(0),
        ]);
    }
}

/// #328, found by a 256-case run: a file written back by hand as it was, then moved to the Trash,
/// is let go of as one replaced (#268); its undo checks the torrent, which finds it whole at its
/// path, so it seeds again rather than counting none of it. Overwritten, the check finds none.
#[test]
fn the_undo_of_a_move_to_trash_of_a_file_replaced_by_hand_checks_what_is_put_back() {
    use Step::*;
    replay(&[Add { pack: Some(1), paused: false }, PutBack { pack: 1, file: 0 }, TrashFiles { id: 0, files: vec![0] }, Undo]);
    replay(&[Add { pack: Some(1), paused: false }, Overwrite { pack: 1, file: 0 }, TrashFiles { id: 0, files: vec![0] }, Undo]);
}

/// #366, found by a 256-case run: a file deleted by hand, a restart, then the destination gone. The
/// deleted file's bytes can't be read: none of it is counted once it's Destination unavailable, as
/// none was while it was Missing files.
#[test]
fn a_file_deleted_by_hand_isnt_counted_once_its_destination_is_gone_after_a_restart() {
    use Step::*;
    for (pack, paused) in [(0, false), (1, true)] {
        replay(&[Add { pack: Some(pack), paused }, DeleteFile { pack, file: 0 }, Restart, DestinationGone { pack }]);
    }
}

/// #366, the same without the restart: the deleted file counted again, as librqbit last said it had it.
#[test]
fn a_file_deleted_by_hand_isnt_counted_once_its_destination_is_gone() {
    use Step::*;
    for (pack, paused) in [(0, false), (1, true)] {
        replay(&[Add { pack: Some(pack), paused }, DeleteFile { pack, file: 0 }, DestinationGone { pack }]);
    }
}

/// #366's review: the destination going during a check of a torrent missing a file: its bytes can't
/// be read either, so none of them is counted, as when it goes while Missing files.
#[test]
fn a_file_deleted_by_hand_isnt_counted_once_its_destination_is_gone_during_a_check() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        DeleteFile { pack: 0, file: 0 },
        HoldChecks,
        Check(0),
        DestinationGone { pack: 0 },
        ReleaseChecks,
        DestinationBack { pack: 0 },
    ]);
}

/// #369, found by a 256-case run: a file librqbit had none of, written back by hand as it was, then
/// moved to the Trash. The undo checks the torrent, as the file was replaced since librqbit opened
/// it, and the check finds it whole: it seeds. Overwritten instead, the check finds none.
#[test]
fn the_undo_of_a_move_to_trash_of_a_file_put_back_by_hand_counts_what_its_check_finds() {
    use Step::*;
    for write in [PutBack { pack: 1, file: 1 }, Overwrite { pack: 1, file: 1 }] {
        replay(&[DeleteFile { pack: 1, file: 1 }, Add { pack: Some(1), paused: false }, write, TrashFiles { id: 0, files: vec![1] }, Undo]);
    }
}

/// #369: the trash refuses a file replaced by hand: it's let go of all the same, as librqbit's
/// pieces are of the file it has open.
#[test]
fn a_file_replaced_by_hand_that_the_trash_refuses_is_let_go_of() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        PutBack { pack: 1, file: 1 },
        Refuse(Some((1, Some(1)))),
        TrashFiles { id: 0, files: vec![1] },
    ]);
}

/// #379, found by a 256-case run: the model was wrong. A destination that goes during a check ends
/// it, so a Cancel check is refused, before the checks go on or after; back, the torrent is checked.
#[test]
fn a_cancel_check_once_the_destination_is_gone_is_refused() {
    use Step::*;
    let gone = [HoldChecks, Add { pack: Some(1), paused: false }, DestinationGone { pack: 1 }, CancelCheck(0)];
    replay(&gone);
    let then = [ReleaseChecks, CancelCheck(0), DestinationBack { pack: 1 }];
    replay(&gone.iter().cloned().chain(then).collect::<Vec<_>>());
    replay(&[
        Add { pack: Some(0), paused: false },
        HoldChecks,
        Add { pack: Some(1), paused: true },
        DestinationGone { pack: 1 },
        CancelCheck(1),
        DestinationBack { pack: 1 },
        CancelCheck(1),
    ]);
}

/// #438, found by a 256-case run: the model was wrong. A file overwritten by hand while its torrent
/// is stopped isn't the one its check read, so its start's grant has it checked again (#374): it's
/// Downloading what that file lacks, not Seeding from the file librqbit had open.
#[test]
fn a_file_overwritten_by_hand_while_stopped_is_checked_as_its_torrent_starts() {
    use Step::*;
    for pack in [0, 1] {
        replay(&[Add { pack: Some(pack), paused: true }, Overwrite { pack, file: 0 }, Resume(0)]);
    }
}

/// #438, found by a 256-case run: the model was wrong. A file overwritten by hand as its torrent
/// runs is caught once another file is set Normal: the grant that comes first finds it isn't the
/// file its check read, so the torrent is checked again (#374).
#[test]
fn a_file_overwritten_by_hand_as_its_torrent_runs_is_checked_at_its_next_choice() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        SetPriority { id: 0, file: 2, priority: Priority::Off },
        Overwrite { pack: 0, file: 0 },
        SetPriority { id: 0, file: 2, priority: Priority::Normal },
    ]);
}

/// Found by a 256-case run for #438. A torrent whose Delete is undone is added again with no file
/// open, and a file it had made, deleted by hand since, is Missing files: the undo's check isn't the
/// person's, and a file that went is a surprise (#757, #688's decision). It was made again as it
/// started (#374).
#[test]
fn a_file_made_then_deleted_by_hand_is_missing_once_its_torrents_delete_is_undone() {
    use Step::*;
    replay(&[
        DeleteFile { pack: 0, file: 1 },
        Add { pack: Some(0), paused: false },
        DeleteFile { pack: 0, file: 1 },
        Burst(vec![HoldTrash, Delete(0)]),
        Undo,
        ReleaseTrash,
    ]);
}

/// Found by a 256-case run for #438; #468's flaky test. A Pause sent while an aborted Delete is
/// rolled back is refused (nothing waits behind a put-back): the torrent comes back running, and its
/// start finds the file deleted by hand meanwhile Missing files, not made again (#757, #688's decision).
#[test]
fn a_pause_while_a_delete_is_rolled_back_is_refused() {
    use Step::*;
    replay(&[
        Add { pack: None, paused: false },
        Add { pack: Some(0), paused: true },
        HoldTrash,
        Resume(1),
        DeleteFile { pack: 0, file: 0 },
        Delete(1),
        Undo,
        Pause(1),
        ReleaseTrash,
    ]);
}

/// #468: the same, with the start after the rollback put off by a file being read (its grant busy,
/// as on a loaded machine), which once let the Pause overtake it: refused, it overtakes nothing, and
/// the grant tried again finds the file gone: Missing files (#757). No Pause the moment it's back (#553): missing a file,
/// librqbit checks it in full as it's back, and the rollback is over as that check begins (#217's
/// third review), so a Pause then is a check's, which may come before the start or after it.
/// `a_pause_the_moment_a_put_back_is_over_doesnt_overtake_a_start_put_off` pins that one.
#[test]
fn a_pause_while_a_delete_is_rolled_back_is_refused_with_files_busy() {
    use Step::*;
    let steps = [
        Add { pack: None, paused: false },
        Add { pack: Some(0), paused: true },
        HoldTrash,
        Resume(1),
        DeleteFile { pack: 0, file: 0 },
        Delete(1),
        Undo,
        Pause(1),
        ReleaseTrash,
    ];
    replay_with(&steps, |n, sut| {
        if n == steps.len() - 1 {
            sut.rt.block_on(sut.engine().inspect(|actor| actor.hooks.busy_grants = 3));
        }
    });
}

/// Found by a 256-case run for #438. #468: a Resume and a Move to Trash while an aborted Delete is
/// rolled back are refused; once it's back they run as asked: the Resume grants the files, making
/// the one deleted by hand, before the Move to Trash of them all takes it too (#374).
#[test]
fn a_resume_and_a_move_to_trash_while_a_delete_is_rolled_back_are_refused() {
    use Step::*;
    replay(&[
        Add { pack: None, paused: false },
        DeleteFile { pack: 1, file: 0 },
        Add { pack: Some(1), paused: true },
        Burst(vec![HoldTrash, Delete(1)]),
        Undo,
        Resume(1),
        TrashFiles { id: 1, files: vec![0, 1, 2] },
        ReleaseTrash,
        Resume(1),
        TrashFiles { id: 1, files: vec![0, 1, 2] },
    ]);
}

/// #466's review: a file made as it was let run, deleted by hand, is Missing files; the drive gone
/// and back, it still is, rather than checked and made again (#464).
#[test]
fn a_file_missing_as_the_drive_went_is_still_missing_once_its_back() {
    replay(&[
        Step::Add { pack: None, paused: false },
        Step::Add { pack: Some(0), paused: false },
        Step::DeleteFile { pack: 0, file: 0 },
        Step::DestinationGone { pack: 0 },
        Step::DestinationBack { pack: 0 },
    ]);
}

/// #477, found by a 256-case run: the model was wrong. A file put back by hand isn't the one librqbit
/// opened, so a Move to Trash of another, setting it Off as a priority does, has the running torrent
/// checked again as its files are granted: the check finds the file put back whole.
#[test]
fn a_move_to_trash_checks_a_running_torrent_with_a_file_put_back_by_hand() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        Add { pack: None, paused: false },
        Selection { delete: true, ids: vec![0, 1] },
        Add { pack: Some(1), paused: false },
        PutBack { pack: 1, file: 2 },
        TrashFiles { id: 2, files: vec![1] },
    ]);
}

/// Found by a 256-case run (gate PR 6, #511): the model was wrong. An Unchecked torrent isn't added to
/// librqbit at a start, so a file at its path that isn't the one noted doesn't have it checked then:
/// nothing is known of what it has, and once its destination goes it shows none, as on master.
#[test]
fn an_unchecked_torrent_whose_destination_goes_after_a_restart_shows_nothing_had() {
    use Step::*;
    replay(&[
        DestinationGone { pack: 0 },
        HoldChecks,
        DestinationBack { pack: 0 },
        Add { pack: Some(0), paused: false },
        CancelCheck(0),
        ReleaseChecks,
        Restart,
        DestinationGone { pack: 0 },
    ]);
}

/// #689, found by master's long runs: the model was wrong. Nothing is known of what an Unchecked torrent
/// has: its record keeps none of it (`had`), so after a restart it has none, and a Move, which doesn't
/// check it, learns none (the last case: its check was held from the add). Once its destination goes,
/// it shows what it has: what librqbit last said of it this run, before its check, or none.
#[test]
fn an_unchecked_torrent_restarted_or_moved_shows_nothing_had_once_away() {
    use Step::*;
    let cancelled = || Burst(vec![HoldChecks, Check(0), CancelCheck(0), ReleaseChecks]);
    let add = Add { pack: Some(1), paused: false };
    let gone = DestinationGone { pack: 1 };
    replay(&[add.clone(), Burst(vec![HoldChecks, Check(0), CancelCheck(0), ReleaseChecks, Move(0)]), Restart, gone.clone()]);
    replay(&[add.clone(), cancelled(), Restart, gone.clone()]);
    replay(&[add, cancelled(), Move(0), Move(0), gone]);
}

/// ADR 0015, rule 2, one scenario each: what a Check makes of a file put at its path, by what it holds. The
/// files are two pieces (the tests' pieces are one block, so a piece of other bytes is every block of it).
mod three_kinds {
    use super::*;
    use Step::*;

    /// Piece 0 the torrent's, piece 1 zeros: a download put back half done is its own, noted, and counted by
    /// the piece it has (it downloads the rest as peers come).
    #[test]
    fn a_half_file_put_back_is_the_torrents() {
        replay(&[Add { pack: Some(0), paused: false }, Put { pack: 0, file: 0, what: OnDisk::Half }, Check(0)]);
    }

    /// A noted file edited in place (the same file, so its note still names it) is the person's now: Files
    /// don't match, and nothing is written into it.
    #[test]
    fn a_noted_file_edited_in_place_doesnt_match() {
        replay(&[Add { pack: Some(0), paused: false }, Edit { pack: 0, file: 0 }, Check(0)]);
    }

    /// A blank file of zeros with no note (Z1): Files don't match, though no piece of it is other bytes.
    #[test]
    fn a_blank_file_of_zeros_with_no_note_doesnt_match() {
        replay(&[Add { pack: Some(0), paused: false }, Put { pack: 0, file: 0, what: OnDisk::Zeros }, Check(0)]);
    }

    /// An empty file is no one's yet: the torrent's to download into. Put where the torrent had nothing and
    /// noted nothing: one put where it had the file whole is a file that went, Missing files (the size
    /// check's), which the generator leaves out.
    #[test]
    fn an_empty_file_is_downloaded_into() {
        replay(&[Put { pack: 0, file: 0, what: OnDisk::Empty }, Add { pack: Some(0), paused: false }, Check(0)]);
    }

    /// A matching piece beside other bytes: Files don't match, and nothing is written into it.
    #[test]
    fn a_matching_piece_beside_other_bytes_doesnt_match() {
        replay(&[Add { pack: Some(0), paused: false }, Put { pack: 0, file: 0, what: OnDisk::Junk }, Check(0)]);
    }

    /// The same files, first put where none was noted (the torrent is added over them, Resume checks it).
    #[test]
    fn each_kind_put_before_a_torrent_is_added() {
        for what in [OnDisk::Half, OnDisk::Zeros, OnDisk::Empty, OnDisk::Junk] {
            replay(&[Put { pack: 1, file: 2, what }, Add { pack: Some(1), paused: false }]);
        }
    }
}

/// Found by a 256-case run (#374, gate PR 6): a Delete queued behind an undo of a Delete, as the undo's
/// check of the torrent runs. Its last check had found the person's file at a.bin's path not its own:
/// the Delete leaves it, as the record says, though the check under way doesn't say so yet.
#[test]
fn a_delete_behind_an_undo_leaves_the_file_the_last_check_found_not_its_own() {
    use Step::*;
    replay(&[HoldTrash, Overwrite { pack: 0, file: 0 }, Add { pack: Some(0), paused: false }, Delete(0), Undo, Delete(0), ReleaseTrash]);
}

/// Found by a 256-case run (#374, gate PR 6): a file replaced by hand, its check cancelled, a restart,
/// then a Delete. Unchecked, the torrent isn't checked at the start, so nothing says the file isn't its
/// own: the Delete takes it to the Trash with the rest (#374's decision), where its bytes survive.
#[test]
fn a_file_replaced_by_hand_goes_with_a_delete_of_its_unchecked_torrent() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: true },
        Overwrite { pack: 0, file: 0 },
        HoldChecks,
        Resume(0),
        Refuse(Some((0, Some(0)))),
        CancelCheck(0),
        ReleaseChecks,
        Restart,
        Delete(0),
    ]);
}

/// Found by a 256-case run (#374, gate PR 6): a file Phantom made, moved to the Trash and put back by
/// its undo, is noted again as the file it was: the undo's check takes it for the torrent's, though
/// nothing of it was downloaded yet, and it runs on.
#[test]
fn a_file_phantom_made_put_back_by_the_undo_of_its_move_to_trash_is_its_own_again() {
    use Step::*;
    replay(&[DeleteFile { pack: 0, file: 0 }, Add { pack: Some(0), paused: false }, TrashFiles { id: 0, files: vec![0] }, Undo]);
}

/// Found by a 256-case run (#374, gate PR 6): a file overwritten by hand, then its torrent's Delete
/// held and undone. Added back, the file isn't the one noted, so it's checked in full, which finds
/// none of it: its files don't match, and nothing writes into it.
#[test]
fn a_file_overwritten_before_an_undone_delete_doesnt_match_once_its_torrent_is_back() {
    use Step::*;
    replay(&[
        Add { pack: None, paused: false },
        HoldTrash,
        Add { pack: Some(1), paused: false },
        ReleaseTrash,
        Overwrite { pack: 1, file: 0 },
        HoldTrash,
        Delete(1),
        Undo,
        ReleaseTrash,
    ]);
}

/// Found by a 256-case run for gate PR 6, when a Resume waited behind an aborted Delete's rollback
/// and was shown done, Checking. Since #468 nothing waits behind a put-back: the Resume of a torrent
/// whose files don't match is refused while it's being put back, and once the trash's gate opens it's
/// still Files don't match.
#[test]
fn a_resume_while_a_torrent_whose_files_dont_match_is_put_back_is_refused() {
    use Step::*;
    replay(&[Overwrite { pack: 0, file: 0 }, Add { pack: Some(0), paused: false }, HoldTrash, Delete(0), Undo, Resume(0), ReleaseTrash]);
}

/// Found by a Linux suite run for gate PR 6: a check reads a file set Off too, so one put back by hand
/// while it's Off, read whole by a check, is noted the torrent's, and set Normal again it's written,
/// as it is with no check between (the grant then finds it isn't the one read, and checks it).
#[test]
fn a_file_put_back_while_off_and_checked_is_the_torrents_once_set_normal() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        SetPriority { id: 0, file: 2, priority: Priority::Off },
        PutBack { pack: 1, file: 2 },
        Check(0),
        SetPriority { id: 0, file: 2, priority: Priority::Normal },
    ]);
}

/// Found by a 256-case run for gate PR 6: the model was wrong. A file Phantom made, which a Delete then
/// took to the Trash, comes back as the same file when a stop lets the aborted Delete's rollback finish:
/// still noted Made, it's the torrent's, and a Check downloads into it.
#[test]
fn a_made_file_put_back_by_a_rollback_a_stop_finishes_is_still_the_torrents() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        DeleteFile { pack: 1, file: 0 },
        HoldTrash,
        Resume(0),
        Delete(0),
        Undo,
        Restart,
        Check(0),
    ]);
}

/// Found by a 256-case run for gate PR 6: the model was wrong. A file not the torrent's, set Off as
/// what waited behind an undone Delete runs, no longer stops it, so a Resume then checks nothing; the
/// next Delete still leaves the person's file where it is, as the last check found it not its own.
#[test]
fn a_file_not_its_own_set_off_stops_it_no_more_and_a_delete_still_leaves_it() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Overwrite { pack: 0, file: 0 },
        Burst(vec![HoldTrash, Delete(0)]),
        Burst(vec![Undo, Pause(0), SetPriority { id: 0, file: 0, priority: Priority::Off }]),
        Resume(0),
        ReleaseTrash,
        Burst(vec![HoldTrash, Delete(0)]),
    ]);
}

/// A file not its own, set Off while the check that reads it is under way: that check finds it not its
/// own, so a Delete leaves it, as when the Off comes once the check ended. Pins the race behind a
/// flake of `a_file_not_its_own_set_off_stops_it_no_more_and_a_delete_still_leaves_it`.
#[test]
fn a_file_set_off_during_the_check_that_finds_it_not_its_own_is_left_by_a_delete() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Overwrite { pack: 0, file: 0 },
        HoldChecks,
        Check(0),
        SetPriority { id: 0, file: 0, priority: Priority::Off },
        ReleaseChecks,
        Delete(0),
    ]);
}

/// The person's file put where one went missing as the torrent runs: a check reads it, and the gate
/// judges it as after a restart, Files don't match. Before ADR 0014's step 4 the in-run check of a file
/// put back kept it Missing files.
#[test]
fn a_file_put_where_one_went_missing_as_it_runs_doesnt_match() {
    use Step::*;
    replay(&[Add { pack: Some(0), paused: false }, DeleteFile { pack: 0, file: 0 }, Overwrite { pack: 0, file: 0 }]);
    replay(&[Add { pack: Some(0), paused: false }, DeleteFile { pack: 0, file: 0 }, Overwrite { pack: 0, file: 0 }, Restart]);
}

/// As above, with the file missing first, then the person's at its path, which the check reads. Set
/// Off, it isn't missing, and the Delete leaves it all the same: the check judged it as any file, Off
/// or not.
#[test]
fn a_file_set_off_while_missing_during_the_check_that_finds_it_not_its_own_is_left_by_a_delete() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        DeleteFile { pack: 0, file: 0 },
        HoldChecks,
        Overwrite { pack: 0, file: 0 },
        Check(0),
        SetPriority { id: 0, file: 0, priority: Priority::Off },
        ReleaseChecks,
        Delete(0),
    ]);
}

/// #607: a file the torrent gets, missing (seen while the person's copy was written), then the
/// person's bytes at its path. The check that reads them finds it not its own: Files don't match, and
/// a Delete leaves the person's file. The engine's check judged no missing file it gets, and its Delete
/// took the folder whole.
#[test]
fn a_missing_file_the_check_finds_not_its_own_is_left_by_a_delete() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        DeleteFile { pack: 0, file: 0 },
        HoldChecks,
        Overwrite { pack: 0, file: 0 },
        Check(0),
        ReleaseChecks,
        Delete(0),
    ]);
}

/// Found by a default run of this round (gate PR 6, present before it): the model was wrong. A file
/// Moved to Trash, downloaded anew as it's set Normal, then the person's copy put at its path by hand:
/// the undo is refused, as the file there isn't the one Phantom made (ADR 0014), and the model let it.
#[test]
fn an_undo_of_a_move_to_trash_over_a_file_put_by_hand_where_one_was_downloaded_anew_is_refused() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        TrashFiles { id: 0, files: vec![1] },
        SetPriority { id: 0, file: 1, priority: Priority::Normal },
        PutBack { pack: 1, file: 1 },
        Undo,
    ]);
}

/// Found by a default run (gate PR 6, present before it): the model was wrong. A Delete that moves
/// nothing (the trash refuses the folder) leaves its torrent as it was, but stopped for the Delete
/// and started again: its grant finds the file replaced by hand isn't the one its check read, and
/// it's checked again (#374, #438), Files don't match. The model let it seed.
#[test]
fn a_delete_that_moves_nothing_checks_a_running_torrent_with_a_file_replaced_by_hand() {
    use Step::*;
    replay(&[
        HoldTrash,
        Add { pack: None, paused: false },
        Add { pack: Some(1), paused: false },
        Refuse(Some((1, None))),
        Overwrite { pack: 1, file: 0 },
        Delete(1),
        ReleaseTrash,
    ]);
}

/// Found by a 256-case run for ADR 0014 step 4, the model's alone (master `b46e549e` fails it too): a
/// file the add's check found not its own, set Off, then Normal again as the torrent runs, is refused
/// by the grant (no note names it): its files don't match. The model let it download.
#[test]
fn a_file_found_not_its_own_then_set_off_and_normal_again_doesnt_match() {
    use Step::*;
    replay(&[
        Overwrite { pack: 0, file: 2 },
        Add { pack: Some(0), paused: false },
        SetPriority { id: 0, file: 2, priority: Priority::Off },
        SetPriority { id: 0, file: 2, priority: Priority::Normal },
    ]);
}

/// Found by a 256-case run for ADR 0014 step 4, the model's alone (master `b46e549e` fails it too): the
/// person's file a check found not its own, deleted by hand, has the torrent let run again, and its
/// grant finds the file it has open gone from its path: checked again, which finds none of the
/// person's files, so a Delete takes its folder whole. The model kept leaving it.
#[test]
fn a_persons_file_deleted_by_hand_is_checked_again_before_a_delete() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        SetPriority { id: 0, file: 0, priority: Priority::Off },
        Overwrite { pack: 1, file: 1 },
        SetPriority { id: 0, file: 0, priority: Priority::Normal },
        DeleteFile { pack: 1, file: 1 },
        Delete(0),
    ]);
}

/// Found by a 1024-case run for ADR 0014 step 4, the model's alone (master `b46e549e` fails it too): a
/// Delete of a torrent with files not its own takes only its own, and a crash once it took them all
/// leaves nothing of what it was taking: it's done, off the list, and the person's files stay. The
/// model counted the person's files as left by it.
#[test]
fn a_crash_once_a_delete_took_all_but_the_persons_files_finishes_it() {
    use Step::*;
    replay(&[
        Overwrite { pack: 1, file: 1 },
        Add { pack: None, paused: false },
        Add { pack: Some(1), paused: true },
        Overwrite { pack: 1, file: 0 },
        Undo,
        Burst(vec![HoldTrash, Delete(1)]),
        Undo,
        ReleaseTrash,
        Burst(vec![HoldTrash, Delete(1)]),
        Kill,
    ]);
}

/// Found by a 256-case run for ADR 0014 step 4 (master `57bb2850` fails it too): a file the add's check
/// found not its own, another deleted by hand, then the destination goes and comes back. The file not
/// its own still isn't while it's there (#374): its files don't match. The engine forgot it as the
/// destination went, and said Missing files.
#[test]
fn a_file_not_its_own_still_isnt_once_its_destination_is_back_with_another_missing() {
    use Step::*;
    replay(&[
        Overwrite { pack: 0, file: 0 },
        Add { pack: Some(0), paused: true },
        DeleteFile { pack: 0, file: 1 },
        DestinationGone { pack: 0 },
        DestinationBack { pack: 0 },
    ]);
}

/// #620: a file overwritten by hand as its torrent runs, a Delete aborted by Undo, then the file set Off
/// and Normal again: the grant finds the file at its path isn't the one the check read (no note names
/// it), and its files don't match (gate PR 6, default deny). The model let it download.
#[test]
fn a_file_overwritten_then_a_delete_undone_then_set_off_and_normal_doesnt_match() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: true },
        Resume(0),
        Overwrite { pack: 1, file: 2 },
        Burst(vec![HoldTrash, Delete(0)]),
        Undo,
        ReleaseTrash,
        SetPriority { id: 0, file: 2, priority: Priority::Off },
        SetPriority { id: 0, file: 2, priority: Priority::Normal },
    ]);
}

/// #642, found by Long runs on master: a file put back by hand (another than the one librqbit has
/// open), then a Delete the trash refuses that file of, and the same Delete again. The second moves
/// nothing, and the torrent, partly deleted, stays as it was: it isn't started and checked, as one
/// that a Delete left whole is.
#[test]
fn a_delete_again_that_moves_nothing_leaves_a_partly_deleted_torrent_unchecked() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        WriteMine { pack: 1 },
        PutBack { pack: 1, file: 2 },
        Refuse(Some((1, Some(2)))),
        Delete(0),
        Delete(0),
    ]);
}

/// #640, found by #610's Long runs, failing on master: a torrent added over the person's file, that
/// file deleted by hand, a restart, then a Delete into a held trash and a Cancel check. The engine and
/// the model disagreed on what the Delete took; with #372's crash record out, the start judges the
/// files afresh and they agree.
#[test]
fn a_delete_after_a_restart_of_a_torrent_added_over_a_persons_file_since_deleted() {
    use Step::*;
    replay(&[
        Add { pack: None, paused: false },
        Overwrite { pack: 1, file: 0 },
        Add { pack: Some(1), paused: false },
        DeleteFile { pack: 1, file: 0 },
        Restart,
        Burst(vec![HoldTrash, Delete(1)]),
        CancelCheck(1),
    ]);
}

/// #645, found by #644's Long runs, failing on master: a torrent whose check was cancelled, partly
/// deleted, then its destination gone. It stays unchecked while away (`DeleteFailed { unchecked }`):
/// nothing is known of its files until a check.
#[test]
fn a_torrent_unchecked_and_partly_deleted_stays_unchecked_once_its_destination_goes() {
    replay(&[
        Step::HoldChecks,
        Step::Add { pack: Some(1), paused: false },
        Step::WriteMine { pack: 1 },
        Step::CancelCheck(0),
        Step::Refuse(Some((1, Some(0)))),
        Step::Delete(0),
        Step::DestinationGone { pack: 1 },
    ]);
}

/// #646, found by #644's Long runs, failing on master: a torrent whose file isn't its own, the own
/// file put back by hand, then another set Off and deleted by hand. Its files don't match till a
/// check, so it's out of librqbit and nothing is let go of: the put-back file isn't checked, and it
/// stays Files don't match.
#[test]
fn an_off_file_deleted_while_files_dont_match_isnt_let_go_of() {
    replay(&[
        Step::Overwrite { pack: 1, file: 0 },
        Step::Add { pack: Some(1), paused: false },
        Step::PutBack { pack: 1, file: 0 },
        Step::SetPriority { id: 0, file: 1, priority: Priority::Off },
        Step::DeleteFile { pack: 1, file: 1 },
    ]);
}

/// #623's Long runs: two files missing, the person's put where one was, then a crash. Nothing records
/// which files were missing (ADR 0014); the start finds the other still gone (Missing files) and
/// doesn't check it, and what was had of the person's file isn't shown till a check reads it. The
/// engine counted it from what it had before it went.
#[test]
fn a_file_put_where_one_went_missing_before_a_crash_isnt_counted_till_its_checked() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        DeleteFile { pack: 0, file: 0 },
        DeleteFile { pack: 0, file: 1 },
        Burst(vec![Overwrite { pack: 0, file: 0 }, Kill]),
    ]);
}

/// #663, found by 256-case runs: a torrent missing a file after a crash or a restart is out of
/// librqbit, and a file of it replaced by hand at its path, overwritten or put back, before the
/// restart or after, isn't the one noted: none of what was had of it is counted till a check reads
/// it (the engine's `Torrent::replaced`).
#[test]
fn a_file_replaced_by_hand_while_out_of_librqbit_isnt_counted_till_its_checked() {
    use Step::*;
    let start = || [Add { pack: Some(0), paused: false }, DeleteFile { pack: 0, file: 0 }];
    for end in [Kill, Restart] {
        for write in [Overwrite { pack: 0, file: 1 }, PutBack { pack: 0, file: 1 }] {
            replay(&start().into_iter().chain([end.clone(), write]).collect::<Vec<_>>());
        }
    }
    replay(&start().into_iter().chain([PutBack { pack: 0, file: 1 }, Kill]).collect::<Vec<_>>());
    // Ready again as its missing file is set Off: added to librqbit, checked in full for the one put
    // back (#393), which it finds whole.
    let off = SetPriority { id: 0, file: 0, priority: Priority::Off };
    replay(&start().into_iter().chain([Kill, PutBack { pack: 0, file: 1 }, off]).collect::<Vec<_>>());
}

/// #690, found by PR #650's Linux tests: a file replaced by hand around a crash, then the torrent's
/// destination goes. What was had of the file still isn't counted, as no check read it (ADR 0014),
/// and once the destination is back the check reads it and counts what it finds.
#[test]
fn a_file_replaced_by_hand_stays_uncounted_while_its_destination_is_away() {
    use Step::*;
    let start = || {
        [
            Add { pack: Some(0), paused: true },
            DeleteFile { pack: 0, file: 0 },
            DeleteFile { pack: 0, file: 2 },
            Burst(vec![Overwrite { pack: 0, file: 0 }, Kill]),
            DestinationGone { pack: 0 },
        ]
    };
    replay(&start());
    replay(&start().into_iter().chain([DestinationBack { pack: 0 }]).collect::<Vec<_>>());
}

/// #693: a file put back by hand at a torrent's path, Phantom's own beside it, then a restart. The
/// restart's check finds the put-back file whole and notes all three as the torrent's, and it
/// downloads on. The model took the notes that check had just made for a file replaced by hand and
/// checked the torrent again in the same step, finding Phantom's own files not its own: Files don't
/// match. The Delete and the Add again leave the torrent with no had pieces nor older notes.
#[test]
fn a_file_put_back_by_hand_is_checked_once_at_a_restart_and_its_torrent_downloads_on() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![HoldTrash, Delete(0)]),
        ReleaseTrash,
        HoldTrash,
        Add { pack: Some(0), paused: false },
        PutBack { pack: 0, file: 0 },
        Restart,
    ]);
}

/// #694, found by PR #651's long runs: a file put back by hand as its torrent runs isn't the one
/// noted, and once its destination goes the torrent is out of librqbit, which had the old file
/// open: what was had of the file isn't counted till a check reads it (ADR 0014, the engine's
/// `Torrent::replaced`), as for one replaced while it was out (#663, #690).
#[test]
fn a_file_put_back_by_hand_isnt_counted_once_its_destination_is_gone() {
    use Step::*;
    replay(&[Add { pack: Some(0), paused: false }, PutBack { pack: 0, file: 0 }, DestinationGone { pack: 0 }]);
}

/// #699: a file set Off that librqbit has open with none of it had (a check added the torrent again),
/// deleted by hand, then set Normal while checks are held. It isn't at its path, so it's downloaded
/// from nothing: librqbit's handle of it is let go of (#402), and it's made as it's let run, with no
/// check. The model kept the old handle open, so its grant took the file for one gone and checked.
#[test]
fn an_off_file_open_with_none_had_deleted_by_hand_and_set_normal_is_downloaded_without_a_check() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Delete(0),
        Add { pack: Some(0), paused: false },
        SetPriority { id: 1, file: 0, priority: Priority::Off },
        Check(1),
        DeleteFile { pack: 0, file: 0 },
        HoldChecks,
        SetPriority { id: 1, file: 0, priority: Priority::Normal },
    ]);
}

/// #701, found by PR #696's long runs: a running torrent with a file put back by hand and another
/// deleted, then two crashes. At the first start it's Missing files, so neither checked nor added to
/// librqbit, and the missing file keeps its note: at the second start it's Missing files again. The
/// model dropped that note, so it found nothing missing and downloaded the file anew.
#[test]
fn a_missing_file_keeps_its_note_through_a_start_that_doesnt_add_its_torrent() {
    use Step::*;
    replay(&[Add { pack: Some(1), paused: false }, PutBack { pack: 1, file: 0 }, DeleteFile { pack: 1, file: 2 }, Kill, Kill]);
}

/// #702, found by #697's Long runs, failing on master: a Delete going file by file (the person's a.bin
/// was at its path as the torrent was added) cut short by a crash, then a.bin deleted by hand, and
/// Delete again. Its last files go and leave the folder empty: nothing of the person's is in it, so it
/// goes, as a Delete leaves no empty folder. The model kept it.
#[test]
fn a_delete_again_once_the_persons_file_is_deleted_by_hand_leaves_no_empty_folder() {
    use Step::*;
    replay(&[
        Overwrite { pack: 1, file: 0 },
        Add { pack: Some(1), paused: false },
        Burst(vec![HoldTrash, Delete(0)]),
        Kill,
        DeleteFile { pack: 1, file: 0 },
        Delete(0),
    ]);
}

/// #652, found by #651's Long runs, failing on master: the person's b.bin at its path as the torrent is
/// added, set Off and deleted by hand, then a Delete. The torrent's own files go one by one and leave
/// the folder empty, so it goes. The model kept it.
#[test]
fn a_delete_of_files_not_matching_once_the_persons_file_is_deleted_by_hand_leaves_no_empty_folder() {
    use Step::*;
    replay(&[
        Overwrite { pack: 1, file: 1 },
        Add { pack: Some(1), paused: false },
        SetPriority { id: 0, file: 1, priority: Priority::Off },
        DeleteFile { pack: 1, file: 1 },
        Delete(0),
    ]);
}

/// #707, found by PR #705's long runs: a file put back by hand as its torrent runs isn't counted once
/// its destination is gone (#694), and deleted by hand while away it still isn't: nothing reads it
/// till the destination is back (the engine's `Torrent::replaced` is kept while it's out of reach,
/// #690), and what was had of it stays unknown till a check reads it (ADR 0014).
#[test]
fn a_file_put_back_by_hand_and_deleted_while_its_destination_is_gone_isnt_counted() {
    use Step::*;
    let start = || {
        [Add { pack: Some(1), paused: false }, PutBack { pack: 1, file: 2 }, DestinationGone { pack: 1 }, DeleteFile { pack: 1, file: 2 }]
    };
    replay(&start());
    replay(&start().into_iter().chain([DestinationBack { pack: 1 }]).collect::<Vec<_>>());
}

/// #706, found by PR #700's long runs: a file deleted by hand, a crash, another put back by hand while
/// the torrent is out of librqbit, then its Delete held at the Trash and undone. While the undo waits,
/// the torrent is listed again as it was: the file put back still isn't counted, as no check has read
/// it (the engine's `Torrent::replaced`). The model took the file as gone from its path (it's in the
/// Trash meanwhile), so it no longer called it replaced and counted it.
#[test]
fn a_file_replaced_by_hand_stays_uncounted_while_its_torrents_undone_delete_waits() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        DeleteFile { pack: 1, file: 1 },
        Kill,
        PutBack { pack: 1, file: 0 },
        Burst(vec![HoldTrash, Delete(0)]),
        Undo,
    ]);
}

/// #648 (master's Long runs on #619's merge): with checks held, an Off file of a torrent whose files
/// don't match deleted by hand. The engine lets go of an Off file gone only when Ready, so it stays
/// Files don't match; the model let go of it and re-added it, checking (held). Fails on `58ac88ae` and
/// `63224cc7`; #646's model fix (#623) covers it.
#[test]
fn an_off_file_deleted_with_checks_held_while_files_dont_match_isnt_let_go_of() {
    use Step::*;
    replay(&[
        Overwrite { pack: 1, file: 0 },
        Add { pack: Some(1), paused: false },
        HoldChecks,
        SetPriority { id: 0, file: 2, priority: Priority::Off },
        DeleteFile { pack: 1, file: 2 },
    ]);
}

/// #649's generated run, from #623's fix: a file put back by hand (the torrent's own bytes, another
/// file) while another is missing, then a crash. The start doesn't check it (Missing files), and
/// nothing has read the file put back: it isn't counted till a check does, whatever it holds.
#[test]
fn a_file_put_back_before_a_crash_isnt_counted_till_its_checked() {
    use Step::*;
    replay(&[Add { pack: Some(0), paused: false }, DeleteFile { pack: 0, file: 1 }, PutBack { pack: 0, file: 0 }, Kill]);
}

/// #720: a file set Normal again that isn't at its path, nothing open of it, as another file was
/// replaced by hand while the torrent seeds. Its grant goes file by file (`Slots::grant`): it makes
/// the one set Normal, empty, at its path, then finds the replaced file isn't the one its check read,
/// and the torrent is checked again (held here). The model checked without making it.
#[test]
fn a_file_set_normal_again_is_made_by_the_grant_that_finds_another_replaced() {
    use Step::*;
    // Moved to the Trash, then set Normal again.
    replay(&[
        Add { pack: Some(1), paused: false },
        TrashFiles { id: 0, files: vec![0] },
        PutBack { pack: 1, file: 1 },
        HoldChecks,
        SetPriority { id: 0, file: 0, priority: Priority::Normal },
    ]);
    // Set Off and deleted by hand, then Normal again: made though the replaced file comes first.
    replay(&[
        Add { pack: Some(0), paused: false },
        HoldChecks,
        SetPriority { id: 0, file: 2, priority: Priority::Off },
        DeleteFile { pack: 0, file: 2 },
        PutBack { pack: 0, file: 0 },
        SetPriority { id: 0, file: 2, priority: Priority::Normal },
    ]);
}

/// #720, as a stopped torrent is resumed: the grant of its start makes the file set Normal again
/// while it was paused before it finds the replaced one.
#[test]
fn a_file_set_normal_again_while_paused_is_made_by_the_grant_that_finds_another_replaced() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        TrashFiles { id: 0, files: vec![0] },
        Pause(0),
        SetPriority { id: 0, file: 0, priority: Priority::Normal },
        PutBack { pack: 1, file: 1 },
        HoldChecks,
        Resume(0),
    ]);
}

/// #638, found by master's long run: a torrent missing a file, restarted, then moved. The Move went on
/// without the file, and what the engine and the model counted had then differed. A Move is refused
/// while files are missing now (ADR 0014): nothing moves, and nothing is counted anew.
#[test]
fn a_move_after_a_restart_while_a_file_is_missing_is_refused() {
    use Step::*;
    replay(&[Add { pack: None, paused: false }, Add { pack: Some(1), paused: false }, DeleteFile { pack: 1, file: 0 }, Restart, Move(1)]);
}

/// #773 causes 1 and 2, every case with a Cancel check whose steps the issue lists: the engine
/// counted what was had of a file, or made it again, after a Check cancelled to Unchecked, when the
/// model said Missing files. Rule 5 puts back what the person's Check came from, so both agree.
#[test]
fn the_cancelled_check_cases_of_773_put_back_what_was_before() {
    use Step::*;
    let cancelled = |pack: usize, file: Option<usize>, id: TorrentId| {
        let gone = file.map(|file| DeleteFile { pack, file });
        Burst(gone.into_iter().chain([HoldChecks, Check(id), CancelCheck(id), ReleaseChecks, Move(id)]).collect())
    };
    let cases: [(&str, Vec<Step>); 8] = [
        (
            "976b260f",
            vec![
                Add { pack: Some(0), paused: true },
                cancelled(0, Some(0), 0),
                Burst(vec![HoldTrash, Delete(0)]),
                Undo,
                ReleaseTrash,
                DestinationGone { pack: 0 },
            ],
        ),
        (
            "7b0ea183",
            vec![
                Add { pack: Some(1), paused: false },
                cancelled(1, Some(0), 0),
                Burst(vec![HoldTrash, Delete(0)]),
                Undo,
                ReleaseTrash,
                DestinationGone { pack: 1 },
            ],
        ),
        (
            "8e32d9d2",
            vec![
                Add { pack: Some(1), paused: true },
                cancelled(1, Some(0), 0),
                HoldChecks,
                Burst(vec![HoldTrash, Delete(0)]),
                ReleaseChecks,
                Undo,
                ReleaseTrash,
                DestinationGone { pack: 1 },
            ],
        ),
        (
            "dcd5272b",
            vec![
                Add { pack: Some(1), paused: true },
                cancelled(1, Some(0), 0),
                Add { pack: None, paused: false },
                Selection { delete: false, ids: vec![0, 1] },
                Undo,
                DestinationGone { pack: 1 },
            ],
        ),
        ("288cda70", vec![Add { pack: Some(0), paused: false }, cancelled(0, Some(0), 0), Delete(0), Undo, DestinationGone { pack: 0 }]),
        (
            "d4effe44",
            vec![
                Add { pack: Some(0), paused: false },
                Burst(vec![
                    DeleteFile { pack: 0, file: 0 },
                    DeleteFile { pack: 0, file: 1 },
                    PutBack { pack: 0, file: 1 },
                    HoldChecks,
                    Resume(0),
                    CancelCheck(0),
                    ReleaseChecks,
                    Move(0),
                ]),
                Delete(0),
                Undo,
                Kill,
            ],
        ),
        (
            "#688",
            vec![Add { pack: Some(1), paused: false }, cancelled(1, Some(0), 0), DestinationGone { pack: 1 }, DestinationBack { pack: 1 }],
        ),
        (
            "113fb020",
            vec![
                DeleteFile { pack: 1, file: 0 },
                Add { pack: Some(1), paused: false },
                HoldTrash,
                Delete(0),
                Undo,
                ReleaseTrash,
                cancelled(1, None, 0),
                Move(0),
                Check(0),
            ],
        ),
    ];
    for (seen, steps) in cases {
        eprintln!("#773 {seen}");
        replay(&steps);
    }
}

/// #633's review: a Check of a torrent missing a file, cancelled, puts back Missing files (rule 5),
/// and a Move then goes file by file: the missing one stays missing at the new place (rule 7).
#[test]
fn a_move_after_a_check_cancelled_while_a_file_is_missing_is_refused() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        DeleteFile { pack: 0, file: 0 },
        HoldChecks,
        Check(0),
        CancelCheck(0),
        ReleaseChecks,
        Move(0),
    ]);
}

/// #633's Long runs: a check of a torrent missing a file, cancelled, then a restart. Unchecked stays
/// Unchecked across it, whatever files went: the engine keeps it so, and only a check says what's
/// there. The model made it Missing files at the start, as it did when a cancelled check left the
/// files that were returning missing (gone with ADR 0014 step 4's in-run part, #649). Its shrunk steps.
#[test]
fn an_unchecked_torrent_missing_a_file_stays_unchecked_across_a_restart() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![HoldTrash, Delete(0)]),
        Undo,
        ReleaseTrash,
        Burst(vec![DeleteFile { pack: 0, file: 0 }, HoldChecks, Check(0), CancelCheck(0), ReleaseChecks, Move(0)]),
        Restart,
    ]);
}

/// #652 (#600's Long runs; on master before and after #623): a torrent whose last check found a file
/// not its own, that file moved to the Trash by hand (Move to Trash), then a selection's Delete. It
/// takes the files noted its own, file by file, which leaves the folder with nothing of the person's:
/// the trash tidies it away. The model kept the folder.
#[test]
fn a_delete_file_by_file_that_leaves_the_folder_empty_takes_it_too() {
    use Step::*;
    replay(&[
        Overwrite { pack: 1, file: 1 },
        Add { pack: Some(0), paused: false },
        Add { pack: None, paused: false },
        Pause(0),
        DeleteFile { pack: 1, file: 0 },
        Add { pack: Some(1), paused: false },
        TrashFiles { id: 2, files: vec![1] },
        Selection { delete: true, ids: vec![1, 2] },
    ]);
}

/// #718, found by master's long runs: a torrent added again over its pack, the person's file written
/// over one of its own, then its Delete held at the Trash and undone, and a restart. The stop rolls
/// the Delete back: the folder comes back from the Trash and the torrent is checked, which finds the
/// person's file not its own, and the two Phantom made (sparse, nothing downloaded) its own, their
/// notes naming them: a Delete leaves only the person's. The model's restart, in the same step as
/// that check, took the files it had just read (not noted yet) for files no note names, the person's.
#[test]
fn an_undone_delete_rolled_back_at_a_restart_leaves_only_the_persons_file() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        Add { pack: Some(0), paused: false },
        Selection { delete: true, ids: vec![0, 1] },
        Add { pack: Some(1), paused: true },
        Add { pack: Some(0), paused: false },
        HoldTrash,
        Overwrite { pack: 0, file: 0 },
        Delete(3),
        Undo,
        Restart,
    ]);
}

/// #773 (`cc a0a71e39…`): a copy of the torrent's file written back by hand (no note names it, so it's
/// the person's), then the torrent's Delete held at the Trash, undone, and a restart. The stop rolls the
/// Delete back and its check runs within the stop: whether it noted the copy as the torrent's depended on
/// whether the actor saw the check end before the stop did. A check that ends while Phantom stops notes
/// nothing (rule 10): the copy stays the person's, and a Delete leaves it.
#[test]
fn an_undone_deletes_check_during_a_restart_leaves_an_unnoted_file_the_persons() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: true },
        TrashFiles { id: 1, files: vec![0, 2] },
        Burst(vec![DeleteFile { pack: 1, file: 0 }, Move(0)]),
        PutBack { pack: 1, file: 1 },
        Burst(vec![HoldTrash, Delete(0)]),
        Undo,
        Restart,
    ]);
}

/// #716: a file replaced by hand (overwritten, or put back once its destination is back), its torrent
/// taken out of librqbit as its destination went. Back with a file missing, it's Missing files and
/// stays out till it's checked: what was had of the file replaced isn't shown till a check reads it
/// (ADR 0014, the engine's `Torrent::replaced`). The model counted it once the destination was back.
#[test]
fn a_file_replaced_by_hand_isnt_counted_while_its_torrent_is_out_of_librqbit_once_its_destination_is_back() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        Overwrite { pack: 1, file: 1 },
        DeleteFile { pack: 1, file: 0 },
        DestinationGone { pack: 1 },
        DestinationBack { pack: 1 },
    ]);
    replay(&[
        Add { pack: Some(1), paused: false },
        DestinationGone { pack: 1 },
        DeleteFile { pack: 1, file: 1 },
        DestinationBack { pack: 1 },
        PutBack { pack: 1, file: 0 },
    ]);
}

/// #716's deep-hunt case: a file put back by hand, set Off, a restart, then set Normal again. No
/// check read it since (the start resumes with the pieces saved), so the grant finds it isn't the
/// file noted: Files don't match, and a file not its own shows none had (the engine's
/// `mark_mismatched`). The model counted what librqbit had of it.
#[test]
fn a_file_put_back_by_hand_shows_none_had_once_it_doesnt_match() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        PutBack { pack: 0, file: 0 },
        SetPriority { id: 0, file: 0, priority: Priority::Off },
        Restart,
        SetPriority { id: 0, file: 0, priority: Priority::Normal },
    ]);
}

/// #765: the same with the pieces file written again in place, with the same bits, as librqbit makes
/// the torrent's storage at each add that resumes it: the flusher of the session stopped before, late.
/// That's no check: librqbit read only a few of the pieces saved. The engine follows the model as
/// above. (The person's own bytes there instead: `tests/late_save.rs`, which the model can't restart.)
#[test]
fn a_file_put_back_by_hand_shows_none_had_once_it_doesnt_match_its_pieces_saved_late() {
    use Step::*;
    replay_with(
        &[
            Add { pack: Some(0), paused: false },
            PutBack { pack: 0, file: 0 },
            SetPriority { id: 0, file: 0, priority: Priority::Off },
            Restart,
            SetPriority { id: 0, file: 0, priority: Priority::Normal },
        ],
        |n, sut| sut.late_saves.store(n >= 3, std::sync::atomic::Ordering::SeqCst),
    );
}

/// #734, found by #729's Long runs: a paused torrent, its check cancelled, a file put back by hand and
/// then deleted, then the destination goes (running, the file put back is checked at once: #1157). The last look that reached the file found it
/// gone, not replaced (the engine's `Torrent::replaced`, kept while away, #690), so it's counted as
/// a deleted file of an Unchecked torrent is. The model took any file whose note differs as
/// replaced while away, though it was gone before it went.
#[test]
fn a_file_put_back_by_hand_and_deleted_before_its_destination_goes_isnt_replaced_while_away() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: true },
        HoldChecks,
        Check(0),
        CancelCheck(0),
        PutBack { pack: 1, file: 0 },
        DeleteFile { pack: 1, file: 0 },
        DestinationGone { pack: 1 },
    ]);
}

/// #740, found by a 256-case run: a file deleted by hand and put back, then the destination goes.
/// The check that judged the file put back noted it: it's counted while the destination is away,
/// whether or not a size check looked at it again before it went.
#[test]
fn a_file_deleted_and_put_back_by_hand_then_the_destination_goes() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        DeleteFile { pack: 0, file: 2 },
        PutBack { pack: 0, file: 2 },
        DestinationGone { pack: 0 },
    ]);
}

/// #725, found by the deep hunt: the person overwrites a.bin (its files don't match), Move to Trash
/// takes b.bin and c.bin, then the person deletes a.bin by hand and Phantom makes it again. Setting
/// them Off checks the torrent again (a.bin isn't the file it read), and the Trash closes them while
/// that check reads: whether it read them first decides whether the let-go adds it back. Added back,
/// it has no a.bin open, makes it, and runs no check: `theirs` still names a.bin. Not added back, it
/// has the person's a.bin open, the grant finds it gone, and the check that follows ends with none
/// not its own. Either way a Delete takes Phantom's a.bin, noted: the model said it left it.
#[test]
fn a_persons_overwritten_file_deleted_by_hand_after_a_move_to_trash_is_made_again_and_a_delete_takes_it() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Overwrite { pack: 0, file: 0 },
        TrashFiles { id: 0, files: vec![1, 2] },
        DeleteFile { pack: 0, file: 0 },
    ]);
}

/// #755, found by a 256-case run: a file moved to the Trash, set Normal again (a new copy made at its
/// path) then Off, then ⌘Z. The new copy is still Phantom's, its note says so (ADR 0014), Off or not:
/// it goes to the Trash and the old one comes back.
#[test]
fn the_undo_of_a_move_to_trash_over_a_new_download_set_off_again() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        TrashFiles { id: 0, files: vec![2] },
        SetPriority { id: 0, file: 2, priority: Priority::Normal },
        SetPriority { id: 0, file: 2, priority: Priority::Off },
        Undo,
    ]);
}

/// #622: a file deleted by hand, another moved to the Trash (Off, its pieces to be let go of once the
/// torrent can be taken out of librqbit, which Missing files holds back), the torrent removed, the
/// trashed file put back by hand, then ⌘Z on the Remove. Nothing saved, librqbit checks it in full,
/// which reads the file at its path whole: nothing is left to let go of. The engine let go of it all
/// the same once the check ended, as only a check it ordered ended the let-go: none had of it.
#[test]
fn an_undone_remove_checks_an_off_file_put_back_by_hand_before_its_let_go_ended() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        DeleteFile { pack: 0, file: 0 },
        TrashFiles { id: 0, files: vec![1] },
        Remove(0),
        PutBack { pack: 0, file: 1 },
        Undo,
    ]);
}

/// #622's deep-hunt case: the same with a held Delete undone instead of a Remove.
#[test]
fn an_undone_delete_checks_an_off_file_put_back_by_hand_before_its_let_go_ended() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        DeleteFile { pack: 0, file: 0 },
        TrashFiles { id: 0, files: vec![2] },
        PutBack { pack: 0, file: 2 },
        Burst(vec![HoldTrash, Delete(0)]),
        Undo,
        ReleaseTrash,
    ]);
}

/// #806, found by master's long run: a file moved to the Trash, set Normal again and put back by
/// hand, then a Delete held at the trash's gate when the service is killed. After the restart, ⌘Z
/// twice.
#[test]
fn an_undo_after_a_crash_during_a_held_delete_of_a_file_put_back_by_hand() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        TrashFiles { id: 0, files: vec![2] },
        SetPriority { id: 0, file: 2, priority: Priority::Normal },
        PutBack { pack: 0, file: 2 },
        Burst(vec![HoldTrash, Delete(0)]),
        Kill,
        Undo,
        Undo,
    ]);
}

/// #826, found by PR #822's long run: a file set Off after a Move, then a Delete held at the
/// trash's gate and undone, the service killed, and the file set Normal again. Nothing was put
/// back by hand: every file at its path is Phantom's own.
#[test]
fn an_off_file_set_normal_after_an_undone_held_delete_and_a_crash() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![Check(0), Move(0)]),
        SetPriority { id: 0, file: 1, priority: Priority::Off },
        Burst(vec![HoldTrash, Delete(0)]),
        Undo,
        Kill,
        SetPriority { id: 0, file: 1, priority: Priority::Normal },
    ]);
}

/// #724, found by the deep hunt: the person's file beside a torrent makes its Delete go file by file,
/// the trash refuses one, and the Delete stops partway; a file is put back by hand (before the Delete
/// or after it, or overwritten and the one refused: #735's Long runs), then the destination goes. No check has read the file put back, and nothing reads it
/// while it's away: what was had of it isn't shown (ADR 0014, `Torrent::replaced`, `counting::Held::Away`),
/// though librqbit still holds the partly deleted torrent, stopped (#297). The engine counted it.
#[test]
fn a_file_put_back_by_hand_isnt_counted_once_its_partly_deleted_torrents_destination_is_gone() {
    use Step::*;
    // On pack 1 too: master's Long runs on `1a689aac`.
    for pack in [0, 1] {
        replay(&[
            Add { pack: Some(pack), paused: false },
            WriteMine { pack },
            Refuse(Some((pack, Some(0)))),
            Delete(0),
            PutBack { pack, file: 0 },
            DestinationGone { pack },
        ]);
    }
    replay(&[
        Add { pack: Some(0), paused: false },
        WriteMine { pack: 0 },
        Refuse(Some((0, Some(1)))),
        PutBack { pack: 0, file: 1 },
        Delete(0),
        DestinationGone { pack: 0 },
    ]);
    replay(&[
        Add { pack: Some(1), paused: true },
        Add { pack: Some(0), paused: false },
        Overwrite { pack: 0, file: 0 },
        WriteMine { pack: 0 },
        Refuse(Some((0, Some(0)))),
        Selection { delete: true, ids: vec![0, 1] },
        DestinationGone { pack: 0 },
    ]);
}

/// #756, found by master's Long runs: a file set Off, the person's copy put back at its path by
/// hand, a Delete held at the trash's gate and undone, then the file set Normal again. The person's
/// file isn't the torrent's: its files don't match, and none of it is shown had (the engine's
/// `counting::At::NotItsOwn`, #732).
#[test]
fn an_off_file_put_back_by_hand_then_a_held_delete_undone_and_the_file_set_normal() {
    use Step::*;
    replay(&[
        HoldTrash,
        Add { pack: Some(0), paused: false },
        SetPriority { id: 0, file: 1, priority: Priority::Off },
        PutBack { pack: 0, file: 1 },
        Delete(0),
        Undo,
        ReleaseTrash,
        SetPriority { id: 0, file: 1, priority: Priority::Normal },
    ]);
}

/// #906, rule 7 with #517: a file found at a Move's new place as its note keeps it isn't missing, even
/// when nothing of its pieces is saved (a cancelled Check from Missing files, #897). The torrent moves
/// to B missing file 0; the folder is moved back to A in Finder and the torrent moved there: files 1
/// and 2 are as noted, so it's Missing files for file 0 alone.
#[test]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
fn files_as_noted_at_a_moves_new_place_after_a_cancelled_check_arent_missing() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        Burst(vec![DeleteFile { pack: 1, file: 0 }, HoldChecks, Check(0), CancelCheck(0), ReleaseChecks, Move(0)]),
        Relocate { pack: 1 },
        Move(0),
    ]);
}

/// #773 `be22d24f`, rule 6: a Move to Trash of a file librqbit has pieces of, held at the trash, sets it
/// Off and takes it. The torrent, let run by it (its only file that didn't match is Off), doesn't start
/// (its files aren't made) till that file is let go of, once the Move to Trash ends.
#[test]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
fn a_torrent_waits_to_start_till_a_held_move_to_trash_lets_go_of_its_file() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: true },
        Kill,
        Put { pack: 0, file: 0, what: OnDisk::Half },
        Burst(vec![Relocate { pack: 0 }, Put { pack: 0, file: 0, what: OnDisk::Junk }, Move(0)]),
        HoldTrash,
        Resume(0),
        TrashFiles { id: 0, files: vec![0] },
    ]);
}

/// #773 `be22d24f`, as above with ⌘Z while the Move to Trash is held: it ends first, as a step on its
/// torrent's lane (its file let go of, the torrent started, rule 6), then the undo puts the file back.
#[test]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
fn a_move_to_trash_undone_while_held_ends_before_its_undo() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: true },
        Kill,
        Put { pack: 0, file: 0, what: OnDisk::Half },
        Burst(vec![Relocate { pack: 0 }, Put { pack: 0, file: 0, what: OnDisk::Junk }, Move(0)]),
        HoldTrash,
        Resume(0),
        TrashFiles { id: 0, files: vec![0, 1, 2] },
        Undo,
        ReleaseTrash,
    ]);
}

/// #688: a Check of a torrent missing a file, cancelled, then its destination goes and comes back.
/// The check back isn't the person's: the file Phantom had, gone, is Missing files, not got from
/// nothing (#688's decision, ADR 0014).
#[test]
fn a_file_gone_before_a_cancelled_check_is_missing_once_its_destination_is_back() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        DeleteFile { pack: 1, file: 0 },
        HoldChecks,
        Check(0),
        CancelCheck(0),
        ReleaseChecks,
        DestinationGone { pack: 1 },
        DestinationBack { pack: 1 },
    ]);
}

/// #688's Long runs case: as above, with a Move refused between.
#[test]
fn a_file_gone_before_a_cancelled_check_and_a_refused_move_is_missing_once_its_destination_is_back() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![DeleteFile { pack: 0, file: 0 }, HoldChecks, Check(0), CancelCheck(0), ReleaseChecks, Move(0)]),
        DestinationGone { pack: 0 },
        DestinationBack { pack: 0 },
    ]);
}

/// #767's second case: as above, with a crash in place of the destination going.
#[test]
fn a_move_after_a_cancelled_check_of_a_torrent_restarted_missing_a_file_is_refused() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: true },
        DeleteFile { pack: 0, file: 0 },
        Kill,
        Burst(vec![HoldChecks, Check(0), CancelCheck(0), ReleaseChecks, Move(0)]),
    ]);
}

/// #760's Long runs (seed `4d78ad86…`): #767's crash case beside a magnet.
#[test]
fn a_move_after_a_cancelled_check_of_a_torrent_restarted_missing_a_file_beside_a_magnet_is_refused() {
    use Step::*;
    replay(&[
        Add { pack: None, paused: false },
        Add { pack: Some(0), paused: true },
        DeleteFile { pack: 0, file: 0 },
        Kill,
        Burst(vec![HoldChecks, Check(1), CancelCheck(1), ReleaseChecks, Move(1)]),
    ]);
}

/// #795's Long runs, seed `f7f02074…`: a file deleted by hand, then another moved to the Trash and
/// undone. The undo's check isn't the person's: the file deleted by hand is Missing files, not got
/// from nothing (#757, #688). The engine's undo checked it through the person's Check.
#[test]
fn a_file_deleted_by_hand_is_missing_once_a_move_to_trash_of_another_is_undone() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        HoldTrash,
        DeleteFile { pack: 0, file: 0 },
        ReleaseTrash,
        TrashFiles { id: 0, files: vec![2] },
        Undo,
    ]);
}

/// #849's Long run: a Delete of a torrent beside the person's own file, the trash refusing one of
/// its files, cut short by a crash.
#[test]
fn a_delete_cut_short_the_trash_refusing_a_file_beside_the_persons_own() {
    use Step::*;
    for (a, b) in [(false, false), (false, true), (true, false), (true, true)] {
        replay(&[
            WriteMine { pack: 1 },
            Add { pack: None, paused: a },
            Add { pack: Some(1), paused: b },
            Refuse(Some((1, Some(0)))),
            Burst(vec![HoldTrash, Delete(1)]),
            Kill,
        ]);
    }
}

/// #849's Long run: a Delete undone before it moved anything, then a crash: it's as it was, not
/// partly deleted.
#[test]
fn a_delete_undone_before_it_moved_anything_then_a_crash_leaves_the_torrent_as_it_was() {
    use Step::*;
    replay(&[
        Add { pack: None, paused: false },
        Add { pack: Some(1), paused: true },
        Burst(vec![Edit { pack: 1, file: 0 }, Check(1)]),
        Refuse(Some((1, Some(1)))),
        Burst(vec![HoldTrash, Delete(1)]),
        Undo,
        Burst(vec![Edit { pack: 0, file: 0 }, Kill]),
    ]);
}

/// A clash answered per file (#1332): the person's files at two new paths, a Move's and a Place's, one
/// taking the rest's choice and the other the other choice, its own.
#[test]
fn a_clash_answered_per_file() {
    use Step::*;
    for rest in [proto::Clash::UseExisting, proto::Clash::Replace] {
        let choice = Chose { rest, files: BTreeSet::from([1]) };
        let add = Add { pack: Some(0), paused: false };
        let away = |file| PutAway { pack: 0, file, what: OnDisk::Other };
        replay(&[add.clone(), Burst(vec![away(0), away(1), MoveAnswered { id: 0, choice: choice.clone() }])]);
        let aside = |file| PutAside { pack: 0, file, what: OnDisk::Other };
        replay(&[add, Burst(vec![aside(0), aside(1), Place { id: 0, files: vec![0, 1, 2], choice: Some(choice) }])]);
    }
}

/// Rule 7's clash dialog answered: the person's file at the new place, Use Existing takes it as it is
/// and checks the torrent there (other bytes: Files don't match; a copy of the torrent's: it seeds),
/// the torrent's own at the old place going to the Trash; Replace sends theirs to the Trash and carries
/// the torrent's own.
#[test]
fn a_clash_answered_use_existing_or_replace() {
    use Step::*;
    for what in [OnDisk::Other, OnDisk::Valid] {
        for choice in [proto::Clash::UseExisting, proto::Clash::Replace] {
            replay(&[
                Add { pack: Some(0), paused: false },
                PutAway { pack: 0, file: 0, what },
                Move(0),
                MoveAnswered { id: 0, choice: choice.into() },
            ]);
        }
    }
}

/// #517 with a file deleted before: the folder moved in Finder, then the torrent moved there, misses
/// only the file that's gone.
#[test]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
fn a_folder_moved_in_finder_with_a_file_gone_then_the_torrent_moved_there_misses_only_that_file() {
    use Step::*;
    replay(&[Add { pack: Some(0), paused: false }, DeleteFile { pack: 0, file: 0 }, Burst(vec![Relocate { pack: 0 }, Move(0)])]);
}

/// A file deleted and checked is downloaded from nothing (no note): moved, the folder moved back in
/// Finder, then moved there again, the file made is used as it is, the same file its note names, and
/// it goes on downloading (rule 10's compare; CI's long run, cc f6ff2e35).
#[test]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
fn a_file_deleted_checked_moved_relocated_and_moved_again() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![DeleteFile { pack: 0, file: 0 }, Check(0), Move(0)]),
        Burst(vec![Relocate { pack: 0 }, Move(0)]),
    ]);
}

/// Step 5's 512-case run: a torrent at Files don't match (a file edited in place) and missing another,
/// moved: the edited one is left where it was, and the torrent is checked at the new place as any one
/// whose files didn't match is. Rule 3 (Files don't match wins over a gone file) no longer has the Move
/// turn it into Missing files, as #860 did.
#[test]
fn a_move_at_files_dont_match_missing_a_file_is_checked_at_the_new_place() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![Edit { pack: 0, file: 0 }, Restart]),
        Burst(vec![Edit { pack: 0, file: 0 }, Check(0)]),
        Burst(vec![DeleteFile { pack: 0, file: 1 }, HoldChecks, Resume(0), CancelCheck(0), ReleaseChecks, Move(0)]),
    ]);
}

/// Long runs on `1076b47a` (cc 33fd23be): a torrent at Files don't match missing two files, one put
/// back by hand (a new file, no note names it), moved. Rule 7 leaves the one put back at the old place,
/// so at the new place it's never had (#857): downloaded, not missing. The model kept it missing.
#[test]
fn a_file_put_back_by_hand_that_a_move_leaves_behind_isnt_missing_at_the_new_place() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![Edit { pack: 0, file: 0 }, Check(0)]),
        Burst(vec![DeleteFile { pack: 0, file: 1 }, DeleteFile { pack: 0, file: 2 }, PutBack { pack: 0, file: 2 }, Resume(0), Move(0)]),
    ]);
}

/// #1069 (Long runs, `cc beb9bba3…`): a Move leaves a file replaced by hand at the old place, with another
/// missing. Once that one is set Off, the torrent is added back, and checked in full for the one left
/// (rule 10), as it would have been had none been missing. The model ran it with no check.
#[test]
fn a_move_that_leaves_a_file_with_another_missing_checks_it_once_its_free() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        Burst(vec![DeleteFile { pack: 1, file: 2 }, DeleteFile { pack: 1, file: 0 }, PutBack { pack: 1, file: 0 }, Move(0)]),
        HoldChecks,
        SetPriority { id: 0, file: 2, priority: Priority::Off },
    ]);
}

/// Rule 2 (#974): Resume at Files don't match checks once a file not its own is replaced at full size,
/// asks before that, and asks again once that check read it. A restart forgets what was read.
#[test]
fn resume_at_files_dont_match_checks_a_file_changed_since_read() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![Edit { pack: 0, file: 0 }, Check(0)]),
        Resume(0),
        Overwrite { pack: 0, file: 0 },
        Resume(0),
        Resume(0),
        PutBack { pack: 0, file: 0 },
        Resume(0),
    ]);
}

/// #900, from Long runs (cc 471143e6): a torrent at Files don't match (two files edited, the person's)
/// has one of them deleted, then is moved. The Move leaves the other behind (rule 7) and checks the
/// torrent at the new place. The deleted one was the person's, never the torrent's own copy: never had
/// at the new place, it's downloaded there (rule 3, as #857), not missing. #795 is of its own files.
#[test]
fn a_move_from_files_dont_match_downloads_the_persons_gone_file() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        Burst(vec![Edit { pack: 1, file: 0 }, Check(0)]),
        Burst(vec![Edit { pack: 1, file: 1 }, Check(0)]),
        Burst(vec![DeleteFile { pack: 1, file: 0 }, Move(0)]),
    ]);
}

/// #861, from Long runs (cc 5ad3084f): Use Existing sends the torrent's own copy at the old place to the
/// Trash, and the Trash refusing it leaves it there, with a warning; the model had it trashed.
#[test]
fn a_use_existing_move_the_trash_refusing_the_torrents_own_copy_leaves_it_at_the_old_place() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        Refuse(Some((1, Some(1)))),
        Burst(vec![PutAway { pack: 1, file: 1, what: OnDisk::Valid }, MoveAnswered { id: 0, choice: proto::Clash::UseExisting.into() }]),
    ]);
}

/// #861, from a 256-case run: Replace sends the person's file at the new place to the Trash, and the Trash
/// refusing it, the Move is refused: nothing moves.
#[test]
fn a_replace_move_the_trash_refusing_the_persons_file_at_the_new_place_is_refused() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Refuse(Some((0, Some(0)))),
        Burst(vec![PutAway { pack: 0, file: 0, what: OnDisk::Valid }, MoveAnswered { id: 0, choice: proto::Clash::Replace.into() }]),
    ]);
}

/// #861, from Long runs (cc 1b53e61a): the folder moved in Finder, the torrent added paused at the old
/// place, then moved to the folder with Replace.
#[test]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
fn a_folder_moved_in_finder_the_torrent_added_paused_then_moved_there_with_replace() {
    use Step::*;
    replay(&[
        Relocate { pack: 0 },
        Add { pack: Some(0), paused: true },
        Burst(vec![MoveAnswered { id: 0, choice: proto::Clash::Replace.into() }]),
    ]);
}

/// #864, from #860's 1024-case run: every file deleted by hand, the torrent removed, an empty file
/// of the person's put at the first path, ⌘Z. The add-back is not the person's Check or Resume, so it
/// makes nothing while the torrent is Missing files (rules 3 and 7, #795): the empty file stays empty.
#[test]
fn an_undone_remove_of_a_torrent_missing_its_files_makes_nothing() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        Burst(vec![DeleteFile { pack: 1, file: 0 }, DeleteFile { pack: 1, file: 1 }, DeleteFile { pack: 1, file: 2 }]),
        Remove(0),
        Put { pack: 1, file: 0, what: OnDisk::Empty },
        Undo,
    ]);
}

/// #1407: a grant of more than one slice that finds files gone ends at Missing files. No other begins before the
/// size check it asks for has looked: begun first, it found the same, and that size check, coming while it was
/// under way, looked at nothing, over and over.
#[test]
fn a_grant_of_many_slices_that_finds_files_gone_ends_at_missing_files() {
    use Step::*;
    let steps = [
        Add { pack: Some(1), paused: false },
        Burst(vec![DeleteFile { pack: 1, file: 0 }, DeleteFile { pack: 1, file: 1 }, DeleteFile { pack: 1, file: 2 }]),
        Remove(0),
        Put { pack: 1, file: 0, what: OnDisk::Empty },
        Undo,
    ];
    replay_with(&steps, |_, sut| sut.rt.block_on(sut.engine().inspect(|a| a.hooks.slice = Some(Duration::ZERO))));
}
/// #864, #862's Long run (cc 4b456f46…): a Move leaves the person's put-back file at the old place
/// with another file missing; after a Delete and ⌘Z, the add-back makes nothing at the new place.
#[test]
fn an_undone_delete_of_a_torrent_missing_files_after_a_move_makes_nothing() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: true },
        Add { pack: Some(0), paused: false },
        Burst(vec![Edit { pack: 1, file: 2 }, Check(0)]),
        Burst(vec![DeleteFile { pack: 0, file: 2 }, DeleteFile { pack: 0, file: 0 }, PutBack { pack: 0, file: 0 }, Move(1)]),
        Selection { delete: true, ids: vec![0, 1] },
        Burst(vec![Overwrite { pack: 1, file: 0 }, Undo]),
    ]);
}

/// #884, #880's Long run: file 1 overwritten (the person's, a crash before any note), then file 2
/// edited as the destination went, and deleted while it was away. Back, file 1 is still not its own
/// and file 2 is gone: Files don't match wins (rule 3), not Missing files.
#[test]
fn a_destination_back_with_a_file_gone_keeps_a_file_known_not_to_match() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![Overwrite { pack: 0, file: 1 }, Kill]),
        Burst(vec![Edit { pack: 0, file: 2 }, DestinationGone { pack: 0 }]),
        DeleteFile { pack: 0, file: 2 },
        DestinationBack { pack: 0 },
    ]);
}

/// #884, master's Long run (`cc a5677c9f…`): file 1 checked not its own, then file 0 deleted, and the
/// service killed while the destination is away. The record doesn't keep which files didn't match, so
/// back, it's Missing files (rule 3); a Check then finds file 1 again, and it's Files don't match.
#[test]
fn a_mismatch_forgotten_by_a_start_while_away_is_found_again_by_the_next_check() {
    use Step::*;
    let steps = [
        Add { pack: Some(1), paused: false },
        Burst(vec![Edit { pack: 1, file: 1 }, Check(0)]),
        Burst(vec![HoldTrash, Delete(0)]),
        Undo,
        ReleaseTrash,
        DeleteFile { pack: 1, file: 0 },
        Burst(vec![Edit { pack: 1, file: 1 }, DestinationGone { pack: 1 }]),
        Kill,
        DestinationBack { pack: 1 },
        Check(0),
    ];
    let status = |view: View| view.torrents[0].status.clone();
    replay_with(&steps, |n, sut| {
        if n == steps.len() - 1 {
            assert_eq!(status(sut.view()), Status::MissingFiles, "back, before the Check");
        }
    });
    let mut model = Model::start([FILES; PACKS]);
    for step in &steps {
        model = <EngineModel as ReferenceStateMachine>::apply(model, step);
    }
    assert_eq!(status(model.view()), Status::FilesDontMatch, "the Check finds file 1 again");
}

/// #894, #892's Long run (cc 8fbcb2da): a file deleted, a crash; the folder moved in Finder while the
/// torrent moves there, a crash again. The gone file stays missing: only the person's Check or Resume
/// gets it again (rules 3 and 10, #795). One edited first, which a Check found isn't the torrent's, is
/// the person's: the torrent downloads its own (#1070).
#[test]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
fn a_deleted_file_after_a_relocate_move_and_two_crashes_stays_missing_unless_it_was_the_persons() {
    use Step::*;
    let rest = [DeleteFile { pack: 1, file: 1 }, Kill, Burst(vec![Relocate { pack: 1 }, Move(0)]), Kill];
    let missing = [&[Add { pack: Some(1), paused: false }], &rest[..]].concat();
    ends(&missing, &Status::MissingFiles);
    let persons = [Add { pack: Some(1), paused: false }, Burst(vec![Edit { pack: 1, file: 1 }, Check(0)])];
    ends(&[&persons[..], &rest[..]].concat(), &Status::Downloading);
}

/// #1070: one of the torrent's files edited, a Check that finds it isn't the torrent's, and the person
/// deletes it: the torrent downloads its own, whether a piece of the edited file still matched
/// (`Edit`) or none did (`Overwrite`).
#[test]
fn an_edited_file_a_check_found_the_persons_is_downloaded_once_deleted() {
    use Step::*;
    let steps = [
        Add { pack: Some(0), paused: false },
        Burst(vec![Edit { pack: 0, file: 2 }, Check(0)]),
        PutBack { pack: 0, file: 0 },
        DeleteFile { pack: 0, file: 2 },
    ];
    ends(&steps, &Status::Downloading);
    let found = [
        [Edit { pack: 0, file: 2 }, Check(0)],
        [Overwrite { pack: 0, file: 2 }, Check(0)],
        // Found by the re-check as it's added back at the Move's end.
        [Edit { pack: 0, file: 2 }, Move(0)],
    ];
    for found in found {
        let found = [Add { pack: Some(0), paused: false }, Burst(found.to_vec())];
        let with = |rest: &[Step]| ends(&[&found[..], rest].concat(), &Status::Downloading);
        let delete = DeleteFile { pack: 0, file: 2 };
        with(std::slice::from_ref(&delete));
        // Deleted while Phantom is off, after a stop or a crash, or while its drive is away.
        with(&[Burst(vec![delete.clone(), Restart])]);
        with(&[Burst(vec![delete.clone(), Kill])]);
        with(&[delete.clone(), Kill]);
        with(&[Burst(vec![delete.clone(), DestinationGone { pack: 0 }]), DestinationBack { pack: 0 }]);
        with(&[Burst(vec![delete, DestinationGone { pack: 0 }]), Kill, DestinationBack { pack: 0 }]);
    }
}

/// #1070's 1000-case run (`cc 61083dc8…`): an edited file that a Move's end found the person's, emptied, then
/// a crash: none of it is had, so it isn't cut short (rule 2), and the start's check takes the empty file.
#[test]
fn an_edited_file_found_the_persons_then_emptied_is_downloaded_after_a_crash() {
    use Step::*;
    ends(
        &[
            Add { pack: Some(0), paused: false },
            Burst(vec![Edit { pack: 0, file: 0 }, Move(0)]),
            Put { pack: 0, file: 0, what: OnDisk::Empty },
            Kill,
        ],
        &Status::Downloading,
    );
}

/// Runs `steps`, after which torrent 0 is at `status`.
fn ends(steps: &[Step], status: &Status) {
    replay(steps);
    let mut model = Model::start([FILES; PACKS]);
    for step in steps {
        model = <EngineModel as ReferenceStateMachine>::apply(model, step);
    }
    assert_eq!(model.view().torrents[0].status, *status, "after {steps:?}");
}

/// #1070: beside it, a file a note names that's gone is Missing files, also after a crash.
#[test]
fn a_noted_file_deleted_with_the_persons_is_missing() {
    use Step::*;
    let steps = [
        Add { pack: Some(0), paused: false },
        Burst(vec![Edit { pack: 0, file: 2 }, Check(0)]),
        DeleteFile { pack: 0, file: 2 },
        DeleteFile { pack: 0, file: 0 },
        Kill,
    ];
    replay_with(&steps, |n, sut| {
        if n == steps.len() - 1 {
            assert_eq!(sut.view().torrents[0].status, Status::MissingFiles, "before the crash");
        }
    });
    let found = [Add { pack: Some(0), paused: false }, Burst(vec![Edit { pack: 0, file: 2 }, Check(0)])];
    let gone = Burst(vec![DeleteFile { pack: 0, file: 2 }, DeleteFile { pack: 0, file: 0 }, Kill]);
    replay(&[&found[..], &[gone]].concat());
}

/// #897 (master's Long runs): the person's Check of a torrent missing a file, cancelled, puts back
/// Missing files out of librqbit with nothing saved of its pieces (the check's add dropped them). The
/// file set Off, it's added back and checked in full, as one back with files missing is (rule 5 puts
/// back its status and files, not its pieces). The model had it seed with what it had.
#[test]
fn a_cancel_check_after_a_gone_file_set_off_during_a_moves_check() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        Burst(vec![DeleteFile { pack: 1, file: 2 }, HoldChecks, Check(0), CancelCheck(0), ReleaseChecks, Move(0)]),
        HoldChecks,
        SetPriority { id: 0, file: 2, priority: Priority::Off },
        CancelCheck(0),
    ]);
}

/// #773 (`cc 74212ed3…`): a file set Off and deleted, then set Normal again, checks the torrent as the
/// person's Check does (rule 6); held and cancelled, it's as it was before (rule 5), running or paused
/// with the pieces it had, not Unchecked.
#[test]
fn a_cancelled_check_of_a_gone_file_set_normal_again_puts_it_back_as_it_was() {
    use Step::*;
    for paused in [false, true] {
        replay(&[
            Add { pack: Some(1), paused },
            HoldChecks,
            SetPriority { id: 0, file: 1, priority: Priority::Off },
            DeleteFile { pack: 1, file: 1 },
            SetPriority { id: 0, file: 1, priority: Priority::Normal },
            CancelCheck(0),
        ]);
    }
}

/// Rule 6: a file found not the torrent's, then set Off, is read and stubbed, its first piece (still the
/// torrent's) copied into the stub. A Delete held at the trash's gate takes the stub first, as the
/// torrent's own, and leaves the person's file where it is.
#[test]
fn a_delete_takes_the_stub_of_an_off_file_edited_and_leaves_the_file() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::Burst(vec![Step::Edit { pack: 0, file: 0 }, Step::Check(0)]),
        Step::SetPriority { id: 0, file: 0, priority: Priority::Off },
        Step::HoldTrash,
        Step::Delete(0),
    ]);
}

/// Rules 6 and 8 (`cc 45e92630…`): a Delete takes the stub of a file set Off with the torrent's own folder
/// moved away by hand too, as the stub isn't in it. The model had nothing for such a Delete to take, so
/// with the trash held it expected an answer at once, while the engine's Delete waited at the gate.
#[test]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
fn a_delete_takes_the_stub_of_a_torrent_whose_folder_was_moved_away() {
    use Step::*;
    let stubbed = [
        Add { pack: Some(0), paused: false },
        SetPriority { id: 0, file: 0, priority: Priority::Off },
        Burst(vec![Edit { pack: 0, file: 0 }, Check(0)]),
        Relocate { pack: 0 },
    ];
    let ends = [
        vec![Delete(0), Undo],
        vec![Burst(vec![HoldTrash, Delete(0)]), ReleaseTrash, Undo],
        vec![Burst(vec![HoldTrash, Delete(0)]), Undo, ReleaseTrash],
        vec![Burst(vec![HoldTrash, Delete(0)]), Restart, Undo],
        vec![Burst(vec![HoldTrash, Delete(0)]), Kill],
        vec![Delete(0), EmptyTrash, Undo],
        vec![Delete(0), PutBack { pack: 0, file: 1 }, Undo],
    ];
    std::thread::scope(|scope| {
        for end in &ends {
            scope.spawn(|| replay(&[&stubbed[..], end].concat()));
        }
    });
}

/// Rule 6: a Delete that the trash refuses a file of has taken the stub of a file set Off; a Delete
/// again has no stub left to take, so it moves nothing of that torrent and is a step of its own.
#[test]
fn a_delete_again_has_no_stub_left_to_take() {
    replay(&[
        Step::Add { pack: Some(1), paused: true },
        Step::Burst(vec![Step::Edit { pack: 1, file: 0 }, Step::Check(0)]),
        Step::Add { pack: None, paused: false },
        Step::Refuse(Some((1, Some(1)))),
        Step::SetPriority { id: 0, file: 0, priority: Priority::Off },
        Step::Delete(0),
        Step::Selection { delete: true, ids: vec![0, 1] },
    ]);
}

/// Rule 6 and 7: a file put back by hand (another than noted) is left at the old place by a Move, then
/// set Off: gone at the new place, it's stubbed. Moved back with Replace, the person's file at its own
/// path there isn't a clash: the stub moves, and the person's file is never touched.
#[test]
fn a_move_back_never_replaces_the_persons_file_at_a_stubbed_files_path() {
    replay(&[
        Step::Add { pack: Some(1), paused: true },
        Step::PutBack { pack: 1, file: 0 },
        Step::Burst(vec![Step::Move(0)]),
        Step::SetPriority { id: 0, file: 0, priority: Priority::Off },
        Step::Burst(vec![Step::MoveAnswered { id: 0, choice: proto::Clash::Replace.into() }]),
    ]);
}

/// Rule 6: a file set Off and edited, read while its torrent's files don't match, gets a stub made but not
/// recorded (no let-go while it isn't free). After a crash, a Delete finds no stub its record doesn't name
/// in Phantom's folder: the start deleted it, so the pack's folder goes whole.
#[test]
fn a_stub_a_crash_left_unrecorded_is_gone_at_the_start() {
    replay(&[
        Step::Overwrite { pack: 1, file: 2 },
        Step::Add { pack: Some(1), paused: false },
        Step::SetPriority { id: 0, file: 1, priority: Priority::Off },
        Step::Burst(vec![Step::Edit { pack: 1, file: 1 }, Step::Check(0)]),
        Step::DeleteFile { pack: 1, file: 1 },
        Step::Kill,
        Step::Burst(vec![Step::Undo, Step::TrashFiles { id: 0, files: vec![2] }, Step::Delete(0)]),
        Step::WriteMine { pack: 1 },
        Step::Burst(vec![Step::MoveAnswered { id: 0, choice: proto::Clash::UseExisting.into() }]),
    ]);
}

/// Rule 6: a file found changed while a Move to Trash of every file waits at the trash's gate isn't read
/// meanwhile, so no stub is left in Phantom's folder, and the folder, emptied, goes.
#[test]
fn a_move_to_trash_under_way_leaves_no_stub_behind() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::Burst(vec![Step::Edit { pack: 0, file: 1 }, Step::DestinationGone { pack: 0 }]),
        Step::Burst(vec![Step::HoldTrash, Step::Delete(0)]),
        Step::DestinationBack { pack: 0 },
        Step::TrashFiles { id: 0, files: vec![0, 1, 2] },
        Step::ReleaseTrash,
    ]);
}

/// Rule 6: a Remove deletes a stub holding a piece still the torrent's; its undo checks the torrent (the
/// stub noted is gone), and a Delete then has no stub to take.
#[test]
fn a_remove_deletes_a_stub_and_its_undo_checks_what_it_held() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::Burst(vec![Step::Edit { pack: 0, file: 0 }, Step::DestinationGone { pack: 0 }]),
        Step::SetPriority { id: 0, file: 0, priority: Priority::Off },
        Step::DestinationBack { pack: 0 },
        Step::Burst(vec![Step::Edit { pack: 0, file: 0 }, Step::Remove(0)]),
        Step::Undo,
        Step::Burst(vec![Step::HoldTrash, Step::Delete(0)]),
    ]);
}

/// Rules 3 and 6 (#773 `cc 3734cab8…`): the folder of a torrent with a file set Off moved away in Finder,
/// then a file of the person's put at the Off file's path. The torrent is Missing files, so nothing is let
/// go of: the Off file isn't stubbed, and the person's file shows on disk at its path. The engine let go of
/// it when a size check saw its other files still there and the let-go's own look, just after, found the
/// Off file gone; it looks at them again now. Here the folder moves at each look of a tick (#1097).
#[test]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
fn an_off_file_gone_with_its_folder_is_missing_files_not_let_go() {
    use Step::*;
    for at in 0..LOOKS {
        replay(&[
            Add { pack: Some(1), paused: true },
            Add { pack: Some(0), paused: false },
            PutBack { pack: 1, file: 2 },
            Check(1),
            SetPriority { id: 0, file: 1, priority: Priority::Off },
            Burst(vec![Ticked { at, step: Box::new(Relocate { pack: 1 }) }, Put { pack: 1, file: 1, what: OnDisk::Junk }, Move(0)]),
        ]);
    }
}

/// Rule 6: a file set Off, edited and found not the torrent's, is stubbed with the piece of it that still
/// matches. A Move carries the stub, so at the new place nothing set Off is gone: the torrent starts there
/// and gets the file the person's was left behind for.
#[test]
fn a_moved_stub_holds_no_start_back() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::SetPriority { id: 0, file: 0, priority: Priority::Off },
        Step::Resume(0),
        Step::Put { pack: 0, file: 1, what: OnDisk::Zeros },
        Step::Burst(vec![Step::Edit { pack: 0, file: 0 }, Step::Check(0)]),
        Step::Burst(vec![Step::Check(0), Step::Move(0)]),
    ]);
}

/// Rules 8 and 9: a Delete takes a stub as the torrent's own, and its undo puts the stub back. A file
/// edited while its destination was gone, then set Off, is stubbed; a Delete held at the trash's gate
/// takes the stub first, and ⌘Z undoes it. The torrent comes back with its stub, so a Delete again takes
/// the stub first again (Long runs on #908, `cc f9f5e8ea…`).
#[test]
fn a_delete_undone_then_asked_again_beside_an_edited_off_file() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::Burst(vec![Step::Edit { pack: 0, file: 0 }, Step::DestinationGone { pack: 0 }]),
        Step::DestinationBack { pack: 0 },
        Step::SetPriority { id: 0, file: 0, priority: Priority::Off },
        Step::Burst(vec![Step::HoldTrash, Step::Delete(0)]),
        Step::Undo,
        Step::ReleaseTrash,
        Step::Burst(vec![Step::HoldTrash, Step::Delete(0)]),
    ]);
}

/// #942, rule 6: a file set Off, then replaced by hand with another, is read piece by piece before its
/// torrent is added back after a cancelled Check. A piece it shares with a file set Normal that fails is
/// charged to it and dropped from what's handed back, so librqbit's sample of the saved pieces passes:
/// no check in full, and the torrent goes on as it was (Long runs `cc a61bb36c…`, `cc f11a8c14…`).
#[test]
fn a_cancelled_check_beside_an_off_file_replaced_by_hand_checks_nothing_in_full() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::SetPriority { id: 0, file: 0, priority: Priority::Off },
        Step::Put { pack: 0, file: 0, what: OnDisk::Half },
        Step::HoldChecks,
        Step::Check(0),
        Step::CancelCheck(0),
    ]);
}

/// #942 as Long runs found it (`cc a61bb36c…`, `cc f11a8c14…`): the same, after a crash, an edit and a
/// Check of the file set Off, ending with a Move.
#[test]
fn a_cancelled_check_beside_an_off_file_replaced_by_hand_then_a_move() {
    replay(&[
        Step::Add { pack: None, paused: false },
        Step::Add { pack: Some(0), paused: false },
        Step::SetPriority { id: 1, file: 0, priority: Priority::Off },
        Step::Kill,
        Step::EmptyTrash,
        Step::Burst(vec![Step::Edit { pack: 0, file: 0 }, Step::Check(1)]),
        Step::Put { pack: 0, file: 0, what: OnDisk::Half },
        Step::Burst(vec![Step::HoldChecks, Step::Check(1), Step::CancelCheck(1), Step::ReleaseChecks, Step::Move(1)]),
    ]);
}

/// #942, rule 6, with no size check between: a file set Off is replaced by hand and a Check asked at
/// once, then cancelled. Added back, its pieces are read with those of files edited in place (#919): the
/// piece it shares with a file set Normal fails and isn't handed back, so librqbit's sample passes.
#[test]
fn a_check_cancelled_at_once_beside_an_off_file_just_replaced_checks_nothing_in_full() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::SetPriority { id: 0, file: 0, priority: Priority::Off },
        Step::Burst(vec![Step::Put { pack: 0, file: 0, what: OnDisk::Half }, Step::HoldChecks, Step::Check(0), Step::CancelCheck(0)]),
    ]);
}

/// Rule 6 (Long runs `cc 76a356ec`): a file of a seeding torrent is deleted by hand, the engine crashes, and
/// the file is set Off. Added back, it resumes without that file's pieces, as the gone file holds none: librqbit's
/// sample passes, and it checks nothing in full.
#[test]
fn a_file_gone_before_a_crash_then_set_off_checks_nothing_in_full() {
    replay(&[
        Step::Add { pack: Some(1), paused: false },
        Step::DeleteFile { pack: 1, file: 2 },
        Step::Kill,
        Step::HoldChecks,
        Step::SetPriority { id: 0, file: 2, priority: Priority::Off },
        Step::SetPriority { id: 0, file: 0, priority: Priority::Normal },
    ]);
}

/// #773 `6923947b`, rule 6: a file set Off, empty when its torrent was added, put back by hand, then the
/// torrent deleted at once. The Delete waits for the read of the file set Off that its look at the files
/// starts, and decides on what the read found, as the model does: the read isn't cut short by the Delete,
/// and the Delete never decides from what was there before (Long runs on #908, `cc 6923947b…`).
#[test]
fn a_delete_just_after_an_off_file_is_put_back_waits_for_its_read() {
    replay(&[
        Step::Put { pack: 0, file: 0, what: OnDisk::Empty },
        Step::WriteLitter { pack: 0 },
        Step::Add { pack: Some(0), paused: true },
        Step::SetPriority { id: 0, file: 0, priority: Priority::Off },
        Step::HoldTrash,
        Step::PutBack { pack: 0, file: 0 },
        Step::Delete(0),
    ]);
}

/// #773 `cc 16bcbbc3…` (Long runs on #954): a Move adds the torrent back with its saved pieces, and
/// librqbit reads a few of them after the step looks over (its row stays as it was). A file edited in
/// place before that read fails it, so librqbit checks every piece and the engine stops at Files don't
/// match (rule 2) while the model, edit unseen until a Check, says Seeding. The step waits for that
/// read (`Sut::settle`), so the edit comes after it, as the model has it. Failed on CI's runners only
/// (#959's probe: 2 of 300 on macOS).
#[test]
fn an_edit_just_after_a_move_comes_after_its_resume() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Delete(1),
        Burst(vec![HoldTrash, Delete(0)]),
        Restart,
        UndoCutShort,
        HoldChecks,
        ReleaseChecks,
        Undo,
        Burst(vec![Check(0), Move(0)]),
        WriteMine { pack: 0 },
        Burst(vec![Edit { pack: 0, file: 0 }, Check(0)]),
    ]);
}

/// #358: a file placed in a folder in its pack's, trashed by a Delete cut short, is emptied from the Trash:
/// found one level further down in its item's name.
#[test]
fn a_placed_file_emptied_from_the_trash_is_found_one_level_down() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        Burst(vec![MoveAside { pack: 1, file: 0 }, Place { id: 0, files: vec![2], choice: None }]),
        Burst(vec![HoldTrash, Delete(0)]),
        Kill,
        EmptyOne { pack: 1, file: 2 },
    ]);
}

/// #358: a Place at Files don't match, of a file other than the one that doesn't match: it still doesn't
/// (rule 3), and Files don't match wins over the file that's gone.
#[test]
fn a_place_beside_a_file_that_doesnt_match_leaves_it_not_matching() {
    use Step::*;
    replay(&[
        Put { pack: 0, file: 1, what: OnDisk::Junk },
        Add { pack: Some(0), paused: false },
        Burst(vec![MoveAside { pack: 0, file: 0 }, Place { id: 0, files: vec![2], choice: None }]),
    ]);
}

/// #358: a Delete file by file leaves the folder, with its litter, while the person's file is in it.
#[test]
fn a_delete_beside_the_persons_file_leaves_the_folder_and_its_litter() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        WriteLitter { pack: 0 },
        Burst(vec![MoveAside { pack: 0, file: 0 }, Place { id: 0, files: vec![1], choice: None }]),
        Delete(0),
    ]);
}

/// #358: a placed file put back from the Trash by hand: found one level further down in its item's name.
#[test]
fn a_placed_file_put_back_by_hand_is_found_one_level_down() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: true },
        Burst(vec![PutAside { pack: 1, file: 2, what: OnDisk::Valid }, Place { id: 0, files: vec![1], choice: None }]),
        Burst(vec![HoldTrash, Delete(0)]),
        Kill,
        Burst(vec![PutBackByHand { pack: 1, file: Some(1) }, Undo]),
    ]);
}

/// #358, a crash at each point a Place writes ahead (its Move's): before the torrent is taken out of
/// librqbit, the start puts it back; once every file is in place, the start finishes it. Either way
/// nothing of it is on the stack (rule 9).
#[test]
fn a_place_cut_short_by_a_crash_is_put_back_or_finished_at_the_start() {
    use Step::*;
    replay(&[Add { pack: Some(0), paused: false }, PlaceCrashed { id: 0, files: vec![1], once_moved: false }, Undo]);
    replay(&[Add { pack: Some(0), paused: false }, PlaceCrashed { id: 0, files: vec![1, 2], once_moved: true }, Undo]);
}

/// #1502, rule 9: a crash once a Move to Trash's files all went, before they're looked at again, leaves its undo,
/// which brings them back, and those of its torrent before it.
#[test]
fn a_move_to_trash_a_crash_finds_with_its_files_gone_is_undone() {
    use Step::*;
    replay(&[Add { pack: Some(0), paused: false }, TrashCrashed { id: 0, files: vec![0, 1] }, Undo]);
    replay(&[
        Add { pack: Some(0), paused: false },
        TrashFiles { id: 0, files: vec![0] },
        TrashCrashed { id: 0, files: vec![1, 2] },
        Undo,
        Undo,
    ]);
    // Nothing at its path to move: nothing of its own to undo, and the one before it stays.
    replay(&[Add { pack: Some(0), paused: false }, TrashFiles { id: 0, files: vec![0] }, TrashCrashed { id: 0, files: vec![0] }, Undo]);
}

/// #773 cause 6 (`cc 3e6976e9…`, PR #1030's Long runs): a Place of a torrent at Files don't match, another
/// of its files just moved in Finder (gone), ended in Phantom's own full check (`lifecycle::moved`), which
/// found nothing of the gone file and dropped its pieces: placed where it went (#358 Q2), it was downloaded
/// again. A move's end now checks nothing while a file a note names is gone: Missing files, keeping what
/// was had (ADR 0014).
#[test]
fn a_place_finished_at_the_start_after_another_beside_the_persons_file() {
    use Step::*;
    replay(&[
        Put { pack: 1, file: 0, what: OnDisk::Junk },
        Add { pack: None, paused: false },
        Add { pack: Some(1), paused: false },
        Burst(vec![
            MoveAside { pack: 1, file: 1 },
            PutAside { pack: 1, file: 2, what: OnDisk::Other },
            Place { id: 1, files: vec![0], choice: None },
        ]),
        PlaceCrashed { id: 1, files: vec![1], once_moved: true },
    ]);
}

/// #773 cause 6 (`cc 216dc38f…`): a Place a crash cut short once its files were in place, of a file
/// Phantom made (sparse) at a torrent that doesn't match. The model judged the torrent twice in the step
/// (the Place's add-back, then the start's check), and the second forgot the note the first had just
/// read (`Note::Read`), so it had Phantom's own file as the person's. A rename keeps a note (rule 1):
/// a Delete takes it.
#[test]
fn a_place_finished_at_the_start_keeps_the_note_of_a_file_phantom_made() {
    use Step::*;
    replay(&[
        DeleteFile { pack: 0, file: 0 },
        Add { pack: Some(0), paused: false },
        Burst(vec![Edit { pack: 0, file: 1 }, Kill]),
        PlaceCrashed { id: 0, files: vec![0], once_moved: true },
    ]);
}

/// #1228 (`cc f08cd671…`), rule 10: a Place a crash cut short, finished at the start, ends with the start's
/// compare, not the move's end. A file gone then, that the torrent had, is Missing files, though no note names
/// it (#900's "still checked" is a Place's end, which a start isn't).
#[test]
fn a_place_finished_at_the_start_ends_with_the_starts_compare_a_gone_file_is_missing() {
    use Step::*;
    replay(&[
        LastFirst(Box::new(Ticked { at: 5, step: Box::new(Put { pack: 1, file: 1, what: OnDisk::Zeros }) })),
        Add { pack: Some(1), paused: false },
        Burst(vec![
            Ticked { at: 1, step: Box::new(SetPriority { id: 0, file: 0, priority: Priority::Off }) },
            Ticked { at: 0, step: Box::new(AtOnce(vec![Edit { pack: 1, file: 0 }, Kill])) },
        ]),
        SetPriority { id: 0, file: 0, priority: Priority::Normal },
        DeleteFile { pack: 1, file: 0 },
        PlaceCrashed { id: 0, files: vec![1], once_moved: true },
    ]);
}

/// #1233 (`cc addd8630…`): a file set Off frees a torrent from Files don't match while another set Off waits
/// to be read. The gate's `Start` row wins: nothing starts while an Off file is to be taken out, so the
/// let-go comes first (#1054's grant-first is for the file that frees the torrent being the one read).
#[test]
fn a_torrent_freed_by_an_off_file_waits_for_another_off_file_to_be_let_go_of() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![LastFirst(Box::new(Edit { pack: 0, file: 1 })), LastFirst(Box::new(DestinationGone { pack: 0 }))]),
        Ticked { at: 3, step: Box::new(DestinationBack { pack: 0 }) },
        Burst(vec![SetPriority { id: 0, file: 2, priority: Priority::Off }, AtOnce(vec![Edit { pack: 0, file: 2 }])]),
        Put { pack: 0, file: 0, what: OnDisk::Half },
        SetPriority { id: 0, file: 2, priority: Priority::Normal },
        Burst(vec![
            SetPriority { id: 0, file: 0, priority: Priority::Off },
            SetPriority { id: 0, file: 1, priority: Priority::Off },
            AtOnce(vec![Edit { pack: 0, file: 0 }, Edit { pack: 0, file: 1 }]),
        ]),
    ]);
}

/// #1316 (`cc ffa8bce5…`), decided B: a file set Off frees a torrent from Files don't match while a held Move to
/// Trash has another still to take, a person's file at its path. That one counts as gone (#918) and isn't read
/// while the move runs (rule 6), and librqbit has none of it: nothing to wait for, so the torrent starts at once.
#[test]
fn a_torrent_freed_while_a_held_move_to_trash_takes_a_persons_file_starts_at_once() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![Edit { pack: 0, file: 0 }, Check(0)]),
        Delete(0),
        Add { pack: Some(0), paused: false },
        HoldTrash,
        Overwrite { pack: 0, file: 1 },
        TrashFiles { id: 1, files: vec![0, 1] },
    ]);
}

/// #1227 (`cc 26768bed…`), decided B: a Place's end runs rule 10's compare and forgets the saved pieces even when
/// the torrent stays at Files don't match, so a later add-back (a Move to Trash freeing it) checks everything:
/// the extra full Check is accepted, and the model expects it.
#[test]
fn a_move_to_trash_freeing_a_torrent_after_an_aborted_delete_checks_it_in_full() {
    use Step::*;
    replay(&[
        Add { pack: None, paused: false },
        Pause(0),
        Add { pack: Some(1), paused: false },
        Refuse(Some((1, Some(1)))),
        Burst(vec![Edit { pack: 1, file: 0 }, Restart]),
        Burst(vec![LastFirst(Box::new(Ticked { at: 1, step: Box::new(HoldTrash) })), Delete(1)]),
        Ticked { at: 0, step: Box::new(Undo) },
        Ticked { at: 2, step: Box::new(ReleaseTrash) },
        Burst(vec![
            PutAside { pack: 1, file: 1, what: OnDisk::Valid },
            Place { id: 1, files: vec![1], choice: Some(proto::Clash::Replace.into()) },
        ]),
        HoldChecks,
        TrashFiles { id: 1, files: vec![0] },
    ]);
}

/// #1275 (`cc 17de053e…`), rule 10: a Place with Replace whose Trash refuses the file at the new path moves
/// nothing, but the torrent was taken out of librqbit, and is added back after the compare. File 0, replaced by
/// hand while it was paused, isn't the one noted: it gets a Check, which finds other bytes (rule 2).
#[test]
fn a_place_the_trash_refuses_checks_a_file_replaced_by_hand() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: true },
        Refuse(Some((0, Some(2)))),
        Overwrite { pack: 0, file: 0 },
        Burst(vec![
            PutAside { pack: 0, file: 2, what: OnDisk::Valid },
            Place { id: 0, files: vec![2], choice: Some(proto::Clash::Replace.into()) },
        ]),
    ]);
}

/// #1294 (`cc ebe4b897…`): the model was wrong. A Move's Use Existing takes the person's file at the new
/// place, and the torrent is checked there: librqbit's check, which keeps the pieces it finds, ends at Files
/// don't match. With that file gone while the destination is away, nothing differs from its notes when it's
/// back, so it resumes with those pieces (rule 10), its file edited in place checked again (here, not its own
/// any more), with no Check for the held one to wait on. The model forgot its pieces as #1227 does for a
/// torrent that stays at Files don't match, and checked it in full.
#[test]
fn a_torrent_checked_at_a_moves_end_resumes_when_back_with_the_persons_file_gone() {
    use Step::*;
    let moved = [
        Add { pack: Some(1), paused: false },
        Burst(vec![PutAway { pack: 1, file: 0, what: OnDisk::Other }, MoveAnswered { id: 0, choice: proto::Clash::UseExisting.into() }]),
    ];
    let back = [DeleteFile { pack: 1, file: 0 }, HoldChecks, DestinationBack { pack: 1 }];
    replay(&moved.iter().cloned().chain([DestinationGone { pack: 1 }]).chain(back.clone()).collect::<Vec<_>>());
    replay(&moved.into_iter().chain([Burst(vec![Edit { pack: 1, file: 1 }, DestinationGone { pack: 1 }])]).chain(back).collect::<Vec<_>>());
}

/// #773 cause 7 (`cc 8c4d87bc…`): ⌘Z on a Place whose torrent isn't in the list (its Remove's undo was
/// refused, its destination gone) is refused. The engine judged the record's map of a torrent it doesn't
/// have as empty, so the Place's files were "back already" and the undo answered done.
#[test]
fn an_undo_of_a_place_whose_torrent_isnt_listed_is_refused() {
    use Step::*;
    replay(&[
        Add { pack: None, paused: false },
        Add { pack: Some(0), paused: true },
        Place { id: 1, files: vec![2], choice: None },
        Burst(vec![Edit { pack: 0, file: 0 }, DestinationGone { pack: 0 }]),
        Selection { delete: false, ids: vec![0, 1] },
        Undo,
        Undo,
    ]);
}

/// #358, rule 7, file by file: the torrent's own is carried; a missing one stays missing at its new path;
/// an Off one only changes its place, and downloads there once Normal; the person's is left where it is,
/// and the torrent's downloaded at the new path. Each undone.
#[test]
fn a_place_goes_file_by_file() {
    use Step::*;
    let add = Add { pack: Some(0), paused: false };
    replay(&[add.clone(), Place { id: 0, files: vec![0, 1, 2], choice: None }, Undo]);
    replay(&[add.clone(), DeleteFile { pack: 0, file: 1 }, Place { id: 0, files: vec![1], choice: None }, Undo]);
    replay(&[
        add.clone(),
        SetPriority { id: 0, file: 1, priority: Priority::Off },
        DeleteFile { pack: 0, file: 1 },
        Place { id: 0, files: vec![1], choice: None },
        SetPriority { id: 0, file: 1, priority: Priority::Normal },
    ]);
    replay(&[Put { pack: 0, file: 1, what: OnDisk::Junk }, add, Place { id: 0, files: vec![1], choice: None }, Undo]);
}

/// #358, Q2: the torrent's own file moved in Finder to where a Place sends it is found there by its note
/// and used as it is: nothing moves, nothing is checked.
#[test]
fn a_file_moved_in_finder_is_used_where_it_is_once_placed_there() {
    use Step::*;
    replay(&[Add { pack: Some(0), paused: false }, MoveAside { pack: 0, file: 1 }, Place { id: 0, files: vec![1], choice: None }]);
}

/// #358, rule 7 at a new path: the person's file there asks; each answer does as it says (Replace sends it
/// to the Trash, Use existing takes it and sends the torrent's own copy there). Its undo asks nothing:
/// the person's file at an old path refuses it, and nothing moves.
#[test]
fn the_persons_file_at_a_new_path_asks_and_refuses_an_undo() {
    use Step::*;
    let add = Add { pack: Some(0), paused: false };
    let put = PutAside { pack: 0, file: 1, what: OnDisk::Other };
    replay(&[add.clone(), Burst(vec![put.clone(), Place { id: 0, files: vec![1], choice: None }])]);
    for choice in [proto::Clash::Replace, proto::Clash::UseExisting] {
        replay(&[add.clone(), Burst(vec![put.clone(), Place { id: 0, files: vec![1, 2], choice: Some(choice.into()) }])]);
    }
    replay(&[add, Place { id: 0, files: vec![1], choice: None }, Burst(vec![put, Undo])]);
}

/// A torrent with a file placed and set Off, removed, then added again and taken off the list with its undo lost: the
/// next ⌘Z brings the first back, its file where it was placed. Added again, the model follows the file's own path, where
/// nothing is, and took the placed one for a file set Off and gone that the undo made again.
#[test]
fn an_undone_remove_finds_its_off_file_placed_after_a_later_ones_undo_is_refused() {
    undone_with_its_off_file_placed(&[Step::Remove(1), Step::DestinationGone { pack: 0 }, Step::Undo, Step::DestinationBack { pack: 0 }]);
}

/// As above, a crash during the later torrent's Delete dropping its undo.
#[test]
fn an_undone_remove_finds_its_off_file_placed_after_a_crash_drops_a_later_ones_undo() {
    undone_with_its_off_file_placed(&[Step::HoldTrash, Step::Delete(1), Step::Kill, Step::EmptyTrash]);
}

/// `lost`: how torrent 1 goes from the list, nothing left on the stack to undo it.
fn undone_with_its_off_file_placed(lost: &[Step]) {
    use Step::*;
    let add = Add { pack: Some(0), paused: true };
    let off = SetPriority { id: 0, file: 0, priority: Priority::Off };
    let mut steps = vec![add.clone(), Place { id: 0, files: vec![0], choice: None }, off, Remove(0), add];
    steps.extend_from_slice(lost);
    steps.push(Undo);
    replay(&steps);
}

/// A Remove of a torrent with a file set Off, then its pack added again: ⌘Z is refused, the pack being in the list, so
/// the files stay placed as they are now. The model took the Off file for one the undo made again: gone at the path the
/// removed torrent had it at, there at the one it's at now.
#[test]
fn a_refused_undo_of_a_remove_leaves_its_off_file_gone_where_it_was_placed() {
    use Step::*;
    let add = Add { pack: Some(0), paused: true };
    let off = SetPriority { id: 0, file: 0, priority: Priority::Off };
    // Edited, it stays where it is as the torrent's is placed elsewhere (rule 6).
    let placed_before = [Edit { pack: 0, file: 0 }, Place { id: 0, files: vec![0], choice: None }, Remove(0), add.clone()];
    let placed_after = [Remove(0), add.clone(), PlaceCrashed { id: 1, files: vec![0], once_moved: true }];
    for then in [&placed_before[..], &placed_after] {
        replay(&[&[add.clone(), off.clone()], then, &[Undo]].concat());
    }
}

/// #358 with the torrent's other commands: a Move carries its placed files, and the Place's undo still
/// places them back, at the new place; a Delete and its undo bring them back placed; one added again
/// afresh has none placed (rule 5: a Place is refused while it's Unchecked).
#[test]
fn placed_files_go_with_a_move_a_delete_and_its_undo() {
    use Step::*;
    let add = Add { pack: Some(0), paused: false };
    let place = Place { id: 0, files: vec![1], choice: None };
    replay(&[add.clone(), place.clone(), Move(0), Undo]);
    replay(&[add.clone(), place.clone(), Delete(0), Undo, Undo]);
    replay(&[add.clone(), place.clone(), Remove(0), Add { pack: Some(0), paused: false }]);
    replay(&[add, HoldChecks, Check(0), CancelCheck(0), ReleaseChecks, place]);
}

/// #358, Q2 at Files don't match: a file moved in Finder, then placed where it is, is used as it is and
/// isn't missing any more, though another file still doesn't match (rule 3).
#[test]
fn a_file_moved_in_finder_and_placed_there_isnt_missing_beside_one_that_doesnt_match() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![Edit { pack: 0, file: 2 }, Move(0)]),
        Burst(vec![MoveAside { pack: 0, file: 1 }, Place { id: 0, files: vec![1], choice: None }]),
    ]);
}

/// #1126 (`cc 5d0a08cb…`): as above, with a third file gone: only that one is missing (rule 3).
#[test]
fn a_file_moved_in_finder_and_placed_there_isnt_missing_beside_one_gone_and_one_that_doesnt_match() {
    use Step::*;
    replay(&[
        Put { pack: 1, file: 1, what: OnDisk::Junk },
        Add { pack: Some(1), paused: false },
        DeleteFile { pack: 1, file: 2 },
        Burst(vec![MoveAside { pack: 1, file: 0 }, Place { id: 0, files: vec![0], choice: None }]),
    ]);
    // At Missing files, the third replaced by hand: only the second is missing.
    replay(&[
        Add { pack: Some(0), paused: false },
        DeleteFile { pack: 0, file: 2 },
        Overwrite { pack: 0, file: 1 },
        Burst(vec![MoveAside { pack: 0, file: 0 }, Place { id: 0, files: vec![0], choice: None }]),
    ]);
}

/// #1064 (Long runs, `cc 21119df3…`): a file that didn't match, deleted by hand, frees a running torrent.
/// Its start's grant makes that file (rule 3) before it finds another replaced by hand (#720). The model
/// checked the torrent without making it.
#[test]
fn a_deleted_file_that_didnt_match_is_made_by_the_grant_that_finds_another_replaced() {
    use Step::*;
    let steps = [
        Overwrite { pack: 0, file: 2 },
        Add { pack: Some(0), paused: false },
        Put { pack: 0, file: 0, what: OnDisk::Junk },
        DeleteFile { pack: 0, file: 2 },
    ];
    replay(&steps);
    // The check that grant ends in held.
    replay(&[&steps[..3], &[HoldChecks], &steps[3..]].concat());
    // A file set Off that it had, deleted too, is let go of first, which adds the torrent back with a check:
    // nothing is granted before it.
    replay(
        &[&steps[..3], &[SetPriority { id: 0, file: 1, priority: Priority::Off }, DeleteFile { pack: 0, file: 1 }], &steps[3..]].concat(),
    );
}

/// #773 (`cc ba5867a3…`): a Move to Trash of a file Phantom made, beside one the person replaced, which the
/// torrent's check reads as the file is set Off. ⌘Z puts it back with its note (rule 1), so it's still the
/// torrent's. The model lost the note of a file read in the same step.
#[test]
fn an_undone_move_to_trash_keeps_the_note_of_a_file_read_as_it_went() {
    use Step::*;
    replay(&[
        DeleteFile { pack: 0, file: 2 },
        Add { pack: Some(0), paused: false },
        PutBack { pack: 0, file: 0 },
        HoldTrash,
        TrashFiles { id: 0, files: vec![2] },
        Undo,
        ReleaseTrash,
    ]);
}

/// #773 (`cc efb9464e…`, `cc 3acac9ea…`): a running torrent's only missing file set Off frees it from Missing
/// files. It starts, and its grant finds another file replaced by hand, so it's checked (rules 1, 2). The
/// model started it with no check, writing into neither.
#[test]
fn a_missing_file_set_off_starts_the_torrent_whose_grant_finds_another_replaced() {
    use Step::*;
    let off = SetPriority { id: 0, file: 1, priority: Priority::Off };
    for replaced in [PutBack { pack: 0, file: 2 }, Overwrite { pack: 0, file: 2 }] {
        // Missing, a file Phantom made, none of it had: nothing to let go of first (rule 6).
        replay(&[
            DeleteFile { pack: 0, file: 1 },
            Add { pack: Some(0), paused: false },
            DeleteFile { pack: 0, file: 1 },
            replaced,
            off.clone(),
        ]);
    }
}

/// #773 (`cc 83d9d155…`): an Off file the torrent has, set Normal while its destination is away after a
/// restart: back, every file is as noted, so it resumes with all its pieces (rule 10). The model dropped
/// the Off file's.
#[test]
fn an_off_files_pieces_are_kept_across_a_restart_while_the_destination_is_away() {
    use Step::*;
    let set = |priority| SetPriority { id: 0, file: 1, priority };
    for end in [Restart, Kill] {
        replay(&[
            Add { pack: Some(0), paused: false },
            set(Priority::Off),
            DestinationGone { pack: 0 },
            end,
            set(Priority::Normal),
            DestinationBack { pack: 0 },
        ]);
    }
}

/// #773 (master `5bfbf12f`): an Unchecked torrent has no pieces saved to resume with (the gate's
/// `ResumeWithoutCheck`), so once its destination is back it's checked, here held. The model started it.
#[test]
fn an_unchecked_torrent_is_checked_once_its_destination_is_back() {
    use Step::*;
    let delete = |file| DeleteFile { pack: 0, file };
    replay(&[
        delete(0),
        delete(1),
        delete(2),
        HoldChecks,
        Add { pack: Some(0), paused: false },
        CancelCheck(0),
        DestinationGone { pack: 0 },
        DestinationBack { pack: 0 },
    ]);
}

/// #773 (`cc f45db74c…`): rules 5 and 7. A torrent missing a file, back from a destination away at a start, whose
/// Check is cancelled is missing it again, and still is once it's moved. The Check had dropped the file's
/// note, and its Move's end, finding every other file as noted, forgot it was missing: it was downloaded again.
#[test]
fn a_file_missing_before_a_cancelled_check_is_still_missing_once_moved() {
    use Step::*;
    let check_then_move = Burst(vec![HoldChecks, Check(0), CancelCheck(0), ReleaseChecks, Move(0)]);
    for edited in [false, true] {
        let mut steps = vec![Add { pack: Some(0), paused: false }, DeleteFile { pack: 0, file: 1 }];
        steps.extend(edited.then_some(Edit { pack: 0, file: 0 }));
        steps.extend([DestinationGone { pack: 0 }, Kill, DestinationBack { pack: 0 }, check_then_move.clone()]);
        replay(&steps);
    }
}

/// #773 (`cc 03311225…`): a file deleted by hand, its Check cancelled, then a Check or a Resume, which gets it
/// from nothing (ADR 0014): it isn't missing any more. The check can be over before the command is, or
/// outlast it. Over first, a paused torrent was judged by the look from before it, which still had the file's
/// pieces as had, and stayed at Missing files.
#[test]
fn a_check_after_a_cancelled_one_judges_no_file_by_what_was_seen_before_it() {
    use Step::*;
    for (over_first, paused, moved, last) in [
        (true, true, false, Check(0)),
        (true, true, true, Check(0)),
        (false, true, true, Check(0)),
        (true, false, true, Check(0)),
        (false, false, true, Check(0)),
        (true, true, true, Resume(0)),
        (false, true, true, Resume(0)),
    ] {
        eprintln!("over first: {over_first}, paused: {paused}, moved: {moved}, {last:?}");
        let mut cancelled = vec![DeleteFile { pack: 0, file: 0 }, HoldChecks, Check(0), CancelCheck(0), ReleaseChecks];
        cancelled.extend(moved.then_some(Move(0)));
        let mut steps = vec![Add { pack: Some(0), paused }, Burst(cancelled)];
        let at = steps.len();
        steps.extend(if over_first { vec![last] } else { vec![HoldChecks, last, ReleaseChecks] });
        replay_with(&steps, |n, sut| {
            if n == at {
                sut.rt.block_on(sut.engine().inspect(move |a| a.hooks.checks_end_at_once = over_first));
            }
        });
    }
}

/// #773 (`cc 1c96e1a9…`, `cc f9b0f070…`, `cc 5f98b2d3…`): a paused torrent freed from Files don't match by a
/// Move to Trash of the file that wasn't its own, beside one written back by hand. Paused, nothing is
/// granted, so nothing checks it: the file put back is the person's till a Check (rule 1). The model
/// checked it, as it does one running.
#[test]
fn a_move_to_trash_freeing_a_paused_torrent_checks_nothing() {
    use Step::*;
    let trash = TrashFiles { id: 0, files: vec![2] };
    replay(&[
        Add { pack: Some(0), paused: true },
        Delete(0),
        Burst(vec![Overwrite { pack: 0, file: 2 }, Undo]),
        SetPriority { id: 0, file: 2, priority: Priority::Normal },
        PutBack { pack: 0, file: 0 },
        trash.clone(),
    ]);
    // Into a held Trash.
    let put_back = [Overwrite { pack: 0, file: 2 }, Add { pack: Some(0), paused: true }, PutBack { pack: 0, file: 0 }];
    replay(&[&put_back[..], &[HoldTrash, trash]].concat());
}

/// #773 (`cc 4cf70961…`): the same, running: it starts, and its grant makes the file that isn't there
/// before it refuses the one replaced by hand (#720). The model only checked it.
#[test]
fn a_move_to_trash_freeing_a_running_torrent_makes_the_file_that_isnt_there() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Delete(0),
        WriteMine { pack: 0 },
        Overwrite { pack: 0, file: 2 },
        Add { pack: None, paused: false },
        Add { pack: Some(0), paused: false },
        Burst(vec![Overwrite { pack: 0, file: 0 }, Undo]),
        TrashFiles { id: 2, files: vec![2] },
    ]);
}

/// #773 (`cc 9283e7c9…`): a file a check found the person's, set Off and Normal again while its destination
/// is away, where another is deleted. Back, one is gone and one doesn't match: Files don't match
/// wins (rule 3). The model forgot the one set Off at once, though nothing looked at it.
#[test]
fn a_file_not_its_own_set_off_and_normal_while_away_still_doesnt_match() {
    use Step::*;
    let set = |priority| SetPriority { id: 0, file: 0, priority };
    let away = [
        Add { pack: Some(0), paused: false },
        Burst(vec![Overwrite { pack: 0, file: 0 }, Kill]),
        DestinationGone { pack: 0 },
        set(Priority::Off),
    ];
    let gone = DeleteFile { pack: 0, file: 1 };
    replay(&[&away[..], &[set(Priority::Normal), gone.clone(), DestinationBack { pack: 0 }]].concat());
    // Left Off, it stops nothing.
    replay(&[&away[..], &[gone, DestinationBack { pack: 0 }]].concat());
}

/// #1123 (`cc 09997be7…`): a file missing as a Check began, set Off while the Check is held. Cancelled, the
/// torrent is as it was (rule 5), but a file set Off isn't missing (rule 6). The model still had it so.
#[test]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
fn a_missing_file_set_off_during_a_check_isnt_missing_once_its_cancelled() {
    use Step::*;
    let cancelled = [HoldChecks, Check(0), SetPriority { id: 0, file: 0, priority: Priority::Off }, CancelCheck(0)];
    let add = Add { pack: Some(0), paused: false };
    replay(&[&[add.clone(), Relocate { pack: 0 }], &cancelled[..]].concat());
    let delete = |file| DeleteFile { pack: 0, file };
    replay(&[&[add.clone(), delete(0), delete(1)], &cancelled[..]].concat());
    // The only one missing: nothing is then.
    replay(&[&[add.clone(), delete(0)], &cancelled[..]].concat());
}

/// #773 (`cc 7ae365c8…`, `cc f300004a…`): a file the Trash refused, set Off by a Move to Trash and edited
/// by hand, so it has a stub: the undo sets it Normal again, which drops the stub (rule 6), so what's at
/// its path is the file listed.
#[test]
fn a_move_to_trash_undone_drops_the_stub_of_a_file_the_trash_refused() {
    replay(&[
        Step::Add { pack: Some(1), paused: false },
        Step::Refuse(Some((1, Some(2)))),
        Step::TrashFiles { id: 0, files: vec![0, 2] },
        Step::Edit { pack: 1, file: 2 },
        Step::Undo,
    ]);
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::Burst(vec![Step::Edit { pack: 0, file: 1 }, Step::Move(0)]),
        Step::Refuse(Some((0, Some(1)))),
        Step::TrashFiles { id: 0, files: vec![1, 2] },
        Step::Undo,
    ]);
}

/// #773 (`cc 80ce9ce4…`): a Delete pressed while a check runs, which is over as the Delete starts. ⌘Z
/// lists the torrent as it was then, seeding, with what the check found; not as it was as the Delete was
/// pressed, with nothing checked yet, which showed Downloading, 0 B till it was back.
#[test]
fn an_undone_delete_pressed_during_a_check_lists_what_the_check_found() {
    use Step::*;
    replay(&[
        Add { pack: Some(1), paused: false },
        SetPriority { id: 0, file: 1, priority: Priority::Off },
        PutBack { pack: 1, file: 2 },
        HoldTrash,
        LastFirst(Box::new(Ticked { at: 0, step: Box::new(AtOnce(vec![DeleteFile { pack: 1, file: 1 }, Delete(0)])) })),
        Undo,
        ReleaseTrash,
    ]);
}

/// #773 (`cc bd816272…`): a torrent missing a file, another edited while the service was off, and a Delete a
/// crash cut short: finished at the start, the Trash refuses it, so nothing goes and it's as any such torrent
/// is at a start (rules 3 and 10): Missing files, nothing read.
#[test]
fn a_delete_cut_short_that_moves_nothing_leaves_a_torrent_missing_a_file_so() {
    replay(&[
        Step::Add { pack: Some(0), paused: false },
        Step::DeleteFile { pack: 0, file: 1 },
        Step::DeleteFile { pack: 0, file: 2 },
        Step::PutBack { pack: 0, file: 2 },
        Step::Move(0),
        Step::WriteMine { pack: 0 },
        Step::Refuse(Some((0, Some(0)))),
        Step::Edit { pack: 0, file: 0 },
        Step::Restart,
        Step::HoldTrash,
        Step::Delete(0),
        Step::Kill,
    ]);
}

/// #1225 (#773 `6231b`): an Off file's stub holding a piece goes with a Move to the new destination's
/// Phantom folder (rules 6 and 7: Phantom's own, carried), and a Delete afterwards takes it there.
#[test]
fn a_move_carries_an_off_files_stub_to_the_new_destination() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Ticked { at: 4, step: Box::new(Overwrite { pack: 0, file: 1 }) },
        Burst(vec![SetPriority { id: 0, file: 0, priority: Priority::Off }, AtOnce(vec![Edit { pack: 0, file: 0 }])]),
        Burst(vec![
            PutAway { pack: 0, file: 0, what: OnDisk::Valid },
            Ticked { at: 0, step: Box::new(MoveAnswered { id: 0, choice: proto::Clash::Replace.into() }) },
        ]),
        Check(0),
        HoldTrash,
        Delete(0),
    ]);
}

/// #1226 (#773 `381c2713`): a file the torrent had, gone, its note dropped by a cancelled Check, then a
/// Move and a Delete a crash cuts short before it moves anything: at the start the torrent is Missing
/// files (rules 3 and 10), and the gone file isn't made again.
#[test]
fn a_gone_file_it_had_is_missing_after_a_delete_cut_short_that_moved_nothing() {
    use Step::*;
    replay(&[
        Refuse(Some((1, None))),
        Add { pack: Some(1), paused: false },
        HoldTrash,
        ReleaseTrash,
        Burst(vec![DeleteFile { pack: 1, file: 0 }, HoldChecks, Check(0), CancelCheck(0), ReleaseChecks, Move(0)]),
        Burst(vec![LastFirst(Box::new(Ticked { at: 1, step: Box::new(HoldTrash) })), LastFirst(Box::new(Delete(0)))]),
        Kill,
    ]);
}

/// #1299 (`cc eaf5dc02…`): the test's Kill was wrong. A Delete held at the trash's gate is killed with
/// the service: a dead process does nothing more, so the next start finds its folder (holding only
/// Finder's litter, its files moved away in Finder) as it was, the trash refuses it, and nothing moved
/// leaves the torrent listed (rule 10). The killed engine's trashing thread went on once the gate gave
/// way, tidied that folder away, and the start had nothing left to move: the Delete looked finished.
#[test]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
fn a_delete_held_at_the_trash_and_killed_leaves_its_folder_to_the_start() {
    use Step::*;
    replay(&[
        Relocate { pack: 0 },
        WriteLitter { pack: 0 },
        Refuse(Some((0, None))),
        Add { pack: Some(0), paused: true },
        HoldTrash,
        Delete(0),
        Kill,
    ]);
}

/// A folder a Place made, its file deleted by hand, stays as the torrent is removed; added afresh, the torrent has no
/// file on the way through it, so it's the person's (rule 8, #1448): the person removes it, and a Delete takes the pack
/// whole (`cc 91675945…`).
#[test]
fn a_folder_an_earlier_torrent_placed_a_file_in_is_the_persons() {
    use Step::*;
    replay(&[
        Add { pack: None, paused: false },
        Add { pack: Some(1), paused: false },
        PlaceCrashed { id: 1, files: vec![0], once_moved: true },
        AtOnce(vec![DeleteFile { pack: 1, file: 0 }, Kill]),
        Remove(1),
        Add { pack: Some(1), paused: false },
        Burst(vec![HoldTrash, Delete(2)]),
    ]);
}

/// #1453 (`cc 7721128c…`): every file Off and deleted by hand, then a Move: the torrent's empty folder stayed in the
/// old destination, as its files' paths were only their stubs'. Rule 8: it goes. Seen once it's moved back.
#[test]
fn a_move_of_a_torrent_whose_every_file_is_off_and_gone_leaves_no_folder() {
    use Step::*;
    let off = (0..FILES).map(|file| SetPriority { id: 0, file, priority: Priority::Off });
    let gone = (0..FILES).map(|file| DeleteFile { pack: 1, file });
    let steps = std::iter::once(Add { pack: Some(1), paused: false }).chain(off).chain(gone).chain([Move(0), Move(0)]);
    replay(&steps.collect::<Vec<_>>());
}

/// #773 (`cc 06985e49…`): a half-had file edited as a tick runs, then a crash. The tick's look had seen the file, and the
/// Kill's tick took that look for its own (a look under way does, since #1489), so nothing noted the file as edited and
/// the start checked it, as rule 10 says of one written after its last note. The model has the notes kept by a look after
/// the edit, which the Kill's ticks now make, wherever the first tick was.
#[test]
fn a_crash_after_an_edit_within_a_tick_comes_after_a_look_at_the_edited_file() {
    use Step::*;
    for at in 0..=FILES {
        replay(&[
            Put { pack: 1, file: 0, what: OnDisk::Half },
            Add { pack: Some(1), paused: false },
            Ticked { at, step: Box::new(AtOnce(vec![Edit { pack: 1, file: 0 }, Kill])) },
        ]);
    }
}

/// #773 (`cc 6f7db539…`): a paused torrent with one file replaced by hand, another edited in place and a third deleted that no
/// note names, then a Resume. The edit takes it out of librqbit before anything is granted (#1501), and the replaced file
/// has it checked in full as it's added back (rule 10), so the deleted file isn't made: both others don't match. The
/// model granted first, which made it.
#[test]
fn a_resume_after_an_edit_beside_a_replaced_file_makes_no_file_before_its_check() {
    use Step::*;
    let (replaced, edited) = (Overwrite { pack: 0, file: 0 }, Edit { pack: 0, file: 2 });
    for [first, then] in [[replaced.clone(), edited.clone()], [edited, replaced]] {
        replay(&[DeleteFile { pack: 0, file: 1 }, Add { pack: Some(0), paused: true }, first, then, Resume(0)]);
    }
}

/// #1929: a torrent missing a file, or with one that doesn't match, another edited in place meanwhile, then the file that
/// stopped it set Off, or moved to the Trash: the edited one is the person's, and stops it.
#[test]
fn the_file_that_stopped_a_torrent_set_off_starts_it_once_its_edited_file_is_read() {
    use Step::*;
    let off = || SetPriority { id: 0, file: 0, priority: Priority::Off };
    let gone = || DeleteFile { pack: 0, file: 0 };
    let changed = || Burst(vec![Edit { pack: 0, file: 0 }, Check(0)]);
    for [stops, starts] in [[gone(), off()], [changed(), off()], [changed(), TrashFiles { id: 0, files: vec![0] }]] {
        replay(&[Add { pack: Some(0), paused: false }, stops, Burst(vec![Edit { pack: 0, file: 2 }, starts])]);
    }
}

/// #773 (`cc a59fea1f…`): a start whose check of a torrent is over before the engine does anything else, as a small one's
/// can be. The look its files' check came from let go of the Off file that's gone, before what the check found was read:
/// Files don't match, where none is let go of. Put back by hand, that file was shown as not on disk from then on.
#[test]
fn an_off_file_gone_isnt_let_go_of_before_what_a_starts_check_found_is_read() {
    use Step::*;
    let gone = vec![SetPriority { id: 0, file: 2, priority: Priority::Off }, DeleteFile { pack: 1, file: 2 }, Kill];
    for goes in [gone, vec![TrashCrashed { id: 0, files: vec![2] }]] {
        let mut steps = vec![Add { pack: Some(1), paused: false }, Edit { pack: 1, file: 0 }, Kill];
        steps.extend(goes);
        let crash = steps.len() - 1;
        steps.push(PutBack { pack: 1, file: 2 });
        replay_with(&steps, |n, sut| sut.checks_end_at_once.set(n == crash));
    }
}

/// File 0 of torrent 0, running, set Off and edited by hand: its stub holds the piece that still matches.
fn with_a_stub() -> Vec<Step> {
    vec![
        Step::Add { pack: Some(0), paused: false },
        Step::SetPriority { id: 0, file: 0, priority: Priority::Off },
        Step::Edit { pack: 0, file: 0 },
    ]
}

const NORMAL: Step = Step::SetPriority { id: 0, file: 0, priority: Priority::Normal };

/// #1532, decided: an Off file set Normal while its drive is away, its stub dropped, then a quit: Missing files, though the
/// torrent never had the file at its path. The quit writes back what the last poll had of the stub. Without the quit, or
/// with a crash, it's downloaded.
#[test]
fn an_off_file_set_normal_while_away_is_missing_after_a_quit() {
    use Step::*;
    let (gone, delete, back) = (DestinationGone { pack: 0 }, DeleteFile { pack: 0, file: 0 }, DestinationBack { pack: 0 });
    let with = |then: &[Step]| [&with_a_stub()[..], then].concat();
    ends(&with(&[gone.clone(), NORMAL, delete.clone(), Restart, back.clone()]), &Status::MissingFiles);
    // The issue's own steps (`cc 0690f5f3…`).
    let at_once = Burst(vec![Ticked { at: 2, step: Box::new(Edit { pack: 0, file: 0 }) }, LastFirst(Box::new(gone.clone()))]);
    let other_edited = Burst(vec![Edit { pack: 1, file: 0 }, Restart]);
    ends(&[&with_a_stub()[..2], &[at_once, delete.clone(), NORMAL, other_edited, back.clone()]].concat(), &Status::MissingFiles);
    // Deleted after the quit, or its priority set back by ⌘Z: the same.
    ends(&with(&[gone.clone(), NORMAL, Restart, delete.clone(), back.clone()]), &Status::MissingFiles);
    ends(&with(&[gone.clone(), delete.clone(), Undo, Restart, back.clone()]), &Status::MissingFiles);
    ends(&with(&[gone.clone(), NORMAL, delete.clone(), back.clone()]), &Status::Downloading);
    ends(&with(&[gone.clone(), NORMAL, delete.clone(), Kill, back.clone()]), &Status::Downloading);
    // The drive back before the quit: nothing is written back.
    ends(&with(&[gone.clone(), delete, NORMAL, back.clone(), Restart]), &Status::Downloading);
    // The person's file still there is checked, as without the quit.
    ends(&with(&[gone, NORMAL, Restart, back]), &Status::FilesDontMatch);
}

/// #1532 across more starts: what the quit wrote stays, but one polled in no run since the start writes nothing back.
#[test]
fn an_off_file_set_normal_while_away_is_missing_after_later_starts_too() {
    use Step::*;
    let (gone, delete, back) = (DestinationGone { pack: 0 }, DeleteFile { pack: 0, file: 0 }, DestinationBack { pack: 0 });
    let with = |then: &[Step]| [&with_a_stub()[..], then].concat();
    for again in [Restart, Kill] {
        ends(&with(&[gone.clone(), NORMAL, delete.clone(), Restart, again.clone(), back.clone()]), &Status::MissingFiles);
        ends(&with(&[gone.clone(), NORMAL, delete.clone(), Restart, back.clone(), again.clone()]), &Status::MissingFiles);
        ends(&with(&[gone.clone(), again, NORMAL, delete.clone(), Restart, back.clone()]), &Status::Downloading);
    }
}

/// #1532 with other files: only the one whose stub held something is missing. One a Move to Trash took left an empty stub.
#[test]
fn of_several_off_files_set_normal_while_away_those_their_stubs_had_are_missing_after_a_quit() {
    use Step::*;
    let off = SetPriority { id: 0, file: 1, priority: Priority::Off };
    let normal = SetPriority { id: 0, file: 1, priority: Priority::Normal };
    let delete = |file| DeleteFile { pack: 0, file };
    let end = [NORMAL, normal.clone(), delete(0), delete(1), Restart, DestinationBack { pack: 0 }];
    let away = [&[DestinationGone { pack: 0 }], &end[..]].concat();
    // Both edited; the other gone; the other in the Trash.
    for other in [vec![off.clone(), Edit { pack: 0, file: 1 }], vec![off, delete(1)], vec![TrashFiles { id: 0, files: vec![0, 1] }]] {
        ends(&[&with_a_stub()[..], &other, &away].concat(), &Status::MissingFiles);
    }
    // Only the one in the Trash is set Normal.
    let trashed = [TrashFiles { id: 0, files: vec![1] }, DestinationGone { pack: 0 }, normal, Restart, DestinationBack { pack: 0 }];
    ends(&[&with_a_stub()[..], &trashed].concat(), &Status::Downloading);
}

/// #1532's count without a quit: the drive comes back with another file missing, so the torrent isn't added back, and the
/// next look goes by what the last poll had of the stub. With no poll since the start, it goes by nothing, till the next.
#[test]
fn an_off_file_set_normal_while_away_is_missing_beside_another_that_is() {
    use Step::*;
    let (gone, delete, other) = (DestinationGone { pack: 0 }, DeleteFile { pack: 0, file: 0 }, DeleteFile { pack: 0, file: 1 });
    let (back, put_back) = (DestinationBack { pack: 0 }, PutBack { pack: 0, file: 1 });
    let with = |then: &[Step]| [&with_a_stub()[..], then].concat();
    let both = with(&[gone.clone(), NORMAL, delete.clone(), other.clone(), back.clone()]);
    // The other put back, it's still missing.
    ends(&[&both[..], std::slice::from_ref(&put_back)].concat(), &Status::MissingFiles);
    ends(&[&both[..], &[Kill, put_back]].concat(), &Status::MissingFiles);
    // Deleted once the drive is back after the quit: missing from the next start on.
    let later = with(&[gone, NORMAL, Restart, other, back, delete]);
    ends(&later, &Status::MissingFiles);
    ends(&[&later[..], &[Restart]].concat(), &Status::MissingFiles);
}

/// #1532 one step earlier: set Normal with the drive there, which goes during the check that follows. The quit writes back
/// what was polled before the check. A file missing already stays so however its Check was cut short: only
/// one that ends gets it from nothing (#1673).
#[test]
fn a_file_whose_check_the_drive_cut_short_is_missing_after_a_quit() {
    use Step::*;
    let (delete, back) = (DeleteFile { pack: 0, file: 0 }, DestinationBack { pack: 0 });
    let cut = |check: Step| [delete.clone(), HoldChecks, check, DestinationGone { pack: 0 }, ReleaseChecks];
    for (before, back_or_crashed) in [
        ([&with_a_stub()[..], &cut(NORMAL)].concat(), Status::Downloading),
        ([&with_a_stub()[..1], &cut(Check(0))].concat(), Status::MissingFiles),
    ] {
        ends(&[&before[..], &[Restart, back.clone()]].concat(), &Status::MissingFiles);
        ends(&[&before[..], std::slice::from_ref(&back)].concat(), &back_or_crashed);
        ends(&[&before[..], &[Kill, back.clone()]].concat(), &back_or_crashed);
    }
    // Nothing was had of one in the Trash: the check goes on in full.
    let trashed = [TrashFiles { id: 0, files: vec![0] }, HoldChecks, NORMAL, DestinationGone { pack: 0 }, ReleaseChecks];
    ends(&[&with_a_stub()[..1], &trashed, &[Restart, HoldChecks, back]].concat(), &Status::Checking);
}

/// #773: the person's file in the torrent's place, half of it the torrent's, deleted while its drive is away. Nothing else
/// changed, so the torrent resumes with no check once the drive is back and downloads its own (rules 3 and 10). The model
/// still took that file for one that doesn't match, and had the torrent checked as it went.
#[test]
fn a_persons_file_deleted_while_its_drive_is_away_leaves_nothing_to_check() {
    use Step::*;
    let (gone, delete, back) = (DestinationGone { pack: 0 }, DeleteFile { pack: 0, file: 0 }, DestinationBack { pack: 0 });
    let add = Add { pack: Some(0), paused: false };
    let end = [gone.clone(), delete.clone(), HoldChecks, back.clone()];
    ends(&[&[Edit { pack: 0, file: 0 }, add.clone()], &end[..]].concat(), &Status::Downloading);
    ends(&[&[add.clone(), Edit { pack: 0, file: 0 }, Check(0)], &end[..]].concat(), &Status::Downloading);
    // As it was found.
    let again = [Add { pack: Some(0), paused: true }, Edit { pack: 0, file: 0 }, Remove(0), add.clone()];
    replay(&[&again[..], &end].concat());
    // Still there, it's checked (rule 10).
    ends(&[Edit { pack: 0, file: 0 }, add, gone, HoldChecks, back], &Status::Checking);
}

/// #1613, rule 6: an Off file set Normal and Off again while its drive is away leaves its stub there, as the drive can't be
/// asked to delete it. The file deleted meanwhile, nothing is ever made at its path once the drive is back: not as another
/// file is set Off, nor as the torrent starts again, nor after a start of Phantom's. Normal again, it's downloaded.
#[test]
fn a_stub_left_on_a_drive_that_was_away_has_no_file_made_at_its_own_path() {
    use Step::*;
    let (off, other_off) =
        (SetPriority { id: 0, file: 0, priority: Priority::Off }, SetPriority { id: 0, file: 1, priority: Priority::Off });
    let (gone, delete, back) = (DestinationGone { pack: 0 }, DeleteFile { pack: 0, file: 0 }, DestinationBack { pack: 0 });
    let with = |away: [Step; 3], then: &[Step]| {
        [&with_a_stub()[..], std::slice::from_ref(&gone), &away, std::slice::from_ref(&back), then].concat()
    };
    let away = [NORMAL, delete.clone(), off];
    replay(&with(away.clone(), &[other_off.clone(), Restart, Pause(0), Resume(0)]));
    replay(&with([NORMAL, delete, Undo], &[other_off]));
    ends(&with(away, &[Pause(0), Resume(0), NORMAL]), &Status::Downloading);
}

/// #1673 (`cc eb999125…`): a file deleted by hand is still missing after its Check is cancelled (rule 5), whatever
/// brings its torrent back: only the person's Check gets it from nothing (ADR 0014), and a cancelled one didn't. The
/// Check had dropped the file's note as it began, so the undo's own check had it downloaded again.
#[test]
fn a_file_missing_before_a_cancelled_check_is_still_missing_after_an_undo() {
    use Step::*;
    let cancelled = |id| Burst(vec![DeleteFile { pack: 0, file: 0 }, HoldChecks, Check(id), CancelCheck(id), ReleaseChecks]);
    let undone: [&[Step]; 6] = [
        &[Delete(0), Undo],
        &[Remove(0), Undo],
        &[TrashFiles { id: 0, files: vec![1] }, Undo],
        &[HoldTrash, Delete(0), Undo, ReleaseTrash],
        &[HoldTrash, Delete(0), Undo, Restart],
        &[HoldTrash, Delete(0), Undo, Kill],
    ];
    for then in undone {
        ends(&[&[Add { pack: Some(0), paused: false }, cancelled(0)], then].concat(), &Status::MissingFiles);
    }
    // As it was found.
    replay(&[
        LastFirst(Box::new(Add { pack: Some(1), paused: false })),
        Add { pack: Some(0), paused: false },
        cancelled(1),
        Move(1),
        HoldTrash,
        Delete(1),
        Undo,
        LastFirst(Box::new(Restart)),
    ]);
}

/// #773 (`cc d69c06b5…`): a file replaced by hand and its torrent deleted at once, while another torrent's undone
/// Delete waits to put its files back. The Delete is decided while the check of the replaced file runs, as with
/// nothing waiting: the file isn't noted yet, so it's the person's and stays (rules 1 and 8). The model had the check
/// over first, and the file in the Trash with the rest.
#[test]
fn a_delete_at_once_after_a_file_is_replaced_leaves_it_while_another_torrent_is_put_back() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Add { pack: Some(1), paused: false },
        HoldTrash,
        Delete(0),
        Undo,
        AtOnce(vec![PutBack { pack: 1, file: 0 }, Delete(1)]),
        ReleaseTrash,
    ]);
}

/// #1704: ⌘Z of a Move to Trash sends the torrent's new copy at the path to the Trash first, and the
/// Trash refusing it, the old one stays in the Trash (rule 9); the model had it back.
#[test]
fn a_new_copy_the_trash_refuses_keeps_the_old_one_in_the_trash() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        TrashFiles { id: 0, files: vec![2] },
        SetPriority { id: 0, file: 2, priority: Priority::High },
        Refuse(Some((0, Some(2)))),
        Undo,
        Undo,
    ]);
}

/// #1704, the undo cut short: the gate holds it after the file the Trash refused, so the other file of the
/// Move to Trash isn't back yet, and a crash there leaves it in the Trash.
#[test]
fn an_undo_cut_short_at_a_file_the_trash_refuses_puts_nothing_back() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        TrashFiles { id: 0, files: vec![1, 2] },
        SetPriority { id: 0, file: 2, priority: Priority::High },
        Refuse(Some((0, Some(2)))),
        Undo,
        UndoCutShort,
    ]);
}

/// #1672 (`cc ea9515bf…`): a Delete undone as the service quits, of a torrent with a file moved by hand. The check its
/// rollback asks for never runs, so nothing is saved of the pieces, and the next add checks them all (rule 10): with the
/// file found again by a Place a crash cut short, the torrent has every file. The model had that check end, without it.
#[test]
fn a_file_moved_by_hand_is_had_once_its_place_is_finished_after_an_undone_delete_and_a_quit() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: true },
        MoveAside { pack: 0, file: 1 },
        Burst(vec![HoldTrash, Delete(0)]),
        Undo,
        Restart,
        PlaceCrashed { id: 0, files: vec![1], once_moved: true },
    ]);
    // As it was found.
    replay(&[
        Add { pack: Some(0), paused: true },
        Burst(vec![
            MoveAside { pack: 0, file: 1 },
            PutAside { pack: 0, file: 2, what: OnDisk::Other },
            Place { id: 0, files: vec![2], choice: None },
        ]),
        Burst(vec![HoldTrash, Delete(0)]),
        LastFirst(Box::new(Undo)),
        LastFirst(Box::new(Ticked { at: 1, step: Box::new(Restart) })),
        PlaceCrashed { id: 0, files: vec![1], once_moved: true },
    ]);
}

/// #1532's count after a cancelled Check too (`cc c19f25c5…`): an Off file set Normal from its stub starts one, and
/// Cancel check puts back the Missing files it came from (rule 5), with what the last poll had of the stub. With nothing at
/// its path, that file is listed missing beside the other. Seeding before, it's added back without what the stub had, and
/// downloaded.
#[test]
fn an_off_file_set_normal_beside_a_missing_one_is_missing_once_its_check_is_cancelled() {
    use Step::*;
    let (delete, other) = ([DeleteFile { pack: 0, file: 0 }], DeleteFile { pack: 0, file: 1 });
    let cancelled = [HoldChecks, NORMAL, CancelCheck(0), ReleaseChecks];
    let with = |then: &[Step]| [&with_a_stub()[..], &delete, then, &cancelled].concat();
    let missing = with(&[other]);
    let then = |then: &[Step]| [&missing[..], then].concat();
    let lists = [
        // As it was found, but for its `AtOnce`: the Move leaves the edited file at the old place.
        [&with_a_stub()[..], &[Move(0), DeleteFile { pack: 0, file: 1 }], &cancelled].concat(),
        then(&[PutBack { pack: 0, file: 1 }]),
        then(&[Restart, PutBack { pack: 0, file: 1 }]),
        then(&[Resume(0)]),
        with(&[Edit { pack: 0, file: 1 }, Check(0)]),
        with(&[]),
    ];
    for steps in lists {
        replay(&steps);
    }
}

/// `cc 15debcd6…`: librqbit checks three torrents of a drive at once, and one it no longer has ends its check at the next
/// piece. The harness held those a refused Delete ended at the gate: they kept all three places, and the torrent added back
/// by Cancel check never got one.
#[test]
fn a_held_check_a_refused_delete_ended_keeps_no_torrent_from_its_check() {
    use Step::*;
    let ended = |then: &[Step]| {
        let add = |pack| Add { pack: Some(pack), paused: false };
        let ended = [add(1), add(0), HoldChecks, Check(0), Refuse(Some((1, None))), Delete(0), Delete(0)];
        replay(&[&ended, then].concat());
    };
    ended(&[CancelCheck(0)]);
    ended(&[Delete(0), CancelCheck(0), ReleaseChecks]);
    // Another torrent's, on the same drive.
    ended(&[Check(1), CancelCheck(1), ReleaseChecks]);
}

/// #773 (`cc d88bfab1…`): a Remove notes no file, so one edited just before it is read again as ⌘Z adds the
/// torrent back (rules 2 and 10), and stays as it is.
#[test]
fn a_file_edited_just_before_a_remove_is_read_again_as_undo_brings_it_back() {
    use Step::*;
    replay(&[
        Put { pack: 1, file: 0, what: OnDisk::Half },
        Add { pack: Some(1), paused: false },
        AtOnce(vec![Edit { pack: 1, file: 0 }, Remove(0)]),
        Undo,
    ]);
}

/// #773 (`cc 312278ed…`): a Move to Trash takes a file already Off, read and found not the torrent's: the
/// torrent is taken out for it first (rule 6), so its missing file is made only once the move ends. Set Off by
/// the move itself, it was never read: the missing file is made at once.
#[test]
fn a_torrent_starts_beside_a_held_move_to_trash_unless_a_file_read_before_takes_it_out() {
    use Step::*;
    let off = SetPriority { id: 0, file: 1, priority: Priority::Off };
    for before in [vec![off], Vec::new()] {
        let mut steps = vec![
            DeleteFile { pack: 0, file: 2 },
            Edit { pack: 0, file: 0 },
            Add { pack: Some(0), paused: false },
            HoldTrash,
            Overwrite { pack: 0, file: 1 },
        ];
        steps.extend(before);
        steps.extend([TrashFiles { id: 0, files: vec![0, 1] }, ReleaseTrash]);
        replay(&steps);
    }
}

/// #773 (`cc b522b591…`): a Move to Trash frees a torrent from Files don't match while another file of it was
/// replaced: the file that went is a stub all the same (rule 6), so what's put back at its path is the person's.
#[test]
fn a_file_put_back_after_a_move_to_trash_that_freed_its_torrent_is_the_persons() {
    use Step::*;
    replay(&[
        Add { pack: Some(0), paused: false },
        Burst(vec![Edit { pack: 0, file: 1 }, Check(0)]),
        Burst(vec![MoveAside { pack: 0, file: 1 }, Place { id: 0, files: vec![2], choice: None }]),
        TrashFiles { id: 0, files: vec![0] },
        EmptyTrash,
        Remove(0),
        Add { pack: Some(0), paused: false },
        Put { pack: 0, file: 0, what: OnDisk::Junk },
        TrashFiles { id: 1, files: vec![1] },
        AtOnce(vec![PutBack { pack: 0, file: 1 }, Check(1)]),
    ]);
}
