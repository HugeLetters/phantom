//! The files in use (#1157, 3b): a torrent's file as its storage has it ([`File`]), which knows which file
//! it is, and opens it when it's used. Nothing else holds a torrent's file open.
//!
//! - **Opened again only if it's that file.** [`File::open`] hands out the handle it has, or opens the path
//!   again and asks the opened file who it is (drive, inode, and the time it was made: [`Identity`]) before
//!   anything reads or writes through it. Nothing can swap it between that look and the write, which goes
//!   through the same handle. Another file there, or none, is [`not_it`]: a write goes aside
//!   (`parts.rs`), a read finds nothing, and the size checks find what happened (rules 1, 3).
//! - **A drive that can't tell a file again keeps it open** while it's in use: one whose inodes may go to
//!   another file once it's closed, or whose files have no time they were made ([`lasting`]). FAT, exFAT,
//!   network drives and anything unknown. Let go of anyway (a pause, a Move), such a file is opened
//!   again only if its size and modified time are also what they were as it was let go of: what a
//!   restart compares (rule 10). Else it's another, and the check is due again.
//! - **A capped pool per drive** ([`InUse`]): past the cap, the least recently used file of that drive
//!   that may be let go of is closed. Never another drive's: closing can hang on a drive that doesn't
//!   answer (#835), and only what's on that drive waits for it.
//! - **Let go of** ([`File::rest`]) as librqbit lets go of the torrent (a pause, the end of a check,
//!   taking it out) and before Phantom moves its files (a Move, Rename, Place, Delete, Move to Trash):
//!   nothing is kept open meanwhile, on any drive, and a read or a write under way keeps its own handle
//!   until it ends ([`Handles::wait`]). A resting file is opened for each use, and closed after, until
//!   the torrent runs again ([`File::wake`]).

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant, SystemTime};

use super::notes::Identity;
use crate::platform::fs::{self, MetadataExt};

/// Every torrent's files in use, a pool per drive.
pub(super) struct InUse {
    /// How many of a drive's files that may be let go of stay open at most.
    per_drive: usize,
    drives: Mutex<HashMap<u64, Arc<Drive>>>,
    /// Whether every drive tells a file again, whatever its kind, for a test.
    #[cfg(test)]
    lasting: Option<bool>,
}

