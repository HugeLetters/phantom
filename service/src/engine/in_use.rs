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
//!   file of that drive that nothing is using is closed, its key taken as it goes. Never another drive's:
//!   closing can hang on a drive that doesn't answer (#835), and only what's on that drive waits for it.
//! - **Let go of** ([`File::rest`]) as librqbit lets go of the torrent (a pause, the end of a check, taking it
//!   out) and before Phantom moves its files (a Move, Rename, Place, Delete, Move to Trash): nothing is kept
//!   open meanwhile, on any drive, and a read or a write under way keeps its own handle until it ends
//!   ([`Handles::wait`]). A resting file is opened for each use, and closed after, until the torrent runs
//!   again ([`File::wake`]).

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use super::notes::Identity;
use crate::platform::fs::{self, MetadataExt};
use crate::platform::{FileKey, Keys};

/// Every torrent's files in use, a pool per drive.
pub(super) struct InUse {
    /// How many of a drive's files stay open at most, but those in use.
    per_drive: usize,
    drives: Mutex<HashMap<u64, Arc<Drive>>>,
    /// How every drive tells its files apart, whatever its kind, for a test.
    #[cfg(test)]
    keys: Option<Keys>,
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
    /// With the system letting the service hold `limit` files open: an eighth of it a drive, so 8 drives
    /// at once (`drives::name`, #1135) leave half for everything else.
    pub fn with_limit(limit: u64) -> Self {
        let per_drive = usize::try_from(limit / 8).unwrap_or(usize::MAX).clamp(16, 256);
        Self {
            per_drive,
            drives: Mutex::default(),
            #[cfg(test)]
            keys: None,
        }
    }

    /// A pool of `per_drive` files a drive, every drive's file numbers lasting or not as `lasting` says (its
    /// kind's by default), for a test.
    #[cfg(test)]
    pub fn capped(per_drive: usize, lasting: Option<bool>) -> Self {
        Self { per_drive, drives: Mutex::default(), keys: lasting.map(Keys::lasting) }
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
            per_drive: self.per_drive,
            handles: handles.clone(),
            state: Mutex::new(State { handle: Some(handle), resting: false, key: Some(key) }),
            used: AtomicU64::new(tick()),
        });
        file.keep_open();
        Ok(file)
    }

    fn drive(&self, dev: u64, path: &Path) -> Arc<Drive> {
        let mut drives = self.drives.lock().unwrap_or_else(PoisonError::into_inner);
        drives
            .entry(dev)
            .or_insert_with(|| {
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
pub(super) struct Handles(Mutex<Vec<Weak<std::fs::File>>>, AtomicU64);

/// A use under way of a torrent's file, from before it's opened until it ends: [`Handles::wait`] waits for
/// it too.
pub(super) struct Use(Arc<Handles>);

impl Drop for Use {
    fn drop(&mut self) {
        self.0.1.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Handles {
    fn track(&self, handle: &Arc<std::fs::File>) {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if held.len() >= 64 {
            held.retain(|h| h.strong_count() > 0);
        }
        held.push(Arc::downgrade(handle));
    }

    /// A use of a file, begun now: counted until it's dropped.
    pub fn using(self: &Arc<Self>) -> Use {
        self.1.fetch_add(1, Ordering::SeqCst);
        Use(self.clone())
    }

    /// Waits until no handle is held and no use is under way, for at most `patience`: whether none is. On a drive's thread, never the
    /// actor's.
    pub fn wait(&self, patience: Duration) -> bool {
        let until = Instant::now() + patience;
        loop {
            {
                let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
                held.retain(|h| h.strong_count() > 0);
                if held.is_empty() && self.1.load(Ordering::SeqCst) == 0 {
                    return true;
                }
            }
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// How many are held now.
    #[cfg(test)]
    pub fn held(&self) -> usize {
        self.0.lock().unwrap().iter().filter(|h| h.strong_count() > 0).count()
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
    per_drive: usize,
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

    /// Whether it's what's at its path now, by its key: the same file, not a link to it.
    pub fn is_at_its_path(&self) -> bool {
        let Some(there) = fs::symlink_metadata(&self.path).ok().filter(|m| m.is_file()) else { return false };
        let handle = self.state().handle.clone();
        let key = match handle {
            Some(handle) => fs::opened(&handle).ok().map(|m| self.drive.keys.key(&m)),
            None => self.state().key,
        };
        key == Some(self.drive.keys.key(&there))
    }

    /// Closes the handle it has, its key taken first: a use under way keeps its own.
    pub fn let_go(&self) {
        let mut state = self.state();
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
        self.state().resting = true;
        self.let_go();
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
            let over = all.len().saturating_sub(self.per_drive);
            all.sort_by_key(|f| f.used.load(Ordering::Relaxed));
            all.into_iter().filter(|f| f.idle()).take(over).collect()
        };
        // Closed with the pool free.
        evicted.iter().for_each(|f| f.let_go_if_idle());
    }

    /// Whether nothing but the pool holds its handle now.
    fn idle(&self) -> bool {
        self.state.try_lock().is_ok_and(|s| s.handle.as_ref().is_some_and(|h| Arc::strong_count(h) == 1))
    }

    /// [`File::let_go`], unless something is using it now: a write under way would change its key after it's taken.
    fn let_go_if_idle(&self) {
        let Ok(mut state) = self.state.try_lock() else { return };
        if state.handle.as_ref().is_some_and(|h| Arc::strong_count(h) == 1) {
            let handle = state.handle.take().expect("just looked");
            state.key = self.key_of(&handle);
            drop(state);
            drop(handle);
        }
    }

    fn has_handle(&self) -> bool {
        self.state.try_lock().map_or(true, |s| s.handle.is_some())
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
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

    /// A drive whose file numbers don't last (Linux's FAT and exFAT) is capped the same, and a file is
    /// opened again only if its size and modified time are what they were as it was let go of: what a restart
    /// compares (rule 10). Its number may change meanwhile.
    #[test]
    fn a_drive_whose_numbers_dont_last_tells_a_file_by_its_size_and_time() {
        let (dir, pool, handles) = (Dir::new(), InUse::capped(2, Some(false)), Arc::default());
        let files: Vec<_> = (0..5).map(|n| dir.file(&pool, &handles, &n.to_string(), &[n as u8; 8])).collect();
        assert_eq!(pool.open_on(dir.dev()), 2, "the cap");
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
