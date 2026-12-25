//! The files in use (#1157, 3b): a torrent's file as its storage has it ([`File`]), which knows which file
//! it is, and opens it when it's used. Nothing else holds a torrent's file open.
//!
//! - **Opened again only if it's that file.** [`File::open`] hands out the handle it has, or opens the path
//!   again and asks the opened file for its key (`platform::Keys`: its inode and the time it was made where
//!   the drive keeps those for good, else its size and modified time, as a restart compares them) before
//!   anything reads or writes through it. Nothing can swap it between that look and the write, which goes
//!   through the same handle. Another file there, or none, is [`not_it`]: a write goes aside (`parts.rs`), a
//!   read finds nothing, and the size checks find what happened (rules 1, 3).
//! - **A capped pool per drive** ([`InUse`]), the same on every drive: past the cap, the least recently used
//!   file of that drive that nothing is using is closed, its key taken as it goes, if its key tells it again
//!   once closed (`FileKey::tells_again`). One whose key doesn't (its size and modified time: Linux's FAT and
//!   exFAT, network drives) stays open while its torrent runs, whatever the cap: another of its size and time
//!   put at its path would be taken for it (the user, #1187's review B2). Never another drive's: closing can
//!   hang on a drive that doesn't answer (#835), and only what's on that drive waits for it.
//! - **Let go of** ([`File::rest`]) as librqbit lets go of the torrent (a pause, the end of a check, taking it
//!   out: on its drive's thread, never the actor's, `slots::Handle::hand_on`) and before Phantom moves its files (a Move, Rename, Place, Delete, Move to Trash): nothing is kept
//!   open meanwhile, on any drive, and a read or a write under way keeps its own handle until it ends
//!   ([`Handles::wait`]). A resting file is opened for each use, and closed after, until the torrent runs
//!   again ([`File::wake`]).

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use super::notes::Identity;
use crate::platform::fs::{self, MetadataExt};
use crate::platform::{FileKey, Keys};

/// Every torrent's files in use, a pool per drive.
pub(super) struct InUse {
    budget: Arc<Budget>,
    drives: Mutex<HashMap<u64, Arc<Drive>>>,
    /// How every drive tells its files apart, whatever its kind, for a test.
    #[cfg(test)]
    keys: Option<Keys>,
}

/// How many files the pools may keep open, but those in use: half of what the service may hold open, less
/// one for each torrent librqbit has (its pieces file, which it holds open as long as it has the torrent),
/// shared by at least 8 drives (`drives::name`, #1135), and at most 256 a drive. The other half is left to
/// peers and everything else. Past half the limit in torrents, a drive keeps one file open, and the pieces
/// files alone hold more than half: the raised limit (3a) makes that thousands of torrents.
struct Budget {
    limit: u64,
    /// The torrents librqbit has now ([`Live`]).
    torrents: AtomicUsize,
    /// The drives with a pool.
    drives: AtomicUsize,
    /// A drive's cap whatever the rest, for a test.
    #[cfg(test)]
    fixed: Option<usize>,
}

impl Budget {
    /// How many of a drive's files stay open at most now, but those in use.
    fn per_drive(&self) -> usize {
        #[cfg(test)]
        if let Some(fixed) = self.fixed {
            return fixed;
        }
        let half = usize::try_from(self.limit / 2).unwrap_or(usize::MAX);
        let drives = self.drives.load(Ordering::Relaxed).max(8);
        (half.saturating_sub(self.torrents.load(Ordering::Relaxed)) / drives).clamp(1, 256)
    }
}

/// A torrent librqbit has, holding its pieces file open: counted against the pools while it lives.
pub(super) struct Live(Arc<Budget>);

impl Drop for Live {
    fn drop(&mut self) {
        self.0.torrents.fetch_sub(1, Ordering::Relaxed);
    }
}

/// A drive's files in use.
struct Drive {
    keys: Keys,
    open: Mutex<Vec<Weak<File>>>,
}

impl Default for InUse {
    fn default() -> Self {
        Self::with_limit(crate::platform::open_files_limit())
    }
}

