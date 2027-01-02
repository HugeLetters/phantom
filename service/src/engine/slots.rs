//! A torrent's open files ([`Slots`], #374): one object per torrent, outside librqbit. Every storage
//! librqbit gets of the torrent has a [`Handle`] of them, and only the last one it got has the files:
//!
//! - [`Slots::open`] is a storage's `init`: the files as just opened, each anew, whatever was open
//!   before, every one [closed](Opened::Closed): read only, so a check changes nothing on disk. What an
//!   older storage had open is closed, and its handle is over.
//! - [`Slots::grant`] opens one for writing, as the torrent is let run, and is the only place a write
//!   is allowed (#374, gate PR 6: closed by default). It's still the file the check read, no longer than
//!   the torrent's, no shorter than what was had of it (#1407) and, while incomplete, no other file's too (a hard link), and the torrent's own: its
//!   note names it (Phantom made it, a check found enough of it, or the person chose to replace
//!   it), or it's empty with no note. Only then is writing asked for: a whole one Phantom may only read
//!   (a read-only drive) stays closed, and seeds (#1157). Not there then, it's made now (`O_EXCL`, noted Made). Anything
//!   else is the person's, and refused ([`Refused::Theirs`]). Which is the gate's to say, over the
//!   facts read off the file (`lifecycle::gate::grant`); this opens it, or makes it. What was kept
//!   aside of it goes into it first.
//! - [`Handle::hand_on`] is librqbit's `take` (as a check ends, at a pause): the new handle has the
//!   files, and every one is let go of (`in_use::File::rest`) until the torrent runs again
//!   ([`Slots::wake`], at its grant): opened for each use, if it's still that file, and closed after
//!   (#1157). None begins after it through the old handle, which finds every file
//!   [`HandedOn`](Opened::HandedOn). The let-go runs on the drive's thread, never the caller's (the
//!   actor's, at a Pause and at the stop), and is waited for only while a write is under way, no longer
//!   than [`drives::PATIENCE`] (#1116): its drive is silent from then on, until the write ends, so
//!   nothing starts or is granted there. It never waits for a read, which changes nothing.
//! - The handle that has the files drops them as it drops: librqbit let the torrent go (a Remove, a
//!   Move, a drive that went, an Error), and nothing of Phantom's holds a drive that's ejected. Its
//!   storage drops it on the drive's thread ([`Handle::drop_on`], #1189), as a hand-on lets go: never
//!   on the dropping thread, which can be the actor's. A handle that was handed on keeps nothing open
//!   however long librqbit keeps it.
//! - [`Slots::let_go`]: before Phantom moves a torrent's files (a Move, Rename, Place or Delete), every
//!   one is let go of and the reads and writes under way waited for, on any drive (#1157, W1).
//!
//! Locks: a file's own is held by each write of it, one a disk doesn't answer too, and so is waited for
//! without end only off the actor. A read holds it only to find the file, which stays open until the
//! read ends. [`Slots::now`] is never
//! held while a file is read, written, opened or closed, so neither [`Slots::each`] nor a handle's
//! drop waits for a disk that another thread waits for. No lock is taken under it but [`Slots::made`]'s, under
//! which none is.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, Weak};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use lifecycle::disk::{Noted, Stamp, changed_since_noted};
use lifecycle::gate::{self, Act, Grant, May, There};

use super::drives;
use super::in_use::{File, Handles, InUse, Live};
use super::notes::{self, Identity, Made, Note};
use super::parts::Parts;
use super::store::Info;
use crate::platform::fs::{self, MetadataExt, OpenOptionsExt, Why};

/// A torrent's open files, outliving the storages librqbit gets of it.
#[derive(Default)]
pub(super) struct Slots {
    /// What's open now; `None` while librqbit has no storage of the torrent.
    now: Mutex<Option<Arc<Opening>>>,
    /// What's kept aside of its files: outlives every storage, as it must a re-add.
    parts: Parts,
    /// The files Phantom made at their paths, or changed as it granted them, by index, until the actor notes them ([`Slots::take_made`]).
    made: Mutex<BTreeMap<usize, Made>>,
    /// The file a grant has locked now, by index and one more: 0, none ([`Handle::hand_on`]).
    granting: AtomicUsize,
    /// Every torrent's files in use.
    in_use: Arc<InUse>,
    /// The handles of its files given out and still held.
    handles: Arc<Handles>,
    #[cfg(test)]
    pub(super) hook: Option<super::storage::Hook>,
}

/// Whether a grant is still wanted (#1407). A slice of one that was dropped (its torrent paused, taken out or
/// removed while its drive didn't answer) can end much later: from then on it makes no other file, neither
/// writes into one nor lengthens it, and records only how it leaves the one it's at.
#[derive(Default)]
pub(super) struct Asked(Mutex<bool>);

impl Asked {
    /// It isn't wanted any more. Waits for no disk.
    pub fn give_up(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
    }

    /// Does `keep`, which must ask no drive, or fails if it was given up: one or the other, never beside it.
    pub fn keep<T>(&self, keep: impl FnOnce() -> T) -> std::io::Result<T> {
        let given_up = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if *given_up { Err(std::io::Error::other("nobody waits for it any more")) } else { Ok(keep()) }
    }
}

/// What a storage's `init` opened.
struct Opening {
    paths: Paths,
    /// Each file, by index.
    files: Vec<RwLock<Opened>>,
    /// Which handle has them ([`Handle::number`]).
    holder: AtomicU64,
    /// librqbit has the torrent meanwhile, its pieces file open: counted against the files kept open.
    _live: Live,
    /// The threads waiting for a file's lock now, for tests to wait on.
    #[cfg(test)]
    waiting: AtomicUsize,
}

/// Each file's path, by index; `None`: padding, never opened.
type Paths = Arc<Vec<Option<PathBuf>>>;

pub(super) enum Opened {
    /// May be written.
    Open(Arc<File>),
    /// Read only: what's written into it is kept aside (`parts.rs`). `None`: not on disk at `init`,
    /// let go of since, or padding.
    Closed(Option<Arc<File>>),
    /// What a handle finds that no longer has the files; never in a slot.
    HandedOn,
}

impl Slots {
    pub fn new(parts: Parts, in_use: Arc<InUse>) -> Self {
        Self {
            now: Mutex::default(),
            parts,
            made: Mutex::default(),
            granting: AtomicUsize::new(0),
            in_use,
            handles: Arc::default(),
            #[cfg(test)]
            hook: None,
        }
    }

    #[cfg(test)]
    fn at(&self, at: super::storage::At) {
        if let Some(hook) = &self.hook {
            hook(at);
        }
    }

    /// Its file at `path`, open as `handle`, for writing too if `writes`.
    pub fn file(&self, path: &Path, handle: std::fs::File, writes: bool) -> std::io::Result<Arc<File>> {
        self.in_use.file(path, handle, writes, &self.handles)
    }

    /// A use of one of its files, begun now: [`Slots::let_go`] waits for it to end.
    pub fn using(&self) -> super::in_use::Use {
        self.handles.using()
    }

    /// Lets go of every file it has open ([`File::rest`]), then waits for the reads and writes under way,
    /// for at most `patience`: whether none is left. On its drive's thread.
    pub fn let_go(&self, patience: std::time::Duration) -> bool {
        self.rest(|_| true);
        self.handles.wait(patience)
    }

    /// Lets go of the files `which` says, by index ([`File::rest`]).
    pub fn rest(&self, which: impl Fn(usize) -> bool) {
        self.each(|index, _, file| {
            if which(index) {
                let opened = file.read().unwrap_or_else(PoisonError::into_inner);
                if let Opened::Open(f) | Opened::Closed(Some(f)) = &*opened {
                    f.rest();
                }
            }
        });
    }

    /// Lets go of every file it has now ([`File::rest`]) on the drive `destination` is on, once what that drive's
    /// thread has to do by now is done, a slice of a grant still at it too; waited for by nobody. A grant ended,
    /// and its torrent isn't to run (#1407).
    pub fn rest_in_turn(&self, destination: &Path) {
        let Some(opening) = self.lock().clone() else { return };
        drives::tell(destination, move || {
            for file in &opening.files {
                if let Opened::Open(f) | Opened::Closed(Some(f)) = &*file.read().unwrap_or_else(PoisonError::into_inner) {
                    f.rest();
                }
            }
        });
    }

    /// Keeps its files open again once they're used: it runs. A let-go of a hand-on before now that's still
    /// to run on its drive's thread lets go of none.
    pub fn wake(&self) {
        self.handles.wake();
    }

    /// What's kept aside of its files.
    pub fn parts(&self) -> &Parts {
        &self.parts
    }

    /// [`Slots::open`], what was open before closed on the drive `destination` is on, waiting for none of it:
    /// librqbit's session is locked meanwhile (#1407).
    pub fn open_on(self: &Arc<Self>, files: Vec<(Option<PathBuf>, Opened)>, destination: &Path) -> Handle {
        let (handle, before) = self.opened(files);
        if let Some(before) = before {
            drives::tell(destination, move || drop(before));
        }
        handle
    }

    /// The files just opened, for the storage that opened them.
    #[cfg(test)]
    pub fn open(self: &Arc<Self>, files: Vec<(Option<PathBuf>, Opened)>) -> Handle {
        // What was open is closed with `now` free.
        self.opened(files).0
    }

    /// The handle of the files just opened, and what was open before.
    fn opened(self: &Arc<Self>, files: Vec<(Option<PathBuf>, Opened)>) -> (Handle, Option<Arc<Opening>>) {
        let (paths, files): (Vec<_>, Vec<_>) = files.into_iter().map(|(path, file)| (path, RwLock::new(file))).unzip();
        let paths = Arc::new(paths);
        let opening = Arc::new(Opening {
            paths: paths.clone(),
            files,
            holder: AtomicU64::new(0),
            _live: self.in_use.live(),
            #[cfg(test)]
            waiting: Default::default(),
        });
        let handle = Handle { slots: self.clone(), paths, opening: Arc::downgrade(&opening), number: 0 };
        let before = self.lock().replace(opening);
        (handle, before)
    }

