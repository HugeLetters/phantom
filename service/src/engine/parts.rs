//! Kept-aside parts (#374): what librqbit writes into a file Phantom doesn't let it write (one set
//! Off, one not granted yet) goes into a log of that file's in the data dir, and is read
//! over the file, until it's written into it.
//!
//! ```text
//! <data_dir>/parts/<info_hash>/<file index>     one append-only log per file
//!   "PHPARTS1"                                  written as the log is made
//!   record* = offset: u64 LE | len: u32 LE | bytes[len]     (offset in the torrent's file)
//! ```
//!
//! - A [kept](Parts::keep) write returns only once its record is synced: librqbit counts a piece (and
//!   saves it in `.bitv`) after the write returns, so a counted piece always has its bytes behind it.
//!   One that fails (a full disk) is cut back to the last whole record and fails the write: the torrent
//!   goes to Error, as for any failed write.
//! - In memory each log is only an index of its records (a later one wins), never the bytes.
//! - A log is loaded at its first use: a torn last record is cut off (it was never acknowledged); one
//!   that can't be read is [damaged](damaged), and dealt with at a start, before any torrent is added.
//! - [Written in](Parts::write_some) some at a time: ranges into the file, the file synced, then those out of the
//!   index; with none left, the log deleted and its folder synced. A crash in between writes the same bytes again
//!   next time.
//!
//! A leaf lock: taken under a file's slot, nothing is taken under it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use super::storage::STEP;
use crate::platform::fs::FileExt;

/// For a test: how many times some kept bytes were written into a file, and how long each such write takes more,
/// in milliseconds, as on a slow drive.
#[cfg(test)]
pub static WRITTEN_IN: (std::sync::atomic::AtomicU64, std::sync::atomic::AtomicU64) =
    (std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(0));

const MAGIC: &[u8; 8] = b"PHPARTS1";
/// A record's head: its offset and length.
const HEAD: u64 = 12;
const PARTS: &str = "parts";

/// Where every torrent's logs are: `parts/<info_hash>/<file index>`.
pub fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join(PARTS)
}

/// A torrent's kept-aside parts, by file.
#[derive(Default)]
pub(super) struct Parts {
    /// `parts/<info_hash>`; `None` keeps nothing (a write aside fails).
    dir: Option<PathBuf>,
    logs: Mutex<Logs>,
    /// Where a test stops [`Parts::write_some`], as a crash would.
    #[cfg(test)]
    pub stop: Option<Box<dyn Fn(Step) + Send + Sync>>,
}

#[derive(Default)]
struct Logs {
    loaded: bool,
    by_file: BTreeMap<usize, Log>,
}

struct Log {
    file: Arc<File>,
    /// Where the next record goes: the end of the last whole one.
    end: u64,
    /// The bytes it holds of the torrent's file: each range's start, its end and where in the log
    /// its bytes start.
    index: BTreeMap<u64, (u64, u64)>,
}

impl Parts {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self { dir, ..Self::default() }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Logs> {
        let mut logs = self.logs.lock().unwrap_or_else(PoisonError::into_inner);
        if !logs.loaded {
            logs.loaded = true;
            if let Some(dir) = &self.dir {
                logs.by_file = load(dir);
            }
        }
        logs
    }