impl InUse {
    /// With the system letting the service hold `limit` files open ([`Budget`]).
    pub fn with_limit(limit: u64) -> Self {
        Self {
            budget: Arc::new(Budget {
                limit,
                torrents: AtomicUsize::new(0),
                drives: AtomicUsize::new(0),
                #[cfg(test)]
                fixed: None,
            }),
            drives: Mutex::default(),
            #[cfg(test)]
            keys: None,
        }
    }

    /// A pool of `per_drive` files a drive, every drive's file numbers lasting or not as `lasting` says (its
    /// kind's by default), for a test.
    #[cfg(test)]
    pub fn capped(per_drive: usize, lasting: Option<bool>) -> Self {
        let budget = Budget { limit: 0, torrents: AtomicUsize::new(0), drives: AtomicUsize::new(0), fixed: Some(per_drive) };
        Self { budget: Arc::new(budget), drives: Mutex::default(), keys: lasting.map(Keys::lasting) }
    }

    /// A torrent librqbit has from now until the result drops: its pieces file is open meanwhile.
    pub fn live(&self) -> Live {
        self.budget.torrents.fetch_add(1, Ordering::Relaxed);
        Live(self.budget.clone())
    }

    /// The torrent's file at `path`, open as `handle` (for writing too if `writes`), its handles counted in
    /// `handles`. One that's to be written has its first byte by now (`storage::lasting`).
    pub fn file(&self, path: &Path, handle: std::fs::File, writes: bool, handles: &Arc<Handles>) -> io::Result<Arc<File>> {
        let meta = fs::opened(&handle)?;
        let drive = self.drive(meta.dev(), path);
        let (is, key) = (Identity::of(&meta), drive.keys.key(&meta));
        let handle = Arc::new(handle);
        handles.track(&handle);
        let file = Arc::new_cyclic(|me| File {
            me: me.clone(),
            path: path.to_owned(),
            is,
            writes,
            drive: drive.clone(),
            budget: self.budget.clone(),
            handles: handles.clone(),
            state: Mutex::new(State { handle: Some(handle), resting: false, key: Some(key) }),
            used: AtomicU64::new(tick()),
        });
        handles.register(&file);
        file.keep_open();
        Ok(file)
    }

    fn drive(&self, dev: u64, path: &Path) -> Arc<Drive> {
        let mut drives = self.drives.lock().unwrap_or_else(PoisonError::into_inner);
        drives
            .entry(dev)
            .or_insert_with(|| {
                self.budget.drives.fetch_add(1, Ordering::Relaxed);
                #[cfg(test)]
                if let Some(keys) = self.keys {
                    return Arc::new(Drive { keys, open: Mutex::default() });
                }
                Arc::new(Drive { keys: Keys::of_drive(path), open: Mutex::default() })
            })
            .clone()
    }

    /// How many files of the drive `dev` are open in the pool now, for tests.
    #[cfg(test)]
    pub fn open_on(&self, dev: u64) -> usize {
        let drives = self.drives.lock().unwrap();
        drives
            .get(&dev)
            .map_or(0, |d| d.open.lock().unwrap().iter().filter_map(Weak::upgrade).filter(|f| f.state().handle.is_some()).count())
    }
}

/// The handles of a torrent's files given out and still held, by the pool or by a read or a write under
/// way: [`Handles::wait`] waits for them to go.
#[derive(Default)]
pub(super) struct Handles {
    held: Mutex<Vec<Weak<std::fs::File>>>,
    /// The uses under way ([`Use`]).
    uses: AtomicU64,
    /// Its torrent's files, for [`Handles::wake`].
    files: Mutex<Vec<Weak<File>>>,
    /// How many times its torrent was let run ([`Handles::wake`]).
    wakes: AtomicU64,
    /// How many wait for them now, for tests to wait on.
    #[cfg(test)]
    waiting: AtomicUsize,
}

/// A use under way of a torrent's file, from before it's opened until it ends: [`Handles::wait`] waits for
/// it too.
pub(super) struct Use(Arc<Handles>);

