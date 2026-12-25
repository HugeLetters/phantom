//! Spotting a torrent's files deleted outside Phantom. librqbit opens each file once and keeps it
//! open, so it never notices one deleted, renamed or replaced: it goes on writing into the deleted
//! file and reports it complete. So the engine size-checks them itself, by name and size:
//!
//! - A size check reports a [`Disk`]: the files a torrent is getting (only those whose priority
//!   is Normal) and what's at each one's path; the machine (`machine/`) decides what it means.
//!   [`Found::is_missing`] says a file isn't on disk as it must be: nothing is at its path, or
//!   something other than a file is (a symbolic link too, even to one: Phantom's storage never
//!   follows it, #267). [`Found::doesnt_match`] says a file is there that can't be the torrent's as
//!   it was, its size one it can't have: larger than its full size, or smaller than the bytes
//!   librqbit has of it (pieces are written in place, so a file is at least as long as the end of
//!   the last piece it has; after a check librqbit sets each Normal file to its full size). Its files
//!   don't match (#903). A file replaced by another of a size that fits isn't caught: that's what
//!   Check is for.
//! - A missing file is remembered as [`Gone`]: what librqbit had of it. Once a file of a size it
//!   can have is at its path, a check reads it, and the gate judges whether it's the torrent's
//!   (`lifecycle::gate::judged`).
//! - [`Watcher`] watches each torrent's destination one level deep, where its own folder or its
//!   one file goes or is renamed, and its own folder recursively, where its files are; nothing
//!   else under a destination (#614, [`to_watch`]). It reports the paths removed or renamed there
//!   (and some more, see [`goes`]), so the actor size-checks at once. A torrent's own folder made
//!   or replaced after it was watched is watched again as it appears. It starts watching a folder on its own thread,
//!   never the actor's: starting reads the folder, and a read can wait in the kernel without end
//!   (on macOS, a folder under a privacy prompt waits until someone answers it). It reads nothing
//!   inside the folder: it takes notify's raw events, with no cache of file ids (which walks the
//!   whole tree to pair the two halves of a rename), as only the paths matter here. A thread of
//!   its own sleeps until an event comes, then [`DEBOUNCE`] after the first of a batch reports
//!   them all: nothing wakes while no event is pending (#930).
//!   The actor also size-checks every torrent every few seconds, for what the watcher misses (a file
//!   cut short, or a destination that couldn't be watched).
//! - At start each torrent's files are size-checked from its record before it's added to librqbit,
//!   because an add creates a missing file again, empty: one missing isn't added.
//! - A [`Destination`] is parsed once where a client names it: an absolute path to a folder that
//!   can be reached then. Code past that never checks it again.
//! - Before its files, a torrent's destination: [`unavailable`] says why it can't be reached (a
//!   drive not connected, a folder gone, no permission). Its files are then not missing, just out of reach.
//!   [`Factory`] keeps librqbit off the files of a torrent whose destination is unavailable, even one
//!   that goes while its storage opens them (it makes none, #374). It also keeps librqbit off a torrent's files
//!   once its Delete begins, through the storage librqbit already has too: a file in the Trash
//!   stays as it went, so Undo can tell it's the one.

use std::any::TypeId;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use anyhow::{Result, bail};
use librqbit::storage::filesystem::FilesystemStorageFactory;
use librqbit::storage::{BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage};
use librqbit::{ManagedTorrentShared, TorrentMetadata};
use notify::{Event, EventKind, event::ModifyKind};
use proto::{AbsolutePath, Unavailable};
use tracing::warn;

/// How long the watcher gathers events, from the first of a batch, before reporting them.
const DEBOUNCE: Duration = Duration::from_millis(250);

pub use lifecycle::disk::{Disk, Expected, Found, Stamp};

use super::found::FoundFiles;
use super::notes::{self, Identity, Note};
#[cfg(test)]
pub use super::storage::At;
use super::storage::{Layout, Storage};
use crate::platform::fs::{self, MetadataExt};
use crate::platform::{self, Drive, Listener};

/// Size-checks `files` now: each, and what's at its path, and what its note in `notes` says of it
/// (#374); `shared`, each one's bytes in pieces it shares with other files, by index; `aside`, how many bytes of one
/// are kept aside.
///
/// A file whose grant stopped midway is short, and what's downloaded of it since is kept aside, not in it: of one
/// as Phantom left it ([`notes::as_left`]), those bytes needn't be in the file. Of any other they count, so one a
/// person cut or replaced doesn't match (#903).
pub fn disk_of(files: &[Expected], notes: &BTreeMap<usize, Note>, shared: &[u64], aside: impl Fn(usize) -> u64) -> Disk {
    let found = |f: &Expected| {
        let note = notes.get(&f.index);
        let mut found = Found { shared: shared.get(f.index).copied().unwrap_or(0), ..found(f, note) };
        if found.at.is_some_and(|at| at.len < f.progress_bytes && notes::as_left(note, found.noted, &at)) {
            found.file.progress_bytes = f.progress_bytes.saturating_sub(aside(f.index));
        }
        found
    };
    Disk { files: files.iter().map(|f| (f.index, found(f))).collect(), as_kept: false, pieces: false }
}

/// What's at `file`'s path: the file there, its names, or something else, and what `note` says of it.
fn found(file: &Expected, note: Option<&Note>) -> Found {
    super::drives::wait_if_silenced(&file.path);
    let meta = fs::symlink_metadata(&file.path).ok();
    let there = meta.as_ref().filter(|m| m.is_file());
    let at = there.map(|m| Stamp { inode: m.ino(), len: m.len(), modified: m.modified().ok() });
    let noted = notes::noted(note, there.map(Identity::of).as_ref());
    let links = meta.as_ref().map_or(1, |m| m.nlink());
    Found { file: file.clone(), at, links, taken: meta.is_some_and(|m| !m.is_file()), noted, shared: 0, changed: false }
}

/// What `check` finds of the files, if the destination is still reachable after it: one that goes
/// while its files are size-checked makes every one seem missing, so what was found isn't taken for
/// the files then (#366). Gone and back within one size check isn't told; the next recovers.
pub fn seen(destination: &AbsolutePath, check: impl FnOnce() -> Disk) -> Result<Disk, Unavailable> {
    let disk = check();
    match unavailable(destination) {
        Some(reason) => Err(reason),
        None => Ok(disk),
    }
}

/// The regular file at `path`, if there is one: a symbolic link there, even to one, isn't (#267).
pub fn stamp(path: &Path) -> Option<Stamp> {
    super::drives::wait_if_silenced(path);
    let m = fs::symlink_metadata(path).ok().filter(|m| m.is_file())?;
    Some(Stamp { inode: m.ino(), len: m.len(), modified: m.modified().ok() })
}

/// How long after a write to a file set Off a read of it doesn't vouch for it (rule 6): git's "racy clean"
/// for a read. A write's time is set before its bytes are all in (the trace of #961 saw 6 ms between
/// the two on a loaded runner), and a later write in the same tick leaves the time as it was, so a
/// read that starts within this of the file's time, plus its file system's [`tick`], may have seen the
/// file half written, and it's read again at the next pass. Half a second is 80 times the lag seen, and
/// costs a file edited a moment ago one more read.
pub const WRITE_LAG: Duration = Duration::from_millis(500);

/// A folder torrents can go into: reachable when it was parsed (the protocol already makes it
/// absolute). Only [`Destination::parse`] makes one, so nothing that takes it checks again; its
/// destination going away later is what the actor watches for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destination(AbsolutePath);

impl Destination {
    /// Never creates the folder.
    pub fn parse(path: AbsolutePath) -> Result<Self, Unavailable> {
        match unavailable(&path) {
            Some(reason) => Err(reason),
            None => Ok(Self(path)),
        }
    }

    pub fn into_path(self) -> AbsolutePath {
        self.0
    }
}

/// Why a torrent's destination can't be reached, or `None` if it can: a drive that isn't
/// connected, a folder that's gone, or one Phantom may not open. Only reads: never creates
/// anything, so a drive that isn't connected never gets a folder of its name on the internal disk.
/// One whose drive doesn't answer ([`drives`](super::drives)) can't be opened: nothing is written to it or
/// started on it.
pub fn unavailable(destination: &AbsolutePath) -> Option<Unavailable> {
    sight(destination).unwrap_or_else(|_| Some(Unavailable::CantOpen { path: destination.to_owned() }))
}

