//! The actor's side of Undo ([`undo`]): what a Remove and a Delete put on the stack, and an undo
//! carried out, on its torrent's lane (`steps.rs`), side by side with other torrents'. An undo is
//! checked first (its stash readable, the destination there, no other torrent with its hash or
//! its files, something of it in the Trash or back); then what Delete moved goes back item by item
//! (`trash::put_back`, rule 9), on a blocking task the actor never waits on; then the torrent is
//! added again from its stash, under its id, and checked, or, still in the list (a Delete that failed
//! partway, #1032), is as it was before that Delete. An item already back
//! (Finder's Put Back) is left alone. A crash cuts an undo short for good: the next start drops it,
//! with the entries of its torrents (rule 9). Meanwhile an add of the same torrent waits for it:
//! it's then in the list, or the undo didn't bring it back and the add is a new one.

use std::path::PathBuf;

use anyhow::{Context, anyhow};
use librqbit::TorrentStatsState;
use proto::{AbsolutePath, CantUndo, Kept, Priority, TorrentId, UndoAction, Undoable};
use tracing::warn;

use ::undo::{StepPhase, What};

use super::super::notes::{Identity, Note};
use super::super::store::{Info, Record, RecordPhase, Saved};
use super::super::undo::{self, Back, Doing, Entry, Source, Stash};
use super::super::{Failure, Fetched, bitv, files, notes, prepare};
use super::steps::{Ended, Over};
use super::work::TaskEnd;
use super::{Actor, Event, Observation, Phase, Polled, PutBack, Torrent, Trashed, lib, trash};

impl Actor {
    /// Records where an item of torrent `id`'s Delete went, as it goes (each move is reported twice:
    /// as it goes, and with the rest at the end).
    pub(super) fn went(&mut self, id: TorrentId, moved: Trashed) {
        if self.torrents.get_mut(&id).is_some_and(|t| t.record.phase.went(moved)) {
            self.save();
        }
    }

    /// Records every move a trashing reported so far; then `message`.
    pub(super) fn went_so_far<T>(&mut self, message: T) -> T {
        while let Ok((id, moved)) = self.work.went.try_recv() {
            self.went(id, moved);
        }
        message
    }

    /// Ends torrent `id`'s Delete, step `seq` (none: one a start finishes on its own, rule 10): taken
    /// off the list once all of it went. Either way what it moved can be undone, once it `moved`
    /// something, but a start's, which a crash cut short (rule 9): the torrent comes back as it was
    /// before this Delete, partly deleted if one before it failed, with what that one `kept` (#1032).
    /// Nothing moved, the step is gone.
    /// Its step over, for its client to hear how it went (none without a step); and how taking it
    /// off the list went.
    pub(super) async fn delete_ended(
        &mut self,
        id: TorrentId,
        moved: bool,
        seq: Option<u64>,
        kept: Vec<Kept>,
    ) -> (Option<Ended>, Result<(), Failure>) {
        let Some(torrent) = self.torrents.get(&id) else {
            return (seq.map(|seq| self.end(seq, id, Over::Action(None))), Ok(()));
        };
        let deleted = torrent.lifecycle.phase == Phase::Deleted;
        let (hash, name) = (torrent.record.info_hash.clone(), name_of(torrent));
        let saved = Some(torrent.kept());
        let pieces = self.pieces(id);
        // Taken off the list, it changed something even with nothing to move (#190): undone, it's
        // back as a Remove's would be.
        let undoable = saved.as_ref().filter(|s| deleted || (moved && !s.phase.trashed().is_empty()));
        let entry = match undoable.map(|s| (s, s.phase.stash().cloned())) {
            None => None,
            Some((_, None)) => {
                warn!(id, "nothing kept of the torrent to add it again: its Delete can't be undone");
                None
            }
            Some((saved, Some(stash))) => {
                let put_back = saved.phase.trashed().to_vec();
                let back = match deleted {
                    true => Back::Gone {
                        saved: Saved { phase: saved.phase.failed_before(kept), ..saved.clone() },
                        source: Source::Stash(stash),
                    },
                    false => Back::InList { kept },
                };
                let listed = seq.and_then(|seq| self.action_part(seq, id)?.listed.clone());
                Some(Entry { action: UndoAction::Delete, name, info_hash: hash, id, back, put_back, listed })
            }
        };
        // Written ahead: what brings it back is kept before its record goes.
        let ended = match (&entry, seq) {
            (Some(entry), Some(seq)) => Some(self.end(seq, id, Over::Action(Some(entry.clone())))),
            (None, Some(seq)) => Some(self.end(seq, id, Over::Action(None))),
            (_, None) => None,
        };
        // As if the process died here: its step ended, its row not gone.
        #[cfg(test)]
        if deleted && let Some(crashed) = self.hooks.crash_taking_off.take() {
            self.session.stop().await;
            self.hooks.killed = true;
            crashed.store(true, std::sync::atomic::Ordering::SeqCst);
            return (ended, Ok(()));
        }
        if deleted {
            if let Err(e) = self.take_off_list(id).await {
                return (ended, Err(e.into()));
            }
            if let Some(Entry { back: Back::Gone { source: Source::Stash(stash), .. }, .. }) = &entry {
                self.wait_for_stash(stash, pieces).await;
            }
        }
        (ended, Ok(()))
    }

    /// Remove, step `seq`: takes torrent `id` off the list, and what adds it again ends the step,
    /// as undoing `action` (a Delete of one without files is a Remove): the step over, for its client
    /// to hear how taking it off went.
    pub(super) async fn remove(&mut self, id: TorrentId, action: UndoAction, seq: u64) -> (Ended, anyhow::Result<()>) {
        // librqbit stops writing first, so the files are kept aside as they'll stay, with the
        // pieces it has.
        self.stop_writing(id).await;
        let listed = self.action_part(seq, id).and_then(|r| r.listed.clone());
        let entry = self.removal(id).map(|entry| Entry { action, listed, ..entry });
        // Written ahead: what brings it back is kept before its record goes.
        let ended = match &entry {
            Some(entry) => self.end(seq, id, Over::Action(Some(entry.clone()))),
            None => self.end(seq, id, Over::Action(None)),
        };
        let record = self.torrents.get(&id).map(|t| t.record.clone());
        let taken = self.take_off_for(id, entry.as_ref()).await;
        // A Remove deletes its stubs (rule 6): Phantom's own, they go with it; its undo checks what they held.
        if let Some(record) = record.filter(|_| action == UndoAction::Remove && taken.is_ok()) {
            // After any write into one that its drive doesn't answer (#1116).
            let destination = record.destination.clone();
            super::drives::tell(&destination, move || {
                record.stubs.iter().for_each(|&i| super::delete_stub(&record, i));
                super::drop_unrecorded_stubs(&record);
            });
        }
        (ended, taken)
    }

