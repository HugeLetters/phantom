//! Looks at a torrent's files (#1407, `look.rs`): asked for by the size checks' tick, by the watcher's news and by a
//! step that starts, each made by a job while everything else goes on.
//!
//! ```text
//! none --asked for--> Looking --its answer, `Landed`--> Seen::Last, decided on; asked for again meanwhile,
//!                                                                another begins
//!                             --a step starts, librqbit stops, taken out, checked, granted, out of reach--> none, its answer dropped
//! ```
//!
//! A step that needs the files begins a look of its own as it comes to the head of its lane, and starts once that's
//! over (`steps.rs`): what was under way is dropped, as it may have passed a file before it changed. News drops none, it
//! has another follow, so changes that never stop hold up no command. Nothing waits for a look but its torrent, and a
//! look for at most those before it on its drive, which are few at a time ([`drives::look`]).
//!
//! While librqbit checks a torrent's files, or they're granted, a look is for the list alone. None is asked for in a
//! stop: a step that starts there looks itself, for 2 s at most ([`Actor::look_as_it_stops`]). What moves or trashes files
//! ends with what was seen before it over ([`Torrent::look_over`], in `Actor::task_ended`).

use std::collections::BTreeSet;
#[cfg(test)]
use std::sync::atomic::Ordering;

use lifecycle::gate;
use proto::{TorrentId, Unavailable};
use tracing::warn;

use super::super::held::Written;
use super::super::job::{Job, Ticket};
use super::super::look::{self, Asked, Look, Looked};
use super::super::{bitv, drives, files, notes};
#[cfg(test)]
use super::landing;
use super::{Actor, Event, Observation, Phase, Torrent, TorrentStatsState, expected, letgo, lib};

/// What was last seen of a torrent's files.
pub(super) enum Seen {
    /// Nothing since the start: librqbit isn't given it yet, as a file missing could cost it a Check. Clients see it
    /// Waiting for drive.
    NotSinceStart,
    /// Nothing: it's just added, or was out of reach.
    Nothing,
    /// This, by the last whole look: what's decided about them reads it.
    Last(Look),
    /// This, before or while Phantom or librqbit was about them (taken out, granted, checked, moved): the list
    /// shows it, and nothing is decided on it.
    Shown(Look),
    /// This, before its destination went out of reach: none is at its path, and what differed from its note then isn't
    /// counted till a check reads it (#690).
    Away(Look),
}

/// A look under way.
pub(super) struct Looking {
    job: Job,
    /// Its turn on its drive; none where a test lands it by hand.
    turn: Option<drives::Turn>,
    /// It's for the list alone: nothing was to be decided on them as it began.
    shown: bool,
    /// Something changed since it began: another follows it.
    again: bool,
    /// What librqbit had written as it began, if it ran: their notes are kept by it.
    wrote: Written,
}

/// What the look of the job `ticket` is of found at torrent `id`'s files; none if it broke off.
pub(super) struct Landed {
    id: TorrentId,
    ticket: Ticket,
    looked: Option<Looked>,
}

/// How many looks are landed at a time, at most: a command waits for no more.
pub(super) const LAND_AT_ONCE: usize = 100;

/// What asking for a look came to.
pub(super) enum Asking {
    /// One is under way.
    Looks,
    /// None: its files aren't to be looked at now, or its drive doesn't answer.
    None,
    Away(Unavailable),
}

impl Torrent {
    /// Whether a look at its files is under way.
    #[cfg(test)]
    pub(in crate::engine) fn looks(&self) -> bool {
        self.looking.is_some()
    }

    /// Whether its files weren't looked at since the start yet.
    #[cfg(test)]
    pub(in crate::engine) fn not_seen_since_start(&self) -> bool {
        matches!(self.seen, Seen::NotSinceStart)
    }

    /// Whether what librqbit wrote before a stop is being noted.
    #[cfg(test)]
    pub(in crate::engine) fn being_noted(&self) -> bool {
        self.noting.is_some()
    }

    /// Whether librqbit has it, stopped.
    #[cfg(test)]
    pub(in crate::engine) fn stopped(&self) -> bool {
        self.lib.torrent().is_some_and(|handle| handle.is_paused())
    }

    /// Its last whole look, if that's still of its files: what's decided about them reads it.
    pub(super) fn looked(&self) -> Option<&Look> {
        if let Seen::Last(look) = &self.seen { Some(look).filter(|look| look.stands(&self.record)) } else { None }
    }