/// The cheapest question to a destination's drive: one `stat` of the folder, its answer thrown
/// away. Asked on the drive's own thread ([`drives::ask`](super::drives::ask)), it finds a drive that
/// has stopped answering without opening anything.
pub fn feel(destination: &AbsolutePath) {
    super::drives::wait_if_silenced(destination);
    let _ = std::fs::metadata(destination);
}

/// [`unavailable`], or that its drive is [`Silent`](super::drives::Silent): asked on the drive's own
/// thread, waited for only so long.
pub fn sight(destination: &AbsolutePath) -> Result<Option<Unavailable>, super::drives::Silent> {
    let at = destination.to_owned();
    super::drives::ask(destination, move || reachable(&at))
}

/// [`sight`], waited for only [`Patience::glance`](super::drives::Patience::glance): what the start asks, which never waits
/// for a drive.
pub fn glance(destination: &AbsolutePath) -> Result<Option<Unavailable>, super::drives::Silent> {
    let at = destination.to_owned();
    super::drives::glance(destination, move || reachable(&at))
}

/// [`unavailable`], asked of the drive itself, however long it takes.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "io::ErrorKind is non-exhaustive, with dozens of kinds; every one but those named means the folder can't be opened"
)]
pub fn reachable(destination: &AbsolutePath) -> Option<Unavailable> {
    if let Some(Drive { name, .. }) = platform::drive(destination).filter(|drive| !drive.connected) {
        return Some(Unavailable::DriveNotConnected { name });
    }
    let path = destination.to_owned();
    super::drives::wait_if_silenced(destination);
    match std::fs::read_dir(destination) {
        Ok(_) => None,
        Err(e) => Some(match e.kind() {
            std::io::ErrorKind::NotFound => Unavailable::FolderMissing { path },
            std::io::ErrorKind::PermissionDenied => Unavailable::NoPermission { path },
            std::io::ErrorKind::NotADirectory => Unavailable::NotAFolder { path },
            _ => Unavailable::CantOpen { path },
        }),
    }
}

/// The storage factory librqbit gets: it makes Phantom's storage ([`Files`]), each add's
/// ([`Factory::for_add`]), which knows the torrent's destination, its folder and its priorities:
/// those set Off aren't made (#67, #158).
/// A torrent whose destination can't be reached when librqbit creates its storage gets storage that
/// touches nothing on disk: for a drive that isn't connected a file made would be a folder of its
/// name on the internal disk. Reading and writing fail, so a torrent added that way has nothing
/// until it's checked again, once its destination is back. The destination can still go while the
/// storage opens the files ([`init_in`]): the storage then touches nothing either.
#[derive(Clone)]
pub struct Factory {
    /// Whether each torrent's storage touches nothing, wherever its destination: one a Delete is
    /// trashing, or left partly in the Trash. Shared with the storage librqbit has already.
    untouched: Arc<Mutex<HashMap<String, Untouched>>>,
    init_in: InitIn,
    /// The files in the Trash, which every storage of Phantom's own reads where they went and keeps
    /// librqbit off (`storage.rs`).
    storage: Storage,
    /// How an add says where its files go, and waits for an undo putting files back there to be
    /// over: through the actor, which has none until it hands the factory to an add task
    /// ([`Factory::claiming`]).
    claims: Option<super::places::Claims>,
    /// The one torrent's destination and layout, for its add.
    layout: Option<(AbsolutePath, Layout)>,
    /// Its files, opened before librqbit is given the torrent, until its storage takes them.
    found: Arc<Mutex<Option<FoundFiles>>>,
    /// How many storages it made that aren't Phantom's own (`Files`), for a test.
    #[cfg(test)]
    librqbits_own: Arc<std::sync::atomic::AtomicUsize>,
}

/// Where a test holds librqbit's storage ([`Factory::with_gate`]): a check's reads, say, wait here
/// while the gate is held, so the check stays under way (Checking) until the test opens it.
#[cfg(test)]
#[derive(Default)]
pub struct Gate {
    held: Mutex<bool>,
    opened: std::sync::Condvar,
    /// How many wait there now.
    waiting: std::sync::atomic::AtomicUsize,
}

#[cfg(test)]
impl Gate {
    pub fn hold(&self, held: bool) {
        *self.held.lock().unwrap() = held;
        self.opened.notify_all();
    }

    pub fn is_held(&self) -> bool {
        *self.held.lock().unwrap()
    }

    /// Whether something waits there now.
    pub fn waiting(&self) -> bool {
        self.waiting.load(std::sync::atomic::Ordering::SeqCst) > 0
    }