    /// Stops librqbit running torrent `id`, and what its files are granted for: what that made is noted, for what's kept.
    async fn stop_writing(&mut self, id: TorrentId) {
        self.drop_grant(id);
        if let Some(lib::Lib::In(handle)) = self.torrents.get(&id).map(|t| &t.lib)
            && matches!(handle.stats().state, TorrentStatsState::Live)
            && let Err(e) = self.session.pause(handle).await
        {
            warn!(id, error = %e, "failed to stop the torrent before removing it");
        }
    }

    /// Takes torrent `id` off the list, `entry` undoing it: a stash made for it holds what librqbit
    /// saves as it drops the torrent.
    async fn take_off_for(&mut self, id: TorrentId, entry: Option<&Entry>) -> anyhow::Result<()> {
        let pieces = self.pieces(id);
        self.take_off_list(id).await?;
        if let Some(Entry { back: Back::Gone { saved, source: Source::Stash(stash) }, .. }) = entry
            && saved.phase.stash() != Some(stash)
        {
            self.wait_for_stash(stash, pieces).await;
        }
        Ok(())
    }

    /// What undoes torrent `id`'s Remove: its record, and its stash (the one its Delete made, if
    /// one did), or its magnet link without info.
    fn removal(&self, id: TorrentId) -> Option<Entry> {
        let torrent = self.torrents.get(&id)?;
        let record = &torrent.record;
        let source = match (record.phase.stash(), record.info.is_some()) {
            (Some(stash), _) => Source::Stash(stash.clone()),
            (None, true) => Source::Stash(self.stash_of(id)?),
            (None, false) => Source::Magnet(proto::magnet(&record.info_hash, torrent.name().as_deref(), &record.trackers)),
        };
        let back = Back::Gone { saved: torrent.kept(), source };
        Some(Entry {
            action: UndoAction::Remove,
            name: name_of(torrent),
            info_hash: record.info_hash.clone(),
            id,
            back,
            put_back: Vec::new(),
            listed: None,
        })
    }

    /// Keeps torrent `id` aside: its .torrent, from its record, and the pieces librqbit saved of it.
    pub(super) fn stash_of(&self, id: TorrentId) -> Option<Stash> {
        let record = &self.torrents.get(&id)?.record;
        let info = record.info.as_ref()?;
        undo::stash(&self.data_dir, &record.info_hash, &info.bytes)
            .inspect_err(|e| warn!(id, error = %e, "failed to keep the torrent aside for Undo"))
            .ok()
    }

    /// How many pieces librqbit has of torrent `id`, at least: none while it checks; while it
    /// resumes, those it was added back with.
    pub(super) fn pieces(&self, id: TorrentId) -> u64 {
        let Some(torrent) = self.torrents.get(&id) else { return 0 };
        let handle = match &torrent.lib {
            lib::Lib::In(handle) => handle,
            lib::Lib::Resuming(_) | lib::Lib::Rechecking(_) | lib::Lib::Opening(_) => {
                let saved = bitv::path(&self.session_folder(), &torrent.record.info_hash);
                return std::fs::read(saved).map_or(0, |bits| bitv::pieces(&bits));
            }
            lib::Lib::Adding(_) | lib::Lib::Out => return 0,
        };
        let stats = handle.stats();
        let Some(info) = &torrent.record.info else { return 0 };
        if matches!(stats.state, TorrentStatsState::Initializing { .. }) {
            return 0;
        }
        bitv::pieces_in(stats.progress_bytes, info.piece_length)
    }

    /// Waits for librqbit's last save of the pieces, into the stash it shares a file with.
    async fn wait_for_stash(&self, stash: &Stash, pieces: u64) {
        if stash.bitv().exists() {
            bitv::wait_for(&[(stash.bitv(), pieces)]).await;
        }
    }

    /// Starts undo step `seq`, of action `of`, `entry`: checked first, then carried out item by item
    /// (ADR 0015). Refused, it's over and its client hears why.
    pub(super) async fn start_undo(&mut self, seq: u64, of: u64, entry: Entry) {
        let id = entry.id;
        // A Rename's renames it back, as a Rename does (#331), from whatever name it has (#1032):
        // nothing to put back from the Trash. One under that name already is done.
        if let Back::Renamed { name, placed } = &entry.back {
            let (name, placed) = (name.clone(), placed.clone());
            let record = self.torrents.get(&id).map(|t| &t.record);
            let named = record.and_then(|r| r.disk_name()).as_deref() == Some(name.as_str());
            let back = record.is_some_and(|r| placed.iter().all(|(i, p)| r.layout.get(i) == p.as_ref()));
            if named && back {
                return self.undo_ended(seq, id, Ok((entry.undoable(of), Vec::new())));
            }
            return self.start_rename(id, name, None, placed, super::moving::StepOf::Undo { seq, of, entry }).await;
        }
        // A Place's places them back, as a Place does (#358), from wherever they are (#1032), judged
        // on the record's map, not the disk: one whose files are there already is done. A torrent not in
        // the list has no map: the Place refuses it.
        if let Back::Placed { was } = &entry.back {
            let layout = self.torrents.get(&id).map(|t| &t.record.layout);
            if layout.is_some_and(|layout| was.iter().all(|(i, p)| layout.get(i) == p.as_ref())) {
                return self.undo_ended(seq, id, Ok((entry.undoable(of), Vec::new())));
            }
            let was = was.clone();
            return self.start_place(id, was, None, super::moving::StepOf::Undo { seq, of, entry }).await;
        }
        // A priority change's sets the priorities back, as the command does (#1032): nothing to put back
        // from the Trash, and nothing waits for the torrent to start.
        if let Back::Priorities { previous } = &entry.back {
            let answer = self.priorities_back(id, previous).await.map(|()| (entry.undoable(of), Vec::new()));
            let answer = answer.map_err(|why| refused(entry.undoable(of), why));
            let over = Over::Undo(match &answer {
                Ok(_) => Ok(Vec::new()),
                Err(failure) => Err(failure.cant_undo()),
            });
            let ended = self.end(seq, id, over);
            return self.answer_step(ended, super::steps::Outcome::Undone(answer));
        }
        // Kept for it from before it's checked till it's over, whatever comes meanwhile (#371).
        self.reserve(&entry);
        // A file its storage made since it last asked (a stub a write made of a trashed file) is
        // noted first: else it's taken for a person's.
        self.note_made(id);
        if let Err(why) = self.can_undo(&entry) {
            return self.undo_ended(seq, id, Err(refused(entry.undoable(of), why)));
        }
        self.save_undo();
        self.put_back(seq, id);
    }

