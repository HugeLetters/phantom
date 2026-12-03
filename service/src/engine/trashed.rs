//! librqbit's storage of every torrent ([`Files`], #374), and a Move to Trash's hold on it (#151,
//! [ADR 0014]).
//!
//! - A Move to Trash [takes](Trashed::take) each file with librqbit's changes to the torrent's files
//!   held still around it, and closes it as it goes: librqbit's storage has nothing of it open once
//!   it's in the Trash, so nothing reads it, writes it or seeds it from there, and whatever was kept
//!   aside of it goes. The actor then lets go of its pieces (`machine::letgo`). Its undo puts it
//!   back and checks the torrent, which reads it at its path.
//! - A file deleted by hand while librqbit has it open is [closed](Trashed::close_deleted) off the actor, so
//!   its space is freed (#244).
//!
//! [ADR 0014]: ../../../docs/adr/0014-surprises-stop-check-decides.md

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

use anyhow::{Context, Result, bail};
use librqbit::storage::TorrentStorage;
use librqbit::{ManagedTorrentShared, TorrentMetadata};
use tracing::warn;

use super::notes::Identity;
use super::parts::Parts;
use super::slots::{Granting, Handle, Opened, Refused, Slots};
use super::trash::{self, Carried, Plan, Trash};
use super::undo::{Entry, Running};

/// The open files of every torrent, shared by the actor and every storage librqbit gets.
#[derive(Clone, Default)]
pub struct Trashed {
    torrents: Arc<Mutex<HashMap<String, Arc<Torrent>>>>,
    /// Where what librqbit writes into a file it may not is kept (`parts::dir`), so it outlasts a
    /// restart: none in a test that doesn't say, which keeps nothing aside.
    parts: Option<PathBuf>,
    #[cfg(test)]
    hook: Option<Hook>,
    #[cfg(test)]
    reads_of: Option<ReadsOf>,
}

/// Where a test holds librqbit's storage: as it reads a file (a check does, piece by piece), or
/// with that file in hand, changes one (a write, its length set, a removal), or sets a length on a
/// file found in place.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    Read,
    Change,
    Length,
    /// A read with its file in hand, as one from a disk that doesn't answer holds it.
    Reading,
    /// A probe closing a file deleted by hand ([`Trashed::close_deleted`]), off the actor.
    Close,
}

/// A test's hold on librqbit's storage: it returns once what's at `At` may go on.
#[cfg(test)]
pub type Hook = Arc<dyn Fn(At) + Send + Sync>;

/// A test's hold on librqbit's reads of torrent `.0` (its info hash): it returns once the read may go on.
#[cfg(test)]
pub type ReadsOf = Arc<dyn Fn(&str) + Send + Sync>;

/// A torrent's open files, shared by every storage of it.
#[derive(Default)]
struct Torrent {
    /// Held to read by each change librqbit makes to a file while it makes it, to write while a
    /// file moves to the Trash: a move waits for the change under way, and none reaches the file
    /// meanwhile.
    changes: RwLock<()>,
    /// Its open files, which every storage of it has a handle of.
    slots: Arc<Slots>,
    /// The pieces its storage found a byte other than zero in since it was last opened.
    shown: Mutex<Shown>,
}

/// The pieces of a torrent its storage read or wrote a byte other than zero in, since it was opened
/// (#374): a check reads every piece through it, so as the check ends these are the pieces that hold
/// more than zeros. A piece of zeros alone proves nothing of whose a file is: any file of zeros
/// holds it. One bit per piece, most significant first, as librqbit saves the pieces it has.
#[derive(Default)]
struct Shown {
    piece_length: u64,
    /// Where each file starts in the torrent, by index.
    starts: Vec<u64>,
    bits: Vec<u8>,
    /// The pieces, by file, whose bytes of it were read from what's kept aside, the file holding other
    /// bytes there or none (#621): a check didn't find those in the file, whatever they hash to.
    lent: BTreeMap<usize, Vec<u8>>,
    /// What each file's own bytes held, as read (ADR 0015).
    marks: Marks,
}

/// librqbit's write unit: it writes a piece in chunks of this size, and hashes it once all are in.
const BLOCK: u64 = 16 << 10;

/// What a check read of each file's own bytes (ADR 0015): per 16 KiB block of each piece, whether a
/// byte other than zero was read, from the file itself, before what's kept aside is laid over it. A
/// byte past the file's end is zero (not downloaded yet). A read that failed other than at the end
/// marks the file unreadable. A block shared by two files is marked by each one's own bytes in it.
/// Only reads count: a check reads every piece, and the marks are taken as it ends.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Marks {
    piece_length: u64,
    /// The torrent's length: its last piece is short.
    total: u64,
    /// One bit per block of every piece (`piece * blocks per piece + block`), most significant first: a byte
    /// other than zero was read in the block, from any file. A block two files share is marked by either.
    seen: Vec<u8>,
    files: Vec<Own>,
}

/// One file's marks.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
struct Own {
    /// Where the file starts in the torrent, and its length.
    start: u64,
    len: u64,
    /// The first piece it has bytes in.
    first: u64,
    /// One bit per block of the pieces it spans (`first` on), most significant first.
    bits: Vec<u8>,
    unreadable: bool,
    /// Where a read found the file to end, short of its length: bytes from there are not downloaded yet.
    ends: Option<u64>,
}

impl Marks {
    /// No byte seen yet, of files `files` (start in the torrent, length) with pieces of `piece_length`.
    fn new(piece_length: u64, files: impl Iterator<Item = (u64, u64)>) -> Self {
        let per = piece_length.div_ceil(BLOCK).max(1);
        let files: Vec<Own> = files
            .map(|(start, len)| match (len, piece_length) {
                (0, _) | (_, 0) => Own { start, len, ..Own::default() },
                _ => {
                    let (first, last) = (start / piece_length, (start + len - 1) / piece_length);
                    Own { start, len, first, bits: vec![0; ((last - first + 1) * per).div_ceil(8) as usize], unreadable: false, ends: None }
                }
            })
            .collect();
        let total = files.iter().map(|own| own.start + own.len).max().unwrap_or(0);
        let blocks = if piece_length == 0 { 0 } else { total.div_ceil(piece_length) * per };
        Self { piece_length, total, seen: vec![0; blocks.div_ceil(8) as usize], files }
    }

    /// Notes that file `file`'s own bytes `buf`, at `offset` in it, as read.
    fn saw(&mut self, file: usize, offset: u64, buf: &[u8]) {
        let (length, per) = (self.piece_length, self.piece_length.div_ceil(BLOCK).max(1));
        let (Some(own), seen) = (self.files.get_mut(file), &mut self.seen) else { return };
        if length == 0 || own.bits.is_empty() {
            return;
        }
        let at = own.start + offset;
        let mut done = 0;
        while done < buf.len() {
            let here = at + done as u64;
            let (piece, within) = (here / length, here % length);
            // To the end of its block, or of its piece if that comes first.
            let upto = (((within / BLOCK + 1) * BLOCK).min(length) - within) as usize;
            let end = (done + upto).min(buf.len());
            if buf[done..end].iter().any(|b| *b != 0) {
                if let Some(bit) = piece.checked_sub(own.first).map(|p| p * per + within / BLOCK)
                    && let Some(byte) = own.bits.get_mut((bit / 8) as usize)
                {
                    *byte |= 0x80 >> (bit % 8);
                }
                let bit = piece * per + within / BLOCK;
                if let Some(byte) = seen.get_mut((bit / 8) as usize) {
                    *byte |= 0x80 >> (bit % 8);
                }
            }
            done = end;
        }
    }

    /// Notes that a read of file `file` found it ending at `at`, short of its length.
    fn cut(&mut self, file: usize, at: u64) {
        if let Some(own) = self.files.get_mut(file) {
            own.ends = Some(own.ends.map_or(at, |ends| ends.min(at)));
        }
    }

    /// Notes that a read of file `file` failed, other than at its end.
    fn unreadable(&mut self, file: usize) {
        if let Some(own) = self.files.get_mut(file) {
            own.unreadable = true;
        }
    }