    /// Returns once the gate is open.
    pub fn wait(&self) {
        let held = self.held.lock().unwrap();
        self.waiting.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        drop(self.opened.wait_while(held, |held| *held).unwrap());
        self.waiting.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// [`init_in`], or a test's hold on it.
pub type InitIn = Arc<dyn Fn(&Path, &mut dyn FnMut() -> Result<()>) -> Result<bool> + Send + Sync>;

impl Default for Factory {
    fn default() -> Self {
        Self::new(Arc::new(|destination, init| init_in(destination, init)))
    }
}

impl Factory {
    /// With librqbit creating the files through `init_in`.
    pub fn new(init_in: InitIn) -> Self {
        Self {
            untouched: Arc::default(),
            init_in,
            storage: Storage::default(),
            claims: None,
            layout: None,
            found: Arc::default(),
            #[cfg(test)]
            librqbits_own: Arc::default(),
        }
    }

    /// How many storages it made that aren't Phantom's own: librqbit's, which knows nothing of a
    /// file moved from its path.
    #[cfg(test)]
    pub fn librqbits_own(&self) -> usize {
        self.librqbits_own.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// With librqbit's storage waiting at `gate` while it's held, at `at`: every read of a file (a
    /// check reads piece by piece), every change (a write, a length set, a removal), or every length
    /// set on a file found in place. Gates add up.
    /// Running `hook` wherever librqbit's storage can be held ([`At`]), after the gates before it.
    #[cfg(test)]
    pub fn with_hook(self, hook: super::storage::Hook) -> Self {
        let before = self.storage.hook();
        let both: super::storage::Hook = Arc::new(move |now| {
            if let Some(before) = &before {
                before(now);
            }
            hook(now);
        });
        Self { storage: self.storage.clone().with_hook(both), ..self }
    }

    /// Counting into `reads` every read librqbit makes of a torrent's files (a check reads piece by
    /// piece; a start that trusts its saved pieces, a few of them).
    #[cfg(test)]
    pub fn counting_reads(self, reads: Arc<std::sync::atomic::AtomicUsize>) -> Self {
        self.with_hook(Arc::new(move |now| {
            if now == At::Read {
                reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }))
    }

    /// With every torrent's files in use in `pool`.
    #[cfg(test)]
    pub fn with_files_in_use(self, pool: super::in_use::InUse) -> Self {
        Self { storage: self.storage.with_files_in_use(pool), ..self }
    }

    #[cfg(test)]
    pub fn with_gate(self, at: At, gate: Arc<Gate>) -> Self {
        let before = self.storage.hook();
        let hook: super::storage::Hook = Arc::new(move |now| {
            if let Some(before) = &before {
                before(now);
            }
            if now == at {
                gate.wait();
            }
        });
        Self { storage: self.storage.clone().with_hook(hook), ..self }
    }

    /// With every read of a check in full waiting at `gate` while it's held: one of a torrent
    /// librqbit has saved no pieces of in `session` (it drops them before such a check). A sampling
    /// of what it saved, as it's added back with it, never waits.
    #[cfg(test)]
    pub fn holding_full_checks(self, gate: Arc<Gate>, session: PathBuf) -> Self {
        let reads_of: super::storage::ReadsOf = Arc::new(move |hash| {
            if !super::bitv::path(&session, hash).exists() {
                gate.wait();
            }
        });
        Self { storage: self.storage.clone().with_reads_of(reads_of), ..self }
    }

    /// With every read librqbit's storage makes, a sampling of what it saved too, waiting at `gate`
    /// while it's held.
    #[cfg(test)]
    pub fn holding_reads(self, gate: Arc<Gate>) -> Self {
        self.holding_reads_of(Arc::new(move |_| gate.wait()))
    }

    /// With every read librqbit's storage makes held at `reads_of`, given its torrent's info hash.
    #[cfg(test)]
    pub fn holding_reads_of(self, reads_of: super::storage::ReadsOf) -> Self {
        Self { storage: self.storage.clone().with_reads_of(reads_of), ..self }
    }

    /// Keeping what librqbit writes into a file in the Trash in `dir`.
    pub fn keeping_parts_in(self, dir: PathBuf) -> Self {
        Self { storage: self.storage.clone().keeping_parts_in(dir), ..self }
    }

    /// This factory, for an add task, claiming through the actor ([`super::places::Claims`]).
    pub(super) fn claiming(self, claims: super::places::Claims) -> Self {
        Self { claims: Some(claims), ..self }
    }

    /// Says where torrent `id`, being added, has its `files`, and returns once no undo is putting
    /// anything back there. With no actor to ask, nothing is.
    pub async fn claim(&self, id: proto::TorrentId, files: Vec<PathBuf>) -> Result<()> {
        match &self.claims {
            Some(claims) => claims.claim(id, files).await,
            None => Ok(()),
        }
    }

    /// The gate's state: every torrent's open files ([`Storage`]).
    pub fn storage(&self) -> &Storage {
        &self.storage
    }

    /// For one add of a torrent into `destination`, its files in librqbit's output `folder`; each file at its path in `paths`, by index
    /// ([`Record::paths`](super::store::Record::paths): renamed, placed or stubbed), those `stubbed` at their
    /// stubs (rule 6). `found`: all of them opened already, so librqbit, whose whole session is locked as it makes
    /// the storage, waits for no disk (#1407).
    pub(super) fn for_add(
        &self,
        destination: AbsolutePath,
        folder: PathBuf,
        paths: Vec<PathBuf>,
        stubbed: BTreeSet<usize>,
        found: FoundFiles,
    ) -> Self {
        let layout = Some((destination, Layout::new(folder).at_paths(paths, stubbed)));
        Self { layout, found: Arc::new(Mutex::new(Some(found))), ..self.clone() }
    }

    /// The files of torrent `info_hash` (`info`) in `destination`, each to be found at its path in `paths`.
    pub(super) fn found(&self, info_hash: &str, destination: &AbsolutePath, info: &super::store::Info, paths: Vec<PathBuf>) -> FoundFiles {
        let paths = info.files.iter().zip(paths).map(|(file, path)| (!file.padding).then_some(path)).collect();
        FoundFiles::new(self.storage.torrent(info_hash).slots.clone(), self.init_in.clone(), destination.clone(), paths)
    }

    /// Whether librqbit's storage for the torrent touches nothing (`true`) or its files. The
    /// storage it has already too: kept untouched, what it's doing to them ends first, so nothing
    /// touches them once this returns (#186). That waits for a disk write, which a stalled drive
    /// can make last: never on the actor while librqbit may be writing. Touched again, nothing
    /// waits. librqbit sets a file's length as its check ends, through the file it opened, which
    /// moves the file's modification time: a file already in the Trash would no longer be the one
    /// that went, and Undo would refuse it. That length isn't set again once it's touched again:
    /// the file stays short until written or checked, which a write extends.
    pub fn keep_untouched(&self, info_hash: &str, untouched: bool) {
        let flag = self.untouched_of(info_hash);
        flag.on.store(untouched, std::sync::atomic::Ordering::SeqCst);
        if untouched {
            #[cfg(test)]
            flag.keeping.store(true, std::sync::atomic::Ordering::SeqCst);
            drop(flag.touches.write().unwrap_or_else(std::sync::PoisonError::into_inner));
            #[cfg(test)]
            flag.keeping.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// Whether something waits for a change to torrent `info_hash`'s files to end, to act on them.
    #[cfg(test)]
    pub fn waits(&self, info_hash: &str) -> bool {
        self.storage.waiting(info_hash) > 0 || self.untouched_of(info_hash).keeping.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The torrent's flag, made once: every storage of it shares it.
    fn untouched_of(&self, info_hash: &str) -> Untouched {
        self.untouched.lock().unwrap().entry(info_hash.to_owned()).or_default().clone()
    }
}

impl StorageFactory for Factory {
    type Storage = Box<dyn TorrentStorage>;

    fn create(&self, shared: &ManagedTorrentShared, metadata: &TorrentMetadata) -> Result<Self::Storage> {
        let hash = shared.info_hash.as_string();
        let untouched = self.untouched_of(&hash);
        if untouched.is_on() {
            return Ok(Box::new(UnavailableStorage));
        }
        let storage = self.create_touching(&hash, shared, metadata)?;
        Ok(Box::new(Untouchable { storage, untouched }))
    }

    // librqbit only saves torrents stored in files; these are, or will be once back.
    fn is_type_id(&self, type_id: TypeId) -> bool {
        type_id == TypeId::of::<FilesystemStorageFactory>()
    }

    fn clone_box(&self) -> BoxStorageFactory {
        self.clone().boxed()
    }
}

impl Factory {
    /// The storage of torrent `hash` while it may touch its files.
    fn create_touching(&self, hash: &str, shared: &ManagedTorrentShared, metadata: &TorrentMetadata) -> Result<Box<dyn TorrentStorage>> {
        let Some((destination, layout)) = self.layout.clone() else {
            // librqbit's own, for an add that isn't Phantom's: there's none.
            #[cfg(test)]
            self.librqbits_own.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            return Ok(Box::new(FilesystemStorageFactory::default().create(shared, metadata)?));
        };
        if let Some(found) = self.found.lock().unwrap().take() {
            return Ok(match found.files() {
                Some(found) => Box::new(self.storage.files(hash, layout, destination.to_path_buf()).with_found(found)),
                None => Box::new(UnavailableStorage),
            });
        }
        // Made again by librqbit, for a torrent it has.
        if unavailable(&destination).is_some() {
            return Ok(Box::new(UnavailableStorage));
        }
        let files = Box::new(self.storage.files(hash, layout, destination.to_path_buf()));
        Ok(Box::new(Reached { destination: destination.to_path_buf(), storage: files, init_in: self.init_in.clone() }))
    }
}

/// Whether a torrent's storage touches nothing on disk now ([`Factory::keep_untouched`]).
type Untouched = Arc<UntouchedFlag>;

#[derive(Default)]
struct UntouchedFlag {
    on: std::sync::atomic::AtomicBool,
    /// Held to read by each change to a file while it's made, to write once `on` is set: so that
    /// waits for the change under way.
    touches: RwLock<()>,
    /// A [`Factory::keep_untouched`] waits for the change under way, for tests to wait on.
    #[cfg(test)]
    keeping: std::sync::atomic::AtomicBool,
}

impl UntouchedFlag {
    fn is_on(&self) -> bool {
        self.on.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// A torrent's storage, which does nothing to its files from the moment it's kept untouched:
/// one librqbit already has when a Delete begins. Reads go on: they change nothing of a file.
struct Untouchable {
    storage: Box<dyn TorrentStorage>,
    untouched: Untouched,
}

impl Untouchable {
    /// Does `touch` unless the torrent is kept untouched, which waits meanwhile.
    fn touching<T>(&self, touch: impl FnOnce() -> Result<T>) -> Result<T> {
        let _touching = self.untouched.touches.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.untouched.is_on() {
            bail!("its files are being deleted, or partly in the Trash");
        }
        touch()
    }

    /// `init`s the storage, which creates its files, unless it was kept untouched since it was
    /// made: then it touches nothing, as if it had been made then.
    fn init_with(&mut self, init: impl FnOnce(&mut dyn TorrentStorage) -> Result<()>) -> Result<()> {
        let untouched = self.untouched.clone();
        let _touching = untouched.touches.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        if untouched.is_on() {
            self.storage = Box::new(UnavailableStorage);
            return Ok(());
        }
        init(&mut *self.storage)
    }
}

impl TorrentStorage for Untouchable {
    fn init(&mut self, shared: &ManagedTorrentShared, metadata: &TorrentMetadata) -> Result<()> {
        self.init_with(|storage| storage.init(shared, metadata))
    }

    fn pread_exact(&self, file: usize, offset: u64, buf: &mut [u8]) -> Result<()> {
        self.storage.pread_exact(file, offset, buf)
    }

    fn pwrite_all(&self, file: usize, offset: u64, buf: &[u8]) -> Result<()> {
        self.touching(|| self.storage.pwrite_all(file, offset, buf))
    }

    fn pwrite_all_vectored(&self, file: usize, offset: u64, bufs: [std::io::IoSlice<'_>; 2]) -> Result<usize> {
        self.touching(|| self.storage.pwrite_all_vectored(file, offset, bufs))
    }

    fn remove_file(&self, file: usize, path: &Path) -> Result<()> {
        self.touching(|| self.storage.remove_file(file, path))
    }

    fn remove_directory_if_empty(&self, path: &Path) -> Result<()> {
        self.touching(|| self.storage.remove_directory_if_empty(path))
    }

    fn ensure_file_length(&self, file: usize, len: u64) -> Result<()> {
        self.touching(|| self.storage.ensure_file_length(file, len))
    }

    fn take(&self) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(Untouchable { storage: self.storage.take()?, untouched: self.untouched.clone() }))
    }
}

/// librqbit's file storage for a torrent whose destination was there when its storage was created,
/// until it turns out to have gone before librqbit created the files.
struct Reached {
    destination: PathBuf,
    storage: Box<dyn TorrentStorage>,
    init_in: InitIn,
}

impl TorrentStorage for Reached {
    fn init(&mut self, shared: &ManagedTorrentShared, metadata: &TorrentMetadata) -> Result<()> {
        let storage = &mut self.storage;
        if !(self.init_in)(&self.destination, &mut || storage.init(shared, metadata))? {
            self.storage = Box::new(UnavailableStorage);
        }
        Ok(())
    }

    fn pread_exact(&self, file: usize, offset: u64, buf: &mut [u8]) -> Result<()> {
        self.storage.pread_exact(file, offset, buf)
    }

    fn pwrite_all(&self, file: usize, offset: u64, buf: &[u8]) -> Result<()> {
        self.storage.pwrite_all(file, offset, buf)
    }

    fn pwrite_all_vectored(&self, file: usize, offset: u64, bufs: [std::io::IoSlice<'_>; 2]) -> Result<usize> {
        self.storage.pwrite_all_vectored(file, offset, bufs)
    }

    fn remove_file(&self, file: usize, path: &Path) -> Result<()> {
        self.storage.remove_file(file, path)
    }

    fn remove_directory_if_empty(&self, path: &Path) -> Result<()> {
        self.storage.remove_directory_if_empty(path)
    }

    fn ensure_file_length(&self, file: usize, len: u64) -> Result<()> {
        self.storage.ensure_file_length(file, len)
    }

    fn take(&self) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(Reached { destination: self.destination.clone(), storage: self.storage.take()?, init_in: self.init_in.clone() }))
    }
}

/// Runs the storage's `init`, which opens the torrent's files under `destination` (and makes
/// nothing, #374). If the destination isn't the folder it was just before ([`made_again`]), it went
/// meanwhile: the files opened aren't in it, and the storage touches nothing. Whether the files are
/// in the destination.
pub fn init_in(destination: &Path, init: &mut dyn FnMut() -> Result<()>) -> Result<bool> {
    let Some(before) = folder(destination) else { return Ok(false) };
    let made = init();
    if made_again(before, folder(destination), || platform::drive(destination).is_some_and(|drive| drive.connected)) {
        return Ok(false);
    }
    made.map(|()| true)
}

/// A folder, by its device and inode.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Folder {
    dev: u64,
    ino: u64,
}

/// Which folder is at `path`, if one is.
pub(super) fn folder(path: &Path) -> Option<Folder> {
    fs::metadata(path).ok().filter(|m| m.is_dir()).map(|m| Folder { dev: m.dev(), ino: m.ino() })
}

/// Whether the folder at a destination's path after librqbit's `init` was made by it, by the one
/// there `before`: another on the same device is one made again where the destination was. On
/// another device it's the drive mounted again, if it's `mounted`; if not, a folder of the internal
/// disk made in the drive's place.
fn made_again(before: Folder, after: Option<Folder>, mounted: impl FnOnce() -> bool) -> bool {
    match after {
        Some(after) if after == before => false,
        Some(after) if after.dev != before.dev => !mounted(),
        _ => true,
    }
}

/// The storage of a torrent whose destination is unavailable.
struct UnavailableStorage;

impl TorrentStorage for UnavailableStorage {
    fn init(&mut self, _: &ManagedTorrentShared, _: &TorrentMetadata) -> Result<()> {
        Ok(())
    }

    fn pread_exact(&self, _: usize, _: u64, _: &mut [u8]) -> Result<()> {
        bail!("its destination is unavailable")
    }

    fn pwrite_all(&self, _: usize, _: u64, _: &[u8]) -> Result<()> {
        bail!("its destination is unavailable")
    }

    fn remove_file(&self, _: usize, _: &Path) -> Result<()> {
        Ok(())
    }

    fn remove_directory_if_empty(&self, _: &Path) -> Result<()> {
        Ok(())
    }

    fn ensure_file_length(&self, _: usize, _: u64) -> Result<()> {
        bail!("its destination is unavailable")
    }

    fn take(&self) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(UnavailableStorage))
    }
}

/// Whether an event can mean a path went: removed, renamed, or its metadata changed. The last
/// because macOS reports a recently created file as created again with its removal, and a folder
/// whose file was made and removed has a metadata change left. Writes don't count: they come all
/// the time while downloading.
fn goes(kind: &EventKind) -> bool {
    matches!(kind, EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_) | ModifyKind::Metadata(_) | ModifyKind::Any))
}

/// Whether an event is worth gathering at all: not a read or a close (`Access`: inotify tells of
/// every open of a watched folder, which the size checks make several times a second), and, where
/// the system's events are exact, not a write ([`FOLDED_EVENTS`](crate::platform::FOLDED_EVENTS):
/// FSEvents folds a removal into a write's flags, see [`gone`]). Nothing the watcher reports comes of these, and each would arm the timer.
fn matters(event: &notify::Result<Event>) -> bool {
    let Ok(event) = event else { return true };
    match event.kind {
        EventKind::Access(_) => false,
        EventKind::Modify(ModifyKind::Data(_)) => crate::platform::FOLDED_EVENTS,
        EventKind::Any | EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) | EventKind::Other => true,
    }
}

/// Whether nothing is at `path` now. A path removed moments after it was made or written comes
/// from FSEvents with the flags of all that, and it comes as a creation or a write
/// ([`goes`] says no): a path that's gone is gone whatever the event's kind says. Only where
/// events are folded ([`FOLDED_EVENTS`](crate::platform::FOLDED_EVENTS)).
fn gone(path: &Path) -> bool {
    crate::platform::FOLDED_EVENTS && matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// Whether a change at `changed` can make a file at or under `location` go missing: it's the
/// location, inside it, or a folder it's in.
pub fn touches(changed: &Path, location: &Path) -> bool {
    changed.starts_with(location) || location.starts_with(changed)
}

/// How deep a folder is watched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    /// The folder and what's directly in it: a destination, where a torrent's own folder or its
    /// one file appears, goes or is renamed.
    OneLevel,
    /// The folder and everything under it: a torrent's own folder, where its files are.
    Recursive,
}

impl Depth {
    fn recursive(self) -> bool {
        self == Depth::Recursive
    }
}

/// The folders to watch for torrents, each `(destination, own folder)`: each destination one level
/// deep and each own folder recursively, nothing else under a destination (#614). A torrent of
/// one file has no own folder: its destination's level holds its file. A folder already under one
/// watched recursively isn't watched again (with inotify, the two would share one watch).
pub fn to_watch<'a>(torrents: impl IntoIterator<Item = (&'a Path, Option<PathBuf>)>) -> BTreeMap<PathBuf, Depth> {
    let mut folders = BTreeMap::new();
    let mut own = BTreeSet::new();
    for (destination, folder) in torrents {
        folders.entry(destination.to_owned()).or_insert(Depth::OneLevel);
        own.extend(folder);
    }
    for folder in own {
        folders.insert(folder, Depth::Recursive);
    }
    let recursive: Vec<PathBuf> = folders.iter().filter(|(_, d)| **d == Depth::Recursive).map(|(f, _)| f.clone()).collect();
    folders.retain(|folder, _| !recursive.iter().any(|r| folder != r && folder.starts_with(r)));
    folders
}