impl Drop for Use {
    fn drop(&mut self) {
        self.0.uses.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Handles {
    fn track(&self, handle: &Arc<std::fs::File>) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if held.len() >= 64 {
            held.retain(|h| h.strong_count() > 0);
        }
        held.push(Arc::downgrade(handle));
    }

    fn register(&self, file: &Arc<File>) {
        let mut files = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        if files.len() >= 64 && files.len().is_power_of_two() {
            files.retain(|f| f.strong_count() > 0);
        }
        files.push(Arc::downgrade(file));
    }

    /// Its torrent runs: each of its files is kept open again once it's used ([`File::wake`]), and a let-go
    /// asked before now ([`File::rest_unless_woken_since`]) lets go of none.
    pub fn wake(&self) {
        self.wakes.fetch_add(1, Ordering::SeqCst);
        let files: Vec<Arc<File>> = self.files.lock().unwrap_or_else(PoisonError::into_inner).iter().filter_map(Weak::upgrade).collect();
        files.iter().for_each(|f| f.wake());
    }

    /// How many times its torrent was let run, for [`File::rest_unless_woken_since`].
    pub fn woken(&self) -> u64 {
        self.wakes.load(Ordering::SeqCst)
    }

    /// A use of a file, begun now: counted until it's dropped.
    pub fn using(self: &Arc<Self>) -> Use {
        self.uses.fetch_add(1, Ordering::SeqCst);
        Use(self.clone())
    }

    /// Waits until no handle is held and no use is under way, for at most `patience`: whether none is. On a drive's thread, never the
    /// actor's.
    pub fn wait(&self, patience: Duration) -> bool {
        #[cfg(test)]
        self.waiting.fetch_add(1, Ordering::SeqCst);
        let until = Instant::now() + patience;
        let none = loop {
            {
                let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
                held.retain(|h| h.strong_count() > 0);
                if held.is_empty() && self.uses.load(Ordering::SeqCst) == 0 {
                    break true;
                }
            }
            if Instant::now() >= until {
                break false;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        #[cfg(test)]
        self.waiting.fetch_sub(1, Ordering::SeqCst);
        none
    }

    /// How many [wait](Handles::wait) now.
    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        self.waiting.load(Ordering::SeqCst)
    }

    /// How many are held now.
    #[cfg(test)]
    pub fn held(&self) -> usize {
        self.held.lock().unwrap().iter().filter(|h| h.strong_count() > 0).count()
    }
}

/// A torrent's file, as it was found at its path or made there.
pub(super) struct File {
    me: Weak<File>,
    path: PathBuf,
    is: Identity,
    /// Opened for writing too.
    writes: bool,
    drive: Arc<Drive>,
    budget: Arc<Budget>,
    handles: Arc<Handles>,
    state: Mutex<State>,
    /// When it was last used, on [`tick`]'s clock.
    used: AtomicU64,
}

struct State {
    handle: Option<Arc<std::fs::File>>,
    /// Let go of with its torrent: opened for each use, and closed after.
    resting: bool,
    /// Its key as it was last closed, or opened ([`Keys::key`]); `None`: not known, so nothing is taken for it.
    key: Option<FileKey>,
}

/// What [`File::open`] fails with for a file that isn't at its path any more: another there, or none.
#[derive(Debug)]
struct NotIt;

impl std::fmt::Display for NotIt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("another file is at its path")
    }
}

impl std::error::Error for NotIt {}

/// Whether `e`, from [`File::open`], says the file isn't at its path: gone, or another there.
pub(super) fn not_it(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::NotFound || e.get_ref().is_some_and(|e| e.is::<NotIt>())
}

/// How many times a file was opened again, for measurements.
#[cfg(test)]
pub static OPENS: AtomicU64 = AtomicU64::new(0);

/// For a test: a file under one of these folders is opened again only once the folder's gate is open, as on a
/// drive that doesn't answer.
#[cfg(test)]
static HELD_AGAIN: Mutex<Vec<(PathBuf, Arc<super::files::Gate>)>> = Mutex::new(Vec::new());

