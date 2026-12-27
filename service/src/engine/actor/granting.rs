//! Granting a torrent's files, a slice at a time (#1407): each made, or opened to write, on their drive's own
//! thread, as the torrent starts or as files are set Normal while it runs ([`Actor::grant`]). The actor waits for none
//! of it: each slice answers by a message, and runs behind whatever else is asked of its drive
//! ([`drives::tell_behind`]), so a grant holds up another torrent there by one slice at most.
//!
//! A torrent has at most one [`Grant`] (`Torrent::granting`), at one [`Stage`] at a time:
//!
//! ```text
//! none -----a start, or files to get as it runs--> Asked: a slice is the drive's to answer, whenever that is
//! Asked ----Message::GrantOn--> Answered: gone on from in that turn, if the torrent's still to start, or to get them
//! Answered -files left--> Asked, the next slice
//!          -all granted, by one slice that took no longer than a drive is waited for--> none, and it runs
//!          -all granted, else--> Looks: at them all as they are now, before librqbit may write (`looking.rs`)
//!          -a file refused, or its destination gone--> none: decided on (`Actor::grant_ended`)
//! Looks ----a look begun since is over, and changes nothing--> Looked: none in that turn, and it runs
//! any ------it isn't to start, or to get them, any more--> none, or GivenUp while its slice may still be at a file
//! GivenUp --Message::GrantOn--> none
//! ```
//!
//! While a slice is asked, nothing starts the torrent or hands it a file (the gate says `Waits`), and nothing is
//! decided on its files: one still to be made isn't missing. Whatever else is to be done to it meanwhile
//! (a Pause, a take-out, a Remove, the stop, or a file set Off that the slice was asked for) drops the
//! grant ([`Actor::drop_grant`]), which gives up its slice: from then on that makes no other file, and records only
//! how it leaves the one it's at (`slots::Asked`). No other begins till that's over. Slices, openings and closings of a
//! torrent's files all run on that one thread, so none is beside another.
//!
//! The files a slice opened stay open, until the torrent stops if it's let run. However else a grant ends, each is let
//! go of ([`Actor::rest_granted`]).
//!
//! What stops a write into a file changed since a slice opened it: it's written only through what was opened there, while
//! that's at its path (`in_use.rs`), and one cut meanwhile is found by the look at the end. Files that are gone are a
//! size check's to decide: no grant begins before that has looked (`Torrent::look_owed`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use lifecycle::{Broke, Event, Observation};
use proto::TorrentId;
use tokio::sync::oneshot;
use tracing::warn;

use super::super::Failure;
use super::super::held::Held;
use super::super::job::{Job, Ticket};
use super::super::slots::{Asked, Granted, Granting, Refused};
use super::super::{drives, files};
use super::{Actor, Message, broke, expected};

/// A torrent's grant under way.
pub(in super::super) struct Grant {
    /// The slice asked last: only its answer is taken.
    job: Job,
    /// Given up as this is dropped: what's still at it on the drive's thread makes nothing more. A slice has a clone till
    /// it's over.
    asked: Arc<Asked>,
    stage: Stage,
    /// Other messages were handled for more than a slice since it began: a look at its files is due as it ends.
    long: bool,
}

/// How far a grant is.
enum Stage {
    /// A slice of these files is asked of the drive.
    Asked(BTreeSet<usize>),
    /// Its slice answered: [`Actor::grant`] goes on from it in this turn.
    Answered(Slice),
    /// Every file is granted, and a look at them all is to come.
    Looks,
    /// That look found nothing to stop it: the torrent runs, in this turn.
    Looked,
    /// It isn't wanted any more, and its slice may still be at a file.
    GivenUp,
}

impl Grant {
    /// Whether it's not to go on in this turn: nothing starts the torrent meanwhile.
    pub(super) fn waits(&self) -> bool {
        matches!(self.stage, Stage::Asked(_) | Stage::Looks | Stage::GivenUp)
    }

    /// Whether its files are being made or opened: nothing is decided on what a look finds of them.
    pub(super) fn at_files(&self) -> bool {
        !matches!(self.stage, Stage::Looks | Stage::Looked)
    }

    /// Whether its slice was asked for a file the torrent gets no more (`gets` being those it does):
    /// it would make one set Off since.
    pub(super) fn outdated(&self, gets: &BTreeSet<usize>) -> bool {
        matches!(&self.stage, Stage::Asked(files) if !files.is_subset(gets))
    }

    /// Whether a slice of it is still the drive's.
    fn at_drive(&self) -> bool {
        Arc::strong_count(&self.asked) > 1
    }

    /// The look at its files is over, if it waited for one.
    pub(super) fn looked(&mut self) {
        if matches!(self.stage, Stage::Looks) {
            self.stage = Stage::Looked;
        }
    }

    pub(super) fn has_looked(&self) -> bool {
        matches!(self.stage, Stage::Looked)
    }
}

