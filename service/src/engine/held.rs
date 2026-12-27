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
    /// What the files' notes were last kept by: at first, librqbit's own report once
    /// it's done reading what it had after this add ([`Held::baseline`]). In memory, with this add of it
    /// alone: a take-out drops it, and nothing else sets it, so nothing done to the record (an undo, a
    /// let-go, a drive back) makes it say librqbit wrote what it didn't (rule 10, #859).
    seen: Arc<Mutex<Seen>>,
}

#[derive(Default)]
struct Seen {
    /// What it had of each file as its note was kept.
    had: Option<Vec<u64>>,
    /// The files not noted since it was stopped ([`Held::stopped`]).
    unnoted: BTreeSet<usize>,
}

/// The files librqbit may have written into ([`Held::written`]), by index.
#[derive(Debug, Clone, Default)]
pub struct Written {
    pub files: BTreeSet<usize>,
    /// What it had of each file then.
    had: Vec<u64>,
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
        if seen.had.is_none() {
            seen.had = self.reported();
        }
    }

    /// The files librqbit may have written into since their notes were last kept ([`Held::kept`], rule 10): while it
    /// runs the torrent, each of `normal` (those it gets) it hasn't whole, or has more of than then, and each of `off`
    /// (set Off) it has more of, a piece under way as it was set Off, finished since (rule 6). What else it writes of a piece one set Off shares goes aside, or into a file it
    /// makes, noted Made then.
    pub fn written(&self, normal: &BTreeSet<usize>, off: &BTreeSet<usize>) -> Written {
        self.baseline();
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let mut written = Written::default();
        let running = self.torrent.live().and_then(|_| self.reported());
        let (Some(now), Some(was)) = (running, seen.had.as_ref()) else { return written };
        let Ok(lens) = self.torrent.with_metadata(|m| m.file_infos.iter().map(|f| f.len).collect::<Vec<_>>()) else { return written };
        let of = |had: &[u64], i: usize| had.get(i).copied();
        // A file of no known length is judged by the count alone.
        let wrote = |i: usize| of(&now, i).is_some_and(|had| lifecycle::gate::wrote(had, of(&lens, i).unwrap_or(0), of(was, i)));
        let grew = |i: usize| of(&now, i).zip(of(was, i)).is_some_and(|(had, was)| had > was);
        written.files.extend(normal.iter().copied().filter(|&i| wrote(i)).chain(off.iter().copied().filter(|&i| grew(i))));
        written.had = now;
        written
    }

    /// Whether what a look sees may be noted as the torrent's, begun once it had `written`: it runs still, or was
    /// stopped by Phantom before the look began. Not once it stopped since, an Error of its own included: what's at its
    /// paths may be as a person left it.
    pub fn vouches(&self, written: &Written) -> bool {
        // What it had is said only while it runs.
        let ran = !written.had.is_empty();
        self.torrent.live().is_some() || (!ran && !matches!(self.torrent.stats().state, TorrentStatsState::Error))
    }

    /// The notes of `files` keep them as they were once it had `written`, or later: what it had of each then is
    /// what [`Held::written`] compares with from now.
    pub fn kept(&self, written: &Written, files: &BTreeSet<usize>) {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.unnoted.retain(|i| !files.contains(i));
        for &i in files {
            if let (Some(was), Some(had)) = (seen.had.as_mut().and_then(|had| had.get_mut(i)), written.had.get(i)) {
                *was = *had;
            }
        }
    }

    /// It was stopped, and `files` are to be noted as it left them.
    pub fn stopped(&self, files: BTreeSet<usize>) {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner).unnoted.extend(files);
    }

    /// Those of [`Held::stopped`] whose notes weren't kept since: what's at their paths may be as a person left it.
    pub fn unnoted(&self) -> BTreeSet<usize> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner).unnoted.clone()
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
