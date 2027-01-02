//! Comparing the files of a torrent added back with the pieces librqbit saved with their notes, and checking again the
//! pieces of those edited in place (rules 5 and 10 of
//! [How Phantom treats your files](../../../../../docs/how-phantom-treats-your-files.md)), off the actor
//! (#1407): it takes as long as the drive does, and holds up only their torrent.
//!
//! The compare asks the drive nothing: it goes by each file as it was just before it was opened to be added
//! (`found.rs`), so nothing that came before that is missed.
//!
//! ```text
//! add_with --> Lib::Opening, every file opened --> compare
//!   as noted          --> added: Lib::Resuming
//!   another file      --> nothing saved any more, added: checked in full, Lib::In
//!   cut short         --> Files don't match, Lib::Out
//!   edited in place   --> Lib::Rechecking, its pieces read by a job (`job.rs`) --Message::Rechecked-->
//!                         every file opened again (still Lib::Rechecking) --> compare
//!     as it was read  --> the pieces saved marked, the files judged and noted, then added: Lib::Resuming
//!     changed again   --> read again, once; the second time checked in full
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

use super::super::found::FoundFiles;
use super::super::job::{Job, Ticket};
use super::super::reuse::{Layout, Recheck};
use super::super::{bitv, notes};
use super::{Actor, Message, Notes, keep_notes, letgo, lib};

/// What a re-check of a torrent's files came to ([`Actor::read_edited`]).
#[derive(Debug)]
pub(in super::super) struct Rechecked {
    /// The files edited in place since they were noted, judged by what was read of them.
    edited: BTreeSet<usize>,
    /// Those set Off that aren't as noted, and those set Normal from their stubs: only their pieces that
    /// don't hash are dropped.
    off: BTreeSet<usize>,
    /// Each as it was before it was read; none if nothing was there.
    before: notes::Before,
    /// What was read: none yet, or if it stopped before its end.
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

/// What the files of a torrent, opened to be added with its saved pieces, come to beside their notes ([`Actor::compare`]).
pub(super) enum Compared {
    /// It's added with what's saved.
    Resumes,
    /// What was saved went: it's added to be checked in full.
    Checks,
    /// It isn't added now: its edited files are read first, or one was cut short.
    Waits,
}

impl Actor {
    /// Rules 5 and 10: torrent `id`, every file of it just `found`, is to be added back with the pieces librqbit saved.
    /// `read`: what was read of its edited files before they were opened now, kept if none changed since, nor any other file.
    pub(super) fn compare(&mut self, id: TorrentId, read: Option<Rechecked>, found: &FoundFiles) -> Compared {
        self.try_compare(id, read, found).unwrap_or_else(|e| {
            warn!(id, error = %e, "couldn't check again the pieces of a file edited since it was noted: checked in full");
            self.check_in_full(id)
        })
    }

    fn try_compare(&mut self, id: TorrentId, read: Option<Rechecked>, found: &FoundFiles) -> Result<Compared> {
        let torrent = self.torrents.get(&id).context("not in the list")?;
        let (record, gets) = (&torrent.record, torrent.record.normal());
        let at = |i: usize| found.at(i);
        // Another file than the one noted, or one put where none was: librqbit's own look at a few pieces passes it (#393).
        if notes::differs(&record.notes, &gets, at) {
            return Ok(self.check_in_full(id));
        }
        let edited = notes::edited(&record.notes, &gets, at);
        // Rule 6 (#942): a file set Off that changed since noted, or is gone, is read too, so a piece it shares with a file
        // the torrent gets that fails is charged to it and not handed back, whether or not rule 6's own read
        // of it ([`Actor::read_off_files`]) is in yet. Its note and stub stay that read's. So is one set
        // Normal again from its stub, not checked since: what its stub held went with it, and its check
        // judges it.
        let off: BTreeSet<usize> = letgo::off_to_read(record, at).union(&torrent.unstubbed).copied().collect();
        let again = read.is_some();
        if let Some(read) = read {
            // Nor any other file: one edited since is among those to read now, and wasn't read.
            let same = read.edited == edited && read.off == off;
            if same && read.files().all(|i| at(i).map(|(stamp, _)| stamp) == read.before.get(&i).copied()) {
                self.keep_rechecked(id, read)?;
                return Ok(Compared::Resumes);
            }
            // Something keeps writing them: read for ever, its torrent's commands would never run. Checked in
            // full, they do, as while any check runs.
            if read.again {
                tracing::info!(id, "its files changed each time they were checked again: checked in full");
                return Ok(self.check_in_full(id));
            }
        }
        if edited.is_empty() && off.is_empty() {
            return Ok(Compared::Resumes);
        }
        // As they are before they're read: what their notes keep after (rule 10).
        let before: notes::Before = edited.union(&off).filter_map(|&i| Some((i, at(i)?.0))).collect();
        let there = (0..record.paths().len()).filter(|&i| at(i).is_some()).collect();
        self.read_edited(id, Rechecked { edited, off, before, read: None, again }, there)?;
        Ok(Compared::Waits)
    }

    /// Torrent `id`, about to be added with its saved pieces, is checked in full instead: it's Checking from now.
    fn check_in_full(&mut self, id: TorrentId) -> Compared {
        self.forget_saved(id);
        if let Some(torrent) = self.torrents.get_mut(&id) {
            torrent.polled.checked_bytes = 0;
        }
        Compared::Checks
    }

