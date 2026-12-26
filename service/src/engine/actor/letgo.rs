//! Letting go of a file set Off that isn't the torrent's any more (rule 6 of
//! [How Phantom treats your files](../../../../../docs/how-phantom-treats-your-files.md), ADR 0015):
//! gone from its path (deleted or moved away by hand, or moved to the Trash by a Move to Trash), never
//! there, or changed since it was noted. librqbit can't withdraw a piece it has, and drops a peer whose
//! piece it can't read, so the torrent is taken out of librqbit and added back without the pieces it
//! can't serve. Its peers drop once, and connect again.
//!
//! Such a file's torrent's file becomes a **stub** in Phantom's folder, under its index ([`Record::stub_path`]): librqbit
//! reads and writes the stub, so its part of a piece it shares with a file the torrent gets is
//! downloaded there, and the person's file is never touched. A file changed since noted is read first,
//! off the actor ([`OffRead`], memory only): the pieces of it that still hash stay had (copied into its
//! stub, if it gets one), and only those that don't go. Read and found the torrent's after all, it stays
//! where it is, noted anew. A command that reads or writes the torrent's files waits for these reads,
//! and for what they found to be let go of, before it starts (`steps.rs`, `Actor::start`).
//!
//! Nothing is stored of which files are to be let go of: [`Actor::off_gone`] and [`Actor::off_changes`]
//! read it from the files, the reads and librqbit each time. The let-go itself is one go on the actor,
//! so every command waits for it:
//!
//! 1. the record's `letting_go` flag is set, the files stubbed and their notes dropped, in one save;
//! 2. the torrent is kept aside (its `.bitv`, in memory only, never named in a record) and taken out;
//! 3. what librqbit saved goes back without their pieces, and the torrent is added back, resuming;
//! 4. the flag is cleared.
//!
//! A crash after step 1 leaves the flag: the next start checks that torrent in full
//! (`actor::checks_at_start`). One before it leaves the file noted, and rule 10 checks it too.
//! A failure takes one of two paths: nothing changed (tried again at the next size check), or the
//! torrent is added back to check in full.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::Context;
use librqbit::TorrentStatsState;
use proto::TorrentId;
use tracing::warn;

use lifecycle::disk::Stamp;
use lifecycle::gate;

use super::super::bitv;
use super::super::drives;
use super::super::files;
use super::super::notes::{self, Identity};
use super::super::reuse;
use super::super::store::Record;
use super::super::undo::Stash;
use super::{Actor, Event, Message, Notes, Phase, lib};

/// What a read of a file set Off at its own path found (rule 6), off the actor. Memory only: a restart
/// reads it again.
#[derive(Debug, Clone, PartialEq)]
pub(in super::super) struct OffRead {
    /// The file read, as it was: one changed since is read again.
    pub stamp: Stamp,
    pub file: Identity,
    /// The pieces of it that hash.
    pub matching: BTreeSet<u32>,
    /// What it comes to ([`gate::off_read`]).
    pub off: gate::Off,
    /// Its stub, made with the bytes of the pieces that hash, if it gets one.
    pub stub: Option<(std::path::PathBuf, Identity)>,
}

impl OffRead {
    /// Whether it's of file `index` of `record` as it is now: the same file (`at`), as it was (`now`), and
    /// its stub, if it made one, where the record has it. One made in a destination the torrent has left
    /// (a Move while it was read) isn't: its stub isn't in the torrent's destination (rule 6), so the file
    /// is read again there.
    fn fresh(&self, record: &Record, index: usize, now: Option<&Stamp>, at: Option<&Identity>) -> bool {
        let stub_here = self.stub.as_ref().is_none_or(|(stub, _)| record.stub_path(index).as_ref() == Some(stub));
        Some(&self.stamp) == now && at.is_some_and(|at| self.file.is(at)) && stub_here
    }
}

/// What becomes of a file set Off, not stubbed, as its let-go finds it ([`Actor::off_changes`]).
#[derive(Debug, Clone, PartialEq)]
pub(in super::super) enum OffChange {
    /// Stubbed: nothing at its path (`None`), or read and found not the torrent's.
    Stub(Option<OffRead>),
    /// Read and found the torrent's: noted anew where it is, without the pieces that don't hash.
    Kept(OffRead),
}