    /// Undo step `seq`'s part on torrent `id`: the action it's of, and what it puts back.
    fn undoing(&self, seq: u64, id: TorrentId) -> Option<(u64, Entry)> {
        match &self.steps.machine().step(seq)?.what {
            What::Undo { of, parts } => Some((*of, parts.get(&id)?.doing()?.clone())),
            What::Action(_) | What::Command(_) => None,
        }
    }

    /// Undo step `seq` is over, carried out or not: its client hears how it went, and its lanes go on.
    /// Its torrent back to run but not started yet (librqbit reading the pieces it saved, or a file
    /// busy), it's over once the torrent starts ([`Actor::end_started`]): a command meanwhile is
    /// refused as it's being put back, so none overtakes the start (#468's review), which makes a
    /// file deleted by hand again (#374).
    pub(super) fn undo_ended(&mut self, seq: u64, id: TorrentId, answer: Result<(Undoable, Vec<proto::InTrash>), Failure>) {
        if let Ok(back) = &answer
            && !self.ending()
            && self.start_put_off(id)
        {
            self.work.put_off(seq, id, back.clone());
            return;
        }
        // Failed for no reason of Undo's: still refused, with the failure as its reason (#200).
        let over = Over::Undo(match &answer {
            Ok((_, stayed)) => Ok(stayed.clone()),
            Err(failure) => Err(failure.cant_undo()),
        });
        let ended = self.end(seq, id, over);
        self.release_place(id);
        self.answer_step(ended, super::steps::Outcome::Undone(answer));
        // A test's Pause, as a client's sent right after the put-back: next in the inbox.
        #[cfg(test)]
        if self.hooks.pause_once_back == Some(id)
            && let Some(inbox) = self.inbox.upgrade()
        {
            self.hooks.pause_once_back = None;
            let (reply, _) = tokio::sync::oneshot::channel();
            let _ = inbox.try_send(super::Message::Command { ids: vec![id], command: proto::TorrentCommand::Pause, reply });
        }
    }

    /// The undos' parts held for their torrent's start (`undo_ended`) that it no longer waits for:
    /// started, or not to start any more (paused by its lifecycle, Missing files, out of reach);
    /// every one once a stop has begun.
    pub(super) fn end_started(&mut self) {
        let over: Vec<(u64, TorrentId)> = self.work.put_off_parts().filter(|(_, id)| self.ending() || !self.start_put_off(*id)).collect();
        for (seq, id) in over {
            if let Some(back) = self.work.started(seq, id) {
                self.undo_ended(seq, id, Ok(back));
            }
        }
    }

    /// Torrent `id`, which an undo had added again, wasn't, for `failure`: the undo is refused, and a torrent it brought
    /// back to the list is off it again ([`Actor::add_back`]).
    pub(super) fn not_put_back(&mut self, id: TorrentId, failure: &Failure) {
        let Some((seq, _)) = self.work.put_off_parts().find(|(_, of)| *of == id) else { return };
        let Some((of, entry)) = self.undoing(seq, id) else { return };
        if !matches!(entry.back, Back::Gone { .. } | Back::InList { .. }) || self.work.started(seq, id).is_none() {
            return;
        }
        if matches!(entry.back, Back::Gone { .. }) {
            self.torrents.remove(&id);
            self.save();
        }
        let why = failed(failure, |detail| CantUndo::AddFailed { detail });
        self.undo_ended(seq, id, Err(refused(entry.undoable(of), why)));
    }