    /// Whether `path` is where its storage has file `index`.
    fn has_at(&self, index: usize, path: &Path) -> bool {
        self.lock().as_ref().and_then(|opening| opening.paths.get(index)).is_some_and(|at| at.as_deref() == Some(path))
    }

    /// Whether nothing is at file `index`'s path now; not for padding, nor while no storage has the files.
    fn nothing_at(&self, index: usize) -> bool {
        let Some(opening) = self.lock().clone() else { return false };
        opening.paths.get(index).and_then(Option::as_ref).is_some_and(|path| {
            #[cfg(test)]
            self.at(super::storage::At::Looking);
            drives::wait_if_silenced(path);
            std::fs::symlink_metadata(path).is_err()
        })
    }

    /// Opens file `index` for writing, as `want` says it may be ([`Opened::Closed`] to
    /// [`Opened::Open`]); one open already is looked at again. Whether it's done with it: a big one, with no time
    /// `left` as it was lengthened or written into, is the torrent's but still closed, and the next slice goes on
    /// with it. Waits for the file's writes under way, [`BUSY_FOR`] at most: on its drive's thread, never the
    /// actor's. Given up by the one who asked ([`Asked`]), it fails. A file it made or changed by then is
    /// to be noted as it left it ([`Slots::take_made`]).
    pub fn grant(&self, index: usize, want: &Want, left: &mut Left) -> Result<bool, Refused> {
        let Some(opening) = self.lock().clone() else { return Err(Refused::Changed) };
        let (Some(Some(path)), Some(slot)) = (opening.paths.get(index), opening.files.get(index)) else { return Ok(true) };
        #[cfg(test)]
        self.at(super::storage::At::Granting);
        drives::wait_if_silenced(path);
        // One open already, as after a Pause, is only looked at, beside the writes under way: whether it's still a file
        // it can be.
        if let Opened::Open(file) = &*waiting(|| slot.try_read())? {
            let Some(meta) = file.at_its_path() else { return Err(there(path)) };
            let facts = self.facts(index, &meta, want, Noted::Same);
            return if gate::grant(&gate::Opened { gone: false, ..facts }) == Grant::Theirs { Err(Refused::Theirs) } else { Ok(true) };
        }
        let mut slot = waiting(|| slot.try_write())?;
        // Only once it's locked: till then a write of librqbit's can have it, which a hand-on is to wait for.
        let _at = AtGrant::of(&self.granting, index);
        // The file the check read, gone from its path since, leaves nothing there, as one not there as it
        // was opened: a file of the person's that goes leaves the torrent to download its own (rule 3);
        // one a note names went, and isn't made again (#757).
        if matches!(&*slot, Opened::Closed(Some(_))) && std::fs::symlink_metadata(path).is_err() {
            *slot = Opened::Closed(None);
        }
        let fail = |e: std::io::Error| Refused::Failed(format!("{path:?}: {e}"));
        let closed = |file| Opened::Closed(self.file(path, file, true).ok());
        let (file, made_now) = match &*slot {
            // Nothing there as it was opened: made, unless a note names a file (`gate::may`'s Make rows).
            // Something there since is another file.
            Opened::Closed(None) if make(want) != May::Allow => {
                return Err(if std::fs::symlink_metadata(path).is_err() { Refused::Gone } else { there(path) });
            }
            Opened::Closed(None) => {
                #[cfg(test)]
                self.at(super::storage::At::Making);
                match made(path, want) {
                    Ok(file) => {
                        #[cfg(test)]
                        self.at(super::storage::At::Made);
                        if let Err(e) = self.granted_made(&opening, index, &file, want) {
                            *slot = closed(file);
                            return Err(fail(e));
                        }
                        (Arc::new(file), true)
                    }
                    Err(e) if matches!(fs::why(&e), Some(Why::Taken | Why::Link)) => return Err(there(path)),
                    Err(e) => return Err(Refused::Failed(format!("making {path:?}: {e}"))),
                }
            }
            Opened::Open(file) => return if file.is_at_its_path() { Ok(true) } else { Err(there(path)) },
            Opened::Closed(Some(file)) if !file.is_at_its_path() => return Err(there(path)),
            // Not the file the check read any more: the check is due again.
            Opened::Closed(Some(file)) => match file.open() {
                Ok(handle) => (handle, false),
                Err(e) if super::in_use::not_it(&e) => return Err(there(path)),
                Err(e) => return Err(fail(e)),
            },
            Opened::HandedOn => unreachable!("never in a slot"),
        };
        let meta = fs::opened(&file).map_err(fail)?;
        let noted = notes::noted(want.noted.as_ref(), Some(&Identity::of(&meta)));
        let facts = self.facts(index, &meta, want, noted);
        let facts = gate::Opened { made_now, cut: facts.cut && !made_now, ..facts };
        // Whether it was edited in place since it was noted: its note as it was is what the next start finds the edit by
        // (rule 10). One changed since the look a stopped torrent's grant went by is left to the next look.
        let edited = noted == Noted::Same && changed_since_noted(noted, want.noted.and_then(|n| n.kept), Some(&stamp(&meta)));
        if edited && want.at_rest {
            return Err(Refused::Busy);
        }
        // Only the torrent's own is written (`lifecycle::gate::grant`), and only now asked for.
        let granted = gate::grant(&facts);
        let to_write = match granted {
            Grant::Write | Grant::Adopt if made_now => Ok(Some(file.clone())),
            Grant::Write | Grant::Adopt => to_write(&file, path, want.whole && !self.parts.has(index)),
            Grant::Read => Ok(None),
            Grant::Missing => Err(Refused::NotItsOwn),
            Grant::Theirs => Err(Refused::Theirs),
        };
        let file = match to_write {
            Ok(Some(writes)) => writes,
            // The file the check read stays as it is; one made now is kept, read only.
            Ok(None) | Err(_) if !made_now => return to_write.map(|_| true),
            Ok(None) => {
                *slot = Opened::Closed(Some(unshared(file).and_then(|f| self.file(path, f, true)).map_err(fail)?));
                return Ok(true);
            }
            Err(refused) => {
                *slot = Opened::Closed(unshared(file).and_then(|f| self.file(path, f, true)).ok());
                return Err(refused);
            }
        };
        // The torrent's once it writes it: noted as made.
        if granted == Grant::Adopt {
            self.granted_made(&opening, index, &file, want).map_err(fail)?;
        }
        // Its time stays, so its note does. One whole but for pieces it shares may be the person's, only checked.
        // `complete` is an estimate: a file shorter than the torrent's surely lacks bytes.
        if !want.complete || meta.len() < want.size {
            crate::platform::mark_downloaded(&file);
        }
        // Whether Phantom changes it here: then its note is to keep it as it is after, however this ends.
        let changes = !edited && (meta.len() < want.size || self.parts.has(index));
        #[cfg(test)]
        self.at(super::storage::At::Growing);
        let written = loop {
            let step = want.asked.keep(|| ()).and_then(|()| self.step(index, &file, path, want));
            left.begun = true;
            if !matches!(step, Ok(false)) || left.over() {
                break step;
            }
        };
        if changes {
            self.record(Some(&opening), index, &file, want.tick);
        }
        // Looked at once it's written: one that was empty has the inode it keeps (`storage::lasting`).
        let file = unshared(file).and_then(|f| self.file(path, f, true)).map_err(fail)?;
        #[cfg(test)]
        if written.is_ok() {
            self.at(super::storage::At::Grown);
        }
        *slot = if matches!(written, Ok(true)) { Opened::Open(file) } else { Opened::Closed(Some(file)) };
        written.map_err(fail)
    }

    /// What the gate reads of file `index`, there before, as it's found (`meta`), its note saying `noted` of it.
    fn facts(&self, index: usize, meta: &fs::Metadata, want: &Want, noted: Noted) -> gate::Opened {
        let must = notes::must_hold(want.noted.as_ref(), noted, &stamp(meta), want.had, want.shared, || self.parts.bytes(index));
        gate::Opened {
            len: meta.len(),
            size: want.size,
            linked: meta.nlink() > 1,
            complete: want.complete,
            made_now: false,
            noted,
            gone: want.gone,
            cut: meta.len() < must,
        }
    }

    /// One step of lengthening a granted file `index`, open as `file` at `path`, to its size, then of writing what was
    /// kept of it into it: whether nothing is left. Given up meanwhile, bytes written into it still are kept no
    /// more, if it's the one at its path: a drive too slow for its grant would be given them again at each.
    fn step(&self, index: usize, file: &std::fs::File, path: &Path, want: &Want) -> std::io::Result<bool> {
        if !super::storage::grow_some(file, path, want.size)? {
            // The sync after the kept bytes would wait for all of the zeros.
            if self.parts.has(index) {
                crate::platform::sync(file)?;
            }
            return Ok(false);
        }
        self.parts.write_some(index, file, || want.asked.keep(|| ()).is_ok() || is_at(file, path))
    }

    /// File `index`, just made for a grant, or found empty and taken by it: to be noted Made. If the grant was given
    /// up it stays empty, which a torrent added anew may take (rule 2).
    fn granted_made(&self, opening: &Arc<Opening>, index: usize, file: &std::fs::File, want: &Want) -> std::io::Result<()> {
        // Before its first byte, as from then on it isn't empty: the one step a grant given up is refused at.
        // Recorded all the same: a torrent that goes on without it (it was set Off) is to know its own file.
        self.record(Some(opening), index, file, want.tick);
        want.asked.keep(|| ())?;
        #[cfg(test)]
        self.at(super::storage::At::Lasting);
        let _ = super::storage::made_to_download(file, want.size);
        // And after it, which can change its inode (`storage::lasting`): given up meanwhile or not, as another
        // than it is it would be taken for a person's.
        self.record(Some(opening), index, file, want.tick);
        Ok(())
    }