/// Holds every file under `folder` (as named, and as its links resolve) as it's opened again, until the gate is
/// opened.
#[cfg(test)]
pub fn hold_again(folder: &Path) -> Arc<super::files::Gate> {
    let gate = Arc::new(super::files::Gate::default());
    gate.hold(true);
    let mut held = HELD_AGAIN.lock().unwrap();
    held.push((folder.to_owned(), gate.clone()));
    // Its parent is there, the folder not yet.
    if let (Some(parent), Some(name)) = (folder.parent().and_then(|p| p.canonicalize().ok()), folder.file_name()) {
        held.push((parent.join(name), gate.clone()));
    }
    gate
}

/// A clock for which file was used last.
fn tick() -> u64 {
    static TICKS: AtomicU64 = AtomicU64::new(0);
    TICKS.fetch_add(1, Ordering::Relaxed)
}

impl File {
    /// That very file: the handle it has, or its path opened again if that's still it.
    pub fn open(&self) -> io::Result<Arc<std::fs::File>> {
        self.used.store(tick(), Ordering::Relaxed);
        let key = {
            let state = self.state();
            if let Some(handle) = &state.handle {
                return Ok(handle.clone());
            }
            state.key
        };
        // Opened with nothing locked: a drive that doesn't answer holds up this use alone.
        let handle = Arc::new(self.again(key)?);
        self.handles.track(&handle);
        let mut state = self.state();
        if let Some(handle) = &state.handle {
            return Ok(handle.clone());
        }
        if !state.resting {
            state.handle = Some(handle.clone());
            drop(state);
            self.keep_open();
        }
        Ok(handle)
    }

    /// Its path opened again, if that's this file, by its key: [`NotIt`] if another is there, not found if none.
    fn again(&self, key: Option<FileKey>) -> io::Result<std::fs::File> {
        #[cfg(test)]
        OPENS.fetch_add(1, Ordering::Relaxed);
        #[cfg(test)]
        {
            let gate = HELD_AGAIN.lock().unwrap().iter().find(|(folder, _)| self.path.starts_with(folder)).map(|(_, gate)| gate.clone());
            if let Some(gate) = gate {
                gate.wait();
            }
        }
        let handle = fs::open_again(&self.path, self.writes)?;
        let meta = fs::opened(&handle)?;
        if !meta.is_file() || key != Some(self.drive.keys.key(&meta)) {
            return Err(io::Error::other(NotIt));
        }
        Ok(handle)
    }

    /// Which file it is. Asks no disk.
    pub fn is(&self) -> Identity {
        self.is
    }

    /// Whether it's what's at its path now, the same file, not a link to it: while its handle is held, by drive
    /// and inode, which no other file has meanwhile (its size and modified time may change between two looks
    /// as it's written); else by its key.
    pub fn is_at_its_path(&self) -> bool {
        let Some(there) = fs::symlink_metadata(&self.path).ok().filter(|m| m.is_file()) else { return false };
        let handle = self.state().handle.clone();
        match handle {
            Some(handle) => fs::opened(&handle).is_ok_and(|held| Identity::of(&held) == Identity::of(&there)),
            None => self.state().key == Some(self.drive.keys.key(&there)),
        }
    }

    /// Closes the handle it has, its key taken first: a use under way keeps its own.
    #[cfg(test)]
    pub fn let_go(&self) {
        self.close(self.state());
    }

    /// [`File::let_go`], with its state locked as `state`.
    fn close(&self, mut state: MutexGuard<'_, State>) {
        if let Some(handle) = state.handle.take() {
            state.key = self.key_of(&handle);
            drop(state);
            drop(handle);
        }
    }

    /// The key of the file open as `handle` (`fstat`), or none.
    fn key_of(&self, handle: &std::fs::File) -> Option<FileKey> {
        fs::opened(handle).ok().map(|m| self.drive.keys.key(&m))
    }

    /// [Lets go of it](File::let_go) until it's [woken](File::wake): each use opens it, and closes it after.
    pub fn rest(&self) {
        self.rest_unless(None);
    }