    /// Whether `entry` can be undone now: found before anything moves.
    fn can_undo(&self, entry: &Entry) -> Result<(), CantUndo> {
        let kept = match &entry.back {
            Back::Gone { source: Source::Stash(stash), .. } => Some(stash),
            Back::Gone { source: Source::Magnet(_), .. }
            | Back::InList { .. }
            | Back::Files { .. }
            | Back::Renamed { .. }
            | Back::Placed { .. }
            | Back::Priorities { .. } => None,
        };
        if kept.is_some_and(|stash| !stash.readable()) {
            return Err(CantUndo::NotKept);
        }
        let in_list = self.by_hash(&entry.info_hash);
        let destination = match &entry.back {
            Back::Gone { .. } if in_list.is_some() => return Err(CantUndo::InList),
            Back::Gone { saved, .. } => {
                if let Some(why) = self.another_has(entry) {
                    return Err(why);
                }
                // Before anything goes back: an older build took one with no place in its destination (#1426).
                if let Some(record) = self.coming(entry)
                    && let Some(Err(detail)) = record.info.as_ref().map(|info| info.usable(record.place_by(info)))
                {
                    return Err(CantUndo::Failed { detail });
                }
                Some(saved.destination.clone())
            }
            // Its torrent is in the list, the same one (added again since is another), and one trashing
            // files would do something to now.
            Back::Files { previous, .. } => {
                let there = in_list.filter(|t| t.record.id == entry.id);
                ::undo::files_back(there.map(|t| &t.lifecycle))?;
                // Its chain broken (#1032): a newer undo of it (a Rename's, a Place's) was refused, so
                // its files' paths aren't the ones they went to the Trash from any more, and those may
                // be in the person's folder now. Their own paths: one stubbed since it went is still at
                // its path to the person.
                let paths = there.map(|t| t.record.own_paths()).unwrap_or_default();
                if previous.iter().any(|(i, _, path)| paths.get(*i) != Some(path)) {
                    return Err(CantUndo::Changed);
                }
                in_list.map(|t| t.record.destination.clone())
            }
            Back::InList { .. } => match self.torrents.get(&entry.id).map(|t| (&t.lifecycle.phase, &t.record)) {
                None => return Err(CantUndo::NotInList),
                Some((Phase::DeleteFailed { away: Some(reason), .. }, _)) => return Err(CantUndo::Destination { reason: reason.clone() }),
                Some((Phase::DeleteFailed { away: None, .. }, record)) => {
                    if let Some(why) = self.another_has(entry) {
                        return Err(why);
                    }
                    Some(record.destination.clone())
                }
                // Only a Delete tried again takes a partly deleted torrent elsewhere in the list.
                Some((_, _)) => return Err(CantUndo::Deleting),
            },
            // Renamed back as a Rename is (`start_undo`), never put back from the Trash.
            Back::Renamed { .. } | Back::Placed { .. } | Back::Priorities { .. } => in_list.map(|t| t.record.destination.clone()),
        };
        // Without one, nothing says which folders it may make.
        let Some(destination) = destination else { return Err(CantUndo::NoDestination) };
        if let Some(reason) = files::unavailable(&destination) {
            return Err(CantUndo::Destination { reason });
        }
        // Refused only when nothing is in the Trash nor back (ADR 0015, Q1): else what's emptied
        // from it stays gone, and the rest comes back.
        let gone = |t: &Trashed| matches!(trash::judge(t, &destination), (::undo::TrashSpot::Gone, at) if at != ::undo::AtPath::Same);
        if let Some(first) = entry.put_back.first()
            && entry.put_back.iter().all(gone)
        {
            return Err(CantUndo::NotInTrash { path: absolute(first.from.clone()) });
        }
        Ok(())
    }

    /// The record of the torrent `entry`, a Remove or a Delete, brings back: none of a magnet without
    /// info, which has no files.
    fn coming(&self, entry: &Entry) -> Option<Record> {
        match &entry.back {
            Back::Gone { saved, source: Source::Stash(stash) } => {
                let info = Info::parse(&stash.torrent().ok()?).ok()?;
                Some(Record::parse(&entry.info_hash, saved.clone(), Some(info)))
            }
            Back::InList { .. } => Some(self.torrents.get(&entry.id)?.record.clone()),
            Back::Gone { source: Source::Magnet(_), .. }
            | Back::Files { .. }
            | Back::Renamed { .. }
            | Back::Placed { .. }
            | Back::Priorities { .. } => None,
        }
    }

    /// Keeps the place `entry` puts its torrent's files back to for its undo ([`super::super::places`]).
    fn reserve(&mut self, entry: &Entry) {
        if let Some(record) = self.coming(entry) {
            let items = entry.put_back.iter().map(|t| t.from.clone()).collect();
            self.places.reserve(entry.id, entry.name.clone(), record.paths(), items);
        }
    }

    /// Why `entry`, a Remove or a Delete, can't bring its torrent back for another in the list that
    /// has its files now (#371): at its paths, however spelled or reached, where a Move of it under way
    /// takes them, or where an undo that began before is bringing it back. Move's own rule for another
    /// torrent's place (`moving::anothers`, `Actor::others_files`), so two listed torrents never get to
    /// write the same files. Nothing is touched: the other torrent isn't checked, paused or
    /// restarted, and nothing at its place is written.
    fn another_has(&self, entry: &Entry) -> Option<CantUndo> {
        let record = self.coming(entry)?;
        let files = super::moving::inside(&record);
        let (clash, other) = super::super::moving::anothers(&record.destination, &files, self.others_files(entry.id))?;
        let name = self.torrents.get(&other).map(name_of).or_else(|| self.places.name(other))?;
        // Kept in the refusal: the step is dropped, and this is all that's left of a torrent off the
        // list to add again. Its info's own name, as the app's Copy magnet link has it, not one a
        // Rename gave it.
        let off = matches!(entry.back, Back::Gone { .. }) && self.by_hash(&entry.info_hash).is_none();
        let magnet = off.then(|| proto::magnet(&entry.info_hash, record.name.as_deref(), &record.trackers));
        Some(CantUndo::AnotherHasFiles { other: proto::Named { id: other, name }, path: absolute(clash), magnet })
    }

    /// What `entry`'s undo puts back from the Trash. A Delete's: every item its torrent's Deletes moved,
    /// but those a failed one before it still puts back, on the stack or waiting its turn (#1032).
    pub(super) fn items(&self, entry: &Entry) -> Vec<Trashed> {
        let mut items = match (&entry.back, self.torrents.get(&entry.id)) {
            (Back::InList { .. }, Some(torrent)) => torrent.record.phase.trashed().to_vec(),
            _ => entry.put_back.clone(),
        };
        if entry.action == UndoAction::Delete {
            let failed = |e: &&Entry| e.id == entry.id && *e != entry && matches!(e.back, Back::InList { .. });
            for older in undo::entries(self.steps.machine()).filter(failed) {
                items.retain(|t| !older.put_back.contains(t));
            }
        }
        items
    }

    /// The record `entry`'s torrent comes back with, its `items` ([`Actor::items`]) back: a Remove's or a
    /// Delete's, as it was before it. A Delete tried again leaves it partly deleted, as the one that
    /// failed before it did, while that one still has items to put back; else it's whole.
    pub(super) fn comes_back(&self, entry: &Entry, items: &[Trashed]) -> Option<Saved> {
        let saved = match &entry.back {
            Back::Gone { saved, .. } => saved.clone(),
            Back::InList { kept } => {
                let record = self.torrents.get(&entry.id)?.record.saved();
                Saved { phase: record.phase.failed_before(kept.clone()), ..record }
            }
            Back::Files { .. } | Back::Renamed { .. } | Back::Placed { .. } | Back::Priorities { .. } => return None,
        };
        Some(Saved { phase: saved.phase.clone().comes_back(items, entry.action == UndoAction::Delete), ..saved })
    }

