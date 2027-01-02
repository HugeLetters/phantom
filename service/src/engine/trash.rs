//! Delete moves a torrent's files to the Trash, so they can still be put back, and nothing else
//! in its destination moves. [`plan`] says what goes: the torrent's own folder whole when it holds
//! only the torrent's files (and Finder's litter, `.DS_Store`), else each of its files
//! that's on disk, so a file of the user's beside them stays. Nothing is reached through a
//! symbolic link: one the user made, inside the torrent's folder or in place of a file, is theirs.
//! [`carry_out`] trashes the plan, all of it, keeping what couldn't go and telling where each item
//! went ([`Trashed`]), and then removes the torrent's folders left empty ([`Folders`], which says which
//! those are for a Move too): an empty folder of the user's stays, and keeps those it's in.
//! [`put_back`] is Undo's way back: each item from where it went in the Trash to the path it had,
//! never over anything there, item by item as [`::undo::item`] says, so running it again is safe
//! (ADR 0015). [`Trash`] is macOS's Trash ([`system`]), or in
//! tests a folder of their own, so a test never fills the user's Trash. Nothing is ever erased
//! instead.

use std::collections::BTreeSet;
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ::undo::{AtPath, Item, TrashSpot};
use proto::{KeptWhy, Stayed};
use serde::{Deserialize, Serialize};

use super::notes::Identity;

/// Where Delete moves files, and Undo takes them back from.
pub trait Bin: Send + Sync {
    /// Whether `items` may all go, which whoever sends several asks once before the first does, as the last could
    /// have the first erased: else why none does.
    fn room(&self, _items: &[PathBuf]) -> Result<(), KeptWhy> {
        Ok(())
    }
    /// Moves one file or folder to the Trash: where it went there, if the system says.
    fn take(&self, path: &Path) -> Result<Option<PathBuf>, KeptWhy>;
    /// Moves `from`, in the Trash, back to `to`, which must be free: the system's text if it can't.
    fn give_back(&self, from: &Path, to: &Path) -> Result<(), String>;
    /// After each item taken or given back (`item`, where it was or goes back), once it's told:
    /// where a test holds a Delete or an undo under way.
    fn after_each(&self, _item: &Path) {}
}

pub type Trash = Arc<dyn Bin>;

/// An item Delete moved to the Trash: the path it had, where it went, and what it was there
/// (either unknown leaves it out of reach of Undo).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Trashed {
    pub from: PathBuf,
    pub to: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<Seen>,
}

/// Which file or folder it is, which a rename keeps, and a file's length and modification time. A
/// folder's own are left out: Finder writes into folders it shows, the Trash's too.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Seen {
    #[serde(flatten)]
    pub is: Identity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<Stamp>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stamp {
    pub len: u64,
    pub secs: i64,
    pub nanos: i64,
}

/// What's at `path`, not following a symbolic link there.
pub fn identity(path: &Path) -> Option<Seen> {
    use crate::platform::fs::{self, MetadataExt};
    super::drives::wait_if_silenced(path);
    let m = fs::symlink_metadata(path).ok()?;
    let file = m.file_type().is_file().then(|| Stamp { len: m.len(), secs: m.mtime(), nanos: m.mtime_nsec() });
    Some(Seen { is: Identity::of(&m), file })
}

/// The system's Trash ([`crate::platform::trash`]: Finder's on macOS, through `NSFileManager
/// trashItemAtURL`; Windows' Recycle Bin, by a rename).
pub fn system() -> Trash {
    Arc::new(System)
}

struct System;

impl Bin for System {
    fn room(&self, items: &[PathBuf]) -> Result<(), KeptWhy> {
        crate::platform::room(items)
    }

    fn take(&self, path: &Path) -> Result<Option<PathBuf>, KeptWhy> {
        crate::platform::trash(path)
    }

    fn give_back(&self, from: &Path, to: &Path) -> Result<(), String> {
        put(from, to)?;
        crate::platform::untrashed(from);
        Ok(())
    }
}

/// `trash`, with each item it takes or gives back counted as `progress` ([`super::Progress`]).
pub fn counted(trash: Trash, progress: super::Progress) -> Trash {
    Arc::new(Counted { trash, progress })
}

struct Counted {
    trash: Trash,
    progress: super::Progress,
}

impl Bin for Counted {
    fn room(&self, items: &[PathBuf]) -> Result<(), KeptWhy> {
        self.trash.room(items)
    }

    fn take(&self, path: &Path) -> Result<Option<PathBuf>, KeptWhy> {
        self.trash.take(path)
    }

    fn give_back(&self, from: &Path, to: &Path) -> Result<(), String> {
        self.trash.give_back(from, to)
    }

    fn after_each(&self, item: &Path) {
        self.progress.made();
        self.trash.after_each(item);
    }
}

/// Renames `from` to `to` only if nothing is at `to` ([`crate::platform::rename_excl`]): the check
/// and the move are one step, so nothing put there meanwhile is replaced. A drive that can't do that
/// (`renamex_np` fails with ENOTSUP on SMB and exFAT, `renameat2` with EINVAL on some NFS, FUSE and
/// older overlayfs) gets an error: a check and then a rename could replace what came between, so
/// there's no fallback, and a move copies instead.
pub fn rename_free(from: &Path, to: &Path) -> Result<(), String> {
    crate::platform::rename_excl(from, to).map_err(|e| e.to_string())
}

/// Puts `from`, in the Trash, back at `to`, never over anything there ([`crate::platform::put`]): renamed,
/// or on a drive with no exclusive rename a file by hard link (#1157), which never replaces either, and
/// a folder renamed where nothing is. Cut short there, a file may be at `to` and still in the Trash, as
/// one name of the same file: an undo run again finds it back (`AtPath::Same`).
fn put(from: &Path, to: &Path) -> Result<(), String> {
    crate::platform::put(from, to).map_err(|e| e.to_string())
}

/// What Finder leaves in folders it shows: a folder of only this counts as empty. A `._*` file doesn't: by
/// its name alone it may be the person's (#1157).
pub fn is_litter(name: &std::ffi::OsStr) -> bool {
    name == ".DS_Store"
}

/// The folders of a torrent's that are Phantom's to remove, once nothing is left in them but Finder's litter (rule 8):
/// its own, and those in it on the way to its files. The one rule for a Delete, a Move, a Rename and a Place (#1448,
/// #1453). It's told from the torrent's record, not from who made a folder, which nothing keeps: any other folder in
/// its own is the person's, empty or not, and so is one reached through a symbolic link on the way from its destination.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Folders {
    destination: PathBuf,
    /// Parents before what's in them.
    folders: BTreeSet<PathBuf>,
}

