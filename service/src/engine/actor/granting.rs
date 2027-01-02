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
//! Answered -files left, or set Normal since--> Asked, the next slice
//!          -all granted, by one slice that took no longer than a drive is waited for, no news of them--> none, and it runs
//!          -all granted, else--> Looks: at them all as they are now, before librqbit may write (`looking.rs`)
//!          -a file refused, or its destination gone--> none: decided on (`Actor::grant_ended`)
//! Looks ----a look begun since is over, and changes nothing--> Looked: none in that turn, and it runs
//! any ------it isn't to start, or to get them, any more--> none, or GivenUp while its slice may still be at a file
//! GivenUp --Message::GrantOn--> none
//! any ------a step on its files starts--> Held, and none once that has started, in the same turn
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
//! A stopped torrent has one too, only to write the bytes kept aside of its files into them ([`Actor::write_in`], #1640):
//! where it says above that the torrent runs, that one's files are let go of, and it stays stopped.
//!
//! What stops a write into a file changed since a slice opened it: it's written only through what was opened there, while
//! that's at its path (`in_use.rs`), and one cut meanwhile is found by the look at the end. Files that are gone are a
//! size check's to decide: no grant begins before that has looked (`Torrent::look_owed`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use lifecycle::{Broke, Event, Observation};
use proto::{TorrentId, Unavailable};
use tokio::sync::oneshot;
use tracing::warn;

use super::super::Failure;
use super::super::held::Held;
use super::super::job::{Job, Ticket};
use super::super::slots::{Asked, Granted, Granting, Refused};
use super::super::{drives, files};
use super::{Actor, Message, Phase, State, Torrent, Wants, broke, expected, gate, lib};

/// A torrent's grant under way.
pub(in super::super) struct Grant {
    /// The slice asked last: only its answer is taken.
    job: Job,
    /// Given up as this is dropped: what's still at it on the drive's thread makes nothing more. A slice has a clone till
    /// it's over.
    asked: Arc<Asked>,
    /// The files its last slice was asked for.
    files: BTreeSet<usize>,
    stage: Stage,
    /// A look at its files is due as it ends: it took more than a slice, or there was news of them meanwhile.
    long: bool,
    /// There was news of its files that no look has followed: one does if it ends without.
    news: bool,
    /// It's of a stopped torrent, for the bytes kept aside of its files alone ([`Actor::to_write_in`]).
    at_rest: bool,
}

/// How far a grant is.
enum Stage {
    /// A slice is asked of the drive.
    Asked,
    /// Its slice answered: [`Actor::grant`] goes on from it in this turn.
    Answered(Slice),
    /// Every file is granted, and a look at them all is to come.
    Looks,
    /// That look found nothing to stop it: the torrent runs, in this turn.
    Looked,
    /// It isn't wanted any more, and its slice may still be at a file.
    GivenUp,
    /// No slice is asked: a step on the torrent's files starts, in this turn, and none begins beside it.
    Held,
}

impl Grant {
    fn at(stage: Stage) -> Self {
        Self { job: Job::new().0, asked: Arc::default(), files: BTreeSet::new(), stage, long: false, news: false, at_rest: false }
    }

    /// Whether it's not to go on in this turn: nothing starts the torrent meanwhile.
    pub(super) fn waits(&self) -> bool {
        matches!(self.stage, Stage::Asked | Stage::Looks | Stage::GivenUp | Stage::Held)
    }

    /// Whether its files are being made or opened: nothing is decided on what a look finds of them.
    pub(super) fn at_files(&self) -> bool {
        !matches!(self.stage, Stage::Looks | Stage::Looked | Stage::Held)
    }

    /// Whether its slice was asked for a file the torrent gets no more (`gets` being those it does):
    /// it would make one set Off since.
    pub(super) fn outdated(&self, gets: &BTreeSet<usize>) -> bool {
        matches!(self.stage, Stage::Asked) && !self.files.is_subset(gets)
    }

    /// Whether a slice of it is still the drive's.
    fn at_drive(&self) -> bool {
        Arc::strong_count(&self.asked) > 1
    }

