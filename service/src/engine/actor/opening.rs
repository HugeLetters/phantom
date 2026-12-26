//! Opening a torrent's files as it's added to librqbit, before librqbit is given it (#1407, `found.rs`): on
//! its drive's own thread, a slice at a time, others' messages handled between. What a drive doesn't answer
//! puts the add off, as anything asked of one does (#835).
//!
//! ```text
//! add_with --every file opened in a slice--> added: Lib::Resuming, Lib::In
//!          --files left--> Lib::Opening, a message to go on
//!          --its drive doesn't answer--> Lib::Out, added once it does, by a size check
//! Message::GoOn --the torrent's still to be added so--> the next slice, as above
//!               --not any more--> dropped
//! ```
//!
//! What's opened is in the message alone: a torrent taken out meanwhile, a stop or a crash drops it, and
//! nothing on disk changed.

use proto::TorrentId;
use tracing::warn;

use super::super::Failure;
use super::super::drives;
use super::super::found::{FoundFiles, SLICE, Slice};
use super::super::job::{Job, Ticket};
use super::{Actor, AddAs, Message, Observation, Unnoted, bitv, lib};

/// An add under way whose files are being opened.
pub(in super::super) struct Opening {
    pub(super) adding: AddAs,
    pub(super) unnoted: Unnoted,
    pub(super) found: FoundFiles,
}

impl Actor {
    /// Opens files of torrent `id` for a slice, then adds it to librqbit if that's all of them.
    pub(super) async fn open_files(&mut self, id: TorrentId, mut opening: Opening) -> Result<(), Failure> {
        let Some(torrent) = self.torrents.get(&id) else { return Ok(()) };
        let destination = torrent.record.destination.clone();
        let asked = opening.unnoted.asked;
        let slice = self.slice();
        let looked = drives::ask(&destination, move || {
            let went = opening.found.go_on(slice);
            (opening, went)
        });
        let Ok((opening, went)) = looked else {
            self.put_off(id, asked);
            return Ok(());
        };
        match went {
            Ok(Slice::Done) => self.add_opened(id, opening).await,
            Ok(Slice::More) => {
                self.go_on_later(id, opening);
                Ok(())
            }
            Ok(Slice::Again) => {
                self.put_off(id, asked);
                if let Some(inbox) = self.inbox.upgrade() {
                    let _ = inbox.try_send(Message::FilesChanged(vec![destination.to_path_buf()]));
                }
                Ok(())
            }
            Err(e) => self.add_failed(id, &e),
        }
    }

    /// Torrent `id` isn't added now: a size check adds it, by the check the person `asked` for if it was one.
    fn put_off(&mut self, id: TorrentId, asked: bool) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        torrent.lib = lib::Lib::Out;
        torrent.asked |= asked;
    }

    fn go_on_later(&mut self, id: TorrentId, opening: Opening) {
        let (job, ticket) = Job::new();
        let session = self.session_folder();
        let torrent = self.torrents.get_mut(&id).expect("being added");
        torrent.lib = lib::Lib::Opening(job);
        // To be checked in full, it's Checking from now, not only once librqbit has it: a check Phantom decides on
        // itself would leave it shown as it was till then, and let through what a check refuses.
        if opening.adding.checks || !bitv::path(&session, &torrent.record.info_hash).exists() {
            torrent.polled.checked_bytes = 0;
            torrent.observed(Observation::Checking);
        }
        self.go_on_at(async move { Some(Message::GoOn { id, ticket, opening: Box::new(opening) }) });
    }

    /// How long files are opened or granted in one go.
    pub(super) fn slice(&self) -> std::time::Duration {
        #[cfg(test)]
        if let Some(slice) = self.hooks.slice {
            return slice;
        }
        SLICE
    }

    /// Sends the actor `message`, once it's there, to go on with what it has begun, after those that came before.
    pub(super) fn go_on_at(&self, message: impl Future<Output = Option<Message>> + Send + 'static) {
        let inbox = self.inbox.clone();
        #[cfg(test)]
        let (adds, grants, under_way) = (self.hooks.between_slices.clone(), self.hooks.between_grants.clone(), self.hooks.jobs.clone());
        // Waits for room in the inbox: lost, the torrent would never be added, or started.
        tokio::spawn(async move {
            let Some(message) = message.await else { return };
            #[cfg(test)]
            let gate = if matches!(message, Message::GrantOn { .. }) { grants } else { adds };
            #[cfg(test)]
            if gate.is_held() {
                let _ = tokio::task::spawn_blocking(move || gate.wait()).await;
            }
            if let Some(inbox) = inbox.upgrade() {
                let _ = inbox.send(message).await;
            }
            #[cfg(test)]
            drop(under_way);
        });
    }

    /// The next slice of torrent `id`'s files ([`Actor::open_files`]). Dropped if the torrent waits for it no
    /// more: gone, or out of reach since.
    pub(super) async fn go_on(&mut self, id: TorrentId, ticket: &Ticket, opening: Opening) {
        let Some(torrent) = self.torrents.get(&id) else { return };
        if !matches!(&torrent.lib, lib::Lib::Opening(job) if job.is(ticket)) {
            return;
        }
        let same_paths = opening.found.is_at(&torrent.record.paths());
        let asked = opening.unnoted.asked;
        self.put_off(id, false);
        let still = |a: &Self| matches!(a.reconcile(id, &a.torrents[&id]), Some(lib::Do::Resume | lib::Do::Check));
        let added = if self.away(id) {
            self.put_off(id, asked);
            self.size_check(id).await;
            Ok(())
        } else if same_paths && still(self) {
            self.open_files(id, opening).await
        } else {
            self.put_off(id, asked);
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
        }
    }
}
