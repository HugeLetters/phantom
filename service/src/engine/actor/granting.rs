//! Granting a torrent's files, a slice at a time (#1407): made, or opened to write, on their drive's own
//! thread as the torrent starts, or as its priorities change while it runs, others' messages handled between
//! ([`Actor::grant`]).
//!
//! ```text
//! grant --every file granted in a slice--> librqbit is let run it, or get them
//!       --files left--> Slices::Wait, a message to go on
//!       --its drive doesn't answer--> given up (`slots::Asked`), begun again at a later event
//!       --a file gone--> Slices::Look, a size check to find it Missing files
//! Message::GrantOn --still to be granted--> the next slice, as above
//!                  --not any more--> dropped
//! ```
//!
//! Its lane goes on meanwhile: a Pause or a Remove between two slices ends the grant. What's granted by then is
//! noted and saved, so a stop or a crash leaves files that are the torrent's.

use std::path::PathBuf;

use proto::TorrentId;

use super::super::job::{Job, Ticket};
use super::super::slots::Granted;
use super::{Actor, Message};

/// Where a torrent's grant is.
#[derive(Default)]
pub(in super::super) enum Slices {
    /// None is under way: the next begins one.
    #[default]
    None,
    /// Files are left, for the message of this job.
    Wait(Job, Granted),
    /// That message came: the next slice may go.
    Next(Granted),
    /// It ended at files a size check is to look at: none begins before one has, as it looks at no file of a
    /// torrent whose grant waits.
    Look,
}

impl Slices {
    /// Whether files are left, for a message that hasn't come: nothing looks at them till then.
    pub(super) fn waits(&self) -> bool {
        matches!(self, Slices::Wait(..))
    }

    /// A size check looked: the next grant may begin.
    pub(super) fn looked(&mut self) {
        if matches!(self, Slices::Look) {
            *self = Slices::None;
        }
    }

    /// What the slices before granted, for one that may go now; none while a message, or a size check, is waited for.
    pub(super) fn begin(&mut self) -> Option<Granted> {
        match std::mem::take(self) {
            Slices::None => Some(Granted::default()),
            Slices::Next(so_far) => Some(so_far),
            other @ (Slices::Wait(..) | Slices::Look) => {
                *self = other;
                None
            }
        }
    }
}

impl Actor {
    /// Torrent `id`'s grant ended at files that aren't as they were, at `destination`: a size check looks at them
    /// now, or, with no room in the inbox, at its next tick.
    pub(super) fn look_at_granted(&mut self, id: TorrentId, destination: PathBuf) {
        if let Some(torrent) = self.torrents.get_mut(&id) {
            torrent.granting = Slices::Look;
        }
        if let Some(inbox) = self.inbox.upgrade() {
            let _ = inbox.try_send(Message::FilesChanged(vec![destination]));
        }
    }

    /// The rest of torrent `id`'s files are granted at a message, `so_far` being those granted by now.
    pub(super) fn grant_later(&mut self, id: TorrentId, so_far: Granted) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        let (job, ticket) = Job::new();
        torrent.granting = Slices::Wait(job, so_far);
        self.go_on_at(Message::GrantOn { id, ticket });
    }

    /// The next slice of torrent `id`'s grant, if it's still to be granted. No size check of every file each time:
    /// the slice itself looks for one gone since the last (`slots::Granting::grant`, #864).
    pub(super) async fn grant_on(&mut self, id: TorrentId, ticket: &Ticket) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        match std::mem::take(&mut torrent.granting) {
            Slices::Wait(job, so_far) if job.is(ticket) => torrent.granting = Slices::Next(so_far),
            other @ (Slices::None | Slices::Wait(..) | Slices::Next(_) | Slices::Look) => {
                torrent.granting = other;
                return;
            }
        }
        if let Err(e) = self.carry_out(id).await {
            tracing::warn!(id, error = ?e, "failed to go on granting its files");
        }
        // Not to be granted any more, or not now: begun again if it is.
        if let Some(torrent) = self.torrents.get_mut(&id)
            && matches!(torrent.granting, Slices::Next(_))
        {
            torrent.granting = Slices::None;
        }
    }
}