    /// Its files changed, a person's doing maybe, and a slice may have looked at them before.
    pub(super) fn news(&mut self) {
        (self.long, self.news) = (true, true);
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

impl Torrent {
    /// Whether it's at an Error, and not to run.
    fn errs_at_rest(&self) -> bool {
        matches!(self.lifecycle.phase, Phase::Error { .. }) && self.lifecycle.wants != Wants::Run
    }
}

#[cfg(test)]
impl super::Torrent {
    /// Whether librqbit runs it, with every file it gets granted.
    pub(in super::super) fn runs(&self) -> bool {
        self.granting.is_none() && self.lib.torrent().is_some_and(|handle| handle.live().is_some())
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
    /// The destination couldn't be reached as it began, or as it ended: nothing is told by it.
    away: bool,
    /// It took longer than a drive is waited for.
    late: bool,
    so_far: Granted,
}

impl Slice {
    /// Whether the grant ends with it, whatever is left: a file was refused.
    fn refuses(&self) -> bool {
        self.away || !self.so_far.refused.is_empty()
    }
}

impl Actor {
    /// Lets librqbit write the files `files` of torrent `id` (those it's to get), each if it's still the
    /// file its check read ([`Storage::grant`](super::super::storage::Storage::grant)): asks their drive for a slice of
    /// them, going on from the one before if its grant is under way. Whether every one may be written
    /// now: if not, it goes on from `Message::GrantOn`, or the grant ended otherwise ([`Actor::grant_ended`]).
    pub(super) async fn grant(&mut self, id: TorrentId, handle: &Held, files: &BTreeSet<usize>) -> Result<bool, Failure> {
        self.grant_of(id, handle, files, false).await
    }

    /// [`Actor::grant`]; `at_rest`: for [`Actor::write_in`], the torrent staying stopped.
    async fn grant_of(&mut self, id: TorrentId, handle: &Held, files: &BTreeSet<usize>, at_rest: bool) -> Result<bool, Failure> {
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
                (Grant::at(Stage::GivenUp), Granted::default())
            }
            Some(mut grant) => match std::mem::replace(&mut grant.stage, Stage::GivenUp) {
                // One set Normal since its slice was asked for is to be granted too, before librqbit gets any.
                Stage::Answered(slice) if slice.refuses() || (slice.all && files.is_subset(&grant.files)) => {
                    return self.grant_ended(id, grant, slice).await;
                }
                Stage::Answered(mut slice) => {
                    grant.long = true;
                    if !files.is_subset(&grant.files) {
                        slice.so_far.widen();
                    }
                    (grant, slice.so_far)
                }
                Stage::Looked if !files.is_subset(&grant.files) => (grant, Granted::default()),
                Stage::Looked => {
                    // It runs: its files are kept open.
                    self.factory.storage().wake(&torrent.record.info_hash);
                    return Ok(true);
                }
                waits @ (Stage::Asked | Stage::Looks | Stage::GivenUp | Stage::Held) => {
                    grant.stage = waits;
                    torrent.granting = Some(grant);
                    return Ok(false);
                }
            },
        };
        let (job, ticket) = Job::new();
        (grant.job, grant.files, grant.stage, grant.at_rest) = (job, files.clone(), Stage::Asked, at_rest);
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
        let at_rest = torrent.granting.as_ref().is_some_and(|grant| grant.at_rest);
        let stubs: BTreeMap<usize, PathBuf> = if at_rest { BTreeMap::new() } else { record.stub_paths().into_iter().collect() };
        let info = record.info.as_ref().expect("asked for with its info");
        let mut granting = Granting::of(info, handle.stats().file_progress, destination.to_path_buf(), &record.notes);
        (granting.asked, granting.tick, granting.at_rest) = (asked, self.coarse, at_rest);
        granting.had = expected(torrent).into_iter().map(|f| (f.index, f.progress_bytes)).collect();
        let (storage, hash, slice) = (self.factory.storage().clone(), record.info_hash.clone(), self.slice());
        let (answer, answered) = oneshot::channel();
        let at = record.destination.clone();
        let slice = move || {
            let began = Instant::now();
            let gone = || files::reachable(&destination).is_some();
            // A panic still answers: the torrent waits for it.
            let went = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if gone() {
                    return (false, true);
                }
                granting.tick.get_or_insert_with(|| crate::platform::tick(&destination));
                let all = storage.grant(&hash, &granting, &files, &stubs, &mut so_far, slice);
                // Its destination gone within it (a drive can leave an empty folder, where files are still made,
                // #1655), no more is made there, and what's refused says nothing of its files (#890).
                (all, gone())
            }));
            let (all, away) = went.unwrap_or_else(|_| {
                let first = files.first().copied().unwrap_or_default();
                so_far.refused.push((first, Refused::Failed("opening its files failed unexpectedly".to_owned())));
                (true, false)
            });
            // Over: its grant's count of it is one less (`Grant::at_drive`).
            drop(granting);
            let _ = answer.send(Slice { all, away, late: began.elapsed() >= drives::patience(&destination).wait, so_far });
        };
        #[cfg(test)]
        let gate = torrent.granting.as_ref().is_some_and(|grant| grant.long).then(|| self.hooks.between_grants.clone());
        self.slice_asked(
            &at,
            slice,
            #[cfg(test)]
            gate,
        );
        self.go_on_at(async move { Some(Message::GrantOn { id, ticket, slice: Box::new(answered.await.ok()?) }) });
    }

    /// A slice of torrent `id`'s grant answered, `ticket` saying which: the grant goes on from it if the torrent
    /// is still to start, or to get those files; if not, it's dropped.
    pub(super) async fn grant_on(&mut self, id: TorrentId, ticket: &Ticket, slice: Slice) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        let Some(grant) = torrent.granting.as_mut().filter(|grant| grant.job.is(ticket)) else { return };
        if matches!(grant.stage, Stage::GivenUp) {
            self.grant_gone(id);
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
        if matches!(grant.stage, Stage::Held) || (matches!(grant.stage, Stage::GivenUp) && grant.at_drive()) {
            return;
        }
        grant.asked.give_up();
        grant.stage = Stage::GivenUp;
        if !grant.at_drive() {
            self.grant_gone(id);
        }
        self.note_made(id);
        self.rest_granted(id);
    }

    /// Torrent `id` has no grant any more. The news it had of its files, which no look followed, comes again.
    fn grant_gone(&mut self, id: TorrentId) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        if torrent.granting.take().is_some_and(|grant| grant.news) {
            let destination = torrent.record.destination.to_path_buf();
            self.tell_changed(destination);
        }
    }

    /// The files at `destination` changed: as the watcher's news, handled in turn; at the next tick with no room in the inbox.
    fn tell_changed(&self, destination: PathBuf) {
        if let Some(inbox) = self.inbox.upgrade() {
            let _ = inbox.try_send(Message::FilesChanged(vec![destination]));
        }
    }

    /// A step on torrent `id`'s files starts: its grant is given up, and none begins till [`Actor::grants_again`], as a slice
    /// would make files beside the step. Why not, if its drive doesn't answer: a slice may be at a file.
    pub(super) fn hold_grants(&mut self, id: TorrentId) -> Result<(), Unavailable> {
        self.drop_grant(id);
        // Asked once it's given up: a slice before the question is over by its answer, and one after makes nothing.
        if self.torrents.get(&id).is_some_and(|t| t.granting.is_some())
            && let Some(reason) = self.silent(id)
        {
            return Err(reason);
        }
        self.grant_gone(id);
        self.note_made(id);
        if let Some(torrent) = self.torrents.get_mut(&id) {
            torrent.granting = Some(Grant::at(Stage::Held));
        }
        Ok(())
    }

    /// The step that [held](Actor::hold_grants) torrent `id`'s grants has started: what it left to start does.
    pub(super) async fn grants_again(&mut self, id: TorrentId) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        let held = torrent.granting.take_if(|grant| matches!(grant.stage, Stage::Held));
        if held.is_some() && (self.start_put_off(id) || !self.to_write_in(id).is_empty()) {
            self.poll_torrent(id).await;
        }
    }

    /// The files torrent `t` gets with bytes still kept aside (`parts.rs`): on disk, each has a hole there.
    pub(super) fn kept_aside(&self, t: &Torrent) -> BTreeSet<usize> {
        if t.record.info.is_none() {
            return BTreeSet::new();
        }
        let kept = self.factory.storage().torrent(&t.record.info_hash).slots.parts().files();
        if kept.is_empty() { kept } else { kept.intersection(&t.gets_here()).copied().collect() }
    }

    /// Whether torrent `t` is done, though a file it gets lacks bytes kept aside of it: it isn't shown Done till they're
    /// in it (#1640).
    pub(super) fn lacks_kept(&self, t: &Torrent, lifecycle: &State) -> bool {
        matches!(lifecycle.status(true), Some(proto::Status::Done { .. })) && !self.kept_aside(t).is_empty()
    }

    /// The files of torrent `id`, stopped, that the bytes kept aside of them are to be written into now (#1640): each the
    /// very file its note names, and as the note keeps it, by the last look. None while the torrent couldn't be started
    /// either.
    pub(super) fn to_write_in(&self, id: TorrentId) -> BTreeSet<usize> {
        let none = BTreeSet::new();
        let Some(torrent) = self.torrents.get(&id) else { return none };
        // At an Error because they couldn't be written, each look tries again.
        let phase = torrent.lifecycle.phase == Phase::Ready || torrent.errs_at_rest();
        let stopped = phase && matches!(&torrent.lib, lib::Lib::In(handle) if handle.is_paused());
        // What librqbit wrote before it stopped is noted first: that note is what tells a person's change.
        if !stopped || torrent.noting.is_some() {
            return none;
        }
        let mut files = self.kept_aside(torrent);
        if files.is_empty() {
            return none;
        }
        if let Some(grant) = &torrent.granting {
            return if grant.at_rest { files.intersection(&grant.files).copied().collect() } else { none };
        }
        let Some(look) = torrent.looked() else { return none };
        files.retain(|i| look.as_noted(*i, &torrent.record));
        if files.is_empty() || self.may_start(id, torrent) != gate::May::Allow { none } else { files }
    }

    /// Has the bytes kept aside of torrent `id`'s `files` ([`Actor::to_write_in`]) written into them, by a grant of those
    /// alone: librqbit isn't started after it, and they're let go of.
    pub(super) async fn write_in(&mut self, id: TorrentId, files: &BTreeSet<usize>) -> Result<(), Failure> {
        let Some(handle) = self.torrents.get(&id).and_then(|t| t.lib.torrent()).cloned() else { return Ok(()) };
        if self.grant_of(id, &handle, files, true).await? {
            self.rest_granted(id);
        }
        Ok(())
    }

    /// Whether torrent `id`, stopped, is at an Error because the bytes kept aside of its files can't be written into them:
    /// it stays so till they are, or a look finds that they aren't to be.
    pub(super) fn fails_to_write_in(&self, id: TorrentId) -> bool {
        let Some(torrent) = self.torrents.get(&id).filter(|t| t.errs_at_rest()) else { return false };
        !self.kept_aside(torrent).is_empty() && (torrent.looked().is_none() || !self.to_write_in(id).is_empty())
    }

    /// Whether bytes kept aside of torrent `id` are on their way into a file it gets: a Remove waits for them, as nothing
    /// puts them there once it's off the list. Not on a drive that doesn't answer, but as the service stops: the next start
    /// does then.
    pub(super) fn writes_in(&self, id: TorrentId) -> bool {
        let Some(torrent) = self.torrents.get(&id) else { return false };
        if torrent.lifecycle.phase != Phase::Ready || self.kept_aside(torrent).is_empty() {
            return false;
        }
        if self.away(id) {
            return self.ending();
        }
        match &torrent.granting {
            Some(grant) => !matches!(grant.stage, Stage::Held),
            // Whether they are is told by a look once librqbit has it: [`Actor::look_to_write_in`] has one come.
            None => torrent.looked().is_none() || self.holds(id) || !self.to_write_in(id).is_empty(),
        }
    }

    /// Has torrent `id` looked at, for a Remove that waits for the bytes kept aside of it, if none tells yet whether they
    /// can be written in. The one a start makes doesn't, if it came while librqbit took the torrent back.
    pub(super) async fn look_to_write_in(&mut self, id: TorrentId) {
        let untold = self.torrents.get(&id).is_some_and(|t| t.looked().is_none() && t.granting.is_none());
        if untold && !self.holds(id) {
            self.look_again(id, false).await;
        }
    }

    /// [`Actor::writes_in`] for a Remove as the service stops: begun now if it hasn't been, and waited for no longer than
    /// any drive is.
    pub(super) async fn write_in_as_it_stops(&mut self, id: TorrentId) {
        self.look_as_it_stops(id).await;
        tokio::task::spawn_blocking(drives::finish).await.expect("it only waits");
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
                (grant.stage, grant.news) = (Stage::Looks, false);
                torrent.granting = Some(grant);
                self.begin_anew(id);
                return Ok(false);
            }
            // It runs: its files are kept open.
            self.factory.storage().wake(&torrent.record.info_hash);
            return Ok(true);
        }
        if grant.news {
            self.tell_changed(destination.clone());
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
        self.tell_changed(destination);
    }
}