    /// File `index` is as Phantom just left it, open as `file`: to be noted so ([`Slots::take_made`]). Not one a grant
    /// of `opening` left once the torrent's files were opened anew: it was removed, and added again since, maybe to
    /// another folder, so its files are others.
    fn record(&self, opening: Option<&Arc<Opening>>, index: usize, file: &std::fs::File, tick: Option<Duration>) {
        let Some(made) = Made::of(file, tick) else { return };
        // Locked till it's recorded: what's recorded before an add is dropped as that ends (`Actor::add_finished`).
        let now = self.lock();
        if opening.is_none_or(|opening| now.as_ref().is_none_or(|now| Arc::ptr_eq(now, opening))) {
            self.made.lock().unwrap_or_else(PoisonError::into_inner).insert(index, made);
        }
    }

    /// File `index`, of `size` bytes in the torrent, just made at its path by Phantom: to be noted Made.
    pub fn was_made(&self, index: usize, file: &std::fs::File, size: u64) {
        // One that can't be (a full disk) stays empty, as its note has it.
        let _ = super::storage::made_to_download(file, size);
        // Its time isn't kept: it's written into next.
        self.record(None, index, file, None);
    }

    /// The files made, lengthened or given their kept bytes since this was last asked, by index.
    pub fn take_made(&self) -> BTreeMap<usize, Made> {
        std::mem::take(&mut *self.made.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Which file each is that's open now, read or written, by index; `None`: none was there as it
    /// was opened (or it was let go of since). Waits for none: one being written or made now, and
    /// padding, are left out.
    pub fn identities(&self) -> BTreeMap<usize, Option<Identity>> {
        let mut files = BTreeMap::new();
        self.each(|index, path, file| {
            let Ok(opened) = file.try_read() else { return };
            match &*opened {
                // The file it opened, wherever it is now: another at its path since is the grant's to find
                // (`Refused::Changed`).
                Opened::Open(f) | Opened::Closed(Some(f)) => {
                    files.insert(index, Some(f.is()));
                }
                Opened::Closed(None) if path.is_some() => {
                    files.insert(index, None);
                }
                Opened::Closed(None) | Opened::HandedOn => {}
            }
        });
        files
    }

    /// `f` of each file, by index, with its path: one being written now is locked.
    pub fn each(&self, mut f: impl FnMut(usize, Option<&Path>, &RwLock<Opened>)) {
        let Some(opening) = self.lock().clone() else { return };
        for (index, (path, file)) in opening.paths.iter().zip(&opening.files).enumerate() {
            f(index, path.as_deref(), file);
        }
    }

    /// Runs `f` while every file is in use, as by a read or a write of librqbit's.
    #[cfg(test)]
    pub fn in_use(&self, f: impl FnOnce()) {
        let opening = self.lock().clone();
        let held: Vec<_> = opening.iter().flat_map(|o| &o.files).map(|file| file.read().unwrap()).collect();
        f();
        drop(held);
    }

    /// Runs `f` while every file is read, as by reads of librqbit's under way: each opened, its handle held.
    #[cfg(test)]
    pub fn reading(&self, f: impl FnOnce()) {
        let _using = self.using();
        let opening = self.lock().clone();
        let files: Vec<Arc<File>> = opening
            .iter()
            .flat_map(|o| &o.files)
            .filter_map(|file| match &*file.read().unwrap() {
                Opened::Open(f) | Opened::Closed(Some(f)) => Some(f.clone()),
                Opened::Closed(None) | Opened::HandedOn => None,
            })
            .collect();
        let held: Vec<_> = files.iter().map(|f| f.open().unwrap()).collect();
        f();
        drop(held);
    }

    /// How many of its files are held open now.
    #[cfg(test)]
    pub fn held_open(&self) -> usize {
        self.handles.held()
    }

    /// How many wait for its files to be let go of now ([`Slots::let_go`]).
    #[cfg(test)]
    pub fn letting_go(&self) -> usize {
        self.handles.waiting()
    }

    /// Runs `f` while every file is being written, as by a write of librqbit's: nothing else can look
    /// at one meanwhile.
    #[cfg(test)]
    pub fn writing(&self, f: impl FnOnce()) {
        let opening = self.lock().clone();
        let held: Vec<_> = opening.iter().flat_map(|o| &o.files).map(|file| file.write().unwrap()).collect();
        f();
        drop(held);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Arc<Opening>>> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What a file must be to be [granted](Slots::grant).
pub(super) struct Want {
    /// Its length in the torrent.
    pub size: u64,
    /// Whether librqbit has all of it, but what its pieces share with other files.
    pub complete: bool,
    /// Whether librqbit has all of it, those too.
    pub whole: bool,
    /// The torrent's destination: a file made is made with its folders from there down, never it.
    pub destination: PathBuf,
    /// The file its note names (#374): the only one at its path it may write, but for an empty one
    /// where there's no note. None: no note.
    pub noted: Option<Note>,
    /// A file the torrent gets that a note names is gone from its path: none is made or written
    /// (`gate::File::gone`, #864).
    pub gone: bool,
    /// How much Phantom had of it (`disk::Expected`): one shorter was cut.
    pub had: u64,
    /// Its bytes in pieces it shares with other files.
    pub shared: u64,
    /// How coarse its file system's times are, if that's known.
    pub tick: Option<Duration>,
    /// Whether its grant is still wanted.
    pub asked: Arc<Asked>,
    /// Only what's kept aside of it is written, and librqbit isn't to run: not into one changed since it was noted.
    pub at_rest: bool,
}

/// What the actor knows of a torrent as it asks for its files to be granted ([`Storage::grant`]):
/// the gate decides from it, per file, what a [`Want`] says, so the rule of when a file is complete
/// is the gate's. Owned, to go to the drive's thread.
///
/// [`Storage::grant`]: super::storage::Storage::grant
pub(super) struct Granting {
    /// Each file's length, and whether it's padding (never granted).
    files: Vec<(u64, bool)>,
    /// Each file's bytes in pieces it shares with other files, by index.
    shared: Vec<u64>,
    /// The bytes librqbit says it has of each file, by index.
    progress: Vec<u64>,
    destination: PathBuf,
    /// Which file at each path is the torrent's, by index.
    noted: BTreeMap<usize, Note>,
    /// How much was had of each file, by index, as a look at them counts it.
    pub had: BTreeMap<usize, u64>,
    /// How coarse the times of the destination's file system are, if that's known.
    pub tick: Option<Duration>,
    /// Whether the grant is still wanted.
    pub asked: Arc<Asked>,
    /// Whether the torrent stays stopped after it ([`Want::at_rest`]).
    pub at_rest: bool,
}

/// How far the slices of a grant have come.
#[derive(Default)]
pub(super) struct Granted {
    /// The files looked at for one a note names that's gone (#864): those up to this index.
    looked: Option<usize>,
    /// Whether one was: nothing is made or written from then on (`gate::File::gone`).
    gone: bool,
    /// The files, and stubs, opened to write, made or refused, by index.
    done: BTreeSet<usize>,
    /// Why each file that wasn't granted: any ends the grant with its slice.
    pub refused: Vec<(usize, Refused)>,
    /// The same of its stubs, which stops nothing.
    pub stubs_refused: Vec<(usize, Refused)>,
}

impl Granted {
    /// Files are asked for that no slice was asked for before: a note of theirs is looked at too.
    pub fn widen(&mut self) {
        self.looked = None;
    }

    /// Whether file `index` was looked at, or granted, by a slice before.
    fn seen(&self, index: usize) -> bool {
        self.done.contains(&index) || self.looked.is_some_and(|looked| index <= looked)
    }
}

/// How long a slice still looks at files and grants them: one at least.
pub(super) struct Left {
    /// None: without end.
    until: Option<Instant>,
    begun: bool,
}

impl Left {
    pub fn of(slice: Duration) -> Self {
        Self { until: Instant::now().checked_add(slice), begun: false }
    }

    fn over(&self) -> bool {
        self.begun && self.until.is_some_and(|until| Instant::now() >= until)
    }
}

impl Granting {
    pub fn of(info: &Info, progress: Vec<u64>, destination: PathBuf, notes: &BTreeMap<usize, Note>) -> Self {
        Self {
            files: info.files.iter().map(|f| (f.len, f.padding)).collect(),
            shared: info.shared_bytes(),
            progress,
            destination,
            noted: notes.clone(),
            had: BTreeMap::new(),
            tick: None,
            asked: Arc::default(),
            at_rest: false,
        }
    }

    /// File `index`'s [`Want`]; none for padding or a file the torrent hasn't. A file is complete if
    /// librqbit has all of it but what its pieces share with other files (a hard link to a file
    /// that's complete but for them still seeds). What was had of it isn't its `stub`'s.
    fn want(&self, index: usize, gone: bool, stub: bool) -> Option<Want> {
        let &(size, padding) = self.files.get(index)?;
        (!padding).then(|| Want {
            size,
            complete: self.progress.get(index).is_some_and(|had| had + self.shared[index] >= size),
            whole: self.progress.get(index).is_some_and(|had| *had >= size),
            destination: self.destination.clone(),
            noted: self.noted.get(&index).copied(),
            gone,
            had: self.had.get(&index).copied().filter(|_| !stub).unwrap_or(0),
            shared: if stub { 0 } else { self.shared[index] },
            tick: self.tick,
            asked: self.asked.clone(),
            at_rest: self.at_rest,
        })
    }

    /// Goes on granting `files` on `slots` from where `so_far` has it, then those of the torrent's `stubs` (each at
    /// its path) that are there, while there's time `left`: whether every one is granted or refused by now. First it
    /// looks, at each file a note names once, whether one is gone from its path (#864): none of `files` is made or
    /// written from then on. Those looks take the slice's time as a grant does, and the next slice goes on after the
    /// last. Each later slice looks at one such file again before it makes any: another folder at the destination by
    /// then has none of them. On the drive's thread.
    pub fn grant(
        &self,
        slots: &Slots,
        files: &BTreeSet<usize>,
        stubs: &BTreeMap<usize, PathBuf>,
        so_far: &mut Granted,
        left: &mut Left,
    ) -> bool {
        let noted = |i: usize| self.noted.contains_key(&i);
        let over = |left: &Left| left.over() || self.asked.keep(|| ()).is_err();
        let again = files.iter().rev().copied().find(|i| noted(*i) && so_far.seen(*i));
        if !so_far.gone
            && let Some(again) = again
            && slots.nothing_at(again)
        {
            so_far.gone = true;
            // Granted before, it isn't asked for again: this says so.
            if so_far.done.contains(&again) {
                so_far.refused.push((again, Refused::Gone));
            }
        }
        for &i in files.range(so_far.looked.map_or(0, |looked| looked + 1)..) {
            if so_far.gone {
                break;
            }
            if over(left) {
                return false;
            }
            if noted(i) {
                so_far.gone = slots.nothing_at(i);
                left.begun = true;
            }
            so_far.looked = Some(i);
        }
        // Only one its storage has at its stub: any other was stubbed since its files were opened, and granting it would
        // make a file at its own path (rule 6).
        let stubs = stubs.iter().filter(|(i, path)| slots.has_at(**i, path)).map(|(&i, path)| (i, Some(path)));
        for (i, stub) in files.iter().map(|&i| (i, None)).chain(stubs) {
            if so_far.done.contains(&i) {
                continue;
            }
            if over(left) {
                return false;
            }
            let there = stub.is_none_or(|path| super::files::stamp(path).is_some());
            let want = self.want(i, so_far.gone && stub.is_none(), stub.is_some()).filter(|_| there);
            match want.map(|want| slots.grant(i, &want, left)) {
                Some(Ok(false)) => return false,
                Some(Err(why)) if stub.is_some() => so_far.stubs_refused.push((i, why)),
                Some(Err(why)) => so_far.refused.push((i, why)),
                Some(Ok(true)) | None => {}
            }
            so_far.done.insert(i);
            left.begun = true;
        }
        true
    }
}

/// Why a file isn't [granted](Slots::grant).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Refused {
    /// Another file is at its path than the one the check read, or one where none was, or none where one
    /// is open: the check is due again.
    Changed,
    /// Something other than a file is at its path, or a file it gets that a note names is gone, so
    /// none is written (#864). A size check finds it Missing files.
    NotItsOwn,
    /// The file at its path isn't the torrent's own (#374): no note names it and it isn't empty, it's
    /// longer than the torrent's or shorter than what was had of it (#903), or it's a hard link while incomplete. Its files don't match.
    Theirs,
    /// It couldn't be opened, made or written into.
    Failed(String),
    /// It's being written, as on a disk that doesn't answer: asked again later.
    Busy,
    /// A note names the file at its path, and nothing is there: gone since it was noted, it isn't made
    /// again (#757, ADR 0014). A size check finds it Missing files.
    Gone,
}

/// While it's there, a grant has a file locked ([`Slots::granting`]).
struct AtGrant<'a>(&'a AtomicUsize);

impl<'a> AtGrant<'a> {
    fn of(granting: &'a AtomicUsize, index: usize) -> Self {
        granting.store(index + 1, Ordering::SeqCst);
        Self(granting)
    }
}

impl Drop for AtGrant<'_> {
    fn drop(&mut self) {
        self.0.store(0, Ordering::SeqCst);
    }
}

/// How long a grant waits for a file being written: well within what a drive is waited for
/// ([`drives::PATIENCE`]).
const BUSY_FOR: Duration = Duration::from_millis(500);

/// The lock `lock` takes, once it's free within [`BUSY_FOR`].
fn waiting<G>(lock: impl Fn() -> std::sync::TryLockResult<G>) -> Result<G, Refused> {
    let until = std::time::Instant::now() + BUSY_FOR;
    loop {
        match lock() {
            Ok(guard) => return Ok(guard),
            Err(std::sync::TryLockError::Poisoned(p)) => return Ok(p.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) if std::time::Instant::now() < until => {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Err(std::sync::TryLockError::WouldBlock) => return Err(Refused::Busy),
        }
    }
}

/// File `path`, not there when the check read the torrent, made now for writing: never over what's
/// there since, nor through a link. Its folders too, from `want.destination` down.
fn made(path: &Path, want: &Want) -> std::io::Result<std::fs::File> {
    want.asked.keep(|| ())?;
    super::storage::make_folders(&want.destination, path.parent().unwrap_or(path)).map_err(std::io::Error::other)?;
    want.asked.keep(|| ())?;
    std::fs::OpenOptions::new().read(true).write(true).create_new(true).open_no_follow(path)
}

/// `file`, at `path`, opened for writing too. None: it may only be read (a read-only drive or file, #1157),
/// which is enough to seed one that's `whole`.
fn to_write(file: &std::fs::File, path: &Path, whole: bool) -> Result<Option<Arc<std::fs::File>>, Refused> {
    let writes = super::storage::open_to_write(path);
    if !is_at(file, path) {
        return Err(there(path));
    }
    match writes {
        Ok(writes) if same(file, &writes) => Ok(Some(Arc::new(writes))),
        Ok(_) => Err(Refused::Changed),
        Err(e) if whole && fs::why(&e) == Some(Why::Denied) => Ok(None),
        Err(e) => Err(Refused::Failed(format!("{path:?}: {e}"))),
    }
}

/// `file`, held by none else: one just made, or opened for writing, which nothing else has yet.
fn unshared(file: Arc<std::fs::File>) -> std::io::Result<std::fs::File> {
    Arc::try_unwrap(file).or_else(|file| file.try_clone())
}

fn stamp(meta: &fs::Metadata) -> Stamp {
    Stamp { inode: meta.ino(), len: meta.len(), modified: meta.modified().ok() }
}

/// Whether both are the same file.
fn same(a: &std::fs::File, b: &std::fs::File) -> bool {
    matches!((fs::opened(a), fs::opened(b)), (Ok(a), Ok(b)) if (a.dev(), a.ino()) == (b.dev(), b.ino()))
}

/// Whether `file` is what's at `path` now: the same file, not a link to it.
fn is_at(file: &std::fs::File, path: &Path) -> bool {
    match (fs::opened(file), fs::symlink_metadata(path)) {
        (Ok(open), Ok(there)) => there.is_file() && (open.dev(), open.ino()) == (there.dev(), there.ino()),
        _ => false,
    }
}

/// Whether the gate lets a file be made where nothing was as it was opened, for `want`.
fn make(want: &Want) -> May {
    let note = if want.noted.is_some() { Noted::Differs } else { Noted::None };
    gate::may(Act::Make, &gate::File { note, at: There::Nothing, gone: want.gone })
}

/// Why a file that isn't the one at `path` is refused: another file there, or none where one is open,
/// is checked again; something else is the size check's.
fn there(path: &Path) -> Refused {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => Refused::Changed,
        Ok(_) => Refused::NotItsOwn,
        Err(_) => Refused::Changed,
    }
}

/// A storage's handle of its torrent's files; the default one is of none.
#[derive(Default)]
pub(super) struct Handle {
    slots: Arc<Slots>,
    paths: Paths,
    /// Weak: a handle that was handed on keeps no file open.
    opening: Weak<Opening>,
    number: u64,
}

impl Handle {
    /// `f` of file `index`, which nothing closes or makes meanwhile: its path, and how it's open.
    pub fn read<T>(&self, index: usize, f: impl FnOnce(Option<&Path>, &Opened) -> Result<T>) -> Result<T> {
        let path = self.path(index)?;
        if let Some(opening) = self.opening() {
            let file = opening.waits(|| opening.files[index].read().unwrap());
            // Asked again with the file locked: a hand-on since waits for this one, or is seen here.
            if opening.is_held_by(self) {
                return f(path, &file);
            }
        }
        f(path, &Opened::HandedOn)
    }