    /// The marks of the blocks file `file` has bytes of in `piece`: none if it has none there.
    fn of(&self, file: usize, piece: u64) -> Option<impl Iterator<Item = bool> + '_> {
        let (own, length) = (self.files.get(file)?, self.piece_length);
        let per = length.div_ceil(BLOCK).max(1);
        let (from, to) = ((piece * length).max(own.start), ((piece + 1) * length).min(own.start + own.len));
        if length == 0 || from >= to || own.bits.is_empty() {
            return None;
        }
        let (first, last) = ((from - piece * length) / BLOCK, (to - 1 - piece * length) / BLOCK);
        let base = piece.checked_sub(own.first)? * per;
        Some((first..=last).map(move |block| {
            let bit = base + block;
            own.bits.get((bit / 8) as usize).is_some_and(|byte| byte & (0x80 >> (bit % 8)) != 0)
        }))
    }

    /// Whether file `file`'s own bytes in `piece` hold a byte other than zero.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn holds(&self, file: usize, piece: u64) -> bool {
        self.of(file, piece).is_some_and(|mut blocks| blocks.any(|b| b))
    }

    /// Whether every block of `piece` holds a byte other than zero (ADR 0015, Q1: a block of zeros, or past
    /// a file's end, is not downloaded yet), the file's own bytes in it included: a piece shared with a
    /// file that's absent or zero is never filled, whatever this file holds, nor one the file is cut short in.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn filled(&self, file: usize, piece: u64) -> bool {
        let (per, from, to) = (self.piece_length.div_ceil(BLOCK).max(1), piece * self.piece_length, (piece + 1) * self.piece_length);
        let to = to.min(self.total);
        if self.piece_length == 0 || from >= to {
            return false;
        }
        let every = (0..(to - from).div_ceil(BLOCK)).all(|block| {
            let bit = piece * per + block;
            self.seen.get((bit / 8) as usize).is_some_and(|byte| byte & (0x80 >> (bit % 8)) != 0)
        });
        let cut = self.files.get(file).is_some_and(|own| own.ends.is_some_and(|ends| to.min(own.start + own.len) > own.start + ends));
        every && !cut && self.of(file, piece).is_some_and(|mut blocks| blocks.all(|b| b))
    }

    /// Whether a read of file `file` failed other than at its end.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_unreadable(&self, file: usize) -> bool {
        self.files.get(file).is_some_and(|own| own.unreadable)
    }
}

impl Shown {
    /// Marks the pieces `[from, to)` of file `file` is in as read from what's kept aside.
    fn lent(&mut self, file: usize, from: u64, to: u64) {
        let (Some(&start), Some(length)) = (self.starts.get(file), std::num::NonZeroU64::new(self.piece_length)) else { return };
        if from >= to {
            return;
        }
        let bits = self.lent.entry(file).or_insert_with(|| vec![0; self.bits.len()]);
        for piece in (start + from) / length..=(start + to - 1) / length {
            if let Some(byte) = bits.get_mut((piece / 8) as usize) {
                *byte |= 0x80 >> (piece % 8);
            }
        }
    }

    /// Marks the pieces `buf`, at `offset` in file `file`, has a byte other than zero in.
    fn saw(&mut self, file: usize, offset: u64, buf: &[u8]) {
        let (Some(&start), Some(length)) = (self.starts.get(file), std::num::NonZeroU64::new(self.piece_length)) else { return };
        let (at, length) = (start + offset, length.get());
        let mut done = 0;
        while done < buf.len() {
            let piece = (at + done as u64) / length;
            let upto = (((piece + 1) * length - at) as usize).min(buf.len());
            if buf[done..upto].iter().any(|b| *b != 0)
                && let Some(byte) = self.bits.get_mut((piece / 8) as usize)
            {
                *byte |= 0x80 >> (piece % 8);
            }
            done = upto;
        }
    }
}

impl Trashed {
    /// Keeping what librqbit writes into a file it may not in `dir` (`parts::dir`).
    pub fn keeping_parts_in(self, dir: PathBuf) -> Self {
        Self { parts: Some(dir), ..self }
    }

    /// With librqbit's storage holding at `hook`.
    #[cfg(test)]
    pub fn with_hook(self, hook: Hook) -> Self {
        Self { hook: Some(hook), ..self }
    }

    /// With each read librqbit's storage makes held at `reads_of`, given its torrent's info hash.
    #[cfg(test)]
    pub fn with_reads_of(self, reads_of: ReadsOf) -> Self {
        Self { reads_of: Some(reads_of), ..self }
    }

    /// Where librqbit's storage holds now.
    #[cfg(test)]
    pub fn hook(&self) -> Option<Hook> {
        self.hook.clone()
    }

    /// Moves `plan`'s items of torrent `info_hash` to the Trash, its files `files` (by index and
    /// path), telling `went` of each that goes, until `stop`: [`trash::carry_out_until`], each item
    /// moving with librqbit's changes to the torrent's files held still, and closed as it goes, so
    /// nothing of librqbit's reaches it in the Trash. A read under way is waited for. On the blocking
    /// task that moves it, never the actor's.
    pub fn take(
        &self,
        info_hash: &str,
        plan: &Plan,
        files: &[(usize, PathBuf)],
        trash: &Trash,
        went: impl FnMut(&trash::Trashed),
        stop: &AtomicBool,
    ) -> Carried {
        let torrent = self.torrent(info_hash);
        trash::carry_out_holding(plan, trash, went, stop, |take| {
            // Poisoned only by a panic while a move held it: it guards no data, so that means nothing.
            let _held = torrent.changes.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            let taken = take();
            if let Ok(item) = &taken {
                let moved: BTreeSet<usize> = files.iter().filter(|(_, path)| *path == item.from).map(|(i, _)| *i).collect();
                torrent.close(&moved);
            }
            taken
        })
    }

    /// Runs `put_back` (an undo of a Move to Trash putting its files back, its own new copies `copies`
    /// (by index) going to the Trash first) with librqbit's changes to torrent `info_hash`'s files
    /// held still, then closes each of `copies` that's no longer at its path: nothing of librqbit's
    /// reaches a copy in the Trash. On a blocking task, never the actor's.
    pub fn putting_back<T>(&self, info_hash: &str, copies: &BTreeSet<usize>, put_back: impl FnOnce() -> T) -> T {
        let torrent = self.torrent(info_hash);
        let _held = torrent.changes.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        let put = put_back();
        let mut gone = BTreeSet::new();
        torrent.slots.each(|index, path, file| {
            let opened = file.read().unwrap_or_else(std::sync::PoisonError::into_inner);
            if copies.contains(&index)
                && let Opened::Open(f) | Opened::Closed(Some(f)) = &*opened
                && moved(path, f)
            {
                gone.insert(index);
            }
        });
        torrent.close(&gone);
        put
    }

