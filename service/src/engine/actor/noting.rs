//! What librqbit wrote of a torrent's files before it was stopped is noted by a job (rule 10): each file as it is now,
//! right after the last write. The stop shows at once; a command that asked for it is answered once the job is over, and
//! what else is asked of the torrent waits for that too ([`Actor::holds`]). So what the person changes after a Pause is
//! answered is never taken for the torrent's. A drive that doesn't answer in time leaves the notes as they were, and no
//! look vouches for those files later: the next start checks them.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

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

    /// Such a job is over.
    pub(super) fn noted(&mut self, noted: Noted) {
        let Noted { id, ticket, wrote, was, now } = noted;
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        if torrent.noting.take_if(|job| job.is(&ticket)).is_none() {
            return;
        }
        // Another file noted since is not the one looked at.
        let kept: BTreeMap<usize, Note> = now.into_iter().flatten().filter(|(i, _)| torrent.record.notes.get(i) == was.get(i)).collect();
        if let Some(handle) = torrent.lib.torrent() {
            let unsettled: BTreeSet<usize> = notes::unsettled(&kept).collect();
            handle.kept(&wrote, &kept.keys().copied().filter(|i| !unsettled.contains(i)).collect());
        }
        torrent.record.notes.extend(kept);
        self.save();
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

/// `was`, the notes of the files at `paths` in `at`, as those are now; none if the drive doesn't answer in time. Written
/// within its file system's tick, a file could change once more and look the same: it's looked at again past that.
async fn note(
    at: &AbsolutePath,
    was: BTreeMap<usize, Note>,
    paths: Vec<std::path::PathBuf>,
    coarse: Option<Duration>,
) -> Option<BTreeMap<usize, Note>> {
    let (now, tick) = ask(at, was, paths.clone(), coarse, Notes::All).await?;
    if tick.is_zero() || notes::unsettled(&now).next().is_none() {
        return Some(now);
    }
    tokio::time::sleep(tick).await;
    ask(at, now, paths, coarse, Notes::Unsettled).await.map(|(now, _)| now)
}

/// `notes` with `which` kept anew, and the tick of the file system they're on.
async fn ask(
    at: &AbsolutePath,
    mut notes: BTreeMap<usize, Note>,
    paths: Vec<std::path::PathBuf>,
    coarse: Option<Duration>,
    which: Notes,
) -> Option<(BTreeMap<usize, Note>, Duration)> {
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
    drives::look(at, true, asks).ok()??;
    tokio::time::timeout(drives::patience(at).wait, answered).await.ok()?.ok()?
}
