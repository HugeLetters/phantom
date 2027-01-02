//! Phantom's record of each torrent (#45): the source of truth, from which the engine adds it to
//! librqbit itself, at a start too. Kept in a database in the data dir (`records.db`, #243): a row
//! per torrent, by info hash, with its record (id, name, destination, trackers, the files it gets,
//! whether it's wanted running, and what's under way on it) and its .torrent, once its info arrived;
//! and the next id to give.
//!
//! [`Saved`] is a record as its row and `undo.json` keep it; [`Record`] one parsed from it, with its
//! info, which the engine works with.
//!
//! [`Store::save`] is given every record, as the engine has them, and writes what changed since
//! the last save, as one transaction: each record that changed, its .torrent with it the first
//! time it has one, and a row for each that went deleted. So a write-ahead step (a Delete's files
//! and each item it moved, a let-go's, a move's: its [`RecordPhase`]) rewrites only its torrent's row, and a
//! crash leaves the database as one save or the one before, never between: as the whole-file
//! rewrite through a rename did before.
//!
//! A database that can't be read (not one, damaged, or of another shape) is kept aside as it was,
//! `records.invalid.db`, and the service starts with none, which the log says and the app is told ([`Loaded::set_aside`]). A row whose record
//! can't be read is moved out of the database into `records.unreadable.json` (numbered, never over one kept
//! before, synced before the row goes; if that can't be written the row stays and is told of again next
//! start), and the app is told its name ([`Loaded::unreadable_records`]); one whose .torrent
//! can't be read keeps its record, as it was, listed as an error until a check reads it. Nothing
//! that can't be read is deleted.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use proto::{AbsolutePath, FilePath, Priority, TorrentId};
use serde::{Deserialize, Serialize};
use tracing::warn;

use lifecycle::{Phase, Wants};

use super::inside::{Inside, Outside, joined};
use super::notes::Note;
use super::trash::{self, Trashed};
use super::undo::Stash;

const FILE: &str = "records.db";
/// Phantom's folder in a destination: the stubs, and any other file of Phantom's own beside the
/// torrent's ([`Record::phantom_folder`]). Never in a torrent's own folder.
pub const PHANTOM: &str = ".phantom";
/// The folder of a torrent's stubs in its Phantom's folder ([`Record::stub_path`]).
pub const STUBS: &str = "stubs";
/// A database that couldn't be read, kept as it was (with a number when one is there already).
const INVALID: &str = "records.invalid";
/// What rows whose record can't be read are kept in, with a number if one was kept before.
const UNREADABLE: &str = "records.unreadable";

/// How long a statement waits for another connection's lock. Short in tests, which hold one longer.
const BUSY_TIMEOUT: std::time::Duration =
    if cfg!(test) { std::time::Duration::from_millis(300) } else { std::time::Duration::from_secs(10) };

/// The tables, made in one transaction with the first id to give.
const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS torrents (
        info_hash TEXT PRIMARY KEY NOT NULL,
        record TEXT NOT NULL,
        torrent BLOB
    ) STRICT;
    CREATE TABLE IF NOT EXISTS ids (
        one INTEGER PRIMARY KEY CHECK (one = 1),
        next_id INTEGER NOT NULL
    ) STRICT;
    INSERT OR IGNORE INTO ids (one, next_id) VALUES (1, 0);
";

/// The ids given so far, and the database the records are kept in.
pub struct Store {
    path: PathBuf,
    /// librqbit's session folder.
    session: PathBuf,
    conn: libsql::Connection,
    next_id: TorrentId,
    /// What the database holds, as last written: what [`Store::save`] compares the records with.
    written: Mutex<Written>,
    /// The next save fails after this many of its statements, as on a full disk, and rolls back.
    #[cfg(test)]
    fails_after: Mutex<Option<usize>>,
}

/// What the database holds of the records this store loaded or wrote.
#[derive(Debug, Default, Clone, PartialEq)]
struct Written {
    next_id: TorrentId,
    /// By info hash: each record as written, and whether its row has its .torrent.
    rows: BTreeMap<String, Row>,
}

#[derive(Debug, Clone, PartialEq)]
struct Row {
    record: String,
    torrent: bool,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store").field("path", &self.path).field("next_id", &self.next_id).finish_non_exhaustive()
    }
}

/// A torrent's record as it's kept, in its row of the database and in `undo.json` (an entry that
/// brings a torrent back).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Saved {
    pub id: TorrentId,
    /// From the magnet's `dn=`, the .torrent, or its info once it arrived.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The name it has on disk, once a Rename gave it one other than its info's (#331): a torrent
    /// that is a file's file, one that is a folder's own folder. None: as its info names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_disk: Option<String>,
    /// The folder the torrent's files go into; a torrent that is a folder has its own inside it.
    /// Given by the add.
    pub destination: AbsolutePath,
    /// The trackers it names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trackers: Vec<String>,
    /// The files it gets (every one not Off), by index; `None`: every one, until a priority changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal: Option<BTreeSet<usize>>,
    /// The files it gets set High or Low, by index (#10); the others it gets are Normal.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ranks: BTreeMap<usize, Rank>,
    /// Run or stop, as the user last said (or stopped at a seeding limit): kept whenever it changes.
    pub wants: Wants,
    /// What it did in its seeding round ([`lifecycle::seeding`]): librqbit forgets what it
    /// uploaded at every stop. Kept at the regular size check (its time alone, once a minute) and when the
    /// service stops.
    pub round: lifecycle::seeding::Round,
    /// What librqbit had of each file, by index, as its phase last changed, at the regular size check
    /// or as the service stopped:
    /// the first size check at the next start, before librqbit has it again, judges its files by it
    /// where librqbit's saved pieces are gone (they go as it's taken out). None: nothing is known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub had: Vec<u64>,
    /// How it rests, or what's under way on it that a start finishes or goes on with.
    pub phase: RecordPhase,
    /// Which file at each path is the torrent's, by index, and why (#374, [`Note`]): saved with the
    /// rest of the record, so it outlasts a restart, and kept with it for Undo.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub notes: BTreeMap<usize, Note>,
    /// Its files set Off whose torrent's file is a stub in Phantom's folder (rule 6): the file at the
    /// file's own path isn't the torrent's (changed since noted, gone, or never there), so librqbit reads
    /// and writes the stub instead ([`Record::stub_path`]), and the person's file is never touched.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub stubs: BTreeSet<usize>,
    /// Its files placed away from their info's paths by Move to Folder… or Rename… (#358), by
    /// librqbit's index: each one's path inside the torrent's own folder, which a Move or Rename of the
    /// torrent carries along. Sparse: a file not in it is where its info puts it. Never set for a
    /// torrent that is a file ([`Info::is_file`]), which has no folder ([`Record::file_path`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layout: BTreeMap<usize, FilePath>,
}

/// A move under way, as the record keeps it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Moving {
    /// What moves, from where to where.
    pub plan: super::moving::Plan,
    /// The torrent kept aside as it was taken out of librqbit: the pieces it had come back with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stash: Option<Stash>,
    /// Every file is in the new destination, which the record names now: what's left is putting
    /// them in place and removing the old.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub placed: bool,
    /// Every file has taken its place there, written ahead before any original is removed: from
    /// then on the move never goes back, and a start after a crash goes straight on removing the
    /// old. Each move's own: a new one starts without it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub landed: bool,
    /// The name it has on disk before and after, when the move gives it a new one (a Rename,
    /// #331): the record's `on_disk` is `now` from where `destination` names the new one, `was`
    /// before (none: its info's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names: Option<Names>,
    /// Where its files are placed in its own folder before and after, when the move places them (a
    /// Place, #358): the record's `layout` is `now` from where `placed` is saved, `was` before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layouts: Option<Layouts>,
}

impl Moving {
    /// Whether it can go neither on nor back till a drive of it is plugged in again: the new one alone while
    /// its files take their places, which needs nothing of the old one.
    pub fn waits(&self) -> bool {
        self.plan.away(self.placed && !self.landed)
    }
}

/// The maps a Place takes a torrent's files from and to ([`Record::layout`]'s).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Layouts {
    pub was: BTreeMap<usize, FilePath>,
    pub now: BTreeMap<usize, FilePath>,
}

/// The names on disk a move takes a torrent from and to ([`Record::on_disk`]'s: none is its info's).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Names {
    pub was: Option<String>,
    pub now: Option<String>,
}

/// A torrent's record: what Phantom knows of it, which librqbit gets it from. Which files were missing
/// isn't kept: a start finds them again, and what's at their paths is the gate's to judge (ADR 0014).
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub info_hash: String,
    pub id: TorrentId,
    /// Its name: the magnet's `dn=` or the .torrent's, then its info's.
    pub name: Option<String>,
    /// The name a Rename gave it on disk (#331), when it isn't its info's.
    pub on_disk: Option<String>,
    pub destination: AbsolutePath,
    /// Its info, once it arrived.
    pub info: Option<Info>,
    pub trackers: Vec<String>,
    /// The files it gets (every one not Off), by index.
    pub gets: Gets,
    /// Those of them set High or Low: the others are Normal ([`Record::priority`]).
    pub ranks: BTreeMap<usize, Rank>,
    pub wants: Wants,
    pub round: lifecycle::seeding::Round,
    pub had: Vec<u64>,
    /// How it rests, or what's under way on it that a start finishes or goes on with.
    pub phase: RecordPhase,
    pub notes: BTreeMap<usize, Note>,
    pub stubs: BTreeSet<usize>,
    pub layout: BTreeMap<usize, FilePath>,
}

/// How a torrent rests, or what's under way on it, as its record keeps it: one state, so no two that
/// can't be together are saved together (#528). A start rebuilds its lifecycle phase from it
/// (`Actor::new`), and every event projects the phase back onto it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
// Tagged outside (`{"whole": {..}}`): one tagged inside is read through serde's buffer, which can't read
// a map with number keys back (a Place's `layouts`).
#[serde(rename_all = "snake_case")]
pub enum RecordPhase {
    /// In the list, nothing of it in the Trash.
    Whole {
        /// Its check was cancelled and nothing has checked it since ([`Phase::Unchecked`](lifecycle::Phase::Unchecked)):
        /// it comes back so at start, not Ready with progress nobody checked.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unchecked: bool,
        /// Letting go of its files set Off and gone from their paths (rule 6, `actor/letgo.rs`): set before
        /// the torrent leaves librqbit, cleared once it's back without their pieces. A start that finds it
        /// set checks the torrent in full.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        letting_go: bool,
        /// Its files moving to a new destination (#24), written ahead of each step: a start finishes
        /// one past the point where `destination` names the new one, and restores one before it. One
        /// that waits for a drive ([`Moving::waits`]) stays till the drive is back.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        moving: Option<Moving>,
    },
    /// A Delete under way, written ahead as it becomes Deleting: a start finishes it on `files`, what's
    /// still at their paths. None left: every file went, and only the row's going was cut short
    /// ([`Phase::Deleted`](lifecycle::Phase::Deleted)).
    Deleting {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<PathBuf>,
        /// What it moved to the Trash so far, and where each went there, recorded as each goes, for Undo.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        trashed: Vec<Trashed>,
        /// The torrent kept aside for Undo, from before its first Delete: what librqbit had of it while
        /// it was whole.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stash: Option<Stash>,
        /// It was Unchecked: Undo brings it back so.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unchecked: bool,
    },
    /// What a Delete couldn't move to the Trash, while the torrent waits for it to be tried again
    /// ([`Phase::DeleteFailed`](lifecycle::Phase::DeleteFailed)): it comes back so at start, with what
    /// went and its stash kept for Undo, as [`RecordPhase::Deleting`]'s.
    DeleteFailed {
        kept: Vec<proto::Kept>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        trashed: Vec<Trashed>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stash: Option<Stash>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unchecked: bool,
    },
}

impl Default for RecordPhase {
    fn default() -> Self {
        Self::Whole { unchecked: false, letting_go: false, moving: None }
    }
}

impl RecordPhase {
    /// Whether it comes back Unchecked, at a start or by Undo.
    pub fn unchecked(&self) -> bool {
        match self {
            Self::Whole { unchecked, .. } | Self::Deleting { unchecked, .. } | Self::DeleteFailed { unchecked, .. } => *unchecked,
        }
    }

    /// Whether it's letting go of its files set Off and gone (rule 6).
    pub fn letting_go(&self) -> bool {
        matches!(self, Self::Whole { letting_go: true, .. })
    }

    /// The move under way, or waiting for a drive.
    pub fn moving(&self) -> Option<&Moving> {
        match self {
            Self::Whole { moving, .. } => moving.as_ref(),
            Self::Deleting { .. } | Self::DeleteFailed { .. } => None,
        }
    }

    /// [`RecordPhase::moving`], to change. A Delete has none.
    pub fn moving_mut(&mut self) -> Option<&mut Moving> {
        match self {
            Self::Whole { moving, .. } => moving.as_mut(),
            Self::Deleting { .. } | Self::DeleteFailed { .. } => None,
        }
    }