    /// Keeps `bufs`, one after another, written at `offset` into file `index`, synced before it
    /// returns. A log of more than `cap` bytes of records refuses it: nothing writes a file aside
    /// that much but a loop.
    pub fn keep(&self, index: usize, offset: u64, bufs: &[&[u8]], cap: u64) -> std::io::Result<()> {
        let dir = self.dir.as_ref().ok_or_else(|| std::io::Error::other("nowhere to keep it"))?;
        let mut logs = self.lock();
        let log = match logs.by_file.entry(index) {
            std::collections::btree_map::Entry::Occupied(log) => log.into_mut(),
            std::collections::btree_map::Entry::Vacant(at) => at.insert(Log::make(dir, index)?),
        };
        let len: u64 = bufs.iter().map(|b| b.len() as u64).sum();
        if log.end + HEAD + len > MAGIC.len() as u64 + cap {
            return Err(std::io::Error::other(format!("file {index}'s kept parts would pass {cap} bytes")));
        }
        let mut record = Vec::with_capacity((HEAD + len) as usize);
        record.extend_from_slice(&offset.to_le_bytes());
        record.extend_from_slice(&u32::try_from(len).map_err(std::io::Error::other)?.to_le_bytes());
        bufs.iter().for_each(|b| record.extend_from_slice(b));
        if let Err(e) = log.file.write_all_at(&record, log.end).and_then(|()| log.file.sync_all()) {
            // Back to the last whole record: what failed was never acknowledged.
            let _ = log.file.set_len(log.end);
            return Err(e);
        }
        log.add(offset, offset + len, log.end + HEAD);
        log.end += HEAD + len;
        Ok(())
    }

    /// What file `index`'s log holds of the `len` bytes from `offset`: each range's start, and its bytes.
    pub fn kept(&self, index: usize, offset: u64, len: u64) -> std::io::Result<Vec<(u64, Vec<u8>)>> {
        let logs = self.lock();
        let Some(log) = logs.by_file.get(&index) else { return Ok(Vec::new()) };
        let mut kept = Vec::new();
        for (from, to, at) in log.over(offset, offset + len) {
            let mut bytes = vec![0; (to - from) as usize];
            log.file.read_exact_at(&mut bytes, at)?;
            kept.push((from, bytes));
        }
        Ok(kept)
    }

    /// What was [kept](Parts::kept) of the bytes from `offset` goes into `buf`, over what's there, the
    /// first `read` of them read already from the file. None if `buf` isn't whole; else the ranges
    /// put over it whose kept bytes the file doesn't hold: other bytes there, or none (past its end).
    pub fn over(kept: Vec<(u64, Vec<u8>)>, offset: u64, buf: &mut [u8], read: usize) -> Option<Vec<(u64, u64)>> {
        let end = offset + buf.len() as u64;
        let mut covered = vec![(offset, offset + read as u64)];
        let mut differ = Vec::new();
        for (from, kept) in kept {
            let to = from + kept.len() as u64;
            let (a, b) = ((from - offset) as usize, (to - offset) as usize);
            if b > read || buf[a..b] != kept[..] {
                differ.push((from, to));
            }
            buf[a..b].copy_from_slice(&kept);
            covered.push((from, to));
        }
        covered.sort();
        let mut at = offset;
        for (from, to) in covered {
            if from > at {
                return None;
            }
            at = at.max(to);
        }
        (at >= end).then_some(differ)
    }

    /// The files anything is kept of, by index.
    pub fn files(&self) -> BTreeSet<usize> {
        self.lock().by_file.keys().copied().collect()
    }

    /// Whether anything of file `index` is kept.
    pub fn has(&self, index: usize) -> bool {
        self.lock().by_file.contains_key(&index)
    }

    /// How many bytes of file `index` are kept.
    #[cfg(test)]
    pub fn bytes(&self, index: usize) -> u64 {
        self.lock().by_file.get(&index).map_or(0, |log| log.index.iter().map(|(from, (to, _))| to - from).sum())
    }

    /// Writes everything kept of file `index` into `file` ([`Parts::write_some`]).
    pub fn write_into(&self, index: usize, file: &File) -> std::io::Result<()> {
        while !self.write_some(index, file, || true)? {}
        Ok(())
    }