/// Watches folders for removed and renamed paths. Its own thread starts and stops watching them,
/// so the caller never waits on the disk.
pub struct Watcher {
    /// To that thread: the folders to watch now.
    wanted: Arc<Wanted>,
    /// Where a test holds the start of watching a folder: it stands for a folder whose reading
    /// waits in the kernel, e.g. on a macOS privacy prompt nobody answers.
    #[cfg(test)]
    pub gate: Arc<Gate>,
    /// What the thread has started watching, as [`Watching::folders`].
    #[cfg(all(test, not(target_os = "macos")))]
    folders: Arc<Mutex<BTreeMap<PathBuf, PathBuf>>>,
    /// Every path an event came for, of any kind [`matters`] gathers, after the watcher reported what went (so a test
    /// that sees a path here knows what the watcher reported before it has been sent on).
    #[cfg(test)]
    heard: Arc<Mutex<Vec<PathBuf>>>,
    /// Whether the thread has a notify watcher now, as [`Watching::listening`].
    #[cfg(test)]
    listening: Arc<std::sync::atomic::AtomicBool>,
    /// The raw events the reporter thread sleeps on; closed with the watcher.
    gathered: Arc<Gathered>,
}

/// The folders to watch, from the [`Watcher`] to its thread: only the latest set, as a later one
/// replaces one the thread hasn't taken yet; `again` when the set it has is to be gone over again
/// (a folder it wants appeared or was replaced); `closed` once the watcher is dropped.
#[derive(Default)]
struct Wanted {
    latest: Mutex<Latest>,
    changed: std::sync::Condvar,
}

