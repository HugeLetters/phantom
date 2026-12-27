//! What the actor has under way off its own turn, in one place: Delete's, Move to Trash's and Replace's
//! trashing, undos putting files back, Moves and their copies, and the steps held or put off until a
//! torrent is ready. The actor starts each and handles its end as a message.
//!
//! A torrent does one of these at a time (`Doing`), as its lane runs one step at a time: a Delete's
//! trashing, a Move to Trash, a Replace, a move, or an undo's part waiting for its start. A step held
//! for it is apart, as it waits beside one: a move a start finishes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use proto::TorrentId;
use tokio::sync::mpsc;
use tokio::task::{JoinError, JoinSet};

use super::{PutBack, filetrash, moving, over};
use crate::engine::trash::{self, Trashed};

/// How a blocking task of the actor's ended, by what it was ([`Actor::task_ended`](super::Actor::task_ended)).
pub(super) enum TaskEnd {
    /// Delete's trashing, of a torrent [`Phase::Deleting`]: how it went, of how many items it planned.
    Trashed(TorrentId, trash::Carried, usize),
    /// A Move to Trash's (`filetrash.rs`).
    FilesTrashed(filetrash::Ended),
    /// Replace's trashing and making again (`over.rs`).
    Replaced(over::Ended),
    /// An undo putting files back, by step: what it did with each item.
    PutBack(u64, TorrentId, PutBack),
    /// A move's (`moving.rs`).
    Move(TorrentId, moving::Moved),
}

impl TaskEnd {
    /// The torrent it was of.
    pub(super) fn torrent(&self) -> TorrentId {
        match self {
            Self::Trashed(id, ..) | Self::PutBack(_, id, _) | Self::Move(id, _) => *id,
            Self::FilesTrashed(ended) => ended.id,
            Self::Replaced(ended) => ended.id,
        }
    }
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

/// What runs off the actor on one torrent's behalf, the part of a step on its lane (but a Delete or a
/// move a start finishes): one at a time, as its lane runs one step at a time.
enum Doing {
    /// A Delete's trashing: its step (none: one a start finishes whose step ended already), and what
    /// stops it after the item in flight.
    Deleting { seq: Option<u64>, stop: Arc<AtomicBool> },
    /// A Move to Trash: its step, the priorities its files had, and what aborts it.
    TrashingFiles(filetrash::Pending),
    /// A Replace trashing the person's files: its step.
    Replacing { seq: u64 },
    /// A move (`moving.rs`).
    Moving(moving::Mover),
    /// An undo's part whose files are back but whose torrent, to run, hasn't started yet
    /// ([`Actor::start_put_off`](super::Actor::start_put_off), #468's review): over once it starts (or
    /// is no longer to), so no command overtakes the start meanwhile. Its step, and what it put back.
    Starting { seq: u64, back: (proto::Undoable, Vec<proto::InTrash>) },
}

/// How far a step held is with the look at its torrent's files that it starts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Held {
    /// None is asked for yet: its torrent isn't ready.
    Before,
    /// It waits for the one under way.
    Looking,
    /// It had it, or needs none.
    Looked,
    /// It's done, and answered once what librqbit wrote is noted (`noting.rs`).
    Done,
}

/// What the actor has under way off its own turn. The actor's loop reads the tasks' ends and what
/// they report as they go (`tasks`, `went`, `copied`) directly, each its own field so one `select!`
/// waits on all three; the rest is asked through the methods below.
pub(super) struct Work {
    /// The blocking tasks under way, of every kind.
    pub(super) tasks: Tasks,
    /// Each item a Delete's trashing moves, as it goes, so a crash still knows where it went.
    pub(super) went: mpsc::UnboundedReceiver<(TorrentId, Trashed)>,
    went_tx: mpsc::UnboundedSender<(TorrentId, Trashed)>,
    /// What each copy copied so far, by torrent: done and total bytes.
    pub(super) copied: mpsc::UnboundedReceiver<(TorrentId, u64, u64)>,
    copied_tx: mpsc::UnboundedSender<(TorrentId, u64, u64)>,
    /// What runs on each torrent's behalf.
    doing: BTreeMap<TorrentId, Doing>,
    /// The steps held, by step and torrent, while librqbit reads the pieces it saved of their torrent
    /// ([`lib::Lib::Resuming`](super::lib::Lib::Resuming)), a move a start finishes moves it, or its files
    /// are looked at (`looking.rs`), or those set Off read: started once that's over (`steps.rs`). Beside what the
    /// torrent is [`Doing`]: that move is.
    held: BTreeMap<(u64, TorrentId), Held>,
    /// The files set Off being read now (rule 6, `letgo.rs`), by info hash and index: a read outlives its
    /// torrent, and makes the stub of whichever comes back (#1121).
    reading_off: BTreeSet<(String, usize)>,
}