    /// Writes some of what's kept of file `index` into `file`, synced, about [`STEP`] bytes: from then on that's
    /// kept no more, and with nothing left its log is deleted. Whether nothing is left. Once synced, `its` says
    /// whether `file` still is the torrent's: if not, or on a failure, it stays kept.
    pub fn write_some(&self, index: usize, file: &File, its: impl FnOnce() -> bool) -> std::io::Result<bool> {
        #[cfg(test)]
        let at = |step: Step| {
            if let Some(stop) = &self.stop {
                stop(step);
            }
        };
        // Not locked while it's written: `file`'s drive may not answer, and the actor takes the lock too
        // ([`Parts::forget_all`], #1407).
        let Some((log, ranges)) = self.lock().by_file.get(&index).map(|l| (l.file.clone(), l.some())) else { return Ok(true) };
        let mut bytes = Vec::new();
        for &(from, (to, at)) in &ranges {
            bytes.resize((to - from) as usize, 0);
            log.read_exact_at(&mut bytes, at)?;
            file.write_all_at(&bytes, from)?;
        }
        #[cfg(test)]
        at(Step::Written);
        crate::platform::sync(file)?;
        #[cfg(test)]
        at(Step::Synced);
        #[cfg(test)]
        {
            use std::sync::atomic::Ordering::SeqCst;
            WRITTEN_IN.0.fetch_add(1, SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(WRITTEN_IN.1.load(SeqCst)));
        }
        if !its() {
            return Err(std::io::Error::other("another file is at its path"));
        }
        let mut logs = self.lock();
        let kept = match logs.by_file.get_mut(&index) {
            Some(kept) if Arc::ptr_eq(&kept.file, &log) => kept,
            // Forgotten meanwhile, and maybe kept anew.
            other => return Ok(other.is_none()),
        };
        // What was kept over it meanwhile stays.
        for (from, range) in &ranges {
            if kept.index.get(from) == Some(range) {
                kept.index.remove(from);
            }
        }
        if !kept.index.is_empty() {
            return Ok(false);
        }
        logs.by_file.remove(&index);
        self.delete(index);
        Ok(true)
    }

    /// Deletes what's kept of file `index`: its pieces are let go of.
    pub fn forget(&self, index: usize) {
        if self.lock().by_file.remove(&index).is_some() {
            self.delete(index);
        }
    }

    /// Deletes everything kept of the torrent: it's gone.
    pub fn forget_all(&self) {
        let mut logs = self.lock();
        let indices: Vec<usize> = std::mem::take(&mut logs.by_file).into_keys().collect();
        drop(logs);
        indices.into_iter().for_each(|index| self.delete(index));
    }

    fn delete(&self, index: usize) {
        let Some(dir) = &self.dir else { return };
        let _ = std::fs::remove_file(dir.join(index.to_string()));
        let _ = crate::platform::sync_dir(dir);
        let _ = super::trash::remove_empty(dir, false);
    }
}

/// A step of [`Parts::write_some`], where a test stops it, as a crash would.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Written,
    Synced,
}

impl Log {
    /// A new log of file `index` in `dir`.
    fn make(dir: &Path, index: usize) -> std::io::Result<Self> {
        if let Some(root) = dir.parent() {
            std::fs::create_dir_all(root)?;
        }
        match std::fs::create_dir(dir) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        let mut file = File::options().read(true).write(true).create(true).truncate(true).open(dir.join(index.to_string()))?;
        file.write_all(MAGIC)?;
        file.sync_all()?;
        crate::platform::sync_dir(dir)?;
        Ok(Self { file: Arc::new(file), end: MAGIC.len() as u64, index: BTreeMap::new() })
    }

    /// Records that `[from, to)` of the torrent's file is at `at` in the log, over what was before.
    fn add(&mut self, from: u64, to: u64, at: u64) {
        if from >= to {
            return;
        }
        let overlapping: Vec<u64> = self.index.range(..to).filter(|(_, (end, _))| *end > from).map(|(s, _)| *s).collect();
        for start in overlapping {
            let (end, pos) = self.index.remove(&start).expect("just found");
            if start < from {
                self.index.insert(start, (from, pos));
            }
            if end > to {
                self.index.insert(to, (end, pos + (to - start)));
            }
        }
        self.index.insert(from, (to, at));
    }

