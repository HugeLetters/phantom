//! What tests hold and read in the actor, apart from what it works with: every field here is a
//! test's gate, fault, crash point or counter, and none ships (`Actor::hooks` is `#[cfg(test)]`).

use super::{Actor, Hook, News, Phase, files, landing, letgo, moving};
use proto::TorrentId;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::Arc,
};
use tokio::sync::oneshot;

#[derive(Default)]
pub(in crate::engine) struct Hooks {
    /// Where a test lands what background jobs come to by hand (`landing.rs`).
    pub(in crate::engine) landing: Option<landing::Landing>,
    /// How many polls found nothing new, after which no snapshot was built.
    pub(in crate::engine) quiet_polls: u64,
    /// The jobs under way that send the actor what they come to, each with a clone, for [`Hooks::landing`].
    pub(in crate::engine) jobs: Arc<()>,
    /// Where a test holds the actor in a size check, as its files change: past that many more of the
    /// files it looks at ([`Hooks::look`]). What the tick's looks find is left to land.
    pub(in crate::engine) at_size_check: Option<(usize, Arc<files::Gate>)>,
    /// As if the process died during the stop once this is sent: a test's.
    pub(in crate::engine) dies_while_stopping: Option<oneshot::Receiver<()>>,
    /// Where a test holds the actor itself as its stop begins, in a call that doesn't return, as
    /// a read waiting on a privacy prompt held it.
    pub(in crate::engine) stop_gate: Arc<files::Gate>,
    /// Every path the watcher (or a refused add) reported, for tests to look at.
    pub(in crate::engine) changed: Vec<PathBuf>,
    /// What the drive watch told, for tests to look at.
    pub(in crate::engine) news: Vec<News>,
    /// Set as a stop begins, for tests to wait on: the actor answers nothing then.
    pub(in crate::engine) stopping: Arc<std::sync::atomic::AtomicBool>,
    /// How many of the next grants find a file busy, as on a loaded machine, for tests.
    pub(in crate::engine) busy_grants: u32,
    /// A torrent a test pauses the moment an undo's part on it is over, as a client sending a Pause
    /// right after the put-back would (#468's review).
    pub(in crate::engine) pause_once_back: Option<TorrentId>,
    /// A test's hook, run as a Move to Trash has polled its torrent, before it sets the files Off.
    pub(in crate::engine) before_off: Option<Hook>,
    /// Where a test kills it: as the last of torrents `.0` to be taken off the list is, before its
    /// record goes (after what undoes it is kept), whichever that is; `.1` says it did.
    pub(in crate::engine) crash_before_forgetting: Option<(BTreeSet<TorrentId>, Arc<std::sync::atomic::AtomicBool>)>,
    /// Where a test kills it as a Delete begins: its torrent saved as Deleting, nothing moved yet. Set
    /// once it did.
    pub(in crate::engine) crash_deleting: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// The process dies as a Delete that took its torrent off the list is about to remove its row.
    pub(in crate::engine) crash_taking_off: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// Where a test kills it while it lets go of a file; `.1` says it did.
    pub(in crate::engine) crash_letting_go: Option<(letgo::CrashAt, Arc<std::sync::atomic::AtomicBool>)>,
    /// A test's gate on letting go: while it's held, nothing is let go of, the torrent left in
    /// librqbit as it is, until the test opens it.
    pub(in crate::engine) letting_go_held: bool,
    /// A test's gate on rule 6's reads of files set Off ([`Actor::read_off_files`]): while it's held, each
    /// read waits at it before it reads.
    pub(in crate::engine) off_reads: Arc<super::files::Gate>,
    /// A test's clock for when a read of a file set Off started, against the file's time (rule 6's
    /// `WRITE_LAG`): the real one is whenever the gate lets it through, which a loaded machine puts any
    /// time after the file was written.
    pub(in crate::engine) off_read_clock: Arc<std::sync::Mutex<Option<std::time::SystemTime>>>,
    /// How many reads of files set Off came back ([`Message::OffRead`]), for a test to wait on.
    pub(in crate::engine) off_read_came: usize,
    /// A test's gate on the re-check of files edited in place, as their torrent is added back
    /// ([`Actor::recheck_edited`]): while it's held, each waits at it, its files read, before it answers.
    pub(in crate::engine) rechecks: Arc<super::files::Gate>,
    /// How long files are opened in one go as a torrent is added back, or granted, for a test ([`Actor::slice`]): none, one file.
    pub(in crate::engine) slice: Option<std::time::Duration>,
    /// A test's gate before the first such go of files opened: while it's held, none is opened.
    pub(in crate::engine) before_slices: Arc<super::files::Gate>,
    /// A test's gate between two such goes: while it's held, what's to go on waits there.
    pub(in crate::engine) between_slices: Arc<super::files::Gate>,
    /// The same between two slices of a grant.
    pub(in crate::engine) between_grants: Arc<super::files::Gate>,
    /// Every slice of a grant answers late, for a test: its answer comes as a message, as from a drive slower
    /// than the actor waits ([`Actor::grant`]).
    pub(in crate::engine) late_grants: bool,
    /// Run between the drive's answer a step on a torrent's files starts on and the end of the torrent's grant.
    pub(in crate::engine) before_grant_over: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Run once a Remove or a Delete has polled its torrent.
    pub(in crate::engine) after_leaving_poll: Option<Arc<dyn Fn() + Send + Sync>>,
    /// A test's fault: the next let-go fails to put back the pieces it kept aside.
    pub(in crate::engine) fail_letting_go: bool,
    /// A test's gate on noting what a check read: while it's held, a check librqbit ended isn't noted,
    /// and its torrent isn't started, until the test opens it ([`Actor::release_noting`]).
    pub(in crate::engine) noting_held: bool,
    /// A test's hold on the regular keep ([`Actor::keep_all_had`]): while it's held, nothing is kept
    /// there, as if the next tick were late.
    pub(in crate::engine) keeping_held: bool,
    /// Run once as the actor next notes what a check read, before anything else.
    pub(in crate::engine) on_noted: Option<Box<dyn FnOnce() + Send + Sync>>,
    /// Run once as a look a step waits for in a stop comes too late ([`Actor::look_as_it_stops`]).
    pub(in crate::engine) late_look: Option<Box<dyn FnOnce() + Send + Sync>>,
    /// librqbit's check of a torrent added again is over before the actor does anything else, as a small torrent's can be.
    pub(in crate::engine) checks_end_at_once: bool,
    /// Killed by the test: it handles nothing more.
    pub(in crate::engine) killed: bool,
    /// A test's hold on moves: the gate their copies wait at, and copying on the same drive.
    pub(in crate::engine) move_hold: moving::Hold,
    /// The files each torrent's last Move or Rename planned to carry nothing of (rule 7: missing,
    /// the person's, or its own at the new path already). The oracle's to read.
    pub(in crate::engine) planned_leaves: BTreeMap<TorrentId, BTreeSet<usize>>,
}