    /// As it's left once its torrent's lifecycle is `phase`, after every event. What a Delete left is kept
    /// across restarts, and librqbit's storage for it touches nothing meanwhile: restoring it would make
    /// the trashed files again, empty. What a Delete under way is about to trash is set by
    /// [`RecordPhase::delete`], kept while it's Deleting, and forgotten once it's over. What Undo
    /// needs of a Delete (what it moved, the torrent kept aside) is kept until it's over: a Delete that
    /// moved nothing leaves nothing to undo. Unchecked is kept through a Delete and a move, which Undo
    /// may take back (#150): it comes back Unchecked too. A let-go and a move are their own
    /// operations' to set and clear.
    pub fn settle(&self, phase: &Phase) -> Self {
        let unchecked = if *phase == Phase::Deleted { self.unchecked() } else { phase.unchecked() };
        let (trashed, stash) = (self.trashed().to_vec(), self.stash().cloned());
        let whole = || match self {
            Self::Whole { letting_go, moving, .. } => Self::Whole { unchecked, letting_go: *letting_go, moving: moving.clone() },
            Self::Deleting { .. } | Self::DeleteFailed { .. } => Self::Whole { unchecked, letting_go: false, moving: None },
        };
        match phase {
            Phase::DeleteFailed { kept, .. } => Self::DeleteFailed { kept: kept.clone(), trashed, stash, unchecked },
            Phase::Deleting { .. } | Phase::Deleted => match self {
                // A Delete of one without info: nothing to trash, nothing kept of it.
                Self::Whole { .. } => whole(),
                Self::Deleting { files, .. } if matches!(phase, Phase::Deleting { .. }) => {
                    Self::Deleting { files: files.clone(), trashed, stash, unchecked }
                }
                Self::Deleting { .. } | Self::DeleteFailed { .. } => Self::Deleting { files: Vec::new(), trashed, stash, unchecked },
            },
            Phase::FetchingInfo
            | Phase::FetchFailed { .. }
            | Phase::CheckDue { .. }
            | Phase::Checking { .. }
            | Phase::Ready
            | Phase::Unchecked
            | Phase::FilesDontMatch { .. }
            | Phase::DestinationUnavailable { .. }
            | Phase::Error { .. }
            | Phase::Moving { .. } => whole(),
        }
    }

    /// A Delete begins on `files`, written ahead with it, or a Delete again (one that failed, or one a
    /// crash cut short, at start): what it moved before and the torrent kept aside stay. A move waiting
    /// for its drive is dropped, as a Remove drops it (#528): what it copied stays where it went. What it
    /// was, for a Delete refused to put back.
    pub fn delete(&mut self, files: Vec<PathBuf>) -> Self {
        let (trashed, stash, unchecked) = (self.trashed().to_vec(), self.stash().cloned(), self.unchecked());
        std::mem::replace(self, Self::Deleting { files, trashed, stash, unchecked })
    }

    /// Its Delete under way moved `item` to the Trash: whether that's news to it. Two of the same path
    /// are two items: a file a partial Delete moved, and the one written there by hand that a Delete
    /// again moved (#677).
    pub fn went(&mut self, item: Trashed) -> bool {
        match self {
            Self::Deleting { trashed, .. } | Self::DeleteFailed { trashed, .. } if !trashed.contains(&item) => {
                trashed.push(item);
                true
            }
            Self::Whole { .. } | Self::Deleting { .. } | Self::DeleteFailed { .. } => false,
        }
    }

    /// Its Delete under way keeps `stash` aside for Undo, unless one before it did: what librqbit had
    /// of it while it was whole.
    pub fn keep_aside(&mut self, stash: Option<Stash>) {
        if let Self::Deleting { stash: kept @ None, .. } = self {
            *kept = stash;
        }
    }

    /// What its Deletes moved stays in the Trash but `trashed`, an undo having put the rest back: whether
    /// it had any there.
    pub fn put_back(&mut self, trashed: Vec<Trashed>) -> bool {
        match self {
            Self::Deleting { trashed: was, .. } | Self::DeleteFailed { trashed: was, .. } => {
                *was = trashed;
                true
            }
            Self::Whole { .. } => false,
        }
    }

    /// Its let-go begins (rule 6): set before the torrent leaves librqbit.
    pub fn let_go(&mut self) {
        if let Self::Whole { letting_go, .. } = self {
            *letting_go = true;
        }
    }

    /// Its let-go is over, or a start found it cut short: whether it was letting go.
    pub fn let_go_ended(&mut self) -> bool {
        match self {
            Self::Whole { letting_go, .. } => std::mem::take(letting_go),
            Self::Deleting { .. } | Self::DeleteFailed { .. } => false,
        }
    }

    /// Puts `moving` in its place, a move under way or none: what was there before. A Delete has none
    /// to put (none is begun on one), and keeps none.
    pub fn set_moving(&mut self, moving: Option<Moving>) -> Option<Moving> {
        match self {
            Self::Whole { moving: was, .. } => std::mem::replace(was, moving),
            Self::Deleting { .. } | Self::DeleteFailed { .. } => None,
        }
    }

    /// What its Deletes moved to the Trash: none while it's whole.
    pub fn trashed(&self) -> &[Trashed] {
        match self {
            Self::Whole { .. } => &[],
            Self::Deleting { trashed, .. } | Self::DeleteFailed { trashed, .. } => trashed,
        }
    }

    /// The torrent kept aside for Undo before its first Delete: none while it's whole.
    pub fn stash(&self) -> Option<&Stash> {
        match self {
            Self::Whole { .. } => None,
            Self::Deleting { stash, .. } | Self::DeleteFailed { stash, .. } => stash.as_ref(),
        }
    }

    /// A torrent off the list, or one in it, whose Delete is undone back to how the Delete that failed
    /// before it left it, `kept` being what that one couldn't move (none: there was none): what this
    /// one moved, and the torrent kept aside, stay for the undo to put back and to tell what's whole.
    pub fn failed_before(&self, kept: Vec<proto::Kept>) -> Self {
        let (trashed, stash, unchecked) = (self.trashed().to_vec(), self.stash().cloned(), self.unchecked());
        match kept.is_empty() {
            true => Self::Deleting { files: Vec::new(), trashed, stash, unchecked },
            false => Self::DeleteFailed { kept, trashed, stash, unchecked },
        }
    }

    /// As it comes back by the undo of a Remove (`delete` false) or a Delete, `items` back from the
    /// Trash: a Delete's whole again, unless one that failed before it still has items in the Trash;
    /// then partly deleted, as that one left it. A Remove's as it was.
    pub fn comes_back(self, items: &[Trashed], delete: bool) -> Self {
        let whole = |unchecked| Self::Whole { unchecked, letting_go: false, moving: None };
        match self {
            Self::DeleteFailed { kept, mut trashed, stash, unchecked } => {
                trashed.retain(|t| !items.contains(t));
                match delete && trashed.is_empty() {
                    true => whole(unchecked),
                    false => Self::DeleteFailed { kept, trashed, stash, unchecked },
                }
            }
            Self::Deleting { unchecked, .. } if delete => whole(unchecked),
            Self::Deleting { files, mut trashed, stash, unchecked } => {
                trashed.retain(|t| !items.contains(t));
                Self::Deleting { files, trashed, stash, unchecked }
            }
            whole @ Self::Whole { .. } => whole,
        }
    }
}

/// A priority that orders a file among those its torrent gets.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Rank {
    High,
    Low,
}

/// The files a torrent gets (every one not Off).
#[derive(Debug, Clone, PartialEq)]
pub enum Gets {
    /// Every one, until a priority changes: as many as its info has, once it's known.
    Every,
    Only(BTreeSet<usize>),
}

/// A torrent's info, parsed once from its .torrent: its files, in librqbit's order and as librqbit
/// names them.
#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    pub bytes: Arc<[u8]>,
    /// The torrent is a file, straight in its destination: its info has BEP 3's `length`. Otherwise it's a
    /// folder, however many files it holds, one too: its info has a list of `files` (#1426).
    pub is_file: bool,
    pub files: Vec<FileOf>,
    pub piece_length: u32,
    /// Its own name, if it has one.
    pub name: Option<String>,
}

/// A file of a torrent, as its info has it.
#[derive(Debug, Clone, PartialEq)]
pub struct FileOf {
    /// What its path is made of, as the torrent has it: a stranger's words, so no path by themselves ([`FileOf::path`]).
    pub names: Vec<String>,
    pub len: u64,
    /// BEP 47 padding, which only aligns the others and is never written.
    pub padding: bool,
    /// The pieces it's in.
    pub pieces: Range<u32>,
}

impl FileOf {
    /// Inside the torrent's own folder (or the destination, for a torrent that is a file).
    pub fn path(&self) -> PathBuf {
        joined(&self.names)
    }
}

impl Info {
    /// Each file's bytes in pieces it shares with other files, by index: those not wholly its own,
    /// which librqbit can't have without the others (a hard link complete but for them still seeds).
    pub fn shared_bytes(&self) -> Vec<u64> {
        let (piece, total) = (u64::from(self.piece_length.max(1)), self.files.iter().map(|f| f.len).sum::<u64>());
        let mut offset = 0;
        self.files
            .iter()
            .map(|f| {
                let (start, end) = (offset, offset + f.len);
                offset = end;
                // Its own pieces: from the first that starts in it to the last that ends in it (the
                // torrent's last ends with it).
                let own_end = if end == total { end } else { end / piece * piece };
                f.len - own_end.saturating_sub(start.div_ceil(piece) * piece).min(f.len)
            })
            .collect()
    }

    /// The pieces that hold a byte of any of `files`, by index: each file's, as `[start, end)`.
    pub fn pieces_of(&self, files: &BTreeSet<usize>) -> Vec<(u32, u32)> {
        files.iter().filter_map(|&i| self.files.get(i)).map(|f| (f.pieces.start, f.pieces.end)).collect()
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let torrent = librqbit::torrent_from_bytes(bytes)?;
        let info = torrent.info.data.validate()?;
        // Each part of a file's path is one name: none leads out of the torrent's folder.
        let leads_out = |part: &str| part == ".." || part.contains(std::path::is_separator);
        if info.iter_file_details().any(|f| f.filename.iter_components().any(|part| leads_out(&part))) {
            anyhow::bail!("a file's path leads out of its folder");
        }
        // As librqbit decodes it (it guesses the encoding), for it names the folder it adds the files to (#1157).
        let name = info.name().map(|n| n.into_owned());
        let files = info
            .iter_file_details_ext()
            .map(|f| FileOf {
                // A `.` but the first, and an empty one, name no folder.
                names: f
                    .details
                    .filename
                    .iter_components()
                    .enumerate()
                    .filter(|(n, name)| !name.is_empty() && (*n == 0 || name != "."))
                    .map(|(_, name)| name.into_owned())
                    .collect(),
                len: f.details.len,
                padding: f.details.attrs().padding,
                pieces: f.pieces.clone(),
            })
            .collect();
        // librqbit takes no info with both, or neither.
        let is_file = info.info().files.is_none();
        Ok(Self { bytes: bytes.into(), is_file, files, piece_length: info.lengths().default_piece_length(), name })
    }

    /// librqbit's index of the file clients number `shown`: they count the files without padding.
    pub fn lib_index(&self, shown: usize) -> Option<usize> {
        self.files.iter().enumerate().filter(|(_, f)| !f.padding).map(|(i, _)| i).nth(shown)
    }

    /// Every file, by index: what a torrent gets until a priority changes.
    pub fn all(&self) -> BTreeSet<usize> {
        (0..self.files.len()).collect()
    }

    /// Whether it can be added, its magnet's name `magnet_name`; why not, if it can't: it has no place of its
    /// own in a destination ([`Info::place`]), or a path of it takes a name of Phantom's own there
    /// ([`super::storage::phantoms`]), a move's staging, which it would share.
    pub fn addable(&self, magnet_name: Option<&str>) -> Result<(), String> {
        self.usable(self.place(magnet_name))
    }

    /// Whether it can be at `place`, one of its own in a destination ([`Info::addable`]); why not, if it can't.
    pub fn usable(&self, place: Result<Inside, Outside>) -> Result<(), String> {
        let place = place.map_err(|why| why.to_string())?;
        let mut paths = self.files.iter().map(|f| if self.is_file { place.as_path().to_owned() } else { place.as_path().join(f.path()) });
        match paths.find(|p| p.components().any(|c| super::storage::phantoms(c.as_os_str()))) {
            Some(path) => Err(format!("{} takes the name of a folder of Phantom's own", path.display())),
            None => Ok(()),
        }
    }

    /// Where its info puts it in its destination: the file it is, or its own folder. A folder is called its
    /// name, else the magnet's `magnet_name`, else the stem of its longest file; padding, which is never
    /// written, names none. As librqbit names one, but for a folder of one file, which librqbit gives none
    /// (#1426).
    pub fn place(&self, magnet_name: Option<&str>) -> Result<Inside, Outside> {
        if let Some(name) = self.called(magnet_name) {
            return Inside::new(name);
        }
        let stems =
            self.files.iter().filter(|f| !f.padding).filter_map(|f| Some((f.len, Inside::new(f.path().file_stem()?.to_str()?).ok()?)));
        stems.max_by_key(|(len, _)| *len).map(|(_, stem)| stem).ok_or(Outside::Nameless)
    }

