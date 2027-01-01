//! Opening a torrent's files as it's added to librqbit, before librqbit is given it (#1407, `found.rs`): on
//! its drive's own thread, a slice at a time, behind whatever else is asked of it ([`drives::tell_behind`]): the actor
//! waits for none. What a drive known to be silent is asked for puts the add off, as anything asked of one does (#835).
//!
//! ```text
//! add_with --> Lib::Opening, a slice asked of the drive
//!          --its drive doesn't answer--> Lib::Out, added once it does, by a size check
//! Message::GoOn --the torrent's still to be added so, every file opened--> compared with their notes, if it has saved
//!                 pieces (`recheck.rs`), and added: Lib::Resuming, Lib::In
//!               --files left--> the next slice, as above
//!               --its destination gone--> Lib::Out, as above
//!               --not any more--> dropped
//! ```
//!
//! What's opened is in the message alone: a torrent taken out meanwhile, a stop or a crash drops it, and
//! nothing on disk changed.

use proto::TorrentId;
use tokio::sync::oneshot;
use tracing::warn;

use super::super::Failure;
use super::super::drives;
use super::super::found::{FoundFiles, SLICE, Slice};
use super::super::job::{Job, Ticket};
use super::recheck::Compared;
use super::{Actor, AddAs, Message, Observation, bitv, lib};

/// An add under way whose files are being opened.
pub(in super::super) struct Opening {
    pub(super) adding: AddAs,
    pub(super) found: FoundFiles,
}