    /// The first ranges it holds, of about [`STEP`] bytes: one at least, if it holds any.
    fn some(&self) -> Vec<(u64, (u64, u64))> {
        let mut bytes = 0;
        let ranges = self.index.iter().map(|(&from, &range)| (from, range));
        let within = |&(from, (to, _)): &(u64, (u64, u64))| {
            let before = bytes;
            bytes += to - from;
            before < STEP
        };
        ranges.take_while(within).collect()
    }

    /// The ranges it holds within `[from, to)`: each one's start, end and place in the log.
    fn over(&self, from: u64, to: u64) -> impl Iterator<Item = (u64, u64, u64)> + '_ {
        self.index.range(..to).filter(move |(_, (end, _))| *end > from).map(move |(&start, &(end, at))| {
            let (a, b) = (start.max(from), end.min(to));
            (a, b, at + (a - start))
        })
    }
}

/// The logs in `dir`, read: a torn last record cut off. One that can't be read is left out (and
/// deleted at the next start, [`damaged`]).
fn load(dir: &Path) -> BTreeMap<usize, Log> {
    let mut logs = BTreeMap::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Some(index) = entry.file_name().to_str().and_then(|n| n.parse::<usize>().ok()) else { continue };
        if let Ok(Some(log)) = read(&entry.path()) {
            logs.insert(index, log);
        }
    }
    logs
}

/// The log at `path`, its torn tail cut off; `None`: damaged.
fn read(path: &Path) -> std::io::Result<Option<Log>> {
    let mut file = File::options().read(true).write(true).open(path)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    if bytes.len() < MAGIC.len() || &bytes[..MAGIC.len()] != MAGIC {
        return Ok(None);
    }
    let mut log = Log { file: Arc::new(file), end: MAGIC.len() as u64, index: BTreeMap::new() };
    loop {
        let at = log.end as usize;
        let Some(head) = bytes.get(at..at + HEAD as usize) else { break };
        let offset = u64::from_le_bytes(head[..8].try_into().expect("8 bytes"));
        let len = u32::from_le_bytes(head[8..].try_into().expect("4 bytes")) as u64;
        if at as u64 + HEAD + len > bytes.len() as u64 {
            break;
        }
        log.add(offset, offset + len, log.end + HEAD);
        log.end += HEAD + len;
    }
    if log.end < bytes.len() as u64 {
        log.file.set_len(log.end)?;
        log.file.sync_all()?;
    }
    Ok(Some(log))
}