    /// What [`Info::place`] is called, as its info or its magnet has it: none if it's called by its longest file.
    pub fn called<'a>(&'a self, magnet_name: Option<&'a str>) -> Option<&'a str> {
        match self.is_file {
            true => self.files.first()?.names.first().map(String::as_str),
            false => self.name.as_deref().or(magnet_name).filter(|name| !name.is_empty()),
        }
    }

    /// [`Info::place`], or under `on_disk`, the name a Rename gave it, if one did.
    fn placed(&self, on_disk: Option<&str>, name: Option<&str>) -> Result<Inside, Outside> {
        on_disk.map_or_else(|| self.place(name), Inside::new)
    }
}

#[cfg(test)]
impl Saved {
    /// One of a torrent that's still fetching info.
    pub fn sample() -> Self {
        let destination = proto::platform::test_path("/x");
        Record::new("00".repeat(20), 0, None, destination, Vec::new(), Wants::Stop).saved()
    }
}

impl Record {
    /// `saved`, of torrent `info_hash`, with its `info`.
    pub fn parse(info_hash: &str, saved: Saved, info: Option<Info>) -> Self {
        let Saved { id, name, on_disk, destination, trackers, normal, ranks, wants, round, had, phase, notes, stubs, layout } = saved;
        let gets = match normal {
            Some(only) => Gets::Only(only),
            None => Gets::Every,
        };
        Self {
            info_hash: info_hash.to_owned(),
            id,
            name: name.or_else(|| info.as_ref().and_then(|i| i.name.clone())),
            on_disk,
            destination,
            info,
            trackers,
            gets,
            ranks,
            wants,
            round,
            had,
            phase,
            notes,
            stubs,
            layout,
        }
    }

    /// A new torrent's, before its info arrives.
    pub fn new(
        info_hash: String,
        id: TorrentId,
        name: Option<String>,
        destination: AbsolutePath,
        trackers: Vec<String>,
        wants: Wants,
    ) -> Self {
        Self {
            info_hash,
            id,
            name,
            on_disk: None,
            destination,
            info: None,
            trackers,
            gets: Gets::Every,
            ranks: BTreeMap::new(),
            wants,
            round: Default::default(),
            had: Vec::new(),
            phase: RecordPhase::default(),
            notes: BTreeMap::new(),
            stubs: BTreeSet::new(),
            layout: BTreeMap::new(),
        }
    }

    /// As it's kept.
    pub fn saved(&self) -> Saved {
        Saved {
            id: self.id,
            name: self.name.clone(),
            on_disk: self.on_disk.clone(),
            destination: self.destination.clone(),
            trackers: self.trackers.clone(),
            normal: match &self.gets {
                Gets::Every => None,
                Gets::Only(only) => Some(only.clone()),
            },
            ranks: self.ranks.clone(),
            wants: self.wants,
            round: self.round,
            had: self.had.clone(),
            phase: self.phase.clone(),
            notes: self.notes.clone(),
            stubs: self.stubs.clone(),
            layout: self.layout.clone(),
        }
    }

    /// Starts letting go of its files `files` (by index, rule 6): the flag is set, and their notes go,
    /// as no file at their paths answers to them any more; each is got from nothing, not missing, once
    /// it's Normal again (#374).
    pub fn let_go(&mut self, files: &BTreeSet<usize>) {
        self.notes.retain(|i, _| !files.contains(i));
        self.phase.let_go();
    }

    /// The files it gets (every one not Off), by index; none known before its info.
    pub fn normal(&self) -> BTreeSet<usize> {
        match &self.gets {
            Gets::Only(only) => only.clone(),
            Gets::Every => self.info.as_ref().map(Info::all).unwrap_or_default(),
        }
    }

    /// Whether it gets file `index`.
    pub fn gets(&self, index: usize) -> bool {
        match &self.gets {
            Gets::Only(only) => only.contains(&index),
            Gets::Every => true,
        }
    }

    /// File `index`'s priority.
    pub fn priority(&self, index: usize) -> Priority {
        match (self.gets(index), self.ranks.get(&index)) {
            (false, _) => Priority::Off,
            (true, Some(Rank::High)) => Priority::High,
            (true, None) => Priority::Normal,
            (true, Some(Rank::Low)) => Priority::Low,
        }
    }

    /// Sets its files `indices` to `priority`. Which files it gets changes only as one is set Off, or
    /// to another from Off: High, Normal and Low only order those it gets.
    pub fn set_priority(&mut self, indices: &[usize], priority: Priority) {
        if indices.iter().any(|&i| self.gets(i) != priority.gets())
            && let Some(info) = &self.info
        {
            let set = |i: usize| if indices.contains(&i) { priority.gets() } else { self.gets(i) };
            // Clients choose among the files they see: not the padding.
            let files = info.files.iter().enumerate().filter(|(i, f)| !f.padding && set(*i));
            self.gets = Gets::Only(files.map(|(i, _)| i).collect());
        }
        let rank = match priority {
            Priority::High => Some(Rank::High),
            Priority::Low => Some(Rank::Low),
            Priority::Normal | Priority::Off => None,
        };
        for &i in indices {
            match rank {
                Some(rank) => self.ranks.insert(i, rank),
                None => self.ranks.remove(&i),
            };
        }
    }

    /// The order librqbit downloads its files in, by index: its High ones, its Normal ones, then its
    /// Low ones, by name within each, as librqbit orders files. Those Off aren't in it: librqbit puts
    /// them last, and gets only the pieces they share with files it gets. Empty, librqbit's own
    /// order, while none is High or Low.
    pub fn file_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = if self.ranks.is_empty() { Vec::new() } else { self.normal().into_iter().collect() };
        order.sort_by(|a, b| self.order_key(*a).cmp(&self.order_key(*b)));
        order
    }

    /// Whether `order` is [`Record::file_order`], without sorting it.
    pub fn is_file_order(&self, order: &[usize]) -> bool {
        if self.ranks.is_empty() {
            return order.is_empty();
        }
        order.len() == self.normal().len()
            && order.iter().all(|&i| self.gets(i))
            && order.windows(2).all(|w| self.order_key(w[0]) < self.order_key(w[1]))
    }

    /// What [`Record::file_order`] sorts file `index` by.
    fn order_key(&self, index: usize) -> (Priority, Option<&[String]>, usize) {
        let names = self.info.as_ref().and_then(|info| info.files.get(index)).map(|f| f.names.as_slice());
        (self.priority(index), names, index)
    }

    /// Where it is in its destination by `info`, its own: under the name a Rename gave it, else as its info
    /// says. Every path of it on disk comes from here, whatever its record says: one with no place inside
    /// its destination has none at all, neither the destination nor one beside it (#1426).
    pub fn place_by(&self, info: &Info) -> Result<Inside, Outside> {
        info.placed(self.on_disk.as_deref(), self.name.as_deref())
    }

    /// The folder librqbit puts its files in: for a torrent that is a file its destination, else its own
    /// folder there. None without info, or a place ([`Record::place_by`]).
    pub fn output_folder(&self) -> Option<PathBuf> {
        let location = self.location()?;
        Some(if self.info.as_ref()?.is_file { self.destination.to_path_buf() } else { location })
    }

    /// File `index`, `f`, at its path in its folder ([`Record::output_folder`]): where Move to Folder… or
    /// Rename… placed it (#358), else as its info names it ([`Record::info_path`]).
    pub fn file_path(&self, index: usize, f: &FileOf) -> PathBuf {
        self.layout.get(&index).map_or_else(|| self.info_path(f), FilePath::to_path_buf)
    }

    /// File `f`'s path in its folder as its info names it, wherever it's placed: but of a torrent that is
    /// a file, under the name it has on disk.
    pub fn info_path(&self, f: &FileOf) -> PathBuf {
        match (&self.on_disk, self.info.as_ref().is_some_and(|i| i.is_file)) {
            (Some(renamed), true) => joined(&[renamed]),
            (Some(_) | None, _) => f.path(),
        }
    }

    /// Where it is on disk: the file itself for a torrent that is a file, its own folder otherwise.
    /// None without info, or a place ([`Record::place_by`]).
    pub fn location(&self) -> Option<PathBuf> {
        let place = self.place_by(self.info.as_ref()?).ok()?;
        Some(self.destination.join(place.as_path()))
    }

    /// Its own folder on disk; a torrent that is a file has none.
    pub fn own_folder(&self) -> Option<PathBuf> {
        if self.info.as_ref()?.is_file { None } else { self.location() }
    }

    /// Each of the torrent's files, by index: where librqbit reads and writes it, which notes, size
    /// checks, Move, Delete and rule 10 look at. A file's own path ([`Record::own_paths`]), but a stubbed
    /// one's stub ([`Record::stub_path`]).
    pub fn paths(&self) -> Vec<PathBuf> {
        let mut paths = self.own_paths();
        for &i in &self.stubs {
            if let (Some(path), Some(stub)) = (paths.get_mut(i), self.stub_path(i)) {
                *path = stub;
            }
        }
        paths
    }

    /// Each file's own path, by index: where the person sees it, whether it's stubbed or not.
    pub fn own_paths(&self) -> Vec<PathBuf> {
        let (Some(info), Some(folder)) = (&self.info, self.output_folder()) else { return Vec::new() };
        info.files.iter().enumerate().map(|(i, f)| folder.join(self.file_path(i, f))).collect()
    }

    /// The folders of its own that are Phantom's to remove once they're empty ([`trash::Folders`]): those on the way
    /// to its files, where they're placed and where its info has them (a Place leaves one with Finder's litter in it).
    /// Padding is never on disk: a torrent of nothing else has none.
    pub fn folders(&self) -> trash::Folders {
        let own = self.own_folder().unwrap_or_default();
        let info = self.info.iter().flat_map(|info| &info.files).filter(|f| !f.padding);
        let paths: Vec<PathBuf> = info.map(|f| own.join(self.info_path(f))).chain(self.placed_paths()).collect();
        self.folders_of(&paths)
    }

    /// Those of its folders its move under way leaves, once its files are where the record says: the ones it had in
    /// the old destination, under its old name; of a Place, those on the way to none of its files any more.
    pub fn folders_left(&self) -> trash::Folders {
        let Some(moving) = self.phase.moving() else { return trash::Folders::default() };
        // Never those where it is now.
        let Ok(from) = AbsolutePath::new(&moving.plan.from) else { return trash::Folders::default() };
        let mut was = self.clone();
        was.destination = from;
        if let Some(names) = &moving.names {
            was.on_disk = names.was.clone();
        }
        if let Some(layouts) = &moving.layouts {
            was.layout = layouts.was.clone();
        }
        match moving.plan.within {
            true => was.folders_of(&was.placed_paths()).without(&self.folders_of(&self.placed_paths())),
            false => was.folders(),
        }
    }

    /// The own path of each of its files that's ever on disk.
    fn placed_paths(&self) -> Vec<PathBuf> {
        let files = self.info.iter().flat_map(|info| &info.files);
        self.own_paths().into_iter().zip(files).filter(|(_, f)| !f.padding).map(|(path, _)| path).collect()
    }

    /// Its own folder and those in it on the way to `paths`. None for a torrent that is a file.
    fn folders_of(&self, paths: &[PathBuf]) -> trash::Folders {
        self.own_folder().map_or_else(trash::Folders::default, |own| trash::Folders::new(&self.destination, &own, paths))
    }

    /// Phantom's folder for this torrent: `<destination>/.phantom/<info hash>` (hidden, on the drive its
    /// files are on), whatever the number of its files, under its info hash as other torrents' stubs share
    /// `.phantom`. Never inside the torrent's own folder, which holds only what the torrent names (#1002).
    pub fn phantom_folder(&self) -> Option<PathBuf> {
        self.info.as_ref()?;
        Some(self.destination.join(PHANTOM).join(&self.info_hash))
    }

    /// File `index`'s stub in Phantom's folder: `stubs/<index>` in it, whatever the file is called and
    /// wherever it's placed in the torrent's own folder. Digits only, so any drive holds the name as it
    /// is, and no two of a torrent's stubs clash where a drive treats two names as one. A stub is
    /// Phantom's own and never moves with the file.
    pub fn stub_path(&self, index: usize) -> Option<PathBuf> {
        self.info.as_ref()?.files.get(index)?;
        Some(self.phantom_folder()?.join(STUBS).join(index.to_string()))
    }

    /// Each stubbed file's stub, by index ([`Record::stub_path`]).
    pub fn stub_paths(&self) -> BTreeMap<usize, PathBuf> {
        self.stubs.iter().filter_map(|&i| Some((i, self.stub_path(i)?))).collect()
    }

    /// The name it has on disk: the one a Rename gave it, else its info's.
    pub fn disk_name(&self) -> Option<String> {
        self.on_disk.clone().or_else(|| self.info_name())
    }

    /// Its name as clients see it: the one it has on disk.
    pub fn shown_name(&self) -> Option<String> {
        self.on_disk.clone().or_else(|| self.name.clone())
    }

    /// The name its info gives it on disk, which a Rename back to gives it again: its own folder's,
    /// or the file's it is.
    pub fn info_name(&self) -> Option<String> {
        let place = self.info.as_ref()?.place(self.name.as_deref()).ok()?;
        Some(place.as_path().to_string_lossy().into_owned())
    }
}

