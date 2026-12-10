//! What the actor has under way off its own turn, in one place: Delete's, Move to Trash's and Replace's
//! trashing, undos putting files back, Moves and their copies, and the steps held or put off until a
//! torrent is ready. The actor starts each and handles its end as a message.

use std::collections::{BTreeMap, BTreeSet};

use proto::TorrentId;
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use super::{Deleting, PutBack, filetrash, moving, over};
use crate::engine::trash::{self, Trashed};

pub(super) struct InFlight {
    /// Delete's trashing, a blocking task per torrent [`Phase::Deleting`]: how it went, of how
    /// many items it planned.
    pub(super) trashing: JoinSet<(TorrentId, trash::Carried, usize)>,
    /// Each item a trashing moves, as it goes, so a crash still knows where it went.
    pub(super) went: mpsc::UnboundedReceiver<(TorrentId, Trashed)>,
    pub(super) went_tx: mpsc::UnboundedSender<(TorrentId, Trashed)>,
    /// Each torrent being deleted: its step, the client waiting, and what aborts it.
    pub(super) deletes: BTreeMap<TorrentId, Deleting>,
    /// Moving files to the Trash (`filetrash.rs`), a blocking task per torrent in `file_trashes`.
    pub(super) file_trashing: JoinSet<filetrash::Ended>,
    /// Each torrent whose files are being trashed: its step, the client waiting, the priorities
    /// they had, and what aborts it.
    pub(super) file_trashes: BTreeMap<TorrentId, filetrash::Pending>,
    /// Replace's trashing and making again (`over.rs`), a blocking task per torrent.
    pub(super) over_trashing: JoinSet<over::Ended>,
    /// Each torrent whose files a Replace is trashing: its step.
    pub(super) overs: BTreeMap<TorrentId, u64>,
    /// Each undo putting files back, by step: what it did with each item.
    pub(super) putting_back: JoinSet<(u64, TorrentId, PutBack)>,
    /// The steps held, by step and torrent, while librqbit reads the pieces it saved of their torrent
    /// ([`lib::Lib::Resuming`]): started once it's done (`steps.rs`).
    pub(super) held: BTreeSet<(u64, TorrentId)>,
    /// The undos' parts whose files are back but whose torrent, to run, hasn't started yet
    /// ([`Actor::start_put_off`], #468's review), by step and torrent: over once it starts (or is no
    /// longer to), so no command overtakes the start meanwhile ([`Actor::end_started`]).
    pub(super) starting: BTreeMap<(u64, TorrentId), proto::Undoable>,
    /// The undos under way by step: all of each was checked as its first part started (#1032).
    pub(super) undos: BTreeSet<u64>,
    /// Each move under way (`moving.rs`), by torrent, and the tasks moving their files.
    pub(super) moves: BTreeMap<TorrentId, moving::Mover>,
    pub(super) move_tasks: JoinSet<(TorrentId, moving::Moved)>,
    /// What each copy copied so far, by torrent: done and total bytes.
    pub(super) copied: mpsc::UnboundedReceiver<(TorrentId, u64, u64)>,
    pub(super) copied_tx: mpsc::UnboundedSender<(TorrentId, u64, u64)>,
}

impl InFlight {
    pub(super) fn new() -> Self {
        let (went_tx, went) = mpsc::unbounded_channel();
        let (copied_tx, copied) = mpsc::unbounded_channel();
        Self {
            trashing: JoinSet::new(),
            went,
            went_tx,
            deletes: BTreeMap::new(),
            file_trashing: JoinSet::new(),
            file_trashes: BTreeMap::new(),
            over_trashing: JoinSet::new(),
            overs: BTreeMap::new(),
            putting_back: JoinSet::new(),
            held: BTreeSet::new(),
            starting: BTreeMap::new(),
            undos: BTreeSet::new(),
            moves: BTreeMap::new(),
            move_tasks: JoinSet::new(),
            copied,
            copied_tx,
        }
    }
}