/// Where a test kills the engine while it lets go of a file: after step 1, 2 or 3 of the let-go.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in super::super) enum CrashAt {
    /// The flag is saved.
    Flagged,
    /// The torrent is out of librqbit.
    TakenOut,
    /// It's back without the pieces; the flag is still set.
    AddedBack,
}

impl Actor {
    /// Takes torrent `id` out of librqbit and adds it back without the pieces of its files set Off
    /// and gone ([`Actor::off_gone`]), if it has any and it's free now (`own`: the step on its lane
    /// that lets go, a Move to Trash's, which counts as idle). Found while it isn't free, nothing is
    /// recorded: the size check after it's free finds them again. Free is judged again once its Off
    /// files are looked at, so a look at its other files from before them doesn't let it go.
    pub(super) async fn let_go_of(&mut self, id: TorrentId, own: Option<u64>) {
        if !self.free(id, own) {
            return;
        }
        let files = self.off_gone(id);
        let changes = self.off_changes(id);
        #[cfg(test)]
        if self.hooks.letting_go_held {
            return;
        }
        if files.is_empty() && changes.is_empty() {
            return;
        }
        // Its other files looked at again, after the Off ones just were: free (rule 3: none missing) as
        // of a moment no earlier than what's let go of. A folder moved away whole is Missing files, not
        // an Off file gone beside files still seen there, which an earlier look found (#773 3734cab8).
        if let Some(seen) = self.size_checked(id)
            && let Err(e) = self.event(id, Event::Observed(seen)).await
        {
            warn!(id, error = ?e, "failed to follow the torrent's files");
        }
        if !self.free(id, own) {
            return;
        }
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        // A read gone stale (its file went since) made a stub that isn't the torrent's: it goes.
        for (&i, change) in &changes {
            if !matches!(change, OffChange::Stub(Some(_))) {
                drop_off_read(torrent, i);
            }
        }
        let (Some(info), hash) = (&torrent.record.info, torrent.record.info_hash.clone()) else { return };
        let outs: BTreeSet<usize> = changes.iter().filter(|(i, change)| takes_out(torrent, **i, change)).map(|(i, _)| *i).collect();
        let range = |i: usize| (info.files[i].pieces.start, info.files[i].pieces.end);
        let failing = |i: usize, read: &OffRead| -> Vec<(u32, u32)> {
            info.files[i].pieces.clone().filter(|p| !read.matching.contains(p)).map(|p| (p, p + 1)).collect()
        };
        let mut pieces: Vec<(u32, u32)> = files.iter().map(|&i| range(i)).collect();
        // Out of librqbit and back: a stub is where its storage reads and writes the file, and what
        // librqbit has of a file it reads is only what hashes.
        let mut out = !files.is_empty();
        let (mut stubbed, mut kept) = (BTreeSet::new(), BTreeSet::new());
        for (&i, change) in &changes {
            match change {
                OffChange::Stub(read) => {
                    out |= outs.contains(&i);
                    pieces.extend(read.as_ref().map_or_else(|| vec![range(i)], |read| failing(i, read)));
                    torrent.record.stubs.insert(i);
                    torrent.record.notes.remove(&i);
                    if let Some(stub) = read.as_ref().and_then(|r| r.stub.as_ref().map(|(_, made)| *made)) {
                        notes::made(&mut torrent.record.notes, BTreeMap::from([(i, stub)]));
                    }
                    stubbed.insert(i);
                }
                OffChange::Kept(read) => {
                    out |= outs.contains(&i);
                    pieces.extend(failing(i, read));
                    notes::checked(&mut torrent.record.notes, &BTreeMap::from([(i, read.file)]), &BTreeSet::from([i]), &BTreeSet::new());
                    kept.insert(i);
                }
            }
            torrent.off_read.remove(&i);
        }
        let noted: BTreeSet<usize> = stubbed.iter().chain(&kept).copied().collect();
        if !noted.is_empty() {
            // A file read and found the torrent's keeps what it was before the read (rule 10).
            let before: notes::Before = changes
                .iter()
                .filter_map(|(&i, change)| match change {
                    OffChange::Kept(read) => Some((i, read.stamp)),
                    OffChange::Stub(_) => None,
                })
                .collect();
            self.refresh_notes_from(id, Notes::Of(noted), &before);
        }
        if !out {
            self.save();
            return;
        }
        let torrent = self.torrents.get_mut(&id).expect("just found");
        // 1. Written ahead, its notes with it: from here a crash checks it at the next start.
        torrent.record.let_go(&files);
        self.save();
        #[cfg(test)]
        if self.crashes_at(CrashAt::Flagged).await {
            return;
        }
        // 2. Kept aside as librqbit has it, then taken out: librqbit's last save lands in the stash,
        // which shares the file.
        let had = self.pieces(id);
        let Some(stash) = self.stash_of(id) else { return self.let_go_ended(id) };
        if let Err(e) = self.take_out(id).await {
            warn!(id, error = %e, "couldn't take the torrent out of librqbit to let go of a file: tried again later");
            return self.let_go_ended(id);
        }
        bitv::wait_for(&[(stash.bitv(), had)]).await;
        #[cfg(test)]
        if self.crashes_at(CrashAt::TakenOut).await {
            return;
        }
        // 3. Added back without those pieces, resuming; or, failing that, to check in full.
        let saved = bitv::path(&self.session_folder(), &hash);
        if let Err(e) = self.without(&stash, &pieces, &saved) {
            warn!(id, error = %e, "couldn't put back the pieces of a torrent letting go of a file: checked in full");
            bitv::forget(&saved);
        }
        // Listed and kept with what it's added back with while librqbit samples it, not what it had.
        self.polled_as_saved(id);
        if let Err(e) = self.carry_out(id).await {
            warn!(id, error = ?e, "couldn't add the torrent back once it let go of a file: checked in full once it's added");
            bitv::forget(&saved);
        }
        #[cfg(test)]
        if self.crashes_at(CrashAt::AddedBack).await {
            return;
        }
        // Its other files edited in place are checked again before it's added back, or its files still opened:
        // 4. comes then (`Actor::added_back`), and till then the flag stays, as for any crash from here.
        if self.torrents.get(&id).is_some_and(|t| matches!(t.lib, lib::Lib::Rechecking(_) | lib::Lib::Opening(_))) {
            return;
        }
        // 4.
        self.let_go_ended(id);
    }