/// What a start finds: the store, the records, and those of them whose .torrent can't be read,
/// with why.
pub struct Loaded {
    pub store: Store,
    pub records: Vec<Record>,
    pub unreadable: BTreeMap<String, String>,
    /// Where the database went, when it couldn't be read and was kept aside.
    pub set_aside: Option<PathBuf>,
    /// The name of each row whose record can't be read (left out of the list, moved to `records.unreadable.json`);
    /// `None` where the name can't be read either.
    pub unreadable_records: Vec<Option<String>>,
}

/// Why a database didn't open.
enum NotOpened {
    /// It isn't one Phantom can read: not a database, damaged, or of another shape.
    Damaged(anyhow::Error),
    /// It couldn't be reached (permissions, a full disk): it's left as it is.
    Failed(anyhow::Error),
}

impl From<libsql::Error> for NotOpened {
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "libsql::Error is a foreign enum of three dozen variants; all but a damaged database mean it's out of reach"
    )]
    fn from(e: libsql::Error) -> Self {
        match e {
            libsql::Error::SqliteFailure(code, _) if damaged(code) => Self::Damaged(e.into()),
            e => Self::Failed(e.into()),
        }
    }
}

/// Whether SQLite's result `code` says the database itself is bad: SQLITE_CORRUPT, SQLITE_NOTADB;
/// and SQLITE_ERROR, which a statement of the store's meets only in tables of another shape. Every
/// other (busy, locked, full, no permission, an I/O error) is the database being out of reach
/// now: it's kept as it is, never set aside.
fn damaged(code: i32) -> bool {
    [1, 11, 26].contains(&(code & 0xff))
}

impl Store {
    /// Loads the records in `dir`. A record without its .torrent takes librqbit's copy in its
    /// `session` folder: librqbit had the torrent, and the engine hadn't heard yet when it
    /// stopped. Others whose info never arrived go: they were fetching info, and librqbit never
    /// had them. A copy of librqbit's no row names is dropped: a crash left it behind as its
    /// torrent left the list. A database that can't be read is kept aside as it was, and the store
    /// starts with none; one that can't be reached fails.
    pub fn load(dir: &Path, session: &Path) -> Result<Loaded> {
        let path = dir.join(FILE);
        let loaded = match Self::open(&path, session) {
            Ok(loaded) => loaded,
            Err(NotOpened::Damaged(e)) => {
                let aside = keep_aside(&path)?;
                warn!(error = %format!("{e:#}"), kept = %aside.display(), "the torrents' records can't be read: kept aside as they were, starting with none");
                let loaded = Self::open(&path, session).map_err(|e| match e {
                    NotOpened::Damaged(e) | NotOpened::Failed(e) => e,
                })?;
                Loaded { set_aside: Some(aside), ..loaded }
            }
            Err(NotOpened::Failed(e)) => return Err(e.context(format!("failed to open {}", path.display()))),
        };
        loaded.store.save(loaded.records.iter())?;
        Ok(loaded)
    }

    fn open(path: &Path, session: &Path) -> Result<Loaded, NotOpened> {
        let conn = wait(async {
            let db = libsql::Builder::new_local(path).build().await?;
            db.connect()
        })?;
        // Another connection to it may be closing, or saving: an engine that stopped, or crashed
        // in a test. It's waited for, as SQLite would otherwise refuse at once.
        conn.busy_timeout(BUSY_TIMEOUT)?;
        let (next_id, rows) = wait(async {
            // Each commit is on the disk before the engine acts on it (F_FULLFSYNC, as the file
            // writes before did): a write-ahead step must outlast a power cut too.
            let wal = text(first(&conn, "PRAGMA journal_mode = WAL").await?);
            if wal.as_deref() != Some("wal") {
                return Err(NotOpened::Failed(anyhow::anyhow!("its journal can't be a write-ahead log: {wal:?}")));
            }
            conn.execute_batch("PRAGMA synchronous = FULL; PRAGMA fullfsync = ON; PRAGMA checkpoint_fullfsync = ON;").await?;
            let check = text(first(&conn, "PRAGMA quick_check").await?);
            if check.as_deref() != Some("ok") {
                return Err(NotOpened::Damaged(anyhow::anyhow!("it's damaged: {}", check.unwrap_or_default())));
            }
            // `BEGIN IMMEDIATE`, so the write lock is asked for first and waited for: a deferred
            // transaction's upgrade to a write refuses at once, past the busy timeout.
            begin(&conn).await?;
            if let Err(e) = conn.execute_batch(SCHEMA).await {
                rollback(&conn).await;
                return Err(e.into());
            }
            commit(&conn).await?;
            let next_id = match first(&conn, "SELECT next_id FROM ids").await? {
                Some(libsql::Value::Integer(next_id)) if next_id >= 0 => next_id as u64,
                _ => return Err(NotOpened::Damaged(anyhow::anyhow!("it has no next id"))),
            };
            let mut rows = conn.query("SELECT info_hash, record, torrent FROM torrents", ()).await?;
            let mut read = Vec::new();
            while let Some(row) = rows.next().await? {
                let torrent = match row.get_value(2)? {
                    libsql::Value::Blob(bytes) => Some(bytes),
                    libsql::Value::Null | libsql::Value::Integer(_) | libsql::Value::Real(_) | libsql::Value::Text(_) => None,
                };
                read.push((row.get::<String>(0)?, row.get::<String>(1)?, torrent));
            }
            Ok((next_id, read))
        })?;
        // librqbit's .torrent of a hash no row names is one a crash left behind as the torrent left
        // the list (#334): taken for librqbit's, it would bring a torrent added since back with info.
        let named: BTreeSet<&str> = rows.iter().map(|(hash, ..)| hash.as_str()).collect();
        for entry in std::fs::read_dir(session).into_iter().flatten().flatten().collect::<Vec<_>>() {
            let name = entry.file_name();
            let Some(hash) = name.to_str().and_then(|n| n.strip_suffix(".torrent")) else { continue };
            if !named.contains(hash) {
                forget_librqbits(session, hash);
            }
        }
        let mut written = Written { next_id, rows: BTreeMap::new() };
        let (mut records, mut unreadable, mut unreadable_records) = (Vec::new(), BTreeMap::new(), Vec::new());
        let mut set_aside_rows = Vec::new();
        for (hash, json, torrent) in rows {
            let saved: Saved = match serde_json::from_str(&json) {
                Ok(saved) => saved,
                Err(e) => {
                    warn!(hash, error = %e, "a torrent's record can't be read: left out of the list, and kept as it is");
                    let name =
                        serde_json::from_str::<serde_json::Value>(&json).ok().and_then(|v| Some(v.get("name")?.as_str()?.to_owned()));
                    unreadable_records.push(name.filter(|n| !n.is_empty()));
                    let torrent = torrent.map(Ok).or_else(|| librqbits(session, &hash)).and_then(Result::ok);
                    set_aside_rows.push((hash, json, torrent));
                    continue;
                }
            };
            written.rows.insert(hash.clone(), Row { record: json, torrent: torrent.is_some() });
            let info = match torrent.map(Ok).or_else(|| librqbits(session, &hash)) {
                Some(torrent) => info_of(torrent, |info| info.placed(saved.on_disk.as_deref(), saved.name.as_deref())),
                // Fetching info when the service stopped: librqbit never had it.
                None => continue,
            };
            let info = match info {
                Ok(info) => Some(info),
                Err(why) => {
                    warn!(hash, why, "the torrent's .torrent can't be used: listed as an error, until a check reads it");
                    unreadable.insert(hash.clone(), why);
                    None
                }
            };
            records.push(Record::parse(&hash, saved, info));
        }
        set_rows_aside(&conn, path, session, &set_aside_rows);
        let store = Self {
            path: path.to_owned(),
            session: session.to_owned(),
            conn,
            next_id,
            written: Mutex::new(written),
            #[cfg(test)]
            fails_after: Mutex::default(),
        };
        Ok(Loaded { store, records, unreadable, set_aside: None, unreadable_records })
    }

    /// Torrent `record`'s info, read again from where [`Store::load`] looks, for a record whose
    /// .torrent couldn't be read. Why not, if it still can't.
    pub fn read_info(&self, record: &Record) -> Result<Info, String> {
        let bytes = wait(async {
            let mut rows = self.conn.query("SELECT torrent FROM torrents WHERE info_hash = ?1", [record.info_hash.as_str()]).await?;
            Ok::<_, libsql::Error>(match rows.next().await?.map(|r| r.get_value(0)).transpose()? {
                Some(libsql::Value::Blob(bytes)) => Some(bytes),
                _ => None,
            })
        });
        match bytes.map_err(|e| format!("{e:#}"))?.map(Ok).or_else(|| librqbits(&self.session, &record.info_hash)) {
            Some(torrent) => info_of(torrent, |info| record.place_by(info)),
            None => Err("its .torrent can't be read: its .torrent is gone".into()),
        }
    }

    /// Keeps `records`, every torrent's, and the next id, as one transaction: each record that
    /// changed since the last save (with its info's .torrent, the first time it has one), and the
    /// row of each that's gone deleted, with its .torrent. A save that fails changes nothing, and
    /// the next one writes what it didn't.
    pub fn save<'a>(&self, records: impl IntoIterator<Item = &'a Record>) -> Result<()> {
        let mut written = self.written.lock().expect("nothing panics holding it");
        // This save's own, even one with nothing to write: never left for the next (#309).
        #[cfg(test)]
        let mut statements = self.fails_after.lock().unwrap().take();
        let mut next = Written { next_id: self.next_id, rows: BTreeMap::new() };
        let mut changed = Vec::new();
        for record in records {
            let json = serde_json::to_string(&record.saved())?;
            let before = written.rows.get(&record.info_hash);
            let has_torrent = before.is_some_and(|b| b.torrent);
            let torrent = record.info.as_ref().filter(|_| !has_torrent).map(|i| i.bytes.clone());
            if torrent.is_some() || before.is_none_or(|b| b.record != json) {
                changed.push((record.info_hash.clone(), json.clone(), torrent));
            }
            next.rows.insert(record.info_hash.clone(), Row { record: json, torrent: has_torrent || record.info.is_some() });
        }
        let gone: Vec<&String> = written.rows.keys().filter(|hash| !next.rows.contains_key(*hash)).collect();
        if changed.is_empty() && gone.is_empty() && next.next_id == written.next_id {
            return Ok(());
        }
        wait(async {
            #[cfg(test)]
            let mut statement = || match statements.as_mut() {
                Some(0) => Err(anyhow::anyhow!("the disk is full")),
                Some(n) => {
                    *n -= 1;
                    Ok(())
                }
                None => Ok(()),
            };
            begin(&self.conn).await?;
            let done = async {
                for (hash, json, torrent) in &changed {
                    #[cfg(test)]
                    statement()?;
                    let torrent = torrent.as_ref().map_or(libsql::Value::Null, |t| libsql::Value::Blob(t.to_vec()));
                    self.conn
                        .execute(
                            "INSERT INTO torrents (info_hash, record, torrent) VALUES (?1, ?2, ?3)
                     ON CONFLICT (info_hash) DO UPDATE SET record = excluded.record, torrent = coalesce(excluded.torrent, torrent)",
                            libsql::params![hash.as_str(), json.as_str(), torrent],
                        )
                        .await?;
                }
                for hash in &gone {
                    #[cfg(test)]
                    statement()?;
                    self.conn.execute("DELETE FROM torrents WHERE info_hash = ?1", [hash.as_str()]).await?;
                }
                if next.next_id != written.next_id {
                    #[cfg(test)]
                    statement()?;
                    self.conn.execute("UPDATE ids SET next_id = ?1", [next.next_id]).await?;
                }
                anyhow::Ok(())
            }
            .await;
            match done {
                Ok(()) => commit(&self.conn).await.map_err(Into::into),
                Err(e) => {
                    rollback(&self.conn).await;
                    Err(e)
                }
            }
        })
        .with_context(|| format!("failed to save the records in {}", self.path.display()))?;
        *written = next;
        Ok(())
    }

    /// Makes the next save fail after `statements` of its statements, and roll back; one with no
    /// more to write succeeds.
    #[cfg(test)]
    pub fn fail_next_save_after(&self, statements: usize) {
        *self.fails_after.lock().unwrap() = Some(statements);
    }

    /// Fresh ids from now on are above `id`, which is taken elsewhere.
    pub fn ids_above(&mut self, id: TorrentId) {
        self.next_id = self.next_id.max(id + 1);
    }

    /// A fresh id, for a torrent whose info hash isn't known yet.
    pub fn next_id(&mut self) -> TorrentId {
        let id = self.next_id;
        self.next_id += 1;
        id
    }
}

/// The info in `torrent`, a record's .torrent as it was read; why it can't be used, if it can't: it can't be read,
/// or gives the record no place in its destination, by `place`, or one of Phantom's own ([`Info::usable`]). An older
/// build could list one such.
fn info_of(torrent: Result<Vec<u8>, String>, place: impl Fn(&Info) -> Result<Inside, Outside>) -> Result<Info, String> {
    let info = torrent.and_then(|bytes| Info::parse(&bytes).map_err(|e| format!("its .torrent isn't one: {e:#}")));
    let info = info.map_err(|why| format!("its .torrent can't be read: {why}"))?;
    info.usable(place(&info))?;
    Ok(info)
}