    /// [`File::rest`], unless its torrent was let run since it was let run the `woken`th time
    /// ([`Handles::woken`]): a let-go late on its drive's thread lets go of nothing a later Resume keeps.
    pub fn rest_unless_woken_since(&self, woken: u64) {
        self.rest_unless(Some(woken));
    }

    fn rest_unless(&self, woken: Option<u64>) {
        // Where a drive that doesn't answer holds it up, in a test: never on the actor (#835).
        super::drives::wait_if_silenced(&self.path);
        let mut state = self.state();
        // Under its lock, which [`Handles::wake`] takes after it counts: either it's woken after, or not rested.
        if woken.is_some_and(|woken| woken != self.handles.woken()) {
            return;
        }
        state.resting = true;
        self.close(state);
    }

    /// Kept open again once it's used: its torrent runs.
    pub fn wake(&self) {
        self.state().resting = false;
    }

    /// Counted in its drive's pool: past the cap, the least recently used that nothing is using is let go of.
    fn keep_open(&self) {
        let evicted: Vec<Arc<File>> = {
            let mut open = self.drive.open.lock().unwrap_or_else(PoisonError::into_inner);
            open.retain(|f| f.upgrade().is_some_and(|f| f.has_handle()) && !f.ptr_eq(&self.me));
            open.push(self.me.clone());
            let mut all: Vec<Arc<File>> = open.iter().filter_map(Weak::upgrade).collect();
            let over = all.len().saturating_sub(self.budget.per_drive());
            all.sort_by_key(|f| f.used.load(Ordering::Relaxed));
            all.into_iter().filter(|f| f.idle()).take(over).collect()
        };
        // Closed with the pool free.
        evicted.iter().for_each(|f| f.let_go_if_idle());
    }

    /// Whether the pool may close it now: nothing but the pool holds its handle, and its key tells it again
    /// once closed.
    fn idle(&self) -> bool {
        self.state
            .try_lock()
            .is_ok_and(|s| s.handle.as_ref().is_some_and(|h| Arc::strong_count(h) == 1) && s.key.is_some_and(|k| k.tells_again()))
    }

    /// [`File::let_go`], unless something is using it now: a write under way would change its key after it's taken.
    fn let_go_if_idle(&self) {
        let Ok(state) = self.state.try_lock() else { return };
        if state.handle.as_ref().is_some_and(|h| Arc::strong_count(h) == 1) && state.key.is_some_and(|k| k.tells_again()) {
            self.close(state);
        }
    }