    /// What's kept aside of each torrent neither in `listed` (by info hash) nor named by the undo
    /// stack `stack` goes: nothing can bring it back with its pieces. At a start, before any torrent
    /// is added to librqbit; then whenever the stack changes.
    pub fn keep_parts_of(&self, stack: &::undo::State<Running, Entry, proto::TorrentCommand>, listed: &BTreeSet<String>) {
        let kept: BTreeSet<String> = listed.iter().cloned().chain(super::undo::machine::info_hashes(stack)).collect();
        let hashes: Vec<String> = self.torrents.lock().unwrap().keys().cloned().collect();
        for hash in hashes.iter().filter(|h| !kept.contains(*h)) {
            self.torrent(hash).slots.parts().forget_all();
        }
        let Some(dir) = &self.parts else { return };
        for torrent in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if !kept.contains(&*torrent.file_name().to_string_lossy()) {
                let _ = std::fs::remove_dir_all(torrent.path());
            }
        }
    }

    /// The files librqbit's storage of torrent `info_hash` has open that aren't the ones at their
    /// paths any more (replaced, moved or deleted by hand, or put there where none was), by index: librqbit's pieces of them are
    /// of the files it has open, not of what's there. One being read or written now counts, as
    /// nothing can tell. Each is probed on disk (`fstat`, `stat`).
    pub fn replaced(&self, info_hash: &str) -> BTreeSet<usize> {
        let mut replaced = BTreeSet::new();
        self.torrent(info_hash).slots.each(|index, path, file| {
            let moved = match file.try_read() {
                Ok(opened) => match &*opened {
                    Opened::Open(file) | Opened::Closed(Some(file)) => moved(path, file),
                    // None was there as it was opened: one there now is another.
                    Opened::Closed(None) => path.is_some_and(|p| std::fs::symlink_metadata(p).is_ok()),
                    Opened::HandedOn => false,
                },
                Err(_) => true,
            };
            if moved {
                replaced.insert(index);
            }
        });
        replaced
    }

    /// The files librqbit's storage of torrent `info_hash` has open, by index, wherever they are now;
    /// one being opened or closed now counts. Only what's in memory, so the actor may ask.
    pub fn open(&self, info_hash: &str) -> BTreeSet<usize> {
        let mut open = BTreeSet::new();
        self.torrent(info_hash).slots.each(|index, _, file| {
            if file.try_read().map_or(true, |opened| matches!(&*opened, Opened::Open(_) | Opened::Closed(Some(_)))) {
                open.insert(index);
            }
        });
        open
    }

    /// Opens the files `files` (by index) of torrent `info_hash` for writing, each as `granting` says it
    /// may be ([`Slots::grant`]): as the actor lets the torrent run. Why each that wasn't, by index. On a
    /// blocking task, never the actor's.
    pub fn grant(&self, info_hash: &str, granting: &Granting, files: &BTreeSet<usize>) -> Vec<(usize, Refused)> {
        granting.grant(&self.torrent(info_hash).slots, files)
    }

    /// A probe of torrent `info_hash` off the actor: closes the files `closable` (those missing, or
    /// let go of) that are gone for good (deleted by hand while librqbit has them open: no name left
    /// anywhere), so their space is freed at once; one moved elsewhere has its space still, and stays
    /// open. Probes each (`fstat`), so never on the actor; waits for nothing, as [`Trashed::let_go`]:
    /// one librqbit is reading or opening now is left for the next probe. Which of them it closed.
    pub fn close_deleted(&self, info_hash: &str, closable: &BTreeSet<usize>) -> BTreeSet<usize> {
        let Some(torrent) = self.torrents.lock().unwrap().get(info_hash).cloned() else { return BTreeSet::new() };
        let mut closed = BTreeSet::new();
        torrent.slots.each(|index, _, file| {
            if !closable.contains(&index) {
                return;
            }
            #[cfg(test)]
            if let Some(hook) = &self.hook {
                hook(At::Close);
            }
            if let Ok(mut opened) = file.try_write()
                && unlinked(&opened)
            {
                *opened = Opened::Closed(None);
                closed.insert(index);
            }
        });
        closed.iter().for_each(|index| torrent.slots.parts().forget(*index));
        closed
    }

    /// The files Phantom made of torrent `info_hash` since this was last asked, by index: to be noted
    /// Made ([`super::notes`]).
    pub fn take_made(&self, info_hash: &str) -> BTreeMap<usize, Identity> {
        let Some(torrent) = self.torrents.lock().unwrap().get(info_hash).cloned() else { return BTreeMap::new() };
        torrent.slots.take_made()
    }

    /// Which file each of torrent `info_hash`'s storage has open is, by index ([`Slots::identities`]):
    /// those a check just read, as it ends. Only `fstat`s of what's open, so the actor may ask.
    pub fn identities(&self, info_hash: &str) -> BTreeMap<usize, Option<Identity>> {
        let Some(torrent) = self.torrents.lock().unwrap().get(info_hash).cloned() else { return BTreeMap::new() };
        torrent.slots.identities()
    }

    /// Runs `f` while every file of torrent `info_hash` is in use, as by a read or a write of librqbit's.
    #[cfg(test)]
    pub fn in_use(&self, info_hash: &str, f: impl FnOnce()) {
        self.torrent(info_hash).slots.in_use(f);
    }

    /// The pieces of torrent `info_hash` its storage found a byte other than zero in since it was last
    /// opened, one bit each, most significant first (`bitv`'s layout); none known: none.
    pub fn shown(&self, info_hash: &str) -> Vec<u8> {
        let Some(torrent) = self.torrents.lock().unwrap().get(info_hash).cloned() else { return Vec::new() };
        torrent.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner).bits.clone()
    }

    /// The pieces, by file, whose bytes of it its storage read from what's kept aside since it was
    /// last opened, the file holding other bytes there or none: one bit each, as [`Trashed::shown`]. A
    /// check didn't find them in the file (#621).
    pub fn lent(&self, info_hash: &str) -> BTreeMap<usize, Vec<u8>> {
        let Some(torrent) = self.torrents.lock().unwrap().get(info_hash).cloned() else { return BTreeMap::new() };
        torrent.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner).lent.clone()
    }

    /// What its storage read of each file of torrent `info_hash`'s own bytes since it was last opened
    /// (ADR 0015); none known: none.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn marks(&self, info_hash: &str) -> Marks {
        let Some(torrent) = self.torrents.lock().unwrap().get(info_hash).cloned() else { return Marks::default() };
        torrent.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner).marks.clone()
    }

    /// Runs `f` while every file of torrent `info_hash` is being written, as by a write of librqbit's.
    #[cfg(test)]
    pub fn writing(&self, info_hash: &str, f: impl FnOnce()) {
        self.torrent(info_hash).slots.writing(f);
    }

    /// Closes the files `files` (by index) of torrent `info_hash`, let go of (set Off and gone from
    /// their paths), so librqbit reads none of them any more, and the torrent is to be added back
    /// without their pieces. Touches no disk. Waits for nothing: one librqbit is reading or opening
    /// now is left open, for the next probe to find again. Which of them it closed.
    pub fn let_go(&self, info_hash: &str, files: &BTreeSet<usize>) -> BTreeSet<usize> {
        let torrent = self.torrent(info_hash);
        let mut closed = BTreeSet::new();
        torrent.slots.each(|index, _, file| {
            if !files.contains(&index) {
                return;
            }
            // Swapped under the slot's own lock, which every read and write of it holds: the next
            // one finds it not there (and a write makes it again at its path, as for any file set
            // Off that isn't there).
            if let Ok(mut opened) = file.try_write()
                && matches!(*opened, Opened::Open(_) | Opened::Closed(Some(_)))
            {
                *opened = Opened::Closed(None);
                closed.insert(index);
            }
        });
        // Its pieces are let go of: nothing kept of it is read or written in any more.
        closed.iter().for_each(|index| torrent.slots.parts().forget(*index));
        closed
    }

    /// librqbit's storage of torrent `info_hash`'s files, laid out as `layout`, in `destination`.
    pub(super) fn storage(&self, info_hash: &str, layout: Layout, destination: PathBuf) -> Files {
        Files {
            layout,
            destination,
            files: Handle::default(),
            lens: Arc::default(),
            torrent: self.torrent(info_hash),
            #[cfg(test)]
            hook: self.hook.clone(),
            #[cfg(test)]
            reads_of: self.reads_of.clone().map(|r| (r, info_hash.to_owned())),
        }
    }

    /// The torrent's open files, made once, with what was kept of them before a restart.
    fn torrent(&self, info_hash: &str) -> Arc<Torrent> {
        let mut torrents = self.torrents.lock().unwrap();
        if let Some(torrent) = torrents.get(info_hash) {
            return torrent.clone();
        }
        let slots = Arc::new(Slots::new(Parts::new(self.parts_of(info_hash))));
        let torrent = Arc::new(Torrent { slots, ..Torrent::default() });
        torrents.insert(info_hash.to_owned(), torrent.clone());
        torrent
    }

    fn parts_of(&self, info_hash: &str) -> Option<PathBuf> {
        self.parts.as_ref().map(|p| p.join(info_hash))
    }
}

impl Torrent {
    /// Closes the files `files` (by index), just moved to the Trash: waits for a read under way
    /// (a change waits for the move), and what was kept aside of them goes.
    fn close(&self, files: &BTreeSet<usize>) {
        self.slots.each(|index, _, file| {
            if files.contains(&index) {
                *file.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Opened::Closed(None);
                self.slots.parts().forget(index);
            }
        });
    }
}

/// Whether `opened` is a file with no name left anywhere: gone from disk, still open.
fn unlinked(opened: &Opened) -> bool {
    use std::os::unix::fs::MetadataExt;
    match opened {
        Opened::Open(file) | Opened::Closed(Some(file)) => file.metadata().is_ok_and(|m| m.nlink() == 0),
        Opened::Closed(None) | Opened::HandedOn => false,
    }
}

