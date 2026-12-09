//! The actor's side of Undo ([`undo`]): what a Remove and a Delete put on the stack, and an undo
//! carried out, on its torrent's lane (`steps.rs`), side by side with other torrents'. An undo is
//! checked first (its stash readable, the destination there, no other torrent with its hash or
//! its files, something of it in the Trash or back); then a torrent still in the list (a partial
//! Delete) is taken out, so every undo brings back one that left; then what Delete moved goes
//! back item by item (`trash::put_back`, rule 9), on a blocking task the actor never waits on;
//! then the torrent is added again from its stash, under its id, and checked. Each step is safe to
//! run again: an undo a crash cut short is back on the stack (ADR 0015), and ⌘Z finds what's back
//! and leaves it alone. Meanwhile an add of the same torrent waits for it: it's then in the list,
//! or the undo didn't bring it back and the add is a new one.

use std::path::PathBuf;

use anyhow::{Context, anyhow};
use librqbit::TorrentStatsState;
use proto::{AbsolutePath, CantUndo, Priority, TorrentId, UndoAction, Undoable};
use tracing::warn;

use ::undo::{StepPhase, What};

use super::super::notes::{self, Identity, Note};
use super::super::store::{Info, Record, Saved};
use super::super::undo::{self, Back, Entry, Source, Stash};
use super::super::{Failure, Fetched, bitv, files, prepare};
use super::steps::{Ended, Over};
use super::{Actor, Phase, Polled, PutBack, State, Torrent, Trashed, lib, seeding, trash};

impl Actor {
    /// Records where an item of torrent `id`'s Delete went, as it goes (each move is reported twice:
    /// as it goes, and with the rest at the end). Two of the same path are two items: a file a
    /// partial Delete moved, and the one written there by hand that a Delete again moved (#677).
    pub(super) fn went(&mut self, id: TorrentId, moved: Trashed) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        if !torrent.record.trashed.contains(&moved) {
            torrent.record.trashed.push(moved);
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

    /// Ends torrent `id`'s Delete, step `seq` (none: one ended at a start that no step on the stack
    /// is running for): taken off the list once all of it went. Either way what it moved can be
    /// undone, once it `moved` something: the torrent comes back as it was before its first Delete,
    /// and a partial Delete is undone with its torrent still in the list. Nothing moved, the step is gone.
    /// Its step over, for its client to hear how it went (none without a step); and how taking it
    /// off the list went.
    pub(super) async fn delete_ended(&mut self, id: TorrentId, moved: bool, seq: Option<u64>) -> (Option<Ended>, Result<(), Failure>) {
        let Some(torrent) = self.torrents.get(&id) else {
            return (seq.map(|seq| self.end(seq, id, Over::Failed)), Ok(()));
        };
        let deleted = torrent.lifecycle.phase == Phase::Deleted;
        let (hash, name) = (torrent.record.info_hash.clone(), name_of(torrent));
        let saved = Some(torrent.kept());
        let pieces = self.pieces(id);
        // Taken off the list, it changed something even with nothing to move (#190): undone, it's
        // back as a Remove's would be.
        let undoable = saved.as_ref().filter(|s| deleted || (moved && !s.trashed.is_empty()));
        let entry = match undoable.map(|s| (s, s.stash.clone())) {
            None => None,
            Some((_, None)) => {
                warn!(id, "nothing kept of the torrent to add it again: its Delete can't be undone");
                None
            }
            Some((saved, Some(stash))) => {
                let back = match deleted {
                    true => Back::Gone { saved: whole(saved.clone()), source: Source::Stash(stash) },
                    false => Back::InList { stash },
                };
                let put_back = saved.trashed.clone();
                // Listed as before its first Delete: a partial one's, if it takes its place.
                let partial = self.steps.machine().stack().iter().filter_map(|p| p.done.as_ref()?.get(&id)).find_map(|e| match e.action {
                    UndoAction::Delete => e.listed.clone(),
                    UndoAction::Remove | UndoAction::TrashFiles { .. } | UndoAction::Rename | UndoAction::PlaceFiles { .. } => None,
                });
                let partial = partial.or_else(|| self.action_part(seq?, id)?.listed.clone());
                Some(Entry { action: UndoAction::Delete, name, info_hash: hash, id, back, put_back, listed: partial })
            }
        };
        // Ended again at a start after a crash, its entry on the stack already.
        let committed = |e: &Entry| e.id == id && e.action == UndoAction::Delete && matches!(e.back, Back::Gone { .. });
        let already =
            seq.is_none() && self.steps.machine().stack().iter().any(|p| p.done.as_ref().is_some_and(|d| d.values().any(committed)));
        // Written ahead: what brings it back is kept before its record goes.
        let ended = match (&entry, seq) {
            (Some(entry), Some(seq)) => Some(self.end(seq, id, Over::Finished(Some(entry.clone())))),
            (Some(_), None) if already => None,
            (Some(entry), None) => {
                self.commit_new(entry.clone());
                None
            }
            (None, Some(seq)) => Some(self.end(seq, id, Over::Failed)),
            (None, None) => None,
        };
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
            Some(entry) => self.end(seq, id, Over::Finished(Some(entry.clone()))),
            None => self.end(seq, id, Over::Failed),
        };
        let record = self.torrents.get(&id).map(|t| t.record.clone());
        let taken = self.take_off_for(id, entry.as_ref()).await;
        // A Remove deletes its stubs (rule 6): Phantom's own, they go with it; its undo checks what they held.
        if let Some(record) = record.filter(|_| action == UndoAction::Remove && taken.is_ok()) {
            record.stubs.iter().for_each(|&i| super::delete_stub(&record, i));
            super::drop_unrecorded_stubs(&record);
        }
        (ended, taken)
    }

