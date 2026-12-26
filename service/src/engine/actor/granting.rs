//! Granting a torrent's files, a slice at a time (#1407): each made, or opened to write, on their drive's own
//! thread, as the torrent starts or as files are set Normal while it runs ([`Actor::grant`]).
//!
//! A torrent has at most one [`Grant`] (`Torrent::granting`), and it's in one of two places:
//!
//! ```text
//! none ----- a start, or files to get as it runs ----> a slice asked of the drive, waited for 2 s at most
//! slice asked --answers in time: all granted, or a file refused--> ended ([`Actor::grant_ended`])
//!             --answers with files left, or not in time--> its answer comes as `Message::GrantOn`, whenever that is
//!             --the drive was silent already--> none: begun again once it answers
//! Message::GrantOn --the torrent is still to start, or to get them--> the next slice, or ended, as above
//!                  --not any more--> dropped
//! ```
//!
//! While a slice is asked, nothing starts the torrent or hands it a file (the gate says `Waits`), and no size
//! check looks at its files: one still to be made isn't missing. Whatever else is to be done to it meanwhile
//! (a Pause, a take-out, a Remove, the stop, or a file set Off that a slice still at it was asked for) drops the
//! grant ([`Actor::drop_grant`]), which gives up its slice: from then on that makes no other file, and records only
//! how it leaves the one it's at (`slots::Asked`). The actor not waiting any longer gives up nothing: a slice that
//! answers late counts, so a drive that's slow but answers gets every file granted.
//!
//! The files a slice opened stay open, until the torrent stops if it's let run. However else a grant ends, each is let
//! go of ([`Actor::rest_granted`]).
//!
//! A grant ends in one place. A file refused ends it with the slice that found it, so no refusal is older than
//! a slice. One that took more than a turn of the actor's ends with a look at its files as they are now, before
//! librqbit may write. Files that are gone are a size check's to decide: no grant begins before that has looked
//! (`Torrent::look_owed`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use lifecycle::{Broke, Event, Observation, gate};
use proto::TorrentId;
use tokio::sync::oneshot;
use tracing::warn;

use super::super::Failure;
use super::super::drives;
use super::super::held::Held;
use super::super::job::{Job, Ticket};
use super::super::slots::{Asked, Granted, Granting, Refused};
use super::{Actor, Message, broke};

/// A torrent's grant under way: a slice of it is asked of the drive, or has just answered.
#[derive(Default)]
pub(in super::super) struct Grant {
    /// The slice asked last whose answer came, or comes, as a message: only that one is taken. None: all of it so far
    /// was one turn of the actor's.
    job: Option<Job>,
    /// Given up as this is dropped: what's still at it on the drive's thread makes nothing more.
    asked: Arc<Asked>,
    /// What the slice asked came to, for [`Actor::grant`] to go on from in this turn.
    answered: Option<Slice>,
    /// The files a slice still at it past the actor's patience was asked for.
    late_for: Option<BTreeSet<usize>>,
}

impl Grant {
    /// Whether a slice is asked and hasn't answered: nothing starts the torrent, or looks at its files.
    pub(super) fn waits(&self) -> bool {
        self.answered.is_none()
    }

    /// Whether a slice still at it was asked for a file the torrent gets no more (`gets` being those it does):
    /// it would make one set Off since.
    pub(super) fn outdated(&self, gets: &BTreeSet<usize>) -> bool {
        self.late_for.as_ref().is_some_and(|files| !files.is_subset(gets))
    }
}

impl Drop for Grant {
    fn drop(&mut self) {
        self.asked.give_up();
    }
}

/// What a slice came to.
#[derive(Default)]
pub(in super::super) struct Slice {
    /// Every file was granted or refused.
    all: bool,
    so_far: Granted,
}

impl Slice {
    /// Whether the grant ends with it: nothing is left, or a file was refused.
    fn ends(&self) -> bool {
        self.all || !self.so_far.refused.is_empty()
    }
}