/// librqbit's copy of torrent `hash`'s .torrent in its `session` folder, which it writes as it
/// adds one, if it's there; why it can't be read, if it can't.
fn librqbits(session: &Path, hash: &str) -> Option<Result<Vec<u8>, String>> {
    let path = librqbits_path(session, hash);
    match std::fs::read(&path) {
        Ok(bytes) => Some(Ok(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => Some(Err(format!("failed to read {}: {e}", path.display()))),
    }
}

fn librqbits_path(session: &Path, hash: &str) -> PathBuf {
    session.join(format!("{hash}.torrent"))
}

/// Drops librqbit's copy of torrent `hash`'s .torrent in its `session` folder, if it's there, as
/// the torrent leaves the list. librqbit's delete drops it only of a torrent it has: one a crash
/// left behind would pass, at a start, for librqbit having had the next torrent of that hash added
/// (#334).
pub fn forget_librqbits(session: &Path, hash: &str) {
    let path = librqbits_path(session, hash);
    if let Err(e) = std::fs::remove_file(&path)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        warn!(error = %e, path = %path.display(), "failed to drop librqbit's .torrent");
    }
}

/// Starts a transaction that holds the write lock from its first statement, waiting for it as long
/// as the busy timeout. One a failed rollback left open (see [`rollback`]) is rolled back first.
async fn begin(conn: &libsql::Connection) -> libsql::Result<()> {
    if !conn.is_autocommit() {
        conn.execute("ROLLBACK", ()).await?;
    }
    conn.execute("BEGIN IMMEDIATE", ()).await?;
    Ok(())
}

/// Ends the transaction [`begin`] started, durably. One that can't commit is rolled back.
async fn commit(conn: &libsql::Connection) -> libsql::Result<()> {
    let committed = conn.execute("COMMIT", ()).await.map(drop);
    if committed.is_err() {
        rollback(conn).await;
    }
    committed
}

/// Undoes the transaction [`begin`] started. libsql's own `Transaction` panics when this fails,
/// inside the actor; here it's told, and the next [`begin`] tries again: the save that asked for
/// this has failed already.
async fn rollback(conn: &libsql::Connection) {
    if !conn.is_autocommit()
        && let Err(e) = conn.execute("ROLLBACK", ()).await
    {
        warn!(error = %e, "the records' transaction can't be rolled back: tried again by the next save");
    }
}

/// The first column of the first row `sql` gives, if any. Its statement ends with it, as a
/// transaction can't commit while one is under way.
async fn first(conn: &libsql::Connection, sql: &str) -> libsql::Result<Option<libsql::Value>> {
    let mut rows = conn.query(sql, ()).await?;
    rows.next().await?.map(|row| row.get_value(0)).transpose()
}

/// `value` as text, if it's text.
fn text(value: Option<libsql::Value>) -> Option<String> {
    match value? {
        libsql::Value::Text(text) => Some(text),
        libsql::Value::Null | libsql::Value::Integer(_) | libsql::Value::Real(_) | libsql::Value::Blob(_) => None,
    }
}

/// Moves the rows whose record can't be read out of the database, so the next start finds none and
/// says nothing again: into a file of their own beside it (`records.unreadable.json`, numbered, never
/// over one kept before), synced before any row goes. One that can't be kept leaves the rows, and the
/// next start tells of them again. Each torrent's pieces file (`.bitv`) goes too: with no record,
/// nothing says what it was checked against, so a torrent added again is checked in full.
fn set_rows_aside(conn: &libsql::Connection, database: &Path, session: &Path, rows: &[(String, String, Option<Vec<u8>>)]) {
    if rows.is_empty() {
        return;
    }
    let kept = match keep_rows(database, rows) {
        Ok(kept) => kept,
        Err(e) => {
            warn!(error = %format!("{e:#}"), "couldn't keep the unreadable records aside: they stay in the database");
            return;
        }
    };
    let deleted = wait(async {
        begin(conn).await?;
        for (hash, ..) in rows {
            if let Err(e) = conn.execute("DELETE FROM torrents WHERE info_hash = ?1", [hash.as_str()]).await {
                rollback(conn).await;
                return Err(e);
            }
        }
        commit(conn).await
    });
    match deleted {
        Ok(()) => {
            for (hash, ..) in rows {
                super::bitv::forget(&super::bitv::path(session, hash));
            }
            warn!(kept = %kept.display(), count = rows.len(), "unreadable records moved out of the database, kept aside as they were");
        }
        Err(e) => {
            warn!(error = %e, kept = %kept.display(), "couldn't take the unreadable records out of the database: kept aside too, they stay")
        }
    }
}

/// Writes `rows` (info hash, record, .torrent) into a new file beside `database`, durably. Where.
fn keep_rows(database: &Path, rows: &[(String, String, Option<Vec<u8>>)]) -> Result<PathBuf> {
    use std::io::Write;
    let dir = database.parent().context("the database is in a folder")?;
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let json = serde_json::to_vec_pretty(
        &rows
            .iter()
            .map(|(hash, record, torrent)| serde_json::json!({ "info_hash": hash, "record": record, "torrent_hex": torrent.as_deref().map(hex) }))
            .collect::<Vec<_>>(),
    )?;
    let temp = dir.join(format!("{UNREADABLE}.tmp"));
    let mut file = std::fs::File::create(&temp).with_context(|| format!("failed to write {}", temp.display()))?;
    file.write_all(&json)?;
    file.sync_all()?;
    drop(file);
    // A hard link fails if the name is taken: never over one kept before.
    for n in 1u32.. {
        let kept = dir.join(if n == 1 { format!("{UNREADABLE}.json") } else { format!("{UNREADABLE}-{n}.json") });
        match std::fs::hard_link(&temp, &kept) {
            Ok(()) => {
                let _ = std::fs::remove_file(&temp);
                crate::platform::sync_dir(dir)?;
                return Ok(kept);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e).with_context(|| format!("failed to keep {}", kept.display())),
        }
    }
    unreachable!("a number is free")
}

/// Moves the database at `path` aside, with its write-ahead log: under a name of its own, never
/// over one kept before. Where it went.
fn keep_aside(path: &Path) -> Result<PathBuf> {
    keep_aside_with(path, |from, to| std::fs::rename(from, to))
}

/// [`keep_aside`], moving each file with `rename`. The log and the shared memory go first, the
/// database last: a crash between two leaves no old log beside a new database, which SQLite
/// would replay into it.
fn keep_aside_with(path: &Path, rename: impl Fn(&Path, &Path) -> std::io::Result<()>) -> Result<PathBuf> {
    let dir = path.parent().context("the database is in a folder")?;
    let aside = (1..)
        .map(|n: u32| dir.join(if n == 1 { format!("{INVALID}.db") } else { format!("{INVALID}-{n}.db") }))
        .find(|p| ["", "-wal", "-shm"].iter().all(|suffix| !beside(p, suffix).exists()))
        .expect("a number is free");
    for suffix in ["-shm", "-wal", ""] {
        let (from, to) = (beside(path, suffix), beside(&aside, suffix));
        match rename(&from, &to) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).with_context(|| format!("failed to keep {} aside", from.display()));
            }
            _ => {}
        }
    }
    Ok(aside)
}

/// `path` with `suffix` after its name, as SQLite names a database's log.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// Runs `future` to its end on this thread. libsql's API is async, but its local database does
/// its work on the calling thread, as each future is polled, as the file writes before it did; a
/// save is a step of the actor's that what follows relies on, so it's made where it's asked.
fn wait<F: Future>(future: F) -> F::Output {
    struct Unpark(std::thread::Thread);
    impl std::task::Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Arc::new(Unpark(std::thread::current())).into();
    let mut cx = std::task::Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(out) => return out,
            std::task::Poll::Pending => std::thread::park(),
        }
    }
}

/// Makes every record in `data_dir`'s database unreadable (its id gone), keeping its name.
#[cfg(test)]
pub fn break_records_in(data_dir: &Path) {
    let conn = wait(async { libsql::Builder::new_local(data_dir.join(FILE)).build().await?.connect() }).unwrap();
    wait(conn.execute("UPDATE torrents SET record = json_remove(record, '$.id')", ())).unwrap();
}

/// The records kept in `data_dir`'s database, by info hash, as tests look at them.
#[cfg(test)]
pub fn saved_in(data_dir: &Path) -> BTreeMap<String, Saved> {
    let conn = wait(async { libsql::Builder::new_local(data_dir.join(FILE)).build().await?.connect() }).unwrap();
    wait(async {
        let mut rows = conn.query("SELECT info_hash, record FROM torrents", ()).await.unwrap();
        let mut saved = BTreeMap::new();
        while let Some(row) = rows.next().await.unwrap() {
            saved.insert(row.get::<String>(0).unwrap(), serde_json::from_str(&row.get::<String>(1).unwrap()).unwrap());
        }
        saved
    })
}

/// Writes `bytes` as torrent `hash`'s .torrent in `data_dir`'s database, as a test damages it.
#[cfg(test)]
pub fn set_torrent(data_dir: &Path, hash: &str, bytes: &[u8]) {
    let conn = wait(async { libsql::Builder::new_local(data_dir.join(FILE)).build().await?.connect() }).unwrap();
    let changed =
        wait(conn.execute("UPDATE torrents SET torrent = ?1 WHERE info_hash = ?2", libsql::params![bytes.to_vec(), hash])).unwrap();
    assert_eq!(changed, 1, "{hash} has a row");
}