    /// Its last whole look, whatever came since; none of one out of reach.
    pub(super) fn last_look(&self) -> Option<&Look> {
        match &self.seen {
            Seen::Last(look) | Seen::Shown(look) => Some(look),
            Seen::NotSinceStart | Seen::Nothing | Seen::Away(_) => None,
        }
    }

    /// Whether a file is at the path of its file `index`, as last seen; none of one out of reach.
    pub(super) fn on_disk(&self, index: usize) -> bool {
        self.last_look().is_some_and(|look| look.at(index).is_some())
    }

    /// Whether nothing was at the path of its file `index` as it was last seen, or it's out of reach since; not of files
    /// not looked at yet.
    pub(super) fn gone(&self, index: usize) -> bool {
        match &self.seen {
            Seen::NotSinceStart | Seen::Nothing => false,
            Seen::Last(look) | Seen::Shown(look) => look.gone(index),
            Seen::Away(_) => true,
        }
    }

    /// Whether the file at the path of its file `index` was last seen to be another than its note names.
    pub(super) fn replaced(&self, index: usize) -> bool {
        let look = if let Seen::Away(look) = &self.seen { Some(look) } else { self.last_look() };
        self.record.gets(index) && look.is_some_and(|look| look.replaced(index, &self.record))
    }

    /// Phantom is about its files: nothing is decided on what was seen of them, or on what a look under way finds.
    pub(super) fn look_over(&mut self) {
        self.looking = None;
        self.seen = match std::mem::replace(&mut self.seen, Seen::Nothing) {
            Seen::Last(look) | Seen::Shown(look) => Seen::Shown(look),
            none @ (Seen::NotSinceStart | Seen::Nothing | Seen::Away(_)) => none,
        };
    }

    /// What a look at its files goes by now.
    pub(super) fn asked(&self) -> Asked {
        let record = &self.record;
        Asked {
            files: expected(self),
            shared: record.info.as_ref().map(|info| info.shared_bytes()).unwrap_or_default(),
            notes: record.notes.clone(),
            off: letgo::off_files(record).collect(),
        }
    }
}

impl Actor {
    /// Whether a step waits for a look at torrent `id`'s files.
    #[cfg(test)]
    pub(in crate::engine) fn awaits_look(&self, id: TorrentId) -> bool {
        self.work.awaits_look(id)
    }

    /// Has torrent `id` looked at for the first time since the start: librqbit isn't given it before.
    pub(super) async fn first_look(&mut self, id: TorrentId) {
        if let Some(torrent) = self.torrents.get_mut(&id).filter(|t| t.record.info.is_some() && t.lifecycle.phase == Phase::Ready) {
            torrent.seen = Seen::NotSinceStart;
        }
        self.look_again(id, false).await;
    }

    /// Waits [`Patience::glance`](drives::Patience::glance) for the first looks: a torrent whose drive takes longer
    /// shows Waiting for drive till then.
    pub(super) async fn first_looks_land(&mut self) {
        let over = tokio::time::Instant::now() + drives::PATIENCE.glance();
        // One can have another follow it ([`Actor::first_seen`]).
        while self.torrents.values().any(|t| t.looking.is_some()) {
            let mut came = Vec::new();
            if tokio::time::timeout_at(over, self.looks.recv_many(&mut came, LAND_AT_ONCE)).await.is_err() {
                break;
            }
            self.looks_landed(came).await;
        }
    }

    /// The looks that `came` are over: the steps that waited for them start next ([`Actor::run_steps`]). As many as are there are taken at a
    /// time ([`LAND_AT_ONCE`]): a snapshot of the whole list follows each time, not each look.
    pub(super) async fn looks_landed(&mut self, came: Vec<Landed>) {
        for Landed { id, ticket, looked } in came {
            self.looked(id, &ticket, looked).await;
        }
    }
    /// Something changed of torrent `id`: decides on the last look at its files, and has them looked at anew.
    pub(super) async fn size_check(&mut self, id: TorrentId) {
        if self.move_goes_on(id).await {
            #[cfg(test)]
            self.skipped(id, landing::Skipped::MoveGoesOn);
            return;
        }
        self.judge(id).await;
        self.look_again(id, true).await;
    }