    /// The let-go of torrent `id` is over: its flag cleared, and the stash it kept goes.
    pub(super) fn let_go_ended(&mut self, id: TorrentId) {
        if let Some(torrent) = self.torrents.get_mut(&id) {
            torrent.record.phase.let_go_ended();
        }
        self.save();
        self.save_undo();
    }

    /// The files of torrent `id` that it's to let go of: set Off, not at their paths (deleted or
    /// moved away by hand, or to the Trash), or being taken there by a Move to Trash under way, with
    /// a piece librqbit has wholly inside them. A piece shared with a neighbour doesn't count: one the
    /// torrent gets downloads it again after a let-go. Read each time, never stored. None of one
    /// librqbit doesn't hold, or whose destination is away.
    ///
    /// One a Move to Trash is taking counts from the moment it's set Off till the move ends, not once
    /// a size check sees it go: the torrent doesn't start till the step lets go of it (rule 6, #773
    /// `be22d24f`). One the Trash refused is at its path still, as the step's size check finds.
    pub(in super::super) fn off_gone(&self, id: TorrentId) -> BTreeSet<usize> {
        let Some(torrent) = self.torrents.get(&id) else { return BTreeSet::new() };
        let (Some(info), Some(handle)) = (&torrent.record.info, torrent.lib.torrent()) else { return BTreeSet::new() };
        if files::unavailable(&torrent.record.destination).is_some() {
            return BTreeSet::new();
        }
        // librqbit counts every byte of a piece it has that falls in the file: more than its shared
        // pieces hold is a piece of its own.
        let (had, shared) = (handle.stats().file_progress, info.shared_bytes());
        let whole = |i: usize| !info.files[i].padding && had.get(i).is_some_and(|had| *had > shared[i]);
        let going = self.work.files_going(id);
        let gone = |i: usize| !torrent.there.contains(&i) || going.contains(&i);
        (0..info.files.len()).filter(|&i| !torrent.record.gets(i) && gone(i) && whole(i)).collect()
    }