impl Folders {
    /// Those of the torrent whose own folder is `own`, inside `destination`, its files at `files`: none if it has none.
    pub fn new<'a>(destination: &Path, own: &Path, files: impl IntoIterator<Item = &'a PathBuf>) -> Self {
        let on_the_way = |file: &'a PathBuf| file.ancestors().skip(1).take_while(|folder| folder.starts_with(own));
        let folders = files.into_iter().flat_map(on_the_way).map(Path::to_owned).collect();
        Self { destination: destination.to_owned(), folders }
    }

    /// These, but those of `others`.
    pub fn without(mut self, others: &Self) -> Self {
        self.folders.retain(|folder| !others.folders.contains(folder));
        self
    }

    /// Whether `folder` is one, a real folder reached through real ones only.
    fn has(&self, folder: &Path) -> bool {
        self.folders.contains(folder)
            && std::fs::symlink_metadata(folder).is_ok_and(|m| real_dir(&m))
            && on_the_way(&self.destination, folder)
    }

    /// Removes each left with nothing in it, deepest first; one with only `litter` in it too, which is erased.
    pub fn tidy(&self, litter: bool) {
        for folder in self.folders.iter().rev().filter(|folder| self.has(folder)) {
            let _ = remove_empty(folder, litter);
        }
    }
}

/// Removes `dir` if nothing is in it, or only `litter`, which is erased: whether it did. Looked at first: macOS's
/// `rmdir` erases the `._*` files of a folder with nothing else in it, and those are the person's (rule 8). Every
/// folder is removed through this (clippy.toml).
#[allow(clippy::disallowed_methods, reason = "the one that looks first")]
pub fn remove_empty(dir: &Path, litter: bool) -> std::io::Result<bool> {
    let entries = std::fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
    if !entries.iter().all(|e| litter && is_litter(&e.file_name()) && e.file_type().is_ok_and(|t| t.is_file())) {
        return Ok(false);
    }
    entries.iter().for_each(|e| drop(std::fs::remove_file(e.path())));
    std::fs::remove_dir(dir)?;
    Ok(true)
}

/// What Delete trashes of a torrent at `location` (its own folder, or its one file).
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub location: PathBuf,
    pub items: Vec<PathBuf>,
}

fn real_file(m: &Metadata) -> bool {
    m.file_type().is_file()
}

fn real_dir(m: &Metadata) -> bool {
    m.file_type().is_dir()
}

/// What to trash of a torrent at `location` whose files are at `files`: a torrent that is a file
/// (`single`), if it's a real one; else its folder if it's one of `folders` and holds nothing but them, litter and
/// those of `folders`, else each of them that's a real file reached through real folders only.
pub fn plan(location: &Path, files: &[PathBuf], single: bool, folders: &Folders) -> Plan {
    let meta = |p: &Path| std::fs::symlink_metadata(p).ok();
    let mut items = Vec::new();
    if single {
        items.extend(meta(location).is_some_and(|m| real_file(&m)).then(|| location.to_owned()));
    } else if meta(location).is_some_and(|m| real_dir(&m)) {
        if folders.has(location) && only(location, files, folders) {
            items.push(location.to_owned());
        } else {
            items.extend(files.iter().filter(|f| reached(location, f)).cloned());
        }
    }
    Plan { location: location.to_owned(), items }
}

/// `plan` with the torrent's stubs too: each of `files` that's a real file in `phantoms` (its Phantom's
/// folder, outside its own), reached through real folders only. Each goes as a file does, in the order of
/// `files` (the folder first); `phantoms` holds only Phantom's own, so it's tidied after.
pub fn with_stubs(plan: Plan, phantoms: &Path, files: &[PathBuf]) -> Plan {
    let mut items = plan.items;
    items.extend(files.iter().filter(|f| f.starts_with(phantoms) && reached(phantoms, f)).cloned());
    let at: std::collections::HashMap<&PathBuf, usize> = files.iter().enumerate().map(|(i, f)| (f, i)).collect();
    // Not a file of the torrent's (its folder whole): first.
    items.sort_by_key(|item| at.get(item).copied());
    Plan { items, ..plan }
}

/// What to trash of the files `chosen` (a subset of a torrent's `files`) at `location`: each that's
/// a real file reached through real folders only, and, for a torrent that is a file (`single`), the
/// file at `location` itself. Never the folder, which holds the torrent's other files, and never
/// anything through a symbolic link. Its folder is only tidied ([`carry_out`]) of what's left empty.
pub fn plan_files(location: &Path, chosen: &[PathBuf], single: bool) -> Plan {
    let meta = |p: &Path| std::fs::symlink_metadata(p).ok();
    let mut items = Vec::new();
    if single {
        items.extend((!chosen.is_empty() && meta(location).is_some_and(|m| real_file(&m))).then(|| location.to_owned()));
    } else if meta(location).is_some_and(|m| real_dir(&m)) {
        items.extend(chosen.iter().filter(|f| reached(location, f)).cloned());
    }
    Plan { location: location.to_owned(), items }
}

/// Whether `file` is a real file inside `location` reached through real folders only.
fn reached(location: &Path, file: &Path) -> bool {
    let meta = |p: &Path| std::fs::symlink_metadata(p).ok();
    let Ok(inside) = file.strip_prefix(location) else { return false };
    let folders = inside.ancestors().skip(1).filter(|a| !a.as_os_str().is_empty());
    folders.into_iter().all(|a| meta(&location.join(a)).is_some_and(|m| real_dir(&m))) && meta(file).is_some_and(|m| real_file(&m))
}

/// Whether everything under `dir` is one of `files`, litter, or one of `folders` with only those in it.
fn only(dir: &Path, files: &[PathBuf], folders: &Folders) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else { return false };
    entries.flatten().all(|e| {
        let path = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => folders.has(&path) && only(&path, files, folders),
            Ok(t) if t.is_file() => files.contains(&path) || is_litter(&e.file_name()),
            _ => false,
        }
    })
}

/// How a [`carry_out`] went: what went and where, and what couldn't go, with why.
#[derive(Debug, Default, PartialEq)]
pub struct Carried {
    pub moved: Vec<Trashed>,
    pub kept: Vec<(PathBuf, KeptWhy)>,
}

/// Trashes every item of `plan`, carrying on past failures, telling `went` of each that goes as it
/// goes, then tidies the torrent's `folders` (a Delete's end; a Move to Trash's leaves it, #993).
#[cfg(test)]
pub fn carry_out(plan: &Plan, folders: &Folders, trash: &Trash, went: impl FnMut(&Trashed)) -> Carried {
    carry_out_until(plan, folders, trash, went, &std::sync::atomic::AtomicBool::new(false))
}

/// [`carry_out`], but once `stop` is set (an Undo aborting it, #190) the item in flight ends and
/// nothing more is tried, nor tidied: the rest are kept, interrupted, and the undo that follows
/// puts back what went.
pub fn carry_out_until(
    plan: &Plan,
    folders: &Folders,
    trash: &Trash,
    went: impl FnMut(&Trashed),
    stop: &std::sync::atomic::AtomicBool,
) -> Carried {
    let carried = carry_out_holding(plan, trash, went, stop, |take| take());
    // A Delete takes the torrent off the list, so the folder it leaves empty goes with it. A Move to
    // Trash ([`carry_out_holding`] alone) leaves the torrent listed, its files Off: its folder stays (#993).
    if !stop.load(std::sync::atomic::Ordering::SeqCst) {
        folders.tidy(true);
    }
    carried
}