impl Actor {
    /// Asks for a slice of torrent `id`'s files to be opened: it's added to librqbit once that's all of them.
    pub(super) fn open_files(&mut self, id: TorrentId, mut opening: Opening) {
        if self.away(id) {
            return self.put_off(id);
        }
        let (job, ticket) = Job::new();
        let session = self.session_folder();
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        // Its edited files read, it goes on being checked again till they're compared.
        torrent.lib = if opening.adding.read.is_some() { lib::Lib::Rechecking(job) } else { lib::Lib::Opening(job) };
        // To be checked in full, it's Checking from now, not only once librqbit has it: a check Phantom decides on
        // itself would leave it shown as it was till then, and let through what a check refuses.
        if opening.adding.checks || !bitv::path(&session, &torrent.record.info_hash).exists() {
            torrent.polled.checked_bytes = 0;
            torrent.observed(Observation::Checking);
        }
        let (destination, checked) = (torrent.record.destination.clone(), torrent.polled.checked_bytes);
        let slice = self.slice();
        let (answer, answered) = oneshot::channel();
        let later = opening.found.begun();
        ticket.went(if opening.adding.read.is_some() { checked } else { later.into() });
        let slice = move || {
            // A panic still answers: the torrent waits for it.
            let went = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| opening.found.go_on(slice)))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("opening its files failed unexpectedly")));
            let _ = answer.send((opening, went));
        };
        self.slice_asked(
            &destination,
            slice,
            #[cfg(test)]
            Some(if later { self.hooks.between_slices.clone() } else { self.hooks.before_slices.clone() }),
        );
        self.go_on_at(async move {
            let (opening, went) = answered.await.ok()?;
            Some(Message::GoOn { id, ticket, opening: Box::new(opening), went })
        });
    }

    /// Torrent `id`'s `opening` goes on from a slice that `went` so.
    async fn opened(&mut self, id: TorrentId, opening: Opening, went: anyhow::Result<Slice>) -> Result<(), Failure> {
        match went {
            Ok(Slice::Done) => {
                if let Some(reason) = opening.found.away() {
                    self.out_of_reach(id, reason).await;
                    return Ok(());
                }
                let Opening { adding: AddAs { checks, read }, found } = opening;
                let saved = bitv::path(&self.session_folder(), &self.torrents[&id].record.info_hash);
                let compared = if !checks && saved.exists() { self.compare(id, read, &found) } else { Compared::Resumes };
                match compared {
                    Compared::Resumes => self.add_opened(id, checks, false, found).await,
                    Compared::Checks => self.add_opened(id, false, true, found).await,
                    Compared::Waits => Ok(()),
                }
            }
            Ok(Slice::More) => {
                self.open_files(id, opening);
                Ok(())
            }
            Ok(Slice::Again) => {
                if let Some(inbox) = self.inbox.upgrade() {
                    let _ = inbox.try_send(Message::FilesChanged(vec![self.torrents[&id].record.destination.to_path_buf()]));
                }
                Ok(())
            }
            Err(e) => self.add_failed(id, &e),
        }
    }

    /// Whether the first slice of torrent `id`'s files is still to answer, on a drive not known to be silent: whoever had it
    /// added hears if they can't be opened. Many files, or a slow drive, they wait for no more than that.
    pub(super) fn opens_first(&self, id: TorrentId) -> bool {
        self.torrents.get(&id).is_some_and(|t| matches!(&t.lib, lib::Lib::Opening(job) if job.done() == 0)) && !self.away(id)
    }

    /// Torrent `id` isn't added now: a size check adds it.
    fn put_off(&mut self, id: TorrentId) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        torrent.lib = lib::Lib::Out;
    }

    /// How long files are opened or granted in one go.
    pub(super) fn slice(&self) -> std::time::Duration {
        #[cfg(test)]
        if let Some(slice) = self.hooks.slice {
            return slice;
        }
        SLICE
    }

    /// Asks the drive `destination` is on for `slice`, behind whatever else is asked of it. `gate`: a test's between two
    /// slices, none for the first; this one isn't asked for while it's held.
    pub(super) fn slice_asked(
        &self,
        destination: &std::path::Path,
        slice: impl FnOnce() + Send + 'static,
        #[cfg(test)] gate: Option<std::sync::Arc<super::super::files::Gate>>,
    ) {
        #[cfg(test)]
        if let Some(gate) = gate.filter(|gate| gate.is_held()) {
            let destination = destination.to_owned();
            tokio::task::spawn_blocking(move || {
                gate.wait();
                drives::tell_behind(&destination, slice);
            });
            return;
        }
        drives::tell_behind(destination, slice);
    }

    /// Sends the actor `message`, once it's there, to go on with what it has begun, after those that came before.
    pub(super) fn go_on_at(&self, message: impl Future<Output = Option<Message>> + Send + 'static) {
        let inbox = self.inbox.clone();
        #[cfg(test)]
        let under_way = self.hooks.jobs.clone();
        // Waits for room in the inbox: lost, the torrent would never be added, or started.
        tokio::spawn(async move {
            let Some(message) = message.await else { return };
            if let Some(inbox) = inbox.upgrade() {
                let _ = inbox.send(message).await;
            }
            #[cfg(test)]
            drop(under_way);
        });
    }

    /// A slice of torrent `id`'s files was opened, and `went` so ([`Actor::open_files`]). Dropped if the torrent waits for it no
    /// more: gone, or out of reach since.
    pub(super) async fn go_on(&mut self, id: TorrentId, ticket: &Ticket, opening: Opening, went: anyhow::Result<Slice>) {
        let Some(torrent) = self.torrents.get(&id) else { return };
        if !matches!(&torrent.lib, lib::Lib::Opening(job) | lib::Lib::Rechecking(job) if job.is(ticket)) {
            return;
        }
        let same_paths = opening.found.is_at(&torrent.record.paths());
        self.put_off(id);
        let still = |a: &Self| matches!(a.reconcile(id, &a.torrents[&id]), Some(lib::Do::Resume | lib::Do::Check));
        let added = if self.away(id) {
            self.size_check(id).await;
            Ok(())
        } else if same_paths && still(self) {
            self.opened(id, opening, went).await
        } else {
            self.carry_out(id).await
        };
        self.added_back(id, added);
    }

    /// How an add-back that went on after the actor's turn it began in `ended`. A let-go that adds torrent `id`
    /// back is over once it is (rule 6): not while its files are still read or opened.
    pub(super) fn added_back(&mut self, id: TorrentId, ended: Result<(), Failure>) {
        let going_on = |lib: &super::Lib| matches!(lib, lib::Lib::Rechecking(_) | lib::Lib::Opening(_));
        if let Some(torrent) = self.torrents.get(&id).filter(|t| t.record.phase.letting_go() && !going_on(&t.lib)) {
            if ended.is_err() {
                bitv::forget(&bitv::path(&self.session_folder(), &torrent.record.info_hash));
            }
            self.let_go_ended(id);
        }
        if let Err(e) = ended {
            warn!(id, error = ?e, "couldn't add a torrent back once its files were read");
            self.not_put_back(id, &e);
            self.answer_done(id, Err(e));
        }
    }
}