    /// What becomes of each of torrent `id`'s files set Off, not stubbed, as its own path holds it now
    /// (rule 6, [`gate::off`]): those with nothing there are stubbed; those read since they last changed
    /// are as their read found them. One still to read, or the torrent's as noted, isn't among them. None
    /// of one whose destination is away.
    pub(in super::super) fn off_changes(&self, id: TorrentId) -> BTreeMap<usize, OffChange> {
        let Some(torrent) = self.torrents.get(&id) else { return BTreeMap::new() };
        let Some(info) = &torrent.record.info else { return BTreeMap::new() };
        if files::unavailable(&torrent.record.destination).is_some() {
            return BTreeMap::new();
        }
        let paths = torrent.record.own_paths();
        off_files(&torrent.record)
            .filter_map(|i| {
                let (path, note) = (paths.get(i)?, torrent.record.notes.get(&i));
                let now = files::stamp(path);
                let at = Identity::at(path);
                let noted = notes::noted(note, at.as_ref());
                let fresh = |r: &&OffRead| r.fresh(&torrent.record, i, now.as_ref(), at.as_ref());
                match gate::off(noted, note.and_then(|n| n.kept), now.as_ref()) {
                    gate::Off::Kept => None,
                    gate::Off::Stub => Some((i, OffChange::Stub(None))),
                    gate::Off::Read => {
                        let read = torrent.off_read.get(&i).filter(fresh)?.clone();
                        Some((i, if read.off == gate::Off::Stub { OffChange::Stub(Some(read)) } else { OffChange::Kept(read) }))
                    }
                }
                .filter(|_| info.files.get(i).is_some_and(|f| !f.padding))
            })
            .collect()
    }

    /// Whether torrent `id` is to be taken out of librqbit for its files set Off ([`takes_out`]): until it
    /// is, it isn't started.
    pub(in super::super) fn off_takes_out(&self, id: TorrentId) -> bool {
        let Some(torrent) = self.torrents.get(&id) else { return false };
        self.off_changes(id).iter().any(|(i, change)| takes_out(torrent, *i, change))
    }

    /// Whether torrent `id`'s files go to the Trash or move (a Delete, a Move, a Move to Trash): what's read
    /// of its files set Off meanwhile is dropped.
    fn files_on_the_way(&self, id: TorrentId) -> bool {
        self.work.trashing_files(id)
            || self.torrents.get(&id).is_some_and(|t| matches!(t.lifecycle.phase, Phase::Deleting { .. } | Phase::Moving { .. }))
    }