    /// `f` of file `index`, which nothing else reads or writes meanwhile.
    pub fn change<T>(&self, index: usize, f: impl FnOnce(Option<&Path>, &mut Opened) -> Result<T>) -> Result<T> {
        let path = self.path(index)?;
        if let Some(opening) = self.opening() {
            let mut file = opening.waits(|| opening.files[index].write().unwrap());
            if opening.is_held_by(self) {
                return f(path, &mut file);
            }
        }
        bail!("file {index} was handed on")
    }

    /// A new handle, which has the files from now on. One of a handle that no longer has them has none
    /// either: a check that ends after its torrent was taken out takes nothing from the storage after.
    /// It waits for the writes under way, on the drive's thread and so for at most [`drives::PATIENCE`]:
    /// past that the drive is silent, and nothing starts or is granted there, until they end.
    pub fn hand_on(&self, destination: &Path) -> Handle {
        let next = |opening, number| Handle { slots: self.slots.clone(), paths: self.paths.clone(), opening, number };
        let Some(opening) = self.opening() else { return next(Weak::new(), 0) };
        let number = self.number + 1;
        if opening.holder.compare_exchange(self.number, number, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return next(Weak::new(), 0);
        }
        let next = next(Arc::downgrade(&opening), number);
        // Each write that found this handle having the files holds its file's lock; a read holds none. Once
        // they end, every file is let go of (`File::rest`), until the torrent runs again: unless it runs again
        // first. Always on the drive's thread, never the caller's (the actor's, at a Pause and at the stop): a
        // close can hang on a drive that doesn't answer (#835). Waited for only with a write under way, and
        // then for at most `drives::PATIENCE` (#1116).
        // A file a grant has locked isn't written by librqbit: that's on the drive's thread too, so it's over before
        // the let-go runs there, and the caller needn't wait for it (#1407).
        let granted = |file: usize| self.slots.granting.load(Ordering::SeqCst) == file + 1;
        let locked = |file: &RwLock<Opened>| matches!(file.try_write(), Err(std::sync::TryLockError::WouldBlock));
        let busy = opening.files.iter().enumerate().any(|(i, file)| locked(file) && !granted(i));
        let woken = self.slots.handles.woken();
        // With a write under way, each file's own lock waits for it to end. With none, none can begin through
        // the old handle: a read lock leaves the actor's looks (`Slots::identities`, which only try) their file as
        // this runs beside them.
        let rest = move |file: usize| {
            let Some(file) = opening.files.get(file) else { return false };
            let rest = |opened: &Opened| {
                if let Opened::Open(f) | Opened::Closed(Some(f)) = opened {
                    f.rest_unless_woken_since(woken);
                }
            };
            match busy {
                true => rest(&opening.waits(|| file.write().unwrap_or_else(PoisonError::into_inner))),
                false => rest(&opening.waits(|| file.read().unwrap_or_else(PoisonError::into_inner))),
            }
            true
        };
        let mut files = 0..;
        let mut next_rests = move || files.next().is_some_and(&rest);
        match busy {
            true => drop(drives::ask_in_turn(destination, move || while next_rests() {})),
            // One by one: many files on a slow drive would make it seem silent to what's asked of it meanwhile.
            false => drives::tell_each(destination, next_rests),
        }
        next
    }