/// Where a torrent's files go and which it gets.
#[derive(Clone)]
pub struct Layout {
    /// librqbit's output folder: the destination, or the torrent's own folder in it.
    folder: PathBuf,
    /// The files it gets (those Normal); `None`: all of them.
    normal: Option<Arc<BTreeSet<usize>>>,
    /// The name of a torrent of one file's file, renamed (#331): librqbit names it as its info does.
    one_file: Option<PathBuf>,
}

impl Layout {
    pub fn new(folder: PathBuf, normal: Option<&[usize]>) -> Self {
        Self { folder, normal: normal.map(|n| Arc::new(n.iter().copied().collect())), one_file: None }
    }

    /// Its one file under `name` in its folder, whatever librqbit calls it: a torrent of one file
    /// renamed (#331).
    pub fn one_file_as(mut self, name: Option<PathBuf>) -> Self {
        self.one_file = name;
        self
    }

    /// Where librqbit's file at `relative` (in its output folder, as the info names it) is.
    fn at(&self, relative: &Path) -> PathBuf {
        self.folder.join(self.one_file.as_deref().unwrap_or(relative))
    }

    fn is_off(&self, index: usize) -> bool {
        self.normal.as_ref().is_some_and(|normal| !normal.contains(&index))
    }
}

/// librqbit's file storage (`FilesystemStorage`), but that `init` makes nothing and opens every
/// file there [closed](Opened::Closed) (#374): a check reads them and changes nothing, no file or
/// folder made, no length set. The actor [grants](Slots::grant) the files a torrent gets as it lets it
/// run. What's written into a closed file goes aside (`parts.rs`), read over it, and into it at its
/// grant. One that isn't there is made when librqbit writes into it (`O_EXCL`, so never over a file
/// put there since: that write goes aside too), as for a piece a file set Off shares with a file the
/// torrent gets (a stub), with the folders to it, but never the destination (#67). Nothing is ever
/// removed but what librqbit asks.
///
/// A file a Move to Trash took is closed as it goes ([`Trashed::take`]): from then on it's one that
/// isn't there. A write through a storage already taken is refused, as for every other file:
/// librqbit asks for the piece again.
pub(super) struct Files {
    layout: Layout,
    destination: PathBuf,
    /// Its files, as opened; padding (BEP 47) is never opened.
    files: Handle,
    /// Each file's length, by index.
    lens: Arc<Vec<u64>>,
    torrent: Arc<Torrent>,
    #[cfg(test)]
    hook: Option<Hook>,
    /// A test's hold on its reads, with its torrent's info hash.
    #[cfg(test)]
    reads_of: Option<(ReadsOf, String)>,
}

impl Files {
    #[cfg(test)]
    fn at(&self, at: At) {
        if let Some(hook) = &self.hook {
            hook(at);
        }
    }

    /// Writes `bufs`, one after another, at `offset` into file `index`, made first if it isn't
    /// there; aside if it's closed. Writing no bytes makes nothing (#376). Through a storage already
    /// taken, its peer late, it's refused ([`Handle::change`] refuses to make it).
    fn write(&self, index: usize, offset: u64, bufs: &[&[u8]]) -> Result<()> {
        // librqbit writes 0 bytes into the file before a chunk: that makes nothing (#376).
        if bufs.iter().all(|buf| buf.is_empty()) {
            return Ok(());
        }
        {
            let mut shown = self.torrent.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut at = offset;
            for buf in bufs {
                shown.saw(index, at, buf);
                at += buf.len() as u64;
            }
        }
        let _changing = self.torrent.changes.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        #[cfg(test)]
        self.at(At::Change);
        let written = self.files.read(index, |_, opened| {
            match opened {
                Opened::Open(file) => write_at(file, offset, bufs)?,
                Opened::Closed(Some(_)) => {
                    if !self.layout.is_off(index) {
                        warn!("a write into file {index}, which the torrent gets, before it was granted: kept aside");
                    }
                    self.keep(index, offset, bufs)?
                }
                Opened::Closed(None) | Opened::HandedOn => return Ok(false),
            }
            Ok(true)
        })?;
        if written {
            return Ok(());
        }
        if !self.made(index)? {
            return self.files.read(index, |_, _| self.keep(index, offset, bufs));
        }
        self.files.read(index, |_, opened| match opened {
            Opened::Open(f) => Ok(write_at(f, offset, bufs)?),
            _ => bail!("file {index} was handed on"),
        })
    }

    /// Keeps `bufs`, written at `offset` into file `index`, aside, synced: one that can't be fails
    /// the write.
    fn keep(&self, index: usize, offset: u64, bufs: &[&[u8]]) -> Result<()> {
        // Nothing writes a file aside that much but a loop: its shared pieces, again for a few that fail.
        let cap = self.lens.get(index).map_or(u64::MAX / 2, |len| 4 * len + (64 << 10));
        self.torrent.slots.parts().keep(index, offset, bufs, cap).with_context(|| format!("keeping a part of file {index} aside"))
    }

    /// File `index`'s bytes from `offset` into `buf`: what's in `file` (if it's open), with what's kept
    /// of it over them. All of them, or it fails. The ranges of them, in the file, whose kept bytes the
    /// file doesn't hold (#621).
    fn read_into(&self, index: usize, file: Option<&std::fs::File>, offset: u64, buf: &mut [u8]) -> Result<Vec<(u64, u64)>> {
        let read = match file {
            Some(file) => match read_up_to(file, offset, buf) {
                Ok(read) => read,
                Err(e) => {
                    self.torrent.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner).marks.unreadable(index);
                    return Err(e.into());
                }
            },
            None => 0,
        };
        // The file's own bytes, before what's kept aside is laid over them (ADR 0015): up to its end, which
        // is where a read that fails for it stops, so the last of them are seen too.
        if read < buf.len() && file.is_some() {
            self.torrent.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner).marks.cut(index, offset + read as u64);
        }
        if read > 0 {
            self.torrent.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner).marks.saw(index, offset, &buf[..read]);
        }
        let parts = self.torrent.slots.parts();
        if read == buf.len() && !parts.has(index) {
            return Ok(Vec::new());
        }
        if let Some(lent) = parts.read_over(index, offset, buf, read)? {
            return Ok(lent);
        }
        match file {
            Some(_) => bail!("file {index} ends before {}", offset + buf.len() as u64),
            None => bail!("file {index} isn't on disk"),
        }
    }

    /// Makes file `index` again at its path: one moved by hand, or never there. Whether it's open for
    /// writing now: not if something is at its path (made since by someone else, or a link).
    fn made(&self, index: usize) -> Result<bool> {
        self.files.change(index, |path, opened| {
            match opened {
                Opened::Open(_) => return Ok(true),
                Opened::Closed(Some(_)) => return Ok(false),
                Opened::Closed(None) | Opened::HandedOn => {}
            }
            let path = path.context("a padding file is never written")?;
            make_folders(&self.destination, path.parent().context("a file without a folder")?)?;
            let file = match new_file(path) {
                Ok(file) => file,
                Err(e) if matches!(e.raw_os_error(), Some(libc::EEXIST | libc::ELOOP)) => return Ok(false),
                Err(e) => return Err(e).with_context(|| format!("making {path:?}")),
            };
            self.torrent.slots.was_made(index, &file);
            // What was kept of it, from before it went: in it before anything else.
            self.torrent.slots.parts().write_into(index, &file)?;
            *opened = Opened::Open(file);
            Ok(true)
        })
    }

    /// File `index` at `path` if it's there, closed.
    fn open_closed(&self, path: &Path) -> Result<Opened> {
        match open(path, false) {
            Ok(file) => Ok(Opened::Closed(Some(file))),
            // A link there isn't it (#267): as if nothing were.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound || is_link(&e) => Ok(Opened::Closed(None)),
            Err(e) => Err(e).with_context(|| format!("opening {path:?}")),
        }
    }
}

/// Whether `file`, opened at `path`, is no longer what's there: moved (to the Trash, say), or
/// gone. A symbolic link at the path isn't followed (#267): it's never the torrent's file, even one
/// to the file it has open. librqbit's storage doesn't look: the open handle serves its own file
/// until the size check finds it gone, and `init` opens what's there again.
fn moved(path: Option<&Path>, file: &std::fs::File) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Some(path) = path else { return false };
    match (file.metadata(), std::fs::symlink_metadata(path)) {
        (Ok(open), Ok(there)) => (open.dev(), open.ino()) != (there.dev(), there.ino()),
        _ => true,
    }
}