    /// The regular tick's, for torrent `id`: a look under way will do, unless its files `changed` just now. What was last
    /// seen of them was decided on already.
    pub(super) async fn size_check_regularly(&mut self, id: TorrentId, changed: bool) {
        if self.move_goes_on(id).await {
            #[cfg(test)]
            self.skipped(id, landing::Skipped::MoveGoesOn);
            return;
        }
        self.look_again(id, changed).await;
    }

    /// [`Actor::ask_look`], a destination out of reach decided on at once: whether a look is under way.
    pub(super) async fn look_again(&mut self, id: TorrentId, changed: bool) -> bool {
        match self.ask_look(id, changed) {
            Asking::Looks => true,
            Asking::None => false,
            Asking::Away(reason) => {
                self.out_of_reach(id, reason).await;
                false
            }
        }
    }

    /// Has torrent `id` looked at from now, for a step that starts, or as librqbit stopped: one
    /// under way is dropped. As [`Actor::ask_look`] else.
    pub(super) fn begin_anew(&mut self, id: TorrentId) -> Asking {
        if let Some(torrent) = self.torrents.get_mut(&id) {
            torrent.looking = None;
        }
        self.ask_look(id, true)
    }

    /// Decides on torrent `id`'s files as they are now, for a step that starts as the engine stops: it can't wait for a
    /// look, and what was last seen may be the person's file since. Whether they were seen: not if its drive doesn't
    /// answer in time.
    pub(super) async fn look_as_it_stops(&mut self, id: TorrentId) -> bool {
        if self.silent(id).is_some() {
            return false;
        }
        let Some(seen) = self.take_look_now(id) else {
            #[cfg(test)]
            if let Some(late) = self.hooks.late_look.take() {
                late();
            }
            // None are to be seen now.
            return self.busy(id).is_some() || self.torrents.get(&id).is_none_or(|t| t.record.info.is_none());
        };
        if let Err(e) = self.event(id, Event::Observed(seen)).await {
            warn!(id, error = ?e, "failed to follow the torrent's files");
        }
        true
    }

    /// Tells torrent `id`'s lifecycle what was last seen of its files, if that still says anything.
    async fn judge(&mut self, id: TorrentId) {
        if let Some(seen) = self.last_seen(id)
            && let Err(e) = self.event(id, Event::Observed(seen)).await
        {
            warn!(id, error = ?e, "failed to follow the torrent's files");
        }
    }

    /// What the last look found of torrent `id`'s files, for its lifecycle; none while they aren't to be looked at.
    pub(super) fn last_seen(&self, id: TorrentId) -> Option<Observation> {
        let torrent = self.torrents.get(&id)?;
        self.busy(id).is_none().then(|| torrent.looked()).flatten().map(|look| self.seen_by(torrent, look))
    }

    /// What `look` found of the files `torrent` gets.
    fn seen_by(&self, torrent: &Torrent, look: &Look) -> Observation {
        let mut disk = look.disk(&torrent.record.normal());
        // Away, rule 10's compare for when it's back.
        let away = matches!(torrent.lifecycle.phase, Phase::DestinationUnavailable { .. });
        (disk.as_kept, disk.pieces) = (away && disk.as_kept, away && self.pieces_at_hand(torrent));
        for (i, found) in &mut disk.files {
            found.changed = torrent.last_read.get(i).is_some_and(|read| *read != found.at);
        }
        Observation::Files(disk)
    }

    /// Why nothing at torrent `id`'s paths says anything of it now, if so: librqbit checks its files, or they're read
    /// or opened to be added; they're granted, one still to be made not missing (#1407); or a Replace makes them again.
    fn busy(&self, id: TorrentId) -> Option<Busy> {
        let torrent = self.torrents.get(&id)?;
        let initializing = matches!(torrent.lib, lib::Lib::Rechecking(_) | lib::Lib::Opening(_))
            || torrent.lib.torrent().is_some_and(|h| matches!(h.stats().state, TorrentStatsState::Initializing { .. }));
        match () {
            () if initializing => Some(Busy::Initializing),
            () if torrent.granting.as_ref().is_some_and(super::granting::Grant::at_files) => Some(Busy::Granting),
            () if self.downloading_over(id) => Some(Busy::Replacing),
            () => None,
        }
    }