#[derive(Default)]
struct Latest {
    set: Option<BTreeMap<PathBuf, Depth>>,
    again: bool,
    closed: bool,
}

impl Wanted {
    /// Once there's something to do: `Some` with a new set to watch, or `None` to go over the one
    /// it has again; `Err` once the watcher is dropped.
    fn next(&self) -> Result<Option<BTreeMap<PathBuf, Depth>>, ()> {
        let latest = self.latest.lock().unwrap();
        let mut latest = self.changed.wait_while(latest, |l| l.set.is_none() && !l.again && !l.closed).unwrap();
        if latest.closed {
            return Err(());
        }
        latest.again = false;
        Ok(latest.set.take())
    }

    fn again(&self) {
        self.latest.lock().unwrap().again = true;
        self.changed.notify_all();
    }
}

/// The raw events notify has delivered and not yet been reported, from its thread to the
/// reporter thread, which sleeps until the first one comes (#930). `closed` once the watcher is
/// dropped.
#[derive(Default)]
struct Gathered {
    batch: Mutex<Batch>,
    arrived: std::sync::Condvar,
}

#[derive(Default)]
struct Batch {
    events: Vec<notify::Result<Event>>,
    /// When the first of `events` came.
    since: Option<std::time::Instant>,
    closed: bool,
}

impl Gathered {
    fn push(&self, event: notify::Result<Event>) {
        let mut batch = self.batch.lock().unwrap();
        let first = batch.since.is_none();
        batch.since.get_or_insert_with(std::time::Instant::now);
        batch.events.push(event);
        // Only the first of a batch wakes the reporter: it sleeps until its deadline, whatever comes.
        if first {
            self.arrived.notify_all();
        }
    }

    fn close(&self) {
        self.batch.lock().unwrap().closed = true;
        self.arrived.notify_all();
    }

    /// The events of a batch, once [`DEBOUNCE`] has passed since its first, sleeping until then
    /// and until there's one; `None` once closed.
    fn next(&self) -> Option<Vec<notify::Result<Event>>> {
        let batch = self.batch.lock().unwrap();
        let mut batch = self.arrived.wait_while(batch, |b| b.since.is_none() && !b.closed).unwrap();
        while let Some(since) = batch.since {
            if batch.closed {
                break;
            }
            let left = DEBOUNCE.saturating_sub(since.elapsed());
            if left.is_zero() {
                batch.since = None;
                return Some(std::mem::take(&mut batch.events));
            }
            batch = self.arrived.wait_timeout(batch, left).unwrap().0;
        }
        None
    }
}

/// The notify watcher and what it watches, on the watcher's thread.
struct Watching {
    /// `None` while no folder is watched, so no thread of notify's lives then either.
    listener: Option<Listener>,
    /// Where its events go.
    gathered: Arc<Gathered>,
    /// Whether there's a notify watcher now, for a test.
    #[cfg(test)]
    listening: Arc<std::sync::atomic::AtomicBool>,
    /// Each watched folder by its real path, which events name: e.g. `/private/var/…` for a
    /// folder watched as `/var/…`, a symbolic link.
    folders: Arc<Mutex<BTreeMap<PathBuf, PathBuf>>>,
    /// Each watched folder as asked, how deep, and which folder was at its path then: one replaced
    /// since (removed and made again, or another renamed in) is watched again. inotify watches the
    /// folder, not its path.
    watched: BTreeMap<PathBuf, (Depth, Option<Folder>)>,
    /// The folders wanted recursively, as asked: one of them appearing in a watched destination
    /// has the thread go over the set again, so a torrent's own folder made after the set came is
    /// watched at once.
    own: Arc<Mutex<BTreeSet<PathBuf>>>,
    #[cfg(test)]
    gate: Arc<Gate>,
}

impl Watcher {
    /// `changed` gets the paths removed or renamed under the watched folders, on its reporter
    /// thread.
    pub fn start(changed: impl Fn(Vec<PathBuf>) + Send + 'static) -> Result<Self> {
        let watching = Arc::new(Mutex::new(BTreeMap::<PathBuf, PathBuf>::new()));
        let own = Arc::new(Mutex::new(BTreeSet::<PathBuf>::new()));
        let wanted = Arc::<Wanted>::default();
        let (roots, own_folders, pokes) = (watching.clone(), own.clone(), wanted.clone());
        #[cfg(all(test, not(target_os = "macos")))]
        let started = watching.clone();
        #[cfg(test)]
        let heard = Arc::<Mutex<Vec<PathBuf>>>::default();
        #[cfg(test)]
        let hearing = heard.clone();
        let handler = move |results: Vec<notify::Result<Event>>| {
            let mut events = Vec::new();
            for result in results {
                match result {
                    Ok(event) => events.push(event),
                    Err(e) => warn!(error = %e, "file watcher"),
                }
            }
            let roots = roots.lock().unwrap();
            // Back to the paths as the engine knows them, by the deepest watched folder.
            let as_watched = |path: PathBuf| {
                let deepest = roots.iter().filter(|(real, _)| path.starts_with(real)).max_by_key(|(real, _)| real.as_os_str().len());
                match deepest {
                    Some((real, watched)) => watched.join(path.strip_prefix(real).expect("under it")),
                    None => path,
                }
            };
            let events: Vec<(bool, PathBuf)> = events
                .into_iter()
                .flat_map(|e| {
                    let goes = goes(&e.kind);
                    e.paths.into_iter().map(move |p| (goes, p))
                })
                .map(|(goes, p)| {
                    let p = as_watched(p);
                    (goes || gone(&p), p)
                })
                .collect();
            drop(roots);
            let own = own_folders.lock().unwrap();
            if events.iter().any(|(_, p)| own.contains(p)) {
                pokes.again();
            }
            drop(own);
            #[cfg(test)]
            let all: Vec<PathBuf> = events.iter().map(|(_, p)| p.clone()).collect();
            let paths: Vec<PathBuf> = events.into_iter().filter(|(goes, _)| *goes).map(|(_, p)| p).collect();
            if !paths.is_empty() {
                changed(paths);
            }
            #[cfg(test)]
            hearing.lock().unwrap().extend(all);
        };
        // No cache of file ids: filling it walks every folder under a watched one (following
        // links), which reads folders that aren't the torrents' at all, such as another app's
        // library under ~/Movies behind a privacy prompt. Nothing here pairs a rename's halves:
        // each path of each event is reported on its own.
        let gathered = Arc::<Gathered>::default();
        let reporting = gathered.clone();
        std::thread::Builder::new().name("phantom-report".into()).spawn(move || {
            while let Some(results) = reporting.next() {
                handler(results);
            }
        })?;
        #[cfg(test)]
        let gate = Arc::<Gate>::default();
        #[cfg(test)]
        let listening = Arc::<std::sync::atomic::AtomicBool>::default();
        let mut on_its_thread = Watching {
            listener: None,
            gathered: gathered.clone(),
            #[cfg(test)]
            listening: listening.clone(),
            folders: watching,
            watched: BTreeMap::new(),
            own,
            #[cfg(test)]
            gate: gate.clone(),
        };
        let sets = wanted.clone();
        // Ends once the watcher is dropped; one held in the kernel ends with the process.
        std::thread::Builder::new().name("phantom-watch".into()).spawn(move || {
            let mut folders = BTreeMap::new();
            while let Ok(next) = sets.next() {
                if let Some(set) = next {
                    folders = set;
                }
                on_its_thread.watch(&folders);
            }
        })?;
        Ok(Self {
            wanted,
            #[cfg(test)]
            gate,
            #[cfg(all(test, not(target_os = "macos")))]
            folders: started,
            #[cfg(test)]
            heard,
            #[cfg(test)]
            listening,
            gathered,
        })
    }