    /// The undo of a Delete of torrent `id` that failed partway, its files back: it's as `saved` says.
    /// Whole, it's added to librqbit again with the pieces it had when it was kept aside, as one that
    /// left is ([`Actor::add_back`]).
    async fn in_list_back(&mut self, id: TorrentId, saved: Saved) -> Result<(), Failure> {
        let kept = match &saved.phase {
            RecordPhase::DeleteFailed { kept, .. } => kept.clone(),
            RecordPhase::Whole { .. } | RecordPhase::Deleting { .. } => Vec::new(),
        };
        if kept.is_empty() {
            let pieces = self.pieces(id);
            self.take_out(id).await?;
            let stash =
                self.torrents.get(&id).and_then(|t| t.record.phase.stash().cloned()).context("a failed Delete kept its torrent aside")?;
            self.wait_for_stash(&stash, pieces).await;
            let session = self.session_folder();
            let torrent = self.torrents.get(&id).context("taken out, it's still in the list")?;
            had_back(&session, &torrent.record, &stash);
        } else if self.torrents.get_mut(&id).is_some_and(|t| t.record.phase.put_back(saved.phase.trashed().to_vec())) {
            self.save();
        }
        self.event(id, Event::Observed(Observation::PutBack { kept })).await
    }

    /// Starts putting back what step `seq`'s undo puts back, item by item ([`trash::put_back`]).
    fn put_back(&mut self, seq: u64, id: TorrentId) {
        let Some((_, entry)) = self.undoing(seq, id) else { return };
        let destination = match &entry.back {
            Back::Gone { saved, .. } => Some(saved.destination.to_path_buf()),
            Back::InList { .. } | Back::Files { .. } | Back::Renamed { .. } | Back::Placed { .. } | Back::Priorities { .. } => {
                self.by_hash(&entry.info_hash).map(|t| t.record.destination.to_path_buf())
            }
        };
        let clear = self.clearing(&entry);
        let (items, trash) = (self.items(&entry), self.trash.clone());
        self.work.tasks.spawn_blocking(move || {
            let stays = |detail: &str| {
                items.iter().map(|t| (t.clone(), ::undo::Item::Stays(proto::Stayed::Failed { detail: detail.into() }))).collect()
            };
            // Checked before it started.
            let Some(destination) = destination else { return TaskEnd::PutBack(seq, id, stays("no destination")) };
            let put = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| trash::put_back(&items, &destination, &trash, &clear)));
            TaskEnd::PutBack(seq, id, put.unwrap_or_else(|_| stays("putting back stopped")))
        });
    }

    /// How the undo under way's put-back went, item by item: the torrent is added again, or a Move to
    /// Trash's files get their priorities again; then it's checked, but a Remove's. What stayed in
    /// the Trash is in its answer. Either way it's off the stack.
    pub(super) async fn put_back_ended(&mut self, seq: u64, id: TorrentId, put: PutBack) {
        let Some((of, entry)) = self.undoing(seq, id) else { return };
        let stayed: Vec<proto::InTrash> = put
            .iter()
            .filter_map(|(t, item)| match item {
                ::undo::Item::Stays(why) => Some(proto::InTrash { path: absolute(t.from.clone()), why: why.clone() }),
                ::undo::Item::PutBack | ::undo::Item::LeftAlone | ::undo::Item::Merge => None,
            })
            .collect();
        let tried: Vec<Trashed> = put.iter().map(|(t, _)| t.clone()).collect();
        // What's at its path now is the item that went: put back, left alone, or merged into.
        let back: Vec<Trashed> = put.into_iter().filter(|(_, item)| !matches!(item, ::undo::Item::Stays(_))).map(|(t, _)| t).collect();
        let checked = !entry.put_back.is_empty();
        // As they were when it began: an older entry may have left the stack meanwhile.
        let comes_back = self.comes_back(&entry, &tried);
        let added = match &entry.back {
            Back::Gone { .. } | Back::InList { .. } => match (comes_back, &entry.back) {
                (Some(saved), Back::Gone { source, .. }) => self.add_back(entry.id, &entry.info_hash, saved, source.clone()).await,
                (Some(saved), _) => self.in_list_back(entry.id, saved).await,
                (None, _) => Err(anyhow!("its torrent isn't in the list any more").into()),
            },
            Back::Renamed { .. } | Back::Placed { .. } | Back::Priorities { .. } => {
                Err(anyhow!("a Rename's, a Place's or a priority change's undo puts nothing back from the Trash").into())
            }
            Back::Files { previous, notes } => {
                let restored = self.restore_priorities(entry.id, previous, &entry.put_back, &back).await;
                if restored.is_ok() {
                    self.noted_again(entry.id, previous, notes);
                }
                restored
            }
        };
        // Every undo with items is checked afterwards (rule 9); a Remove's, which put nothing back,
        // follows the start's rule (`add_back`).
        if added.is_ok() && checked {
            self.files_back(entry.id).await;
        }
        let answer = added.map(|()| (entry.undoable(of), stayed)).map_err(|failure| {
            let why = match &entry.back {
                Back::Files { .. } => failed(&failure, |detail| CantUndo::PriorityFailed { detail }),
                Back::Gone { .. } | Back::InList { .. } => failed(&failure, |detail| CantUndo::AddFailed { detail }),
                Back::Renamed { .. } | Back::Placed { .. } | Back::Priorities { .. } => failure.cant_undo(),
            };
            refused(entry.undoable(of), why)
        });
        self.undo_ended(seq, id, answer);
    }

    /// What a Move to Trash's undo, `entry`, does with a path an item would go back to that's taken
    /// (#1032): a file there that its torrent's note names (a new copy Phantom made since, or one a
    /// Check vouched for) goes to the Trash first, closed as it goes, as a Move to Trash takes it
    /// (`Storage::take`); then the item goes back. Why not, if it didn't go. Anything else there, the person's,
    /// stays, and so does the item (rule 1). Without room in the Trash for all of them none goes. Any other undo clears
    /// nothing.
    fn clearing(&self, entry: &Entry) -> impl Fn(&std::path::Path) -> Result<(), proto::Stayed> + Send + 'static + use<> {
        let torrent = self.by_hash(&entry.info_hash).filter(|t| t.record.id == entry.id && matches!(entry.back, Back::Files { .. }));
        let ours: Vec<(usize, PathBuf, Identity)> = torrent.map_or_else(Vec::new, |t| {
            let paths = t.record.own_paths();
            let noted = |i: usize, path: &PathBuf| t.record.notes.get(&i).and_then(|n| Identity::at(path).filter(|at| n.file.is(at)));
            let back: std::collections::BTreeSet<&PathBuf> = entry.put_back.iter().map(|item| &item.from).collect();
            let in_the_way = paths.iter().enumerate().filter(|(_, path)| back.contains(path));
            in_the_way.filter_map(|(i, path)| Some((i, path.clone(), noted(i, path)?))).collect()
        });
        let location = torrent.and_then(|t| t.record.location()).unwrap_or_default();
        let (hash, storage, trash) = (entry.info_hash.clone(), self.factory.storage().clone(), self.trash.clone());
        let room = std::cell::OnceCell::new();
        move |path: &std::path::Path| {
            let Some((i, path, seen)) = ours.iter().find(|(_, p, _)| p == path) else { return Err(proto::Stayed::Taken) };
            // Still the one noted: nothing else is ever taken for it.
            if !Identity::at(path).is_some_and(|now| seen.is(&now)) {
                return Err(proto::Stayed::Taken);
            }
            if room.get_or_init(|| trash.room(&ours.iter().map(|(_, path, _)| path.clone()).collect::<Vec<_>>()))
                == &Err(proto::KeptWhy::OverLimit)
            {
                return Err(proto::Stayed::OverLimit);
            }
            let plan = trash::Plan { location: location.clone(), items: vec![path.clone()] };
            let carried = storage.take(&hash, &plan, &[(*i, path.clone())], &trash, |_| (), &std::sync::atomic::AtomicBool::new(false));
            if carried.moved.is_empty() { Err(proto::Stayed::Taken) } else { Ok(()) }
        }
    }

    /// A priority change's undo (#1032): each of torrent `id`'s files `previous` names set back to the
    /// priority it had, those Off first, as the person's command sets it. Refused, before anything is
    /// set, as changed when a file it sets Normal has a file at its path that no note of the torrent
    /// names, the person's: it never reaches Replace.
    async fn priorities_back(&mut self, id: TorrentId, previous: &[(usize, Priority)]) -> Result<(), CantUndo> {
        let torrent = self.torrents.get(&id).ok_or(CantUndo::NotInList)?;
        let paths = torrent.record.own_paths();
        let theirs = |i: usize| {
            let at = paths.get(i).and_then(|p| Identity::at(p));
            at.is_some_and(|at| !torrent.record.notes.get(&i).is_some_and(|n| n.file.is(&at)))
        };
        if previous.iter().any(|&(i, p)| p.gets() && !torrent.record.gets(i) && theirs(i)) {
            return Err(CantUndo::Changed);
        }
        for priority in Priority::ALL.into_iter().rev() {
            let files: Vec<usize> = previous.iter().filter(|(_, p)| *p == priority).map(|(i, _)| *i).collect();
            if files.is_empty() {
                continue;
            }
            self.command(id, proto::TorrentCommand::SetPriority { files, priority })
                .await
                .map_err(|failure| failed(&failure, |detail| CantUndo::PriorityFailed { detail }))?;
        }
        Ok(())
    }

    /// A Move to Trash's undo put its files back: each that's the file that went, `previous` by index and
    /// path, has its note `notes` again (#374), so the check takes it for the torrent's as it was.
    fn noted_again(&mut self, id: TorrentId, previous: &[(usize, Priority, PathBuf)], notes: &std::collections::BTreeMap<usize, Note>) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        let back = |i: usize, path: &std::path::Path| notes.get(&i).filter(|n| Identity::at(path).is_some_and(|at| n.file.is(&at)));
        let again: Vec<(usize, Note)> = previous.iter().filter_map(|(i, _, path)| Some((*i, *back(*i, path)?))).collect();
        if again.is_empty() {
            return;
        }
        torrent.record.notes.extend(again);
        self.save();
    }

    /// An undo put files back (a Delete's, its torrent added again; a Move to Trash's, their
    /// priorities restored): the torrent is checked (rule 9); a torrent Unchecked is left so, as
    /// nothing is known of its files either way, and so is one still partly deleted. The check isn't the person's: a file gone since,
    /// emptied from the Trash, is Missing files (#757, #688).
    async fn files_back(&mut self, id: TorrentId) {
        let left = |p: &Phase| p.unchecked() || matches!(p, Phase::DeleteFailed { .. });
        if self.torrents.get(&id).is_none_or(|t| left(&t.lifecycle.phase)) {
            return;
        }
        self.unasked = true;
        let checked = self.command(id, proto::TorrentCommand::Check).await;
        self.unasked = false;
        if let Err(e) = checked {
            warn!("checking torrent {id} once its files are back: {e:?}");
        }
    }

    /// A Move to Trash's undo, once its files are back: each file it put back (or found back) has the
    /// priority it had, those Off first, and so does each file the Move never moved (`items` has none
    /// for it: ⌘Z or a crash cut the Move short, or the Trash refused it). Any other, in the Trash
    /// still or gone from it, keeps the priority it has now (ADR 0015, rule 9). The torrent's
    /// lifecycle is asked as for any priority change.
    async fn restore_priorities(
        &mut self,
        id: TorrentId,
        previous: &[(usize, Priority, PathBuf)],
        items: &[Trashed],
        back: &[Trashed],
    ) -> Result<(), Failure> {
        self.event(id, super::Event::Command(proto::Action::SetPriority)).await?;
        // A file back from the Trash at its path is the torrent's file again, not its stub (rule 6).
        let returned: std::collections::BTreeSet<usize> =
            previous.iter().filter(|(_, _, path)| back.iter().any(|t| path.starts_with(&t.from))).map(|(i, _, _)| *i).collect();
        if !self.unstub(id, &returned).is_empty() {
            // Read at its path once it's added again: the check after the undo, Phantom's own.
            if let Some(torrent) = self.torrents.get_mut(&id) {
                torrent.asked = false;
            }
            self.take_out(id).await?;
        }
        // What the put-back says is back, and what never moved: a file at an emptied one's path isn't
        // it coming back.
        let at_its_path =
            |path: &PathBuf| back.iter().any(|t| path.starts_with(&t.from)) || !items.iter().any(|t| path.starts_with(&t.from));
        let put_back: std::collections::BTreeSet<usize> =
            previous.iter().filter(|(_, _, path)| at_its_path(path)).map(|(i, _, _)| *i).collect();
        for (priority, files) in restore_order(previous, at_its_path) {
            self.set_priority_back(id, &files, priority, &put_back).await?;
        }
        self.size_check(id).await;
        self.poll_torrent(id).await;
        Ok(())
    }

    /// Adds torrent `id` again under its id, with its record, from `source`: from a stash, with the
    /// pieces it had ([`had_back`]), its files compared with their notes as it's added ([`Actor::compare`]), then run as
    /// it's wanted. Failing to add it, it's not back: the list is as it was.
    async fn add_back(&mut self, id: TorrentId, hash: &str, saved: Saved, source: Source) -> Result<(), Failure> {
        self.store.ids_above(id);
        let stash = match source {
            Source::Magnet(link) => {
                let prepared = prepare(Fetched::Magnet(link), saved.destination.clone())?;
                let record = Record::parse(hash, saved, None);
                self.fetch(record, prepared.add);
                self.save();
                return Ok(());
            }
            Source::Stash(stash) => stash,
        };
        let bytes = stash.torrent()?;
        let info = Info::parse(&bytes)?;
        let phase = phase_back(&saved);
        // Its .torrent is kept with its record, at the save once it's back.
        let mut record = Record::parse(hash, saved, Some(info));
        had_back(&self.session_folder(), &record, &stash);
        // Shown with what librqbit had of each file as it left, until librqbit has it again; partly
        // in the Trash, nothing is known of it.
        let had = std::mem::take(&mut record.had);
        let polled = if matches!(phase, Phase::DeleteFailed { .. }) { Polled::default() } else { Polled::kept(&record, had) };
        let mut torrent = Torrent::new(record, phase);
        torrent.polled = polled;
        self.torrents.insert(id, torrent);
        if let Err(e) = self.carry_out(id).await {
            self.torrents.remove(&id);
            return Err(e);
        }
        self.save();
        self.poll_torrent(id).await;
        self.size_check(id).await;
        Ok(())
    }

    /// The torrents a crash left in the middle of leaving the list, found at start: one being deleted,
    /// or still listed under the id an entry brings back (a Remove's, written ahead of its record
    /// going). Their entries go (rule 9).
    pub(super) fn leaving(&self) -> std::collections::BTreeSet<TorrentId> {
        let entries = self.steps.machine().stack().iter().filter_map(|p| p.done.as_ref()).flat_map(|d| d.values());
        let named = entries.filter(|e| matches!(e.back, Back::Gone { .. }) && self.torrents.contains_key(&e.id)).map(|e| e.id);
        let deleting = self.torrents.iter().filter(|(_, t)| matches!(t.lifecycle.phase, Phase::Deleting { .. } | Phase::Deleted));
        named.chain(deleting.map(|(id, _)| *id)).collect()
    }

    /// Torrent `id`'s Delete a crash cut short, found at start: its step, if a ⌘Z was stopping it (it
    /// runs again, and is rolled back). Any other step of it ends now, with nothing to undo (rule 9),
    /// and the start finishes the Delete on its own (rule 10).
    pub(super) fn delete_cut_short(&mut self, id: TorrentId) -> Option<u64> {
        let seq = self.running_step(id, UndoAction::Delete)?;
        if self.steps.machine().step(seq).is_some_and(|s| s.phase == StepPhase::Aborting) {
            return Some(seq);
        }
        let ended = self.end(seq, id, Over::Action(None));
        self.steps.unanswered(ended);
        None
    }

    /// The actions a crash cut short, found at start, other than a Delete `run` finishes: each ends
    /// with nothing to undo (rule 9). A Rename or a Place is put back or finished from its record,
    /// as a Move is (rule 10); a Move to Trash leaves what went in the Trash, Off (ADR 0015); any
    /// other changed nothing yet.
    pub(super) fn end_cut_short(&mut self) {
        let running: Vec<(u64, TorrentId)> = self
            .steps
            .machine()
            .steps()
            .flat_map(|(seq, s)| match (&s.what, s.phase) {
                (What::Action(parts), StepPhase::Running | StepPhase::Aborting) => {
                    parts.values().filter_map(|p| p.doing()).map(|r| (seq, r.clone())).collect()
                }
                (What::Action(_), StepPhase::Queued) | (What::Undo { .. } | What::Command(_), _) => Vec::new(),
            })
            .filter(|(_, r)| {
                // Rolled back at start, by its step (`run`): the torrent is Deleting again.
                let deleting = self.torrents.get(&r.id).is_some_and(|t| matches!(t.lifecycle.phase, Phase::Deleting { .. }));
                !(r.doing == Doing::Delete && deleting)
            })
            .map(|(seq, r)| (seq, r.id))
            .collect();
        for (seq, id) in running {
            let ended = self.end(seq, id, Over::Action(None));
            self.steps.unanswered(ended);
        }
    }

    /// Keeps the stack, and lets go of the stashes and kept parts nothing names any more.
    pub(super) fn save_undo(&self) {
        if let Err(e) = undo::save(&self.data_dir, &self.steps.kept()) {
            warn!(error = %e, "failed to save the undo stack");
        }
        undo::tidy(
            &self.data_dir,
            self.steps.machine(),
            self.torrents.values().map(|t| &t.record),
            self.torrents.values().filter_map(|t| t.aside.as_ref()),
        );
        let listed = self.torrents.values().map(|t| t.record.info_hash.clone()).collect();
        self.factory.storage().keep_parts_of(self.steps.machine(), &listed);
    }
}

