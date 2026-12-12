//! A Move to Trash's hold on librqbit's storage (#151, [ADR 0014]): [`Storage::take`] moves a torrent's
//! files to the Trash with librqbit's changes to them held still around each, and closes each as it
//! goes, so nothing reads it, writes it or seeds it from there, and whatever was kept aside of it goes.
//! The actor then lets go of its pieces (`actor/letgo.rs`). Its undo puts it back and checks the
//! torrent, which reads it at its path.
//!
//! The one job here apart from the gate's state ([`super::storage`]): it holds the torrent's
//! `changes` lock for writing, which each change librqbit makes holds for reading.
//!
//! [ADR 0014]: ../../../docs/adr/0014-surprises-stop-check-decides.md

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use super::slots::Opened;
use super::storage::{Storage, Torrent};
use super::trash::{self, Carried, Plan, Trash};

impl Storage {
    /// Moves `plan`'s items of torrent `info_hash` to the Trash, its files `files` (by index and
    /// path), telling `went` of each that goes, until `stop`: [`trash::carry_out_until`], each item
    /// moving with librqbit's changes to the torrent's files held still, and closed as it goes, so
    /// nothing of librqbit's writes it in the Trash: each waits for the write under way, however long its
    /// drive takes (#1116); a read under way goes on. On the blocking task that moves it, never the actor's.
    pub(super) fn take(
        &self,
        info_hash: &str,
        plan: &Plan,
        files: &[(usize, PathBuf)],
        trash: &Trash,
        went: impl FnMut(&trash::Trashed),
        stop: &AtomicBool,
    ) -> Carried {
        let torrent = self.torrent(info_hash);
        // Let go of first, on every drive: nothing of Phantom's holds what moves (#1157). Each use until
        // it goes opens it, and closes it after.
        torrent.slots.rest(|index| files.iter().any(|(i, _)| *i == index));
        trash::carry_out_holding(plan, trash, went, stop, |take| {
            // Poisoned only by a panic while a move held it: it guards no data, so that means nothing.
            let _held = torrent.waits(|| torrent.changes.write().unwrap_or_else(std::sync::PoisonError::into_inner));
            let taken = take();
            if let Ok(item) = &taken {
                let moved: BTreeSet<usize> = files.iter().filter(|(_, path)| *path == item.from).map(|(i, _)| *i).collect();
                torrent.close(&moved);
            }
            taken
        })
    }
}

impl Torrent {
    /// Closes the files `files` (by index), just moved to the Trash (a change waits for the
    /// move, and a read under way keeps the file it has), and what was kept aside of them goes.
    pub(super) fn close(&self, files: &BTreeSet<usize>) {
        self.slots.each(|index, _, file| {
            if files.contains(&index) {
                *file.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Opened::Closed(None);
                self.slots.parts().forget(index);
            }
        });
    }
}
