//! What librqbit wrote of a torrent's files before it was stopped is noted by a job (rule 10): each file as it is now,
//! right after the last write. The transfer stops at once; the torrent shows as stopped
//! ([`Actor::not_stopped_yet`]), a command that asked for it is answered, and what else is asked of the torrent goes on
//! ([`Actor::holds`]), once the job is over. So what the person changes of a torrent that shows as stopped is never taken
//! for the torrent's. A file its drive didn't answer for in time, or whose time a later write could share, keeps the
//! note it had, and no look vouches for it later: Phantom's next start checks it, or whatever starts the torrent before that
//! ([`Actor::out_if_edited`]).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use librqbit::TorrentStatsState;
use proto::{AbsolutePath, TorrentId};
use tokio::sync::oneshot;

use super::super::held::Written;
use super::super::job::{Job, Ticket};
use super::super::notes::{self, Note};
use super::super::{drives, files};
use super::{Actor, Notes, keep_notes_of};

/// What such a job came to.
pub(super) struct Noted {
    id: TorrentId,
    ticket: Ticket,
    wrote: Written,
    /// The notes as it began, of the files it's about, and as it found them; none if the drive didn't answer.
    was: BTreeMap<usize, Note>,
    now: Option<BTreeMap<usize, Note>>,
}

impl Actor {
    /// librqbit, which `wrote` these, has just stopped torrent `id`: their notes keep the files as they are now, as do
    /// those of the files Phantom made and those whose time wasn't settled.
    pub(super) fn note_stopped(&mut self, id: TorrentId, wrote: Written) {
        let made = self.takes_made(id);
        let coarse = self.coarse;
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        let record = &torrent.record;
        let about: BTreeSet<usize> = wrote.files.iter().copied().chain(made).chain(notes::unsettled(&record.notes)).collect();
        let was: BTreeMap<usize, Note> = record.notes.iter().filter(|(i, _)| about.contains(i)).map(|(i, n)| (*i, *n)).collect();
        if was.is_empty() {
            return;
        }
        if let Some(handle) = torrent.lib.torrent() {
            handle.stopped(was.keys().copied().collect());
        }
        let (paths, at) = (record.paths(), record.destination.clone());
        let (job, ticket) = Job::new();
        torrent.noting = Some(job);
        // Where a test lands jobs by hand, it's over at once.
        #[cfg(test)]
        if self.hooks.landing.is_some() {
            let mut now = was.clone();
            let kept = drives::ask(&at.clone(), move || {
                files::reachable(&at).is_none().then(|| {
                    keep_notes_of(&mut now, &paths, &at, coarse, Notes::All, &notes::Before::new());
                    now
                })
            });
            return self.noted(Noted { id, ticket, wrote, was, now: kept.ok().flatten() });
        }
        self.noting.spawn(async move {
            let now = note(&at, was.clone(), paths, coarse).await;
            Noted { id, ticket, wrote, was, now }
        });
    }

    /// Torrent `id`'s files `indices` are about to be set Off: what librqbit wrote of them is theirs as it left them, as is
    /// one whose time wasn't settled, which the next look would note as it finds it. Rule 6 reads a file set Off that changed
    /// since it was noted, and these didn't change by hand; one its drive says nothing of now is read too ([`notes::unseen`]).
    pub(super) fn note_set_off(&mut self, id: TorrentId, indices: &[usize]) {
        let Some(torrent) = self.torrents.get(&id) else { return };
        let Some(handle) = torrent.lib.torrent().cloned() else { return };
        let wrote = torrent.written();
        let mut set: BTreeSet<usize> = wrote.files.iter().copied().filter(|i| indices.contains(i)).collect();
        // Not one a stop couldn't note, nor one being checked: a person may have changed those already.
        if handle.vouches() && !matches!(handle.stats().state, TorrentStatsState::Initializing { .. }) {
            let (record, unnoted) = (&torrent.record, handle.unnoted());
            set.extend(notes::unsettled(&record.notes).filter(|i| indices.contains(i) && record.gets(*i) && !unnoted.contains(i)));
        }
        if set.is_empty() {
            return;
        }
        if self.try_refresh_notes(id, Notes::Of(set.clone()), &notes::Before::new()).is_none() {
            notes::unseen(&mut self.torrents.get_mut(&id).expect("just found").record.notes, &set);
        }
        handle.kept(&wrote, &set);
    }

    /// Such a job is over.
    pub(super) fn noted(&mut self, noted: Noted) {
        let Noted { id, ticket, wrote, was, now } = noted;
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        if torrent.noting.take_if(|job| job.is(&ticket)).is_none() {
            return;
        }
        let mut kept = now.unwrap_or_default();
        let unsettled: BTreeSet<usize> = notes::unsettled(&kept).collect();
        // Another file noted since is not the one looked at.
        kept.retain(|i, _| !unsettled.contains(i) && torrent.record.notes.get(i) == was.get(i));
        if let Some(handle) = torrent.lib.torrent() {
            handle.kept(&wrote, &kept.keys().copied().collect());
        }
        torrent.record.notes.extend(kept);
        self.save();
        // What's kept aside of its files waited for it.
        if !self.kept_aside(&self.torrents[&id]).is_empty() {
            self.begin_anew(id);
        }
    }

    /// Waits for every such job: each is over in a few seconds at most, whatever its drive does.
    pub(super) async fn all_noted(&mut self) {
        while let Some(noted) = self.noting.join_next().await {
            self.progress.made();
            if let Ok(noted) = noted {
                self.noted(noted);
            }
        }
    }
}

/// `was`, the notes of the files at `paths` in `at`, as those are now: none if the drive doesn't answer in time, and not
/// one that could change once more and look the same. Written within its file system's tick, a file is so: it's looked at
/// again past that. The drive is waited for no longer in all than for one question.
async fn note(
    at: &AbsolutePath,
    was: BTreeMap<usize, Note>,
    paths: Vec<std::path::PathBuf>,
    coarse: Option<Duration>,
) -> Option<BTreeMap<usize, Note>> {
    let (wait, began) = (drives::patience(at).wait, Instant::now());
    let (mut now, tick) = ask(at, was, paths.clone(), coarse, Notes::All, wait).await?;
    if !tick.is_zero() && notes::unsettled(&now).next().is_some() {
        let left = wait.saturating_sub(began.elapsed());
        tokio::time::sleep(tick).await;
        // Those settled already are noted whatever the drive does now.
        if let Some((again, _)) = ask(at, now.clone(), paths, coarse, Notes::Unsettled, left).await {
            now = again;
        }
    }
    Some(now)
}

/// `notes` with `which` kept anew, and the tick of the file system they're on; none if the drive doesn't answer in `wait`.
async fn ask(
    at: &AbsolutePath,
    mut notes: BTreeMap<usize, Note>,
    paths: Vec<std::path::PathBuf>,
    coarse: Option<Duration>,
    which: Notes,
    wait: Duration,
) -> Option<(BTreeMap<usize, Note>, Duration)> {
    // One known not to answer is waited for no more.
    if drives::silent(at).is_some() {
        return None;
    }
    let (answer, answered) = oneshot::channel();
    let destination = at.clone();
    let asks = move |_: &dyn Fn()| {
        let kept = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            files::reachable(&destination).is_none().then(|| {
                keep_notes_of(&mut notes, &paths, &destination, coarse, which, &Default::default());
                (notes, coarse.unwrap_or_else(|| crate::platform::tick(&destination)))
            })
        }));
        let _ = answer.send(kept.ok().flatten());
    };
    drives::look(at, true, None, asks).ok()??;
    tokio::time::timeout(wait, answered).await.ok()?.ok()?
}