/// Makes `file` `len` bytes long if it's shorter: the one place a torrent's file gets its length, and
/// it's never cut (#374). A longer one isn't the torrent's, and the size check finds it missing. Its
/// length is asked of the open file; there's no call that only lengthens one, so a program making
/// it longer than `len` between that and the next line has what it just added cut off.
pub(super) fn grow(file: &std::fs::File, len: u64) -> std::io::Result<()> {
    if file.metadata()?.len() < len {
        file.set_len(len)?;
    }
    Ok(())
}

fn write_at(file: &std::fs::File, mut offset: u64, bufs: &[&[u8]]) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt;
    for buf in bufs {
        file.write_all_at(buf, offset)?;
        offset += buf.len() as u64;
    }
    Ok(())
}

/// `buf`'s bytes from `offset` in `file`, up to its end: how many there were.
fn read_up_to(file: &std::fs::File, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
    use std::os::unix::fs::FileExt;
    let mut read = 0;
    while read < buf.len() {
        match file.read_at(&mut buf[read..], offset + read as u64) {
            Ok(0) => break,
            Ok(n) => read += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(read)
}

/// The file at `path`, for reading and writing, `create`d if it isn't there (but not the folders
/// to it), never truncated. Never through a symbolic link at `path` (#267): one there, dangling or
/// not, isn't the torrent's file, and opening it fails ([`is_link`]); a link to a folder on the way
/// is the person's choice of where the files go, and is followed.
fn open(path: &Path, create: bool) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).write(true).create(create).truncate(false).custom_flags(libc::O_NOFOLLOW).open(path)
}

/// The file at `path`, made now for reading and writing: never over anything there, a symbolic link
/// too.
fn new_file(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).write(true).create_new(true).custom_flags(libc::O_NOFOLLOW).open(path)
}

/// Whether [`open`] failed for a symbolic link at the path.
fn is_link(e: &std::io::Error) -> bool {
    e.raw_os_error() == Some(libc::ELOOP)
}

/// Whether `name` takes the name of a folder of Phantom's own in a destination: a move's staging
/// (`.phantom-moving-<hash>`). No torrent's file or folder may. In any case: APFS folds it, so
/// `.PHANTOM-Moving-…` (or `.phantom-movinſ-…`, were there an `s`) is the same folder.
pub(super) fn phantoms(name: &std::ffi::OsStr) -> bool {
    // Upper, then lower: folds what lowering alone keeps apart, as `ſ` from `s`.
    let name: String = name.to_string_lossy().chars().flat_map(char::to_uppercase).flat_map(char::to_lowercase).collect();
    name.starts_with(".phantom-moving-")
}

/// Makes the folders from `destination` down to `dir`, one at a time, so a destination that's
/// gone is never made again.
pub(super) fn make_folders(destination: &Path, dir: &Path) -> Result<()> {
    let inside = dir.strip_prefix(destination).with_context(|| format!("{dir:?} isn't in {destination:?}"))?;
    let mut at = destination.to_owned();
    for part in inside.components() {
        at.push(part);
        match std::fs::create_dir(&at) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e).with_context(|| format!("making {at:?}")),
            _ => {}
        }
    }
    Ok(())
}

impl TorrentStorage for Files {
    fn init(&mut self, _: &ManagedTorrentShared, metadata: &TorrentMetadata) -> Result<()> {
        // A backstop to the add's check: never a file in a folder of Phantom's own, every path
        // looked at before any file is made.
        for info in &metadata.file_infos {
            let path = self.layout.at(&info.relative_filename);
            if let Ok(inside) = path.strip_prefix(&self.destination)
                && inside.components().any(|c| phantoms(c.as_os_str()))
            {
                bail!("{inside:?} takes the name of a folder of Phantom's own");
            }
        }
        self.lens = Arc::new(metadata.file_infos.iter().map(|info| info.len).collect());
        // What it reads from now on: what a check finds.
        let pieces = metadata.info.lengths().total_pieces();
        let piece_length = u64::from(metadata.info.lengths().default_piece_length());
        *self.torrent.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Shown {
            piece_length,
            starts: metadata.file_infos.iter().map(|info| info.offset_in_torrent).collect(),
            bits: vec![0; pieces.div_ceil(8) as usize],
            lent: BTreeMap::new(),
            marks: Marks::new(piece_length, metadata.file_infos.iter().map(|info| (info.offset_in_torrent, info.len))),
        };
        let mut files = Vec::with_capacity(metadata.file_infos.len());
        for info in &metadata.file_infos {
            if info.attrs.padding {
                files.push((None, Opened::Closed(None)));
                continue;
            }
            let path = self.layout.at(&info.relative_filename);
            let file = self.open_closed(&path)?;
            files.push((Some(path), file));
        }
        self.files = self.torrent.slots.open(files);
        Ok(())
    }

    fn pread_exact(&self, file: usize, offset: u64, buf: &mut [u8]) -> Result<()> {
        #[cfg(test)]
        self.at(At::Read);
        #[cfg(test)]
        if let Some((reads_of, hash)) = &self.reads_of {
            reads_of(hash);
        }
        self.files.read(file, |_, opened| {
            #[cfg(test)]
            self.at(At::Reading);
            // Nothing to read: librqbit asks so of the file a piece starts right after, whether it's
            // there or not (one let go of, say), and a failed read would drop the peer that asked.
            if buf.is_empty() {
                return Ok(());
            }
            // What's kept of it, over the file: one let go of, or moved by hand, too.
            let lent = match opened {
                Opened::Open(f) | Opened::Closed(Some(f)) => self.read_into(file, Some(f), offset, buf),
                Opened::Closed(None) => self.read_into(file, None, offset, buf),
                Opened::HandedOn => bail!("file {file} was handed on"),
            }?;
            let mut shown = self.torrent.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            shown.saw(file, offset, buf);
            lent.into_iter().for_each(|(from, to)| shown.lent(file, from, to));
            Ok(())
        })
    }

    fn pwrite_all(&self, file: usize, offset: u64, buf: &[u8]) -> Result<()> {
        self.write(file, offset, &[buf])
    }

    fn pwrite_all_vectored(&self, file: usize, offset: u64, bufs: [std::io::IoSlice<'_>; 2]) -> Result<usize> {
        let [a, b] = bufs;
        self.write(file, offset, &[&a, &b])?;
        Ok(a.len() + b.len())
    }

    fn remove_file(&self, _: usize, path: &Path) -> Result<()> {
        let _changing = self.torrent.changes.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        #[cfg(test)]
        self.at(At::Change);
        Ok(std::fs::remove_file(self.layout.at(path))?)
    }

    fn remove_directory_if_empty(&self, path: &Path) -> Result<()> {
        let path = self.layout.folder.join(path);
        if !path.is_dir() {
            bail!("cannot remove dir: {path:?} is not a directory")
        }
        if std::fs::read_dir(&path)?.next().is_none() {
            std::fs::remove_dir(&path).with_context(|| format!("error removing {path:?}"))?;
        }
        Ok(())
    }

    fn ensure_file_length(&self, file: usize, len: u64) -> Result<()> {
        // librqbit asks for the files it gets only. A file set Off but held, until a check applies it,
        // is one it still gets: neither made nor resized.
        if self.layout.is_off(file) {
            return Ok(());
        }
        let _changing = self.torrent.changes.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        #[cfg(test)]
        self.at(At::Change);
        // Only one open for writing: librqbit sets the length as its check ends, when every file is
        // closed (it gets its length at its grant).
        self.files.read(file, |_, opened| match opened {
            Opened::Open(f) => {
                #[cfg(test)]
                self.at(At::Length);
                Ok(grow(f, len)?)
            }
            Opened::HandedOn => bail!("file {file} was handed on"),
            Opened::Closed(_) => Ok(()),
        })
    }

    fn take(&self) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(Files {
            layout: self.layout.clone(),
            destination: self.destination.clone(),
            files: self.files.hand_on(),
            lens: self.lens.clone(),
            torrent: self.torrent.clone(),
            #[cfg(test)]
            hook: self.hook.clone(),
            #[cfg(test)]
            reads_of: self.reads_of.clone(),
        }))
    }
}