    /// Whether the thread has a notify watcher now: only while it watches a folder.
    #[cfg(test)]
    pub fn listening(&self) -> bool {
        self.listening.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The folders the thread is watching now, as they were asked for: one is in once its
    /// watching has started, for a test to wait on instead of a time.
    #[cfg(all(test, not(target_os = "macos")))]
    pub fn watched(&self) -> BTreeSet<PathBuf> {
        self.folders.lock().unwrap().values().cloned().collect()
    }

    /// Whether an event has come for `path`, of any kind.
    #[cfg(test)]
    pub fn heard(&self, path: &Path) -> bool {
        self.heard.lock().unwrap().iter().any(|p| p == path)
    }

    /// Watches exactly `folders`, each as deep as it says ([`to_watch`]), once its thread gets to
    /// it. One that can't be watched, e.g. because it isn't there, is tried again on the next call,
    /// or once it appears in a folder watched.
    pub fn watch(&self, folders: BTreeMap<PathBuf, Depth>) {
        self.wanted.latest.lock().unwrap().set = Some(folders);
        self.wanted.changed.notify_all();
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.wanted.latest.lock().unwrap().closed = true;
        self.wanted.changed.notify_all();
        self.gathered.close();
    }
}

impl Watching {
    /// Keeps `listener`, dropping the one before, which ends its thread.
    fn listened(&mut self, listener: Option<Listener>) {
        #[cfg(test)]
        self.listening.store(listener.is_some(), std::sync::atomic::Ordering::SeqCst);
        self.listener = listener;
    }

