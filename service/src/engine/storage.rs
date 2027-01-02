//! The gate's state: librqbit's storage of every torrent ([`Files`], #374) and what the actor shares with
//! it, one [`Storage`] for all of them (#530).
//!
//! The actor writes it, and only through [`Storage`]'s calls: [`grant`](Storage::grant) opens files for
//! writing as it lets a torrent run, `take_made`, `identities`, `marks` and `lent` read what the storage
//! saw (a note, a check's judge), [`let_go`](Storage::let_go) lets go of every file of a torrent before Phantom
//! moves them, `keep_parts_of` forgets what's kept aside of a torrent that's
//! gone. librqbit's threads only read and write through the [`Files`] they were given. A Move to Trash's
//! hold on it is in `hold.rs` ([`Storage::take`]).
//!
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use anyhow::{Context, Result, bail};
use librqbit::storage::TorrentStorage;
use librqbit::{ManagedTorrentShared, TorrentMetadata};
use tracing::warn;

use super::in_use::{self, InUse};
use super::notes::{Identity, Made};
use super::parts::Parts;
use super::slots::{Granted, Granting, Handle, Left, Opened, Slots};
use super::undo::{Entry, Running};
use crate::platform::Names;
use crate::platform::fs::{self, FileExt, OpenOptionsExt, Why};

/// The gate's state: the open files of every torrent, shared by the actor and every storage librqbit gets.
#[derive(Clone, Default)]
pub struct Storage {
    torrents: Arc<Mutex<HashMap<String, Arc<Torrent>>>>,
    /// Where what librqbit writes into a file it may not is kept (`parts::dir`), so it outlasts a
    /// restart: none in a test that doesn't say, which keeps nothing aside.
    parts: Option<PathBuf>,
    /// Every torrent's files in use, a pool per drive.
    in_use: Arc<InUse>,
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
    /// A read with its file in hand, as one from a disk that doesn't answer.
    Reading,
    /// A write about to begin, nothing held yet: whatever changes the torrent's files goes first.
    Begin,
    /// A write about to look which file it goes into.
    Write,
    /// A write with its file locked, as one a disk doesn't answer holds it.
    Writing,
    /// A grant about to make a file, just after it's made, and before a granted one is written or lengthened.
    Making,
    Made,
    Growing,
    /// A grant about to look whether a file is at its path, about to open or make one, about to give one it
    /// made its first byte, and with one written and lengthened.
    Looking,
    Granting,
    Lasting,
    Grown,
}

/// A test's hold on librqbit's storage: it returns once what's at `At` may go on.
#[cfg(test)]
pub type Hook = Arc<dyn Fn(At) + Send + Sync>;

/// A test's hold on librqbit's reads of torrent `.0` (its info hash): it returns once the read may go on. `.1`: whether
/// the storage read has been taken since, as when its torrent is taken out of librqbit.
#[cfg(test)]
pub type ReadsOf = Arc<dyn Fn(&str, &dyn Fn() -> bool) + Send + Sync>;

/// A torrent's open files, shared by every storage of it.
#[derive(Default)]
pub(super) struct Torrent {
    /// Held to read by each change librqbit makes to a file while it makes it, to write while a
    /// file moves to the Trash: a move waits for the change under way, and none reaches the file
    /// meanwhile.
    pub(super) changes: RwLock<()>,
    /// How many wait for the changes under way to end, for tests to wait on.
    #[cfg(test)]
    pub(super) waiting: std::sync::atomic::AtomicUsize,
    /// Its open files, which every storage of it has a handle of.
    pub(super) slots: Arc<Slots>,
    /// The files it gets now (every one not Off), as [`Storage::gets`] says; `None`: all of them. Not a
    /// storage's own: one outlives a priority change.
    normal: RwLock<Option<BTreeSet<usize>>>,
    /// What its storage kept of what it read and wrote since it was last opened: each storage's own, so a
    /// read that outlives one marks nothing of the next.
    shown: Mutex<Arc<Mutex<Shown>>>,
}

impl Torrent {
    fn is_off(&self, index: usize) -> bool {
        let normal = self.normal.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        normal.as_ref().is_some_and(|normal| !normal.contains(&index))
    }
}

/// What a torrent's storage keeps of what it reads and writes (#374, ADR 0015).
#[derive(Default)]
struct Shown {
    piece_length: u64,
    /// How many pieces the torrent has.
    pieces: u64,
    /// Where each file starts in the torrent, by index.
    starts: Vec<u64>,
    /// The pieces, by file, whose bytes of it were read from what's kept aside, the file holding other
    /// bytes there or none (#621): a check didn't find those in the file, whatever they hash to. One bit
    /// per piece, most significant first, as librqbit saves the pieces it has.
    lent: BTreeMap<usize, Vec<u8>>,
    /// What each file's own bytes held, as read (ADR 0015).
    marks: Marks,
}

impl Shown {
    /// Marks the pieces `[from, to)` of file `file` is in as read from what's kept aside.
    fn lent(&mut self, file: usize, from: u64, to: u64) {
        let (Some(&start), Some(length)) = (self.starts.get(file), std::num::NonZeroU64::new(self.piece_length)) else { return };
        if from >= to {
            return;
        }
        let bytes = self.pieces.div_ceil(8) as usize;
        let bits = self.lent.entry(file).or_insert_with(|| vec![0; bytes]);
        for piece in (start + from) / length..=(start + to - 1) / length {
            if let Some(byte) = bits.get_mut((piece / 8) as usize) {
                *byte |= 0x80 >> (piece % 8);
            }
        }
    }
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
    files: Vec<Own>,
    /// The files that were there as the torrent was added and couldn't be opened as they were read: they, or their drive,
    /// went (rule 3).
    pub(super) went: BTreeSet<usize>,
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
    pub(super) fn new(piece_length: u64, files: impl Iterator<Item = (u64, u64)>) -> Self {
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
        Self { piece_length, total, files, went: BTreeSet::new() }
    }

    /// Notes that file `file`'s own bytes `buf`, at `offset` in it, as read.
    pub(super) fn saw(&mut self, file: usize, offset: u64, buf: &[u8]) {
        let (length, per) = (self.piece_length, self.piece_length.div_ceil(BLOCK).max(1));
        let Some(own) = self.files.get_mut(file) else { return };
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
            if buf[done..end].iter().any(|b| *b != 0)
                && let Some(bit) = piece.checked_sub(own.first).map(|p| p * per + within / BLOCK)
                && let Some(byte) = own.bits.get_mut((bit / 8) as usize)
            {
                *byte |= 0x80 >> (bit % 8);
            }
            done = end;
        }
    }

    /// Notes that a read of file `file` found it ending at `at`, short of its length.
    pub(super) fn cut(&mut self, file: usize, at: u64) {
        if let Some(own) = self.files.get_mut(file) {
            own.ends = Some(own.ends.map_or(at, |ends| ends.min(at)));
        }
    }

    /// Notes that a read of file `file` failed, other than at its end.
    pub(super) fn unreadable(&mut self, file: usize) {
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
    pub fn holds(&self, file: usize, piece: u64) -> bool {
        self.of(file, piece).is_some_and(|mut blocks| blocks.any(|b| b))
    }

    /// Whether file `file` has bytes in `piece` and every block of the piece holds a byte other than zero, as
    /// each file that has bytes in it read them (ADR 0015, Q1, piece-wide: a block of zeros, or past a
    /// file's end, is not downloaded yet). So a piece shared with a file that's absent, zero, cut short or
    /// of no marks (a padding file) is never filled, whatever this file holds. For a file a note names
    /// (`gate::judge` says which reading applies).
    pub fn filled(&self, file: usize, piece: u64) -> bool {
        let (from, to) = (piece * self.piece_length, ((piece + 1) * self.piece_length).min(self.total));
        if self.piece_length == 0 || from >= to || self.of(file, piece).is_none() {
            return false;
        }
        // Files lie end to end in torrent order: from the first that ends after the piece begins.
        let first = self.files.partition_point(|own| own.start + own.len <= from);
        self.files[first..].iter().take_while(|own| own.start < to).enumerate().all(|(at, own)| {
            let cut = own.ends.is_some_and(|ends| to.min(own.start + own.len) > own.start + ends);
            own.len == 0 || (!cut && self.of(first + at, piece).is_some_and(|mut blocks| blocks.all(|b| b)))
        })
    }

    /// Whether file `file` has bytes in `piece`, isn't cut short in it, and every block of the piece holds a
    /// byte other than zero, whichever file's bytes in that block hold it (ADR 0015, Q1, strict): a
    /// neighbour's part that's absent, empty or cut short doesn't make the piece not downloaded yet. For a
    /// file no note names (`gate::judge` says which reading applies).
    pub fn held(&self, file: usize, piece: u64) -> bool {
        let (from, to) = (piece * self.piece_length, ((piece + 1) * self.piece_length).min(self.total));
        let Some(own) = self.files.get(file) else { return false };
        if self.piece_length == 0 || from >= to || self.of(file, piece).is_none() {
            return false;
        }
        if own.ends.is_some_and(|ends| to.min(own.start + own.len) > own.start + ends) {
            return false;
        }
        // Files lie end to end in torrent order: from the first that ends after the piece begins.
        let mut held = vec![false; (to - from).div_ceil(BLOCK) as usize];
        let first = self.files.partition_point(|own| own.start + own.len <= from);
        for (at, own) in self.files[first..].iter().enumerate().take_while(|(_, own)| own.start < to) {
            let Some(blocks) = self.of(first + at, piece) else { continue };
            let skip = ((own.start.max(from) - from) / BLOCK) as usize;
            blocks.enumerate().for_each(|(block, set)| held[skip + block] |= set);
        }
        held.into_iter().all(|block| block)
    }

    /// Whether a read of file `file` failed other than at its end.
    pub fn is_unreadable(&self, file: usize) -> bool {
        self.files.get(file).is_some_and(|own| own.unreadable)
    }
}