/// The priorities a Move to Trash's undo sets, in the order it sets them: those Off first, High
/// last, so a failure between them leaves no file downloaded that was Off. A file that isn't back
/// (`came_back` says) keeps the priority it has now: Off, or Normal again since (ADR 0015, rule 9).
fn restore_order(previous: &[(usize, Priority, PathBuf)], came_back: impl Fn(&PathBuf) -> bool) -> Vec<(Priority, Vec<usize>)> {
    Priority::ALL
        .into_iter()
        .rev()
        .map(|priority| {
            let files = previous.iter().filter(|(_, p, path)| *p == priority && came_back(path)).map(|(i, _, _)| *i).collect();
            (priority, files)
        })
        .filter(|(_, files): &(Priority, Vec<usize>)| !files.is_empty())
        .collect()
}

/// Why an undo whose files are back failed as `failure`: `half_done`, with what librqbit or the system
/// says of it, or a reason of the service's own, which clients word.
fn failed(failure: &Failure, half_done: fn(String) -> CantUndo) -> CantUndo {
    use proto::ServiceError::{AddAgainFailed, Internal};
    match failure {
        Failure::Error(Internal { detail } | AddAgainFailed { detail, .. }) => half_done(detail.clone()),
        Failure::Refused(_) | Failure::Error(_) => failure.cant_undo(),
    }
}