impl Drop for Grant {
    fn drop(&mut self) {
        self.asked.give_up();
    }
}

/// What a slice came to.
pub(in super::super) struct Slice {
    /// Every file was granted or refused.
    all: bool,
    /// The destination couldn't be reached as it began, or as it refused a file: nothing is told by it.
    away: bool,
    /// It took longer than a drive is waited for.
    late: bool,
    so_far: Granted,
}

impl Slice {
    /// Whether the grant ends with it: nothing is left, or a file was refused.
    fn ends(&self) -> bool {
        self.all || self.away || !self.so_far.refused.is_empty()
    }
}

impl Actor {
    /// Lets librqbit write the files `files` of torrent `id` (those it's to get), each if it's still the
    /// file its check read ([`Storage::grant`](super::super::storage::Storage::grant)): asks their drive for a slice of
    /// them, going on from the one before if its grant is under way. Whether every one may be written
    /// now: if not, it goes on from `Message::GrantOn`, or the grant ended otherwise ([`Actor::grant_ended`]).
    pub(super) async fn grant(&mut self, id: TorrentId, handle: &Held, files: &BTreeSet<usize>) -> Result<bool, Failure> {
        // What a slice given up on made since is noted before its files are judged.
        self.note_made(id);
        // Refused as busy, without a look, as a file held past `slots::BUSY_FOR` is (#468).
        #[cfg(test)]
        if self.hooks.busy_grants > 0 && self.torrents.get(&id).is_some_and(|t| t.granting.is_none()) {
            self.hooks.busy_grants -= 1;
            return Ok(false);
        }
        let Some(torrent) = self.torrents.get_mut(&id).filter(|t| t.record.info.is_some()) else { return Ok(false) };
        let (mut grant, so_far) = match torrent.granting.take() {
            None => {
                // What a look would find of files still to be made isn't what they are.
                torrent.look_over();
                let grant = Grant { job: Job::new().0, asked: Arc::default(), stage: Stage::GivenUp, long: false };
                (grant, Granted::default())
            }
            Some(mut grant) => match std::mem::replace(&mut grant.stage, Stage::GivenUp) {
                Stage::Answered(slice) if slice.ends() => return self.grant_ended(id, grant, slice).await,
                Stage::Answered(slice) => {
                    grant.long = true;
                    (grant, slice.so_far)
                }
                Stage::Looked => {
                    // It runs: its files are kept open.
                    self.factory.storage().wake(&torrent.record.info_hash);
                    return Ok(true);
                }
                waits @ (Stage::Asked(_) | Stage::Looks | Stage::GivenUp) => {
                    grant.stage = waits;
                    torrent.granting = Some(grant);
                    return Ok(false);
                }
            },
        };
        let (job, ticket) = Job::new();
        (grant.job, grant.stage) = (job, Stage::Asked(files.clone()));
        let asked = grant.asked.clone();
        torrent.granting = Some(grant);
        self.ask_slice(id, handle, files.clone(), so_far, asked, ticket);
        Ok(false)
    }

    /// Asks torrent `id`'s drive for the slice of its grant of `files` that goes on from `so_far`.
    fn ask_slice(&self, id: TorrentId, handle: &Held, files: BTreeSet<usize>, mut so_far: Granted, asked: Arc<Asked>, ticket: Ticket) {
        let torrent = &self.torrents[&id];
        let record = &torrent.record;
        let destination = record.destination.clone();
        // Its stubs there are its own too (rule 6): written as it runs. One not there is made as librqbit
        // writes into it; one that isn't its own to write keeps what's written aside, and stops nothing.
        let stubs: BTreeMap<usize, PathBuf> = record.stub_paths().into_iter().collect();
        let info = record.info.as_ref().expect("asked for with its info");
        let mut granting = Granting::of(info, handle.stats().file_progress, destination.to_path_buf(), &record.notes);
        (granting.asked, granting.tick) = (asked, self.coarse);
        granting.had = expected(torrent).into_iter().map(|f| (f.index, f.progress_bytes)).collect();
        let (storage, hash, slice) = (self.factory.storage().clone(), record.info_hash.clone(), self.slice());
        let (answer, answered) = oneshot::channel();
        let at = record.destination.clone();
        let slice = move || {
            let began = Instant::now();
            let gone = || files::reachable(&destination).is_some();
            let mut away = gone();
            if !away {
                granting.tick.get_or_insert_with(|| crate::platform::tick(&destination));
            }
            let all = !away && storage.grant(&hash, &granting, &files, &stubs, &mut so_far, slice);
            // Its destination gone as they were granted, what's refused says nothing of its files (#890).
            away = away || (!so_far.refused.is_empty() && gone());
            // Over: its grant's count of it is one less (`Grant::at_drive`).
            drop(granting);
            let _ = answer.send(Slice { all, away, late: began.elapsed() >= drives::patience(&destination).wait, so_far });
        };
        // A test's gate between two slices: the second isn't asked for while it's held.
        #[cfg(test)]
        let (gate, later) = (self.hooks.between_grants.clone(), torrent.granting.as_ref().is_some_and(|grant| grant.long));
        #[cfg(test)]
        if later && gate.is_held() {
            return self.go_on_at(async move {
                let _ = tokio::task::spawn_blocking(move || gate.wait()).await;
                drives::tell_behind(&at, slice);
                Some(Message::GrantOn { id, ticket, slice: Box::new(answered.await.ok()?) })
            });
        }
        drives::tell_behind(&at, slice);
        self.go_on_at(async move { Some(Message::GrantOn { id, ticket, slice: Box::new(answered.await.ok()?) }) });
    }

