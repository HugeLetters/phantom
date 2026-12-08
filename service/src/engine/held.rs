//! A torrent librqbit has, as Phantom sees it: what it has of each file is told from its pieces.

use std::collections::BTreeSet;
use std::ops::Deref;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use librqbit::api::TorrentIdOrHash;
use librqbit::{Api, ManagedTorrent, Session, TorrentStats, TorrentStatsState};

use super::bitv;

/// librqbit's torrent, with its [`stats`](Held::stats) put right.
#[derive(Clone)]
pub struct Held {
    torrent: Arc<ManagedTorrent>,
    /// The session it's in, the only one that tells its pieces.
    session: Weak<Session>,
    /// What it had of each file as [`Held::written`] last looked: at first, librqbit's own report once
    /// it's done reading what it had after this add ([`Held::baseline`]). In memory, with this add of it
    /// alone: a take-out drops it, and nothing else sets it, so nothing done to the record (an undo, a
    /// let-go, a drive back) makes it say librqbit wrote what it didn't (rule 10, #859).
    seen: Arc<Mutex<Option<Vec<u64>>>>,
}

impl Held {
    pub fn new(torrent: Arc<ManagedTorrent>, session: &Arc<Session>) -> Self {
        Self { torrent, session: Arc::downgrade(session), seen: Arc::default() }
    }

    /// Takes librqbit's first report of what it has of each file since this add, once it's done reading
    /// what it had (its saved pieces, or a check): what [`Held::written`] compares with. Once; before
    /// that, nothing. Each poll asks, so it's taken as early as the actor looks.
    pub fn baseline(&self) {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if seen.is_none() {
            *seen = self.reported();
        }
    }

    /// The files librqbit may have written into since this last said (rule 10): while it runs the
    /// torrent, each of `normal` (those it gets) it hasn't whole, or has more of than then. What it has of
    /// those is what the next call compares with: the caller keeps their notes anew. None it doesn't get:
    /// what it writes of a piece one set Off shares goes aside, or into a file it makes, noted Made then.
    pub fn written(&self, normal: &BTreeSet<usize>) -> BTreeSet<usize> {
        if self.torrent.live().is_none() {
            return BTreeSet::new();
        }
        self.baseline();
        let Some(now) = self.reported() else { return BTreeSet::new() };
        let Ok(lens) = self.torrent.with_metadata(|m| m.file_infos.iter().map(|f| f.len).collect::<Vec<_>>()) else {
            return BTreeSet::new();
        };
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(seen) = seen.as_mut() else { return BTreeSet::new() };
        let written: BTreeSet<usize> = normal
            .iter()
            .copied()
            // A file of no known length is judged by the count alone.
            .filter(|&i| {
                now.get(i).is_some_and(|&had| lifecycle::gate::wrote(had, lens.get(i).copied().unwrap_or(0), seen.get(i).copied()))
            })
            .collect();
        for &i in &written {
            if let (Some(was), Some(had)) = (seen.get_mut(i), now.get(i)) {
                *was = *had;
            }
        }
        written
    }

    /// The files of `off` (set Off) librqbit has more of than this last said: a piece under way as it was
    /// set Off, finished since (rule 6). What it has of those is what the next call compares with.
    pub fn grew(&self, off: &BTreeSet<usize>) -> BTreeSet<usize> {
        if self.torrent.live().is_none() {
            return BTreeSet::new();
        }
        self.baseline();
        let Some(now) = self.reported() else { return BTreeSet::new() };
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(seen) = seen.as_mut() else { return BTreeSet::new() };
        let grew: BTreeSet<usize> =
            off.iter().copied().filter(|&i| now.get(i).is_some_and(|&had| seen.get(i).is_some_and(|&was| had > was))).collect();
        for &i in &grew {
            if let (Some(was), Some(had)) = (seen.get_mut(i), now.get(i)) {
                *was = *had;
            }
        }
        grew
    }

    /// What it has of each file, once librqbit says: not while it reads what it has (a check, or
    /// sampling its saved pieces), nor once it failed.
    fn reported(&self) -> Option<Vec<u64>> {
        let stats = self.stats();
        let reading = matches!(stats.state, TorrentStatsState::Initializing { .. } | TorrentStatsState::Error);
        (!reading && !stats.file_progress.is_empty()).then_some(stats.file_progress)
    }

    /// librqbit's stats, with what it has of each file counted from the pieces it has (#414).
    /// Its own count per file isn't: it adds a piece to it in a step of its own, after having it. A
    /// pause between the two leaves the piece out for good, and one got twice (its file set Off and
    /// Normal while it's hashed) is added twice, so a whole file counts as more than its size. Once
    /// librqbit counts right, this can go.
    pub fn stats(&self) -> TorrentStats {
        // Its pieces after its stats: what it's finished with is always had.
        let mut stats = self.torrent.stats();
        // It says nothing per file while it checks, or failed.
        if !stats.file_progress.is_empty()
            && let Some(had) = self.file_progress()
        {
            stats.file_progress = had;
        }
        stats
    }

    /// The pieces it has now, one bit each as librqbit saves them; `None` unless the session still has
    /// it, running or stopped.
    pub fn pieces(&self) -> Option<Vec<u8>> {
        let session = self.session.upgrade()?;
        let id = TorrentIdOrHash::Id(self.torrent.id());
        // Taken out and added again, its id is another's.
        session.get(id).filter(|t| Arc::ptr_eq(t, &self.torrent))?;
        let (pieces, _) = Api::new(session, None).api_dump_haves(id).ok()?;
        Some(pieces.as_raw_slice().to_vec())
    }

    /// What its pieces say it has of each file; `None` unless the session still has it, running or
    /// stopped.
    fn file_progress(&self) -> Option<Vec<u64>> {
        let pieces = self.pieces()?;
        let (lens, piece_length) = self
            .torrent
            .with_metadata(|m| (m.file_infos.iter().map(|f| f.len).collect::<Vec<_>>(), m.info.lengths().default_piece_length()))
            .ok()?;
        Some(bitv::file_progress(&pieces, &lens, piece_length))
    }
}

impl Deref for Held {
    type Target = Arc<ManagedTorrent>;

    fn deref(&self) -> &Arc<ManagedTorrent> {
        &self.torrent
    }
}