/// At a start, before any torrent is added: the logs under `root` that can't be read (no magic,
/// unreadable), by torrent and file, deleted. Their pieces are counted with nothing behind them, so
/// the caller clears them.
pub fn damaged(root: &Path) -> Vec<(String, usize)> {
    let mut damaged = Vec::new();
    for torrent in std::fs::read_dir(root).into_iter().flatten().flatten().collect::<Vec<_>>() {
        let hash = torrent.file_name().to_string_lossy().into_owned();
        for entry in std::fs::read_dir(torrent.path()).into_iter().flatten().flatten().collect::<Vec<_>>() {
            let index = entry.file_name().to_str().and_then(|n| n.parse::<usize>().ok());
            let readable = index.is_some() && matches!(read(&entry.path()), Ok(Some(_)));
            if !readable {
                tracing::warn!(hash, file = ?entry.file_name(), "a log of kept parts can't be read: deleted, its pieces cleared");
                let _ = std::fs::remove_file(entry.path());
                damaged.extend(index.map(|i| (hash.clone(), i)));
            }
        }
        let _ = super::trash::remove_empty(&torrent.path(), false);
    }
    damaged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(dir: &Path) -> Parts {
        Parts::new(Some(dir.join("parts/t")))
    }

    fn read(parts: &Parts, offset: u64, len: usize) -> (bool, Vec<u8>) {
        let mut buf = vec![0; len];
        let whole = Parts::over(parts.kept(0, offset, len as u64).unwrap(), offset, &mut buf, 0).is_some();
        (whole, buf)
    }

    /// A later write wins over an earlier one where they overlap, and what's kept outlasts a restart
    /// (a new `Parts` of the same folder).
    #[test]
    fn what_is_kept_reads_back_the_latest_first_and_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let first = parts(dir.path());
        first.keep(0, 2, &[&[1; 6]], 100).unwrap();
        first.keep(0, 4, &[&[2; 2], &[3; 4]], 100).unwrap();
        for p in [&first, &parts(dir.path())] {
            assert_eq!(read(p, 2, 8), (true, vec![1, 1, 2, 2, 3, 3, 3, 3]));
            assert_eq!(read(p, 0, 4), (false, vec![0, 0, 1, 1]), "a hole at 0");
        }
    }

    /// A record cut short (a crash as it was written) is cut off; what came before stays.
    #[test]
    fn a_torn_last_record_is_cut_off() {
        let dir = tempfile::tempdir().unwrap();
        let p = parts(dir.path());
        p.keep(0, 0, &[&[1; 4]], 100).unwrap();
        let path = dir.path().join("parts/t/0");
        let whole = std::fs::metadata(&path).unwrap().len();
        let mut f = File::options().append(true).open(&path).unwrap();
        f.write_all(&[9; 15]).unwrap();
        let again = parts(dir.path());
        assert_eq!(read(&again, 0, 4), (true, vec![1; 4]));
        assert_eq!(std::fs::metadata(&path).unwrap().len(), whole, "cut back");
        again.keep(0, 4, &[&[2; 2]], 100).unwrap();
        assert_eq!(read(&parts(dir.path()), 0, 6), (true, vec![1, 1, 1, 1, 2, 2]));
    }

    /// A log without its magic is damaged: deleted at a start, and named so its pieces are cleared.
    #[test]
    fn a_damaged_log_is_deleted_and_named_at_a_start() {
        let dir = tempfile::tempdir().unwrap();
        parts(dir.path()).keep(0, 0, &[&[1; 4]], 100).unwrap();
        std::fs::write(dir.path().join("parts/t/1"), b"garbage").unwrap();
        assert_eq!(damaged(&dir.path().join("parts")), vec![("t".to_owned(), 1)]);
        assert!(dir.path().join("parts/t/0").exists() && !dir.path().join("parts/t/1").exists());
    }

    /// A write that can't be kept (here, the log full to its cap; a full disk alike) fails, and the log
    /// keeps its last whole record.
    #[test]
    fn a_write_that_cannot_be_kept_fails_and_leaves_the_last_whole_record() {
        let dir = tempfile::tempdir().unwrap();
        let p = parts(dir.path());
        p.keep(0, 0, &[&[1; 4]], 20).unwrap();
        assert!(p.keep(0, 4, &[&[2; 8]], 20).is_err(), "past its cap");
        assert_eq!(read(&parts(dir.path()), 0, 4), (true, vec![1; 4]));
        assert!(Parts::new(None).keep(0, 0, &[&[1]], 20).is_err(), "nowhere to keep it");
    }

    /// Written in, the file has every byte kept, and the log is gone; a crash before the file was synced
    /// leaves the log, written in again next time.
    #[test]
    fn written_in_it_is_in_the_file_and_kept_no_more() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, [0; 10]).unwrap();
        let file = File::options().read(true).write(true).open(&path).unwrap();
        let p = parts(dir.path());
        p.keep(0, 2, &[&[1; 4]], 100).unwrap();
        p.keep(0, 4, &[&[2; 4]], 100).unwrap();
        drop(p);
        let crashing = Parts { stop: Some(Box::new(|s| assert_ne!(s, Step::Written, "crashed"))), ..parts(dir.path()) };
        let crash = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crashing.write_into(0, &file)));
        assert!(crash.is_err());
        let again = parts(dir.path());
        assert!(again.has(0), "still kept");
        again.write_into(0, &file).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), [0, 0, 1, 1, 2, 2, 2, 2, 0, 0]);
        assert!(!again.has(0) && !dir.path().join("parts/t").exists(), "kept no more");
        again.write_into(0, &file).unwrap();
    }

    /// Written in some at a time, each is kept no more once it's in the file, and stays kept if the file isn't the
    /// torrent's any more; what's kept over it meanwhile stays too. The log goes with the last of it.
    #[test]
    fn written_in_some_at_a_time_each_is_kept_until_it_is_in_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = File::options().read(true).write(true).create(true).truncate(true).open(dir.path().join("f")).unwrap();
        let p = parts(dir.path());
        let some = vec![1; STEP as usize];
        for n in 0..3 {
            p.keep(0, n * STEP, &[&some], 4 * STEP).unwrap();
        }
        assert!(p.write_some(0, &file, || false).is_err());
        assert_eq!(p.kept(0, 0, 3 * STEP).unwrap().len(), 3, "another file's at its path: all of it stays kept");
        assert!(!p.write_some(0, &file, || true).unwrap());
        assert_eq!(p.kept(0, 0, 3 * STEP).unwrap().len(), 2);
        let newer = || {
            p.keep(0, STEP, &[&[2; 4]], 4 * STEP).unwrap();
            true
        };
        assert!(!p.write_some(0, &file, newer).unwrap());
        assert_eq!(p.kept(0, STEP, 4).unwrap(), [(STEP, vec![2; 4])], "kept meanwhile");
        p.write_into(0, &file).unwrap();
        let mut whole = vec![1; 3 * STEP as usize];
        whole[STEP as usize..STEP as usize + 4].fill(2);
        assert!(std::fs::read(dir.path().join("f")).unwrap() == whole);
        assert!(!p.has(0) && !dir.path().join("parts/t").exists(), "kept no more");
    }

    /// What was written into the file, then kept anew, is the newer after a crash, though that finds the whole log.
    #[test]
    fn a_crash_midway_gives_the_newer_bytes_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f");
        let file = File::options().read(true).write(true).create(true).truncate(true).open(&path).unwrap();
        let p = parts(dir.path());
        for n in 0..2 {
            p.keep(0, n * STEP, &[&vec![1; STEP as usize]], 9 * STEP).unwrap();
        }
        assert_eq!(p.bytes(0), 2 * STEP);
        assert!(!p.write_some(0, &file, || true).unwrap());
        assert_eq!(p.bytes(0), STEP);
        p.keep(0, 0, &[&[2; 8]], 9 * STEP).unwrap();
        drop(p);
        parts(dir.path()).write_into(0, &file).unwrap();
        let now = std::fs::read(&path).unwrap();
        assert!(now[..8] == [2; 8] && now[8..].iter().all(|b| *b == 1) && now.len() as u64 == 2 * STEP);
    }

    /// The actor forgets a torrent's parts while they're written into a file whose drive doesn't answer (#1407):
    /// it waits for none of that.
    #[test]
    fn forgetting_all_waits_for_no_write() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static WRITTEN: AtomicBool = AtomicBool::new(false);
        static FORGOTTEN: AtomicBool = AtomicBool::new(false);
        fn until(done: &AtomicBool) {
            let begun = std::time::Instant::now();
            while !done.load(Ordering::SeqCst) {
                assert!(begun.elapsed() < std::time::Duration::from_secs(10), "it waits for the write");
                std::thread::yield_now();
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let held = |step| {
            if step == Step::Written {
                WRITTEN.store(true, Ordering::SeqCst);
                until(&FORGOTTEN);
            }
        };
        let p = Parts { stop: Some(Box::new(held)), ..parts(dir.path()) };
        p.keep(0, 0, &[&[1; 4]], 100).unwrap();
        let file = File::options().read(true).write(true).create(true).truncate(true).open(dir.path().join("f")).unwrap();
        std::thread::scope(|s| {
            let written = s.spawn(|| p.write_into(0, &file));
            until(&WRITTEN);
            p.forget_all();
            FORGOTTEN.store(true, Ordering::SeqCst);
            written.join().unwrap().unwrap();
        });
        assert!(!p.has(0) && !dir.path().join("parts/t/0").exists());
    }
}