    fn watch(&mut self, folders: &BTreeMap<PathBuf, Depth>) {
        *self.own.lock().unwrap() = folders.iter().filter(|(_, d)| **d == Depth::Recursive).map(|(f, _)| f.clone()).collect();
        // Unwatched: one no longer wanted, wanted at another depth, or another folder at its path.
        let stale: Vec<PathBuf> = self
            .watched
            .iter()
            .filter(|(path, (depth, at))| folders.get(*path) != Some(depth) || folder(path) != *at)
            .map(|(path, _)| path.clone())
            .collect();
        for path in stale {
            self.watched.remove(&path);
            self.folders.lock().unwrap().retain(|_, watched| *watched != path);
            if let Some(listener) = &mut self.listener {
                let _ = listener.unwatch(&path);
            }
        }
        // None wanted, none left watched (all were stale).
        if folders.is_empty() {
            self.listened(None);
        }
        for (path, depth) in folders {
            if self.watched.contains_key(path) {
                continue;
            }
            #[cfg(test)]
            self.gate.wait();
            let at = folder(path);
            let Ok(real) = path.canonicalize() else { continue };
            if self.listener.is_none() {
                let gathered = self.gathered.clone();
                match Listener::new(move |event| {
                    if matters(&event) {
                        gathered.push(event)
                    }
                }) {
                    Ok(listener) => self.listened(Some(listener)),
                    // Tried again with the next set: the regular size check sends one.
                    Err(e) => {
                        warn!(error = %e, "failed to start the file watcher");
                        return;
                    }
                }
            }
            let listener = self.listener.as_mut().expect("just made");
            if listener.watch(path, depth.recursive()).is_ok() {
                self.folders.lock().unwrap().insert(real, path.clone());
                self.watched.insert(path.clone(), (*depth, at));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn abs(path: &Path) -> AbsolutePath {
        AbsolutePath::new(path).unwrap()
    }

    fn expected(path: PathBuf, size_bytes: u64, progress_bytes: u64) -> Expected {
        Expected { index: 0, path, size_bytes, progress_bytes }
    }

    /// The cases' own temp dirs are on APFS on a Mac, ext4, tmpfs or Btrfs on Linux: times keep nanoseconds.
    #[test]
    fn the_temp_dirs_file_system_keeps_nanoseconds() {
        assert_eq!(crate::platform::tick(&std::env::temp_dir()), Duration::ZERO);
    }

    /// notify's thread lives only while a folder is watched (#930), and one made again hears the
    /// folder as the first did.
    #[test]
    fn the_watcher_listens_only_while_it_watches_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let watcher = Watcher::start(|_| {}).unwrap();
        let until = |what: &str, done: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            while !done() {
                assert!(std::time::Instant::now() < deadline, "{what}");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        assert!(!watcher.listening(), "nothing watched yet");
        let mut probes = 0;
        for round in ["first", "again"] {
            watcher.watch(BTreeMap::from([(dir.path().to_owned(), Depth::OneLevel)]));
            until(round, &|| watcher.listening());
            // FSEvents starts watching a moment after it's asked to: a new file each time, kept
            // (one made and removed may come as no event), until one is heard.
            let heard = (0..40).any(|_| {
                probes += 1;
                let probe = dir.path().join(format!("probe-{probes}"));
                std::fs::write(&probe, b"").unwrap();
                let deadline = std::time::Instant::now() + Duration::from_millis(1000);
                while std::time::Instant::now() < deadline {
                    if watcher.heard(&probe) {
                        return true;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                false
            });
            assert!(heard, "{round}: the folder is heard");
            watcher.watch(BTreeMap::new());
            until(round, &|| !watcher.listening());
        }
    }

    /// The reporter sleeps with nothing gathered and wakes for the first event; it reports a batch
    /// [`DEBOUNCE`] after its first event, with every event that came meanwhile, and none after
    /// the watcher closes.
    #[test]
    fn events_are_reported_together_a_debounce_after_the_first() {
        let gathered = Arc::<Gathered>::default();
        let reporting = gathered.clone();
        let (reported, batches) = std::sync::mpsc::channel();
        let reporter = std::thread::spawn(move || {
            while let Some(batch) = reporting.next() {
                reported.send((std::time::Instant::now(), batch.len())).unwrap();
            }
        });
        // Waits on the reporter's own batches, not on time: a pause between the pushes of one batch
        // could outlast a debounce on a loaded machine.
        let wait = || batches.recv_timeout(Duration::from_secs(20)).expect("a batch is reported");
        let event = || Ok(Event::new(EventKind::Remove(notify::event::RemoveKind::File)));
        let first = std::time::Instant::now();
        {
            // The first two come in one go, as if within a debounce, whatever the machine does between.
            let mut batch = gathered.batch.lock().unwrap();
            batch.since = Some(first);
            batch.events.extend([event(), event()]);
            gathered.arrived.notify_all();
        }
        let (at, together) = wait();
        assert!(at.duration_since(first) >= DEBOUNCE, "not before a debounce from the first");
        // The third comes after the first batch was reported: a batch of its own.
        gathered.push(event());
        let (_, alone) = wait();
        gathered.close();
        reporter.join().unwrap();
        assert!(batches.try_recv().is_err(), "none after the watcher closes");
        assert_eq!([together, alone], [2, 1]);
    }

    /// Reads, closes and (off macOS) writes arm nothing; what can mean a path went does.
    #[test]
    fn only_events_that_can_matter_are_gathered() {
        use notify::event::{AccessKind, AccessMode, CreateKind, DataChange, RemoveKind, RenameMode};
        let of = |kind| matters(&Ok(Event::new(kind)));
        assert!(!of(EventKind::Access(AccessKind::Open(AccessMode::Any))));
        assert!(!of(EventKind::Access(AccessKind::Close(AccessMode::Write))));
        assert_eq!(of(EventKind::Modify(ModifyKind::Data(DataChange::Any))), crate::platform::FOLDED_EVENTS);
        assert!(of(EventKind::Create(CreateKind::File)));
        assert!(of(EventKind::Remove(RemoveKind::File)));
        assert!(of(EventKind::Modify(ModifyKind::Name(RenameMode::From))));
        assert!(of(EventKind::Modify(ModifyKind::Metadata(notify::event::MetadataKind::Any))));
        assert!(matters(&Err(notify::Error::generic("x"))));
    }

    fn found(path: PathBuf, size_bytes: u64, progress_bytes: u64) -> Found {
        disk_of(&[expected(path, size_bytes, progress_bytes)], &BTreeMap::new(), &[], |_| 0).files.remove(&0).unwrap()
    }

    /// A grant that stopped midway leaves its file short, and what's downloaded of it since is kept aside: only the
    /// bytes that aren't must be in it. Only of the file as Phantom left it, though: one of the person's, one cut
    /// since, or one a check read is to be as long as what was had of it (#903).
    #[test]
    fn only_a_file_as_phantom_left_it_may_be_short_by_what_is_kept_aside_of_it() {
        use notes::Why;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        std::fs::write(&path, [0; 40]).unwrap();
        let of = |path: &Path| Identity::at(path).unwrap();
        let time = |path: &Path| std::fs::metadata(path).unwrap().modified().unwrap();
        let note = |why, len, modified| Note { file: of(&path), why, kept: Some(lifecycle::disk::Kept { len, modified }) };
        let refused = |note: Option<Note>, aside: u64| {
            let notes: BTreeMap<_, _> = note.into_iter().map(|n| (0, n)).collect();
            disk_of(&[expected(path.clone(), 100, 90)], &notes, &[], |_| aside).any_doesnt_match()
        };
        let as_left = note(Why::Made, 40, Some(time(&path)));
        assert!(!refused(Some(as_left), 90) && !refused(Some(as_left), 50), "all that isn't in it is kept aside");
        assert!(!refused(Some(note(Why::Chosen, 40, None)), 90), "made by a Replace, its time not settled");
        assert!(refused(Some(as_left), 49), "a byte had is neither in it nor kept");
        assert!(refused(Some(note(Why::Matched, 40, Some(time(&path)))), 90), "a check read it");
        assert!(refused(None, 90), "no note");
        assert!(refused(Some(note(Why::Made, 100, None)), 90), "cut since");
        assert!(refused(Some(note(Why::Made, 40, Some(std::time::UNIX_EPOCH))), 90), "written since");
        assert!(refused(Some(Note { kept: None, ..as_left }), 90), "of no known length");
        // Its note kept anew after it was cut, as wherever librqbit may have written into it.
        let mut notes = BTreeMap::from([(0, note(Why::Made, 100, None))]);
        let now = std::time::SystemTime::now() + Duration::from_secs(1);
        notes::refresh(&mut notes, |_| true, std::slice::from_ref(&path), now, Duration::ZERO, &notes::Before::new());
        assert_eq!((notes[&0].why, notes[&0].kept.unwrap().len), (Why::Matched, 40));
        assert!(refused(Some(notes[&0]), 90), "cut, then noted again");
        // Another put over it, of its length and time.
        let other = dir.path().join("b");
        std::fs::write(&other, [9; 40]).unwrap();
        std::fs::File::options().write(true).open(&other).unwrap().set_modified(time(&path)).unwrap();
        std::fs::rename(&other, &path).unwrap();
        assert!(refused(Some(as_left), 90), "replaced");
    }

    #[test]
    fn a_file_is_missing_when_gone_and_doesnt_match_when_of_a_size_it_cannot_have() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, [0; 100]).unwrap();
        let there = |found: Found| (found.is_missing(), found.doesnt_match());
        assert_eq!(there(found(path.clone(), 100, 100)), (false, false), "complete");
        assert_eq!(there(found(path.clone(), 200, 50)), (false, false), "partly downloaded, written up to 100");
        assert_eq!(there(found(path.clone(), 50, 0)), (false, true), "larger than it can be (#903)");
        assert_eq!(there(found(path.clone(), 200, 150)), (false, true), "shorter than what librqbit has of it (#903)");
        assert!(!found(dir.path().join("b.bin"), 100, 0).is_missing(), "gone, but nothing was downloaded: made as it starts");
        assert!(found(dir.path().join("b.bin"), 100, 1).is_missing(), "gone");
        assert!(found(dir.path().to_owned(), 100, 0).is_missing(), "a folder in its place");
    }

    #[test]
    fn files_size_checked_while_their_destination_goes_arent_taken_for_the_files() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("downloads");
        std::fs::create_dir(&destination).unwrap();
        let path = destination.join("a.bin");
        std::fs::write(&path, [0; 100]).unwrap();
        let (dest, files) = (abs(&destination), [expected(path, 100, 100)]);

        let disk = seen(&dest, || disk_of(&files, &BTreeMap::new(), &[], |_| 0)).unwrap();
        assert!(!disk.files[&0].is_missing(), "there all along");

        let away = dir.path().join("away");
        let gone = seen(&dest, || {
            let disk = disk_of(&files, &BTreeMap::new(), &[], |_| 0);
            std::fs::rename(&destination, &away).unwrap();
            disk
        });
        assert_eq!(gone.err(), Some(Unavailable::FolderMissing { path: dest }), "went after the size check began");
    }

    #[test]
    fn a_destination_is_unavailable_when_its_drive_or_folder_is_gone_or_cannot_be_opened() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(unavailable(&abs(dir.path())), None);
        let gone = abs(&dir.path().join("gone"));
        assert_eq!(unavailable(&gone), Some(Unavailable::FolderMissing { path: gone.clone() }));
        let file = abs(&dir.path().join("a.bin"));
        std::fs::write(&file, b"").unwrap();
        assert_eq!(unavailable(&file), Some(Unavailable::NotAFolder { path: file.clone() }));

        let drives = if cfg!(target_os = "macos") { "/Volumes" } else { "/run/media/me" };
        let drive = &abs(&Path::new(drives).join("Phantom test drive that isn't there/Torrents"));
        let name = "Phantom test drive that isn't there".to_owned();
        assert_eq!(unavailable(drive), Some(Unavailable::DriveNotConnected { name }));
        assert!(!drive.parent().unwrap().exists(), "and nothing was made");
        // macOS only: its internal disk is linked at `/Volumes/Macintosh HD`.
        #[cfg(target_os = "macos")]
        assert_eq!(unavailable(&abs(Path::new("/Volumes/Macintosh HD/tmp"))), None, "the internal disk, by its link");
        assert!(platform::drive(Path::new("/Users/x/Volumes/y")).is_none());
    }

    #[test]
    fn a_destination_phantom_may_not_open_is_unavailable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let locked = abs(&dir.path().join("locked"));
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let reason = unavailable(&locked);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(reason, Some(Unavailable::NoPermission { path: locked }));
    }

    /// What can't be generated: a drive mounted again is another device.
    #[test]
    fn the_folder_after_librqbit_creates_the_files_is_made_again_unless_it_is_the_one_before_or_a_drive_back() {
        let before = Folder { dev: 1, ino: 10 };
        for mounted in [false, true] {
            assert!(!made_again(before, Some(before), || mounted), "the same folder");
            assert!(made_again(before, Some(Folder { dev: 1, ino: 11 }), || mounted), "made again where it was");
            assert!(made_again(before, None, || mounted), "gone");
            let other_device = made_again(before, Some(Folder { dev: 2, ino: 10 }), || mounted);
            assert_eq!(other_device, !mounted, "the drive back, or the internal disk in its place");
        }
    }

    /// What librqbit's storage does to a file: through the file it opened, as librqbit does, but
    /// a removal, by its path.
    #[derive(Debug, Clone, Copy)]
    enum Touch {
        Write,
        WriteVectored,
        SetLength,
        Remove,
    }

    /// A file's storage, that can hold a touch once it has begun: the file is librqbit's, opened
    /// before it goes to the Trash.
    struct OnDisk {
        file: std::fs::File,
        path: PathBuf,
        hold: Arc<Hold>,
    }

    /// Where a touch waits once it has begun, while held.
    #[derive(Default)]
    struct Hold {
        state: Mutex<HoldState>,
        changed: std::sync::Condvar,
    }

    #[derive(Default)]
    struct HoldState {
        held: bool,
        /// A touch waits there, or did.
        waiting: bool,
    }

    impl Hold {
        fn new(held: bool) -> Arc<Self> {
            Arc::new(Self { state: Mutex::new(HoldState { held, waiting: false }), changed: Default::default() })
        }