    fn has_handle(&self) -> bool {
        self.state.try_lock().map_or(true, |s| s.handle.is_some())
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Where a drive that doesn't answer holds up the close of a file still open as it's dropped, in a test:
/// never on the actor (#835, #1189).
#[cfg(test)]
impl Drop for File {
    fn drop(&mut self) {
        if self.state.get_mut().unwrap_or_else(PoisonError::into_inner).handle.is_some() {
            super::drives::wait_if_silenced(&self.path);
        }
    }
}
#[cfg(test)]
mod tests {
    use std::os::unix::fs::MetadataExt as _;

    use super::*;

    struct Dir(tempfile::TempDir);

    impl Dir {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }

        fn path(&self, name: &str) -> PathBuf {
            self.0.path().join(name)
        }

        /// File `name`, made with `bytes`, in `pool`, its handles counted in `handles`.
        fn file(&self, pool: &InUse, handles: &Arc<Handles>, name: &str, bytes: &[u8]) -> Arc<File> {
            std::fs::write(self.path(name), bytes).unwrap();
            let handle = std::fs::File::options().read(true).write(true).open(self.path(name)).unwrap();
            pool.file(&self.path(name), handle, true, handles).unwrap()
        }

        fn dev(&self) -> u64 {
            std::fs::metadata(self.0.path()).unwrap().dev()
        }
    }

    fn read(file: &File) -> io::Result<Vec<u8>> {
        use std::io::Read;
        let mut bytes = Vec::new();
        (&*file.open()?).read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    /// Another file put at `path`, as a person replacing it by hand.
    fn replace(path: &Path, bytes: &[u8]) {
        let aside = path.with_extension("new");
        std::fs::write(&aside, bytes).unwrap();
        std::fs::rename(aside, path).unwrap();
    }

    /// A drive's pool holds at most its cap of the files that may be let go of, the least recently used
    /// closed; each is opened again as it's used.
    #[test]
    fn a_drive_holds_its_cap_and_opens_the_rest_again_as_they_are_used() {
        let (dir, pool, handles) = (Dir::new(), InUse::capped(4, Some(true)), Arc::default());
        let files: Vec<_> = (0..20).map(|n| dir.file(&pool, &handles, &n.to_string(), &[n as u8; 8])).collect();
        assert_eq!(pool.open_on(dir.dev()), 4, "the cap");
        for (n, file) in files.iter().enumerate().rev() {
            assert_eq!(read(file).unwrap(), [n as u8; 8], "file {n}, opened again");
        }
        assert_eq!(pool.open_on(dir.dev()), 4);
        assert_eq!(handles.held(), 4, "no handle kept but the pool's");
    }

    /// Opened again, a file is that very file: another put at its path, or none, isn't it, and nothing
    /// reads or writes it (rules 1, 3).
    #[test]
    fn a_file_let_go_of_is_opened_again_only_if_it_is_that_file() {
        let (dir, pool, handles) = (Dir::new(), InUse::capped(4, Some(true)), Arc::default());
        let file = dir.file(&pool, &handles, "a", &[1; 8]);
        file.let_go();
        assert_eq!(read(&file).unwrap(), [1; 8], "the same file");
        file.let_go();
        // Another of its size and time: on a drive whose numbers last and that keeps when a file was made,
        // still not it.
        let was = std::fs::metadata(dir.path("a")).unwrap();
        replace(&dir.path("a"), &[2; 8]);
        if was.created().is_ok() {
            std::fs::File::options().write(true).open(dir.path("a")).unwrap().set_modified(was.modified().unwrap()).unwrap();
        }
        let e = file.open().unwrap_err();
        assert!(not_it(&e) && e.kind() != io::ErrorKind::NotFound, "another: {e}");
        assert!(!file.is_at_its_path());
        std::fs::remove_file(dir.path("a")).unwrap();
        assert_eq!(file.open().unwrap_err().kind(), io::ErrorKind::NotFound, "none");
        assert_eq!(std::fs::metadata(dir.path("a")).ok().map(|m| m.len()), None, "nothing made");
    }

    /// On a drive whose file numbers don't last (Linux's FAT and exFAT), a file let go of (a pause, a Move) is
    /// opened again only if its size and modified time are what they were as it was let go of: what a restart
    /// compares (rule 10). Its number may change meanwhile.
    #[test]
    fn a_drive_whose_numbers_dont_last_tells_a_file_by_its_size_and_time() {
        let (dir, pool, handles) = (Dir::new(), InUse::capped(2, Some(false)), Arc::default());
        let files: Vec<_> = (0..5).map(|n| dir.file(&pool, &handles, &n.to_string(), &[n as u8; 8])).collect();
        assert_eq!(pool.open_on(dir.dev()), 5, "kept while it runs, whatever the cap");
        files[0].let_go();
        assert_eq!(read(&files[0]).unwrap(), [0; 8], "as it was left");
        // Copied over by another of its size and time, as a renumbering drive would show it: taken for it.
        files[2].let_go();
        let was = std::fs::metadata(dir.path("2")).unwrap().modified().unwrap();
        let copy = dir.path("copy");
        std::fs::write(&copy, [2; 8]).unwrap();
        std::fs::File::options().write(true).open(&copy).unwrap().set_modified(was).unwrap();
        std::fs::rename(&copy, dir.path("2")).unwrap();
        assert_eq!(read(&files[2]).unwrap(), [2; 8], "the same size and time: the same file");
        files[1].let_go();
        // Written in place, its size changed: as after a restart, it isn't taken for itself.
        std::fs::OpenOptions::new().append(true).open(dir.path("1")).unwrap().set_len(9).unwrap();
        assert!(not_it(&files[1].open().unwrap_err()));
    }

    /// While its handle is held, a file is at its path if that's the very file: written meanwhile, on a
    /// drive that tells files by their size and modified time too, it still is (no spurious Check, S1 of
    /// #1187's review); another put there isn't.
    #[test]
    fn a_file_held_is_at_its_path_while_it_is_written() {
        let (dir, pool, handles) = (Dir::new(), InUse::capped(4, Some(false)), Arc::default());
        let file = dir.file(&pool, &handles, "a", &[1; 8]);
        let stop = std::sync::atomic::AtomicBool::new(false);
        let mut not = 0;
        std::thread::scope(|s| {
            s.spawn(|| {
                use std::io::Write;
                let mut writer = std::fs::OpenOptions::new().append(true).open(dir.path("a")).unwrap();
                while !stop.load(Ordering::SeqCst) {
                    writer.write_all(&[2]).unwrap();
                }
            });
            for _ in 0..20_000 {
                not += usize::from(!file.is_at_its_path());
            }
            stop.store(true, Ordering::SeqCst);
        });
        assert_eq!(not, 0, "written as it was looked at: still that file");
        replace(&dir.path("a"), &[3; 8]);
        assert!(!file.is_at_its_path(), "another");
    }

    /// The user's answer to #1187's review B2: on a drive that can't tell a closed file again (Linux's FAT and
    /// exFAT, network drives), a running torrent's file stays open past the cap, so another of its size and
    /// modified time put at its path, as a copy within FAT's 2 s tick is, is never written into: the write
    /// goes into the torrent's own, wherever it was moved.
    #[test]
    fn a_same_size_swap_within_the_tick_on_a_drive_that_cant_tell_a_file_again_is_never_written_into() {
        let (dir, pool, handles) = (Dir::new(), InUse::capped(1, Some(false)), Arc::default());
        let file = dir.file(&pool, &handles, "a", &[1; 8]);
        let _past_the_cap = dir.file(&pool, &handles, "b", &[2; 8]);
        let was = std::fs::metadata(dir.path("a")).unwrap().modified().unwrap();
        std::fs::rename(dir.path("a"), dir.path("moved")).unwrap();
        let copy = dir.path("copy");
        std::fs::write(&copy, [9; 8]).unwrap();
        std::fs::File::options().write(true).open(&copy).unwrap().set_modified(was).unwrap();
        std::fs::rename(&copy, dir.path("a")).unwrap();
        std::os::unix::fs::FileExt::write_all_at(&*file.open().unwrap(), &[3; 8], 0).unwrap();
        assert_eq!(std::fs::read(dir.path("a")).unwrap(), [9; 8], "the one put at its path, as it was");
        assert_eq!(std::fs::read(dir.path("moved")).unwrap(), [3; 8], "the torrent's own, written");
        assert_eq!(pool.open_on(dir.dev()), 2, "both kept, past the cap");
    }

    /// Let go of with its torrent, a file is opened for each use and closed after; waiting for the handles
    /// ends once the last use under way does.
    #[test]
    fn a_resting_file_is_opened_for_each_use_and_closed_after() {
        let (dir, pool, handles) = (Dir::new(), InUse::capped(4, Some(true)), Arc::<Handles>::default());
        let file = dir.file(&pool, &handles, "a", &[1; 8]);
        file.rest();
        assert_eq!((pool.open_on(dir.dev()), handles.held()), (0, 0), "let go of");
        let using = file.open().unwrap();
        assert_eq!((pool.open_on(dir.dev()), handles.held()), (0, 1), "the use's own");
        assert!(!handles.wait(Duration::from_millis(50)), "a use under way");
        drop(using);
        assert!(handles.wait(Duration::from_millis(50)));
        file.wake();
        let _ = file.open().unwrap();
        assert_eq!((pool.open_on(dir.dev()), handles.held()), (1, 1), "kept once it runs");
    }
}