impl Work {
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
            copied,
            copied_tx,
            doing: BTreeMap::new(),
            held: BTreeMap::new(),
            reading_off: BTreeSet::new(),
        }
    }

    /// Torrent `id` begins `doing`: nothing else runs on its behalf.
    fn begin(&mut self, id: TorrentId, doing: Doing) {
        let before = self.doing.insert(id, doing);
        debug_assert!(before.is_none(), "torrent {id} does one thing at a time");
    }

    /// What torrent `id` does, taken if `taken` says it's that.
    fn end<T>(&mut self, id: TorrentId, taken: impl FnOnce(Doing) -> Result<T, Doing>) -> Option<T> {
        let doing = self.doing.remove(&id)?;
        match taken(doing) {
            Ok(done) => Some(done),
            Err(doing) => {
                self.doing.insert(id, doing);
                None
            }
        }
    }

    /// Nothing runs off the actor and no step is held: a stop may end.
    pub(super) fn idle(&self) -> bool {
        self.tasks.is_empty() && self.held.is_empty()
    }

    /// Where a Delete's trashing reports each item as it goes.
    pub(super) fn went_sender(&self) -> mpsc::UnboundedSender<(TorrentId, Trashed)> {
        self.went_tx.clone()
    }

    /// Where a move's copy reports what it copied so far.
    pub(super) fn copied_sender(&self) -> mpsc::UnboundedSender<(TorrentId, u64, u64)> {
        self.copied_tx.clone()
    }

    /// Torrent `id`'s Delete, step `seq` (none: one a start finishes), begins its trashing: what stops it.
    pub(super) fn delete(&mut self, id: TorrentId, seq: Option<u64>) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        self.begin(id, Doing::Deleting { seq, stop: stop.clone() });
        stop
    }

    /// Torrent `id`'s Delete's trashing is over: its step (none: one a start finishes), or none if it
    /// wasn't being deleted.
    pub(super) fn delete_ended(&mut self, id: TorrentId) -> Option<Option<u64>> {
        self.end(id, |doing| if let Doing::Deleting { seq, .. } = doing { Ok(seq) } else { Err(doing) })
    }

    /// Whether a Delete's trashing is under way, of any torrent.
    pub(super) fn deleting(&self) -> bool {
        self.doing.values().any(|doing| matches!(doing, Doing::Deleting { .. }))
    }

    /// Torrent `id`'s Move to Trash is under way, as `pending` says.
    pub(super) fn trash_files(&mut self, id: TorrentId, pending: filetrash::Pending) {
        self.begin(id, Doing::TrashingFiles(pending));
    }

    /// What torrent `id`'s Move to Trash moved, as its files have gone: its step, if it was under way. It's over once
    /// they were looked at.
    pub(super) fn files_went(&mut self, id: TorrentId, carried: trash::Carried) -> Option<u64> {
        let Some(Doing::TrashingFiles(pending)) = self.doing.get_mut(&id) else { return None };
        pending.went = Some(carried);
        Some(pending.seq)
    }

    /// Whether step `seq` is torrent `id`'s Move to Trash whose files have gone.
    pub(super) fn went_by(&self, seq: u64, id: TorrentId) -> bool {
        matches!(self.doing.get(&id), Some(Doing::TrashingFiles(pending)) if pending.seq == seq && pending.went.is_some())
    }

    /// Torrent `id`'s Move to Trash is over: what it was, if it was under way.
    pub(super) fn files_trashed(&mut self, id: TorrentId) -> Option<filetrash::Pending> {
        self.end(id, |doing| if let Doing::TrashingFiles(pending) = doing { Ok(pending) } else { Err(doing) })
    }

    /// Whether a Move to Trash of torrent `id`'s files is under way.
    pub(super) fn trashing_files(&self, id: TorrentId) -> bool {
        matches!(self.doing.get(&id), Some(Doing::TrashingFiles(_)))
    }

    /// The files of torrent `id` a Move to Trash under way takes, by index: none if none is.
    pub(super) fn files_going(&self, id: TorrentId) -> BTreeSet<usize> {
        if let Some(Doing::TrashingFiles(pending)) = self.doing.get(&id) { pending.files() } else { BTreeSet::new() }
    }

    /// Torrent `id`'s Replace, step `seq`, is trashing its files.
    pub(super) fn replace(&mut self, id: TorrentId, seq: u64) {
        self.begin(id, Doing::Replacing { seq });
    }

    /// Torrent `id`'s Replace is over: its step, if it was under way.
    pub(super) fn replaced(&mut self, id: TorrentId) -> Option<u64> {
        self.end(id, |doing| if let Doing::Replacing { seq } = doing { Ok(seq) } else { Err(doing) })
    }

    /// Whether a Replace of torrent `id` is under way.
    pub(super) fn replacing(&self, id: TorrentId) -> bool {
        matches!(self.doing.get(&id), Some(Doing::Replacing { .. }))
    }

    /// Torrent `id`'s move begins, as `mover` says.
    pub(super) fn begin_move(&mut self, id: TorrentId, mover: moving::Mover) {
        self.begin(id, Doing::Moving(mover));
    }

    /// Torrent `id`'s move under way, if one is.
    pub(super) fn mover(&mut self, id: TorrentId) -> Option<&mut moving::Mover> {
        if let Some(Doing::Moving(mover)) = self.doing.get_mut(&id) { Some(mover) } else { None }
    }

    /// Torrent `id`'s move under way, one a start finishes begun if none is.
    pub(super) fn mover_or_new(&mut self, id: TorrentId) -> &mut moving::Mover {
        if !matches!(self.doing.get(&id), Some(Doing::Moving(_))) {
            self.begin(id, Doing::Moving(moving::Mover::default()));
        }
        self.mover(id).expect("just begun")
    }

    /// Each move under way, by torrent.
    pub(super) fn moves(&self) -> impl Iterator<Item = (TorrentId, &moving::Mover)> {
        self.doing.iter().filter_map(|(id, doing)| if let Doing::Moving(mover) = doing { Some((*id, mover)) } else { None })
    }

    /// Torrent `id`'s move is over: what it was, if one was under way.
    pub(super) fn move_ended(&mut self, id: TorrentId) -> Option<moving::Mover> {
        self.end(id, |doing| if let Doing::Moving(mover) = doing { Ok(mover) } else { Err(doing) })
    }

    /// Undo step `seq`'s part on torrent `id` put `back` what it undid, and waits for its torrent's start.
    pub(super) fn put_off(&mut self, seq: u64, id: TorrentId, back: (proto::Undoable, Vec<proto::InTrash>)) {
        self.begin(id, Doing::Starting { seq, back });
    }

    /// The undos' parts waiting for their torrent's start, by step and torrent.
    pub(super) fn put_off_parts(&self) -> impl Iterator<Item = (u64, TorrentId)> + '_ {
        self.doing.iter().filter_map(|(id, doing)| if let Doing::Starting { seq, .. } = doing { Some((*seq, *id)) } else { None })
    }

    /// Undo step `seq`'s part on torrent `id` waits no more: what it put back, if it waited.
    pub(super) fn started(&mut self, seq: u64, id: TorrentId) -> Option<(proto::Undoable, Vec<proto::InTrash>)> {
        self.end(id, |doing| match doing {
            Doing::Starting { seq: of, back } if of == seq => Ok(back),
            doing @ (Doing::Deleting { .. }
            | Doing::TrashingFiles(_)
            | Doing::Replacing { .. }
            | Doing::Moving(_)
            | Doing::Starting { .. }) => Err(doing),
        })
    }

    /// Whether any undo's part waits for its torrent's start.
    pub(super) fn starts_put_off(&self) -> bool {
        self.doing.values().any(|doing| matches!(doing, Doing::Starting { .. }))
    }

    /// Step `seq`'s part on torrent `id` is held until its torrent is ready.
    pub(super) fn hold(&mut self, seq: u64, id: TorrentId, held: Held) {
        self.held.insert((seq, id), held);
    }

    /// Whether a step waits for a look at torrent `id`'s files.
    pub(super) fn awaits_look(&self, id: TorrentId) -> bool {
        self.held.iter().any(|((_, of), held)| *of == id && *held == Held::Looking)
    }

    /// The look at torrent `id`'s files is over: the step that waits for it has it.
    pub(super) fn looked(&mut self, id: TorrentId) {
        for (_, held) in self.held.iter_mut().filter(|((_, of), held)| *of == id && **held == Held::Looking) {
            *held = Held::Looked;
        }
    }

    /// The parts held, by step and torrent.
    pub(super) fn held(&self) -> impl Iterator<Item = (u64, TorrentId, Held)> + '_ {
        self.held.iter().map(|(&(seq, id), &held)| (seq, id, held))
    }

    /// Step `seq`'s part on torrent `id` is held no more.
    pub(super) fn release(&mut self, seq: u64, id: TorrentId) {
        self.held.remove(&(seq, id));
    }

    /// Every part held, held no more.
    pub(super) fn release_all(&mut self) -> BTreeMap<(u64, TorrentId), Held> {
        std::mem::take(&mut self.held)
    }

    /// Whether any part is held.
    pub(super) fn holds_any(&self) -> bool {
        !self.held.is_empty()
    }

    /// The process dies, as a test's kill has it: each Delete's trashing stops after the item in flight
    /// and does nothing more, its folder not tidied (#1299). A thread of a dead process does nothing.
    #[cfg(test)]
    pub(super) fn crashed(&self) {
        for doing in self.doing.values() {
            match doing {
                Doing::Deleting { stop, .. } => stop.store(true, Ordering::SeqCst),
                Doing::TrashingFiles(_) | Doing::Replacing { .. } | Doing::Moving(_) | Doing::Starting { .. } => {}
            }
        }
    }

    /// Aborts running step `seq`: each trashing of it (a Delete's, a Move to Trash's) stops after the
    /// item in flight, and its parts held are held no more: their torrents, whose parts never started.
    pub(super) fn abort(&mut self, seq: u64) -> Vec<TorrentId> {
        for doing in self.doing.values() {
            match doing {
                Doing::Deleting { seq: Some(of), stop } if *of == seq => stop.store(true, Ordering::SeqCst),
                Doing::TrashingFiles(pending) if pending.seq == seq => pending.stop.store(true, Ordering::SeqCst),
                Doing::Deleting { .. } | Doing::TrashingFiles(_) | Doing::Replacing { .. } | Doing::Moving(_) | Doing::Starting { .. } => {}
            }
        }
        let held: Vec<TorrentId> = self.held.keys().filter(|(s, id)| *s == seq && !self.went_by(seq, *id)).map(|(_, id)| *id).collect();
        for id in &held {
            self.held.remove(&(seq, *id));
        }
        held
    }

    /// File `index` set Off of the torrent with `info_hash` is to be read.
    pub(super) fn read_off(&mut self, info_hash: &str, index: usize) {
        self.reading_off.insert((info_hash.to_owned(), index));
    }

    /// Whether file `index` set Off of the torrent with `info_hash` is being read.
    pub(super) fn reads_off(&self, info_hash: &str, index: usize) -> bool {
        self.reading_off.contains(&(info_hash.to_owned(), index))
    }

    /// The read of file `index` set Off of the torrent with `info_hash` is over.
    pub(super) fn off_read(&mut self, info_hash: String, index: usize) {
        self.reading_off.remove(&(info_hash, index));
    }

    /// Whether a read of a file set Off of the torrent with `info_hash` is under way.
    pub(super) fn reading_off(&self, info_hash: &str) -> bool {
        self.reading_off.iter().any(|(hash, _)| hash == info_hash)
    }
}
