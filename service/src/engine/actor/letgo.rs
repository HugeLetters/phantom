//! Letting go of a file set Off that's gone from its path (rule 6 of
//! [How Phantom treats your files](../../../../../docs/how-phantom-treats-your-files.md), ADR 0015):
//! deleted or moved away by hand, or moved to the Trash by a Move to Trash. librqbit can't withdraw a
//! piece it has, and drops a peer whose piece it can't read, so the torrent is taken out of librqbit
//! and added back without that file's pieces. Its peers drop once, and connect again.
//!
//! Nothing is stored of which files are to be let go of: [`Actor::off_gone`] reads it from the files
//! and librqbit each time. The let-go itself is one go on the actor, so every command waits for it:
//!
//! 1. the record's `letting_go` flag is set and the files' notes dropped, in one save;
//! 2. the torrent is kept aside (its `.bitv`, in memory only, never named in a record) and taken out;
//! 3. what librqbit saved goes back without their pieces, and the torrent is added back, resuming;
//! 4. the flag is cleared.
//!
//! A crash after step 1 leaves the flag: the next start checks that torrent in full
//! (`actor::checks_at_start`). One before it leaves the file noted, and rule 10 checks it too.
//! A failure takes one of two paths: nothing changed (tried again at the next size check), or the
//! torrent is added back to check in full.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use librqbit::TorrentStatsState;
use proto::TorrentId;
use tracing::warn;

use super::super::bitv;
use super::super::files;
use super::super::probes;
use super::super::trashed::Trashed;
use super::super::undo::Stash;
use super::{Actor, Phase, lib};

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

/// The torrents whose open files are probed, by info hash, each with the files it's missing (by
/// index), whose handles are closed if they're deleted for good.
pub(in super::super) type Wanted = BTreeMap<String, BTreeSet<usize>>;

/// Probes the torrents `wanted` names every `every`, each in a thread of its own (an `fstat` of
/// an open file can hang on a network volume that stops answering), while `listening`: each probe
/// closes the files the torrent is missing that were deleted by hand, there and
/// then, so their space is freed at once, and the actor never touches the disk for it.
pub(super) fn watch(
    trashed: Trashed,
    wanted: tokio::sync::watch::Receiver<Wanted>,
    every: Duration,
    listening: impl Fn() -> bool + Send + Sync + 'static,
) {
    let probe: Arc<dyn Fn(&String, &BTreeSet<usize>) -> BTreeSet<usize> + Send + Sync> =
        Arc::new(move |hash, closable| trashed.close_deleted(hash, closable));
    probes::watch(probe, wanted, every, move |_, _| listening());
}

impl Actor {
    /// Takes torrent `id` out of librqbit and adds it back without the pieces of its files set Off
    /// and gone ([`Actor::off_gone`]), if it has any and it's free now (`own`: the step on its lane
    /// that lets go, a Move to Trash's, which counts as idle). Found while it isn't free, nothing is
    /// recorded: the size check after it's free finds them again.
    pub(super) async fn let_go_of(&mut self, id: TorrentId, own: Option<u64>) {
        if !self.free(id, own) {
            return;
        }
        let files = self.off_gone(id);
        #[cfg(test)]
        if self.letting_go_held {
            return;
        }
        let Some(torrent) = self.torrents.get_mut(&id).filter(|_| !files.is_empty()) else { return };
        let (Some(info), hash) = (&torrent.record.info, torrent.record.info_hash.clone()) else { return };
        let pieces: Vec<(u32, u32)> = files.iter().map(|&i| (info.files[i].pieces.start, info.files[i].pieces.end)).collect();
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
        // 4.
        self.let_go_ended(id);
    }

    /// The let-go of torrent `id` is over: its flag cleared, and the stash it kept goes.
    fn let_go_ended(&mut self, id: TorrentId) {
        if let Some(torrent) = self.torrents.get_mut(&id) {
            torrent.record.letting_go = false;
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
        let going = self.file_trashes.get(&id).map(|trashing| trashing.files()).unwrap_or_default();
        let gone = |i: usize| !torrent.there.contains(&i) || going.contains(&i);
        (0..info.files.len()).filter(|&i| !torrent.record.gets(i) && gone(i) && whole(i)).collect()
    }

    /// Whether torrent `id` can be taken out of librqbit now: librqbit has it, not checking it, it's
    /// one librqbit runs or holds stopped as it is, and nothing runs on its lane but `own`.
    fn free(&self, id: TorrentId, own: Option<u64>) -> bool {
        let Some(torrent) = self.torrents.get(&id) else { return false };
        let in_librqbit = match &torrent.lib {
            lib::Lib::In(handle) => !matches!(handle.stats().state, TorrentStatsState::Initializing { .. }),
            lib::Lib::Adding(_) | lib::Lib::Resuming(_) | lib::Lib::Out => false,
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
        let idle = self.steps.machine().lanes.get(&id).is_none_or(|lane| lane.iter().all(|seq| Some(*seq) == own));
        in_librqbit && phase && idle
    }

    /// Puts what `stash` kept of a torrent's pieces where librqbit looks for them (`saved`), without
    /// `pieces`.
    fn without(&mut self, stash: &Stash, pieces: &[(u32, u32)], saved: &Path) -> anyhow::Result<()> {
        #[cfg(test)]
        if std::mem::take(&mut self.fail_letting_go) {
            anyhow::bail!("a test's fault");
        }
        bitv::clear(&stash.bitv(), pieces.iter().copied()).context("failed to clear the pieces kept aside")?;
        stash.restore_pieces(saved)
    }

    /// Kills the engine here if a test says so: whether it did.
    #[cfg(test)]
    async fn crashes_at(&mut self, at: CrashAt) -> bool {
        let Some((_, crashed)) = self.crash_letting_go.take_if(|(when, _)| *when == at) else { return false };
        self.session.stop().await;
        self.killed = true;
        crashed.store(true, std::sync::atomic::Ordering::SeqCst);
        true
    }
}