fn refused(undo: Undoable, why: CantUndo) -> Failure {
    Failure::Refused(proto::Refusal::Undo { undo, why })
}

fn absolute(path: PathBuf) -> AbsolutePath {
    AbsolutePath::new(path).expect("a torrent's paths are absolute")
}

/// The phase a torrent comes back in with the record `saved`.
pub(super) fn phase_back(saved: &Saved) -> Phase {
    match &saved.phase {
        RecordPhase::DeleteFailed { kept, unchecked, .. } => Phase::DeleteFailed { kept: kept.clone(), away: None, unchecked: *unchecked },
        // Its check was cancelled: back as it went, as at a restart.
        phase @ (RecordPhase::Whole { .. } | RecordPhase::Deleting { .. }) if phase.unchecked() => Phase::Unchecked,
        RecordPhase::Whole { .. } | RecordPhase::Deleting { .. } => Phase::Ready,
    }
}

/// What the torrent of `record`, kept aside as `stash`, has as it's added to librqbit again, its files back.
fn had_back(session: &std::path::Path, record: &Record, stash: &Stash) {
    // The pieces it had hold while each file it has pieces of is there; one gone, librqbit's sampling finds and then checks
    // it all: so does this, at once, and a stop before librqbit gets there leaves nothing saved that says it has that file
    // (#542). Another file than the one noted, of those it gets, has it all checked too, as the compare as it's added back
    // would ([`Actor::compare`], rule 10): told before its files are opened, so it's Checking meanwhile. Any other change is
    // the compare's to find. Every note stays, of another file than the one there too: it says which file a shared piece is
    // charged to (rule 2, #912).
    // Rule 10's row (`gate::resumes`), on what was kept aside: what it had is put back, if anything.
    let pieces = bitv::path(session, &record.info_hash);
    let another = notes::differs(&record.notes, &record.normal(), notes::at_paths(&record.paths()));
    let gone = has_one_gone(record, &stash.bitv());
    if lifecycle::gate::resumes(!another && !gone, true) {
        // Checked in full if they can't be put back.
        if let Err(e) = stash.restore_pieces(&pieces) {
            warn!(id = record.id, error = %e, "couldn't put back the pieces it had: checked in full");
            bitv::forget(&pieces);
        }
    } else {
        tracing::info!(
            id = record.id,
            another,
            gone,
            "another file is where one it gets was, or a file it has pieces of is gone: checked in full"
        );
        bitv::forget(&pieces);
    }
}