    /// A slice of torrent `id`'s grant answered, `ticket` saying which: the grant goes on from it if the torrent
    /// is still to start, or to get those files; if not, it's dropped.
    pub(super) async fn grant_on(&mut self, id: TorrentId, ticket: &Ticket, slice: Slice) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        let Some(grant) = torrent.granting.as_mut().filter(|grant| grant.job.is(ticket)) else { return };
        if matches!(grant.stage, Stage::GivenUp) {
            torrent.granting = None;
        } else {
            grant.stage = Stage::Answered(slice);
        }
        // What it made is noted before anything else is done to the torrent.
        self.note_made(id);
        // Decides as any event of the torrent does: a start, or its priorities, takes the grant up, or begins another.
        self.poll_torrent(id).await;
        if self.torrents.get(&id).and_then(|t| t.granting.as_ref()).is_some_and(|grant| !grant.waits()) {
            self.drop_grant(id);
        }
    }

    /// Ends torrent `id`'s grant under way, if it has one, as the torrent isn't to start, or to get those files,
    /// any more: a slice still at it on the drive's thread makes no other file from now, what it recorded by now is
    /// noted (how it leaves the one it's at, once it answers), and the files it leaves open
    /// are let go of once it's over, unless the torrent runs.
    pub(super) fn drop_grant(&mut self, id: TorrentId) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        let Some(grant) = &mut torrent.granting else { return };
        if matches!(grant.stage, Stage::GivenUp) && grant.at_drive() {
            return;
        }
        grant.asked.give_up();
        grant.stage = Stage::GivenUp;
        if !grant.at_drive() {
            torrent.granting = None;
        }
        self.note_made(id);
        self.rest_granted(id);
    }

    /// [`Actor::drop_grant`], its drive having answered since, so its slice is over: another may begin.
    pub(super) fn grant_over(&mut self, id: TorrentId) {
        self.drop_grant(id);
        if let Some(torrent) = self.torrents.get_mut(&id) {
            torrent.granting = None;
        }
        self.note_made(id);
    }

    /// Has the files of torrent `id` let go of, unless it runs: its grant opened some, and it isn't to run.
    fn rest_granted(&self, id: TorrentId) {
        let Some(torrent) = self.torrents.get(&id) else { return };
        if torrent.lib.torrent().is_none_or(|handle| handle.live().is_none()) {
            self.factory.storage().rest(&torrent.record.info_hash, &torrent.record.destination);
        }
    }

    /// The one end of torrent `id`'s `grant`, its last `slice` having answered. Whether every file may be written now.
    /// If not: one that took long goes on to a look at them all; another file at a path makes
    /// the check due again (it's added again), one that isn't the torrent's own (or is of a size it can't have,
    /// #903) makes its files not match (#374), one that can't be opened is an Error, one busy is granted at a
    /// later event; one gone is a size check's to find Missing files, and no grant begins before it has looked.
    async fn grant_ended(&mut self, id: TorrentId, mut grant: Grant, slice: Slice) -> Result<bool, Failure> {
        let Some(torrent) = self.torrents.get_mut(&id) else { return Ok(false) };
        let destination = torrent.record.destination.to_path_buf();
        let Slice { away, late, so_far: Granted { refused, stubs_refused, .. }, .. } = slice;
        if !stubs_refused.is_empty() {
            warn!(id, ?stubs_refused, "stubs not its own to write: what's written into them is kept aside");
        }
        // A test's drive whose every answer comes late.
        #[cfg(test)]
        let late = late || self.hooks.late_grants;
        if refused.is_empty() && !away {
            if grant.long || late {
                // No size check looked at its files meanwhile: one begun now does. Not begun, the next tick's.
                grant.stage = Stage::Looks;
                torrent.granting = Some(grant);
                self.begin_anew(id);
                return Ok(false);
            }
            // It runs: its files are kept open.
            self.factory.storage().wake(&torrent.record.info_hash);
            return Ok(true);
        }
        drop(grant);
        self.rest_granted(id);
        // The size check finds it Destination unavailable, not a file changed: nothing of it is checked while it can't
        // be read (#890).
        if away {
            self.look_at(id, destination);
            return Ok(false);
        }
        warn!(id, ?refused, "its files aren't the ones its check read, or not its own to write");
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
}