    /// Whether another handle has the files now: its torrent was taken out of librqbit, or its check is over.
    #[cfg(test)]
    pub fn is_handed_on(&self) -> bool {
        self.opening().is_none()
    }

    fn path(&self, index: usize) -> Result<Option<&Path>> {
        Ok(self.paths.get(index).with_context(|| format!("no file {index}"))?.as_deref())
    }

    /// Lets go of the files it has on the drive `destination` is on, waiting for none of it: its storage is
    /// dropped without a hand-on (librqbit dropped the torrent unpaused, #1189), and a close can hang on a
    /// drive that doesn't answer (#835), so none runs on the dropping thread, which can be the actor's. No
    /// write is under way through a storage being dropped: this is a hand-on's let-go with none
    /// ([`drives::tell`]). They're no longer what's open now, at once; each is let go of there
    /// ([`File::rest`]), so a look under way that's the last to hold them closes nothing as it ends.
    pub fn drop_on(&self, destination: &Path) {
        let Some(opening) = self.opening() else { return };
        let closed = self.slots.lock().take_if(|now| Arc::ptr_eq(now, &opening));
        drives::tell(destination, move || {
            for file in &opening.files {
                // Taken out of its slot first: closed with the slot free.
                let f = match &*opening.waits(|| file.read().unwrap_or_else(PoisonError::into_inner)) {
                    Opened::Open(f) | Opened::Closed(Some(f)) => Some(f.clone()),
                    Opened::Closed(None) | Opened::HandedOn => None,
                };
                if let Some(f) = f {
                    f.rest();
                }
            }
            drop((closed, opening));
        });
    }

    /// Whether it has the files still.
    pub fn has_them(&self) -> bool {
        self.opening().is_some()
    }

    /// What's open, while this handle has it.
    fn opening(&self) -> Option<Arc<Opening>> {
        self.opening.upgrade().filter(|opening| opening.is_held_by(self))
    }
}

impl Opening {
    fn is_held_by(&self, handle: &Handle) -> bool {
        self.holder.load(Ordering::SeqCst) == handle.number
    }

    /// `lock()`, a file's lock: counted in [`Opening::waiting`] while it waits, in tests.
    fn waits<G>(&self, lock: impl FnOnce() -> G) -> G {
        #[cfg(test)]
        self.waiting.fetch_add(1, Ordering::SeqCst);
        let guard = lock();
        #[cfg(test)]
        self.waiting.fetch_sub(1, Ordering::SeqCst);
        guard
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let Some(opening) = self.opening() else { return };
        let mut now = self.slots.lock();
        let closed = now.take_if(|now| Arc::ptr_eq(now, &opening));
        drop(now);
        // Closed with `now` free: `opening` is the last of it, but for a probe under way, which closes
        // it as it ends.
        drop((closed, opening));
    }
}

#[cfg(test)]
mod tests {
    use crate::platform::fs::FileExt;
    use std::sync::mpsc;

    use super::super::storage::open_on;
    use super::*;

    struct Dir(tempfile::TempDir);

    /// Waits up to 10 seconds until `n` threads wait for a lock of the files `handle` had: whether
    /// they did. It doesn't panic, so the threads waiting are let go before the test fails.
    fn waiting_for_locks(handle: &Handle, n: usize) -> bool {
        let opening = handle.opening.upgrade().expect("it has the files");
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while opening.waiting.load(Ordering::SeqCst) < n {
            if std::time::Instant::now() > until {
                return false;
            }
            std::thread::yield_now();
        }
        true
    }

    /// Whether a writer is queued on file `index`: a read of it is refused.
    fn queued(slots: &Slots, index: usize) -> bool {
        let mut queued = false;
        slots.each(|i, _, file| queued |= i == index && file.try_read().is_err());
        queued
    }

    impl Dir {
        fn new() -> Self {
            let dir = Self(tempfile::tempdir().unwrap());
            for name in ["a", "b"] {
                std::fs::write(dir.path(name), [0; 8]).unwrap();
            }
            dir
        }

        fn path(&self, name: &str) -> PathBuf {
            self.0.path().join(name)
        }

        /// Opened as a storage's `init` does: files 0 and 1.
        fn open(&self, slots: &Arc<Slots>) -> Handle {
            let file = |path: &Path| std::fs::File::options().read(true).write(true).open(path).unwrap();
            let opened = |path: &Path| Opened::Open(slots.file(path, file(path), true).unwrap());
            slots.open(["a", "b"].map(|name| (Some(self.path(name)), opened(&self.path(name)))).into())
        }
    }

    /// Waits until what was handed to the drive `at` is on is done: its thread runs it in turn.
    fn settled(at: &Path) {
        drives::ask_in_turn(at, || ()).expect("its drive answers");
    }

    /// Writes `byte` at the start of file `index`: whether the handle has the file.
    fn write(handle: &Handle, index: usize, byte: u8) -> bool {
        let wrote = handle.read(index, |_, opened| match opened {
            Opened::Open(file) => Ok(Some(file.open()?.write_all_at(&[byte], 0).map(|()| true)?)),
            Opened::Closed(_) => Ok(Some(false)),
            Opened::HandedOn => Ok(None),
        });
        let changes = handle.change(index, |_, _| Ok(())).is_ok();
        let wrote = wrote.unwrap();
        assert_eq!(wrote.is_some(), changes, "had to change as it is to read");
        wrote == Some(true)
    }

    /// librqbit's `take` as a check ends or at a pause: a write under way, in whichever file, ends
    /// first, as it would have; nothing is written through the old handle from then on.
    #[test]
    fn handing_on_waits_for_the_write_under_way_and_ends_the_old_handle() {
        for index in [0, 1] {
            let (dir, slots) = (Dir::new(), Arc::new(Slots::default()));
            let path = dir.path(["a", "b"][index]);
            let old = dir.open(&slots);
            let (begun_tx, begun) = mpsc::channel();
            let (go, go_rx) = mpsc::channel::<()>();
            let (next_tx, next) = mpsc::channel();
            std::thread::scope(|s| {
                // Longer than it takes on a loaded machine: the hand-on waits it out.
                let long = drives::Patience { wait: Duration::from_secs(60), unavailable_after: Duration::from_secs(60) };
                let patience = drives::silence(dir.0.path(), long);
                patience.answers(true);
                let (old, at) = (&old, dir.0.path());
                s.spawn(move || {
                    old.read(index, |_, opened| {
                        begun_tx.send(()).unwrap();
                        go_rx.recv().unwrap();
                        let Opened::Open(file) = opened else { panic!("handed on under a write") };
                        Ok(file.open()?.write_all_at(&[7], 0)?)
                    })
                    .unwrap();
                });
                begun.recv().unwrap();
                s.spawn(move || {
                    let _patience = patience;
                    next_tx.send(old.hand_on(at)).unwrap()
                });
                // `waiting` counts before the writer is queued: wait until the file refuses a read.
                waiting_for_locks(old, 1);
                let until = std::time::Instant::now() + Duration::from_secs(10);
                while !queued(&slots, index) && std::time::Instant::now() < until {
                    std::thread::yield_now();
                }
                // Waiting for the write, or (the bug) handed on already.
                let early = next.try_recv();
                // A probe waits for neither.
                let (probed_tx, probed) = mpsc::channel();
                s.spawn(move || {
                    let mut busy = Vec::new();
                    slots.each(|i, _, file| busy.extend(file.try_read().is_err().then_some(i)));
                    probed_tx.send(busy).unwrap();
                });
                let probed = probed.recv_timeout(Duration::from_secs(10));
                go.send(()).unwrap();
                assert!(early.is_err(), "handed on with a write of file {index} under way");
                assert_eq!(probed.expect("a probe waits for nothing"), [index], "waited for");
            });
            let new = next.recv().unwrap();
            assert_eq!(std::fs::read(&path).unwrap()[0], 7, "the write under way ended as it would have");
            assert!(!write(&old, index, 8) && write(&new, index, 9), "only the new handle has the files");
            assert_eq!(std::fs::read(&path).unwrap()[0], 9);
        }
    }