    /// Reads torrent `id`'s files set Off, not stubbed, that changed since they were noted (or were never
    /// noted), off the actor, each once while it stays as it is ([`OffRead`]): each comes back as
    /// [`Message::OffRead`], which lets go of it.
    pub(super) fn read_off_files(&mut self, id: TorrentId) {
        // Not while its files go to the Trash or move (a Delete, a Move, a Move to Trash): what's read then
        // is dropped ([`Actor::off_read`]), so a step waiting for it would read again for ever, and a stub
        // made meanwhile would be left in its folder. The size check after a Move to Trash reads them.
        if self.files_on_the_way(id) {
            #[cfg(test)]
            self.skipped(id, super::landing::Skipped::OnTheWay);
            return;
        }
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        let Some(info) = torrent.record.info.clone() else { return };
        if files::unavailable(&torrent.record.destination).is_some() {
            #[cfg(test)]
            self.skipped(id, super::landing::Skipped::Unavailable);
            return;
        }
        let (own, paths, record, coarse) = (torrent.record.own_paths(), torrent.record.paths(), torrent.record.clone(), self.coarse);
        let off: Vec<_> = off_files(&record).filter_map(|i| Some((i, own.get(i)?.clone()))).collect();
        let looked = drives::ask(&record.destination, move || {
            let there = |(i, path): (usize, PathBuf)| Some((i, files::stamp(&path)?, Identity::at(&path), path));
            off.into_iter().filter_map(there).collect::<Vec<_>>()
        });
        // Its drive stopped answering just now: read at a size check once it does, as any unavailable.
        let Ok(looked) = looked else {
            #[cfg(test)]
            self.skipped(id, super::landing::Skipped::Unavailable);
            return;
        };
        let Some(torrent) = self.torrents.get_mut(&id) else { return };
        for (i, now, at, path) in looked {
            let note = record.notes.get(&i);
            let noted = notes::noted(note, at.as_ref());
            if gate::off(noted, note.and_then(|n| n.kept), Some(&now)) != gate::Off::Read || self.work.reads_off(&record.info_hash, i) {
                continue;
            }
            if torrent.off_read.get(&i).is_some_and(|r| r.fresh(&record, i, Some(&now), at.as_ref())) {
                continue;
            }
            drop_off_read(torrent, i);
            let (Some(inbox), Some(stub)) = (self.inbox.upgrade(), record.stub_path(i)) else { continue };
            self.work.read_off(&record.info_hash, i);
            let (info, paths, destination) = (info.clone(), paths.clone(), record.destination.to_path_buf());
            let info_hash = record.info_hash.clone();
            #[cfg(test)]
            let (gate, job, by_hand, clock) =
                (self.hooks.off_reads.clone(), self.hooks.jobs.clone(), self.hooks.landing.is_some(), self.hooks.off_read_clock.clone());
            tokio::task::spawn_blocking(move || {
                #[cfg(test)]
                gate.wait();
                let started = std::time::SystemTime::now();
                #[cfg(test)]
                let started = clock.lock().unwrap().unwrap_or(started);
                let racy = coarse.unwrap_or_else(|| crate::platform::tick(&path)) + files::WRITE_LAG;
                // Landing by hand, no clock decides.
                #[cfg(test)]
                let racy = if by_hand { std::time::Duration::ZERO } else { racy };
                // A panic still answers: the key outlives the torrent, so nothing else would clear it.
                let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    read_off(&info, i, &path, now, noted, (started, racy), &paths, &destination, &stub)
                }))
                .unwrap_or(None);
                let _ = inbox.blocking_send(Message::OffRead { id, info_hash, index: i, read });
                #[cfg(test)]
                drop(job);
            });
        }
    }

    /// A read of torrent `id`'s file `index` set Off came back ([`Actor::read_off_files`]): kept, and the
    /// file let go of if the torrent is free.
    pub(super) async fn off_read(&mut self, id: TorrentId, info_hash: String, index: usize, read: Option<OffRead>) {
        self.work.off_read(info_hash, index);
        let on_the_way = self.files_on_the_way(id);
        let Some(torrent) = self.torrents.get_mut(&id) else {
            if let Some(read) = &read {
                drop_stub(read);
            }
            return;
        };
        drop_off_read(torrent, index);
        #[cfg(test)]
        {
            self.hooks.off_read_came += 1;
        }
        // Its files going to the Trash or moving: the stub it made goes, as it isn't the torrent's yet.
        if on_the_way {
            if let Some(read) = &read {
                drop_stub(read);
            }
            return;
        }
        if let Some(read) = read {
            torrent.off_read.insert(index, read);
        }
        self.let_go_of(id, None).await;
    }

    /// Whether torrent `id` can be taken out of librqbit now: librqbit has it, not checking it, it's
    /// one librqbit runs or holds stopped as it is, and nothing runs on its lane but `own`.
    fn free(&self, id: TorrentId, own: Option<u64>) -> bool {
        let Some(torrent) = self.torrents.get(&id) else { return false };
        // Not while its files are granted: that grant may yet find one that isn't its own, which is Files don't
        // match, and a torrent in it isn't free (#1407). The size check after the grant finds them again.
        if own.is_none() && torrent.granting.is_some() {
            return false;
        }
        let in_librqbit = match &torrent.lib {
            lib::Lib::In(handle) => !matches!(handle.stats().state, TorrentStatsState::Initializing { .. }),
            lib::Lib::Adding(_) | lib::Lib::Resuming(_) | lib::Lib::Rechecking(_) | lib::Lib::Opening(_) | lib::Lib::Out => false,
        };
        let phase = match &torrent.lifecycle.phase {
            Phase::Ready => true,
            // A check reads what's there; out of reach, missing files, unchecked or an error, it's
            // out of librqbit, and checked once it's back; being deleted, or partly, librqbit's
            // storage of it touches nothing.
            Phase::FetchingInfo
            | Phase::FetchFailed { .. }
            | Phase::CheckDue { .. }
            | Phase::Checking { .. }
            | Phase::Unchecked
            | Phase::FilesDontMatch { .. }
            | Phase::DestinationUnavailable { .. }
            | Phase::Error { .. }
            | Phase::DeleteFailed { .. }
            | Phase::Deleting { .. }
            | Phase::Deleted
            | Phase::Moving { .. } => false,
        };
        let idle = self.steps.machine().lane(id).all(|(seq, _)| Some(seq) == own);
        in_librqbit && phase && idle
    }

    /// Puts what `stash` kept of a torrent's pieces where librqbit looks for them (`saved`), without
    /// `pieces`.
    fn without(&mut self, stash: &Stash, pieces: &[(u32, u32)], saved: &Path) -> anyhow::Result<()> {
        #[cfg(test)]
        if std::mem::take(&mut self.hooks.fail_letting_go) {
            anyhow::bail!("a test's fault");
        }
        bitv::clear(&stash.bitv(), pieces.iter().copied()).context("failed to clear the pieces kept aside")?;
        stash.restore_pieces(saved)
    }

    /// Kills the engine here if a test says so: whether it did.
    #[cfg(test)]
    async fn crashes_at(&mut self, at: CrashAt) -> bool {
        let Some((_, crashed)) = self.hooks.crash_letting_go.take_if(|(when, _)| *when == at) else { return false };
        self.session.stop().await;
        self.hooks.killed = true;
        crashed.store(true, std::sync::atomic::Ordering::SeqCst);
        true
    }
}