impl Actor {
    /// The torrents whose destination is unavailable as the drive watch tells `news`, and how often each was started. Not
    /// one with a Move under way: that goes on as at any size check, and asks both drives itself.
    pub(super) fn away_as_told(&mut self, news: &News) -> BTreeMap<TorrentId, u32> {
        self.hooks.news.push(news.clone());
        let away =
            |t: &super::Torrent| matches!(t.lifecycle.phase, Phase::DestinationUnavailable { .. }) && t.record.phase.moving().is_none();
        self.torrents.iter().filter(|(_, t)| away(t)).map(|(id, t)| (*id, t.started)).collect()
    }

    /// News starts nothing (ADR 0017): once it's handled each of them is `away` still, whatever it said. Only a look, which
    /// lands later, may find otherwise.
    pub(super) fn still_away(&self, away: &BTreeMap<TorrentId, u32>) {
        for (id, started) in away {
            let torrent = &self.torrents[id];
            let still = matches!(torrent.lifecycle.phase, Phase::DestinationUnavailable { .. }) && torrent.started == *started;
            assert!(still, "news of a drive started torrent {id} by itself: {:?}", torrent.lifecycle);
        }
    }
}

impl Hooks {
    /// Runs `look`, a look at a torrent's files, on the actor, so it's the same at each replay: a test may change a
    /// file between two of those it looks at. What it finds lands by hand, however late.
    pub(super) fn look<T>(&mut self, look: impl FnOnce(&dyn Fn() -> bool) -> T) -> T {
        let at = std::cell::RefCell::new(self.at_size_check.take());
        let found = look(&|| {
            let mut held = at.borrow_mut();
            match &mut *held {
                Some((0, gate)) => {
                    tokio::task::block_in_place(|| gate.wait());
                    *held = None;
                }
                Some((more, _)) => *more -= 1,
                None => {}
            }
            true
        });
        self.at_size_check = at.into_inner();
        found
    }
}