/// [`carry_out_until`], each item moving inside `around`, which takes it and may hold something
/// meanwhile (a Move to Trash holds the torrent's files still, `Storage::take`, `hold.rs`).
pub fn carry_out_holding(
    plan: &Plan,
    trash: &Trash,
    mut went: impl FnMut(&Trashed),
    stop: &std::sync::atomic::AtomicBool,
    around: impl Fn(&mut dyn FnMut() -> Result<Trashed, KeptWhy>) -> Result<Trashed, KeptWhy>,
) -> Carried {
    let mut carried = Carried::default();
    let room = trash.room(&plan.items);
    for (n, item) in plan.items.iter().enumerate() {
        if stop.load(std::sync::atomic::Ordering::SeqCst) {
            carried.kept.extend(plan.items[n..].iter().map(|item| (item.clone(), KeptWhy::Interrupted)));
            return carried;
        }
        let taken = room.clone().and_then(|()| {
            around(&mut || {
                let to = trash.take(item)?;
                let seen = to.as_deref().and_then(identity);
                Ok(Trashed { from: item.clone(), to, seen })
            })
        });
        match taken {
            Ok(moved) => {
                went(&moved);
                carried.moved.push(moved);
            }
            Err(why) => carried.kept.push((item.clone(), why)),
        }
        trash.after_each(item);
    }
    carried
}

/// Removes the folders under `dir` left with only litter in them, deepest first, and `dir` if it's
/// left so too, whoever made them: for Phantom's own folder (`.phantom`) alone, never a torrent's
/// ([`Folders::tidy`]). Never goes through a symbolic link.
pub fn tidy(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten().collect::<Vec<_>>() {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            tidy(&e.path());
        }
    }
    let _ = remove_empty(dir, true);
}

/// What's where `item` went in the Trash, and at the path it had inside `destination`: what
/// [`::undo::item`] decides from. Nothing is reached through a symbolic link.
pub fn judge(item: &Trashed, destination: &Path) -> (TrashSpot, AtPath) {
    let in_trash = match (&item.to, &item.seen) {
        (Some(to), Some(seen)) if identity(to).is_some_and(|now| now.is.is(&seen.is)) => TrashSpot::AsItWent,
        _ => TrashSpot::Gone,
    };
    (in_trash, at_path(item, destination))
}

fn at_path(item: &Trashed, destination: &Path) -> AtPath {
    if !on_the_way(destination, &item.from) {
        return AtPath::NotAFolder;
    }
    let Ok(m) = std::fs::symlink_metadata(&item.from) else { return AtPath::Free };
    let folder = item.seen.is_some_and(|s| s.file.is_none());
    match (identity(&item.from), &item.seen) {
        (Some(now), Some(seen)) if now.is.is(&seen.is) => AtPath::Same,
        _ if folder && real_dir(&m) => AtPath::Folder,
        _ => AtPath::Other,
    }
}

/// Whether every folder between `destination` and `path` (not `destination` itself, which the user
/// chose) that's there is a real folder, `path` being inside `destination`.
fn on_the_way(destination: &Path, path: &Path) -> bool {
    let Some(inside) = path.parent().and_then(|p| p.strip_prefix(destination).ok()) else { return false };
    let mut at = destination.to_path_buf();
    for part in inside.components() {
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            Ok(m) if real_dir(&m) => {}
            Ok(_) => return false,
            Err(_) => return true,
        }
    }
    true
}

/// Undo's way back (ADR 0015, rule 9): each item, newest first, as [`::undo::item`] says from
/// what's in the Trash and at its path ([`judge`]): put back, making the folders on its way inside
/// `destination` (never `destination` itself: a drive that went stays gone), never over anything
/// and never through a symbolic link; left alone where it's back already; a folder whose path holds
/// another merged into it, each of its files and folders an item of its own; else it stays where it
/// is. Never fails whole and never takes anything back to the Trash, so running it again, after a
/// crash, does only what's left. An item whose path is taken asks `clear` first, which may send
/// what's there to the Trash, or says why the item stays (a Move to Trash's undo: its torrent's own file, #1032);
/// then it's judged again. What it did with each, the items a merge met among them.
pub fn put_back(items: &[Trashed], destination: &Path, trash: &Trash, clear: &dyn Fn(&Path) -> Result<(), Stayed>) -> Vec<(Trashed, Item)> {
    let mut done = Vec::new();
    for item in items.iter().rev() {
        put_back_one(item, destination, trash, clear, &mut done);
    }
    done
}

fn put_back_one(
    item: &Trashed,
    destination: &Path,
    trash: &Trash,
    clear: &dyn Fn(&Path) -> Result<(), Stayed>,
    done: &mut Vec<(Trashed, Item)>,
) {
    let (in_trash, mut at) = judge(item, destination);
    if (in_trash, at) == (TrashSpot::AsItWent, AtPath::Other) {
        if let Err(why) = clear(&item.from) {
            return done.push((item.clone(), Item::Stays(why)));
        }
        at = judge(item, destination).1;
    }
    let what = match (::undo::item(in_trash, at), &item.to) {
        (Item::PutBack, Some(to)) => {
            let given = make_way(&item.from, destination).and_then(|()| trash.give_back(to, &item.from));
            trash.after_each(&item.from);
            match given {
                Ok(()) => Item::PutBack,
                Err(detail) => Item::Stays(Stayed::Failed { detail }),
            }
        }
        (Item::Merge, Some(to)) => {
            let mut inside: Vec<PathBuf> = std::fs::read_dir(to).into_iter().flatten().flatten().map(|e| e.path()).collect();
            inside.sort();
            for path in inside {
                let Some(name) = path.file_name() else { continue };
                let child = Trashed { from: item.from.join(name), seen: identity(&path), to: Some(path) };
                put_back_one(&child, destination, trash, clear, done);
            }
            Item::Merge
        }
        // Where it went is known for one in the Trash as it went.
        (Item::PutBack | Item::Merge, None) => Item::Stays(Stayed::Emptied),
        (what @ (Item::LeftAlone | Item::Stays(_)), _) => what,
    };
    done.push((item.clone(), what));
}

/// Makes the folders missing on the way to `path`, inside `destination` but never it.
fn make_way(path: &Path, destination: &Path) -> Result<(), String> {
    let Some(parent) = path.parent() else { return Ok(()) };
    let missing: Vec<&Path> = parent.ancestors().take_while(|a| std::fs::symlink_metadata(a).is_err()).collect();
    match missing.last() {
        Some(top) if !top.starts_with(destination) || *top == destination => Err(format!("{} isn't there", destination.display())),
        _ => std::fs::create_dir_all(parent).map_err(|e| e.to_string()),
    }
}

/// A test trash's gate: open, held (it waits after each item it takes, so a Delete under way
/// has moved its first), held for the items under one folder only (one torrent's, while the
/// others go on), held before the first item under one folder (a slow drive's: that torrent's
/// Delete has moved nothing yet), or abandoned (a killed service's: it takes nothing more).
#[cfg(test)]
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum Hold {
    #[default]
    Open,
    Held,
    HeldUnder(PathBuf),
    HeldBefore(PathBuf),
    Abandoned,
}

#[cfg(test)]
pub type Gate = Arc<(std::sync::Mutex<Hold>, std::sync::Condvar, std::sync::atomic::AtomicUsize)>;

/// Whether something waits at `gate` now: a Delete or an undo, held after an item.
#[cfg(test)]
pub fn waiting(gate: &Gate) -> bool {
    waiters(gate) > 0
}