/// Rule 6: torrent `record`'s files set Off, not stubbed, whose file at their own path isn't the torrent's
/// as noted ([`gate::off`]): changed since noted, never noted, gone or never there. Read again as it's
/// added back, one not there has none of its pieces hash, so none is handed back (#773 `76a356ec`).
pub(in super::super) fn off_to_read(record: &Record) -> BTreeSet<usize> {
    let own = record.own_paths();
    off_files(record)
        .filter(|&i| {
            let Some(path) = own.get(i) else { return false };
            let note = record.notes.get(&i);
            let noted = notes::noted(note, Identity::at(path).as_ref());
            gate::off(noted, note.and_then(|n| n.kept), files::stamp(path).as_ref()) != gate::Off::Kept
        })
        .collect()
}

/// The files of `record` set Off, not padding, not stubbed, by index.
fn off_files(record: &Record) -> impl Iterator<Item = usize> + '_ {
    let count = record.info.as_ref().map_or(0, |info| info.files.len());
    (0..count).filter(|&i| !record.gets(i) && !record.stubs.contains(&i) && record.info.as_ref().is_some_and(|info| !info.files[i].padding))
}

/// What the person's file at `path`, file `index` of torrent `info`, set Off, holds as librqbit would
/// read it, its neighbours at their `paths` (rule 6): none if it isn't as `now` says any more. If it
/// isn't the torrent's (by its note, `noted`), its stub is made at `stub` with the bytes of the pieces
/// of it that hash, the rest a hole: nothing is written into the person's file.
#[allow(clippy::too_many_arguments)]
fn read_off(
    info: &super::super::store::Info,
    index: usize,
    path: &Path,
    now: Stamp,
    noted: lifecycle::disk::Noted,
    (started, racy): (std::time::SystemTime, std::time::Duration),
    paths: &[std::path::PathBuf],
    destination: &Path,
    stub: &Path,
) -> Option<OffRead> {
    let file = reuse::open(path)?;
    let layout = reuse::Layout::of(info)?;
    let (matching, found) = layout.read_off(index, &file, paths);
    if files::stamp(path) != Some(now) {
        return None;
    }
    // A file written within `racy` before this read started may have been read half written, with its time
    // already new: it isn't vouched for, and is read again at the next pass.
    if now.modified.is_some_and(|m| started.duration_since(m).is_ok_and(|since| since < racy)) {
        return None;
    }
    let empty = file.metadata().ok()?.len() == 0;
    let off = gate::off_read(noted, found.reading(empty));
    let matching: BTreeSet<u32> = matching.into_iter().filter_map(|p| u32::try_from(p).ok()).collect();
    let made = match off {
        gate::Off::Kept | gate::Off::Read => None,
        gate::Off::Stub => make_stub(&layout, index, &matching, &file, destination, stub),
    };
    Some(OffRead { stamp: now, file: Identity::of_file(&file)?, matching, off, stub: made.map(|made| (stub.to_path_buf(), made)) })
}