    /// Has torrent `id`'s files looked at, unless they aren't to be now, or its destination is out of reach, which is
    /// the caller's to tell its lifecycle ([`Actor::out_of_reach`]). One under way does, with another after it if they
    /// `changed` just now.
    pub(super) fn ask_look(&mut self, id: TorrentId, changed: bool) -> Asking {
        if self.ending() {
            return Asking::None;
        }
        self.note_made(id);
        let Some(torrent) = self.torrents.get_mut(&id).filter(|t| t.record.info.is_some()) else { return Asking::None };
        let destination = torrent.record.destination.clone();
        // Nothing here waits for its drive: whether the folder is there, the look says.
        match drives::silent(&destination) {
            None => {}
            Some(silent) if silent.unavailable() => return Asking::Away(Unavailable::CantOpen { path: destination }),
            Some(_) => {
                #[cfg(test)]
                self.skipped(id, landing::Skipped::Silent);
                return Asking::None;
            }
        }
        if let Some(looking) = &mut torrent.looking {
            // As a drive whose folder doesn't answer.
            if looking.turn.as_ref().is_some_and(drives::Turn::hangs) {
                return Asking::Away(Unavailable::CantOpen { path: destination });
            }
            looking.again |= changed;
            return Asking::Looks;
        }
        // While it's granted, the regular tick looks at nothing: it does itself as it ends.
        let busy = self.busy(id);
        #[cfg(test)]
        if let Some(busy) = busy {
            self.skipped(id, busy.skipped());
        }
        if !changed && busy == Some(Busy::Granting) {
            return Asking::None;
        }
        self.begin_look(id, busy.is_some())
    }