    /// Has the files of torrent `id` that `asked` names read, off the actor ([`Layout::recheck`]): [`Actor::rechecked`]
    /// goes on then. One cut short stops the torrent instead. `there`: every file of it that's at its path.
    fn read_edited(&mut self, id: TorrentId, asked: Rechecked, there: BTreeSet<usize>) -> Result<()> {
        let torrent = self.torrents.get_mut(&id).context("not in the list")?;
        let record = &torrent.record;
        // Rule 2 (#1599): shorter than what was had of it, one it gets isn't read: read, it would be the torrent's, less of it
        // had, and filled again. It stops the torrent, out of librqbit, with what was had as it was.
        let info = record.info.as_ref().context("added back without its info")?;
        let shared = info.shared_bytes();
        // Edited in place: the file noted. What's kept aside of it isn't asked: with coarse file times that
        // can stop it for nothing, which is kept (#1767, ARCHITECTURE.md).
        let short = |f: &lifecycle::disk::Expected| {
            let (note, shared) = (record.notes.get(&f.index), shared.get(f.index).copied().unwrap_or(0));
            let must = |b: &lifecycle::disk::Stamp| notes::must_hold(note, Noted::Same, b, f.progress_bytes, shared, || 0);
            asked.edited.contains(&f.index) && asked.before.get(&f.index).is_some_and(|b| b.len < must(b))
        };
        let cut: BTreeSet<usize> = super::expected(torrent).iter().filter(|f| short(f)).map(|f| f.index).collect();
        if !cut.is_empty() {
            torrent.observed(lifecycle::Observation::DontMatch { files: cut });
            torrent.keep_had();
            self.save();
            return Ok(());
        }
        let layout = Layout::of(info).context("its pieces can't be read from its .torrent")?;
        let (files, paths): (BTreeSet<usize>, _) = (asked.files().collect(), record.paths());
        let (job, ticket) = Job::new();
        torrent.lib = lib::Lib::Rechecking(job);
        torrent.polled.checked_bytes = 0;
        let inbox = self.inbox.clone();
        #[cfg(test)]
        let (gate, under_way) = (self.hooks.rechecks.clone(), self.hooks.jobs.clone());
        tokio::task::spawn_blocking(move || {
            // A panic still answers: the torrent waits for it.
            let read =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| layout.recheck(&files, &there, &paths, |more| ticket.went(more))))
                    .unwrap_or(None);
            #[cfg(test)]
            gate.wait();
            if let Some(inbox) = inbox.upgrade() {
                let _ = inbox.blocking_send(Message::Rechecked { id, ticket, rechecked: Rechecked { read, ..asked } });
            }
            #[cfg(test)]
            drop(under_way);
        });
        Ok(())
    }

    /// Rule 10, as a Resume comes: torrent `id`, which librqbit holds stopped, has a file it gets edited in place since it
    /// was noted, or one the stop couldn't note ([`Held::unnoted`](super::super::held::Held::unnoted)) that isn't as its
    /// note keeps it. It's taken out of librqbit, what it has kept, so the Resume adds it back as any torrent is, those
    /// files' pieces checked again first ([`Actor::compare`]): run as it is, its next look would note them as librqbit's.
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

    /// A re-check of torrent `id`'s files is over ([`Actor::read_edited`]): its files are opened to be added, and what was
    /// read is kept if none changed meanwhile ([`Actor::compare`]). Dropped if the torrent waits for it no more: gone, back
    /// again since, or out of reach.
    pub(super) async fn rechecked(&mut self, id: TorrentId, ticket: &Ticket, rechecked: Rechecked) {
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        let lib::Lib::Rechecking(job) = &torrent.lib else { return };
        if !job.is(ticket) {
            return;
        }
        torrent.polled.checked_bytes = job.done();
        torrent.lib = lib::Lib::Out;
        let ready = torrent.lifecycle.phase == Phase::Ready;
        // Its drive silent, what was read says nothing of its files: the size check finds it out of
        // reach, or adds it back once the drive answers.
        if self.away(id) {
            return self.size_check(id).await;
        }
        let added = match ready {
            true => self.add_with(id, super::AddAs { checks: false, read: Some(rechecked) }),
            // As any event leaves it.
            false => self.carry_out(id).await,
        };
        self.added_back(id, added);
    }

    /// Keeps what `rechecked` found of torrent `id`: the pieces saved have those that hash now and none
    /// that don't, as a check of them would find, so librqbit's sample always passes, and each edited
    /// file is judged as a check's end judges it (rule 2). Its own is noted as it was read; one that
    /// isn't loses its note, and those it gets stop the torrent, before librqbit has it. A file set Off that isn't as
    /// noted (changed, or gone) only has its pieces that fail dropped (rule 6, #942): it's judged by rule
    /// 6's own read.
    fn keep_rechecked(&mut self, id: TorrentId, rechecked: Rechecked) -> Result<()> {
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
            return Ok(());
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
            torrent.observed(lifecycle::Observation::DontMatch { files: judged.dont_match });
            torrent.keep_had();
        }
        self.save();
        Ok(())
    }
}