/// Makes file `index`'s stub at `stub`, with its bytes of `pieces` copied from the person's `file`:
/// none if there are none, or it can't be made. A file of Phantom's left at its path (a crash before it was stubbed) goes
/// first; anything else there keeps it from being made, and what's written goes aside.
fn make_stub(
    layout: &reuse::Layout,
    index: usize,
    pieces: &BTreeSet<u32>,
    file: &std::fs::File,
    destination: &Path,
    stub: &Path,
) -> Option<Identity> {
    use crate::platform::fs::OpenOptionsExt;
    // Nothing to copy: it's made as librqbit first writes into it, if ever.
    if pieces.is_empty() {
        return None;
    }
    super::super::storage::make_folders(destination, stub.parent()?).ok()?;
    if std::fs::symlink_metadata(stub).is_ok_and(|m| m.is_file()) {
        std::fs::remove_file(stub).ok()?;
    }
    let made = std::fs::OpenOptions::new().read(true).write(true).create_new(true).open_no_follow(stub).ok()?;
    let pieces = pieces.iter().map(|p| u64::from(*p)).collect();
    if layout.copy(index, &pieces, file, &made).and_then(|_| made.sync_all()).is_err() {
        let _ = std::fs::remove_file(stub);
        return None;
    }
    Identity::of_file(&made)
}

/// Forgets what a read of file `index` found, and the stub it made if it isn't the torrent's yet.
fn drop_off_read(torrent: &mut super::Torrent, index: usize) {
    if let Some(read) = torrent.off_read.remove(&index)
        && !torrent.record.stubs.contains(&index)
    {
        drop_stub(&read);
    }
}

/// Removes the stub `read` made, if it's still the one at its path, and Phantom's folders it leaves empty.
fn drop_stub(read: &OffRead) {
    let Some((path, stub)) = &read.stub else { return };
    if Identity::at(path).is_some_and(|at| at.is(stub)) {
        let _ = std::fs::remove_file(path);
    }
    // Up to Phantom's folder, those left empty.
    for dir in path.ancestors().skip(1) {
        let removed = super::super::trash::remove_empty(dir, false).unwrap_or(false);
        if !removed || dir.file_name().is_some_and(|n| n == super::super::store::PHANTOM) {
            break;
        }
    }
}

/// Whether `torrent`'s file `index` set Off, as `change` finds it, takes the torrent out of librqbit to
/// be added back (rule 6): a file read always (stubbed, its storage reads the stub; or noted anew, without
/// a piece librqbit has that doesn't hash); one gone if librqbit has any of it, or may write its part of a
/// piece it shares with a file the torrent gets, which its storage then makes only at its stub
/// (`storage::Files::write`). Else its stub is only marked.
fn takes_out(torrent: &super::Torrent, index: usize, change: &OffChange) -> bool {
    let Some(info) = &torrent.record.info else { return false };
    let Some(file) = info.files.get(index) else { return false };
    let handle = torrent.lib.torrent();
    let had = || handle.is_some_and(|h| h.stats().file_progress.get(index).is_some_and(|had| *had > 0));
    let shares = || {
        let of = &file.pieces;
        info.files.iter().enumerate().any(|(j, f)| {
            j != index && !f.padding && f.len > 0 && torrent.record.gets(j) && f.pieces.start < of.end && of.start < f.pieces.end
        })
    };
    match change {
        OffChange::Stub(Some(_)) => true,
        OffChange::Stub(None) => had() || shares(),
        OffChange::Kept(read) => {
            let haves = handle.and_then(|h| h.pieces()).unwrap_or_default();
            let has = |p: u32| haves.get((p / 8) as usize).is_some_and(|byte| byte & (0x80 >> (p % 8)) != 0);
            file.pieces.clone().any(|p| !read.matching.contains(&p) && has(p))
        }
    }
}