/// How many of this process's open files are the file at `path` now: for tests, which look for a
/// handle still open on it once it's gone from disk.
#[cfg(test)]
pub(super) fn open_on(path: &Path) -> impl Fn() -> usize + use<> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).expect("there to look at");
    let (dev, ino) = (meta.dev(), meta.ino());
    move || {
        // SAFETY: `fstat` only writes into `stat`, and fails on a number that isn't open.
        let max = unsafe { libc::getdtablesize() };
        (0..max)
            .filter(|&fd| unsafe {
                let mut stat: libc::stat = std::mem::zeroed();
                libc::fstat(fd, &mut stat) == 0 && stat.st_dev as u64 == dev as u64 && stat.st_ino == ino
            })
            .count()
    }
}

#[cfg(test)]
mod tests {
    use proto::KeptWhy;

    use super::*;

    /// Of what's read, only the pieces with a byte other than zero are marked: each piece a read
    /// covers is judged by its own part, across a piece's end and in a file further in.
    #[test]
    fn only_the_pieces_read_with_a_byte_other_than_zero_are_marked() {
        let mut shown = Shown { piece_length: 4, starts: vec![0, 6], bits: vec![0; 1], lent: BTreeMap::new(), marks: Marks::default() };
        shown.saw(0, 0, &[0, 0, 0, 0, 0, 7]);
        assert_eq!(shown.bits, [0b0100_0000], "piece 0 zeros, piece 1 not");
        shown.saw(1, 2, &[1]);
        assert_eq!(shown.bits, [0b0110_0000], "byte 2 of the second file is the torrent's byte 8: piece 2");
        shown.saw(1, 0, &[0, 0]);
        assert_eq!(shown.bits, [0b0110_0000], "zeros mark nothing");
    }

    /// Keeping parts in `dir`, as the engine does in its data dir.
    fn kept(dir: &Path) -> Trashed {
        Trashed::default().keeping_parts_in(dir.join("parts"))
    }

    /// A trash into a folder of its own, as the engine's tests have.
    fn bin(dir: &Path) -> Trash {
        trash::into(dir.join("trash"), Default::default(), Default::default())
    }

    /// Storage of one file at `path`, opened, of torrent "t".
    fn storage(trashed: &Trashed, dir: &Path, path: &Path) -> Files {
        let mut files = trashed.storage("t", Layout::new(dir.to_owned(), None), dir.to_owned());
        files.files = trashed.torrent("t").slots.open(vec![(Some(path.to_owned()), Opened::Open(open(path, false).unwrap()))]);
        files
    }

    /// A Move to Trash of the file at `path`, of torrent "t", as file 0: where it went.
    fn take(trashed: &Trashed, trash: &Trash, dir: &Path, path: &Path) -> trash::Trashed {
        let plan = Plan { location: dir.to_owned(), items: vec![path.to_owned()] };
        let carried = trashed.take("t", &plan, &[(0, path.to_owned())], trash, |_| {}, &AtomicBool::new(false));
        carried.moved.into_iter().next().expect("moved")
    }

    /// #376: storage of one file at `path`, which isn't there, set Off.
    fn absent(trashed: &Trashed, dir: &Path, path: &Path) -> Files {
        let mut files = trashed.storage("t", Layout::new(dir.to_owned(), None), dir.to_owned());
        files.files = trashed.torrent("t").slots.open(vec![(Some(path.to_owned()), Opened::Closed(None))]);
        files
    }