impl Storage {
    /// Keeping what librqbit writes into a file it may not in `dir` (`parts::dir`).
    pub fn keeping_parts_in(self, dir: PathBuf) -> Self {
        Self { parts: Some(dir), ..self }
    }

    /// With every torrent's files in use in `pool`.
    #[cfg(test)]
    pub fn with_files_in_use(self, pool: InUse) -> Self {
        Self { in_use: Arc::new(pool), ..self }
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

    /// What's kept aside of each torrent neither in `listed` (by info hash) nor named by the undo
    /// stack `stack` goes: nothing can bring it back with its pieces. At a start, before any torrent
    /// is added to librqbit; then whenever the stack changes.
    pub(super) fn keep_parts_of(&self, stack: &::undo::State<Running, Entry>, listed: &BTreeSet<String>) {
        let kept: BTreeSet<String> = listed.iter().cloned().chain(super::undo::machine::info_hashes(stack)).collect();
        let hashes: Vec<String> = self.torrents.lock().unwrap().keys().cloned().collect();
        for hash in hashes.iter().filter(|h| !kept.contains(*h)) {
            self.torrent(hash).slots.parts().forget_all();
        }
        let Some(dir) = &self.parts else { return };
        for torrent in std::fs::read_dir(dir).into_iter().flatten().flatten().collect::<Vec<_>>() {
            if !kept.contains(&*torrent.file_name().to_string_lossy()) {
                let _ = std::fs::remove_dir_all(torrent.path());
            }
        }
    }

    /// Opens the files `files` (by index) of torrent `info_hash` for writing, each as `granting` says it
    /// may be ([`Slots::grant`]), then those of `stubs` (each at its path) that are there: before the actor lets the
    /// torrent run. For one `slice`, going on from `so_far`: whether that's all of them. They stay open: the torrent
    /// runs with them ([`Storage::wake`]), or the actor lets go of them ([`Storage::rest`]). On the drive's thread.
    pub(super) fn grant(
        &self,
        info_hash: &str,
        granting: &Granting,
        files: &BTreeSet<usize>,
        stubs: &BTreeMap<usize, PathBuf>,
        so_far: &mut Granted,
        slice: std::time::Duration,
    ) -> bool {
        granting.grant(&self.torrent(info_hash).slots, files, stubs, so_far, &mut Left::of(slice))
    }

    /// Torrent `info_hash` runs: its files are kept open once they're used ([`Slots::wake`]). Asks no drive.
    pub(super) fn wake(&self, info_hash: &str) {
        self.torrent(info_hash).slots.wake();
    }

    /// Torrent `info_hash`'s grant ended and it isn't to run: every file it has is let go of, on the drive
    /// `destination` is on, in turn ([`Slots::rest_in_turn`]).
    pub(super) fn rest(&self, info_hash: &str, destination: &Path) {
        self.torrent(info_hash).slots.rest_in_turn(destination);
    }

    /// Lets go of every file of torrent `info_hash` (`in_use::File::rest`), then waits for the reads and
    /// writes under way, for at most [`drives::PATIENCE`]: before Phantom moves its files, which wait for it.
    /// On the step's blocking task, never the actor's: a close can hang on a drive that doesn't answer.
    pub(super) fn let_go(&self, info_hash: &str) -> bool {
        let Some(torrent) = self.torrents.lock().unwrap().get(info_hash).cloned() else { return true };
        torrent.slots.let_go(super::drives::PATIENCE.wait)
    }

    /// Torrent `info_hash` gets the files `normal` from now on: the rest, set Off, aren't made at their
    /// paths (rule 6). Before each add of it, and as its priorities change.
    pub(super) fn gets(&self, info_hash: &str, normal: BTreeSet<usize>) {
        let torrent = self.torrent(info_hash);
        *torrent.normal.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(normal);
    }

    /// The files Phantom made of torrent `info_hash` since this was last asked, by index: to be noted
    /// Made ([`super::notes`]).
    pub fn take_made(&self, info_hash: &str) -> BTreeMap<usize, Made> {
        let Some(torrent) = self.torrents.lock().unwrap().get(info_hash).cloned() else { return BTreeMap::new() };
        torrent.slots.take_made()
    }

    /// Which file each of torrent `info_hash`'s storage has open is, by index ([`Slots::identities`]):
    /// those a check just read, as it ends. Only `fstat`s of what's open, so the actor may ask.
    pub fn identities(&self, info_hash: &str) -> BTreeMap<usize, Option<Identity>> {
        let Some(torrent) = self.torrents.lock().unwrap().get(info_hash).cloned() else { return BTreeMap::new() };
        torrent.slots.identities()
    }

    /// Waits until each write under way into torrent `info_hash`'s files, librqbit having let go of it, ends,
    /// as one a drive doesn't answer may only much later (#1116): whether they did, or `stop` came first.
    /// Never on the actor.
    pub(super) fn writes_end(&self, info_hash: &str, stop: &std::sync::atomic::AtomicBool) -> bool {
        let torrent = self.torrent(info_hash);
        torrent.waits(|| {
            while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                if !matches!(torrent.changes.try_write(), Err(std::sync::TryLockError::WouldBlock)) {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            false
        })
    }

    /// How many wait for a change to torrent `info_hash`'s files to end.
    #[cfg(test)]
    pub fn waiting(&self, info_hash: &str) -> usize {
        self.torrent(info_hash).waiting.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Runs `f` while every file of torrent `info_hash` is read, as by reads of librqbit's under way.
    #[cfg(test)]
    pub fn reading(&self, info_hash: &str, f: impl FnOnce()) {
        self.torrent(info_hash).slots.reading(f);
    }

    /// How many wait for torrent `info_hash`'s files to be let go of now ([`Storage::let_go`]).
    #[cfg(test)]
    pub fn letting_go(&self, info_hash: &str) -> usize {
        self.torrent(info_hash).slots.letting_go()
    }

    /// Runs `f` while every file of torrent `info_hash` is in use, as by a read or a write of librqbit's.
    #[cfg(test)]
    pub fn in_use(&self, info_hash: &str, f: impl FnOnce()) {
        self.torrent(info_hash).slots.in_use(f);
    }

    /// The pieces, by file, whose bytes of it its storage read from what's kept aside since it was
    /// last opened, the file holding other bytes there or none: one bit each, as [`Storage::shown`]. A
    /// check didn't find them in the file (#621).
    pub fn lent(&self, info_hash: &str) -> BTreeMap<usize, Vec<u8>> {
        let Some(torrent) = self.torrents.lock().unwrap().get(info_hash).cloned() else { return BTreeMap::new() };
        torrent.shown().lock().unwrap_or_else(std::sync::PoisonError::into_inner).lent.clone()
    }

    /// What its storage read of each file of torrent `info_hash`'s own bytes since it was last opened
    /// (ADR 0015); none known: none.
    pub fn marks(&self, info_hash: &str) -> Marks {
        let Some(torrent) = self.torrents.lock().unwrap().get(info_hash).cloned() else { return Marks::default() };
        torrent.shown().lock().unwrap_or_else(std::sync::PoisonError::into_inner).marks.clone()
    }

    /// Runs `f` while every file of torrent `info_hash` is being written, as by a write of librqbit's.
    #[cfg(test)]
    pub fn writing(&self, info_hash: &str, f: impl FnOnce()) {
        self.torrent(info_hash).slots.writing(f);
    }

    /// librqbit's storage of torrent `info_hash`'s files, laid out as `layout`, in `destination`.
    pub(super) fn files(&self, info_hash: &str, layout: Layout, destination: PathBuf) -> Files {
        let torrent = self.torrent(info_hash);
        Files {
            layout,
            destination,
            found: None,
            files: Handle::default(),
            lens: Arc::default(),
            shown: torrent.shown(),
            torrent,
            #[cfg(test)]
            hook: self.hook.clone(),
            #[cfg(test)]
            reads_of: self.reads_of.clone().map(|r| (r, info_hash.to_owned())),
        }
    }

    /// The torrent's open files, made once, with what was kept of them before a restart.
    pub(super) fn torrent(&self, info_hash: &str) -> Arc<Torrent> {
        let mut torrents = self.torrents.lock().unwrap();
        if let Some(torrent) = torrents.get(info_hash) {
            return torrent.clone();
        }
        #[cfg_attr(not(test), expect(unused_mut, reason = "a test's hook"))]
        let mut slots = Slots::new(Parts::new(self.parts_of(info_hash)), self.in_use.clone());
        #[cfg(test)]
        {
            slots.hook = self.hook.clone();
        }
        let slots = Arc::new(slots);
        let torrent = Arc::new(Torrent { slots, ..Torrent::default() });
        torrents.insert(info_hash.to_owned(), torrent.clone());
        torrent
    }

    fn parts_of(&self, info_hash: &str) -> Option<PathBuf> {
        self.parts.as_ref().map(|p| p.join(info_hash))
    }
}

impl Torrent {
    /// `wait()`, for its changes under way to end: counted while it waits, in tests.
    pub(super) fn waits<T>(&self, wait: impl FnOnce() -> T) -> T {
        #[cfg(test)]
        self.waiting.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let waited = wait();
        #[cfg(test)]
        self.waiting.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        waited
    }

    fn shown(&self) -> Arc<Mutex<Shown>> {
        self.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

/// Where a torrent's files go.
#[derive(Clone)]
pub struct Layout {
    /// librqbit's output folder: the destination, or the torrent's own folder in it.
    folder: PathBuf,
    /// Each file's path, by librqbit's index, whatever librqbit calls it: as the record has it
    /// ([`super::store::Record::paths`]: a torrent of one file renamed (#331), a file placed (#358), a
    /// stub). None given: as the info names it, in `folder`.
    paths: Arc<Vec<PathBuf>>,
    /// The files at their stubs in Phantom's folder ([`super::store::Record::stub_path`]), read and
    /// written instead of at their own paths.
    stubbed: Arc<BTreeSet<usize>>,
}

impl Layout {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder, paths: Arc::default(), stubbed: Arc::default() }
    }

    /// Its files at `paths`, by index, those `stubbed` at their stubs.
    pub fn at_paths(mut self, paths: Vec<PathBuf>, stubbed: BTreeSet<usize>) -> Self {
        self.paths = Arc::new(paths);
        self.stubbed = Arc::new(stubbed);
        self
    }

    /// Where librqbit's file `index`, at `relative` in its output folder as the info names it, is.
    fn of(&self, index: usize, relative: &Path) -> PathBuf {
        self.paths.get(index).cloned().unwrap_or_else(|| self.folder.join(relative))
    }

    fn is_stubbed(&self, index: usize) -> bool {
        self.stubbed.contains(&index)
    }
}

/// librqbit's file storage (`FilesystemStorage`), but that `init` makes nothing and finds every
/// file there [closed](Opened::Closed) (#374): a check reads them and changes nothing, no file or
/// folder made, no length set. None is held open: each is opened as it's used, and only if it's still
/// the file found (`in_use.rs`, #1157); one that isn't is read as one not there, and written aside. The actor [grants](Slots::grant) the files a torrent gets as it lets it
/// run. What's written into a closed file goes aside (`parts.rs`), read over it, and into it at its
/// grant. One that isn't there is made when librqbit writes into it (`O_EXCL`, so never over a file
/// put there since: that write goes aside too), with the folders to it, but never the destination (#67);
/// a file set Off only at its stub in Phantom's folder (rule 6: [`Layout::at_paths`]), never at its own path. Nothing is ever
/// removed but what librqbit asks.
///
/// A file a Move to Trash took is closed as it goes ([`Storage::take`]): from then on it's one that
/// isn't there. A write through a storage already taken is refused, as for every other file:
/// librqbit asks for the piece again.
pub(super) struct Files {
    layout: Layout,
    destination: PathBuf,
    /// Its files, opened before librqbit was given the torrent (`found.rs`), until `init` takes them.
    found: Option<Vec<(Option<PathBuf>, Opened)>>,
    /// Its files, as opened; padding (BEP 47) is never opened.
    files: Handle,
    /// Each file's length, by index.
    lens: Arc<Vec<u64>>,
    /// What it kept of what it read ([`Torrent::shown`]).
    shown: Arc<Mutex<Shown>>,
    torrent: Arc<Torrent>,
    #[cfg(test)]
    hook: Option<Hook>,
    /// A test's hold on its reads, with its torrent's info hash.
    #[cfg(test)]
    reads_of: Option<(ReadsOf, String)>,
}

impl Files {
    /// With its files `found` already: its `init` asks no disk.
    pub(super) fn with_found(mut self, found: Vec<(Option<PathBuf>, Opened)>) -> Self {
        self.found = Some(found);
        self
    }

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
        #[cfg(test)]
        self.at(At::Begin);
        let _changing = self.torrent.changes.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        #[cfg(test)]
        self.at(At::Change);
        #[cfg(test)]
        self.at(At::Write);
        // A file set Off is written into no more (rule 6), so whatever changes it from now on is a person's.
        if self.torrent.is_off(index) && !self.layout.is_stubbed(index) {
            self.files.change(index, |_, opened| {
                if let Opened::Open(file) = opened {
                    *opened = Opened::Closed(Some(file.clone()));
                }
                Ok(())
            })?;
        }
        let written = self.files.read(index, |_, opened| {
            match opened {
                Opened::Open(file) => match file.open() {
                    Ok(handle) => {
                        #[cfg(test)]
                        self.at(At::Writing);
                        write_at(&handle, offset, bufs)?
                    }
                    // Not at its path any more: what's written goes aside, as into a closed file, and a size
                    // check finds what happened (rule 3).
                    Err(e) if in_use::not_it(&e) => self.keep(index, offset, bufs)?,
                    Err(e) => return Err(e.into()),
                },
                Opened::Closed(Some(_)) => {
                    if !self.torrent.is_off(index) {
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
        // A file set Off is never made at its own path (rule 6): only at its stub, once it's stubbed.
        if (self.torrent.is_off(index) && !self.layout.is_stubbed(index)) || !self.made(index)? {
            return self.files.read(index, |_, opened| match opened {
                Opened::HandedOn => bail!("file {index} was handed on"),
                Opened::Open(_) | Opened::Closed(_) => self.keep(index, offset, bufs),
            });
        }
        self.files.read(index, |_, opened| match opened {
            Opened::Open(f) => {
                #[cfg(test)]
                self.at(At::Writing);
                Ok(write_at(&*f.open()?, offset, bufs)?)
            }
            Opened::Closed(_) | Opened::HandedOn => bail!("file {index} was handed on"),
        })
    }

    /// Keeps `bufs`, written at `offset` into file `index`, aside, synced: one that can't be fails
    /// the write.
    fn keep(&self, index: usize, offset: u64, bufs: &[&[u8]]) -> Result<()> {
        // Nothing writes a file aside that much but a loop: its shared pieces, again for a few that fail.
        let cap = self.lens.get(index).map_or(u64::MAX / 2, |len| 4 * len + (64 << 10));
        self.torrent.slots.parts().keep(index, offset, bufs, cap).with_context(|| format!("keeping a part of file {index} aside"))
    }

    /// `file`, file `index`, there as the torrent was added, opened to be read: one that can't be now [went](Marks::went).
    fn open_to_read(&self, index: usize, file: &in_use::File) -> std::io::Result<Arc<std::fs::File>> {
        file.open().inspect_err(|e| {
            if !in_use::another(e) {
                self.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner).marks.went.insert(index);
            }
        })
    }

    /// File `index`'s bytes from `offset` into `buf`: what's in `file` (if it's open), with what's kept
    /// of it over them. All of them, or it fails. The ranges of them, in the file, whose kept bytes the
    /// file doesn't hold (#621).
    fn read_into(
        &self,
        index: usize,
        file: Option<&std::fs::File>,
        kept: std::io::Result<Vec<(u64, Vec<u8>)>>,
        offset: u64,
        buf: &mut [u8],
    ) -> Result<Vec<(u64, u64)>> {
        let read = match file {
            Some(file) => match read_up_to(file, offset, buf) {
                Ok(read) => read,
                Err(e) => {
                    self.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner).marks.unreadable(index);
                    return Err(e.into());
                }
            },
            None => 0,
        };
        // The file's own bytes, before what's kept aside is laid over them (ADR 0015): up to its end, which
        // is where a read that fails for it stops, so the last of them are seen too.
        if read < buf.len() && file.is_some() {
            self.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner).marks.cut(index, offset + read as u64);
        }
        if read > 0 {
            self.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner).marks.saw(index, offset, &buf[..read]);
        }
        if let Some(lent) = Parts::over(kept?, offset, buf, read) {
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
            // Something of the person's where Phantom's folder goes: what's written goes aside.
            let folders = make_folders(&self.destination, path.parent().context("a file without a folder")?);
            match folders {
                Err(_) if self.layout.is_stubbed(index) => return Ok(false),
                folders => folders?,
            }
            let file = match new_file(path) {
                Ok(file) => file,
                Err(e) if matches!(fs::why(&e), Some(Why::Taken | Why::Link)) => return Ok(false),
                Err(e) => return Err(e).with_context(|| format!("making {path:?}")),
            };
            // It took so long that the files were handed on (#1116): an empty file no note names.
            if !self.files.has_them() {
                bail!("file {index} was handed on");
            }
            self.torrent.slots.was_made(index, &file, self.lens.get(index).copied().unwrap_or(0));
            // What was kept of it, from before it went: in it before anything else.
            self.torrent.slots.parts().write_into(index, &file)?;
            *opened = Opened::Open(self.torrent.slots.file(path, file, true)?);
            Ok(true)
        })
    }
}

/// The file at `path`, of the torrent whose files `slots` are, if it's there, closed. On its drive's thread. None outside
/// `destination`, whatever the path comes from: the torrent isn't added, so nothing is made there either.
pub(super) fn open_closed(slots: &Slots, destination: &Path, path: &Path) -> Result<Opened> {
    if !path.strip_prefix(destination).is_ok_and(|inside| inside.iter().all(|part| part != "..")) {
        bail!("{path:?} isn't in {destination:?}");
    }
    // Opened to read, a folder would pass for a file, and a pipe would wait for someone to write into it.
    if fs::symlink_metadata(path).is_ok_and(|m| !m.is_file() && !m.is_symlink()) {
        bail!("{path:?} isn't a file");
    }
    match open(path) {
        // Let go of until the torrent runs: a check opens it for each read (`in_use::File::rest`).
        Ok(file) => {
            let file = slots.file(path, file, false)?;
            file.rest();
            Ok(Opened::Closed(Some(file)))
        }
        // A link there isn't it (#267): as if nothing were.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound || is_link(&e) => Ok(Opened::Closed(None)),
        // As an older build left the one file of a folder called the same, or a torrent that is a file does (#1426).
        Err(e) if e.kind() == std::io::ErrorKind::NotADirectory => {
            let file = path.ancestors().skip(1).find(|at| fs::symlink_metadata(at).is_ok_and(|m| !m.is_dir()));
            bail!("a file is at {}, where its folder goes", file.unwrap_or(path).display())
        }
        Err(e) => Err(e).with_context(|| format!("opening {path:?}")),
    }
}

/// Makes `file` `len` bytes long if it's shorter: the one place a torrent's file gets its length, and
/// it's never cut (#374). A longer one isn't the torrent's, and the size check finds it missing. Its
/// length is asked of the open file; there's no call that only lengthens one, so a program making
/// it longer than `len` between that and the next line has what it just added cut off.
pub(super) fn grow(file: &std::fs::File, len: u64) -> std::io::Result<()> {
    if file.metadata()?.len() < len {
        fs::leave_holes(file);
        file.set_len(len)?;
    }
    Ok(())
}

/// The most of a file a grant writes, or lengthens by writing zeros, in one step: a drive slow at it answers in
/// between (#1407).
pub(super) const STEP: u64 = if cfg!(test) { 64 << 10 } else { 16 << 20 };

/// For a test: how long a drive that writes zeros into a file as it's lengthened takes for [`STEP`] of them, in
/// milliseconds. None: no drive does.
#[cfg(test)]
pub static ZEROS_TAKE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// [`grow`]s `file`, at `path`, by one [`STEP`] at most where that writes zeros into it: FAT does, and exFAT on
/// some systems. Whether it's `len` long now.
pub(super) fn grow_some(file: &std::fs::File, path: &Path, len: u64) -> std::io::Result<bool> {
    let now = file.metadata()?.len();
    let zeros = || matches!(crate::platform::fs_kind(path).as_deref(), Some("msdos" | "exfat"));
    #[cfg(test)]
    let zeros = || ZEROS_TAKE.load(std::sync::atomic::Ordering::SeqCst) > 0 || zeros();
    let to = if now + STEP < len && zeros() { now + STEP } else { len };
    #[cfg(test)]
    std::thread::sleep(std::time::Duration::from_millis(
        ZEROS_TAKE.load(std::sync::atomic::Ordering::SeqCst) * to.saturating_sub(now).div_ceil(STEP),
    ));
    grow(file, to)?;
    Ok(to == len)
}

/// Makes `file`, empty and to hold `len` bytes, one byte long (a zero): exFAT and FAT give a file another
/// inode at its first byte, so a file is told by its inode only once it has one.
pub(super) fn lasting(file: &std::fs::File, len: u64) -> std::io::Result<()> {
    grow(file, len.min(1))
}

fn write_at(file: &std::fs::File, mut offset: u64, bufs: &[&[u8]]) -> std::io::Result<()> {
    for buf in bufs {
        file.write_all_at(buf, offset)?;
        offset += buf.len() as u64;
    }
    Ok(())
}

/// `buf`'s bytes from `offset` in `file`, up to its end: how many there were.
fn read_up_to(file: &std::fs::File, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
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

/// The file at `path`, for reading only: the person may have one Phantom may not write (#1157). Never
/// through a symbolic link at `path` (#267): one there, dangling or not, isn't the torrent's file, and
/// opening it fails ([`is_link`]); a link to a folder on the way is the person's choice of where the files
/// go, and is followed.
fn open(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new().read(true).open_no_follow(path)
}

/// The file at `path`, as [`open`], for writing too.
pub(super) fn open_to_write(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new().read(true).write(true).open_no_follow(path)
}

/// The file at `path`, made now for reading and writing: never over anything there, a symbolic link
/// too.
fn new_file(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new().read(true).write(true).create_new(true).open_no_follow(path)
}

/// Whether [`open`] failed for a symbolic link at the path.
fn is_link(e: &std::io::Error) -> bool {
    fs::why(e) == Some(Why::Link)
}

/// Whether `name` takes the name of a folder of Phantom's own in a destination: a move's staging
/// (`.phantom-moving-<hash>`), or Phantom's folder (`.phantom`, where the stubs are). No torrent's file or
/// folder may. In any case: APFS folds it, so
/// `.PHANTOM-Moving-…` (or `.phantom-movinſ-…`, were there an `s`) is the same folder.
pub(super) fn phantoms(name: &std::ffi::OsStr) -> bool {
    // Upper, then lower: folds what lowering alone keeps apart, as `ſ` from `s`.
    let name: String = name.to_string_lossy().chars().flat_map(char::to_uppercase).flat_map(char::to_lowercase).collect();
    name.starts_with(".phantom-moving-") || name == super::store::PHANTOM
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

impl Drop for Files {
    /// Its files go on their drive's thread, never this one ([`Handle::drop_on`], #1189).
    fn drop(&mut self) {
        self.files.drop_on(&self.destination);
    }
}

impl TorrentStorage for Files {
    fn init(&mut self, _: &ManagedTorrentShared, metadata: &TorrentMetadata) -> Result<()> {
        // A backstop to the add's check: never a file in a folder of Phantom's own, every path
        // looked at before any file is made; but a stub, which is Phantom's own.
        for (index, info) in metadata.file_infos.iter().enumerate().filter(|(i, _)| !self.layout.is_stubbed(*i)) {
            let path = self.layout.of(index, &info.relative_filename);
            if let Ok(inside) = path.strip_prefix(&self.destination)
                && inside.components().any(|c| phantoms(c.as_os_str()))
            {
                bail!("{inside:?} takes the name of a folder of Phantom's own");
            }
            // Nor one Windows reads otherwise, which leads out of the destination (`C:x`), into another file (`a:b`) or to a
            // device (`NUL`): its drive didn't answer as the names were made to fit it (`names::fit_to_its_drive`).
            let kept = |part: std::path::Component| Names::default().has_characters_for(&part.as_os_str().to_string_lossy());
            if !path.strip_prefix(&self.destination).unwrap_or(&path).components().all(kept) {
                bail!("{path:?} isn't a name this system keeps");
            }
        }
        self.lens = Arc::new(metadata.file_infos.iter().map(|info| info.len).collect());
        // What it reads from now on: what a check finds.
        let pieces = u64::from(metadata.info.lengths().total_pieces());
        let piece_length = u64::from(metadata.info.lengths().default_piece_length());
        self.shown = Arc::new(Mutex::new(Shown {
            piece_length,
            starts: metadata.file_infos.iter().map(|info| info.offset_in_torrent).collect(),
            pieces,
            lent: BTreeMap::new(),
            marks: Marks::new(piece_length, metadata.file_infos.iter().map(|info| (info.offset_in_torrent, info.len))),
        }));
        *self.torrent.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = self.shown.clone();
        if let Some(found) = self.found.take() {
            if found.len() != metadata.file_infos.len() {
                bail!("{} files found of {}", found.len(), metadata.file_infos.len());
            }
            self.files = self.torrent.slots.open_on(found, &self.destination);
            return Ok(());
        }
        let mut files = Vec::with_capacity(metadata.file_infos.len());
        for (index, info) in metadata.file_infos.iter().enumerate() {
            if info.attrs.padding {
                files.push((None, Opened::Closed(None)));
                continue;
            }
            let path = self.layout.of(index, &info.relative_filename);
            let file = open_closed(&self.torrent.slots, &self.destination, &path)?;
            files.push((Some(path), file));
        }
        self.files = self.torrent.slots.open_on(files, &self.destination);
        Ok(())
    }

    fn pread_exact(&self, file: usize, offset: u64, buf: &mut [u8]) -> Result<()> {
        #[cfg(test)]
        self.at(At::Read);
        #[cfg(test)]
        if let Some((reads_of, hash)) = &self.reads_of {
            reads_of(hash, &|| self.files.is_handed_on());
        }
        // Nothing to read: librqbit asks so of the file a piece starts right after, whether it's
        // there or not (one let go of, say), and a failed read would drop the peer that asked.
        if buf.is_empty() {
            return Ok(());
        }
        // Read with the file let go of, so nothing waits for a disk that doesn't answer (#1116). What's kept
        // of it is read first: a grant since puts those bytes into the file.
        // A use under way from here, found under the file's lock: a let-go waits for it (`Slots::let_go`).
        let (open, kept, _using) = self.files.read(file, |_, opened| {
            let open = match opened {
                Opened::Open(f) | Opened::Closed(Some(f)) => Some((Arc::clone(f), self.torrent.slots.using())),
                Opened::Closed(None) => None,
                Opened::HandedOn => bail!("file {file} was handed on"),
            };
            let (open, using) = open.unzip();
            Ok((open, self.torrent.slots.parts().kept(file, offset, buf.len() as u64), using))
        })?;
        #[cfg(test)]
        self.at(At::Reading);
        // What's kept of it, over the file: one let go of, or moved by hand, too.
        // Not at its path any more: as one not there, only what's kept of it is read.
        let handle = match open.as_ref().map(|f| self.open_to_read(file, f)).transpose() {
            Ok(handle) => handle,
            Err(e) if in_use::not_it(&e) => None,
            Err(e) => {
                self.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner).marks.unreadable(file);
                return Err(e.into());
            }
        };
        let lent = self.read_into(file, handle.as_deref(), kept, offset, buf).inspect_err(|_| {
            // A bad sector, or its drive went under the read: whether it still opens says which.
            if let (Some(open), Some(_)) = (&open, &handle) {
                let _ = self.open_to_read(file, open);
            }
        })?;
        let mut shown = self.shown.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        lent.into_iter().for_each(|(from, to)| shown.lent(file, from, to));
        Ok(())
    }

    fn pwrite_all(&self, file: usize, offset: u64, buf: &[u8]) -> Result<()> {
        self.write(file, offset, &[buf])
    }

    fn pwrite_all_vectored(&self, file: usize, offset: u64, bufs: [std::io::IoSlice<'_>; 2]) -> Result<usize> {
        let [a, b] = bufs;
        self.write(file, offset, &[&a, &b])?;
        Ok(a.len() + b.len())
    }

    fn remove_file(&self, index: usize, path: &Path) -> Result<()> {
        let _changing = self.torrent.changes.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        #[cfg(test)]
        self.at(At::Change);
        Ok(std::fs::remove_file(self.layout.of(index, path))?)
    }

    fn remove_directory_if_empty(&self, path: &Path) -> Result<()> {
        let path = self.layout.folder.join(path);
        if !path.is_dir() {
            bail!("cannot remove dir: {path:?} is not a directory")
        }
        super::trash::remove_empty(&path, false).with_context(|| format!("error removing {path:?}"))?;
        Ok(())
    }

    fn ensure_file_length(&self, file: usize, len: u64) -> Result<()> {
        // librqbit asks for the files it gets only. A file set Off but held, until a check applies it,
        // is one it still gets: neither made nor resized.
        if self.torrent.is_off(file) {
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
                match f.open() {
                    Ok(handle) => Ok(grow(&handle, len)?),
                    // Not at its path: nothing of another file is touched.
                    Err(e) if in_use::not_it(&e) => Ok(()),
                    Err(e) => Err(e.into()),
                }
            }
            Opened::HandedOn => bail!("file {file} was handed on"),
            Opened::Closed(_) => Ok(()),
        })
    }

    fn take(&self) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(Files {
            layout: self.layout.clone(),
            destination: self.destination.clone(),
            found: None,
            files: self.files.hand_on(&self.destination),
            lens: self.lens.clone(),
            shown: self.shown.clone(),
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
///
/// A file is known by its inode number, and ext4 (GitHub's Linux runners) gives a freed number to
/// the next file it makes: a file the engine opened later would count as this one (#861). So each
/// count holds a handle of its own, which keeps the number taken, and no count includes those. Windows gives no number
/// again, and renames no folder with a file held open in it: none is held there.
#[cfg(test)]
pub(super) fn open_on(path: &Path) -> impl Fn() -> usize + use<> {
    use std::sync::Mutex;

    use crate::platform::fs::MetadataExt;
    use crate::platform::{handle_number, open_handles};

    /// The handles counts hold.
    static COUNTS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    struct Own(std::fs::File);
    impl Drop for Own {
        fn drop(&mut self) {
            COUNTS.lock().unwrap().retain(|&n| n != handle_number(&self.0));
        }
    }

    let own = Own(std::fs::File::open(path).expect("there to look at"));
    COUNTS.lock().unwrap().push(handle_number(&own.0));
    let meta = fs::opened(&own.0).unwrap();
    let is = (meta.dev(), meta.ino());
    let own = (!cfg!(windows)).then_some(own);
    move || {
        let _keeps_the_number = &own;
        let counts = COUNTS.lock().unwrap();
        open_handles().iter().filter(|(n, of)| !counts.contains(n) && *of == is).count()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use proto::KeptWhy;

    use super::super::trash::{self, Plan, Trash};
    use super::*;

    /// The file at `path`, opened as `file`, as a storage has it.
    fn in_use(path: &Path, file: std::io::Result<std::fs::File>) -> Arc<super::super::in_use::File> {
        InUse::default().file(path, file.unwrap(), true, &Arc::default()).unwrap()
    }

    /// Keeping parts in `dir`, as the engine does in its data dir.
    fn kept(dir: &Path) -> Storage {
        Storage::default().keeping_parts_in(dir.join("parts"))
    }

    /// A trash into a folder of its own, as the engine's tests have.
    fn bin(dir: &Path) -> Trash {
        trash::into(dir.join("trash"), Default::default(), Default::default())
    }

    /// Storage of one file at `path`, opened, of torrent "t".
    fn storage(store: &Storage, dir: &Path, path: &Path) -> Files {
        let mut files = store.files("t", Layout::new(dir.to_owned()), dir.to_owned());
        files.files = store.torrent("t").slots.open(vec![(Some(path.to_owned()), Opened::Open(in_use(path, open_to_write(path))))]);
        files
    }

    /// A Move to Trash of the file at `path`, of torrent "t", as file 0: where it went.
    fn take(store: &Storage, trash: &Trash, dir: &Path, path: &Path) -> trash::Trashed {
        let plan = Plan { location: dir.to_owned(), items: vec![path.to_owned()] };
        let carried = store.take("t", &plan, &[(0, path.to_owned())], trash, |_| {}, &AtomicBool::new(false));
        carried.moved.into_iter().next().expect("moved")
    }

    /// #376: storage of one file at `path`, which isn't there, set Off.
    fn absent(store: &Storage, dir: &Path, path: &Path) -> Files {
        let mut files = store.files("t", Layout::new(dir.to_owned()), dir.to_owned());
        files.files = store.torrent("t").slots.open(vec![(Some(path.to_owned()), Opened::Closed(None))]);
        files
    }

    /// #1189, #835: a storage librqbit drops without handing it on (a torrent it drops unpaused) closes the
    /// files it still has on their drive's thread, never the thread that drops it (the actor's, say), and waits
    /// for none of it. Closed once the drive answers.
    #[test]
    fn a_storage_dropped_without_a_hand_on_closes_its_files_on_their_drives_thread() {
        use std::time::Duration;

        use super::super::drives;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        std::fs::write(&path, [0; 8]).unwrap();
        let open = open_on(&path);
        let store = Storage::default();
        let files = storage(&store, dir.path(), &path);
        assert_eq!(open(), 1);
        let long = drives::Patience { wait: Duration::from_secs(60), unavailable_after: Duration::from_secs(60) };
        let silence = drives::silence(dir.path(), long);
        let (dropped_tx, dropped) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            drop(files);
            dropped_tx.send(()).unwrap();
        });
        let at_once = dropped.recv_timeout(Duration::from_secs(10)).is_ok();
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while !silence.waiting() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        let (outside, waits, held) = (silence.outside(), silence.waiting(), open());
        silence.answers(true);
        assert!(at_once, "dropped at once");
        assert_eq!(outside, 0, "nothing closed on the dropping thread");
        assert!(waits && held == 1, "closed on the drive's thread, which waits: {waits}, open {held}");
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while open() != 0 {
            assert!(std::time::Instant::now() < until, "closed once it answers");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// ADR 0014: a file a Move to Trash takes is closed as it goes, and what was kept aside of it    /// goes too. Nothing of librqbit's reads it, writes it or sets its length in the Trash: it's one
    /// that isn't there, and set Off since it was opened, so a piece it shares with a file the torrent
    /// gets never makes it anew at its path (rule 6): that's kept aside.
    #[test]
    fn a_file_a_move_to_trash_takes_is_closed_as_it_goes() {
        let dir = tempfile::tempdir().unwrap();
        let (store, trash) = (kept(dir.path()), bin(dir.path()));
        let path = dir.path().join("a.bin");
        std::fs::write(&path, [1; 100]).unwrap();
        let mut files = store.files("t", Layout::new(dir.path().to_owned()), dir.path().to_owned());
        files.files = store.torrent("t").slots.open(vec![(Some(path.clone()), Opened::Closed(Some(in_use(&path, open(&path)))))]);
        files.pwrite_all(0, 0, &[7; 10]).unwrap();
        store.gets("t", BTreeSet::new());
        assert!(store.torrent("t").slots.parts().has(0), "kept aside while it's closed");
        let away = take(&store, &trash, dir.path(), &path).to.unwrap();
        let open = open_on(&away);
        assert_eq!(open(), 0, "closed as it went");
        assert!(!store.torrent("t").slots.parts().has(0), "and what was kept of it goes");
        assert!(files.pread_exact(0, 0, &mut [0; 10]).is_err(), "nothing to read of it");
        files.ensure_file_length(0, 150).unwrap();
        files.pwrite_all(0, 20, &[2; 10]).unwrap();
        assert!(!path.exists(), "not made anew at its path");
        assert!(store.torrent("t").slots.parts().has(0), "kept aside");
        assert_eq!(std::fs::read(&away).unwrap(), [1; 100], "the one in the Trash as it went");
        assert!(store.take_made("t").is_empty(), "nothing to be noted Made");
        // Set Normal again, it's made as it's written.
        store.gets("t", [0].into());
        files.pwrite_all(0, 30, &[3; 10]).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), [[0u8; 20].as_slice(), &[2; 10], &[3; 10]].concat());
        let made = store.take_made("t");
        assert!(made[&0].file.is(&Identity::at(&path).unwrap()), "Phantom's own, to be noted Made");
    }

    /// a granted file (open for writing) a Move to Trash takes is closed too: a late
    /// write through a storage already taken never lands in the Trash.
    #[test]
    fn a_granted_file_a_move_to_trash_takes_is_never_written_in_the_trash() {
        let dir = tempfile::tempdir().unwrap();
        let (store, trash) = (kept(dir.path()), bin(dir.path()));
        let path = dir.path().join("a.bin");
        std::fs::write(&path, [1; 100]).unwrap();
        let mut files = store.files("t", Layout::new(dir.path().to_owned()), dir.path().to_owned());
        files.files = store.torrent("t").slots.open(vec![(Some(path.clone()), Opened::Open(in_use(&path, open_to_write(&path))))]);
        let late = files.take().unwrap();
        let away = take(&store, &trash, dir.path(), &path).to.unwrap();
        assert_eq!(open_on(&away)(), 0, "closed as it went");
        let _ = late.pwrite_all(0, 0, &[9; 10]);
        let _ = files.pwrite_all(0, 10, &[9; 10]);
        assert_eq!(std::fs::read(&away).unwrap(), [1; 100], "the one in the Trash as it went");
    }

    /// A part of a closed file that can't be kept aside (the data dir can't be written into; a full
    /// disk alike) fails librqbit's write, so the torrent goes to Error, and nothing is read of it.
    #[test]
    fn a_part_that_cannot_be_kept_fails_the_write() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        std::fs::create_dir(&data).unwrap();
        let store = kept(&data);
        store.gets("t", BTreeSet::new());
        let path = dir.path().join("a.bin");
        std::fs::write(&path, [1; 100]).unwrap();
        let mut files = store.files("t", Layout::new(dir.path().to_owned()), dir.path().to_owned());
        files.files = store.torrent("t").slots.open(vec![(Some(path.clone()), Opened::Closed(Some(in_use(&path, open(&path)))))]);
        crate::platform::set_mode(&data, 0o500).unwrap();
        let wrote = files.pwrite_all(0, 4, &[2; 10]);
        crate::platform::set_mode(&data, 0o755).unwrap();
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
        let store = kept(&dir.path().join("data"));
        let path = dir.path().join("a.bin");
        std::fs::write(&path, [1; 100]).unwrap();
        let mut files = store.files("t", Layout::new(dir.path().to_owned()), dir.path().to_owned());
        files.files = store.torrent("t").slots.open(vec![(Some(path.clone()), Opened::Closed(Some(in_use(&path, open(&path)))))]);
        *store.torrent("t").shown().lock().unwrap() =
            Shown { piece_length: 16, pieces: 7, starts: vec![0], lent: BTreeMap::new(), marks: Marks::default() };
        files.pwrite_all(0, 16, &[2; 8]).unwrap();
        files.pwrite_all(0, 48, &[1; 8]).unwrap();
        files.pwrite_all(0, 96, &[3; 8]).unwrap();
        let mut buf = [0; 104];
        files.pread_exact(0, 0, &mut buf).unwrap();
        assert_eq!((buf[16], buf[48], buf[100]), (2, 1, 3), "what's kept, over the file");
        assert_eq!(std::fs::read(&path).unwrap(), [1; 100], "the file as it was");
        assert_eq!(
            store.lent("t"),
            BTreeMap::from([(0, vec![0b0100_0010])]),
            "pieces 1 (other bytes) and 6 (past its end), not 3 (the same)"
        );
    }

    /// Storage of `files` (each opened for reading, closed if `kept`; its path and the length the
    /// torrent says it has), of torrent "t" with pieces of `piece_length`, its marks as `init` makes them.
    fn marked(store: &Storage, dir: &Path, piece_length: u64, files: &[(&Path, u64)], kept: bool) -> Files {
        if kept {
            store.gets("t", BTreeSet::new());
        }
        let mut storage = store.files("t", Layout::new(dir.to_owned()), dir.to_owned());
        let opened = |path: &Path| match std::fs::File::open(path) {
            file @ Ok(_) if kept => Opened::Closed(Some(in_use(path, file))),
            file @ Ok(_) => Opened::Open(in_use(path, file)),
            Err(_) => Opened::Closed(None),
        };
        storage.files = store.torrent("t").slots.open(files.iter().map(|(path, _)| (Some(path.to_path_buf()), opened(path))).collect());
        let mut start = 0;
        let starts: Vec<(u64, u64)> = files
            .iter()
            .map(|(_, len)| {
                start += len;
                (start - len, *len)
            })
            .collect();
        let pieces = start.div_ceil(piece_length);
        *store.torrent("t").shown().lock().unwrap() = Shown {
            piece_length,
            starts: starts.iter().map(|(s, _)| *s).collect(),
            pieces,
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
        let store = Storage::default();
        let files = marked(&store, dir.path(), 4 * BLOCK, &[(&path, bytes.len() as u64)], false);
        assert!(!store.marks("t").holds(0, 0), "nothing read yet");
        files.pread_exact(0, 0, &mut vec![0; bytes.len()]).unwrap();
        let marks = store.marks("t");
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
        let store = Storage::default();
        let files = marked(&store, dir.path(), 2 * BLOCK, &[(&path, 2 * BLOCK)], false);
        files.pread_exact(0, 0, &mut vec![0; 2 * BLOCK as usize]).unwrap();
        let marks = store.marks("t");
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
        let store = Storage::default();
        let files = marked(&store, dir.path(), 4 * BLOCK, &[(&path, 4 * BLOCK)], false);
        assert!(files.pread_exact(0, 0, &mut vec![0; 4 * block]).is_err(), "ends before the piece does");
        let marks = store.marks("t");
        assert_eq!((marks.holds(0, 0), marks.filled(0, 0)), (true, false), "its last 8 bytes mark block 2, block 3 isn't there");
        assert!(!marks.is_unreadable(0), "at its end isn't a failed read");
        // The last bytes of a piece cut short in its one block don't make it filled.
        let short = dir.path().join("short.bin");
        std::fs::write(&short, [1; 100]).unwrap();
        let store = Storage::default();
        let files = marked(&store, dir.path(), BLOCK, &[(&short, BLOCK)], false);
        assert!(files.pread_exact(0, 0, &mut vec![0; block]).is_err());
        let marks = store.marks("t");
        assert_eq!((marks.holds(0, 0), marks.filled(0, 0)), (true, false), "a block with a file's cut in it is not downloaded yet");
        // A read of only the tail: its bytes are seen all the same.
        let store = Storage::default();
        let files = marked(&store, dir.path(), 4 * BLOCK, &[(&path, 4 * BLOCK)], false);
        assert!(files.pread_exact(0, 2 * BLOCK, &mut vec![0; 2 * block]).is_err());
        let marks = store.marks("t");
        assert_eq!((marks.holds(0, 0), marks.filled(0, 0)), (true, false));
    }

    /// What's kept aside is laid over a file's bytes as it's read; the marks are of the file's own.
    #[test]
    fn what_is_kept_aside_is_not_the_files_own_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, vec![0; 2 * BLOCK as usize]).unwrap();
        let store = kept(&dir.path().join("data"));
        let files = marked(&store, dir.path(), 2 * BLOCK, &[(&path, 2 * BLOCK)], true);
        files.pwrite_all(0, 0, &vec![7; 2 * BLOCK as usize]).unwrap();
        let mut buf = vec![0; 2 * BLOCK as usize];
        files.pread_exact(0, 0, &mut buf).unwrap();
        assert!(buf.iter().all(|b| *b == 7), "what's kept, over the file");
        assert_eq!(store.lent("t"), BTreeMap::from([(0, vec![0b1000_0000])]), "lent: the file holds none of it");
        assert!(!store.marks("t").holds(0, 0), "the file's own are zeros");
    }

    /// A read that fails other than at the file's end marks the file unreadable; one of its neighbours
    /// that reads isn't.
    #[test]
    #[cfg_attr(windows, ignore = "no folder opens as a file on Windows, to fail as it's read")]
    fn a_failed_read_marks_the_file_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        let (readable, unreadable) = (dir.path().join("a.bin"), dir.path().join("folder"));
        std::fs::write(&readable, vec![1; BLOCK as usize]).unwrap();
        std::fs::create_dir(&unreadable).unwrap(); // opens, reads as EISDIR
        let store = Storage::default();
        let files = marked(&store, dir.path(), 2 * BLOCK, &[(&readable, BLOCK), (&unreadable, BLOCK)], false);
        files.pread_exact(0, 0, &mut vec![0; BLOCK as usize]).unwrap();
        assert!(files.pread_exact(1, 0, &mut vec![0; BLOCK as usize]).is_err());
        let marks = store.marks("t");
        assert_eq!((marks.is_unreadable(0), marks.is_unreadable(1)), (false, true));
        assert!(marks.went.is_empty(), "it's there, though it can't be read");
    }

    /// A file there as the torrent was added that can't be opened as it's read went, with its drive or without (#1966). Not
    /// one that fails to read but opens (a bad sector), nor one another is in place of, nor one that was never there.
    #[test]
    fn a_file_that_cant_be_opened_as_its_read_went() {
        let dir = tempfile::tempdir().unwrap();
        let (path, never) = (dir.path().join("a.bin"), dir.path().join("b.bin"));
        std::fs::write(&path, [1; 8]).unwrap();
        let store = Storage::default();
        let files = marked(&store, dir.path(), 8, &[(&path, 8), (&never, 8)], false);
        assert!(store.let_go("t"));
        let went = || {
            let _ = files.pread_exact(0, 0, &mut [0; 8]);
            let _ = files.pread_exact(1, 0, &mut [0; 8]);
            store.marks("t").went
        };
        assert_eq!(went(), [].into(), "it's there");
        std::fs::write(dir.path().join("c.bin"), [2; 9]).unwrap();
        std::fs::rename(dir.path().join("c.bin"), &path).unwrap();
        assert_eq!(went(), [].into(), "another is");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(went(), [0].into());
    }

    /// A piece two files share is marked by each file's own bytes in it, and filled only if every block of it
    /// holds a byte, the other file's too (Q1).
    #[test]
    fn a_shared_piece_is_marked_by_each_files_own_bytes_and_filled_only_if_the_neighbours_are_too() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.bin"), dir.path().join("b.bin"));
        std::fs::write(&a, vec![1; BLOCK as usize]).unwrap();
        std::fs::write(&b, vec![0; BLOCK as usize]).unwrap();
        let store = Storage::default();
        let files = marked(&store, dir.path(), 2 * BLOCK, &[(&a, BLOCK), (&b, BLOCK)], false);
        files.pread_exact(0, 0, &mut vec![0; BLOCK as usize]).unwrap();
        files.pread_exact(1, 0, &mut vec![0; BLOCK as usize]).unwrap();
        let marks = store.marks("t");
        assert_eq!((marks.holds(0, 0), marks.filled(0, 0)), (true, false), "the first file's block: the other is zeros");
        assert_eq!((marks.holds(1, 0), marks.filled(1, 0)), (false, false), "the second's is zeros");
        // A block the neighbour shares, absent: not filled for the file that holds all of its half of it.
        let absent = dir.path().join("absent.bin");
        let store = Storage::default();
        let files = marked(&store, dir.path(), BLOCK, &[(&a, BLOCK / 2), (&absent, BLOCK / 2)], false);
        files.pread_exact(0, 0, &mut vec![0; BLOCK as usize / 2]).unwrap();
        let marks = store.marks("t");
        assert!(!marks.filled(0, 0), "its neighbour's half of the block is nowhere");
        assert!(marks.held(0, 0), "strict: its own half of the block holds a byte, whoever's it is (#858)");
        // The second holds bytes too, as a neighbour that's there does.
        std::fs::write(&b, vec![1; BLOCK as usize]).unwrap();
        let store = Storage::default();
        let files = marked(&store, dir.path(), 2 * BLOCK, &[(&a, BLOCK), (&b, BLOCK)], false);
        files.pread_exact(0, 0, &mut vec![0; BLOCK as usize]).unwrap();
        files.pread_exact(1, 0, &mut vec![0; BLOCK as usize]).unwrap();
        let marks = store.marks("t");
        assert_eq!((marks.filled(0, 0), marks.filled(1, 0)), (true, true), "every block of the piece holds a byte");
    }