/// How many trashings or put-backs wait at `gate` now, side by side.
#[cfg(test)]
pub fn waiters(gate: &Gate) -> usize {
    gate.2.load(std::sync::atomic::Ordering::SeqCst)
}

/// How many wait at `gate` while it's held: none once it's opened, even one not gone yet.
#[cfg(test)]
pub fn held_at(gate: &Gate) -> usize {
    match *gate.0.lock().unwrap() {
        Hold::Open | Hold::Abandoned => 0,
        Hold::Held | Hold::HeldUnder(_) | Hold::HeldBefore(_) => waiters(gate),
    }
}

/// Holds `gate` shut for the items under `folder` alone.
#[cfg(test)]
pub fn hold_under(gate: &Gate, folder: &Path) {
    set(gate, Hold::HeldUnder(folder.to_owned()));
}

/// Holds `gate` shut before each item under `folder` is taken, and for those alone.
#[cfg(test)]
pub fn hold_before(gate: &Gate, folder: &Path) {
    set(gate, Hold::HeldBefore(folder.to_owned()));
}

/// Holds `gate` shut, or opens it.
#[cfg(test)]
pub fn hold(gate: &Gate, held: bool) {
    set(gate, if held { Hold::Held } else { Hold::Open });
}

/// What a crash does to the trashing under way: what it hasn't taken stays.
#[cfg(test)]
pub fn abandon(gate: &Gate) {
    set(gate, Hold::Abandoned);
}

#[cfg(test)]
fn set(gate: &Gate, hold: Hold) {
    *gate.0.lock().unwrap() = hold;
    gate.1.notify_all();
}

/// A trash of its own in `dir`, for tests: each item moves there, named after its path (after a
/// count, as the Trash does to two of one name), but for the paths in `refusing`, which it keeps,
/// as a locked file; after each item it waits while `gate` is held.
#[cfg(test)]
pub fn into(dir: PathBuf, refusing: Arc<std::sync::Mutex<Vec<PathBuf>>>, gate: Gate) -> Trash {
    Arc::new(Folder { dir, refusing, gate, gone: None })
}

/// [`into`], and a receiver that gets a message once the trash is dropped: every holder of it
/// (the engine's, a trashing or put-back thread under way) has let go.
#[cfg(test)]
pub fn into_noting(dir: PathBuf, refusing: Arc<std::sync::Mutex<Vec<PathBuf>>>, gate: Gate) -> (Trash, std::sync::mpsc::Receiver<()>) {
    let (gone, dropped) = std::sync::mpsc::channel();
    (Arc::new(Folder { dir, refusing, gate, gone: Some(gone) }), dropped)
}

/// `trash`, with room for `most` items at once: as a Recycle Bin, which counts their bytes.
#[cfg(test)]
pub fn small(trash: Trash, most: &Arc<std::sync::atomic::AtomicUsize>) -> Trash {
    Arc::new(Small(trash, most.clone()))
}

#[cfg(test)]
struct Small(Trash, Arc<std::sync::atomic::AtomicUsize>);

#[cfg(test)]
impl Bin for Small {
    fn room(&self, items: &[PathBuf]) -> Result<(), KeptWhy> {
        let most = self.1.load(std::sync::atomic::Ordering::SeqCst);
        if items.len() > most { Err(KeptWhy::OverLimit) } else { Ok(()) }
    }
    fn take(&self, path: &Path) -> Result<Option<PathBuf>, KeptWhy> {
        self.0.take(path)
    }
    fn give_back(&self, from: &Path, to: &Path) -> Result<(), String> {
        self.0.give_back(from, to)
    }
    fn after_each(&self, item: &Path) {
        self.0.after_each(item)
    }
}

#[cfg(test)]
pub struct Folder {
    dir: PathBuf,
    refusing: Arc<std::sync::Mutex<Vec<PathBuf>>>,
    gate: Gate,
    gone: Option<std::sync::mpsc::Sender<()>>,
}

#[cfg(test)]
impl Drop for Folder {
    fn drop(&mut self) {
        if let Some(gone) = &self.gone {
            let _ = gone.send(());
        }
    }
}

#[cfg(test)]
impl Folder {
    /// Whether the gate was abandoned, as a crash leaves it.
    fn abandoned(&self) -> bool {
        *self.gate.0.lock().unwrap() == Hold::Abandoned
    }
}

#[cfg(test)]
impl Bin for Folder {
    fn take(&self, path: &Path) -> Result<Option<PathBuf>, KeptWhy> {
        // One count for every trash: a service started again in the same folder goes on from it.
        static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if self.abandoned() || !wait_before(&self.gate, path) {
            return Err(KeptWhy::Interrupted);
        }
        (|| {
            if self.refusing.lock().unwrap().iter().any(|r| r == path) {
                return Err(KeptWhy::Failed { detail: "locked".into() });
            }
            std::fs::create_dir_all(&self.dir).map_err(|e| KeptWhy::Failed { detail: e.to_string() })?;
            let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let no_name = |c: char| std::path::is_separator(c) || (cfg!(windows) && matches!(c, ':' | '?'));
            let name = format!("{n}%{}", path.to_string_lossy().trim_start_matches('/').replace(no_name, "%"));
            let to = self.dir.join(name);
            // On Windows as the real bin does, which waits for what's in use; elsewhere a drive may have no such rename.
            if cfg!(windows) {
                put(path, &to).map_err(|detail| KeptWhy::Failed { detail })?;
            } else {
                std::fs::rename(path, &to).map_err(|e| KeptWhy::Failed { detail: e.to_string() })?;
            }
            Ok(Some(to))
        })()
    }

    fn give_back(&self, from: &Path, to: &Path) -> Result<(), String> {
        if self.abandoned() {
            return Err("interrupted".into());
        }
        put(from, to)
    }

    fn after_each(&self, item: &Path) {
        wait_at(&self.gate, item);
    }
}

/// Waits at `gate` while it's held for `item`: whether to go on (not once it's abandoned, as a
/// crash leaves it). A move's copy waits here too, after each chunk.
#[cfg(test)]
pub fn wait_at(gate: &Gate, item: &Path) -> bool {
    wait_while(gate, |hold| match hold {
        Hold::Held => true,
        Hold::HeldUnder(folder) => item.starts_with(folder),
        Hold::HeldBefore(_) | Hold::Open | Hold::Abandoned => false,
    })
}

/// Waits at `gate` before `item` is taken, while it's held before those under a folder `item` is
/// in: whether to go on (not once it's abandoned).
#[cfg(test)]
fn wait_before(gate: &Gate, item: &Path) -> bool {
    wait_while(gate, |hold| matches!(hold, Hold::HeldBefore(folder) if item.starts_with(&*folder)))
}