impl Actor {
    /// Lets librqbit write the files `files` of torrent `id` (those it's to get), each if it's still the
    /// file its check read ([`Storage::grant`](super::super::storage::Storage::grant)): a slice of them on their
    /// drive's thread, going on from the one before if its grant is under way. Whether every one may be written
    /// now: if not, files are left (granted from `Message::GrantOn`), or the grant ended otherwise
    /// ([`Actor::grant_ended`]).
    pub(super) async fn grant(&mut self, id: TorrentId, handle: &Held, files: &BTreeSet<usize>) -> Result<bool, Failure> {
        // What a slice given up on made since is noted before its files are judged.
        self.note_made(id);
        let slice_for = self.slice();
        // Refused as busy, without a look, as a file held past `slots::BUSY_FOR` is (#468).
        #[cfg(test)]
        if self.hooks.busy_grants > 0 && self.torrents.get(&id).is_some_and(|t| t.granting.is_none()) {
            self.hooks.busy_grants -= 1;
            return Ok(false);
        }
        let Some(torrent) = self.torrents.get_mut(&id) else { return Ok(false) };
        let Some(info) = &torrent.record.info else { return Ok(true) };
        let mut grant = match torrent.granting.take() {
            None => { eprintln!("GL {:?} FRESH", std::time::SystemTime::now()); Grant::default() }
            Some(grant) if !grant.waits() => grant,
            waits => {
                torrent.granting = waits;
                return Ok(false);
            }
        };
        let mut slice = grant.answered.take().unwrap_or_default();
        let destination = torrent.record.destination.to_path_buf();
        // Its stubs there are its own too (rule 6): written as it runs. One not there is made as librqbit
        // writes into it; one that isn't its own to write keeps what's written aside, and stops nothing.
        let stubs: BTreeMap<usize, PathBuf> = torrent.record.stub_paths().into_iter().collect();
        if !slice.ends() {
            let mut granting = Granting::of(info, handle.stats().file_progress, destination.clone(), &torrent.record.notes);
            granting.asked = grant.asked.clone();
            let (storage, hash, asked_for) = (self.factory.storage().clone(), torrent.record.info_hash.clone(), files.clone());
            let (answer, mut answered) = oneshot::channel();
            let files = files.clone();
            let mut so_far = slice.so_far;
            let t0 = std::time::Instant::now();
            let asked_ok = drives::ask(&destination, move || {
                let t1 = std::time::Instant::now();
                let all = storage.grant(&hash, &granting, &files, &stubs, &mut so_far, slice_for);
                eprintln!("GL slice ran {:?} looked {:?} done {} all {all} refused {:?}", t1.elapsed(), so_far.looked, so_far.done.len(), so_far.refused);
                let _ = answer.send(Slice { all, so_far });
            });
            eprintln!("GL asked: {:?} after {:?}", asked_ok.as_ref().map(|_| ()).map_err(|s| s.since.elapsed()), t0.elapsed());
            // What it made is noted before librqbit is let write, and before anything else is done to the torrent.
            self.note_made(id);
            // A test's drive whose every answer comes late.
            #[cfg(test)]
            let late = self.hooks.late_grants;
            #[cfg(not(test))]
            let late = false;
            slice = match answered.try_recv() {
                Ok(slice) if slice.ends() && !late => slice,
                // Its drive was silent already, so it wasn't asked: begun again once the drive answers.
                Err(oneshot::error::TryRecvError::Closed) => {
                    eprintln!("GL LOST: silent already");
                    self.rest_granted(id);
                    return Ok(false);
                }
                // Files are left, so others' messages come first; or it's still at it, its drive silent until it's
                // over: it counts whenever it answers.
                answer => {
                    let (job, ticket) = Job::new();
                    (grant.job, grant.late_for) = (Some(job), answer.is_err().then_some(asked_for));
                    if let Some(torrent) = self.torrents.get_mut(&id) {
                        torrent.granting = Some(grant);
                    }
                    self.go_on_at(async move {
                        let slice = match answer {
                            Ok(slice) => slice,
                            Err(_) => answered.await.ok()?,
                        };
                        Some(Message::GrantOn { id, ticket, slice: Box::new(slice) })
                    });
                    return Ok(false);
                }
            };
        }
        let turns = grant.job.is_some();
        drop(grant);
        self.grant_ended(id, slice.so_far, turns, destination).await
    }

    /// A slice of torrent `id`'s grant answered, `ticket` saying which: the grant goes on from it if the torrent
    /// is still to start, or to get those files; if not, it's dropped.
    pub(super) async fn grant_on(&mut self, id: TorrentId, ticket: &Ticket, slice: Slice) {
        let waits = |grant: &&mut Grant| grant.waits() && grant.job.as_ref().is_some_and(|job| job.is(ticket));
        let Some(grant) = self.torrents.get_mut(&id).and_then(|t| t.granting.as_mut()).filter(waits) else { return };
        (grant.answered, grant.late_for) = (Some(slice), None);
        // What it made is noted before anything else is done to the torrent.
        self.note_made(id);
        // Decides as any event of the torrent does: a start, or its priorities, takes the grant up.
        self.poll_torrent(id).await;
        if self.torrents.get(&id).and_then(|t| t.granting.as_ref()).is_some_and(|grant| !grant.waits()) {
            self.drop_grant(id);
        }
    }