pub(super) fn name_of(torrent: &Torrent) -> String {
    torrent.name().unwrap_or_else(|| torrent.record.info_hash.clone())
}

/// Whether `saved`, the pieces `record`'s torrent had, holds a piece of a file that isn't at its path: nothing is there, or
/// a folder or a link.
fn has_one_gone(record: &Record, saved: &std::path::Path) -> bool {
    let (Some(info), Ok(bits)) = (&record.info, std::fs::read(saved)) else { return false };
    let lens: Vec<u64> = info.files.iter().map(|f| f.len).collect();
    let had = bitv::file_progress(&bits, &lens, info.piece_length);
    record.paths().iter().zip(had).any(|(path, had)| had > 0 && Identity::at(path).is_none())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        /// For any files and any that didn't come back: each file is set at most once, those Off before
        /// the others, and a file that didn't come back is never set (it keeps the priority it has).
        #[test]
        fn priorities_are_restored_off_first_and_never_for_a_file_that_didnt_come_back(
            files in prop::collection::vec((prop::sample::select(Priority::ALL.to_vec()), any::<bool>()), 0..8),
        ) {
            let previous: Vec<(usize, Priority, PathBuf)> = files
                .iter()
                .enumerate()
                .map(|(i, (priority, _))| (i, *priority, PathBuf::from(format!("/d/{i}"))))
                .collect();
            let back = |path: &PathBuf| files[path.to_string_lossy()[3..].parse::<usize>().unwrap()].1;
            let order = restore_order(&previous, back);
            let set: Vec<(Priority, usize)> = order.iter().flat_map(|(p, fs)| fs.iter().map(move |f| (*p, *f))).collect();
            // Off before the others.
            let firsts: Vec<Priority> = set.iter().map(|(p, _)| *p).collect();
            prop_assert!(!firsts.windows(2).any(|w| w[0].gets() && !w[1].gets()));
            for (p, f) in &set {
                prop_assert_eq!(*p, previous[*f].1);
                prop_assert!(files[*f].1, "a file that didn't come back is never set");
            }
            prop_assert_eq!(set.len(), files.iter().filter(|(_, back)| *back).count());
        }
    }
}