    /// Stops librqbit running torrent `id`.
    async fn stop_writing(&mut self, id: TorrentId) {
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
            && saved.stash.as_ref() != Some(stash)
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
        let source = match (&record.stash, record.info.is_some()) {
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
        undo::stash(&self.data_dir, &record.info_hash, &info.bytes, &record.paths())
            .inspect_err(|e| warn!(id, error = %e, "failed to keep the torrent aside for Undo"))
            .ok()
    }

    /// How many pieces librqbit has of torrent `id`, at least: none while it checks; while it
    /// resumes, those it was added back with.
    pub(super) fn pieces(&self, id: TorrentId) -> u64 {
        let Some(torrent) = self.torrents.get(&id) else { return 0 };
        let handle = match &torrent.lib {
            lib::Lib::In(handle) => handle,
            lib::Lib::Resuming(_) => {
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
    /// (ADR 0015), which is safe to run again after a crash. Refused, it's over and its client hears why.
    pub(super) async fn start_undo(&mut self, seq: u64, of: u64, entry: Entry) {
        let id = entry.id;
        // A Rename's renames it back, as a Rename does (#331): nothing to put back from the Trash.
        // Run again after a crash that cut it short, it finds the name back, and is done.
        if let Back::Renamed { name, now } = &entry.back {
            let name = name.clone();
            let disk_name = self.torrents.get(&id).and_then(|t| t.record.disk_name());
            if disk_name.as_deref() == Some(name.as_str()) {
                return self.undo_ended(seq, id, Ok((entry.undoable(of), Vec::new())));
            }
            // Renamed since: it isn't under the name this Rename gave it.
            if disk_name.as_deref() != Some(now.as_str()) {
                return self.undo_ended(seq, id, Err(refused(entry.undoable(of), CantUndo::Moved)));
            }
            return self.start_rename(id, name, None, super::moving::StepOf::Undo { seq, of, entry }).await;
        }
        // A Place's places them back, as a Place does (#358), judged on the record's map, not the disk:
        // run again after a crash that cut it short, it finds them back, and is done.
        if let Back::Placed { was, now } = &entry.back {
            let layout = self.torrents.get(&id).map(|t| t.record.layout.clone()).unwrap_or_default();
            let at = |places: &undo::Places| places.iter().all(|(i, p)| layout.get(i) == p.as_ref());
            if at(was) {
                return self.undo_ended(seq, id, Ok((entry.undoable(of), Vec::new())));
            }
            // Placed since: a file isn't where this Place put it.
            if !at(now) {
                return self.undo_ended(seq, id, Err(refused(entry.undoable(of), CantUndo::Moved)));
            }
            let was = was.clone();
            return self.start_place(id, was, None, super::moving::StepOf::Undo { seq, of, entry }).await;
        }
        // Kept for it from before it's checked till it's over, whatever comes meanwhile (#371).
        self.reserve(&entry);
        // A file its storage made since it last asked (a stub a write made of a trashed file) is
        // noted first: else it's taken for a person's.
        self.note_made(id);
        let refused = match self.can_undo(&entry) {
            Err(why) => Some(refused(entry.undoable(of), why)),
            Ok(()) => self.take_out_for_undo(seq, &entry).await.err(),
        };
        if let Some(refused) = refused {
            return self.undo_ended(seq, id, Err(refused));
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
            && !self.ending
            && self.start_put_off(id)
        {
            self.work.starting.insert((seq, id), back.clone());
            return;
        }
        // Failed for no reason of Undo's: still refused, with the failure as its reason (#200).
        let over = match &answer {
            Ok((_, stayed)) => Over::Back(stayed.clone()),
            Err(failure) => Over::Refused(failure.cant_undo()),
        };
        let ended = self.end(seq, id, over);
        self.guard.places().release(id);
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
        let over: Vec<(u64, TorrentId)> =
            self.work.starting.keys().copied().filter(|(_, id)| self.ending || !self.start_put_off(*id)).collect();
        for (seq, id) in over {
            if let Some(back) = self.work.starting.remove(&(seq, id)) {
                self.undo_ended(seq, id, Ok(back));
            }
        }
    }

    /// Whether `entry` can be undone now: found before anything moves.
    fn can_undo(&self, entry: &Entry) -> Result<(), CantUndo> {
        let kept = match &entry.back {
            Back::Gone { source: Source::Stash(stash), .. } | Back::InList { stash } => Some(stash),
            Back::Gone { source: Source::Magnet(_), .. } | Back::Files { .. } | Back::Renamed { .. } | Back::Placed { .. } => None,
        };
        if kept.is_some_and(|stash| !stash.readable()) {
            return Err(CantUndo::NotKept);
        }
        let in_list = self.by_hash(&entry.info_hash);
        let destination = match &entry.back {
            // Under its own id, it's back already (an undo a crash cut short after the add, or a
            // Remove cut short before its torrent left the list): left alone, as an item is.
            Back::Gone { .. } if in_list.is_some_and(|t| t.id != entry.id) => return Err(CantUndo::InList),
            Back::Gone { saved, .. } => {
                if !self.back_already(entry)
                    && let Some(why) = self.another_has(entry)
                {
                    return Err(why);
                }
                Some(saved.destination.clone())
            }
            // Its torrent is in the list, the same one (added again since is another), and one trashing
            // files would do something to now.
            Back::Files { previous, .. } => {
                let there = in_list.filter(|t| t.id == entry.id);
                ::undo::files_back(there.map(|t| &t.lifecycle))?;
                // Moved since (#24): an undo pressed while a Move of it waited its turn comes after
                // it. Its files' paths aren't the ones they went to the Trash from any more, even
                // where the new destination holds the old one. Their own paths: one stubbed since it
                // went is still at its path to the person.
                let paths = there.map(|t| t.record.own_paths()).unwrap_or_default();
                if previous.iter().any(|(i, _, path)| paths.get(*i) != Some(path)) {
                    return Err(CantUndo::Moved);
                }
                in_list.map(|t| t.record.destination.clone())
            }
            Back::InList { .. } => match self.torrents.get(&entry.id).map(|t| (&t.lifecycle.phase, &t.record)) {
                None => return Err(CantUndo::NotInList),
                Some((Phase::DeleteFailed { away: Some(reason), .. }, _)) => return Err(CantUndo::Destination { reason: reason.clone() }),
                // Refused while it's still listed, as it is: never once it's taken out to be brought back.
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
            Back::Renamed { .. } | Back::Placed { .. } => in_list.map(|t| t.record.destination.clone()),
        };
        // Without one, nothing says which folders it may make.
        let Some(destination) = destination else { return Err(CantUndo::NoDestination) };
        if let Some(reason) = files::unavailable(&destination) {
            return Err(CantUndo::Destination { reason });
        }
        // Refused only when nothing is in the Trash nor back (ADR 0015, Q1): else what's emptied
        // from it stays gone, and the rest comes back.
        let gone = |t: &Trashed| matches!(trash::judge(t, &destination), (::undo::InTrash::Gone, at) if at != ::undo::AtPath::Same);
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
            Back::Gone { source: Source::Magnet(_), .. } | Back::Files { .. } | Back::Renamed { .. } | Back::Placed { .. } => None,
        }
    }

    /// Keeps the place `entry` puts its torrent's files back to for its undo ([`super::super::places`]).
    fn reserve(&self, entry: &Entry) {
        if let Some(record) = self.coming(entry) {
            let items = entry.put_back.iter().map(|t| t.from.clone()).collect();
            self.guard.places().reserve(entry.id, entry.name.clone(), record.paths(), items);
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
        let name = self.torrents.get(&other).map(name_of).or_else(|| self.guard.places().name(other))?;
        // Kept in the refusal: the step is dropped, and this is all that's left of a torrent off the
        // list to add again. Its info's own name, as the app's Copy magnet link has it, not one a
        // Rename gave it.
        let off = matches!(entry.back, Back::Gone { .. }) && self.by_hash(&entry.info_hash).is_none();
        let magnet = off.then(|| proto::magnet(&entry.info_hash, record.name.as_deref(), &record.trackers));
        Some(CantUndo::AnotherHasFiles { other: proto::Named { id: other, name }, path: absolute(clash), magnet })
    }

    /// Whether `entry`, of a torrent that left, finds it in the list under its id, whole: brought back
    /// before a crash cut its undo short, or a Remove cut short before it left. Its undo leaves it alone.
    /// One partly deleted is a partial Delete's whose undo a crash cut short as it took it out.
    fn back_already(&self, entry: &Entry) -> bool {
        matches!(entry.back, Back::Gone { .. }) && self.torrents.get(&entry.id).is_some_and(|t| t.record.delete_failed.is_empty())
    }

    /// A partial Delete's torrent, still in the list, is taken out first, so it comes back as any
    /// other that left: with its record, now whole again. One whose undo a crash cut short as it took
    /// it out, its entry rewritten already, is taken out now.
    async fn take_out_for_undo(&mut self, seq: u64, entry: &Entry) -> Result<(), Failure> {
        let stash = match &entry.back {
            Back::InList { stash } => {
                self.save_taking_out(seq, entry, stash)?;
                stash
            }
            Back::Gone { source: Source::Stash(stash), .. } if self.torrents.contains_key(&entry.id) && !self.back_already(entry) => stash,
            Back::Gone { .. } | Back::Files { .. } | Back::Renamed { .. } | Back::Placed { .. } => return Ok(()),
        };
        let pieces = self.pieces(entry.id);
        self.take_off_list(entry.id).await?;
        self.wait_for_stash(stash, pieces).await;
        Ok(())
    }

    /// What brings a partial Delete's torrent back is kept before its record goes: its entry, true
    /// again once the torrent is out of the list, so ⌘Z after a crash from here on finds a torrent
    /// that left, not one refused as not in the list (ADR 0015).
    fn save_taking_out(&mut self, seq: u64, entry: &Entry, stash: &Stash) -> Result<(), Failure> {
        let saved = self.torrents.get(&entry.id).map(Torrent::kept).context("a torrent in the list has a record")?;
        let back = Back::Gone { saved: whole(saved), source: Source::Stash(stash.clone()) };
        self.steps.rewrite(seq, entry.id, Entry { back, ..entry.clone() });
        self.save_undo();
        Ok(())
    }

    /// Starts putting back what step `seq`'s undo puts back, item by item ([`trash::put_back`]).
    fn put_back(&mut self, seq: u64, id: TorrentId) {
        let Some((_, entry)) = self.undoing(seq, id) else { return };
        let destination = match &entry.back {
            Back::Gone { saved, .. } => Some(saved.destination.to_path_buf()),
            Back::InList { .. } => None,
            Back::Files { .. } | Back::Renamed { .. } | Back::Placed { .. } => {
                self.by_hash(&entry.info_hash).map(|t| t.record.destination.to_path_buf())
            }
        };
        let (items, trash) = (entry.put_back, self.trash.clone());
        self.work.putting_back.spawn_blocking(move || {
            let stays = |detail: &str| {
                items.iter().map(|t| (t.clone(), ::undo::Item::Stays(proto::Stayed::Failed { detail: detail.into() }))).collect()
            };
            // Checked before it started; a partial Delete's is a torrent that left by now.
            let Some(destination) = destination else { return (seq, id, stays("no destination")) };
            let put = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| trash::put_back(&items, &destination, &trash)));
            (seq, id, put.unwrap_or_else(|_| stays("putting back stopped")))
        });
    }

    /// How the undo under way's put-back went, item by item: the torrent is added again (left alone
    /// if it's in the list under its id: back before a crash cut the undo short), or a Move to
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
        // What's at its path now is the item that went: put back, left alone, or merged into.
        let back: Vec<Trashed> = put.into_iter().filter(|(_, item)| !matches!(item, ::undo::Item::Stays(_))).map(|(t, _)| t).collect();
        let checked = !entry.put_back.is_empty();
        let added = match &entry.back {
            Back::Gone { .. } if self.back_already(&entry) => Ok(()),
            Back::Gone { saved, source } => self.add_back(entry.id, &entry.info_hash, saved.clone(), source.clone()).await,
            Back::InList { .. } => Err(anyhow!("a partial Delete's torrent is taken out before its undo").into()),
            Back::Renamed { .. } | Back::Placed { .. } => {
                Err(anyhow!("a Rename's or a Place's undo puts nothing back from the Trash").into())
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
            let detail = match &failure {
                Failure::Refused(r) => format!("{r:?}"),
                Failure::Error(proto::ServiceError::Internal { detail }) => detail.clone(),
                Failure::Error(e) => format!("{e:?}"),
            };
            let why = match &entry.back {
                Back::Files { .. } => CantUndo::PriorityFailed { detail },
                Back::Gone { .. } | Back::InList { .. } => CantUndo::AddFailed { detail },
                Back::Renamed { .. } | Back::Placed { .. } => CantUndo::Failed { detail },
            };
            refused(entry.undoable(of), why)
        });
        self.undo_ended(seq, id, answer);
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
    /// nothing is known of its files either way. The check isn't the person's: a file gone since,
    /// emptied from the Trash, is Missing files (#757, #688).
    async fn files_back(&mut self, id: TorrentId) {
        if self.torrents.get(&id).is_none_or(|t| t.lifecycle.phase.unchecked()) {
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
            // Read at its path once it's added again: the check after the undo.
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
    /// pieces it had (librqbit only samples them) while its files are as they were kept, then run as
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
        let phase = match (!saved.delete_failed.is_empty(), saved.unchecked) {
            (true, unchecked) => Phase::DeleteFailed { kept: saved.delete_failed.clone(), away: None, unchecked },
            // Its check was cancelled: back as it went, as at a restart.
            (false, true) => Phase::Unchecked,
            (false, false) => Phase::Ready,
        };
        // Its .torrent is kept with its record, at the save once it's back.
        let mut record = Record::parse(hash, saved, Some(info));
        // A note holds only of the file it names: one whose path holds something else now (an item
        // that stayed in the Trash) goes; one whose file is gone (emptied from the Trash) stays, so
        // the check finds it Missing files (ADR 0015).
        let paths = record.paths();
        record.notes.retain(|i, n| paths.get(*i).and_then(|p| Identity::at(p)).is_none_or(|at| n.file.is(&at)));
        // The pieces it had hold while its files are the ones kept, each it has pieces of there; else
        // librqbit checks them all. One edited in place since has only its pieces checked again as it's
        // added back (rule 10, `notes::edited`). One it has pieces of that's gone, librqbit's sampling finds and
        // then checks it all: so does this, at once, and a stop before librqbit gets there leaves
        // nothing saved that says it has that file (#542).
        // Rule 10's row (`notes::resumes`), on what was kept aside: what it had is put back, if anything.
        let pieces = bitv::path(&self.session_folder(), hash);
        let (changed, gone) = (!stash.same_files(), has_one_gone(&record, &stash.bitv()));
        match notes::resumes(!changed && !gone, true) {
            lifecycle::gate::May::Allow => stash.restore_pieces(&pieces)?,
            lifecycle::gate::May::Deny(_) => {
                tracing::info!(
                    id,
                    changed,
                    gone,
                    "its files changed since it was kept aside, or a file it has pieces of is gone: checked in full"
                );
                bitv::forget(&pieces);
            }
        }
        // Shown with what librqbit had of each file as it left, until librqbit has it again; partly
        // in the Trash, nothing is known of it.
        let had = std::mem::take(&mut record.had);
        let polled = if matches!(phase, Phase::DeleteFailed { .. }) { Polled::default() } else { Polled::kept(&record, had) };
        let torrent = Torrent {
            id,
            lifecycle: State::new(record.wants, phase),
            lib: lib::Lib::Out,
            polled,
            there: Default::default(),
            replaced: Default::default(),
            meter: seeding::Meter::new(record.round),
            unnoted: None,
            last_read: Default::default(),
            asked: false,
            aside: None,
            before_check: None,
            off_read: Default::default(),
            reading_off: Default::default(),
            unstubbed: Default::default(),
            record,
            #[cfg(test)]
            added: 0,
            #[cfg(test)]
            rechecked: 0,
            #[cfg(test)]
            started: 0,
            #[cfg(test)]
            chosen_running: 0,
        };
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

    /// The actions a crash cut short, found at start, other than a Delete `run` finishes: a Rename
    /// as its record says; a Move to Trash is dropped, what went in the Trash (ADR 0015); any other
    /// changed nothing yet and goes.
    pub(super) fn end_cut_short(&mut self) {
        let running: Vec<(u64, undo::Running)> = self
            .steps
            .machine()
            .steps()
            .flat_map(|(seq, s)| match (&s.what, s.phase) {
                (What::Action(parts), StepPhase::Running | StepPhase::Aborting) => {
                    parts.values().filter_map(|p| p.doing()).map(|r| (seq, r.clone())).collect()
                }
                (What::Action(_), StepPhase::Queued) | (What::Undo { .. } | What::Command(_), _) => Vec::new(),
            })
            .collect();
        for (seq, r) in running {
            match r.action {
                // A Rename (#331) whose record names its new name renamed it, or will once a start
                // finishes its move; any other went back, or never began.
                UndoAction::Rename => {
                    let renaming = r.renaming.as_ref();
                    let now = self.torrents.get(&r.id).and_then(|t| t.record.disk_name());
                    let over = match (renaming.and_then(|n| n.was.clone()), renaming.is_some_and(|n| Some(&n.to) == now.as_ref())) {
                        (Some(was), true) => Over::Finished(Some(Entry {
                            action: UndoAction::Rename,
                            name: self.torrents.get(&r.id).map_or(r.name, super::undoing::name_of),
                            info_hash: r.info_hash,
                            id: r.id,
                            back: Back::Renamed { name: was, now: r.renaming.as_ref().map(|n| n.to.clone()).unwrap_or_default() },
                            put_back: Vec::new(),
                            listed: None,
                        })),
                        (None, _) | (Some(_), false) => Over::Failed,
                    };
                    let ended = self.end(seq, r.id, over);
                    self.steps.unanswered(ended);
                }
                // A Place (#358) whose record has its files where it put them placed them, or will once
                // a start finishes its move; any other went back, or never began.
                UndoAction::PlaceFiles { .. } => {
                    let placing = r.placing.as_ref();
                    let layout = self.torrents.get(&r.id).map(|t| t.record.layout.clone()).unwrap_or_default();
                    let at = |places: &undo::Places| places.iter().all(|(i, p)| layout.get(i) == p.as_ref());
                    let over = match placing.and_then(|p| Some((p.was.clone()?, p.to.clone()))) {
                        Some((was, now)) if at(&now) => Over::Finished(Some(Entry {
                            action: r.action,
                            name: self.torrents.get(&r.id).map_or(r.name, super::undoing::name_of),
                            info_hash: r.info_hash,
                            id: r.id,
                            back: Back::Placed { was, now },
                            put_back: Vec::new(),
                            listed: None,
                        })),
                        Some(_) | None => Over::Failed,
                    };
                    let ended = self.end(seq, r.id, over);
                    self.steps.unanswered(ended);
                }
                // Finished at start, by its step (`run`): the torrent is Deleting again.
                UndoAction::Delete if self.torrents.get(&r.id).is_some_and(|t| matches!(t.lifecycle.phase, Phase::Deleting { .. })) => {}
                // A Move to Trash cut short is dropped (ADR 0015), whether or not a ⌘Z waited for it:
                // what went stays in the Trash, Off, and its check (rule 10) judges the torrent.
                UndoAction::TrashFiles { .. } | UndoAction::Remove | UndoAction::Delete => {
                    let ended = self.end(seq, r.id, Over::Failed);
                    self.steps.unanswered(ended);
                }
            }
        }
    }

    /// The seqs of the actions whose undo is running or queued: a crash puts them back on the stack.
    pub(super) fn undoing_actions(&self) -> std::collections::BTreeSet<u64> {
        let steps = self.steps.machine().steps();
        steps.filter_map(|(_, s)| if let What::Undo { of, .. } = &s.what { Some(*of) } else { None }).collect()
    }

    /// A Remove a crash cut short, its entry kept before its torrent left the list (written ahead),
    /// whose torrent is still listed whole at start: nothing of it took effect (no file moved, the
    /// record as it was), so there's nothing to undo and its entry leaves the stack (#876). The
    /// `undone` actions are back on the stack from a cut-short undo: those are another's.
    pub(super) fn drop_removes_cut_short(&mut self, undone: &std::collections::BTreeSet<u64>) {
        let cut: Vec<(u64, TorrentId)> = self
            .steps
            .machine()
            .stack()
            .iter()
            .filter(|p| !undone.contains(&p.seq))
            .flat_map(|p| {
                let done = p.done.iter().flat_map(|d| d.values());
                done.filter(|e| e.action == UndoAction::Remove && e.put_back.is_empty() && self.back_already(e)).map(|e| (p.seq, e.id))
            })
            .collect();
        if cut.is_empty() {
            return;
        }
        for (seq, id) in cut {
            self.report(super::steps::Fact::Unremoved(seq, id));
        }
        self.save_undo();
    }

    /// The top step's undo saved as running, none of it checked yet: where a test kills it.
    #[cfg(test)]
    pub(in super::super) fn save_undoing_unchecked(&mut self) {
        self.steps.undo(tokio::sync::oneshot::channel().0);
        while self.steps.next().is_some() {}
        self.save_undo();
    }

    /// [`Actor::save_undoing_unchecked`], of a partial Delete of torrent `id`, then saved as taking it
    /// out of the list, where it still is: where a test kills it.
    #[cfg(test)]
    pub(in super::super) fn save_undoing_taking_out(&mut self, id: TorrentId) {
        self.save_undoing_unchecked();
        let seqs: Vec<u64> = self.steps.machine().steps().map(|(seq, _)| seq).collect();
        let (seq, entry) = seqs.into_iter().find_map(|seq| Some((seq, self.undoing(seq, id)?.1))).expect("its undo runs");
        let Back::InList { stash } = &entry.back else { panic!("a partial Delete's") };
        self.save_taking_out(seq, &entry, stash).expect("it's in the list");
    }

    /// Keeps the stack, and lets go of the stashes and kept parts nothing names any more.
    pub(super) fn save_undo(&self) {
        if let Err(e) = undo::save(&self.data_dir, self.steps.machine()) {
            warn!(error = %e, "failed to save the undo stack");
        }
        undo::tidy(
            &self.data_dir,
            self.steps.machine(),
            self.torrents.values().map(|t| &t.record),
            self.torrents.values().filter_map(|t| t.aside.as_ref()),
        );
        let listed = self.torrents.values().map(|t| t.record.info_hash.clone()).collect();
        self.guard.storage().keep_parts_of(self.steps.machine(), &listed);
    }
}

/// The priorities a Move to Trash's undo sets, in the order it sets them: those Off first, Normal
/// last, so a failure between them leaves no file Normal that was Off. A file that isn't back
/// (`came_back` says) keeps the priority it has now: Off, or Normal again since (ADR 0015, rule 9).
fn restore_order(previous: &[(usize, Priority, PathBuf)], came_back: impl Fn(&PathBuf) -> bool) -> Vec<(Priority, Vec<usize>)> {
    [Priority::Off, Priority::Normal]
        .into_iter()
        .map(|priority| {
            let files = previous.iter().filter(|(_, p, path)| *p == priority && came_back(path)).map(|(i, _, _)| *i).collect();
            (priority, files)
        })
        .filter(|(_, files): &(Priority, Vec<usize>)| !files.is_empty())
        .collect()
}

fn refused(undo: Undoable, why: CantUndo) -> Failure {
    Failure::Refused(proto::Refusal::Undo { undo, why })
}

fn absolute(path: PathBuf) -> AbsolutePath {
    AbsolutePath::new(path).expect("a torrent's paths are absolute")
}

/// A torrent's record as it was before its Delete: nothing in the Trash, nothing kept aside.
fn whole(mut saved: Saved) -> Saved {
    saved.delete_failed.clear();
    saved.deleting.clear();
    saved.trashed.clear();
    saved.stash = None;
    saved
}

pub(super) fn name_of(torrent: &Torrent) -> String {
    torrent.name().unwrap_or_else(|| torrent.record.info_hash.clone())
}

/// Whether `saved`, the pieces `record`'s torrent had, holds a piece of a file that isn't at its path.
fn has_one_gone(record: &Record, saved: &std::path::Path) -> bool {
    let (Some(info), Ok(bits)) = (&record.info, std::fs::read(saved)) else { return false };
    let lens: Vec<u64> = info.files.iter().map(|f| f.len).collect();
    let had = bitv::file_progress(&bits, &lens, info.piece_length);
    record.paths().iter().zip(had).any(|(path, had)| had > 0 && !path.exists())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        /// For any files and any that didn't come back: each file is set at most once, those Off before
        /// those Normal, and a file that didn't come back is never set (it keeps the priority it has).
        #[test]
        fn priorities_are_restored_off_first_and_never_for_a_file_that_didnt_come_back(
            files in prop::collection::vec((any::<bool>(), any::<bool>()), 0..8),
        ) {
            let previous: Vec<(usize, Priority, PathBuf)> = files
                .iter()
                .enumerate()
                .map(|(i, (off, _))| (i, if *off { Priority::Off } else { Priority::Normal }, PathBuf::from(format!("/d/{i}"))))
                .collect();
            let back = |path: &PathBuf| files[path.to_string_lossy()[3..].parse::<usize>().unwrap()].1;
            let order = restore_order(&previous, back);
            let set: Vec<(Priority, usize)> = order.iter().flat_map(|(p, fs)| fs.iter().map(move |f| (*p, *f))).collect();
            // Off before Normal.
            let firsts: Vec<Priority> = set.iter().map(|(p, _)| *p).collect();
            prop_assert!(!firsts.windows(2).any(|w| w[0] == Priority::Normal && w[1] == Priority::Off));
            for (p, f) in &set {
                prop_assert_eq!(*p, previous[*f].1);
                prop_assert!(files[*f].1, "a file that didn't come back is never set");
            }
            prop_assert_eq!(set.len(), files.iter().filter(|(_, back)| *back).count());
        }
    }
}