        /// Waits while held.
        fn wait(&self) {
            let mut state = self.state.lock().unwrap();
            state.waiting = true;
            self.changed.notify_all();
            drop(self.changed.wait_while(state, |s| s.held).unwrap());
        }

        fn wait_for_a_touch(&self) {
            drop(self.changed.wait_while(self.state.lock().unwrap(), |s| !s.waiting).unwrap());
        }

        fn open(&self) {
            self.state.lock().unwrap().held = false;
            self.changed.notify_all();
        }
    }

    impl OnDisk {
        fn held(&self) {
            self.hold.wait();
        }
    }

    impl TorrentStorage for OnDisk {
        fn init(&mut self, _: &ManagedTorrentShared, _: &TorrentMetadata) -> Result<()> {
            Ok(())
        }

        fn pread_exact(&self, _: usize, offset: u64, buf: &mut [u8]) -> Result<()> {
            Ok(std::os::unix::fs::FileExt::read_exact_at(&self.file, buf, offset)?)
        }

        fn pwrite_all(&self, _: usize, offset: u64, buf: &[u8]) -> Result<()> {
            self.held();
            Ok(std::os::unix::fs::FileExt::write_all_at(&self.file, buf, offset)?)
        }

        fn remove_file(&self, _: usize, _: &Path) -> Result<()> {
            self.held();
            Ok(std::fs::remove_file(&self.path)?)
        }

        fn remove_directory_if_empty(&self, _: &Path) -> Result<()> {
            Ok(())
        }

        fn ensure_file_length(&self, _: usize, len: u64) -> Result<()> {
            self.held();
            Ok(self.file.set_len(len)?)
        }

        fn take(&self) -> Result<Box<dyn TorrentStorage>> {
            bail!("not taken in these tests")
        }
    }

    fn touch(storage: &dyn TorrentStorage, touch: Touch, path: &Path) -> Result<()> {
        match touch {
            Touch::Write => storage.pwrite_all(0, 0, &[1; 16]),
            Touch::WriteVectored => {
                storage.pwrite_all_vectored(0, 0, [std::io::IoSlice::new(&[2; 8]), std::io::IoSlice::new(&[3; 8])]).map(drop)
            }
            // librqbit's, as its check ends: the length it has, which still moves its modification time.
            Touch::SetLength => storage.ensure_file_length(0, 4096),
            Touch::Remove => storage.remove_file(0, path),
        }
    }

    /// One that leaves the file where it is.
    fn a_change() -> impl proptest::strategy::Strategy<Value = Touch> {
        proptest::prop_oneof![
            proptest::strategy::Just(Touch::Write),
            proptest::strategy::Just(Touch::WriteVectored),
            proptest::strategy::Just(Touch::SetLength),
        ]
    }

    fn any_touch() -> impl proptest::strategy::Strategy<Value = Touch> {
        proptest::prop_oneof![
            proptest::strategy::Just(Touch::Write),
            proptest::strategy::Just(Touch::WriteVectored),
            proptest::strategy::Just(Touch::SetLength),
            proptest::strategy::Just(Touch::Remove),
        ]
    }

    proptest::proptest! {
        /// A torrent's storage kept untouched, as its Delete begins (#186): a touch under way ends
        /// first, and from then on nothing changes its file, gone to the Trash, whatever librqbit
        /// does; once it's no longer kept so, it's touched again.
        #[test]
        fn nothing_touches_a_torrent_s_files_once_it_is_kept_untouched(
            under_way in proptest::option::of(a_change()),
            after in proptest::collection::vec(any_touch(), 1..5),
            again in any_touch(),
        ) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("a.bin");
            std::fs::write(&path, [0; 4096]).unwrap();
            let file = std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
            let hold = Hold::new(under_way.is_some());
            let factory = Factory::default();
            let storage = Arc::new(Untouchable {
                storage: Box::new(OnDisk { file, path: path.clone(), hold: hold.clone() }),
                untouched: factory.untouched_of("hash"),
            });

            if let Some(under_way) = under_way {
                let touching = std::thread::spawn({
                    let (storage, path) = (storage.clone(), path.clone());
                    move || touch(&*storage, under_way, &path)
                });
                hold.wait_for_a_touch();
                let returned = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let keeping = std::thread::spawn({
                    let (factory, returned) = (factory.clone(), returned.clone());
                    move || {
                        factory.keep_untouched("hash", true);
                        returned.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                });
                // At the touch's lock: it waits there, or (the bug) is past it.
                let until = std::time::Instant::now() + Duration::from_secs(10);
                while !factory.untouched_of("hash").keeping.load(std::sync::atomic::Ordering::SeqCst)
                    && !returned.load(std::sync::atomic::Ordering::SeqCst)
                {
                    proptest::prop_assert!(std::time::Instant::now() < until, "never at the touch's lock");
                    std::thread::yield_now();
                }
                proptest::prop_assert!(!returned.load(std::sync::atomic::Ordering::SeqCst), "it waits for the touch under way");
                hold.open();
                proptest::prop_assert!(touching.join().unwrap().is_ok(), "the touch under way ends as it would have");
                keeping.join().unwrap();
            } else {
                factory.keep_untouched("hash", true);
            }

            // To the Trash, as it is now.
            let trashed = dir.path().join("trashed");
            std::fs::rename(&path, &trashed).unwrap();
            let went = crate::engine::trash::identity(&trashed);
            for t in after {
                proptest::prop_assert!(touch(&*storage, t, &path).is_err(), "{:?} refused", t);
            }
            proptest::prop_assert_eq!(crate::engine::trash::identity(&trashed), went, "in the Trash as it went");
            proptest::prop_assert!(!path.exists(), "nothing made at its path");

            std::fs::rename(&trashed, &path).unwrap();
            factory.keep_untouched("hash", false);
            proptest::prop_assert!(touch(&*storage, again, &path).is_ok(), "{:?} once back", again);
        }
    }

    /// A Delete begun between librqbit making a torrent's storage and creating its files: none is
    /// created, and the storage touches nothing, once touched again too.
    #[test]
    fn a_storage_kept_untouched_before_its_files_are_created_creates_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, [0; 4096]).unwrap();
        let file = std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
        let factory = Factory::default();
        let on_disk = || Box::new(OnDisk { file: file.try_clone().unwrap(), path: path.clone(), hold: Hold::new(false) });
        let mut storage = Untouchable { storage: on_disk(), untouched: factory.untouched_of("hash") };
        factory.keep_untouched("hash", true);
        let mut created = false;
        storage
            .init_with(|_| {
                created = true;
                Ok(())
            })
            .unwrap();
        assert!(!created, "no file created");
        factory.keep_untouched("hash", false);
        let before = crate::engine::trash::identity(&path);
        assert!(touch(&storage, Touch::SetLength, &path).is_err(), "nothing touched once touched again");
        assert_eq!(crate::engine::trash::identity(&path), before);

        let mut storage = Untouchable { storage: on_disk(), untouched: factory.untouched_of("hash") };
        storage
            .init_with(|_| {
                created = true;
                Ok(())
            })
            .unwrap();
        assert!(created, "while touched, its files are created");
    }

    /// Each destination one level deep, each own folder recursively; a folder under one watched
    /// recursively, or the same folder, is watched once, recursively.
    #[test]
    fn destinations_are_watched_one_level_deep_and_own_folders_recursively() {
        let p = |s: &str| PathBuf::from(s);
        let torrents = [
            (Path::new("/d"), Some(p("/d/pack"))),
            (Path::new("/d"), None),
            (Path::new("/e"), None),
            // A destination inside another torrent's own folder, and one that is it.
            (Path::new("/d/pack/inner"), Some(p("/d/pack/inner/sub"))),
            (Path::new("/d/pack"), None),
        ];
        let expected = BTreeMap::from([(p("/d"), Depth::OneLevel), (p("/d/pack"), Depth::Recursive), (p("/e"), Depth::OneLevel)]);
        assert_eq!(to_watch(torrents), expected);
    }

    #[test]
    fn a_change_touches_the_location_its_insides_and_the_folders_it_is_in() {
        let location = Path::new("/d/pack");
        assert!(touches(Path::new("/d/pack"), location));
        assert!(touches(Path::new("/d/pack/a.bin"), location));
        assert!(touches(Path::new("/d"), location));
        assert!(!touches(Path::new("/d/other"), location));
        assert!(!touches(Path::new("/d/pack2"), location));
    }
}
