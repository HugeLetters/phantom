//! What the actor has under way off its own turn, in one place: Delete's, Move to Trash's and Replace's
//! trashing, undos putting files back, Moves and their copies, and the steps held or put off until a
//! torrent is ready. The actor starts each and handles its end as a message.

use std::collections::{BTreeMap, BTreeSet};

use proto::TorrentId;
use tokio::sync::mpsc;
use tokio::task::{JoinError, JoinSet};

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

/// The blocking tasks under way. Each ends as it ends, but where a test lands them by hand
/// (`landing.rs`): then in a fixed order, once every one is over.
pub(super) struct Tasks {
    set: JoinSet<TaskEnd>,
    /// Those over, where a test lands them.
    #[cfg(test)]
    parked: Option<Vec<Result<TaskEnd, JoinError>>>,
}

impl Tasks {
    pub(super) fn spawn_blocking(&mut self, task: impl FnOnce() -> TaskEnd + Send + 'static) {
        self.set.spawn_blocking(task);
    }

    pub(super) fn is_empty(&self) -> bool {
        #[cfg(test)]
        if !self.none_parked() {
            return false;
        }
        self.set.is_empty()
    }

    /// The next that ends; none with none under way. Dropped before it's ready, it loses none.
    pub(super) async fn next(&mut self) -> Option<Result<TaskEnd, JoinError>> {
        #[cfg(test)]
        if let Some(parked) = &mut self.parked {
            while let Some(done) = self.set.join_next().await {
                parked.push(done);
            }
            return self.first(false);
        }
        self.set.join_next().await
    }
}

#[cfg(test)]
impl Tasks {
    pub(super) fn running(&self) -> usize {
        self.set.len()
    }

    /// Those over are parked.
    pub(super) fn park(&mut self) {
        while let Some(done) = self.set.try_join_next() {
            self.parked.as_mut().expect("by hand").push(done);
        }
    }

    pub(super) fn none_parked(&self) -> bool {
        self.parked.as_ref().is_none_or(Vec::is_empty)
    }

    /// The first parked, by what it is, then its torrent, or (`last`) the last.
    pub(super) fn first(&mut self, last: bool) -> Option<Result<TaskEnd, JoinError>> {
        let parked = self.parked.as_mut()?;
        Some(parked.remove(first(parked, last, order)?))
    }
}

/// Which of `parked` is first in their `order`, or (`last`) last.
#[cfg(test)]
pub(super) fn first<T>(parked: &[T], last: bool, order: impl Fn(&T) -> (u8, TorrentId, usize)) -> Option<usize> {
    let of = |&i: &usize| order(&parked[i]);
    if last { (0..parked.len()).max_by_key(of) } else { (0..parked.len()).min_by_key(of) }
}

/// What a task was, and its torrent.
#[cfg(test)]
pub(super) fn order(done: &Result<TaskEnd, JoinError>) -> (u8, TorrentId, usize) {
    match done {
        Ok(TaskEnd::Trashed(id, ..)) => (0, *id, 0),
        Ok(TaskEnd::FilesTrashed(ended)) => (1, ended.id, 0),
        Ok(TaskEnd::Replaced(ended)) => (2, ended.id, 0),
        Ok(TaskEnd::PutBack(_, id, _)) => (3, *id, 0),
        Ok(TaskEnd::Move(id, _)) => (4, *id, 0),
        Err(_) => (5, 0, 0),
    }
}

pub(super) struct InFlight {
    /// The blocking tasks under way, of every kind.
    pub(super) tasks: Tasks,
    /// Each item a Delete's trashing moves, as it goes, so a crash still knows where it went.
    pub(super) went: mpsc::UnboundedReceiver<(TorrentId, Trashed)>,
    pub(super) went_tx: mpsc::UnboundedSender<(TorrentId, Trashed)>,
    /// Each torrent being deleted: its step, the client waiting, and what aborts it.
    pub(super) deletes: BTreeMap<TorrentId, Deleting>,
    /// Each torrent whose files are being trashed: its step, the client waiting, the priorities
    /// they had, and what aborts it.
    pub(super) file_trashes: BTreeMap<TorrentId, filetrash::Pending>,
    /// The files set Off being read now (rule 6, `letgo.rs`), by info hash and index: a read outlives its
    /// torrent, and makes the stub of whichever comes back (#1121).
    pub(super) reading_off: BTreeSet<(String, usize)>,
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
    /// Its tasks landed by a test's hand, if `by_hand`.
    #[cfg(test)]
    pub(super) fn landing_by_hand(mut self, by_hand: bool) -> Self {
        self.tasks.parked = by_hand.then(Vec::new);
        self
    }

    pub(super) fn new() -> Self {
        let (went_tx, went) = mpsc::unbounded_channel();
        let (copied_tx, copied) = mpsc::unbounded_channel();
        Self {
            tasks: Tasks {
                set: JoinSet::new(),
                #[cfg(test)]
                parked: None,
            },
            went,
            went_tx,
            deletes: BTreeMap::new(),
            file_trashes: BTreeMap::new(),
            reading_off: BTreeSet::new(),
            overs: BTreeMap::new(),
            held: BTreeSet::new(),
            starting: BTreeMap::new(),
            moves: BTreeMap::new(),
            copied,
            copied_tx,
        }
    }
}