    /// Begins a look at torrent `id`'s files, for the list alone if `shown`.
    fn begin_look(&mut self, id: TorrentId, shown: bool) -> Asking {
        let Some(torrent) = self.torrents.get_mut(&id) else { return Asking::None };
        let (job, ticket) = Job::new();
        torrent.looking = Some(Looking { job, turn: None, shown, again: false, wrote: torrent.written() });
        let (asked, destination) = (torrent.asked(), torrent.record.destination.clone());
        let slots = self.factory.storage().torrent(&torrent.record.info_hash).slots.clone();
        #[cfg(test)]
        self.looked.fetch_add(1, Ordering::SeqCst);
        let look = move |go_on: &dyn Fn() -> bool| look::look(&destination, asked, |i| slots.parts().bytes(i), go_on);
        let landed = self.lands.clone();
        #[cfg(test)]
        if self.hooks.landing.is_some() {
            let looked = self.hooks.look(look);
            let _ = landed.send(Landed { id, ticket, looked });
            return Asking::Looks;
        }
        let begun = drives::look(&torrent.record.destination, self.work.awaits_look(id), Some(id), move |answers| {
            // A panic still answers: the torrent waits for it.
            let looked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                look(&|| {
                    answers();
                    ticket.went(1)
                })
            }))
            .unwrap_or(None);
            let _ = landed.send(Landed { id, ticket, looked });
        });
        let torrent = self.torrents.get_mut(&id).expect("just found");
        match begun {
            Ok(Some(turn)) => {
                torrent.looking.as_mut().expect("just begun").turn = Some(turn);
                Asking::Looks
            }
            Ok(None) => {
                torrent.looking = None;
                Asking::Away(Unavailable::CantOpen { path: torrent.record.destination.clone() })
            }
            Err(e) => {
                warn!(id, error = %e, "couldn't look at the torrent's files: tried again at the next size check");
                torrent.looking = None;
                Asking::None
            }
        }
    }

    /// A look at torrent `id`'s files is over: decided on, and its files set Off that aren't as they were are read or
    /// let go of (rule 6). Dropped if the torrent waits for it no more. The step that waited for it starts next
    /// ([`Actor::run_steps`]).
    pub(super) async fn looked(&mut self, id: TorrentId, ticket: &Ticket, looked: Option<Looked>) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        let Some(Looking { shown, again, wrote, .. }) = torrent.looking.take_if(|looking| looking.job.is(ticket)) else { return };
        // Phantom has other files in mind since: those are looked at instead.
        if matches!(&looked, Some(Looked::Files(look)) if !look.stands(&torrent.record)) && self.look_again(id, true).await {
            return;
        }
        if let Some(Looked::Files(look)) = &looked
            && self.first_seen(id, look)
        {
            if !self.look_again(id, true).await {
                self.work.looked(id);
            }
            return;
        }
        self.work.looked(id);
        match looked {
            Some(Looked::Away(reason)) => self.out_of_reach(id, reason).await,
            Some(Looked::Files(look)) if shown => self.show(id, look),
            Some(Looked::Files(look)) => self.took_look(id, look, &wrote).await,
            None => {}
        }
        if again {
            self.look_again(id, true).await;
        }
    }

    /// Rule 10, as torrent `id` is first seen since the start, reading no bytes: with a file that isn't as its note keeps it
    /// ([`notes::start_checks`]), what librqbit saved of its pieces is forgotten, so it's checked in full as it's added, and
    /// it had what its record says. Every other torrent resumes from those pieces, and had what they say. Whether that's
    /// other than `look` went by, which then says nothing of a file cut short: it's looked at again.
    fn first_seen(&mut self, id: TorrentId, look: &Look) -> bool {
        let session = self.session_folder();
        let Some(torrent) = self.torrents.get_mut(&id).filter(|t| matches!(t.seen, Seen::NotSinceStart) && look.stands(&t.record)) else {
            return false;
        };
        let record = &torrent.record;
        let pieces = bitv::path(&session, &record.info_hash);
        // None had: the person's Check was under way (`Torrent::keep_had`). Over but not noted, as Phantom went just then, what
        // it saved isn't trusted: other bytes it found would be downloaded over (rule 2, #1934).
        if record.had.is_empty() || !gate::resumes(!notes::start_checks(&record.notes, &record.normal(), |i| look.at(i)), pieces.exists()) {
            bitv::forget(&pieces);
        }
        let had = super::saved_progress(&session, record).unwrap_or_else(|| record.had.clone());
        let nothing = |had: &[u64]| had.iter().all(|had| *had == 0);
        let other = had != torrent.polled.file_progress && !(nothing(&had) && nothing(&torrent.polled.file_progress));
        torrent.polled = super::Polled::kept(record, had);
        if !other {
            torrent.keep_had();
        }
        other
    }

    /// The list shows what `look` found of torrent `id`'s files.
    fn show(&mut self, id: TorrentId, look: Look) {
        if let Some(torrent) = self.torrents.get_mut(&id) {
            torrent.names = look.names;
            torrent.seen = Seen::Shown(look);
        }
    }

    /// Takes `look` as the last one at torrent `id`'s files, decides on it, and keeps their notes by it.
    pub(super) async fn took_look(&mut self, id: TorrentId, look: Look, wrote: &Written) {
        if self.busy(id).is_some() {
            return self.show(id, look);
        }
        let Some(torrent) = self.torrents.get_mut(&id).filter(|t| look.stands(&t.record)) else { return };
        torrent.names = look.names;
        torrent.seen = Seen::Last(look);
        torrent.look_owed = false;
        if let Some(grant) = &mut torrent.granting {
            grant.looked();
        }
        // First: a stop it's decided to notes the files itself, as they are after the last write. Kept after that, what the
        // look saw before it would stand instead, and the next start check files nobody touched.
        self.keep_seen(id, wrote);
        self.judge(id).await;
        // A grant that waited for it ends: the torrent runs, unless it's to be something else by now.
        let looked = |a: &Self| a.torrents.get(&id).and_then(|t| t.granting.as_ref()).is_some_and(|grant| grant.has_looked());
        if looked(self) {
            self.poll_torrent(id).await;
        }
        if looked(self) {
            self.drop_grant(id);
        }
        // One read now is let go of with the others, the torrent taken out once.
        if !self.read_off_files(id) {
            self.let_go_of(id, None).await;
        }
    }

    /// Keeps the notes of torrent `id`'s files as the last look saw them: of those librqbit had `wrote` as it began, and
    /// those whose time wasn't kept yet (rule 10). One written since differs from its note then: said again by
    /// [`Torrent::written`], or a Check if a crash comes first. One written since the look began has no time to keep: a
    /// note that has one stays as it is, and the file is still to be noted, as an edit of one with none is told by nothing
    /// once it's set Off ([`gate::off`](lifecycle::gate::off)). None if librqbit hasn't got it, or stopped it by itself
    /// ([`Held::vouches`](super::super::held::Held::vouches)).
    fn keep_seen(&mut self, id: TorrentId, wrote: &Written) {
        #[cfg(test)]
        if self.hooks.keeping_held {
            return;
        }
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        let Seen::Last(look) = &torrent.seen else { return };
        let Some(handle) = torrent.lib.torrent().filter(|handle| handle.vouches()) else { return };
        let notes = &mut torrent.record.notes;
        // The person may have changed them since it stopped.
        let unnoted = handle.unnoted();
        let untimed: BTreeSet<usize> = notes::unsettled(notes).collect();
        let same: BTreeSet<usize> = wrote.files.iter().copied().chain(untimed.difference(&unnoted).copied()).collect();
        let tick = self.coarse.unwrap_or(look.tick);
        let settles = |i: &usize| look.at(*i).is_none_or(|(stamp, _)| notes::seen(&stamp, look.began, tick).modified.is_some());
        handle.kept(wrote, &same.iter().copied().filter(settles).collect());
        let keeps = |i: usize| same.contains(&i) && (settles(&i) || untimed.contains(&i));
        if notes::refresh(notes, keeps, |i| look.at(i), look.began, tick, &notes::Before::new()) {
            self.save();
        }
    }

    pub(super) async fn out_of_reach(&mut self, id: TorrentId, reason: Unavailable) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        (torrent.looking, torrent.look_owed) = (None, false);
        // A step that waited for a look goes on, to be refused.
        self.work.looked(id);
        torrent.seen = match std::mem::replace(&mut torrent.seen, Seen::Nothing) {
            Seen::Last(look) | Seen::Shown(look) | Seen::Away(look) => Seen::Away(look),
            Seen::NotSinceStart | Seen::Nothing => Seen::Nothing,
        };
        if let Err(e) = self.event(id, Event::Observed(Observation::DestinationGone { reason })).await {
            warn!(id, error = ?e, "failed to follow the torrent's files");
        }
    }

    /// Torrent `id`'s files as they are this moment, waited for as anything asked of a drive is (#835): what a
    /// Cancel check and a Move's end decide from. None if its drive doesn't answer in time.
    pub(super) fn looked_now(&self, id: TorrentId) -> Option<Observation> {
        match self.look_now(id)? {
            Looked::Away(reason) => Some(Observation::DestinationGone { reason }),
            Looked::Files(look) => Some(self.seen_by(self.torrents.get(&id)?, &look)),
        }
    }

    /// [`Actor::looked_now`], kept as the last look: any under way is of before.
    pub(super) fn take_look_now(&mut self, id: TorrentId) -> Option<Observation> {
        let looked = self.look_now(id)?;
        let torrent = self.torrents.get_mut(&id)?;
        torrent.looking = None;
        match looked {
            Looked::Away(reason) => Some(Observation::DestinationGone { reason }),
            Looked::Files(look) => {
                torrent.seen = Seen::Last(look);
                let torrent = self.torrents.get(&id)?;
                torrent.last_look().map(|look| self.seen_by(torrent, look))
            }
        }
    }

    fn look_now(&self, id: TorrentId) -> Option<Looked> {
        #[cfg(test)]
        self.looked.fetch_add(1, Ordering::SeqCst);
        let torrent = self.torrents.get(&id).filter(|t| t.record.info.is_some())?;
        let destination = torrent.record.destination.clone();
        let (asked, slots) = (torrent.asked(), self.factory.storage().torrent(&torrent.record.info_hash).slots.clone());
        let at = destination.clone();
        let busy = self.busy(id).is_some();
        let found = drives::ask(&destination, move || match busy {
            true => files::reachable(&at).map(Looked::Away),
            false => look::look(&at, asked, |i| slots.parts().bytes(i), || true),
        });
        match found {
            Ok(looked) => looked,
            Err(silent) if silent.unavailable() => Some(Looked::Away(Unavailable::CantOpen { path: destination })),
            Err(_) => None,
        }
    }
}

/// What a torrent's files are busy with, so that no look tells anything of them.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Busy {
    Initializing,
    Granting,
    Replacing,
}

#[cfg(test)]
impl Busy {
    fn skipped(self) -> landing::Skipped {
        match self {
            Self::Initializing => landing::Skipped::Initializing,
            Self::Granting => landing::Skipped::Granting,
            Self::Replacing => landing::Skipped::Replacing,
        }
    }
}