/// Torrent `hash`'s .torrent as `data_dir`'s database keeps it, as tests look at it.
#[cfg(test)]
pub fn saved_torrent(data_dir: &Path, hash: &str) -> Option<Vec<u8>> {
    let conn = wait(async { libsql::Builder::new_local(data_dir.join(FILE)).build().await?.connect() }).unwrap();
    wait(async {
        let mut rows = conn.query("SELECT torrent FROM torrents WHERE info_hash = ?1", [hash]).await.unwrap();
        match rows.next().await.unwrap()?.get_value(0).unwrap() {
            libsql::Value::Blob(bytes) => Some(bytes),
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use proptest::prelude::*;

    use super::*;

    /// A .torrent of two files, `pack/a.bin` and `pack/b.bin`, or of `names`.
    fn torrent_of(names: &[&str]) -> Vec<u8> {
        match super::super::tests::multi_file_torrent(names) {
            proto::AddSource::TorrentFile(bytes) => bytes,
            _ => unreachable!("a .torrent"),
        }
    }

    fn torrent() -> Vec<u8> {
        torrent_of(&["a.bin", "b.bin"])
    }

    /// A .torrent of two files in a folder, all named in windows-1251, which UTF-8 doesn't read.
    fn cp1251_torrent() -> Vec<u8> {
        let folder: &[u8] =
            &[208, 243, 241, 241, 234, 224, 255, 32, 239, 224, 239, 234, 224, 32, 241, 32, 236, 243, 231, 251, 234, 238, 233];
        let song: &[u8] = &[207, 229, 241, 237, 255, 32, 237, 238, 236, 229, 240, 32, 238, 228, 232, 237, 46, 109, 112, 51];
        let mut file = b"d4:infod5:filesl".to_vec();
        for name in [song, b"b.mp3"] {
            file.extend(format!("d6:lengthi16384e4:pathl{}:", name.len()).bytes());
            file.extend(name);
            file.extend(b"ee");
        }
        file.extend(format!("e4:name{}:", folder.len()).bytes());
        file.extend(folder);
        file.extend(b"12:piece lengthi16384e6:pieces40:");
        file.extend([7; 40]);
        file.extend(b"ee");
        file
    }

    /// The torrent's own folder is the name librqbit decodes, which it guesses the encoding of (#1157, item 6):
    /// it adds the torrent's files there, and the record looks for them there.
    #[test]
    fn the_own_folder_is_named_as_librqbit_decodes_it() {
        let bytes = cp1251_torrent();
        let torrent = librqbit::torrent_from_bytes(&bytes[..]).unwrap();
        let theirs = torrent.info.data.validate().unwrap().name().unwrap().into_owned();
        assert_eq!(theirs, "Русская папка с музыкой");
        let info = Info::parse(&bytes).unwrap();
        assert_eq!(info.place(None).unwrap().as_path(), Path::new(&theirs));
    }

    /// A file or a folder as the info says (BEP 3), never by how many files there are, with padding or not (#1426).
    #[test]
    fn a_torrent_is_a_file_only_where_its_info_has_a_length() {
        let piece = |files: &str| [format!("d4:infod{files}12:piece lengthi16384e6:pieces20:").as_bytes(), &[7; 20], b"ee"].concat();
        let file = Info::parse(&piece("6:lengthi9e4:name5:a.mkv")).unwrap();
        assert!(file.is_file);
        assert_eq!(file.place(Some("magnet")).unwrap().as_path(), Path::new("a.mkv"));
        let pad = "d4:attr1:p6:lengthi7e4:pathl4:.pad1:7ee";
        for (files, name) in [("", "4:name1:M"), (pad, "4:name1:M"), ("", ""), (pad, ""), ("", "4:name0:")] {
            let info = Info::parse(&piece(&format!("5:filesld6:lengthi9e4:pathl5:a.mkvee{files}e{name}"))).unwrap();
            assert!(!info.is_file, "{files} {name}");
            let named = name == "4:name1:M";
            assert_eq!(info.place(Some("magnet")).unwrap().as_path(), Path::new(if named { "M" } else { "magnet" }));
            assert_eq!(info.place(Some("")).unwrap().as_path(), Path::new(if named { "M" } else { "a" }), "its longest file's stem");
        }
    }

    /// Whatever its info and its record call it, a torrent has a place strictly inside its destination, or no path at
    /// all: never the destination, which a Delete would take whole (#1426).
    #[test]
    fn a_record_never_gives_a_path_outside_its_own_place() {
        use crate::engine::odd;
        let destination = &*proto::platform::test_path("/d/downloads");
        let record = |name: Option<&str>, on_disk: Option<&str>, files: &[odd::File]| {
            let info = Info::parse(&odd::torrent(name, files)).unwrap();
            let mut record =
                Record::new("00".repeat(20), 0, info.name.clone(), AbsolutePath::new(destination).unwrap(), Vec::new(), Wants::Stop);
            (record.info, record.on_disk) = (Some(info), on_disk.map(str::to_owned));
            record
        };
        let nowhere = |record: Record, what: &str| {
            assert_eq!((record.location(), record.output_folder(), record.own_folder()), (None, None, None), "{what}");
            assert_eq!(
                (record.own_paths(), record.paths(), record.info_name().is_some()),
                (vec![], vec![], record.on_disk.is_some()),
                "{what}"
            );
        };
        for (name, files) in odd::REFUSED {
            nowhere(record(name, None, files), &format!("{name:?} {files:?}"));
        }
        for on_disk in ["", ".", "..", "../out", "/out"] {
            nowhere(record(Some("Movie"), Some(on_disk), &[("a.mkv", 1, false)]), on_disk);
        }
        for (name, files, folder) in odd::KEPT {
            let (record, what) = (record(name, None, files), format!("{name:?} {files:?}"));
            let folder = folder.replace('/', std::path::MAIN_SEPARATOR_STR);
            let own = destination.join(&folder);
            // As a string: a path compares `odd/.` as `odd`.
            assert_eq!(record.location().unwrap().to_str(), own.to_str(), "{what}");
            assert_eq!((record.output_folder(), record.own_folder()), (Some(own.clone()), Some(own.clone())), "{what}");
            assert_eq!(record.info_name(), Some(folder), "{what}");
            assert!(record.own_paths().iter().all(|p| p.starts_with(&own)) && record.own_paths().len() == files.len(), "{what}");
        }
    }

    fn hash_of(bytes: &[u8]) -> String {
        librqbit::torrent_from_bytes(bytes).unwrap().info_hash.as_string()
    }

    fn load(data: &Path) -> Loaded {
        Store::load(data, &data.join("session")).unwrap()
    }

    /// A record of the torrent in `bytes`, with its info.
    fn record(store: &mut Store, bytes: &[u8], wants: Wants) -> Record {
        let destination = proto::platform::test_path("/tmp/x");
        let mut record = Record::new(hash_of(bytes), store.next_id(), Some("pack".into()), destination, vec!["http://t/a".into()], wants);
        record.info = Some(Info::parse(bytes).unwrap());
        record
    }

    /// The files in `dir`, by name.
    fn names(dir: &Path) -> BTreeSet<String> {
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
    }

    /// A file placed by Move to Folder… or Rename… (#358) is at its place wherever the record names a
    /// file's path, saved and loaded back with it; its stub, Phantom's own, stays under its index.
    #[test]
    fn a_placed_file_is_at_its_place_and_its_stub_under_its_index() {
        let dir = tempfile::tempdir().unwrap();
        let Loaded { mut store, .. } = load(dir.path());
        let mut record = record(&mut store, &torrent(), Wants::Run);
        record.layout = [(1, FilePath::new("Season 1/b.bin").unwrap())].into();
        record.stubs = [1].into();
        store.save([&record]).unwrap();
        let record = load(dir.path()).records.remove(0);
        let pack = proto::platform::test_path("/tmp/x/pack");
        assert_eq!(record.own_paths(), [pack.join("a.bin"), pack.join("Season 1/b.bin")]);
        let stub = proto::platform::test_path("/tmp/x/.phantom").join(&record.info_hash).join("stubs/1");
        assert_eq!(record.stub_path(1), Some(stub.clone()));
        assert_eq!(record.paths(), [pack.join("a.bin"), stub]);
    }

    /// What each state of a record's phase is left as once its torrent's lifecycle is each phase it can
    /// be in (`settle`), by kind: one table over every sample of both.
    #[test]
    fn a_records_phase_follows_its_torrents() {
        use lifecycle::Phase;
        use machine::Every;
        let trashed = vec![Trashed { from: "/x/pack/a.bin".into(), to: Some("/trash/a.bin".into()), seen: None }];
        let stash = Some(Stash { dir: "/data/undo/aa".into() });
        let moving = || {
            let plan = super::super::moving::Plan {
                from: "/x".into(),
                to: "/y".into(),
                staging: "/y/.s".into(),
                renames: true,
                within: false,
                items: Vec::new(),
            };
            Some(Moving { plan, stash: None, placed: false, landed: false, names: None, layouts: None })
        };
        let files = vec![PathBuf::from("/x/pack/b.bin")];
        let kept = vec![proto::Kept { path: proto::platform::test_path("/x/pack/b.bin"), why: proto::KeptWhy::Interrupted }];
        let records = [
            RecordPhase::default(),
            RecordPhase::Whole { unchecked: true, letting_go: true, moving: moving() },
            RecordPhase::Deleting { files: files.clone(), trashed: trashed.clone(), stash: stash.clone(), unchecked: true },
            RecordPhase::Deleting { files: Vec::new(), trashed: trashed.clone(), stash: stash.clone(), unchecked: false },
            RecordPhase::DeleteFailed { kept: kept.clone(), trashed: trashed.clone(), stash: stash.clone(), unchecked: true },
        ];
        let mut seen = BTreeSet::new();
        for record in &records {
            for phase in Phase::every() {
                let settled = record.settle(&phase);
                let case = format!("{record:?} in {phase:?}");
                // Unchecked as the phase says; a Deleted one keeps what it was.
                let unchecked = match &phase {
                    Phase::Deleted => record.unchecked(),
                    phase => phase.unchecked(),
                };
                assert_eq!(settled.unchecked(), unchecked, "{case}");
                // DeleteFailed while the torrent is, with what it couldn't move.
                let failed = match &phase {
                    Phase::DeleteFailed { kept, .. } => Some(kept),
                    _ => None,
                };
                assert_eq!(
                    failed,
                    match &settled {
                        RecordPhase::DeleteFailed { kept, .. } => Some(kept),
                        _ => None,
                    },
                    "{case}"
                );
                // What a Delete moved and kept aside stays while it's partly or all deleted, and goes once
                // it's whole: none is made up for a whole one.
                if !matches!(settled, RecordPhase::Whole { .. }) {
                    assert_eq!((settled.trashed(), settled.stash()), (record.trashed(), record.stash()), "{case}");
                }
                // Deleting while the torrent is (or all deleted, Deleted), but one with no info, which keeps
                // nothing; whole as soon as the torrent is anything else.
                let deleting = matches!(phase, Phase::Deleting { .. } | Phase::Deleted) && !matches!(record, RecordPhase::Whole { .. });
                assert_eq!(matches!(settled, RecordPhase::Deleting { .. }), deleting, "{case}");
                // What's left to trash, only while a Delete of it is under way.
                let files = match (&settled, record, &phase) {
                    (RecordPhase::Deleting { files, .. }, RecordPhase::Deleting { files: was, .. }, Phase::Deleting { .. }) => {
                        assert_eq!(files, was, "{case}");
                        !files.is_empty()
                    }
                    (RecordPhase::Deleting { files, .. }, _, _) => {
                        assert!(files.is_empty(), "{case}");
                        false
                    }
                    _ => false,
                };
                // A let-go and a move are kept as they are, and never made up.
                if let RecordPhase::Whole { letting_go, moving, .. } = &settled {
                    match record {
                        RecordPhase::Whole { letting_go: was, moving: before, .. } => {
                            assert_eq!((letting_go, moving), (was, before), "{case}")
                        }
                        _ => assert_eq!((letting_go, moving), (&false, &None), "{case}"),
                    }
                }
                let kind = match settled {
                    RecordPhase::Whole { .. } => "whole",
                    RecordPhase::Deleting { .. } if files => "deleting",
                    RecordPhase::Deleting { .. } => "deleted",
                    RecordPhase::DeleteFailed { .. } => "failed",
                };
                seen.insert((kind, unchecked));
            }
        }
        let every: BTreeSet<_> = ["whole", "deleting", "deleted", "failed"].into_iter().flat_map(|k| [(k, false), (k, true)]).collect();
        assert_eq!(seen, every, "every outcome, Unchecked or not");
    }

    /// A Delete written ahead keeps what Deletes before it moved and kept aside, drops a move waiting for
    /// its drive (#528), and gives back what was there for a refusal to put back.
    #[test]
    fn a_delete_keeps_what_one_before_it_moved_and_drops_a_waiting_move() {
        let trashed = vec![Trashed { from: "/x/pack/a.bin".into(), to: Some("/trash/a.bin".into()), seen: None }];
        let stash = Some(Stash { dir: "/data/undo/aa".into() });
        let kept = vec![proto::Kept { path: proto::platform::test_path("/x/pack/b.bin"), why: proto::KeptWhy::Interrupted }];
        let files = vec![PathBuf::from("/x/pack/b.bin")];
        let plan = super::super::moving::Plan {
            from: "/x".into(),
            to: "/y".into(),
            staging: "/y/.s".into(),
            renames: true,
            within: false,
            items: Vec::new(),
        };
        let waiting = RecordPhase::Whole {
            unchecked: false,
            letting_go: false,
            moving: Some(Moving { plan, stash: None, placed: false, landed: false, names: None, layouts: None }),
        };
        let mut phase = waiting.clone();
        assert_eq!(phase.delete(files.clone()), waiting);
        assert_eq!(phase, RecordPhase::Deleting { files: files.clone(), trashed: Vec::new(), stash: None, unchecked: false });
        let failed = RecordPhase::DeleteFailed { kept, trashed: trashed.clone(), stash: stash.clone(), unchecked: true };
        let mut phase = failed.clone();
        assert_eq!(phase.delete(files.clone()), failed);
        assert_eq!(phase, RecordPhase::Deleting { files, trashed: trashed.clone(), stash: stash.clone(), unchecked: true });
        assert!(!phase.went(trashed[0].clone()), "one it has");
        let other = Trashed { from: "/x/pack/b.bin".into(), to: Some("/trash/b.bin".into()), seen: None };
        assert!(phase.went(other.clone()));
        assert_eq!(phase.trashed(), [trashed[0].clone(), other]);
    }

    /// A record keeps its phase as one state, tagged by its name, nothing of the others: each reads back
    /// from its JSON as it was written.
    #[test]
    fn the_phase_is_kept_as_one_tagged_state() {
        let kept = vec![proto::Kept { path: proto::platform::test_path("/x/pack/b.bin"), why: proto::KeptWhy::Interrupted }];
        let trashed = vec![Trashed { from: "/x/pack/a.bin".into(), to: Some("/trash/a.bin".into()), seen: None }];
        let cases = [
            (RecordPhase::default(), serde_json::json!({ "whole": {} })),
            (
                RecordPhase::Whole { unchecked: true, letting_go: true, moving: None },
                serde_json::json!({ "whole": { "unchecked": true, "letting_go": true } }),
            ),
            (
                RecordPhase::Deleting { files: vec!["/x/pack/b.bin".into()], trashed: Vec::new(), stash: None, unchecked: false },
                serde_json::json!({ "deleting": { "files": ["/x/pack/b.bin"] } }),
            ),
            (
                RecordPhase::DeleteFailed { kept, trashed, stash: None, unchecked: false },
                serde_json::json!({ "delete_failed": {
                    "kept": [{ "path": proto::platform::test_path("/x/pack/b.bin"), "why": { "kind": "interrupted" } }],
                    "trashed": [{ "from": "/x/pack/a.bin", "to": "/trash/a.bin" }],
                } }),
            ),
        ];
        for (phase, json) in cases {
            let saved = Saved { phase: phase.clone(), ..Saved::sample() };
            let written = serde_json::to_value(&saved).unwrap();
            assert_eq!(written["phase"], json, "{phase:?}");
            let read: Saved = serde_json::from_value(written).unwrap();
            assert_eq!(read.phase, phase);
        }
    }

    /// Each state of a record's phase is kept as it is: what a start reads back is what was saved.
    #[test]
    fn each_phase_is_saved_and_read_back_as_it_was() {
        let trashed = || vec![Trashed { from: "/x/pack/a.bin".into(), to: Some("/trash/a.bin".into()), seen: None }];
        let stash = || Some(Stash { dir: "/data/undo/aa".into() });
        let kept = vec![proto::Kept { path: proto::platform::test_path("/x/pack/b.bin"), why: proto::KeptWhy::Interrupted }];
        let phases = [
            RecordPhase::default(),
            RecordPhase::Whole { unchecked: true, letting_go: true, moving: None },
            RecordPhase::Deleting { files: vec!["/x/pack/b.bin".into()], trashed: trashed(), stash: stash(), unchecked: true },
            RecordPhase::Deleting { files: vec!["/x/pack/b.bin".into()], trashed: Vec::new(), stash: None, unchecked: false },
            // Every file went, the row not gone yet; and one that had none to move.
            RecordPhase::Deleting { files: Vec::new(), trashed: trashed(), stash: stash(), unchecked: false },
            RecordPhase::Deleting { files: Vec::new(), trashed: Vec::new(), stash: stash(), unchecked: false },
            RecordPhase::DeleteFailed { kept, trashed: trashed(), stash: stash(), unchecked: true },
        ];
        for phase in phases {
            let record = Record { phase: phase.clone(), ..Record::parse(&"00".repeat(20), Saved::sample(), None) };
            assert_eq!(Record::parse(&record.info_hash, record.saved(), None).phase, phase);
        }
    }

    #[test]
    fn a_saved_store_loads_back() {
        let dir = tempfile::tempdir().unwrap();
        let Loaded { mut store, records, .. } = load(dir.path());
        assert_eq!(records, Vec::new(), "nothing saved yet");
        let mut record = record(&mut store, &torrent(), Wants::Run);
        record.gets = Gets::Only([1].into());
        record.phase = RecordPhase::Whole { unchecked: true, letting_go: false, moving: None };
        record.had = vec![9, 3];
        store.save([&record]).unwrap();
        let loaded = load(dir.path());
        assert_eq!(loaded.records, vec![record.clone()]);
        assert_eq!(loaded.store.next_id, store.next_id);
        assert_eq!(saved_torrent(dir.path(), &record.info_hash), Some(torrent()), "its .torrent, as it was");
        // Gone, its row goes, its .torrent with it.
        store.save([]).unwrap();
        assert_eq!(load(dir.path()).records, Vec::new());
        assert_eq!(saved_torrent(dir.path(), &record.info_hash), None);
    }

    /// #10: a record kept before High and Low reads as it did, its Off files Off and the rest Normal; one
    /// with none High or Low is kept as that one was.
    #[test]
    fn a_record_without_ranks_reads_its_files_normal_or_off() {
        let mut record = {
            let dir = tempfile::tempdir().unwrap();
            record(&mut load(dir.path()).store, &torrent(), Wants::Run)
        };
        record.gets = Gets::Only([1].into());
        let kept = serde_json::to_value(record.saved()).unwrap();
        assert_eq!(kept.get("ranks"), None);
        let read = Record::parse(&record.info_hash, serde_json::from_value(kept).unwrap(), record.info.clone());
        assert_eq!(read, record);
        assert_eq!([read.priority(0), read.priority(1)], [Priority::Off, Priority::Normal]);
        assert_eq!(read.file_order(), Vec::<usize>::new());

        record.set_priority(&[1], Priority::High);
        let kept = serde_json::to_value(record.saved()).unwrap();
        assert_eq!(kept.get("ranks"), Some(&serde_json::json!({ "1": "high" })));
    }

    proptest! {
        /// Whatever files are set to, in any order: each has the priority it was last set to, kept too, the files it gets are
        /// those not Off, and they download High, Normal, Low, by name within each.
        #[test]
        fn files_download_in_the_order_of_their_priorities(
            names in prop::sample::subsequence(vec!["a", "b", "c/a", "c/b", "d"], 1..=5).prop_shuffle(),
            sets in prop::collection::vec((prop::collection::vec(0..5usize, 1..4), prop::sample::select(Priority::ALL.to_vec())), 0..6),
        ) {
            // One store for every case: on Windows each new one takes a second.
            static ANY: std::sync::LazyLock<Record> = std::sync::LazyLock::new(|| {
                let dir = tempfile::tempdir().unwrap();
                record(&mut load(dir.path()).store, &torrent(), Wants::Run)
            });
            let mut record = ANY.clone();
            let file = |name: &&str| FileOf { names: name.split('/').map(String::from).collect(), len: 1, padding: false, pieces: 0..1 };
            record.info.as_mut().unwrap().files = names.iter().map(file).collect();
            let mut want = vec![Priority::Normal; names.len()];
            for (files, priority) in sets {
                let files: Vec<usize> = files.into_iter().filter(|&f| f < names.len()).collect();
                let got = record.normal();
                let before = record.gets.clone();
                record.set_priority(&files, priority);
                files.iter().for_each(|&f| want[f] = priority);
                if got == record.normal() {
                    prop_assert_eq!(&record.gets, &before, "only their order changed");
                }
            }
            prop_assert_eq!((0..names.len()).map(|f| record.priority(f)).collect::<Vec<_>>(), want.clone());
            let saved = serde_json::to_string(&record.saved()).unwrap();
            prop_assert_eq!(&Record::parse(&record.info_hash, serde_json::from_str(&saved).unwrap(), record.info.clone()), &record);
            let mut sorted: Vec<usize> = (0..names.len()).filter(|&f| want[f].gets()).collect();
            prop_assert_eq!(record.normal(), sorted.iter().copied().collect::<BTreeSet<usize>>());
            sorted.sort_by_key(|&f| (want[f], names[f]));
            let order = record.file_order();
            if want.iter().any(|p| matches!(p, Priority::High | Priority::Low)) {
                prop_assert_eq!(&order, &sorted);
            } else {
                prop_assert!(order.is_empty());
            }
            prop_assert!(record.is_file_order(&order));
            // Any other order isn't.
            for n in 1..order.len() {
                let mut other = order.clone();
                other.swap(n - 1, n);
                prop_assert!(!record.is_file_order(&other));
            }
            if !order.is_empty() {
                prop_assert!(!record.is_file_order(&order[1..]) && !record.is_file_order(&[]));
            }
        }
    }

    /// A record without its .torrent goes at a start (it was fetching info), but for one librqbit
    /// has a copy of: it had the torrent, and the engine hadn't heard when it stopped. That one
    /// has its info, kept in its row from then on.
    #[test]
    fn a_record_without_info_goes_at_start_unless_librqbit_had_it() {
        let dir = tempfile::tempdir().unwrap();
        let Loaded { mut store, .. } = load(dir.path());
        let destination = proto::platform::test_path("/tmp/x");
        let fetching = Record::new("aa".into(), store.next_id(), None, destination.clone(), Vec::new(), Wants::Run);
        let bytes = torrent();
        let heard = Record::new(hash_of(&bytes), store.next_id(), Some("pack".into()), destination, Vec::new(), Wants::Run);
        store.save([&fetching, &heard]).unwrap();
        assert_eq!(saved_in(dir.path()).len(), 2, "kept while they run");
        let session = dir.path().join("session");
        std::fs::create_dir_all(&session).unwrap();
        std::fs::write(session.join(format!("{}.torrent", heard.info_hash)), &bytes).unwrap();
        let records = load(dir.path()).records;
        assert_eq!(records.iter().map(|r| r.info_hash.as_str()).collect::<Vec<_>>(), [heard.info_hash.as_str()]);
        assert_eq!(records[0].info, Some(Info::parse(&bytes).unwrap()));
        assert_eq!(saved_in(dir.path()).len(), 1, "the other gone from the database");
        std::fs::remove_dir_all(&session).unwrap();
        assert_eq!(saved_torrent(dir.path(), &heard.info_hash), Some(bytes), "kept as Phantom's own");
        assert_eq!(load(dir.path()).records, records);
    }

    /// #334: a crash after a torrent's row went and before librqbit dropped it leaves librqbit's
    /// .torrent behind. The start drops it, so the next torrent of that hash, added and fetching
    /// info when the service stops, isn't taken for one librqbit had.
    #[test]
    fn a_torrent_added_again_after_a_crash_left_librqbits_copy_is_still_fetching_info() {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("session");
        std::fs::create_dir_all(&session).unwrap();
        let bytes = torrent();
        std::fs::write(session.join(format!("{}.torrent", hash_of(&bytes))), &bytes).unwrap();
        let Loaded { mut store, records, .. } = load(dir.path());
        assert_eq!(records, Vec::new());
        let destination = proto::platform::test_path("/tmp/x");
        let again = Record::new(hash_of(&bytes), store.next_id(), None, destination, Vec::new(), Wants::Run);
        store.save([&again]).unwrap();
        assert_eq!(load(dir.path()).records, Vec::new(), "fetching info, it doesn't survive a restart");
    }

    #[test]
    fn fresh_ids_stay_above_ids_taken_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        let Loaded { mut store, .. } = load(dir.path());
        store.ids_above(4);
        assert_eq!(store.next_id(), 5);
        store.ids_above(2);
        assert_eq!(store.next_id(), 6, "never back down");
        store.save([]).unwrap();
        assert_eq!(load(dir.path()).store.next_id(), 7, "kept");
    }

    /// A .torrent that can't be read keeps its record as it was, listed as unreadable, and its
    /// bytes stay: nothing that can't be read is deleted. Once it reads again, the record has its
    /// info.
    #[test]
    fn a_torrent_that_cant_be_read_keeps_its_record() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = torrent();
        let Loaded { mut store, .. } = load(dir.path());
        let mut kept = record(&mut store, &bytes, Wants::Run);
        kept.gets = Gets::Only([1].into());
        store.save([&kept]).unwrap();
        set_torrent(dir.path(), &kept.info_hash, b"d4:info");
        for _ in 0..2 {
            let Loaded { store, records, unreadable, .. } = load(dir.path());
            assert_eq!(records.len(), 1, "kept");
            assert!(records[0].info.is_none());
            assert!(unreadable.contains_key(&kept.info_hash), "{unreadable:?}");
            assert_eq!((records[0].wants, records[0].gets.clone()), (Wants::Run, Gets::Only([1].into())), "as it was");
            store.save(records.iter()).unwrap();
            assert_eq!(saved_torrent(dir.path(), &kept.info_hash).as_deref(), Some(&b"d4:info"[..]), "not deleted");
            assert!(store.read_info(&records[0]).is_err());
        }
        set_torrent(dir.path(), &kept.info_hash, &bytes);
        let Loaded { store, records, .. } = load(dir.path());
        assert_eq!(records[0].info, kept.info, "read again");
        assert_eq!(store.read_info(&records[0]).ok(), kept.info);
    }

    /// A database that can't be read is kept aside as it was, never over one kept before, and the
    /// store starts with none: whatever is at its path (not a database, a database of another
    /// shape).
    #[test]
    fn a_database_that_cant_be_read_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        std::fs::write(&path, b"not a database").unwrap();
        let loaded = load(dir.path());
        assert_eq!(loaded.records, Vec::new());
        assert_eq!(loaded.set_aside, Some(dir.path().join("records.invalid.db")), "and says where");
        assert_eq!(std::fs::read(dir.path().join("records.invalid.db")).unwrap(), b"not a database", "kept as it was");
        // Of another shape: kept aside too, with its log, beside the one before.
        drop(loaded);
        std::fs::remove_file(&path).unwrap();
        // Copied from one still open, so its log is there: closed, it would be written into it and gone.
        let made = tempfile::tempdir().unwrap();
        let open = made.path().join(FILE);
        let other = wait(async { libsql::Builder::new_local(&open).build().await?.connect() }).unwrap();
        wait(other.execute_batch("PRAGMA journal_mode = WAL; CREATE TABLE torrents (x INTEGER); INSERT INTO torrents VALUES (1);"))
            .unwrap();
        for log in ["", "-wal"] {
            std::fs::copy(format!("{}{log}", open.display()), format!("{}{log}", path.display())).unwrap();
        }
        drop(other);
        let Loaded { mut store, records, .. } = load(dir.path());
        assert_eq!(records, Vec::new());
        assert!(names(dir.path()).contains("records.invalid-2.db"), "{:?}", names(dir.path()));
        let aside = wait(async { libsql::Builder::new_local(dir.path().join("records.invalid-2.db")).build().await?.connect() }).unwrap();
        let mut rows = wait(aside.query("SELECT x FROM torrents", ())).unwrap();
        assert_eq!(wait(rows.next()).unwrap().unwrap().get::<i64>(0).unwrap(), 1, "with what it held");
        // The new one works.
        let record = record(&mut store, &torrent(), Wants::Run);
        store.save([&record]).unwrap();
        assert_eq!(load(dir.path()).records, vec![record]);
    }

    /// A row whose record can't be read is left out of the list and moved, with its .torrent, into
    /// `records.unreadable.json` (never over one kept before) before it leaves the database; the others
    /// load, each unreadable one is named for the client if its name can be read, and the next start
    /// finds none. One that can't be kept stays, and is told of again.
    #[test]
    fn a_record_that_cant_be_read_is_kept_in_a_file_of_its_own_and_leaves_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let Loaded { mut store, .. } = load(dir.path());
        let good = record(&mut store, &torrent(), Wants::Run);
        store.save([&good]).unwrap();
        let conn = wait(async { libsql::Builder::new_local(dir.path().join(FILE)).build().await?.connect() }).unwrap();
        let insert = |hash: &str, record: &str| {
            wait(conn.execute("INSERT INTO torrents (info_hash, record, torrent) VALUES (?1, ?2, X'0a1b')", (hash, record))).unwrap();
        };
        let rows = |conn: &libsql::Connection| {
            let mut found = wait(conn.query("SELECT info_hash FROM torrents ORDER BY info_hash", ())).unwrap();
            let mut hashes = Vec::new();
            while let Some(row) = wait(found.next()).unwrap() {
                hashes.push(row.get::<String>(0).unwrap());
            }
            hashes
        };
        insert("bb", "{\"id\": \"one\"}");
        insert("cc", "{\"id\": \"x\", \"name\": \"Album\"}");
        insert("dd", "not json");
        // The first can't be kept (its temporary file's name is a folder): the rows stay, told again.
        std::fs::create_dir(dir.path().join("records.unreadable.tmp")).unwrap();
        let Loaded { records, unreadable_records, .. } = load(dir.path());
        assert_eq!((records, unreadable_records.len()), (vec![good.clone()], 3));
        let mut all = vec![good.info_hash.clone(), "bb".into(), "cc".into(), "dd".into()];
        all.sort();
        assert_eq!(rows(&conn), all, "left as they were");
        std::fs::remove_dir(dir.path().join("records.unreadable.tmp")).unwrap();

        let Loaded { store, records, mut unreadable_records, .. } = load(dir.path());
        assert_eq!(records, vec![good.clone()]);
        unreadable_records.sort();
        assert_eq!(unreadable_records, vec![None, None, Some("Album".to_owned())]);
        assert_eq!(rows(&conn), vec![good.info_hash.clone()], "out of the database");
        let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.path().join("records.unreadable.json")).unwrap()).unwrap();
        let mut kept: Vec<_> = kept
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (r["info_hash"].as_str().unwrap(), r["record"].as_str().unwrap(), r["torrent_hex"].as_str().unwrap()))
            .collect();
        kept.sort();
        assert_eq!(
            kept,
            vec![("bb", "{\"id\": \"one\"}", "0a1b"), ("cc", "{\"id\": \"x\", \"name\": \"Album\"}", "0a1b"), ("dd", "not json", "0a1b")]
        );
        store.save([&good]).unwrap();
        drop(store);

        let Loaded { records, unreadable_records, .. } = load(dir.path());
        assert_eq!((records, unreadable_records), (vec![good], Vec::new()), "nothing to tell at the next start");

        // Another one later is kept in a file of its own, the first untouched.
        insert("ee", "not json either");
        let first = std::fs::read(dir.path().join("records.unreadable.json")).unwrap();
        assert_eq!(load(dir.path()).unreadable_records, vec![None]);
        assert_eq!(std::fs::read(dir.path().join("records.unreadable.json")).unwrap(), first);
        assert!(std::fs::read_to_string(dir.path().join("records.unreadable-2.json")).unwrap().contains("not json either"));
    }

    /// Another connection holds a write lock from when this returns until `release` is sent (or
    /// dropped): the join handle ends once it's released.
    fn lock_until(data: &Path) -> (std::thread::JoinHandle<()>, std::sync::mpsc::Sender<()>) {
        let (locked, held) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let path = data.join(FILE);
        let thread = std::thread::spawn(move || {
            let conn = wait(async { libsql::Builder::new_local(path).build().await?.connect() }).unwrap();
            wait(conn.execute_batch("BEGIN IMMEDIATE")).unwrap();
            locked.send(()).unwrap();
            let _ = released.recv();
            wait(conn.execute_batch("COMMIT")).unwrap();
        });
        held.recv().unwrap();
        (thread, release)
    }

    /// Another connection saving or closing at a start is waited for, not refused at once.
    #[test]
    fn a_start_waits_for_a_write_lock_held_for_a_moment() {
        let dir = tempfile::tempdir().unwrap();
        let Loaded { mut store, .. } = load(dir.path());
        let kept = record(&mut store, &torrent(), Wants::Run);
        store.save([&kept]).unwrap();
        drop(store);
        let (holder, release) = lock_until(dir.path());
        // A moment, shorter than the wait: a fixed time, as libsql says nothing of a statement
        // waiting for a lock, so nothing else can say the load has begun to wait.
        let releasing = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            let _ = release.send(());
        });
        let started = std::time::Instant::now();
        let loaded = load(dir.path());
        assert!(started.elapsed() >= Duration::from_millis(100), "it waited: {:?}", started.elapsed());
        assert_eq!(loaded.records, vec![kept]);
        holder.join().unwrap();
        releasing.join().unwrap();
    }

    /// Every file in `dir`, with its bytes.
    fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        names(dir).into_iter().map(|name| (name.clone(), std::fs::read(dir.join(&name)).unwrap_or_default())).collect()
    }

    /// A database another connection holds the write lock of for longer than the wait, and one
    /// that can't be read, aren't damaged: they're left as they are, with no `records.invalid*`,
    /// and load once they can be reached.
    #[test]
    fn a_busy_or_unreachable_database_is_left_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let Loaded { mut store, .. } = load(dir.path());
        let kept = record(&mut store, &torrent(), Wants::Run);
        store.save([&kept]).unwrap();
        drop(store);
        let before = files(dir.path());

        let (holder, release) = lock_until(dir.path());
        assert!(Store::load(dir.path(), &dir.path().join("session")).is_err(), "busy");
        assert!(!names(dir.path()).iter().any(|n| n.starts_with("records.invalid")), "{:?}", names(dir.path()));
        assert_eq!(files(dir.path())[FILE], before[FILE], "as it was");
        release.send(()).unwrap();
        holder.join().unwrap();
        assert_eq!(load(dir.path()).records, vec![kept.clone()], "once it's free");

        let path = dir.path().join(FILE);
        crate::platform::set_mode(&path, 0o000).unwrap();
        let unreachable = Store::load(dir.path(), &dir.path().join("session"));
        crate::platform::set_mode(&path, 0o644).unwrap();
        assert!(unreachable.is_err(), "unreachable");
        assert!(!names(dir.path()).iter().any(|n| n.starts_with("records.invalid")), "{:?}", names(dir.path()));
        assert_eq!(load(dir.path()).records, vec![kept], "once it's readable");
    }

    /// Only a database that is bad itself is judged damaged, by SQLite's result code, extended
    /// ones too.
    #[test]
    fn only_corrupt_or_foreign_results_judge_a_database_damaged() {
        let (busy, locked, readonly, ioerr, full, cantopen) = (5, 6, 8, 10, 13, 14);
        for code in [busy, locked, readonly, ioerr, full, cantopen, 3 /* perm */, 5 | 2 << 8, 13 | 1 << 8, 10 | 3 << 8] {
            assert!(!damaged(code), "{code} leaves the database as it is");
            assert!(matches!(NotOpened::from(libsql::Error::SqliteFailure(code, String::new())), NotOpened::Failed(_)));
        }
        for code in [1, 11, 26, 11 | 1 << 8] {
            assert!(damaged(code), "{code}");
            assert!(matches!(NotOpened::from(libsql::Error::SqliteFailure(code, String::new())), NotOpened::Damaged(_)));
        }
    }

    /// A rollback that failed leaves its transaction open: the next save ends it and goes on,
    /// as does one for a save that failed. (libsql's own `Transaction` would panic the actor.)
    #[test]
    fn a_transaction_left_open_is_ended_by_the_next_save() {
        let dir = tempfile::tempdir().unwrap();
        let Loaded { mut store, .. } = load(dir.path());
        let kept = record(&mut store, &torrent(), Wants::Run);
        wait(store.conn.execute("BEGIN IMMEDIATE", ())).unwrap();
        store.save([&kept]).unwrap();
        assert!(store.conn.is_autocommit());
        assert_eq!(load(dir.path()).records, vec![kept]);
    }

    /// A crash between moving the files aside never leaves the old log beside a new database.
    #[test]
    fn a_crash_while_a_database_is_set_aside_leaves_no_old_log_beside_it() {
        for crash_at in 0..4 {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(FILE);
            for suffix in ["", "-wal", "-shm"] {
                std::fs::write(beside(&path, suffix), suffix).unwrap();
            }
            let moved = std::cell::Cell::new(0);
            let result = keep_aside_with(&path, |from, to| {
                if moved.replace(moved.get() + 1) == crash_at {
                    return Err(std::io::Error::other("crashed"));
                }
                std::fs::rename(from, to)
            });
            assert_eq!(result.is_ok(), crash_at == 3, "{crash_at}");
            assert!(path.exists() || !beside(&path, "-wal").exists(), "after {crash_at} renames: {:?}", names(dir.path()));
        }
    }

    /// A failure is made for the next save only (#309): one with nothing to write has no statement
    /// to fail at and succeeds, and the save after it, raising the next id, writes it.
    #[test]
    fn a_failure_made_for_a_save_with_nothing_to_write_is_not_left_for_the_next() {
        let dir = tempfile::tempdir().unwrap();
        let Loaded { mut store, .. } = load(dir.path());
        store.save([]).unwrap();
        store.fail_next_save_after(0);
        store.save([]).unwrap();
        store.next_id();
        store.save([]).unwrap();
        assert_eq!(load(dir.path()).store.next_id, 1);
    }

    /// What one save of a generated sequence does: which of three torrents are in the list, each
    /// with what's wanted and its seeding round; ids given; and whether the save fails partway (as
    /// on a full disk, after so many statements).
    #[derive(Debug, Clone)]
    struct Step {
        torrents: Vec<Option<(Wants, u64)>>,
        ids: u64,
        fails_after: Option<usize>,
    }

    fn step() -> impl Strategy<Value = Step> {
        let torrent = proptest::option::of((proptest::sample::select(lifecycle::samples::wants()), 0..3u64));
        (proptest::collection::vec(torrent, 3), 0..2u64, proptest::option::of(0..4usize)).prop_map(|(torrents, ids, fails_after)| Step {
            torrents,
            ids,
            fails_after,
        })
    }

    proptest! {
        // Every save syncs to the disk: 32 cases per `cargo test`, or `PROPTEST_CASES`.
        #![proptest_config(ProptestConfig {
            cases: std::env::var("PROPTEST_CASES").ok().and_then(|c| c.parse().ok()).unwrap_or(32),
            ..ProptestConfig::default()
        })]

        /// Rollback, not a crash: after any sequence of saves, some failing partway (and rolled
        /// back, never left open), the database holds what the last save
        /// that didn't fail was given, whole: never part of a failed one, never less of one that
        /// followed it (a failed save's changes are written by the next).
        #[test]
        fn a_failed_save_rolls_back_whole_and_the_next_one_writes_what_it_missed(steps in proptest::collection::vec(step(), 1..8)) {
            let dir = tempfile::tempdir().unwrap();
            let Loaded { mut store, .. } = load(dir.path());
            let bytes: Vec<Vec<u8>> = (0..3).map(|n| torrent_of(&[&format!("{n}.bin")])).collect();
            let mut records: Vec<Record> = bytes.iter().map(|b| record(&mut store, b, Wants::Run)).collect();
            let mut kept = (Vec::new(), 0);
            for step in steps {
                let mut now = Vec::new();
                for (record, torrent) in records.iter_mut().zip(&step.torrents) {
                    if let Some((wants, uploaded)) = torrent {
                        record.wants = *wants;
                        record.round = lifecycle::seeding::Round { uploaded: *uploaded, seeded: Duration::from_secs(*uploaded) };
                        now.push(record.clone());
                    }
                }
                for _ in 0..step.ids {
                    store.next_id();
                }
                if let Some(n) = step.fails_after {
                    store.fail_next_save_after(n);
                }
                let saved = store.save(now.iter());
                prop_assert!(saved.is_ok() || step.fails_after.is_some(), "a save that wasn't made to fail did: {saved:?}");
                prop_assert!(store.conn.is_autocommit(), "no transaction is left open");
                if saved.is_ok() {
                    kept = (now, store.next_id);
                }
                let loaded = Store::open(&dir.path().join(FILE), &dir.path().join("session")).map_err(|_| "opens").unwrap();
                let sorted = |mut r: Vec<Record>| { r.sort_by(|a, b| a.info_hash.cmp(&b.info_hash)); r };
                prop_assert_eq!(sorted(loaded.records), sorted(kept.0.clone()));
                prop_assert_eq!(loaded.store.next_id, kept.1);
            }
        }

        /// What's wanted, stopped at a seeding limit too, and the seeding round load back as saved.
        #[test]
        fn wants_and_the_seeding_round_load_back(wants in proptest::sample::select(lifecycle::samples::wants()), uploaded in 0..u64::MAX / 2, secs in 0..u64::MAX / 4) {
            let dir = tempfile::tempdir().unwrap();
            let Loaded { mut store, .. } = load(dir.path());
            let mut record = record(&mut store, &torrent(), wants);
            record.round = lifecycle::seeding::Round { uploaded, seeded: Duration::from_secs(secs) };
            store.save([&record]).unwrap();
            prop_assert_eq!(load(dir.path()).records, vec![record]);
        }
    }
}
