//! Checking again the pieces of files edited in place, as their torrent is added back with the pieces
//! librqbit saved (rules 5 and 10 of
//! [How Phantom treats your files](../../../../../docs/how-phantom-treats-your-files.md)), off the actor
//! (#1407): it takes as long as reading those files, and holds up only their torrent.
//!
//! ```text
//! add_to_librqbit --a file edited--> Lib::Rechecking   its files read, by a job (`job.rs`)
//! Message::Rechecked --the torrent's job, its files as read--> the pieces saved marked, the files judged
//!                                                              and noted, then added: Lib::Resuming
//!                    --not its job any more--> dropped
//!                    --a file changed as it was read--> asked again: add_or_recheck
//!                    --and again, the second time--> checked in full, as librqbit checks: Lib::In
//! ```
//!
//! Until the answer is in, nothing of it is kept: the pieces saved, the notes and the record are as they
//! were, and librqbit doesn't have the torrent, so nothing is had, offered or granted. A stop or a crash
//! meanwhile leaves the next start to compare the files with their notes (rule 10).

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result};
use proto::TorrentId;
use tracing::warn;

use lifecycle::disk::{Noted, changed_since_noted};
use lifecycle::{Phase, gate};

use super::super::job::{Job, Ticket};
use super::super::reuse::{Layout, Recheck};
use super::super::{bitv, drives, files, notes};
use super::{Actor, Message, Notes, keep_notes, letgo, lib};

/// What a re-check of a torrent's files came to ([`Actor::recheck_edited`]).
#[derive(Debug)]
pub(in super::super) struct Rechecked {
    /// The files edited in place since they were noted, judged by what was read of them.
    edited: BTreeSet<usize>,
    /// Those set Off that aren't as noted, and those set Normal from their stubs: only their pieces that
    /// don't hash are dropped.
    off: BTreeSet<usize>,
    /// Each as it was before it was read; none if nothing was there.
    before: notes::Before,
    /// What was read: none if it stopped before its end.
    read: Option<Recheck>,
    /// It's the second read: a file changed during the first.
    again: bool,
}

impl Rechecked {
    /// Every file it read.
    fn files(&self) -> impl Iterator<Item = usize> + '_ {
        self.edited.union(&self.off).copied()
    }
}