/// A drive's files in use.
struct Drive {
    /// Whether it tells a file again by its identity once it's been closed ([`lasting`]).
    lasting: bool,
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
            lasting: None,
        }
    }

    /// A pool of `per_drive` files a drive, every drive telling a file again by its identity or not as
    /// `lasting` says (its kind's by default), for a test.
    #[cfg(test)]
    pub fn capped(per_drive: usize, lasting: Option<bool>) -> Self {
        Self { per_drive, drives: Mutex::default(), lasting }
    }

    /// The torrent's file at `path`, open as `handle` (for writing too if `writes`), its handles counted in
    /// `handles`. One that's to be written has its first byte by now (`storage::lasting`).
    pub fn file(&self, path: &Path, handle: std::fs::File, writes: bool, handles: &Arc<Handles>) -> io::Result<Arc<File>> {
        let is = Identity::of(&fs::opened(&handle)?);
        let drive = self.drive(is.dev, path);
        let handle = Arc::new(handle);
        handles.track(&handle);
        let file = Arc::new_cyclic(|me| File {
            me: me.clone(),
            path: path.to_owned(),
            is,
            writes,
            lasting: drive.lasting && is.birth.is_some(),
            drive: drive.clone(),
            per_drive: self.per_drive,
            handles: handles.clone(),
            state: Mutex::new(State { handle: Some(handle), resting: false, left: Left::Open }),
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
                let lasting = lasting(crate::platform::fs_kind(path).as_deref());
                #[cfg(test)]
                let lasting = self.lasting.unwrap_or(lasting);
                Arc::new(Drive { lasting, open: Mutex::default() })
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

/// Whether a file system of kind `kind` (`platform::fs_kind`) gives a file's inode to no other while
/// the time it was made tells them apart: so a file closed and opened again is known to be the same by
/// its identity alone. Not FAT nor exFAT (Linux makes up their inodes as it loads them), nor network or
/// unknown ones.
fn lasting(kind: Option<&str>) -> bool {
    matches!(kind, Some("apfs" | "hfs" | "ext4" | "btrfs" | "xfs" | "tmpfs"))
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
    /// May be let go of while it's in use: its drive tells it again by its identity alone.
    lasting: bool,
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
    left: Left,
}

/// What a file of a drive that can't tell it again was like as it was let go of.
#[derive(Clone, Copy, PartialEq)]
enum Left {
    /// Never let go of.
    Open,
    /// Its size and modified time.
    As(u64, Option<SystemTime>),
    /// Not known: it's never taken for itself again.
    Unknown,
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
        let left = {
            let state = self.state();
            if let Some(handle) = &state.handle {
                return Ok(handle.clone());
            }
            state.left
        };
        // Opened with nothing locked: a drive that doesn't answer holds up this use alone.
        let handle = Arc::new(self.again(left)?);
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

    /// Its path opened again, if that's this file: [`NotIt`] if another is there (or this one changed
    /// since it was let go of, on a drive that can't tell it again), not found if none.
    fn again(&self, left: Left) -> io::Result<std::fs::File> {
        #[cfg(test)]
        OPENS.fetch_add(1, Ordering::Relaxed);
        let handle = fs::open_again(&self.path, self.writes)?;
        let meta = fs::opened(&handle)?;
        let it = meta.is_file() && meta.dev() == self.is.dev && Identity::of(&meta).is(&self.is);
        let as_left = match left {
            Left::Open => self.lasting,
            Left::As(len, modified) => self.lasting || (meta.len() == len && meta.modified().ok() == modified),
            Left::Unknown => self.lasting,
        };
        if !it || !as_left {
            return Err(io::Error::other(NotIt));
        }
        Ok(handle)
    }

    /// Which file it is. Asks no disk.
    pub fn is(&self) -> Identity {
        self.is
    }

    /// Whether it's what's at its path now: the same file, not a link to it.
    pub fn is_at_its_path(&self) -> bool {
        let there = fs::symlink_metadata(&self.path).ok().filter(|m| m.is_file());
        there.map(|m| Identity::of(&m)).is_some_and(|at| at.dev == self.is.dev && at.is(&self.is))
    }

    /// Closes the handle it has: a use under way keeps its own. A file of a drive that can't tell it again
    /// keeps what it was like (`fstat`, so on its drive's thread).
    pub fn let_go(&self) {
        let mut state = self.state();
        let Some(handle) = state.handle.take() else { return };
        if !self.lasting {
            state.left = fs::opened(&handle).map_or(Left::Unknown, |m| Left::As(m.len(), m.modified().ok()));
        }
        drop(state);
        drop(handle);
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

    /// Counted in its drive's pool: past the cap, the least recently used that may be let go of is.
    fn keep_open(&self) {
        let mut evicted = Vec::new();
        {
            let mut open = self.drive.open.lock().unwrap_or_else(PoisonError::into_inner);
            open.retain(|f| f.upgrade().is_some_and(|f| f.has_handle()) && !f.ptr_eq(&self.me));
            open.push(self.me.clone());
            let mut lasting: Vec<Arc<File>> = open.iter().filter_map(Weak::upgrade).filter(|f| f.lasting).collect();
            let over = lasting.len().saturating_sub(self.per_drive);
            lasting.sort_by_key(|f| f.used.load(Ordering::Relaxed));
            evicted.extend(lasting.into_iter().take(over));
        }
        // Closed with the pool free.
        for file in evicted {
            if let Ok(mut state) = file.state.try_lock() {
                let handle = state.handle.take();
                drop(state);
                drop(handle);
            }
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
        replace(&dir.path("a"), &[2; 8]);
        let e = file.open().unwrap_err();
        assert!(not_it(&e) && e.kind() != io::ErrorKind::NotFound, "another: {e}");
        assert!(!file.is_at_its_path());
        std::fs::remove_file(dir.path("a")).unwrap();
        assert_eq!(file.open().unwrap_err().kind(), io::ErrorKind::NotFound, "none");
        assert_eq!(std::fs::metadata(dir.path("a")).ok().map(|m| m.len()), None, "nothing made");
    }

    /// A drive that can't tell a file again by its identity keeps those in use open, past the cap; let go
    /// of, one is opened again only if its size and modified time are also what they were: what a restart
    /// compares (rule 10).
    #[test]
    fn a_drive_that_cannot_tell_a_file_again_keeps_it_and_compares_size_and_time() {
        let (dir, pool, handles) = (Dir::new(), InUse::capped(2, Some(false)), Arc::default());
        let files: Vec<_> = (0..5).map(|n| dir.file(&pool, &handles, &n.to_string(), &[n as u8; 8])).collect();
        assert_eq!(pool.open_on(dir.dev()), 5, "none closed while it's in use");
        files[0].let_go();
        assert_eq!(read(&files[0]).unwrap(), [0; 8], "as it was left");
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
