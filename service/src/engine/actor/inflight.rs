//! What the actor has under way off its own turn, in one place: Delete's, Move to Trash's and Replace's
//! trashing, undos putting files back, Moves and their copies, and the steps held or put off until a
//! torrent is ready. The actor starts each and handles its end as a message.

use std::collections::{BTreeMap, BTreeSet};

use proto::TorrentId;
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use super::{Deleting, PutBack, filetrash, moving, over};
use crate::engine::trash::{self, Trashed};

/// How a blocking task of the actor's ended, by what it was ([`Actor::task_ended`](super::Actor::task_ended)).
pub(super) enum TaskEnd {
    /// Delete's trashing, of a torrent [`Phase::Deleting`]: how it went, of how many items it planned.
    Trashed(TorrentId, trash::Carried, usize),
    /// A Move to Trash's (`filetrash.rs`), of a torrent in `file_trashes`.
    FilesTrashed(filetrash::Ended),
    /// Replace's trashing and making again (`over.rs`).
    Replaced(over::Ended),
    /// An undo putting files back, by step: what it did with each item.
    PutBack(u64, TorrentId, PutBack),
    /// A move's (`moving.rs`), of a torrent in `moves`.
    Move(TorrentId, moving::Moved),
}

pub(super) struct InFlight {
    /// The blocking tasks under way, of every kind.
    pub(super) tasks: JoinSet<TaskEnd>,
    /// Each item a Delete's trashing moves, as it goes, so a crash still knows where it went.
    pub(super) went: mpsc::UnboundedReceiver<(TorrentId, Trashed)>,
    pub(super) went_tx: mpsc::UnboundedSender<(TorrentId, Trashed)>,
    /// Each torrent being deleted: its step, the client waiting, and what aborts it.
    pub(super) deletes: BTreeMap<TorrentId, Deleting>,
    /// Each torrent whose files are being trashed: its step, the client waiting, the priorities
    /// they had, and what aborts it.
    pub(super) file_trashes: BTreeMap<TorrentId, filetrash::Pending>,
    /// Each torrent whose files a Replace is trashing: its step.
    pub(super) overs: BTreeMap<TorrentId, u64>,
    /// The steps held, by step and torrent, while librqbit reads the pieces it saved of their torrent
    /// ([`lib::Lib::Resuming`]): started once it's done (`steps.rs`).
    pub(super) held: BTreeSet<(u64, TorrentId)>,
    /// The undos' parts whose files are back but whose torrent, to run, hasn't started yet
    /// ([`Actor::start_put_off`], #468's review), by step and torrent: over once it starts (or is no
    /// longer to), so no command overtakes the start meanwhile ([`Actor::end_started`]).
    pub(super) starting: BTreeMap<(u64, TorrentId), (proto::Undoable, Vec<proto::InTrash>)>,
    /// Each move under way (`moving.rs`), by torrent.
    pub(super) moves: BTreeMap<TorrentId, moving::Mover>,
    /// What each copy copied so far, by torrent: done and total bytes.
    pub(super) copied: mpsc::UnboundedReceiver<(TorrentId, u64, u64)>,
    pub(super) copied_tx: mpsc::UnboundedSender<(TorrentId, u64, u64)>,
}

impl InFlight {
    pub(super) fn new() -> Self {
        let (went_tx, went) = mpsc::unbounded_channel();
        let (copied_tx, copied) = mpsc::unbounded_channel();
        Self {
            tasks: JoinSet::new(),
            went,
            went_tx,
            deletes: BTreeMap::new(),
            file_trashes: BTreeMap::new(),
            overs: BTreeMap::new(),
            held: BTreeSet::new(),
            starting: BTreeMap::new(),
            moves: BTreeMap::new(),
            copied,
            copied_tx,
        }
    }
}