    /// Ends torrent `id`'s grant under way, if it has one, as the torrent isn't to start, or to get those files,
    /// any more: a slice still at it on the drive's thread makes no other file from now, what it recorded by now is
    /// noted (how it leaves the one it's at, at the next size check or the stop's end), and the files it leaves open
    /// are let go of once it's over, unless the torrent runs.
    pub(super) fn drop_grant(&mut self, id: TorrentId) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        let Some(grant) = torrent.granting.take() else { return };
        eprintln!("GL DROPPED");
        drop(grant);
        self.note_made(id);
        self.rest_granted(id);
    }

    /// Has the files of torrent `id` let go of, unless it runs: its grant opened some, and it isn't to run.
    fn rest_granted(&self, id: TorrentId) {
        let Some(torrent) = self.torrents.get(&id) else { return };
        if torrent.lib.torrent().is_none_or(|handle| handle.live().is_none()) {
            self.factory.storage().rest(&torrent.record.info_hash, &torrent.record.destination);
        }
    }

    /// The one end of a grant whose last slice answered, having come to `granted`; `turns`: other messages
    /// were handled since it began. Whether every file may be written now. If not: another file at a path makes
    /// the check due again (it's added again), one that isn't the torrent's own (or is longer than its file,
    /// #903) makes its files not match (#374), one that can't be opened is an Error, one busy is granted at a
    /// later event; one gone is a size check's to find Missing files, and no grant begins before it has looked.
    async fn grant_ended(&mut self, id: TorrentId, granted: Granted, turns: bool, destination: PathBuf) -> Result<bool, Failure> {
        let Granted { refused, stubs_refused, .. } = granted;
        if !stubs_refused.is_empty() {
            warn!(id, ?stubs_refused, "stubs not its own to write: what's written into them is kept aside");
        }
        // No size check looked at its files while others' messages were handled: this one does, before
        // librqbit may write. As it was, it runs; if not, the size check that follows decides.
        let t0 = std::time::Instant::now();
        let changed = refused.is_empty() && turns && !self.looks_as_it_was(id);
        eprintln!("GL END turns {turns} changed {changed} look took {:?}", t0.elapsed());
        if refused.is_empty() && !changed {
            // It runs: its files are kept open.
            if let Some(torrent) = self.torrents.get(&id) {
                self.factory.storage().wake(&torrent.record.info_hash);
            }
            return Ok(true);
        }
        self.rest_granted(id);
        if changed {
            self.look_at(id, destination);
            return Ok(false);
        }
        warn!(id, ?refused, "its files aren't the ones its check read, or not its own to write");
        // Its destination gone as they were granted, the gate's row for it answers, as before the grant
        // (`may_start`): what's refused is the size check's, which finds it Destination unavailable, not a
        // file changed, so nothing of it is checked while it can't be read (#890).
        let reached = gate::may_all(gate::All::Start, &gate::Torrent { away: self.away(id), ..Default::default() });
        if reached != gate::May::Allow {
            if let Some(inbox) = self.inbox.upgrade() {
                let _ = inbox.try_send(Message::FilesChanged(vec![destination]));
            }
            return Ok(false);
        }
        if let Some(detail) = refused.iter().find_map(|(_, r)| match r {
            Refused::Failed(detail) => Some(detail.clone()),
            Refused::Changed | Refused::NotItsOwn | Refused::Theirs | Refused::Busy | Refused::Gone => None,
        }) {
            let broke = broke(&detail);
            // What it was writing found no room: the disk's free space is read afresh.
            if broke == Broke::DiskFull {
                self.probe_space_now();
            }
            self.decide(id, &Event::Observed(Observation::Failed(broke))).expect("never refused");
            return Ok(false);
        }
        let any = |why: Refused| refused.iter().any(|(_, r)| *r == why);
        if any(Refused::Changed) {
            self.take_out(id).await?;
            self.add_to_librqbit(id, true).await?;
            return Ok(false);
        }
        // Not its own: its files don't match, and nothing writes into them (#374).
        let theirs: BTreeSet<usize> = refused.iter().filter(|(_, r)| *r == Refused::Theirs).map(|(i, _)| *i).collect();
        if !theirs.is_empty() {
            self.decide(id, &Event::Observed(Observation::DontMatch { files: theirs })).expect("never refused");
            let torrent = self.torrents.get_mut(&id).expect("just decided");
            torrent.keep_had();
            self.save();
            return Ok(false);
        }
        // One gone too: the size check finds it Missing files (#757).
        if any(Refused::NotItsOwn) || any(Refused::Gone) {
            self.look_at(id, destination);
        }
        // One busy is granted at the next event: the size checks' come every few seconds.
        Ok(false)
    }

    /// Torrent `id`'s files, at `destination`, are a size check's to decide on: asked for now, and at its next
    /// tick with no room in the inbox. No grant of them begins before one has looked (`Torrent::look_owed`): it
    /// would find what this one did, and the size check, coming while it's under way, would look at nothing.
    fn look_at(&mut self, id: TorrentId, destination: PathBuf) {
        if let Some(torrent) = self.torrents.get_mut(&id) {
            torrent.look_owed = true;
        }
        if let Some(inbox) = self.inbox.upgrade() {
            let _ = inbox.try_send(Message::FilesChanged(vec![destination]));
        }
    }

    /// Whether a size check of torrent `id` now would leave it as it is: its files are there, and its own.
    fn looks_as_it_was(&self, id: TorrentId) -> bool {
        let Some(torrent) = self.torrents.get(&id) else { return false };
        let Some(seen) = self.size_checked(id) else { return false };
        lifecycle::decide(&torrent.lifecycle, &Event::Observed(seen)).is_ok_and(|next| next == torrent.lifecycle)
    }
}