#[cfg(test)]
fn wait_while(gate: &Gate, shut: impl Fn(&mut Hold) -> bool) -> bool {
    let (hold, changed, waiting) = &**gate;
    let mut held = hold.lock().unwrap();
    if shut(&mut held) {
        waiting.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        held = changed.wait_while(held, |hold| shut(hold)).unwrap();
        waiting.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
    *held != Hold::Abandoned
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use proptest::prelude::*;

    use super::*;

    fn write(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
    }

    /// What's under `dir`, as relative paths: files, symlinks and folders, without following links.
    fn tree(dir: &Path) -> BTreeSet<PathBuf> {
        let mut all = BTreeSet::new();
        let mut stack = vec![dir.to_owned()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                all.insert(e.path().strip_prefix(dir).unwrap().to_owned());
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    stack.push(e.path());
                }
            }
        }
        all
    }

    /// A generated torrent folder: files 0-3 of the torrent, at `a`, `b`, `sub/c`, `sub/deep/d`,
    /// each on disk (whole or partly written) or not; the user's own file in some folder; litter in
    /// some; empty folders; and `sub` maybe a symbolic link the user made to a folder outside, holding
    /// files of the same names.
    #[derive(Debug, Clone)]
    struct Tree {
        on_disk: [Option<bool>; 4],
        mine: Option<(usize, &'static str)>,
        litter: Vec<usize>,
        empty: Vec<usize>,
        sub_is_link: bool,
        single: bool,
    }

    const FILES: [&str; 4] = ["a", "b", "sub/c", "sub/deep/d"];
    const FOLDERS: [&str; 3] = ["", "sub", "sub/deep"];
    /// The user's own file: one whose name looks like macOS's is theirs too.
    const MINE: [&str; 2] = ["mine.txt", "._a"];

    fn is_mine(path: &Path) -> bool {
        MINE.iter().any(|name| path.ends_with(name))
    }

    fn trees() -> impl Strategy<Value = Tree> {
        let on_disk = proptest::array::uniform4(proptest::option::of(any::<bool>()));
        let folder = || 0..FOLDERS.len();
        (
            on_disk,
            proptest::option::of((folder(), proptest::sample::select(&MINE[..]))),
            proptest::collection::vec(folder(), 0..3),
            proptest::collection::vec(folder(), 0..2),
            any::<bool>(),
            any::<bool>(),
        )
            .prop_map(|(on_disk, mine, litter, empty, sub_is_link, single)| Tree {
                on_disk,
                mine,
                litter,
                empty,
                sub_is_link,
                single,
            })
    }

    /// Builds `t` in `root`: the torrent at `root/pack` (or the file `root/pack.iso`), and the
    /// folder outside at `root/outside`.
    fn build(root: &Path, t: &Tree) -> (PathBuf, Vec<PathBuf>) {
        if t.single {
            let file = root.join("pack.iso");
            if t.on_disk[0].is_some() {
                write(&file);
            }
            return (file.clone(), vec![file]);
        }
        let pack = root.join("pack");
        std::fs::create_dir_all(&pack).unwrap();
        let outside = root.join("outside");
        if t.sub_is_link {
            for f in FILES.iter().filter(|f| f.starts_with("sub/")) {
                write(&outside.join(f.trim_start_matches("sub/")));
            }
            crate::platform::symlink(&outside, pack.join("sub")).unwrap();
        }
        let files: Vec<PathBuf> = FILES.iter().map(|f| pack.join(f)).collect();
        for (f, present) in files.iter().zip(t.on_disk) {
            let behind_link = t.sub_is_link && f.starts_with(pack.join("sub"));
            match present {
                Some(whole) if !behind_link => {
                    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
                    std::fs::write(f, if whole { &b"whole"[..] } else { &b"pa"[..] }).unwrap();
                }
                _ => {}
            }
        }
        let folder = |i: usize| pack.join(FOLDERS[i]);
        let reachable = |i: usize| !(t.sub_is_link && i > 0);
        for &i in t.empty.iter().filter(|&&i| reachable(i)) {
            std::fs::create_dir_all(folder(i).join("empty")).unwrap();
        }
        for &i in t.litter.iter().filter(|&&i| reachable(i)) {
            write(&folder(i).join(".DS_Store"));
        }
        if let Some((i, name)) = t.mine.filter(|&(i, _)| reachable(i)) {
            write(&folder(i).join(name));
        }
        (pack, files)
    }

    /// The folders of the torrent at `location` whose files are at `files`.
    fn folders(location: &Path, files: &[PathBuf]) -> Folders {
        Folders::new(location.parent().unwrap(), location, files)
    }

    /// A Delete of it: its plan, carried out.
    fn delete(location: &Path, files: &[PathBuf], single: bool, trash: &Trash, went: impl FnMut(&Trashed)) -> Carried {
        let folders = folders(location, files);
        carry_out(&plan(location, files, single, &folders), &folders, trash, went)
    }

    proptest! {
        /// After a Delete: every file of the torrent that was a real file reached through real
        /// folders is in the trash, and gone from where it was; everything of the user's (their
        /// file, their link, and what's behind it) is still at its path; and what's left of the
        /// folder is exactly what holds something of the user's. Nothing fails, so nothing is kept.
        #[test]
        fn delete_moves_exactly_the_torrents_files_and_leaves_the_users(t in trees()) {
            let root = tempfile::tempdir().unwrap();
            let (location, files) = build(root.path(), &t);
            let outside_before = tree(&root.path().join("outside"));
            let mine_before: Vec<PathBuf> =
                tree(root.path()).into_iter().filter(|p| is_mine(p) || p.ends_with("empty") || t.sub_is_link && p.ends_with("pack/sub")).collect();
            let torrents: Vec<PathBuf> = files
                .iter()
                .filter(|f| std::fs::symlink_metadata(f).is_ok_and(|m| m.is_file()))
                .filter(|f| !(t.sub_is_link && f.starts_with(location.join("sub"))))
                .cloned()
                .collect();

            let trash_dir = root.path().join("trash");
            let carried = delete(&location, &files, t.single, &into(trash_dir.clone(), Arc::default(), Arc::default()), |_| {});
            prop_assert!(carried.kept.is_empty());

            for f in &torrents {
                prop_assert!(std::fs::symlink_metadata(f).is_err(), "{} is still there", f.display());
            }
            let trashed_files = tree(&trash_dir).into_iter().filter(|p| {
                let name = p.file_name().unwrap();
                !is_litter(name) && std::fs::symlink_metadata(trash_dir.join(p)).is_ok_and(|m| m.is_file())
            }).count();
            prop_assert_eq!(trashed_files, torrents.len(), "exactly the torrent's files went to the trash");
            for p in &mine_before {
                prop_assert!(std::fs::symlink_metadata(root.path().join(p)).is_ok(), "the user's {} stays", p.display());
            }
            prop_assert_eq!(tree(&root.path().join("outside")), outside_before, "nothing behind the link moves");
            if !t.single {
                // Left: only folders on the way to something of the user's, and litter in those.
                let left = tree(&location);
                let users = |p: &PathBuf| is_mine(p) || p.ends_with("empty") || p == Path::new("sub") && t.sub_is_link;
                for p in &left {
                    let holds = left.iter().any(|q| users(q) && q.starts_with(p));
                    // Litter stays where its folder stays, for something of the user's in it.
                    let beside = is_litter(p.file_name().unwrap()) && left.iter().any(|q| users(q) && q.starts_with(p.parent().unwrap()));
                    prop_assert!(holds || beside, "{} is left with nothing of the user's: {left:?}", p.display());
                }
                prop_assert_eq!(location.exists(), left.iter().any(users), "the folder goes once nothing of the user's is in it");
            }
        }
    }

    /// Every file under `dir` with its bytes, and every symbolic link with its target.
    fn contents(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        tree(dir)
            .into_iter()
            .filter_map(|p| {
                let full = dir.join(&p);
                let m = std::fs::symlink_metadata(&full).ok()?;
                if m.file_type().is_symlink() {
                    return Some((p, std::fs::read_link(&full).unwrap().into_os_string().into_encoded_bytes()));
                }
                m.is_file().then(|| (p, std::fs::read(&full).unwrap()))
            })
            .filter(|(p, _)| !is_litter(p.file_name().unwrap()))
            .collect()
    }

    proptest! {
        /// Stopped after its `k`th item (an Undo aborting it): what went is the plan's first `k`, in
        /// order, and the rest stay where they were, kept as interrupted.
        #[test]
        fn a_trashing_stopped_moves_what_came_before_and_keeps_the_rest(t in trees(), k in 0usize..6) {
            let root = tempfile::tempdir().unwrap();
            let (location, files) = build(root.path(), &t);
            let folders = folders(&location, &files);
            let plan = plan(&location, &files, t.single, &folders);
            let trash = into(root.path().join("trash"), Arc::default(), Arc::default());
            let stop = std::sync::atomic::AtomicBool::new(k == 0);
            let there: Vec<bool> = plan.items.iter().map(|i| std::fs::symlink_metadata(i).is_ok()).collect();
            let mut went = 0;
            let carried = carry_out_until(&plan, &folders, &trash, |_| {
                went += 1;
                if went == k {
                    stop.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            }, &stop);
            let moved: Vec<&PathBuf> = carried.moved.iter().map(|m| &m.from).collect();
            let first: Vec<&PathBuf> = plan.items.iter().take(k.min(plan.items.len())).collect();
            prop_assert_eq!(moved, first);
            let rest: Vec<(PathBuf, KeptWhy)> = plan.items.iter().skip(k).map(|i| (i.clone(), KeptWhy::Interrupted)).collect();
            prop_assert_eq!(&carried.kept, &rest);
            for (n, item) in plan.items.iter().enumerate().skip(k) {
                prop_assert_eq!(std::fs::symlink_metadata(item).is_ok(), there[n], "{} stays as it was", item.display());
            }
        }
    }

    /// What `put_back` did with each item, by its path.
    fn did(done: &[(Trashed, Item)]) -> BTreeMap<PathBuf, Item> {
        done.iter().map(|(t, i)| (t.from.clone(), i.clone())).collect()
    }

    proptest! {
        /// Delete, then putting back what it moved: every file is back at its path with its bytes,
        /// and the trash is empty again, on a drive with no exclusive rename too (#1157). Only Finder's litter, which tidying a folder removes, and
        /// empty folders may be gone.
        #[test]
        fn putting_back_what_delete_moved_leaves_the_same_bytes_at_the_same_paths(t in trees(), no_exclusive in any::<bool>()) {
            crate::platform::NO_EXCLUSIVE_RENAME.store(no_exclusive, std::sync::atomic::Ordering::SeqCst);
            let root = tempfile::tempdir().unwrap();
            let (location, files) = build(root.path(), &t);
            let before = contents(root.path());
            let trash_dir = root.path().join("trash");
            let trash = into(trash_dir.clone(), Arc::default(), Arc::default());
            let mut told = Vec::new();
            let carried = delete(&location, &files, t.single, &trash, |m| told.push(m.clone()));
            prop_assert_eq!(&told, &carried.moved, "told of each item as it went");
            let done = put_back(&carried.moved, root.path(), &trash, &|_| Err(Stayed::Taken));
            prop_assert!(done.iter().all(|(_, i)| *i == Item::PutBack), "{:?}", done);
            prop_assert_eq!(done.len(), carried.moved.len());
            prop_assert_eq!(contents(root.path()), before);
            prop_assert!(tree(&trash_dir).is_empty(), "nothing left in the trash");
        }

        /// An undo cut short after any number of items (a crash), then run again: what's back is left
        /// alone, the rest goes back, and it ends as one run does (ADR 0015), on a drive with no
        /// exclusive rename too.
        #[test]
        fn a_put_back_run_again_after_a_crash_ends_as_one_run_does(t in trees(), cut in any::<prop::sample::Index>(), no_exclusive in any::<bool>()) {
            crate::platform::NO_EXCLUSIVE_RENAME.store(no_exclusive, std::sync::atomic::Ordering::SeqCst);
            let root = tempfile::tempdir().unwrap();
            let (location, files) = build(root.path(), &t);
            let before = contents(root.path());
            let trash_dir = root.path().join("trash");
            let trash = into(trash_dir.clone(), Arc::default(), Arc::default());
            let moved = delete(&location, &files, t.single, &trash, |_| {}).moved;
            prop_assume!(!moved.is_empty());
            // Newest first: the last k went back before the crash.
            let k = cut.index(moved.len() + 1);
            let first = put_back(&moved[moved.len() - k..], root.path(), &trash, &|_| Err(Stayed::Taken));
            prop_assert!(first.iter().all(|(_, i)| *i == Item::PutBack));
            let again = did(&put_back(&moved, root.path(), &trash, &|_| Err(Stayed::Taken)));
            for (n, item) in moved.iter().enumerate() {
                let want = if n >= moved.len() - k { Item::LeftAlone } else { Item::PutBack };
                prop_assert_eq!(&again[&item.from], &want, "{}", item.from.display());
            }
            prop_assert_eq!(contents(root.path()), before);
            prop_assert!(tree(&trash_dir).is_empty());
        }

        /// Something else written at an item's path since: that item stays in the Trash, what's
        /// there is untouched, and every other item goes back.
        #[test]
        fn an_item_whose_path_is_taken_stays_in_the_trash_and_the_rest_go_back(t in trees(), pick in any::<prop::sample::Index>()) {
            let root = tempfile::tempdir().unwrap();
            let (location, files) = build(root.path(), &t);
            let trash = into(root.path().join("trash"), Arc::default(), Arc::default());
            let moved = delete(&location, &files, t.single, &trash, |_| {}).moved;
            prop_assume!(!moved.is_empty());
            let taken = &moved[pick.index(moved.len())];
            write(&taken.from);
            std::fs::write(&taken.from, b"mine").unwrap();
            let done = did(&put_back(&moved, root.path(), &trash, &|_| Err(Stayed::Taken)));
            prop_assert_eq!(&done[&taken.from], &Item::Stays(Stayed::Taken));
            prop_assert_eq!(std::fs::read(&taken.from).unwrap(), b"mine".to_vec());
            prop_assert!(taken.to.as_ref().unwrap().exists(), "it's still in the trash");
            for item in moved.iter().filter(|m| m.from != taken.from) {
                prop_assert_eq!(&done[&item.from], &Item::PutBack);
            }
        }

        /// An item gone from the Trash (emptied, or something else of that name there since): it
        /// stays gone, nothing is put at its path, and the rest go back.
        #[test]
        fn an_item_emptied_from_the_trash_stays_gone_and_the_rest_go_back(t in trees(), swap in any::<prop::sample::Index>()) {
            let root = tempfile::tempdir().unwrap();
            let (location, files) = build(root.path(), &t);
            let trash = into(root.path().join("trash"), Arc::default(), Arc::default());
            let moved = delete(&location, &files, t.single, &trash, |_| {}).moved;
            prop_assume!(!moved.is_empty());
            let swapped = &moved[swap.index(moved.len())];
            let to = swapped.to.clone().unwrap();
            std::fs::rename(&to, root.path().join("emptied")).unwrap();
            if root.path().join("emptied").is_dir() {
                std::fs::create_dir(&to).unwrap();
            } else {
                std::fs::write(&to, b"another").unwrap();
            }
            let done = did(&put_back(&moved, root.path(), &trash, &|_| Err(Stayed::Taken)));
            prop_assert_eq!(&done[&swapped.from], &Item::Stays(Stayed::Emptied));
            prop_assert!(std::fs::symlink_metadata(&swapped.from).is_err(), "nothing is put at its path");
            prop_assert!(to.exists(), "what's in the trash now stays there");
        }

        /// A folder on the way back replaced by a symbolic link to a folder elsewhere: nothing goes
        /// back through it, and nothing lands behind the link.
        #[test]
        fn nothing_goes_back_through_a_link(t in trees()) {
            let root = tempfile::tempdir().unwrap();
            let (location, files) = build(root.path(), &t);
            let trash = into(root.path().join("trash"), Arc::default(), Arc::default());
            let moved = delete(&location, &files, t.single, &trash, |_| {}).moved;
            // Files went one by one, so their folder stayed: it becomes a link.
            prop_assume!(!t.single && location.is_dir() && !moved.is_empty());
            let elsewhere = root.path().join("elsewhere");
            std::fs::create_dir(&elsewhere).unwrap();
            std::fs::rename(&location, root.path().join("was-pack")).unwrap();
            crate::platform::symlink(&elsewhere, &location).unwrap();
            let done = put_back(&moved, root.path(), &trash, &|_| Err(Stayed::Taken));
            prop_assert!(done.iter().all(|(_, i)| *i == Item::Stays(Stayed::NotAFolder)), "{:?}", done);
            prop_assert!(tree(&elsewhere).is_empty(), "nothing behind the link: {:?}", tree(&elsewhere));
        }
    }

    /// A trashed folder whose path holds another folder now (Q2): its files merge in one by one, a
    /// clashing one stays in the Trash, and the person's file there is untouched. Run again, nothing
    /// more moves.
    #[test]
    fn a_folder_merges_into_the_one_at_its_path_and_a_clashing_file_stays() {
        let root = tempfile::tempdir().unwrap();
        let pack = root.path().join("pack");
        let files = vec![pack.join("a"), pack.join("sub/b")];
        files.iter().for_each(|f| write(f));
        let trash_dir = root.path().join("trash");
        let trash = into(trash_dir.clone(), Arc::default(), Arc::default());
        let moved = delete(&pack, &files, false, &trash, |_| {}).moved;
        assert_eq!(moved.len(), 1, "the folder went whole");
        write(&pack.join("a"));
        std::fs::write(pack.join("a"), b"mine").unwrap();
        write(&pack.join("theirs"));
        let done = did(&put_back(&moved, root.path(), &trash, &|_| Err(Stayed::Taken)));
        assert_eq!(done[&pack], Item::Merge);
        assert_eq!(done[&pack.join("a")], Item::Stays(Stayed::Taken));
        assert_eq!(done[&pack.join("sub")], Item::PutBack);
        assert_eq!(std::fs::read(pack.join("a")).unwrap(), b"mine");
        assert!(pack.join("sub/b").exists() && pack.join("theirs").exists());
        assert!(moved[0].to.as_ref().unwrap().join("a").exists(), "the clashing file is still in the trash");
        let again = did(&put_back(&moved, root.path(), &trash, &|_| Err(Stayed::Taken)));
        assert_eq!(again[&pack.join("a")], Item::Stays(Stayed::Taken));
        assert!(!again.contains_key(&pack.join("sub")), "what merged in left the trash");
    }

    /// Something put at the path just before the move, after it was judged: the move itself never
    /// replaces it (`RENAME_EXCL`), and the item stays in the Trash.
    #[test]
    fn a_file_put_there_between_the_check_and_the_move_stays() {
        struct Races(Trash);
        impl Bin for Races {
            fn take(&self, path: &Path) -> Result<Option<PathBuf>, KeptWhy> {
                self.0.take(path)
            }
            fn give_back(&self, from: &Path, to: &Path) -> Result<(), String> {
                std::fs::write(to, b"mine").unwrap();
                self.0.give_back(from, to)
            }
        }
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("pack.iso");
        write(&file);
        let trash = into(root.path().join("trash"), Arc::default(), Arc::default());
        let moved = delete(&file, std::slice::from_ref(&file), true, &trash, |_| {}).moved;
        let racing: Trash = Arc::new(Races(trash));
        let done = put_back(&moved, root.path(), &racing, &|_| Err(Stayed::Taken));
        assert!(matches!(&done[..], [(_, Item::Stays(Stayed::Failed { .. }))]), "{done:?}");
        assert_eq!(std::fs::read(&file).unwrap(), b"mine", "what was put there stays");
        assert!(moved[0].to.as_ref().unwrap().exists(), "and the item stays in the trash");
    }

    /// A drive that went while its files go back stays gone: nothing makes the destination again.
    #[test]
    fn a_put_back_never_makes_the_destination() {
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("drive");
        let files = vec![destination.join("pack/a"), destination.join("pack/b")];
        files.iter().for_each(|f| write(f));
        write(&destination.join("pack/mine.txt"));
        let trash = into(root.path().join("trash"), Arc::default(), Arc::default());
        let moved = delete(&destination.join("pack"), &files, false, &trash, |_| {}).moved;
        std::fs::remove_dir_all(&destination).unwrap();
        let done = put_back(&moved, &destination, &trash, &|_| Err(Stayed::Taken));
        assert!(done.iter().all(|(_, i)| matches!(i, Item::Stays(Stayed::Failed { .. }))), "{done:?}");
        assert!(!destination.exists());
    }

    /// A Trash with no room for all of it is asked before the first item goes: nothing does.
    #[test]
    fn what_the_trash_has_no_room_for_stays_whole() {
        let root = tempfile::tempdir().unwrap();
        let pack = root.path().join("pack");
        let files = vec![pack.join("a"), pack.join("sub/b")];
        files.iter().for_each(|f| write(f));
        write(&pack.join("mine.txt"));
        let trash = small(into(root.path().join("trash"), Arc::default(), Arc::default()), &Arc::new(1.into()));
        // As the engine hands it over, counted.
        let done = delete(&pack, &files, false, &counted(trash, Default::default()), |_| {});
        assert_eq!(done.moved, []);
        assert_eq!(done.kept, files.iter().map(|f| (f.clone(), KeptWhy::OverLimit)).collect::<Vec<_>>());
        assert!(files.iter().all(|f| f.exists()));
    }

    #[test]
    fn a_failure_keeps_that_item_and_the_rest_still_go() {
        let root = tempfile::tempdir().unwrap();
        let pack = root.path().join("pack");
        let files = vec![pack.join("a"), pack.join("sub/b")];
        files.iter().for_each(|f| write(f));
        write(&pack.join("mine.txt"));
        let refusing = Arc::new(std::sync::Mutex::new(vec![files[0].clone()]));
        let kept = delete(&pack, &files, false, &into(root.path().join("trash"), refusing, Arc::default()), |_| {}).kept;
        assert_eq!(kept, [(files[0].clone(), KeptWhy::Failed { detail: "locked".into() })]);
        assert!(files[0].exists() && !files[1].exists() && !pack.join("sub").exists(), "the rest went, and their folder");
    }

    #[test]
    fn a_folder_with_the_name_of_a_single_files_torrent_is_the_users() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("a.iso");
        std::fs::create_dir_all(&path).unwrap();
        assert!(plan(&path, std::slice::from_ref(&path), true, &folders(&path, &[])).items.is_empty());
    }

    /// An example, not generated: the real Trash. It touches the user's Trash, so off Windows, whose tests only CI runs, it runs on
    /// request: `cargo test -p service -- --ignored system_trash`.
    #[test]
    #[cfg_attr(not(windows), ignore = "uses the user's Trash; run by hand")]
    fn the_system_trash_takes_a_file_away() {
        struct Remove(Option<PathBuf>);
        impl Drop for Remove {
            fn drop(&mut self) {
                if let Some(p) = &self.0 {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(format!("phantom-trash-test-{}.txt", std::process::id()));
        write(&file);
        let mut moved = Remove(system().take(&file).unwrap());
        assert!(!file.exists(), "gone from where it was");
        let to = moved.0.clone().expect("the Trash says where it went");
        assert!(to.exists(), "and it's in the Trash");
        system().give_back(&to, &file).unwrap();
        assert!(file.exists() && !to.exists(), "put back where it was");
        moved.0 = Some(file);
    }

    /// Linux's FreeDesktop trash, the real one ([`system`]), in a test's own home trash
    /// ([`crate::platform::sandbox`]).
    #[cfg(target_os = "linux")]
    mod freedesktop {
        use super::*;
        use crate::platform::sandbox::sandbox;

        /// What went to the trash, as Delete records it.
        fn take(path: &Path) -> Trashed {
            let to = system().take(path).unwrap();
            Trashed { from: path.to_owned(), seen: to.as_deref().and_then(identity), to }
        }

        /// Of two items deleted from one path, an undo puts back the one it took, the older here,
        /// and the newer stays in the trash.
        #[test]
        fn an_undo_puts_back_its_own_item_of_two_deleted_from_one_path() {
            let sandbox = sandbox();
            let file = sandbox.files().join("a.bin");
            std::fs::write(&file, b"old").unwrap();
            let older = take(&file);
            std::fs::write(&file, b"new").unwrap();
            let newer = take(&file);
            let (Some(old_to), Some(new_to)) = (older.to.clone(), newer.to.clone()) else { panic!("the trash lists both") };
            assert_ne!(old_to, new_to);
            assert_eq!(std::fs::read(&old_to).unwrap(), b"old");
            assert_eq!(std::fs::read(&new_to).unwrap(), b"new");
            let back = put_back(std::slice::from_ref(&older), &sandbox.files(), &system(), &|_| Err(Stayed::Taken));
            assert_eq!(back, vec![(older, Item::PutBack)]);
            assert_eq!(std::fs::read(&file).unwrap(), b"old");
            assert!(!sandbox.lists(&old_to, &file), "what's back isn't listed");
            assert!(sandbox.lists(&new_to, &file), "the newer is still in the trash");
        }
    }

    /// Windows' Recycle Bin, the real one ([`system`]), of whoever runs the tests: each takes out what it put in.
    #[cfg(windows)]
    mod recycle_bin {
        use super::*;

        fn info(in_bin: &Path) -> PathBuf {
            in_bin.with_file_name(in_bin.file_name().unwrap().to_str().unwrap().replacen("$R", "$I", 1))
        }

        /// The items a test put in the bin, erased at its end.
        struct Went(Vec<Trashed>);

        impl Drop for Went {
            fn drop(&mut self) {
                for to in self.0.iter().filter_map(|item| item.to.as_deref()) {
                    let _ = std::fs::remove_file(info(to));
                    let _ = std::fs::remove_file(to).or_else(|_| std::fs::remove_dir_all(to));
                }
            }
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(48))]

            /// A Delete into the bin: each item is there, listed, and its undo brings the same bytes back and leaves nothing
            /// of it in the bin. An item emptied meanwhile stays gone, one the person put back is left alone, and one whose
            /// path is taken stays in the bin; the rest go back.
            #[test]
            fn an_undo_brings_back_what_a_delete_put_in_the_bin(t in trees(), pick in any::<prop::sample::Index>(), meanwhile in 0..4) {
                let root = tempfile::tempdir().unwrap();
                let (location, files) = build(root.path(), &t);
                let before = contents(root.path());
                let went = Went(delete(&location, &files, t.single, &system(), |_| {}).moved);
                let moved = &went.0;
                for item in moved {
                    let to = item.to.as_deref().unwrap();
                    prop_assert!(to.exists() && info(to).exists() && !item.from.exists());
                }
                prop_assume!(!moved.is_empty());
                let one = &moved[pick.index(moved.len())];
                let to = one.to.as_deref().unwrap();
                std::fs::create_dir_all(one.from.parent().unwrap()).unwrap();
                let expected = match meanwhile {
                    0 => Item::PutBack,
                    1 => {
                        std::fs::rename(to, root.path().join("emptied")).unwrap();
                        Item::Stays(Stayed::Emptied)
                    }
                    2 => {
                        std::fs::rename(to, &one.from).unwrap();
                        Item::LeftAlone
                    }
                    _ => {
                        std::fs::write(&one.from, b"mine").unwrap();
                        Item::Stays(Stayed::Taken)
                    }
                };
                let done = did(&put_back(moved, root.path(), &system(), &|_| Err(Stayed::Taken)));
                for item in moved {
                    prop_assert_eq!(&done[&item.from], if item.from == one.from { &expected } else { &Item::PutBack });
                    let to = item.to.as_deref().unwrap();
                    if done[&item.from] == Item::PutBack {
                        prop_assert!(!to.exists() && !info(to).exists());
                    }
                }
                match meanwhile {
                    0 | 2 => prop_assert_eq!(contents(root.path()), before),
                    1 => prop_assert!(!one.from.exists()),
                    _ => prop_assert!(to.exists() && std::fs::read(&one.from).unwrap() == b"mine"),
                }
            }
        }

        /// Of two items deleted from one path, an undo puts back the one it took, the older here.
        #[test]
        fn an_undo_puts_back_its_own_item_of_two_deleted_from_one_path() {
            let root = tempfile::tempdir().unwrap();
            let file = root.path().join("a.bin");
            let take = |bytes: &[u8]| {
                std::fs::write(&file, bytes).unwrap();
                delete(&file, std::slice::from_ref(&file), true, &system(), |_| {}).moved.remove(0)
            };
            let went = Went(vec![take(b"old"), take(b"new")]);
            let back = put_back(&went.0[..1], root.path(), &system(), &|_| Err(Stayed::Taken));
            assert_eq!(back, vec![(went.0[0].clone(), Item::PutBack)]);
            assert_eq!(std::fs::read(&file).unwrap(), b"old");
            assert_eq!(std::fs::read(went.0[1].to.as_ref().unwrap()).unwrap(), b"new");
        }
    }
}