    /// #1116: a write its disk never answers holds up a hand-on only so long, and the drive is silent till
    /// it ends, though the question it was stuck on before has been answered by then.
    #[test]
    fn a_write_that_hangs_keeps_its_drive_silent_not_the_hand_on_waiting() {
        for stuck in [false, true] {
            let (dir, slots) = (Dir::new(), Arc::new(Slots::default()));
            let old = dir.open(&slots);
            let (begun_tx, begun) = mpsc::channel();
            let (go, go_rx) = mpsc::channel::<()>();
            let (answer, answers) = mpsc::channel::<()>();
            std::thread::scope(|s| {
                let old = &old;
                s.spawn(move || {
                    old.read(0, |_, _| {
                        begun_tx.send(()).unwrap();
                        let _ = go_rx.recv();
                        Ok(())
                    })
                });
                begun.recv().unwrap();
                if stuck {
                    assert!(drives::ask(dir.0.path(), move || answers.recv().is_err()).is_err());
                }
                let (handed_tx, handed) = mpsc::channel();
                let at = dir.0.path();
                s.spawn(move || handed_tx.send(old.hand_on(at)));
                let new = handed.recv_timeout(Duration::from_secs(10));
                drop(answer);
                let silent = drives::ask(at, || ()).is_err();
                go.send(()).unwrap();
                let new = new.expect("handed on");
                assert!(silent, "the write's still under way");
                let until = std::time::Instant::now() + Duration::from_secs(10);
                while drives::ask(at, || ()).is_err() {
                    assert!(std::time::Instant::now() < until, "answers once it ends");
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(!write(old, 0, 8) && write(&new, 0, 9));
            });
        }
    }

    /// One that waits for its file as its handle is handed on, behind another under way: it's late too.
    #[test]
    fn a_write_still_waiting_for_its_file_at_a_hand_on_is_refused() {
        let (dir, slots) = (Dir::new(), Arc::new(Slots::default()));
        let old = dir.open(&slots);
        let (begun_tx, begun) = mpsc::channel();
        let (go, go_rx) = mpsc::channel::<()>();
        let long = drives::Patience { wait: Duration::from_secs(60), unavailable_after: Duration::from_secs(60) };
        let patience = drives::silence(dir.0.path(), long);
        patience.answers(true);
        std::thread::scope(|s| {
            let old = &old;
            s.spawn(move || {
                old.change(0, |_, _| {
                    begun_tx.send(()).unwrap();
                    go_rx.recv().unwrap();
                    Ok(())
                })
                .unwrap()
            });
            begun.recv().unwrap();
            let reading = s.spawn(|| old.read(0, |_, opened| Ok(matches!(opened, Opened::HandedOn))).unwrap());
            let changing = s.spawn(|| old.change(0, |_, _| Ok(())).is_err());
            // Both wait for the file, then the hand-on too.
            let both = waiting_for_locks(old, 2);
            let next = s.spawn(|| old.hand_on(dir.0.path()));
            let all = both && waiting_for_locks(old, 3);
            go.send(()).unwrap();
            assert!(all, "the read and the change wait for the file, then the hand-on");
            assert!(reading.join().unwrap() && changing.join().unwrap(), "late");
            assert!(write(&next.join().unwrap(), 0, 1));
        });
    }

    /// #835, #1145: a hand-on with no write under way lets go of the files on their drive's thread, and
    /// waits for none of it: librqbit's `take` runs on the actor at a Pause and at the engine's stop, and a
    /// drive that doesn't answer as a file is closed holds up neither. Closed once it answers.
    #[test]
    fn a_hand_on_lets_go_of_the_files_on_their_drives_thread_and_waits_for_none() {
        let (dir, slots) = (Dir::new(), Arc::new(Slots::default()));
        let open = open_on(&dir.path("a"));
        let first = dir.open(&slots);
        assert_eq!(open(), 1);
        let long = drives::Patience { wait: Duration::from_secs(60), unavailable_after: Duration::from_secs(60) };
        let silence = drives::silence(dir.0.path(), long);
        let (handed_tx, handed) = mpsc::channel();
        std::thread::scope(|s| {
            s.spawn(|| handed_tx.send(first.hand_on(dir.0.path())).unwrap());
            let next = handed.recv_timeout(Duration::from_secs(10));
            let outside = silence.outside();
            let until = std::time::Instant::now() + Duration::from_secs(10);
            while !silence.waiting() && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(1));
            }
            let (waits, held) = (silence.waiting(), open());
            silence.answers(true);
            let next = next.expect("handed on at once");
            assert_eq!(outside, 0, "nothing of the drive asked on the hand-on's thread");
            assert!(waits && held == 1, "let go of on the drive's thread, which waits: {waits}, open {held}");
            let until = std::time::Instant::now() + Duration::from_secs(10);
            while open() != 0 {
                assert!(std::time::Instant::now() < until, "closed once it answers");
                std::thread::sleep(Duration::from_millis(1));
            }
            drop(next);
        });
    }

    /// The 3 × 1000 run's shrunk oracle case (a Remove, then an Add: its own files at Files don't match): a
    /// hand-on's let-go, held up on its drive's thread, leaves the actor's look at which file each is
    /// (`Slots::identities`, as a check ends and is noted) every file, so none is taken for another.
    #[test]
    fn a_let_go_held_on_its_drive_leaves_the_actor_every_file_to_look_at() {
        let (dir, slots) = (Dir::new(), Arc::new(Slots::default()));
        let first = dir.open(&slots);
        let long = drives::Patience { wait: Duration::from_secs(60), unavailable_after: Duration::from_secs(60) };
        let silence = drives::silence(dir.0.path(), long);
        let next = first.hand_on(dir.0.path());
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while !silence.waiting() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        let (waits, seen) = (silence.waiting(), slots.identities().len());
        silence.answers(true);
        assert!(waits, "held up on its drive's thread");
        assert_eq!(seen, 2, "every file looked at");
        drop(next);
    }

    /// A hand-on lets go of the files (#1157); the handle that has them opens one again for each use, and
    /// none keeps one open however long librqbit keeps it handed on.
    #[test]
    fn files_are_let_go_of_at_a_hand_on_and_opened_again_by_the_handle_that_has_them() {
        let (dir, slots) = (Dir::new(), Arc::new(Slots::default()));
        let open = open_on(&dir.path("a"));
        let first = dir.open(&slots);
        assert_eq!(open(), 1);
        let second = first.hand_on(Path::new("/nowhere"));
        settled(Path::new("/nowhere"));
        assert_eq!(open(), 0, "let go of as it's handed on (#1157)");
        let third = second.hand_on(Path::new("/nowhere"));
        drop(second);
        assert!(write(&third, 0, 1), "opened again for the write");
        assert_eq!(open(), 0, "and closed after it");
        drop(third);
        assert!(!write(&first, 0, 2));
        let mut files = 0;
        slots.each(|_, _, _| files += 1);
        assert_eq!(files, 0);
    }

    /// The storage a check hands on as it ends after its torrent was taken out and added again (both
    /// `take` it): it takes nothing from the new one, nor closes anything of it as it drops.
    #[test]
    fn an_old_handle_takes_nothing_from_a_newer_one() {
        let (dir, slots) = (Dir::new(), Arc::new(Slots::default()));
        let check = dir.open(&slots);
        let taken_out = check.hand_on(Path::new("/nowhere"));
        let late = check.hand_on(Path::new("/nowhere"));
        assert!(write(&taken_out, 0, 1) && !write(&late, 0, 2), "handed on once");
        drop(late);
        assert!(write(&taken_out, 0, 1), "nothing closed");
        drop(taken_out);

        let again = dir.open(&slots);
        let later = check.hand_on(Path::new("/nowhere"));
        assert!(!write(&check, 0, 3) && !write(&later, 0, 4) && write(&again, 0, 5));
        drop((check, later));
        assert!(write(&again, 0, 6), "nothing closed");
    }

    /// A check's end and a Remove at once, each taking the same storage: one of them has the files.
    #[test]
    fn of_two_hand_ons_at_once_one_has_the_files() {
        let (dir, slots) = (Dir::new(), Arc::new(Slots::default()));
        for _ in 0..2000 {
            let old = dir.open(&slots);
            let at_once = std::sync::Barrier::new(2);
            let hand_on = || {
                at_once.wait();
                old.hand_on(Path::new("/nowhere"))
            };
            let both = std::thread::scope(|s| [s.spawn(hand_on), s.spawn(hand_on)].map(|t| t.join().unwrap()));
            let has = both.each_ref().map(|handle| [0, 1].map(|index| write(handle, index, 1)));
            assert!(has == [[true; 2], [false; 2]] || has == [[false; 2], [true; 2]], "{has:?}");
        }
    }