impl Actor {
    /// Rules 5 and 10: torrent `id` is to be added back with the pieces librqbit saved, and each file
    /// edited in place since it was noted ([`notes::edited`]) has its pieces checked again first, off the
    /// actor ([`Layout::recheck`]). Whether any has: [`Actor::rechecked`] adds it back then. Nothing
    /// changed, nothing's read. Its drive not answering, it isn't added now either: a size check adds it
    /// back once it does, and asks this again. `again`: a file changed as they were last read.
    pub(in super::super) fn recheck_edited(&mut self, id: TorrentId, again: bool) -> Result<bool> {
        let torrent = self.torrents.get_mut(&id).context("not in the list")?;
        let record = &torrent.record;
        let gets: BTreeSet<usize> = record.normal().into_iter().collect();
        let paths = record.paths();
        let (asked, unstubbed, at) = (record.clone(), torrent.unstubbed.clone(), paths.clone());
        let looked = drives::ask(&record.destination, move || {
            let edited = notes::edited(&asked.notes, &gets, &at);
            // Rule 6 (#942): a file set Off that changed since noted, or is gone, is read too, so a piece it shares with a file
            // the torrent gets that fails is charged to it and not handed back, whether or not rule 6's own read
            // of it ([`Actor::read_off_files`]) is in yet. Its note and stub stay that read's. So is one set
            // Normal again from its stub, not checked since: what its stub held went with it, and its check
            // judges it.
            let off: BTreeSet<usize> = letgo::off_to_read(&asked).union(&unstubbed).copied().collect();
            // As they are before they're read: what their notes keep after (rule 10).
            let before: notes::Before = edited.union(&off).filter_map(|&i| Some((i, files::stamp(at.get(i)?)?))).collect();
            (edited, off, before)
        });
        let Ok((edited, off, before)) = looked else { return Ok(true) };
        if edited.is_empty() && off.is_empty() {
            return Ok(false);
        }
        // Rule 2 (#1599): shorter than what was had of it, one it gets isn't read: read, it would be the torrent's, less of it
        // had, and filled again. It stops the torrent, out of librqbit, with what was had as it was.
        let shared = record.info.as_ref().map(|info| info.shared_bytes()).unwrap_or_default();
        let parts = self.factory.storage().torrent(&record.info_hash).slots.clone();
        // Edited in place: the file noted.
        let short = |f: &lifecycle::disk::Expected| {
            let (note, shared) = (record.notes.get(&f.index), shared.get(f.index).copied().unwrap_or(0));
            let must = |b: &lifecycle::disk::Stamp| {
                notes::must_hold(note, Noted::Same, b, f.progress_bytes, shared, || parts.parts().bytes(f.index))
            };
            edited.contains(&f.index) && before.get(&f.index).is_some_and(|b| b.len < must(b))
        };
        let cut: BTreeSet<usize> = super::expected(torrent).iter().filter(|f| short(f)).map(|f| f.index).collect();
        if !cut.is_empty() {
            torrent.observed(lifecycle::Observation::DontMatch { files: cut });
            torrent.keep_had();
            self.save();
            return Ok(true);
        }
        let info = record.info.as_ref().context("added back without its info")?;
        let layout = Layout::of(info).context("its pieces can't be read from its .torrent")?;
        let files: BTreeSet<usize> = edited.union(&off).copied().collect();
        let (job, ticket) = Job::new();
        torrent.lib = lib::Lib::Rechecking(job);
        torrent.polled.checked_bytes = 0;
        let inbox = self.inbox.clone();
        #[cfg(test)]
        let (gate, under_way) = (self.hooks.rechecks.clone(), self.hooks.jobs.clone());
        tokio::task::spawn_blocking(move || {
            // A panic still answers: the torrent waits for it.
            let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| layout.recheck(&files, &paths, |more| ticket.went(more))))
                .unwrap_or(None);
            #[cfg(test)]
            gate.wait();
            if let Some(inbox) = inbox.upgrade() {
                let _ = inbox.blocking_send(Message::Rechecked { id, ticket, rechecked: Rechecked { edited, off, before, read, again } });
            }
            #[cfg(test)]
            drop(under_way);
        });
        Ok(true)
    }

    /// Rule 10, as a Resume comes: torrent `id`, which librqbit holds stopped, has a file it gets edited in place since it
    /// was noted, or one the stop couldn't note ([`Held::unnoted`](super::super::held::Held::unnoted)) that isn't as its
    /// note keeps it. It's taken out of librqbit, what it has kept, so the Resume adds it back as any torrent is, those
    /// files' pieces checked again first ([`Actor::recheck_edited`]): run as it is, its next look would note them as librqbit's.
    /// Told from the look the Resume waited for. Another file at a path is the grant's to find.
    pub(in super::super) async fn out_if_edited(&mut self, id: TorrentId) -> Result<()> {
        let Some(torrent) = self.torrents.get(&id) else { return Ok(()) };
        let lib::Lib::In(handle) = &torrent.lib else { return Ok(()) };
        let stopped = torrent.lifecycle.phase == Phase::Ready && handle.is_paused() && torrent.granting.is_none();
        let Some(look) = torrent.looked().filter(|_| stopped) else { return Ok(()) };
        let unnoted = handle.unnoted();
        let edited = torrent.record.notes.iter().any(|(&i, note)| {
            let Some((now, at)) = look.at(i) else { return false };
            let noted = notes::noted(Some(note), Some(&at));
            let gets = torrent.record.gets(i);
            noted == Noted::Same
                && (gets && changed_since_noted(noted, note.kept, Some(&now))
                    || unnoted.contains(&i) && !gate::as_kept(noted, note.kept, Some(&now), gets))
        });
        if !edited {
            return Ok(());
        }
        let (saved, had) = (bitv::path(&self.session_folder(), &torrent.record.info_hash), handle.pieces());
        self.take_out(id).await?;
        // None had: checked in full as it's added back.
        if let Some(had) = had
            && let Err(e) = bitv::put(&saved, &had)
        {
            warn!(id, error = %e, "couldn't put back the pieces of a torrent with a file edited since it was noted: checked in full");
            bitv::forget(&saved);
        }
        self.polled_as_saved(id);
        Ok(())
    }

    /// A re-check of torrent `id`'s files is over ([`Actor::recheck_edited`]): what it found is kept, and
    /// the torrent added back. Dropped if the torrent waits for it no more: gone, back again since, or
    /// out of reach. Of files that aren't as they were when they were read, it's asked again, once: changed again,
    /// the torrent is checked in full.
    pub(super) async fn rechecked(&mut self, id: TorrentId, ticket: &Ticket, rechecked: Rechecked) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        if !matches!(&torrent.lib, lib::Lib::Rechecking(job) if job.is(ticket)) {
            return;
        }
        torrent.lib = lib::Lib::Out;
        // Its drive silent or gone, what it read says nothing of its files: the size check finds it out of
        // reach, or adds it back once the drive answers.
        if files::unavailable(&self.torrents[&id].record.destination).is_some() {
            return self.size_check(id).await;
        }
        let saved = bitv::path(&self.session_folder(), &self.torrents[&id].record.info_hash);
        let ready = self.torrents[&id].lifecycle.phase == Phase::Ready;
        let added = match ready.then(|| self.as_read(id, &rechecked)).flatten() {
            Some(true) => {
                let theirs = self.keep_rechecked(id, rechecked).unwrap_or_else(|e| {
                    warn!(id, error = %e, "couldn't check again the pieces of a file edited since it was noted: checked in full");
                    bitv::forget(&saved);
                    BTreeSet::new()
                });
                self.add_with(id, super::AddAs { checks: false, replaced: false, theirs }).await
            }
            Some(false) => {
                // Something keeps writing it: read for ever, its torrent's commands would never run. Checked in
                // full, they do, as while any check runs.
                if rechecked.again {
                    tracing::info!(id, "a file changed each time it was checked again: checked in full");
                    bitv::forget(&saved);
                }
                self.add_or_recheck(id, false, true).await
            }
            // Not Ready any more, or its drive doesn't answer: as any event leaves it.
            None => self.carry_out(id).await,
        };
        self.added_back(id, added);
    }

    /// Whether the files of torrent `id` that `rechecked` read are as they were before it read them, and
    /// none it gets was replaced meanwhile. None if its drive doesn't answer.
    fn as_read(&self, id: TorrentId, rechecked: &Rechecked) -> Option<bool> {
        let record = &self.torrents[&id].record;
        let (paths, notes, gets) = (record.paths(), record.notes.clone(), record.normal());
        let read: Vec<_> = rechecked.files().map(|i| (i, rechecked.before.get(&i).copied())).collect();
        let as_read = drives::ask(&record.destination, move || {
            read.into_iter().all(|(i, before)| paths.get(i).and_then(|p| files::stamp(p)) == before)
                && !notes::differs(&notes, gets.into_iter().filter_map(|i| Some((i, paths.get(i)?.clone()))))
        });
        as_read.ok()
    }

    /// Keeps what `rechecked` found of torrent `id`: the pieces saved have those that hash now and none
    /// that don't, as a check of them would find, so librqbit's sample always passes, and each edited
    /// file is judged as a check's end judges it (rule 2). Its own is noted as it was read; one that
    /// isn't loses its note, and those it gets are returned: they stop it. A file set Off that isn't as
    /// noted (changed, or gone) only has its pieces that fail dropped (rule 6, #942): it's judged by rule
    /// 6's own read.
    fn keep_rechecked(&mut self, id: TorrentId, rechecked: Rechecked) -> Result<BTreeSet<usize>> {
        let Rechecked { edited, off, before, read, again: _ } = rechecked;
        let read = read.context("the re-check stopped")?;
        let session = self.session_folder();
        let coarse = self.coarse;
        let torrent = self.torrents.get_mut(&id).context("not in the list")?;
        let info = torrent.record.info.as_ref().context("added back without its info")?;
        let saved = bitv::path(&session, &torrent.record.info_hash);
        bitv::mark(&saved, &read.hashes, &read.fails).context("failed to keep what the re-check found")?;
        if edited.is_empty() {
            tracing::info!(id, ?off, fails = ?read.fails, "checked again the pieces of files set Off that aren't as noted");
            self.polled_as_saved(id);
            return Ok(BTreeSet::new());
        }
        let gets: BTreeSet<usize> = torrent.record.normal().into_iter().collect();
        let facts: BTreeMap<usize, gate::Read> = edited
            .iter()
            .map(|&i| {
                let empty = before.get(&i).is_some_and(|b| b.len == 0);
                let at = gate::At::File { noted: lifecycle::disk::Noted::Same, empty };
                let found = read.found.get(&i).copied().unwrap_or_default();
                (i, gate::Read { gets: gets.contains(&i), missing: false, at, found })
            })
            .collect();
        let judged = gate::judged(&facts);
        // None of one that's the person's is had, as after a check ([`Actor::forget_had`]).
        bitv::clear(&saved, info.pieces_of(&judged.dont_match)).context("failed to forget what it had of a file not its own")?;
        tracing::info!(id, ?edited, fails = ?read.fails, ?judged, "checked again the pieces of files edited since they were noted");
        torrent.last_read.extend(edited.union(&off).map(|&i| (i, before.get(&i).copied())));
        torrent.record.notes.retain(|i, _| !edited.contains(i) || judged.own.contains(i));
        keep_notes(torrent, coarse, Notes::Of(judged.own.clone()), &before);
        #[cfg(test)]
        {
            torrent.rechecked += 1;
        }
        self.polled_as_saved(id);
        // Kept too: what the record had of one that's the person's is as it was before.
        if !judged.dont_match.is_empty() {
            let torrent = self.torrents.get_mut(&id).expect("just found");
            torrent.record.had = torrent.polled.file_progress.clone();
        }
        self.save();
        Ok(judged.dont_match)
    }
}