    /// ADR 0014: a file a Move to Trash takes is closed as it goes, and what was kept aside of it
    /// goes too. Nothing of librqbit's reads it, writes it or sets its length in the Trash: it's one
    /// that isn't there, so a piece it shares with a file the torrent gets makes it anew at its path.
    #[test]
    fn a_file_a_move_to_trash_takes_is_closed_as_it_goes() {
        let dir = tempfile::tempdir().unwrap();
        let (trashed, trash) = (kept(dir.path()), bin(dir.path()));
        let path = dir.path().join("a.bin");
        std::fs::write(&path, [1; 100]).unwrap();
        let mut files = trashed.storage("t", Layout::new(dir.path().to_owned(), Some(&[])), dir.path().to_owned());
        files.files = trashed.torrent("t").slots.open(vec![(Some(path.clone()), Opened::Closed(Some(open(&path, false).unwrap())))]);
        files.pwrite_all(0, 0, &[7; 10]).unwrap();
        assert!(trashed.torrent("t").slots.parts().has(0), "kept aside while it's closed");
        let away = take(&trashed, &trash, dir.path(), &path).to.unwrap();
        let open = open_on(&away);
        assert_eq!(open(), 0, "closed as it went");
        assert!(!trashed.torrent("t").slots.parts().has(0), "and what was kept of it goes");
        assert!(files.pread_exact(0, 0, &mut [0; 10]).is_err(), "nothing to read of it");
        files.ensure_file_length(0, 150).unwrap();
        files.pwrite_all(0, 20, &[2; 10]).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), [[0u8; 20].as_slice(), &[2; 10]].concat(), "made anew at its path");
        assert_eq!(std::fs::read(&away).unwrap(), [1; 100], "the one in the Trash as it went");
        let made = trashed.take_made("t");
        assert_eq!(made.keys().copied().collect::<Vec<_>>(), [0], "Phantom's own, to be noted Made");
        assert!(made[&0].is(&Identity::at(&path).unwrap()), "the one at its path");
    }

    /// a granted file (open for writing) a Move to Trash takes is closed too: a late
    /// write through a storage already taken never lands in the Trash.
    #[test]
    fn a_granted_file_a_move_to_trash_takes_is_never_written_in_the_trash() {
        let dir = tempfile::tempdir().unwrap();
        let (trashed, trash) = (kept(dir.path()), bin(dir.path()));
        let path = dir.path().join("a.bin");
        std::fs::write(&path, [1; 100]).unwrap();
        let mut files = trashed.storage("t", Layout::new(dir.path().to_owned(), None), dir.path().to_owned());
        files.files = trashed.torrent("t").slots.open(vec![(Some(path.clone()), Opened::Open(open(&path, false).unwrap()))]);
        let late = files.take().unwrap();
        let away = take(&trashed, &trash, dir.path(), &path).to.unwrap();
        assert_eq!(open_on(&away)(), 0, "closed as it went");
        let _ = late.pwrite_all(0, 0, &[9; 10]);
        let _ = files.pwrite_all(0, 10, &[9; 10]);
        assert_eq!(std::fs::read(&away).unwrap(), [1; 100], "the one in the Trash as it went");
    }

    /// A part of a closed file that can't be kept aside (the data dir can't be written into; a full
    /// disk alike) fails librqbit's write, so the torrent goes to Error, and nothing is read of it.
    #[test]
    fn a_part_that_cannot_be_kept_fails_the_write() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        std::fs::create_dir(&data).unwrap();
        let trashed = kept(&data);
        let path = dir.path().join("a.bin");
        std::fs::write(&path, [1; 100]).unwrap();
        let mut files = trashed.storage("t", Layout::new(dir.path().to_owned(), Some(&[])), dir.path().to_owned());
        files.files = trashed.torrent("t").slots.open(vec![(Some(path.clone()), Opened::Closed(Some(open(&path, false).unwrap())))]);
        let mode = std::fs::metadata(&data).unwrap().permissions();
        std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o500)).unwrap();
        let wrote = files.pwrite_all(0, 4, &[2; 10]);
        std::fs::set_permissions(&data, mode).unwrap();
        assert!(wrote.is_err(), "kept nowhere");
        let mut buf = [0; 10];
        files.pread_exact(0, 4, &mut buf).unwrap();
        assert_eq!(buf, [1; 10], "the file as it is, nothing over it");
    }

    /// #621: what's kept aside of a closed file is read over it, but a piece is lent only where the file
    /// holds other bytes than the kept ones, or none: a check didn't find those in the file.
    #[test]
    fn a_piece_read_from_whats_kept_aside_is_lent_only_where_the_file_holds_other_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let trashed = kept(&dir.path().join("data"));
        let path = dir.path().join("a.bin");
        std::fs::write(&path, [1; 100]).unwrap();
        let mut files = trashed.storage("t", Layout::new(dir.path().to_owned(), None), dir.path().to_owned());
        files.files = trashed.torrent("t").slots.open(vec![(Some(path.clone()), Opened::Closed(Some(open(&path, false).unwrap())))]);
        *trashed.torrent("t").shown.lock().unwrap() =
            Shown { piece_length: 16, starts: vec![0], bits: vec![0; 1], lent: BTreeMap::new(), marks: Marks::default() };
        files.pwrite_all(0, 16, &[2; 8]).unwrap();
        files.pwrite_all(0, 48, &[1; 8]).unwrap();
        files.pwrite_all(0, 96, &[3; 8]).unwrap();
        let mut buf = [0; 104];
        files.pread_exact(0, 0, &mut buf).unwrap();
        assert_eq!((buf[16], buf[48], buf[100]), (2, 1, 3), "what's kept, over the file");
        assert_eq!(std::fs::read(&path).unwrap(), [1; 100], "the file as it was");
        assert_eq!(
            trashed.lent("t"),
            BTreeMap::from([(0, vec![0b0100_0010])]),
            "pieces 1 (other bytes) and 6 (past its end), not 3 (the same)"
        );
    }

    /// Storage of `files` (each opened for reading, closed if `kept`; its path and the length the
    /// torrent says it has), of torrent "t" with pieces of `piece_length`, its marks as `init` makes them.
    fn marked(trashed: &Trashed, dir: &Path, piece_length: u64, files: &[(&Path, u64)], kept: bool) -> Files {
        let mut storage = trashed.storage("t", Layout::new(dir.to_owned(), if kept { Some(&[]) } else { None }), dir.to_owned());
        let opened = |path: &Path| match std::fs::File::open(path) {
            Ok(file) if kept => Opened::Closed(Some(file)),
            Ok(file) => Opened::Open(file),
            Err(_) => Opened::Closed(None),
        };
        storage.files = trashed.torrent("t").slots.open(files.iter().map(|(path, _)| (Some(path.to_path_buf()), opened(path))).collect());
        let mut start = 0;
        let starts: Vec<(u64, u64)> = files
            .iter()
            .map(|(_, len)| {
                start += len;
                (start - len, *len)
            })
            .collect();
        let pieces = start.div_ceil(piece_length);
        *trashed.torrent("t").shown.lock().unwrap() = Shown {
            piece_length,
            starts: starts.iter().map(|(s, _)| *s).collect(),
            bits: vec![0; pieces.div_ceil(8) as usize],
            lent: BTreeMap::new(),
            marks: Marks::new(piece_length, starts.into_iter()),
        };
        storage
    }

    /// ADR 0015: each 16 KiB block of a piece is marked by a byte other than zero in the file's own bytes
    /// of it. A piece with a block of zeros holds bytes, and isn't filled; past the file's end is zeros.
    #[test]
    fn a_block_is_marked_by_a_byte_other_than_zero_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        let block = BLOCK as usize;
        let mut bytes = vec![1; 2 * 4 * block];
        bytes[5 * block..6 * block].fill(0); // the second block of piece 1
        std::fs::write(&path, &bytes).unwrap();
        let trashed = Trashed::default();
        let files = marked(&trashed, dir.path(), 4 * BLOCK, &[(&path, bytes.len() as u64)], false);
        assert!(!trashed.marks("t").holds(0, 0), "nothing read yet");
        files.pread_exact(0, 0, &mut vec![0; bytes.len()]).unwrap();
        let marks = trashed.marks("t");
        assert_eq!((marks.holds(0, 0), marks.filled(0, 0)), (true, true), "every block of piece 0 holds a byte");
        assert_eq!((marks.holds(0, 1), marks.filled(0, 1)), (true, false), "piece 1 has a block of zeros");
        assert_eq!((marks.holds(0, 2), marks.filled(0, 2)), (false, false), "no piece 2 in it");
        assert!(!marks.is_unreadable(0));
    }

    /// A file of zeros holds none: a piece of zeros alone is marked by nothing.
    #[test]
    fn a_file_of_zeros_holds_no_byte() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, vec![0; 2 * BLOCK as usize]).unwrap();
        let trashed = Trashed::default();
        let files = marked(&trashed, dir.path(), 2 * BLOCK, &[(&path, 2 * BLOCK)], false);
        files.pread_exact(0, 0, &mut vec![0; 2 * BLOCK as usize]).unwrap();
        let marks = trashed.marks("t");
        assert_eq!((marks.holds(0, 0), marks.filled(0, 0)), (false, false));
    }

    /// A file shorter than the torrent says: the read fails at its end, as it did, but the bytes it had up
    /// to there are seen, and what's past it is zeros.
    #[test]
    fn a_short_file_is_seen_to_its_end_and_past_it_is_zeros() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        let block = BLOCK as usize;
        std::fs::write(&path, vec![1; 2 * block + 8]).unwrap();
        let trashed = Trashed::default();
        let files = marked(&trashed, dir.path(), 4 * BLOCK, &[(&path, 4 * BLOCK)], false);
        assert!(files.pread_exact(0, 0, &mut vec![0; 4 * block]).is_err(), "ends before the piece does");
        let marks = trashed.marks("t");
        assert_eq!((marks.holds(0, 0), marks.filled(0, 0)), (true, false), "its last 8 bytes mark block 2, block 3 isn't there");
        assert!(!marks.is_unreadable(0), "at its end isn't a failed read");
        // The last bytes of a piece cut short in its one block don't make it filled.
        let short = dir.path().join("short.bin");
        std::fs::write(&short, [1; 100]).unwrap();
        let trashed = Trashed::default();
        let files = marked(&trashed, dir.path(), BLOCK, &[(&short, BLOCK)], false);
        assert!(files.pread_exact(0, 0, &mut vec![0; block]).is_err());
        let marks = trashed.marks("t");
        assert_eq!((marks.holds(0, 0), marks.filled(0, 0)), (true, false), "a block with a file's cut in it is not downloaded yet");
        // A read of only the tail: its bytes are seen all the same.
        let trashed = Trashed::default();
        let files = marked(&trashed, dir.path(), 4 * BLOCK, &[(&path, 4 * BLOCK)], false);
        assert!(files.pread_exact(0, 2 * BLOCK, &mut vec![0; 2 * block]).is_err());
        let marks = trashed.marks("t");
        assert_eq!((marks.holds(0, 0), marks.filled(0, 0)), (true, false));
    }

    /// What's kept aside is laid over a file's bytes as it's read; the marks are of the file's own.
    #[test]
    fn what_is_kept_aside_is_not_the_files_own_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, vec![0; 2 * BLOCK as usize]).unwrap();
        let trashed = kept(&dir.path().join("data"));
        let files = marked(&trashed, dir.path(), 2 * BLOCK, &[(&path, 2 * BLOCK)], true);
        files.pwrite_all(0, 0, &vec![7; 2 * BLOCK as usize]).unwrap();
        let mut buf = vec![0; 2 * BLOCK as usize];
        files.pread_exact(0, 0, &mut buf).unwrap();
        assert!(buf.iter().all(|b| *b == 7), "what's kept, over the file");
        assert_eq!(trashed.shown("t"), [0b1000_0000], "seen as it's read, with it over, as before");
        assert_eq!(trashed.lent("t"), BTreeMap::from([(0, vec![0b1000_0000])]), "lent: the file holds none of it");
        assert!(!trashed.marks("t").holds(0, 0), "the file's own are zeros");
    }

    /// A read that fails other than at the file's end marks the file unreadable; one of its neighbours
    /// that reads isn't.
    #[test]
    fn a_failed_read_marks_the_file_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        let (readable, unreadable) = (dir.path().join("a.bin"), dir.path().join("folder"));
        std::fs::write(&readable, vec![1; BLOCK as usize]).unwrap();
        std::fs::create_dir(&unreadable).unwrap(); // opens, reads as EISDIR
        let trashed = Trashed::default();
        let files = marked(&trashed, dir.path(), 2 * BLOCK, &[(&readable, BLOCK), (&unreadable, BLOCK)], false);
        files.pread_exact(0, 0, &mut vec![0; BLOCK as usize]).unwrap();
        assert!(files.pread_exact(1, 0, &mut vec![0; BLOCK as usize]).is_err());
        let marks = trashed.marks("t");
        assert_eq!((marks.is_unreadable(0), marks.is_unreadable(1)), (false, true));
    }

    /// A piece two files share is marked by each file's own bytes in it, and filled only if every block of it
    /// holds a byte, the other file's too (Q1).
    #[test]
    fn a_shared_piece_is_marked_by_each_files_own_bytes_and_filled_only_if_the_neighbours_are_too() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.bin"), dir.path().join("b.bin"));
        std::fs::write(&a, vec![1; BLOCK as usize]).unwrap();
        std::fs::write(&b, vec![0; BLOCK as usize]).unwrap();
        let trashed = Trashed::default();
        let files = marked(&trashed, dir.path(), 2 * BLOCK, &[(&a, BLOCK), (&b, BLOCK)], false);
        files.pread_exact(0, 0, &mut vec![0; BLOCK as usize]).unwrap();
        files.pread_exact(1, 0, &mut vec![0; BLOCK as usize]).unwrap();
        let marks = trashed.marks("t");
        assert_eq!((marks.holds(0, 0), marks.filled(0, 0)), (true, false), "the first file's block: the other is zeros");
        assert_eq!((marks.holds(1, 0), marks.filled(1, 0)), (false, false), "the second's is zeros");
        // The second holds bytes too, as a neighbour that's there does.
        std::fs::write(&b, vec![1; BLOCK as usize]).unwrap();
        let trashed = Trashed::default();
        let files = marked(&trashed, dir.path(), 2 * BLOCK, &[(&a, BLOCK), (&b, BLOCK)], false);
        files.pread_exact(0, 0, &mut vec![0; BLOCK as usize]).unwrap();
        files.pread_exact(1, 0, &mut vec![0; BLOCK as usize]).unwrap();
        let marks = trashed.marks("t");
        assert_eq!((marks.filled(0, 0), marks.filled(1, 0)), (true, true), "every block of the piece holds a byte");
    }

    /// #376: librqbit writes 0 bytes into the file before a chunk. Not a byte, not a file, nor its
    /// folders: whether it's one write or two empty slices, as vectored.
    #[test]
    fn a_write_of_nothing_makes_no_file_nor_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("folder/deeper/off.bin");
        let files = absent(&Trashed::default(), dir.path(), &path);
        files.pwrite_all(0, 0, &[]).unwrap();
        files.pwrite_all(0, 7, &[]).unwrap();
        assert_eq!(files.pwrite_all_vectored(0, 0, [std::io::IoSlice::new(&[]), std::io::IoSlice::new(&[])]).unwrap(), 0);
        assert!(!dir.path().join("folder").exists(), "no folder");
    }

    /// An empty slice beside one with bytes still makes the file, and writes the bytes.
    #[test]
    fn a_vectored_write_of_one_empty_slice_and_one_not_is_made() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("folder/off.bin");
        let files = absent(&Trashed::default(), dir.path(), &path);
        let n = files.pwrite_all_vectored(0, 2, [std::io::IoSlice::new(&[]), std::io::IoSlice::new(b"ab")]).unwrap();
        assert_eq!(n, 2);
        assert_eq!(std::fs::read(&path).unwrap(), b"\0\0ab");
        let n = files.pwrite_all_vectored(0, 0, [std::io::IoSlice::new(b"x"), std::io::IoSlice::new(&[])]).unwrap();
        assert_eq!(n, 1);
        assert_eq!(std::fs::read(&path).unwrap(), b"x\0ab");
    }

    /// librqbit's `take` as it sets a file's length (a check's end), or writes: it waits for that one.
    /// The old storage then changes and makes nothing, a file not there too, and the new one goes on
    /// with what was open, a file replaced by hand at its path meanwhile left as it is.
    #[test]
    fn a_storage_taken_ends_its_length_first_and_then_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (path, absent) = (dir.path().join("a.bin"), dir.path().join("folder/b.bin"));
        std::fs::write(&path, [1; 10]).unwrap();
        let gate = Arc::new(super::super::files::Gate::default());
        let trashed = Trashed::default().with_hook(Arc::new({
            let gate = gate.clone();
            move |at| (at == At::Length).then(|| gate.wait()).unwrap_or_default()
        }));
        let mut files = trashed.storage("t", Layout::new(dir.path().to_owned(), None), dir.path().to_owned());
        files.files = trashed
            .torrent("t")
            .slots
            .open(vec![(Some(path.clone()), Opened::Open(open(&path, false).unwrap())), (Some(absent.clone()), Opened::Closed(None))]);
        gate.hold(true);
        let (tx, rx) = std::sync::mpsc::channel();
        let taken = std::thread::scope(|s| {
            s.spawn(|| files.ensure_file_length(0, 20).unwrap());
            while !gate.waiting() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            s.spawn(|| tx.send(files.take().unwrap()).unwrap());
            let early = rx.recv_timeout(std::time::Duration::from_millis(100));
            let length = std::fs::metadata(&path).unwrap().len();
            gate.hold(false);
            assert!(early.is_err() && length == 10, "taken with a length under way");
            rx.recv().unwrap()
        });
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 20, "set as it would have been");

        std::fs::rename(&path, dir.path().join("moved.bin")).unwrap();
        std::fs::write(&path, [5; 20]).unwrap();
        for index in [0, 1] {
            assert!(files.pwrite_all(index, 0, &[2; 10]).is_err(), "written through the old storage");
            assert!(files.ensure_file_length(index, 30).is_err(), "sized through the old storage");
            assert!(files.pread_exact(index, 0, &mut [0; 10]).is_err(), "read through the old storage");
        }
        assert!(!dir.path().join("folder").exists(), "nothing made by the old storage");
        taken.pwrite_all(0, 0, &[3; 10]).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), [5; 20], "the one put at its path, as it was");
        assert_eq!(std::fs::read(dir.path().join("moved.bin")).unwrap()[..10], [3; 10], "the one open");
        taken.pwrite_all(1, 0, &[4; 10]).unwrap();
        drop(files);
        taken.pread_exact(1, 0, &mut [0; 10]).unwrap();
    }

    /// A symbolic link at a torrent file's path is never the file (#267): opening it fails, to make
    /// it as well, so nothing is made where a dangling one points; and it isn't where the file was
    /// opened, even a link to that file, so a write fails rather than go through it.
    #[test]
    fn a_link_at_a_files_path_is_never_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let (path, real, nowhere) = (dir.path().join("a.bin"), dir.path().join("real.bin"), dir.path().join("nowhere.bin"));
        std::fs::write(&real, [1; 100]).unwrap();
        std::os::unix::fs::symlink(&real, &path).unwrap();
        let dangling = dir.path().join("b.bin");
        std::os::unix::fs::symlink(&nowhere, &dangling).unwrap();
        for create in [false, true] {
            assert!(open(&path, create).is_err_and(|e| is_link(&e)), "create {create}: a link to a file");
            assert!(open(&dangling, create).is_err_and(|e| is_link(&e)), "create {create}: a dangling link");
        }
        assert!(std::fs::symlink_metadata(&nowhere).is_err(), "nothing made where the dangling one points");

        // librqbit's storage, the file it has open being the one the link points to.
        let trashed = kept(dir.path());
        let mut files = trashed.storage("t", Layout::new(dir.path().to_owned(), None), dir.path().to_owned());
        files.files = trashed.torrent("t").slots.open(vec![(Some(path.clone()), Opened::Open(open(&real, false).unwrap()))]);
        assert_eq!(trashed.replaced("t"), BTreeSet::from([0]), "not the file at its path");
    }

    /// S2 of #217's fifth review: a panic while a Move to Trash holds the torrent's files still (the
    /// Trash's own code can panic) leaves the torrent's storage working: the lock guards no data.
    #[test]
    fn a_panic_during_a_move_leaves_the_storage_working() {
        struct Panics;
        impl trash::Bin for Panics {
            fn take(&self, _: &Path) -> Result<Option<PathBuf>, KeptWhy> {
                panic!("the Trash failed")
            }
            fn give_back(&self, _: &Path, _: &Path) -> Result<(), String> {
                Ok(())
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, [1; 100]).unwrap();
        let trashed = kept(dir.path());
        let files = storage(&trashed, dir.path(), &path);
        let panics: Trash = Arc::new(Panics);
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| take(&trashed, &panics, dir.path(), &path)));
        assert!(panicked.is_err());
        // The storage, and the next move, go on.
        files.pwrite_all(0, 0, &[2; 10]).unwrap();
        files.ensure_file_length(0, 100).unwrap();
        assert_eq!(std::fs::read(&path).unwrap()[..10], [2; 10]);
        take(&trashed, &bin(dir.path()), dir.path(), &path);
        assert!(!path.exists());
    }
}