    /// A storage's `init` opens each file anew: what's at its path then, not what was open before.
    #[test]
    fn an_init_opens_the_files_anew() {
        let (dir, slots) = (Dir::new(), Arc::new(Slots::default()));
        let before = dir.open(&slots);
        let was_open = open_on(&dir.path("a"));
        std::fs::write(dir.path("new"), [5; 8]).unwrap();
        std::fs::rename(dir.path("new"), dir.path("a")).unwrap();
        // Handed on, it's let go of, and opened again only if it's the file it opened: one put at its path
        // since isn't written (#1157).
        // Its drive is held once the first file is let go of: the second's turn still has them all, so the handle
        // does too, past the next `init`.
        let at = dir.0.path();
        let gates = [(); 2].map(|()| Arc::new(super::super::files::Gate::default()));
        for gate in &gates {
            gate.hold(true);
        }
        let hold = |gate: &Arc<super::super::files::Gate>| {
            let gate = gate.clone();
            drives::tell(at, move || gate.wait());
        };
        let until = |what: &str, holds: &dyn Fn() -> bool| {
            let began = Instant::now();
            while !holds() {
                assert!(began.elapsed() < Duration::from_secs(10), "{what}");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        hold(&gates[0]);
        let paused = before.hand_on(at);
        hold(&gates[1]);
        gates[0].hold(false);
        until("the first file's turn is over", &|| gates[1].waiting());
        assert_eq!(was_open(), 0, "let go of");
        let refused = || {
            let not_it = paused.read(0, |_, opened| match opened {
                Opened::Open(file) => Ok(file.open().is_err_and(|e| super::super::in_use::not_it(&e))),
                Opened::Closed(_) | Opened::HandedOn => Ok(false),
            });
            not_it.unwrap()
        };
        assert!(refused(), "not the file it opened");
        let after = dir.open(&slots);
        assert!(refused(), "nor while the let-go goes on");
        assert_eq!(std::fs::read(dir.path("a")).unwrap(), [5; 8], "the person's file, as it was");
        gates[1].hold(false);
        until("the let-go is over", &|| !paused.has_them());
        assert!(!write(&paused, 0, 9) && write(&after, 0, 6));
        assert_eq!(std::fs::read(dir.path("a")).unwrap()[0], 6);
    }

    /// A handle drops while a probe has a file locked, on a disk that doesn't answer, say: it doesn't
    /// wait for it, and the probe closes the files as it ends.
    #[test]
    fn a_handle_drops_without_waiting_for_a_look() {
        let (dir, slots) = (Dir::new(), Arc::new(Slots::default()));
        let open = open_on(&dir.path("a"));
        let handle = dir.open(&slots);
        let (probing_tx, probing) = mpsc::channel();
        let (go, go_rx) = mpsc::channel::<()>();
        let (dropped_tx, dropped) = mpsc::channel();
        std::thread::scope(|s| {
            let probed = &slots;
            s.spawn(move || {
                probed.each(|index, _, file| {
                    let _looked_at = file.try_read().unwrap();
                    if index == 0 {
                        probing_tx.send(()).unwrap();
                        go_rx.recv().unwrap();
                    }
                })
            });
            probing.recv().unwrap();
            s.spawn(move || {
                drop(handle);
                dropped_tx.send(()).unwrap();
            });
            let dropped = dropped.recv_timeout(Duration::from_secs(10));
            let meanwhile = open();
            // Nor does the next add.
            let again = dir.open(&slots);
            go.send(()).unwrap();
            assert!(dropped.is_ok(), "waited for the probe");
            assert_eq!(meanwhile, 1, "the probe has it");
            assert!(write(&again, 0, 1));
        });
        assert_eq!(open(), 0, "closed by then");
    }

    /// A handle from before an `init` drops while a probe still keeps what it had open: it closes nothing
    /// of the newer one.
    #[test]
    fn an_old_handle_that_drops_under_a_look_closes_nothing_of_a_newer_one() {
        let (dir, slots) = (Dir::new(), Arc::new(Slots::default()));
        let mut old = Some(dir.open(&slots));
        let mut again = None;
        slots.each(|_, _, _| {
            again.get_or_insert_with(|| dir.open(&slots));
            drop(old.take());
        });
        assert!(write(&again.unwrap(), 0, 1), "still open");
    }

    /// Files 0 and 1 as `init` opens them now: closed, `a` there and `b` not (both of 8 bytes).
    fn closed(dir: &Dir, slots: &Arc<Slots>) -> Handle {
        std::fs::remove_file(dir.path("b")).unwrap();
        let a = std::fs::File::options().read(true).write(true).open(dir.path("a")).unwrap();
        slots.open(vec![
            (Some(dir.path("a")), Opened::Closed(Some(slots.file(&dir.path("a"), a, true).unwrap()))),
            (Some(dir.path("b")), Opened::Closed(None)),
        ])
    }

    /// File `index` of `slots` granted, whatever the time it takes.
    fn grant(slots: &Slots, index: usize, want: &Want) -> Result<(), Refused> {
        slots.grant(index, want, &mut Left::of(Duration::MAX)).map(|done| assert!(done))
    }

    fn note(file: Identity) -> Note {
        Note { file, why: notes::Why::Made, kept: None }
    }

    /// What file `a` must be to be granted: noted as it is now, as a check that read it notes it.
    fn want(dir: &Dir, size: u64, complete: bool) -> Want {
        Want {
            size,
            complete,
            whole: complete,
            destination: dir.0.path().to_owned(),
            noted: Identity::at(&dir.path("a")).map(note),
            gone: false,
            had: 0,
            shared: 0,
            tick: None,
            asked: Arc::default(),
            at_rest: false,
        }
    }

    /// The same, with no note of the file.
    fn unnoted(dir: &Dir, size: u64) -> Want {
        Want { noted: None, ..want(dir, size, false) }
    }

    /// A grant given up just as it gives the file it made its first byte, the actor noting what it made by then
    /// (#1407): recorded already, the file is recorded again after that byte, which gives it another inode on
    /// exFAT and FAT. Left noted as it was before, it would be taken for a person's.
    #[test]
    fn a_file_recorded_as_made_is_recorded_again_after_its_first_byte_though_given_up() {
        use super::super::storage::At;
        let dir = Dir::new();
        let asked = Arc::new(Asked::default());
        let its: Arc<std::sync::OnceLock<Weak<Slots>>> = Arc::default();
        let noted: Arc<Mutex<BTreeMap<usize, Made>>> = Arc::default();
        let (given_up, slots_then, noted_then) = (asked.clone(), its.clone(), noted.clone());
        let mut slots = Slots::new(Parts::new(Some(dir.path("parts"))), Arc::default());
        slots.hook = Some(Arc::new(move |at| {
            if at == At::Lasting {
                given_up.give_up();
                let slots = slots_then.get().and_then(Weak::upgrade).expect("its slots");
                noted_then.lock().unwrap().extend(slots.take_made());
            }
        }));
        let slots = Arc::new(slots);
        its.set(Arc::downgrade(&slots)).expect("set once");
        let _handle = closed(&dir, &slots);
        let granted = grant(&slots, 1, &Want { asked, ..unnoted(&dir, 8) });
        assert!(matches!(granted, Err(Refused::Failed(_))), "given up: {granted:?}");
        assert_eq!(noted.lock().unwrap().keys().collect::<Vec<_>>(), [&1], "noted as the grant was given up");
        assert_eq!(std::fs::metadata(dir.path("b")).unwrap().len(), 1, "not lengthened");
        assert_eq!(slots.take_made().get(&1).map(|made| made.file), Identity::at(&dir.path("b")), "and again, as it is now");
    }

    /// A grant given up as kept bytes are written into their file (#1407): they're kept no more once they're synced
    /// into it, or a drive slower at it than its grant is waited for would be given them for good. Another file at
    /// its path by then has none of them, so they stay kept.
    #[test]
    fn kept_bytes_written_into_their_file_as_its_grant_is_given_up_are_kept_no_more_if_its_still_there() {
        for replaced in [false, true] {
            let (dir, asked) = (Dir::new(), Arc::new(Asked::default()));
            let mut parts = Parts::new(Some(dir.path("parts")));
            let (given_up, path) = (asked.clone(), dir.path("a"));
            parts.stop = Some(Box::new(move |step| {
                if step == super::super::parts::Step::Synced {
                    given_up.give_up();
                    if replaced {
                        std::fs::rename(&path, path.with_extension("moved")).unwrap();
                        std::fs::write(&path, [5; 8]).unwrap();
                    }
                }
            }));
            let slots = Arc::new(Slots::new(parts, Arc::default()));
            let handle = closed(&dir, &slots);
            slots.parts().keep(0, 2, &[&[3; 2]], 100).unwrap();
            // Its file is as long as it's to be: nothing's left once they're in.
            let granted = grant(&slots, 0, &Want { asked, ..want(&dir, 8, false) });
            assert_eq!(slots.parts().has(0), replaced, "replaced {replaced}: {granted:?}");
            match replaced {
                false => assert_eq!(std::fs::read(dir.path("a")).unwrap(), [0, 0, 3, 3, 0, 0, 0, 0]),
                true => {
                    assert!(granted.is_err() && !write(&handle, 0, 1), "not open to write: {granted:?}");
                    assert_eq!(std::fs::read(dir.path("a")).unwrap(), [5; 8], "the person's, as it was");
                }
            }
        }
    }

    /// Granted, the file the check read may be written, what was kept aside of it in it first; one not
    /// there then, that no note names, is made now, of its full length. Nothing is written before.
    #[test]
    fn a_grant_opens_the_file_the_check_read_and_makes_one_that_was_not_there() {
        let dir = Dir::new();
        let slots = Arc::new(Slots::new(Parts::new(Some(dir.path("parts"))), Arc::default()));
        let handle = closed(&dir, &slots);
        assert!(!write(&handle, 0, 1) && !write(&handle, 1, 1), "closed");
        slots.parts().keep(0, 2, &[&[3; 2]], 100).unwrap();
        grant(&slots, 0, &want(&dir, 8, false)).unwrap();
        grant(&slots, 1, &unnoted(&dir, 8)).unwrap();
        assert!(write(&handle, 0, 1) && write(&handle, 1, 1));
        assert_eq!(std::fs::read(dir.path("a")).unwrap(), [1, 0, 3, 3, 0, 0, 0, 0], "with what was kept");
        assert_eq!(std::fs::read(dir.path("b")).unwrap(), [1, 0, 0, 0, 0, 0, 0, 0], "made, of its length");
        assert!(!slots.parts().has(0));
        grant(&slots, 0, &want(&dir, 8, false)).unwrap();
    }

    /// #757: nothing at its path as it was opened, and a note names a file: the file noted went, and
    /// isn't made again. Something put there since is another file, checked.
    #[test]
    fn a_grant_makes_no_file_a_note_names() {
        let dir = Dir::new();
        let slots = Arc::new(Slots::new(Parts::new(Some(dir.path("parts"))), Arc::default()));
        let handle = closed(&dir, &slots);
        let noted = want(&dir, 8, false);
        assert_eq!(grant(&slots, 1, &noted), Err(Refused::Gone));
        assert!(!dir.path("b").exists() && !write(&handle, 1, 1), "not made");
        assert!(slots.take_made().is_empty());
        std::fs::write(dir.path("b"), [5; 8]).unwrap();
        assert_eq!(grant(&slots, 1, &noted), Err(Refused::Changed), "one put there since");
        // The file the check read, noted, renamed away since (a folder above it, say): gone too.
        std::fs::rename(dir.path("a"), dir.path("moved")).unwrap();
        assert_eq!(grant(&slots, 0, &noted), Err(Refused::Gone), "the one the check read");
        assert!(!dir.path("a").exists() && !write(&handle, 0, 1), "not made");
    }

    /// #983: the file the check read, of the person's (no note names it), gone from its path since:
    /// nothing's there, so the torrent's own is made, as one that wasn't there (rule 3).
    #[test]
    fn a_grant_makes_again_a_file_of_the_persons_the_check_read_once_it_went() {
        let dir = Dir::new();
        let slots = Arc::new(Slots::new(Parts::new(Some(dir.path("parts"))), Arc::default()));
        let handle = closed(&dir, &slots);
        std::fs::remove_file(dir.path("a")).unwrap();
        grant(&slots, 0, &unnoted(&dir, 8)).unwrap();
        assert!(write(&handle, 0, 1));
        assert_eq!(std::fs::read(dir.path("a")).unwrap(), [1, 0, 0, 0, 0, 0, 0, 0], "made, of its length");
    }

    /// #1157: a file Phantom may read but not write: whole, it's granted and stays read only; else it can't be.
    #[test]
    fn a_grant_of_a_file_that_may_only_be_read_lets_a_whole_one_be() {
        let dir = Dir::new();
        let slots = Arc::new(Slots::new(Parts::new(Some(dir.path("parts"))), Arc::default()));
        let handle = closed(&dir, &slots);
        crate::platform::set_mode(dir.path("a"), 0o444).unwrap();
        grant(&slots, 0, &want(&dir, 8, true)).unwrap();
        assert!(!write(&handle, 0, 1), "read only");
        let shared_not_had = || Want { whole: false, ..want(&dir, 8, true) };
        for not_whole in [want(&dir, 8, false), shared_not_had()] {
            assert!(matches!(grant(&slots, 0, &not_whole), Err(Refused::Failed(_))));
        }
        slots.parts().keep(0, 2, &[&[3; 2]], 100).unwrap();
        assert!(matches!(grant(&slots, 0, &want(&dir, 8, true)), Err(Refused::Failed(_))), "not all of it is in the file");
        crate::platform::set_mode(dir.path("a"), 0o644).unwrap();
        grant(&slots, 0, &want(&dir, 8, true)).unwrap();
        assert!(write(&handle, 0, 1), "once it may be written");
    }

    /// The grant refuses what isn't the file the check read, or isn't the torrent's to write.
    #[test]
    fn a_grant_refuses_another_file_a_longer_one_a_hard_link_and_a_link() {
        let refused = |change: &dyn Fn(&Dir), index: usize, complete: bool| {
            let dir = Dir::new();
            let slots = Arc::new(Slots::new(Parts::new(Some(dir.path("parts"))), Arc::default()));
            let handle = closed(&dir, &slots);
            change(&dir);
            let granted = grant(&slots, index, &want(&dir, 8, complete));
            assert!(!write(&handle, index, 1) || granted.is_ok(), "written though refused");
            (granted, std::fs::read(dir.path("a")).ok())
        };
        let replaced = |d: &Dir| {
            std::fs::write(d.path("new"), [5; 8]).unwrap();
            std::fs::rename(d.path("new"), d.path("a")).unwrap();
        };
        assert_eq!(refused(&replaced, 0, false), (Err(Refused::Changed), Some(vec![5; 8])), "another file at its path");
        let put = |d: &Dir| std::fs::write(d.path("b"), [5; 8]).unwrap();
        assert_eq!(refused(&put, 1, false).0, Err(Refused::Changed), "one put where none was");
        let longer = |d: &Dir| std::fs::OpenOptions::new().append(true).open(d.path("a")).unwrap().write_all_at(&[9], 8).unwrap();
        assert_eq!(refused(&longer, 0, false).0, Err(Refused::Theirs), "longer (#903)");
        let linked = |d: &Dir| std::fs::hard_link(d.path("a"), d.path("other")).unwrap();
        assert_eq!(refused(&linked, 0, false), (Err(Refused::Theirs), Some(vec![0; 8])), "a hard link, incomplete");
        assert_eq!(refused(&linked, 0, true), (Ok(()), Some(vec![0; 8])), "complete: read only, not refused");
        let link = |d: &Dir| crate::platform::symlink(d.path("a"), d.path("b")).unwrap();
        assert_eq!(refused(&link, 1, false).0, Err(Refused::NotItsOwn), "a link where none was");
    }

    /// #1927: a person's file that has all its own bytes, though not yet all of a piece it shares, isn't marked as downloaded
    /// as it's let write; one that lacks some is.
    #[cfg(windows)]
    #[test]
    fn a_grant_marks_only_a_file_that_lacks_bytes_of_its_own() {
        for complete in [true, false] {
            let dir = Dir::new();
            let slots = Arc::new(Slots::new(Parts::new(Some(dir.path("parts"))), Arc::default()));
            let handle = closed(&dir, &slots);
            grant(&slots, 0, &Want { whole: false, ..want(&dir, 8, complete) }).unwrap();
            assert!(write(&handle, 0, 1));
            // Not `dir.path`: joined to a folder, `a:` is a drive.
            let mark = format!("{}:Zone.Identifier", dir.path("a").display());
            assert_eq!(std::fs::read_to_string(mark).is_ok_and(|mark| mark.contains("ZoneId=3")), !complete);
        }
    }

    /// #1927: a grant given up just after it made a file whose every piece is shared leaves it empty; the next one marks it.
    #[cfg(windows)]
    #[test]
    fn a_small_file_made_as_its_grant_is_given_up_is_marked_by_the_next() {
        let dir = Dir::new();
        let asked = Arc::new(Asked::default());
        let given_up = asked.clone();
        let mut slots = Slots::new(Parts::new(Some(dir.path("parts"))), Arc::default());
        slots.hook = Some(Arc::new(move |at| {
            if at == super::super::storage::At::Made {
                given_up.give_up();
            }
        }));
        let slots = Arc::new(slots);
        let _handle = closed(&dir, &slots);
        let small = |asked, noted| Want { whole: false, asked, noted, ..want(&dir, 8, true) };
        assert!(grant(&slots, 1, &small(asked, None)).is_err(), "given up");
        let noted = Identity::at(&dir.path("b")).map(note);
        grant(&slots, 1, &small(Arc::default(), noted)).unwrap();
        // Not `dir.path`: joined to a folder, `b:` is a drive.
        let mark = format!("{}:Zone.Identifier", dir.path("b").display());
        assert!(std::fs::read_to_string(mark).is_ok());
    }

    /// The gate's first case (#374): the file its note names is written; another, though no other
    /// change, is the person's.
    #[test]
    fn the_gate_writes_the_file_its_note_names_and_no_other() {
        let dir = Dir::new();
        let slots = Arc::new(Slots::new(Parts::new(Some(dir.path("parts"))), Arc::default()));
        let handle = closed(&dir, &slots);
        let other = Want { noted: Identity::at(&dir.path("a")).map(|a| note(Identity { ino: a.ino + 1, ..a })), ..want(&dir, 8, false) };
        assert_eq!(grant(&slots, 0, &other), Err(Refused::Theirs), "a note naming another file");
        assert!(!write(&handle, 0, 1), "nothing written");
        grant(&slots, 0, &want(&dir, 8, false)).unwrap();
        assert!(write(&handle, 0, 1));
        assert!(slots.take_made().is_empty(), "noted already: not made");
    }

    /// The second: nothing at its path, the file is made there (`O_EXCL`), and noted Made.
    #[test]
    fn the_gate_makes_a_file_where_none_is_and_notes_it_made() {
        let dir = Dir::new();
        let slots = Arc::new(Slots::new(Parts::new(Some(dir.path("parts"))), Arc::default()));
        let handle = closed(&dir, &slots);
        grant(&slots, 1, &unnoted(&dir, 8)).unwrap();
        assert!(write(&handle, 1, 1));
        let made = slots.take_made();
        assert!(made[&1].file.is(&Identity::at(&dir.path("b")).unwrap()), "noted Made: {made:?}");
    }

    /// The third: an empty file with no note is written, and noted Made; one that isn't empty isn't
    /// (an empty one where the note names another file counts as one with none).
    #[test]
    fn the_gate_writes_an_empty_file_with_no_note_and_nothing_else_unnoted() {
        let dir = Dir::new();
        let slots = Arc::new(Slots::new(Parts::new(Some(dir.path("parts"))), Arc::default()));
        let handle = closed(&dir, &slots);
        assert_eq!(grant(&slots, 0, &unnoted(&dir, 8)), Err(Refused::Theirs), "8 bytes of the person's");
        assert_eq!(std::fs::read(dir.path("a")).unwrap(), [0; 8]);
        std::fs::File::options().write(true).open(dir.path("a")).unwrap().set_len(0).unwrap();
        // A note naming another file counts as none (ADR 0015): an empty file is no one's yet.
        let elsewhere = Identity::at(&dir.path("a")).map(|a| note(Identity { ino: a.ino + 1, ..a }));
        grant(&slots, 0, &Want { noted: elsewhere, ..unnoted(&dir, 8) }).unwrap();
        assert!(write(&handle, 0, 1));
        assert_eq!(std::fs::read(dir.path("a")).unwrap().len(), 8, "grown to its length");
        assert!(slots.take_made().contains_key(&0), "noted Made");
    }

    #[test]
    fn a_handle_of_nothing_has_no_files() {
        let handle = Handle::default();
        assert!(handle.read(0, |_, _| Ok(())).is_err());
        assert!(handle.hand_on(Path::new("/nowhere")).change(0, |_, _| Ok(())).is_err());
    }
}