    /// #376: librqbit writes 0 bytes into the file before a chunk. Not a byte, not a file, nor its
    /// folders: whether it's one write or two empty slices, as vectored.
    #[test]
    fn a_write_of_nothing_makes_no_file_nor_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("folder/deeper/off.bin");
        let files = absent(&Storage::default(), dir.path(), &path);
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
        let files = absent(&Storage::default(), dir.path(), &path);
        let n = files.pwrite_all_vectored(0, 2, [std::io::IoSlice::new(&[]), std::io::IoSlice::new(b"ab")]).unwrap();
        assert_eq!(n, 2);
        assert_eq!(std::fs::read(&path).unwrap(), b"\0\0ab");
        let n = files.pwrite_all_vectored(0, 0, [std::io::IoSlice::new(b"x"), std::io::IoSlice::new(&[])]).unwrap();
        assert_eq!(n, 1);
        assert_eq!(std::fs::read(&path).unwrap(), b"x\0ab");
    }

    /// librqbit's `take` as it sets a file's length (a check's end), or writes: it waits for that one.
    /// The old storage then changes and makes nothing, a file not there too. The new one has let go of the
    /// files (#1157): one moved by hand and replaced at its path meanwhile is neither written, nor is the
    /// one put there; what's written goes aside.
    #[test]
    fn a_storage_taken_ends_its_length_first_and_then_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (path, absent) = (dir.path().join("a.bin"), dir.path().join("folder/b.bin"));
        std::fs::write(&path, [1; 10]).unwrap();
        let gate = Arc::new(super::super::files::Gate::default());
        let store = kept(dir.path()).with_hook(Arc::new({
            let gate = gate.clone();
            move |at| if at == At::Length { gate.wait() } else { Default::default() }
        }));
        let mut files = store.files("t", Layout::new(dir.path().to_owned()), dir.path().to_owned());
        files.files = store.torrent("t").slots.open(vec![
            (Some(path.clone()), Opened::Open(in_use(&path, open_to_write(&path)))),
            (Some(absent.clone()), Opened::Closed(None)),
        ]);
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
        assert_eq!(std::fs::read(dir.path().join("moved.bin")).unwrap()[..10], [1; 10], "nor the one that was opened");
        assert!(store.torrent("t").slots.parts().has(0), "kept aside");
        taken.pwrite_all(1, 0, &[4; 10]).unwrap();
        drop(files);
        taken.pread_exact(1, 0, &mut [0; 10]).unwrap();
    }

    /// #1157, W1: before Phantom moves a torrent's files, every one is let go of, on a drive that can't tell a
    /// file again too (FAT, exFAT, network), and a read under way is waited for: then nothing of Phantom's
    /// holds a file under the folder.
    #[test]
    fn letting_go_holds_nothing_on_any_drive_once_the_reads_under_way_end() {
        for lasting in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let gate = Arc::new(super::super::files::Gate::default());
            let store = kept(dir.path()).with_files_in_use(InUse::capped(16, Some(lasting))).with_hook(Arc::new({
                let gate = gate.clone();
                move |at| if at == At::Reading { gate.wait() } else { Default::default() }
            }));
            let paths: Vec<PathBuf> = ["a.bin", "b.bin"].iter().map(|n| dir.path().join(n)).collect();
            let mut files = store.files("t", Layout::new(dir.path().to_owned()), dir.path().to_owned());
            let slots = store.torrent("t").slots.clone();
            files.files = slots.open(
                paths
                    .iter()
                    .map(|p| {
                        std::fs::write(p, [1; 10]).unwrap();
                        (Some(p.clone()), Opened::Open(slots.file(p, open_to_write(p).unwrap(), true).unwrap()))
                    })
                    .collect(),
            );
            let open: Vec<_> = paths.iter().map(|p| open_on(p)).collect();
            files.pwrite_all(1, 0, &[2; 4]).unwrap();
            assert_eq!(open.iter().map(|o| o()).collect::<Vec<_>>(), [1, 1], "in use, lasting {lasting}");
            gate.hold(true);
            std::thread::scope(|s| {
                let reading = s.spawn(|| files.pread_exact(0, 0, &mut [0; 4]));
                while !gate.waiting() {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                let (tx, rx) = std::sync::mpsc::channel();
                let store = &store;
                s.spawn(move || tx.send(store.let_go("t")).unwrap());
                assert!(rx.recv_timeout(std::time::Duration::from_millis(100)).is_err(), "waits for the read under way");
                assert_eq!(open[1](), 0, "the other let go of at once");
                gate.hold(false);
                reading.join().unwrap().unwrap();
                assert!(rx.recv().unwrap(), "every one let go of");
            });
            assert_eq!(open.iter().map(|o| o()).collect::<Vec<_>>(), [0, 0], "nothing held, lasting {lasting}");
        }
    }

    /// #1157, rules 1 and 3: a file replaced by hand while it's let go of is never written. One replaced as
    /// a write holds the file it opened (held at the gate) gets that write in the file it opened, the one
    /// moved aside, never in the one put at its path; the next write goes aside.
    #[test]
    fn a_file_replaced_by_hand_around_a_write_is_never_the_one_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, [1; 10]).unwrap();
        let gate = Arc::new(super::super::files::Gate::default());
        let store = kept(dir.path()).with_hook(Arc::new({
            let gate = gate.clone();
            move |at| if at == At::Writing { gate.wait() } else { Default::default() }
        }));
        let mut files = store.files("t", Layout::new(dir.path().to_owned()), dir.path().to_owned());
        files.files = store.torrent("t").slots.open(vec![(Some(path.clone()), Opened::Open(in_use(&path, open_to_write(&path))))]);
        let replace = |bytes: &[u8]| {
            std::fs::rename(&path, dir.path().join("moved.bin")).unwrap();
            std::fs::write(&path, bytes).unwrap();
        };
        // Let go of, then replaced: written aside.
        store.torrent("t").slots.rest(|_| true);
        replace(&[5; 10]);
        files.pwrite_all(0, 0, &[2; 4]).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), [5; 10], "the one put at its path, as it was");
        assert_eq!(std::fs::read(dir.path().join("moved.bin")).unwrap(), [1; 10], "nor the one let go of");
        assert!(store.torrent("t").slots.parts().has(0), "kept aside");
        // Opened by a write, replaced before it writes: it writes the file it opened.
        std::fs::remove_file(&path).unwrap();
        std::fs::rename(dir.path().join("moved.bin"), &path).unwrap();
        store.torrent("t").slots.wake();
        gate.hold(true);
        std::thread::scope(|s| {
            let writing = s.spawn(|| files.pwrite_all(0, 0, &[3; 4]));
            while !gate.waiting() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            replace(&[6; 10]);
            gate.hold(false);
            writing.join().unwrap().unwrap();
        });
        assert_eq!(std::fs::read(&path).unwrap(), [6; 10], "the one put at its path, as it was");
        assert_eq!(std::fs::read(dir.path().join("moved.bin")).unwrap()[..4], [3; 4], "the one it opened");
    }

    /// A symbolic link at a torrent file's path is never the file (#267): opening it fails, to write
    /// it as well, so nothing is made where a dangling one points; and it isn't where the file was
    /// opened.
    #[test]
    fn a_link_at_a_files_path_is_never_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let (path, real, nowhere) = (dir.path().join("a.bin"), dir.path().join("real.bin"), dir.path().join("nowhere.bin"));
        std::fs::write(&real, [1; 100]).unwrap();
        crate::platform::symlink(&real, &path).unwrap();
        let dangling = dir.path().join("b.bin");
        crate::platform::symlink(&nowhere, &dangling).unwrap();
        for open in [open, open_to_write] {
            assert!(open(&path).is_err_and(|e| is_link(&e)), "a link to a file");
            assert!(open(&dangling).is_err_and(|e| is_link(&e)), "a dangling link");
        }
        assert!(std::fs::symlink_metadata(&nowhere).is_err(), "nothing made where the dangling one points");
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
        let store = kept(dir.path());
        let files = storage(&store, dir.path(), &path);
        let panics: Trash = Arc::new(Panics);
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| take(&store, &panics, dir.path(), &path)));
        assert!(panicked.is_err());
        // The storage, and the next move, go on.
        files.pwrite_all(0, 0, &[2; 10]).unwrap();
        files.ensure_file_length(0, 100).unwrap();
        assert_eq!(std::fs::read(&path).unwrap()[..10], [2; 10]);
        take(&store, &bin(dir.path()), dir.path(), &path);
        assert!(!path.exists());
    }
}
