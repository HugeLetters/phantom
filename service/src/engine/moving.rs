//! The file work of a move (#24, `lifecycle::moving` decides its stages): blocking, on a task of
//! its own, never on the actor.
//!
//! [`plan`] says what moves: each of the torrent's files, from its path in the old destination to
//! its path in the new one (under a new name, its own folder's or its one file's, for a Rename:
//! #331, which is a move within its destination), as it finds each there (its volume and inode: what tells it from
//! another at the same path), refused when something is at one of those (a clash, unless the
//! person chose what to do with it, and it's what they were shown: #270; never another torrent's
//! file, [`anothers`]) or a folder on the way there is a symbolic link or a file.
//! Folders are told apart by what they are on disk, not by how they're spelled ([`same_folder`],
//! [`inside`]). [`stage`] moves them into the move's own folder in the new destination
//! (`.phantom-moving-<hash>`), each renamed (on the same drive) or copied in chunks, a chunk of
//! zeros left a hole, with what's copied told after each chunk and a stop heard between them; one
//! gone from the old destination meanwhile, or replaced there, stays out of the move (rule 7: missing
//! at the new place, or the person's, left). Then the actor writes ahead the
//! new destination and what's staged of each file, and [`land`] puts each in its place, checked
//! again just before it takes it (nothing there that wasn't when the plan was made, no link on the
//! way). Once all have landed the actor writes that ahead too (the record's `landed`: from then on
//! it never goes back), and only then does [`remove_old`] remove what's left in the old one. One
//! blocked from its place is put back into staging with the rest ([`unland`], as when the landing
//! can't be written ahead), and the move restored: a move always goes back when something it didn't
//! expect is at a new path. [`restore`] renames back what was renamed and removes what was copied, while each
//! original is still there as it was; one whose original is gone (deleted by hand) stays gone, its
//! copy sent to the Trash, as one renamed that can't take its old path again. Either way the files
//! are in exactly one destination once it's done. Nothing is reached through a symbolic link, as in
//! the Trash's code, and nothing is erased that isn't the torrent's own copy: what Replace and Use
//! existing get rid of goes to the Trash, and so does an original written since it was copied, or a copy
//! since it landed ([`Copied`]).

use lifecycle::disk::Noted;
use lifecycle::gate::{self, Act, May, Status, There};
use lifecycle::moving::ladder::{File, Kind};
use proto::{AbsolutePath, Clash, Found, NotMoved, Unavailable};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek, Write};
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use super::Progress;
use super::trash::{self, Trash};

/// How much a copy reads at a time: what it says it copied, and stops, between.
const CHUNK: usize = 256 * 1024;

/// What a move moves, kept in the torrent's record while it moves.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Plan {
    /// The old destination and the new one.
    pub from: PathBuf,
    pub to: PathBuf,
    /// Where they go first, in the new destination.
    pub staging: PathBuf,
    /// On the same drive: each is renamed if it can be, else copied.
    pub renames: bool,
    /// A Place (#358): files moving within the torrent's own folder, `from` and `to` its destination.
    /// Each is only ever renamed, never copied (one that can't be fails it), and only the folders the
    /// move empties go, with `rmdir`, up to the own folder.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub within: bool,
    pub items: Vec<Item>,
}

/// What tells one file from another at the same path: its volume and inode, which a rename keeps.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ino {
    pub dev: u64,
    pub ino: u64,
}

impl Ino {
    pub fn of(m: &std::fs::Metadata) -> Self {
        Ino { dev: m.dev(), ino: m.ino() }
    }
}

/// A file at a new path as the plan found it: which file it is, its length and when it was last
/// written, so one written in place since, or swapped for another, isn't taken for it.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    pub ino: Ino,
    pub len: u64,
    pub secs: i64,
    pub nanos: i64,
}

impl Seen {
    fn of(m: &std::fs::Metadata) -> Self {
        Seen { ino: Ino::of(m), len: m.len(), secs: m.mtime(), nanos: m.mtime_nsec() }
    }

    /// Whether `m` is a file, this one as it was.
    fn is(&self, m: &std::fs::Metadata) -> bool {
        m.file_type().is_file() && Seen::of(m) == *self
    }

    /// Whether `m` is a file of this one's size and modified time, whichever file it is.
    fn unwritten(&self, m: &std::fs::Metadata) -> bool {
        self.is(m) || (m.file_type().is_file() && Seen { ino: self.ino, ..Seen::of(m) } == *self)
    }
}

/// What [`stage`] copied one file from and to, so a file nobody wrote since is told from an edited one
/// also where the drive doesn't keep the modified time a copy is given. In memory only: after a crash
/// [`as_copied`] tells, and what it can't vouch for goes to the Trash.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Copied {
    /// The original as its copy began. None: it was written as it was copied.
    original: Option<Seen>,
    copy: Seen,
}

/// A file [`stage`] staged: which it is, and what it's a copy of, if it's copied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Staged {
    ino: Ino,
    copied: Option<Copied>,
}

/// One of the torrent's files.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Item {
    pub index: usize,
    /// Inside the destination: the torrent's own folder, then the file's path in it.
    pub path: PathBuf,
    /// Inside the new destination, when the move gives the torrent a new name there (#331): else
    /// `path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renamed: Option<PathBuf>,
    /// Something was at its path in the new destination, which the torrent takes as its file (Use
    /// existing): its own copy in the old destination goes to the Trash.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
    /// Its file in the old destination as the plan found it, the torrent's own, and its length: what
    /// moves. None: nothing of it moves (rule 7: missing, the person's, left where it is, or its own
    /// at its new path already, #517).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<(Ino, u64)>,
    /// What was at its path in the new destination as the plan found it, not the torrent's own:
    /// Replace sends that to the Trash, and Use existing takes it, as it was then, and nothing else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<Seen>,
    /// What's staged of it, written ahead once all are: what lands at its new path. A staged file
    /// that is its source was renamed; any other was copied. None: nothing of it moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staged: Option<Ino>,
    /// What's known of its copy while this process lives: never in the record.
    #[serde(skip)]
    pub copied: Option<Copied>,
}

/// How [`stage`] ended short of having every file staged.
#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    Failed(NotMoved),
    /// Told to stop.
    Stopped,
}

/// How [`restore`] went: every file is back where it was, but what the person deleted.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Restored {
    /// What can't be done, told.
    pub warnings: Vec<String>,
}

impl Plan {
    fn old(&self, item: &Item) -> PathBuf {
        self.from.join(&item.path)
    }

    fn arrival(&self, item: &Item) -> PathBuf {
        self.to.join(item.at_new())
    }

    fn staged(&self, item: &Item) -> PathBuf {
        self.staging.join(item.at_new())
    }

    /// Every path its files are at while it moves: in the old destination, in staging and in the new
    /// one (under its new name, if it's given one).
    pub fn paths(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.items.iter().flat_map(|i| [self.old(i), self.staged(i), self.arrival(i)])
    }

    /// The files, by index, it takes that were in the new destination already: they're checked
    /// before anything of them counts.
    pub fn adopted(&self) -> BTreeSet<usize> {
        self.items.iter().filter(|i| i.kept).map(|i| i.index).collect()
    }

    /// Records what [`stage`] staged of each file.
    pub fn staged_as(&mut self, staged: &[(usize, Staged)]) {
        for item in &mut self.items {
            let of = staged.iter().find(|(i, _)| *i == item.index).map(|(_, staged)| *staged);
            item.staged = of.map(|s| s.ino);
            item.copied = of.and_then(|s| s.copied);
        }
    }

    /// Whether all that `item`'s original, at `at`, holds was copied: it's as its copy found it.
    fn original_unwritten(&self, item: &Item, at: &Path) -> bool {
        let new = self.arrival(item);
        let Some(copied) = item.copied else { return as_copied(at, &new) };
        let whole = |o: &Seen| meta(&new).is_some_and(|m| m.file_type().is_file() && m.len() == o.len);
        copied.original.is_some_and(|o| whole(&o) && meta(at).is_some_and(|m| o.unwritten(&m)))
    }

    /// Whether `item`'s copy, at `at`, is as Phantom made it.
    fn copy_unwritten(&self, item: &Item, at: &Path) -> bool {
        match item.copied {
            Some(copied) => meta(at).is_some_and(|m| copied.copy.unwritten(&m)),
            None => as_copied(&self.old(item), at),
        }
    }
}

impl Item {
    /// Its path inside the new destination.
    fn at_new(&self) -> &Path {
        self.renamed.as_deref().unwrap_or(&self.path)
    }
}

/// Where a file at `path` inside its destination goes under `name` (none: where it is).
pub fn new_path(path: &Path, name: Option<&str>) -> PathBuf {
    name.map_or_else(|| path.to_owned(), |name| named(path, name))
}

/// `path` inside a destination with its first part, the torrent's own folder or its one file,
/// named `name` instead.
fn named(path: &Path, name: &str) -> PathBuf {
    // A stub's, in Phantom's folder, is the torrent's whatever its folder is called.
    if path.starts_with(super::store::PHANTOM) {
        return path.to_owned();
    }
    std::iter::once(std::ffi::OsStr::new(name)).chain(path.components().skip(1).map(|c| c.as_os_str())).collect()
}

fn meta(path: &Path) -> Option<std::fs::Metadata> {
    std::fs::symlink_metadata(path).ok()
}

fn ino(path: &Path) -> Option<Ino> {
    meta(path).map(|m| Ino::of(&m))
}

/// The folder at `path` on disk, following links: what tells it from another, however it's spelled.
fn folder(path: &Path) -> Option<Ino> {
    std::fs::metadata(path).ok().filter(|m| m.is_dir()).map(|m| Ino::of(&m))
}

/// `name` as the drive compares it ([`crate::platform::normalized`]: in Unicode's composed form,
/// NFC, on macOS, where a drive that doesn't tell the forms apart, APFS, keeps one name for `é` as
/// one character and as `e` and an accent).
pub fn normalized(name: &str) -> String {
    crate::platform::normalized(name)
}

/// Whether `a` and `b` are the same folder on disk: through a link, in another case on a drive
/// that ignores case, with `..`, or as written.
pub fn same_folder(a: &Path, b: &Path) -> bool {
    matches!((folder(a), folder(b)), (Some(a), Some(b)) if a == b)
}

/// Whether the folder `to` is `location` (the torrent's own folder) or inside it, on disk: the
/// folders on its real path, each told by what it is.
pub fn inside(to: &Path, location: &Path) -> bool {
    let Some(own) = folder(location) else { return false };
    let Ok(real) = std::fs::canonicalize(to) else { return false };
    real.ancestors().any(|a| folder(a) == Some(own))
}

/// Whether `a` and `b` are on the same volume, so one can be renamed into the other.
pub fn same_volume(a: &Path, b: &Path) -> bool {
    matches!((std::fs::metadata(a), std::fs::metadata(b)), (Ok(a), Ok(b)) if a.dev() == b.dev())
}

/// Whether the new destination has room for what `plan` copies (the blocks its files take: a
/// file not downloaded in full has holes, which stay holes). One renamed needs none: on the same
/// drive, but not one on another volume mounted inside the torrent's folder, which is copied.
pub fn room(plan: &Plan) -> bool {
    if plan.within {
        return true;
    }
    let Ok(to_dev) = std::fs::metadata(&plan.to).map(|m| m.dev()) else { return true };
    let copied = |m: &std::fs::Metadata| !plan.renames || m.dev() != to_dev;
    let sources = plan.items.iter().filter(|i| !i.kept && i.source.is_some()).filter_map(|i| meta(&plan.old(i)));
    let needed: u64 = sources.filter(copied).map(|m| m.blocks() * 512).sum();
    if needed == 0 {
        return true;
    }
    use std::os::unix::ffi::OsStrExt;
    let Ok(to) = std::ffi::CString::new(plan.to.as_os_str().as_bytes()) else { return true };
    // SAFETY: a NUL-terminated path that lives through the call, and a struct it fills.
    let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(to.as_ptr(), &mut stats) } != 0 {
        return true;
    }
    (stats.f_bavail as u64).saturating_mul(stats.f_frsize as u64) >= needed
}

/// The files at `files`' paths in `to` (each with its path inside the destination), as a clash
/// tells them.
pub fn found_at(to: &Path, files: &[(usize, PathBuf)]) -> Vec<Found> {
    let at = files.iter().map(|(_, path)| to.join(path));
    at.filter_map(|new| meta(&new).filter(|m| m.file_type().is_file()).and_then(|m| found(&new, &m))).collect()
}

/// What's at `path`, a file, as a clash tells it: what tells it from another put there since.
fn found(path: &Path, m: &std::fs::Metadata) -> Option<Found> {
    let path = AbsolutePath::new(path).ok()?;
    Some(Found { path, dev: m.dev(), ino: m.ino(), len: m.len(), secs: m.mtime(), nanos: m.mtime_nsec() })
}

/// What's at the path each of torrent `files` (each by index, with its path inside its
/// destination) would take in `to`, under `name` there if it's given one, in their order: a file, or
/// nothing. What a clash is about ([`lifecycle::moving::ladder::clash`]). Or the path where something
/// other than a real folder is on the way to one of them, or other than a file is at one: nothing
/// goes through it, nor over it.
#[cfg(test)]
pub fn found_in(to: &Path, name: Option<&str>, files: &[(usize, PathBuf)]) -> Result<Vec<Option<Found>>, PathBuf> {
    found_at_paths(to, &files.iter().map(|(_, path)| new_path(path, name)).collect::<Vec<_>>())
}

/// What's at each of `paths` inside `to`, as [`found_in`] tells it.
pub fn found_at_paths(to: &Path, paths: &[PathBuf]) -> Result<Vec<Option<Found>>, PathBuf> {
    let mut taken = Vec::new();
    for path in paths {
        let new = to.join(path);
        let folders = path.ancestors().skip(1).filter(|a| !a.as_os_str().is_empty());
        for folder in folders.map(|a| to.join(a)) {
            if meta(&folder).is_some_and(|m| !m.file_type().is_dir()) {
                return Err(folder);
            }
        }
        match meta(&new) {
            None => taken.push(None),
            Some(m) if m.file_type().is_file() => taken.push(found(&new, &m)),
            Some(_) => return Err(new),
        }
    }
    Ok(taken)
}

/// The move of torrent `hash`'s `files` (each by index, with its path inside its destination `from`
/// and its new path inside `to`: under a new name there, its own folder's or its one file's, for a
/// Rename, #331, which moves it into its own destination so; elsewhere in its own folder for a Place,
/// #358, `within` it), once
/// [`lifecycle::moving::ladder`] let it go, each as `found` says (in the same order), file by file
/// (rule 7): its own at the old place is carried; a missing one or the person's, nothing; its own at
/// the new path already (#517) is used as it is. Anything else at a new path is replaced or taken as
/// `choice` says: taken (Use existing), its own copy at the old place goes to the Trash.
#[allow(clippy::too_many_arguments, reason = "each is a fact the plan is made of; the engine's lints are #586's")]
pub fn plan(
    from: &Path,
    to: &Path,
    hash: &str,
    files: &[(usize, PathBuf, PathBuf)],
    found: &[File],
    choice: Option<Clash>,
    renames: bool,
    within: bool,
) -> Plan {
    let source = |path: &Path| reached(from, path).map(|m| (Ino::of(&m), m.len()));
    let items = files.iter().zip(found).map(|((index, path, new), file)| {
        let renamed = Some(new.clone()).filter(|new| new != path);
        let at_new = file.clashing().map(|f| Seen { ino: Ino { dev: f.dev, ino: f.ino }, len: f.len, secs: f.secs, nanos: f.nanos });
        let carried = file.kind == Kind::Own && !file.own_at_target;
        Item {
            index: *index,
            path: path.clone(),
            renamed,
            kept: choice == Some(Clash::UseExisting) && at_new.is_some(),
            source: source(path).filter(|_| carried),
            replaces: at_new,
            staged: None,
            copied: None,
        }
    });
    let staging = to.join(format!(".phantom-moving-{hash}"));
    Plan { from: from.to_owned(), to: to.to_owned(), staging, renames, within, items: items.collect() }
}

/// Where a folder is ([`folder_place`]).
pub type Place = (Option<Ino>, String);

/// Where the folder `path` is: its inode if it's on disk, else its nearest ancestor on disk's and the
/// rest folded as `at_name` folds a name (Unicode composed, lower case), so the same place in
/// another spelling is the same.
pub fn folder_place(path: &Path) -> Place {
    let folded = |p: &Path| normalized(&p.to_string_lossy().to_lowercase());
    match path.ancestors().find_map(|a| folder(a).map(|i| (a, i))) {
        Some((near, ino)) => (Some(ino), folded(path.strip_prefix(near).unwrap_or(path))),
        None => (None, folded(path)),
    }
}

/// The first of `files`' paths in `to` (each with its path inside the destination) that is one of
/// `others`' (other torrents' files, wherever they are, each with whose it is, which it's returned
/// with), or whose file is one of theirs: the same
/// file on disk however it's reached (a hard link of it, another case), and the same path however
/// its folders are reached (a link, another case), though nothing is at it now (its files deleted
/// by hand, turned back on they'd be made there). A link at their path isn't followed (#306). A
/// torrent's Move never replaces, nor takes as its own, a file another torrent has (#270): the
/// clash's answer can't tell, as one taken over with Use existing stays as it was.
pub fn anothers<T: std::marker::Copy>(
    to: &Path,
    files: &[(usize, PathBuf)],
    others: impl IntoIterator<Item = (T, PathBuf)>,
) -> Option<(PathBuf, T)> {
    let tagged: Vec<(T, PathBuf)> = others.into_iter().collect();
    let others: Vec<PathBuf> = tagged.iter().map(|(_, p)| p.clone()).collect();
    let mut parents: BTreeMap<PathBuf, Place> = BTreeMap::new();
    let mut spelled = |path: &Path| {
        let parent = path.parent().unwrap_or(path).to_owned();
        let folder = parents.entry(parent.clone()).or_insert_with(|| folder_place(&parent)).clone();
        (folder, path.file_name().map(|n| normalized(&n.to_string_lossy().to_lowercase())))
    };
    let theirs: Vec<_> = others.iter().map(|p| spelled(p)).collect();
    let news: Vec<PathBuf> = files.iter().map(|(_, path)| to.join(path)).collect();
    if let Some((new, at)) = news.iter().find_map(|new| {
        let new_spelled = spelled(new);
        theirs.iter().position(|t| *t == new_spelled).map(|at| (new, at))
    }) {
        return Some((new.clone(), tagged[at].0));
    }
    let here: Vec<(&PathBuf, Ino)> =
        news.iter().filter_map(|new| meta(new).filter(|m| m.file_type().is_file()).map(|m| (new, Ino::of(&m)))).collect();
    if here.is_empty() {
        return None;
    }
    let inos: Vec<(T, Ino)> = tagged.iter().filter_map(|(t, p)| ino(p).map(|i| (*t, i))).collect();
    here.into_iter().find_map(|(new, found)| inos.iter().find(|(_, i)| *i == found).map(|(t, _)| (new.clone(), *t)))
}

/// Why writing into the new destination failed, as a move says it.
fn not_moved(e: &std::io::Error, to: &Path, at: &Path) -> NotMoved {
    if let Ok(to) = AbsolutePath::new(to)
        && let Some(reason) = super::files::unavailable(&to)
    {
        return NotMoved::Unavailable { reason };
    }
    match (e.raw_os_error(), e.kind()) {
        (Some(libc::ENOSPC), _) => {
            super::space::cache().refresh();
            NotMoved::DiskFull
        }
        (Some(libc::EACCES | libc::EPERM | libc::EROFS), _) => match AbsolutePath::new(to) {
            Ok(path) => NotMoved::Unavailable { reason: Unavailable::NoPermission { path } },
            Err(_) => NotMoved::Failed { detail: e.to_string() },
        },
        (Some(libc::EEXIST), _) => at_path(at, |path| NotMoved::Taken { path }),
        (_, std::io::ErrorKind::NotFound) => at_path(at, |path| NotMoved::CopyGone { path }),
        _ => NotMoved::Failed { detail: e.to_string() },
    }
}

/// `why` at `path`, which a move only ever names absolute.
fn at_path(path: &Path, why: impl FnOnce(AbsolutePath) -> NotMoved) -> NotMoved {
    match AbsolutePath::new(path) {
        Ok(path) => why(path),
        Err(p) => NotMoved::Failed { detail: p.display().to_string() },
    }
}

/// Whether `file` is a real file inside `root`, reached through real folders only.
fn reached(root: &Path, inside: &Path) -> Option<std::fs::Metadata> {
    let folders = inside.ancestors().skip(1).filter(|a| !a.as_os_str().is_empty());
    for folder in folders {
        if !meta(&root.join(folder)).is_some_and(|m| m.file_type().is_dir()) {
            return None;
        }
    }
    meta(&root.join(inside)).filter(|m| m.file_type().is_file())
}

/// Makes the folders on the way to `inside` under `root` that aren't there, one at a time, never
/// through a link: each that's there must be a real folder. Those it made, in `made`.
fn make_folders(root: &Path, inside: &Path, made: &mut Vec<PathBuf>) -> Result<(), NotMoved> {
    let mut at = root.to_path_buf();
    for part in inside.parent().into_iter().flat_map(|p| p.components()) {
        at.push(part);
        match meta(&at) {
            Some(m) if m.file_type().is_dir() => {}
            Some(_) => return Err(at_path(&at, |path| NotMoved::NotAFolder { path })),
            None => match std::fs::create_dir(&at) {
                Ok(()) => made.push(at.clone()),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && meta(&at).is_some_and(|m| m.file_type().is_dir()) => {}
                Err(e) => return Err(not_moved(&e, root, &at)),
            },
        }
    }
    Ok(())
}

/// Flushes `dir`'s entries to the drive itself (`F_FULLFSYNC`; `fsync` where that isn't had), so
/// what was renamed or made in it is there before anything relies on it.
fn sync_dir(dir: &Path) -> std::io::Result<()> {
    let d = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(dir)?;
    if crate::platform::full_fsync(&d) {
        return Ok(());
    }
    d.sync_all()
}

/// Moves each file of `plan` not kept into its staging folder, telling `copied` how many bytes of
/// how many it copied so far after each chunk (none for a rename), and waiting in `between` (a
/// test's gate) after each. Once `stop` is set it stops after the chunk in flight. Each is renamed
/// if the plan renames and that works, else copied. Each is read again at its turn (rule 7): one not
/// in the old destination as the plan found it, or gone as its copy starts, isn't staged: gone, it's
/// missing at the new place; replaced, it's the person's, left where it is. Each staged file is then
/// looked at again (one gone from there, deleted by hand, fails it) and its folders flushed to the
/// drive. What's staged of each, by index.
pub fn stage(
    plan: &Plan,
    mut copied: impl FnMut(u64, u64),
    stop: &AtomicBool,
    between: &dyn Fn() -> bool,
) -> Result<Vec<(usize, Staged)>, Stop> {
    let fail = |e: &std::io::Error, at: &Path| Stop::Failed(not_moved(e, &plan.to, at));
    match meta(&plan.staging) {
        Some(m) if m.file_type().is_dir() => {}
        Some(_) => return Err(Stop::Failed(at_path(&plan.staging, |path| NotMoved::NotAFolder { path }))),
        None => std::fs::create_dir(&plan.staging).map_err(|e| fail(&e, &plan.to))?,
    }
    let moving: Vec<(&Item, Ino, u64)> =
        plan.items.iter().filter(|i| !i.kept).filter_map(|i| i.source.map(|(ino, len)| (i, ino, len))).collect();
    let total = if plan.renames { 0 } else { moving.iter().map(|(_, _, len)| len).sum() };
    let mut done = 0;
    let mut staged = Vec::new();
    let mut copies = BTreeMap::new();
    for &(item, source, _) in &moving {
        if stop.load(Ordering::SeqCst) {
            return Err(Stop::Stopped);
        }
        let (old, at) = (plan.old(item), plan.staged(item));
        // Gone since, or something at its path that isn't the file the plan found: not carried. Unless
        // the old place itself went (its drive): the move goes back, Destination unavailable (#606).
        if reached(&plan.from, &item.path).is_none_or(|m| Ino::of(&m) != source) {
            gone_away(plan)?;
            continue;
        }
        make_folders(&plan.staging, item.at_new(), &mut Vec::new()).map_err(Stop::Failed)?;
        let renamed = match plan.renames {
            true => trash::rename_free(&old, &at),
            false => Err("on another drive".to_owned()),
        };
        // A Place never copies: one that can't be renamed (another volume mounted in the folder) fails it.
        if let (Err(detail), true) = (&renamed, plan.within) {
            return Err(Stop::Failed(NotMoved::Failed { detail: format!("{}: {detail}", old.display()) }));
        }
        if renamed.is_err() {
            let mut count = |n| {
                done += n;
                copied(done, total);
            };
            match copy(&old, &at, &mut count, stop, between) {
                Ok(original) => {
                    copies.extend(meta(&at).map(|m| (item.index, Copied { original, copy: Seen::of(&m) })));
                }
                // Deleted by hand as its copy starts: missing at the new place.
                Err(Copy::Gone) => {
                    gone_away(plan)?;
                    continue;
                }
                Err(Copy::Stopped) => return Err(Stop::Stopped),
                Err(Copy::Read(e)) => return Err(Stop::Failed(NotMoved::Failed { detail: e.to_string() })),
                Err(Copy::Create(e) | Copy::Write(e)) => return Err(fail(&e, &plan.arrival(item))),
            }
        }
        staged.push(item);
        if !between() {
            return Err(Stop::Stopped);
        }
    }
    let mut found = Vec::new();
    for item in staged {
        let len = item.source.map(|(_, len)| len);
        match meta(&plan.staged(item)).filter(|m| m.file_type().is_file() && Some(m.len()) == len) {
            Some(m) => found.push((item.index, Staged { ino: Ino::of(&m), copied: copies.get(&item.index).copied() })),
            None => return Err(Stop::Failed(at_path(&plan.arrival(item), |path| NotMoved::CopyGone { path }))),
        }
    }
    let mut folders: BTreeSet<PathBuf> = plan
        .items
        .iter()
        .filter(|i| found.iter().any(|(f, _)| *f == i.index))
        .filter_map(|i| plan.staged(i).parent().map(Path::to_owned))
        .collect();
    folders.insert(plan.staging.clone());
    for dir in folders.iter().rev() {
        sync_dir(dir).map_err(|e| fail(&e, dir))?;
    }
    Ok(found)
}

/// Whether the old destination of `plan` itself is out of reach (its drive gone): a file gone from it
/// then isn't missing, and the move fails for that reason.
fn gone_away(plan: &Plan) -> Result<(), Stop> {
    let reason = AbsolutePath::new(&plan.from).ok().and_then(|from| super::files::unavailable(&from));
    reason.map_or(Ok(()), |reason| Err(Stop::Failed(NotMoved::Unavailable { reason })))
}

enum Copy {
    Stopped,
    /// Its source isn't there to read.
    Gone,
    Read(std::io::Error),
    /// The new file couldn't be made: nothing was.
    Create(std::io::Error),
    Write(std::io::Error),
}

/// Copies the file at `from` (never through a link) to a new file at `to`, a chunk at a time, each
/// told to `copied`, then `between` (false: stop); a chunk of zeros is left a hole, as librqbit
/// leaves what it hasn't downloaded. Once `stop` is set it stops after the chunk in flight. The
/// original as its copy began, none if it was written since.
fn copy(from: &Path, to: &Path, copied: &mut dyn FnMut(u64), stop: &AtomicBool, between: &dyn Fn() -> bool) -> Result<Option<Seen>, Copy> {
    copy_noting(from, to, copied, stop, between, &|_| Ok(()))
}

/// [`copy`], telling `made` the new file as soon as it's created, before a byte is written to it.
fn copy_noting(
    from: &Path,
    to: &Path,
    copied: &mut dyn FnMut(u64),
    stop: &AtomicBool,
    between: &dyn Fn() -> bool,
    made: &dyn Fn(&std::fs::File) -> std::io::Result<()>,
) -> Result<Option<Seen>, Copy> {
    let src = match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(from) {
        Ok(src) => src,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Copy::Gone),
        Err(e) => return Err(Copy::Read(e)),
    };
    let mut dst = std::fs::OpenOptions::new().write(true).create_new(true).custom_flags(libc::O_NOFOLLOW).open(to).map_err(Copy::Create)?;
    made(&dst).map_err(Copy::Write)?;
    // A write's time is set before its bytes are all in, and a coarse clock tells no later one from
    // it: wait until no such write can be under way ([`super::files::WRITE_LAG`]), or the stop.
    let tick = super::files::tick(from).max(super::files::tick(to));
    let lag = 2 * tick + super::files::WRITE_LAG;
    let now = || src.metadata().and_then(|m| Ok((Seen::of(&m), m.modified()?))).map_err(Copy::Read);
    let young = |at: SystemTime| at.elapsed().map_or(Duration::ZERO, |ago| lag.saturating_sub(ago));
    let until = Instant::now() + lag;
    loop {
        if stop.load(Ordering::SeqCst) {
            return Err(Copy::Stopped);
        }
        let wait = young(now()?.1).min(until.saturating_duration_since(Instant::now()));
        if wait.is_zero() {
            break;
        }
        std::thread::sleep(wait.min(Duration::from_millis(50)));
    }
    let (seen, before) = now()?;
    let quiet = young(before).is_zero();
    let mut buf = vec![0; CHUNK];
    let mut at = 0;
    loop {
        let n = (&src).read(&mut buf).map_err(Copy::Read)?;
        if n == 0 {
            break;
        }
        if buf[..n].iter().all(|b| *b == 0) {
            dst.seek(std::io::SeekFrom::Current(n as i64)).map_err(Copy::Write)?;
        } else {
            dst.write_all(&buf[..n]).map_err(Copy::Write)?;
        }
        at += n as u64;
        copied(n as u64);
        if !between() || stop.load(Ordering::SeqCst) {
            return Err(Copy::Stopped);
        }
    }
    super::storage::grow(&dst, at).map_err(Copy::Write)?;
    // The copy keeps the original's modified time: its note, which follows it, still tells an edit
    // (rule 10's compare, as the torrent is added back), and so does [`as_copied`]. One written as it
    // was copied may be a mix of its bytes before and after: the copy gets a time the original never had.
    let unwritten = quiet && now()?.0 == seen;
    let time = match unwritten {
        true => before,
        false => before - 2 * tick - Duration::from_secs(1),
    };
    #[cfg(test)]
    let keeps_times = !tests::IGNORES_TIMES.get();
    #[cfg(not(test))]
    let keeps_times = true;
    if keeps_times {
        dst.set_modified(time).map_err(Copy::Write)?;
    }
    dst.sync_all().map_err(Copy::Write)?;
    Ok(unwritten.then_some(seen))
}

/// Whether the files at `original` and `copy` are as [`copy`] left them: neither written since. Told by
/// their sizes and modified times, as a note tells it, the times as near as their file systems keep them.
fn as_copied(original: &Path, copy: &Path) -> bool {
    let file = |p: &Path| meta(p).filter(|m| m.file_type().is_file());
    let (Some(o), Some(c)) = (file(original), file(copy)) else { return false };
    let (Ok(o_at), Ok(c_at)) = (o.modified(), c.modified()) else { return false };
    let apart = o_at.duration_since(c_at).unwrap_or_else(|e| e.duration());
    let tick = super::files::tick(original).max(super::files::tick(copy));
    o.len() == c.len() && (apart.is_zero() || apart < tick)
}

/// Whether the file at `part` holds nothing that the one at `whole` doesn't: a copy of it cut short.
fn part_of(part: &Path, whole: &Path) -> bool {
    let open = |p: &Path| std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(p);
    let compared = || -> std::io::Result<bool> {
        let (part, whole) = (open(part)?, open(whole)?);
        let len = part.metadata()?.len();
        if len > whole.metadata()?.len() {
            return Ok(false);
        }
        let (mut a, mut b) = (vec![0; CHUNK], vec![0; CHUNK]);
        let mut at = 0;
        while at < len {
            let n = CHUNK.min((len - at) as usize);
            part.read_exact_at(&mut a[..n], at)?;
            whole.read_exact_at(&mut b[..n], at)?;
            if a[..n].iter().zip(&b[..n]).any(|(a, b)| *a != 0 && a != b) {
                return Ok(false);
            }
            at += n as u64;
        }
        Ok(true)
    };
    compared().unwrap_or(false)
}

/// Where [`erase`] puts `file`, the one at `path`, as it looks at it the last time.
fn erasing(path: &Path, file: Ino) -> PathBuf {
    path.with_file_name(format!(".phantom-erasing-{}", file.ino))
}

/// Puts what [`erase`] put aside of `file`, the one at `path`, back there: whatever is under that name
/// (a person's file swapped in, or an empty file on exFAT, which a rename gives another inode). If
/// something's at `path` now it goes to the Trash, or if that refuses it, under a free name beside it
/// that shows, told as why.
fn back_from_aside(path: &Path, file: Ino, trash: &Trash) -> Result<(), String> {
    let aside = erasing(path, file);
    if meta(&aside).is_none() {
        return Ok(());
    }
    let back = |to: &Path| match rename_excl(&aside, to) {
        Err(e) if excl_unsupported(&e) && meta(to).is_none() => std::fs::rename(&aside, to),
        done => done,
    };
    if back(path).is_ok() {
        return Ok(());
    }
    let Err(why) = trash_it(&aside, trash) else { return Ok(()) };
    let part = |p: Option<&std::ffi::OsStr>| p.map(|p| p.to_string_lossy().into_owned());
    let (stem, dot) = (part(path.file_stem()).unwrap_or_default(), part(path.extension()).map(|e| format!(".{e}")).unwrap_or_default());
    let free = (2..100).map(|n| path.with_file_name(format!("{stem} {n}{dot}"))).find(|to| back(to).is_ok());
    Err(match free {
        Some(at) => format!("{why}; kept as {}", at.display()),
        None => format!("{why}; kept as {}", aside.display()),
    })
}

fn trash_it(path: &Path, trash: &Trash) -> Result<(), String> {
    let to = trash.take(path).map_err(|why| format!("{why:?}"))?;
    tracing::info!(path = %path.display(), to = ?to, "a move sent a file written since it was copied to the Trash");
    Ok(())
}

/// Removes `file` from `path` if `spare` says, of the path it's at, that all it holds is elsewhere;
/// else it goes to the Trash, and stays if the Trash refuses it (rule 8). It's renamed aside and looked
/// at again before it goes, so one written or swapped just after the first look is kept. Anything else at
/// `path` is left there. Why it couldn't go, if it couldn't.
fn erase(path: &Path, file: Ino, trash: &Trash, spare: &dyn Fn(&Path) -> bool) -> Result<(), String> {
    let is_at = |p: &Path| ino(p) == Some(file);
    let aside = erasing(path, file);
    if is_at(path) && spare(path) && meta(&aside).is_none() {
        #[cfg(test)]
        tests::as_it_erases(path);
        std::fs::rename(path, &aside).map_err(|e| e.to_string())?;
        // exFAT and FAT give an empty file another inode as it's renamed.
        let empty = || meta(&aside).is_some_and(|m| m.file_type().is_file() && m.len() == 0);
        if (is_at(&aside) || empty()) && spare(&aside) && std::fs::remove_file(&aside).is_ok() {
            return Ok(());
        }
        back_from_aside(path, file, trash)?;
    }
    if is_at(path) { trash_it(path, trash) } else { Ok(()) }
}

/// What [`land`] did that only it can take back, should its landing not be written ahead: the
/// files it put in place (by index), what Replace sent to the Trash for them, and the folders it
/// made. [`unland`] takes it back.
#[derive(Debug, Default)]
pub struct Landed {
    items: Vec<usize>,
    trashed: Vec<(PathBuf, Option<PathBuf>)>,
    made: Vec<PathBuf>,
}

/// Puts each staged file in its place in the new destination, each checked just before it moves:
/// the folders on its way real ones (made where they aren't there), and nothing at its path but
/// what the plan found there, as it was, and the person chose to Replace, which goes to the Trash
/// first. It takes its place only if that's free (`RENAME_EXCL`), so nothing put there meanwhile
/// is ever replaced. One already there (a start landing a move a crash cut short) has landed. Then
/// each kept one (Use existing) must still be the file the plan found, as it was. Once every one
/// has landed, their folders are flushed to the drive. Nothing in the old destination is touched: the
/// actor writes ahead that they landed (the record's `landed`), and only then does [`remove_old`]
/// run, so a move never goes back once an original is gone. One that can't take its place, or
/// folders that can't be flushed, stop it: those that had go back into staging ([`unland`]), and
/// it's why, the old destination as it was. `between` (a test's gate) after each: false stops it
/// there, as a crash.
pub fn land(plan: &Plan, trash: &Trash, progress: &Progress, between: &dyn Fn(&Path) -> bool) -> Result<Landed, NotMoved> {
    let mut landed = Landed::default();
    let mut blocked = None;
    for item in plan.items.iter().filter(|i| !i.kept && blocked.is_none()) {
        progress.made();
        let Some(staged) = item.staged else {
            // Nothing of it carried (rule 7): Replace still sends what was at its new path to the Trash.
            if let Err(why) = clear(plan, item, trash, &mut landed.trashed) {
                blocked = Some(why);
                break;
            }
            continue;
        };
        match place(plan, item, staged, trash, &mut landed.made, &mut landed.trashed) {
            Ok(()) => landed.items.push(item.index),
            Err(why) => {
                blocked = Some(why);
                break;
            }
        }
        if !between(&plan.arrival(item)) {
            return Err(NotMoved::Interrupted);
        }
    }
    // What Use existing takes is the file the plan found, as it was: one swapped or written since
    // (the person's, as the others copied) isn't taken, and the move goes back. One gone since
    // leaves its path free for the torrent's own copy ([`remove_old`]).
    if blocked.is_none() {
        blocked = plan.items.iter().filter(|i| i.kept).find_map(|item| {
            let new = plan.arrival(item);
            let changed = meta(&new).is_some_and(|m| !item.replaces.is_some_and(|s| s.is(&m)));
            changed.then(|| at_path(&new, |path| NotMoved::Taken { path }))
        });
    }
    if blocked.is_none() {
        let moved = plan.items.iter().filter(|i| !i.kept && i.staged.is_some());
        let mut parents: BTreeSet<PathBuf> = moved.filter_map(|i| plan.arrival(i).parent().map(Path::to_owned)).collect();
        parents.insert(plan.staging.clone());
        blocked = parents.iter().find_map(|dir| sync_dir(dir).err().map(|e| not_moved(&e, &plan.to, dir)));
    }
    let Some(why) = blocked else { return Ok(landed) };
    unland(plan, trash, progress, &landed);
    Err(why)
}

/// Takes back what [`land`] did (`landed`): the files it put in place go back into staging, last
/// first, and what Replace sent to the Trash for them comes back (but what a run a crash cut short
/// sent there, which stays in the Trash); then the folders it made go. [`restore`] then puts the
/// move back.
pub fn unland(plan: &Plan, trash: &Trash, progress: &Progress, landed: &Landed) {
    for item in plan.items.iter().rev().filter(|i| landed.items.contains(&i.index)) {
        progress.made();
        let (at, new) = (plan.staged(item), plan.arrival(item));
        // Landed by copy: its staged name is still here, and only the copy goes.
        if landing_note(plan, item).exists() {
            drop_landing(plan, item, trash);
            continue;
        }
        // A copy written at its new path, the person's edit: [`restore`] would erase it.
        let copied = item.staged.is_some() && item.staged != item.source.map(|(source, _)| source);
        if copied && ino(&new) == item.staged && !plan.copy_unwritten(item, &new) {
            if let Err(why) = trash.take(&new) {
                tracing::warn!(path = %new.display(), ?why, "a move that couldn't finish left a file in its new destination");
            }
            continue;
        }
        if ino(&new) != item.staged || trash::rename_free(&new, &at).is_err() {
            tracing::warn!(path = %new.display(), "a move that couldn't finish left a file in its new destination");
        }
    }
    for (path, to) in landed.trashed.iter().rev() {
        if let Some(to) = to
            && trash.give_back(to, path).is_err()
        {
            tracing::warn!(path = %path.display(), to = %to.display(), "a move that couldn't finish left a file in the Trash");
        }
    }
    // What a run a crash cut short sent to the Trash for Replace stays there: that run logged
    // where it went.
    for item in plan.items.iter().filter(|i| !i.kept && i.replaces.is_some()) {
        let new = plan.arrival(item);
        if !landed.trashed.iter().any(|(p, _)| *p == new) && ino(&new) != item.replaces.map(|s| s.ino) && ino(&new) != item.staged {
            tracing::warn!(
                path = %new.display(),
                "a move that couldn't finish: the file Replace chose here went to the Trash in a run a crash cut short, and stays there (where: that run's log line)"
            );
        }
    }
    for dir in landed.made.iter().rev() {
        let _ = std::fs::remove_dir(dir);
    }
}

/// Once every file has landed ([`land`]), and that's written ahead: what's left of the torrent's
/// files in the old destination goes (a copy's original, and the torrent's own copy of one kept,
/// Use existing, which goes to the Trash), then the folders that leaves empty there, and the
/// staging folder. Run again after a crash, it goes on from where it was, whatever is at the new
/// paths by then: it never goes back. What can't be done is told, as warnings. Use existing whose
/// file at the path is gone by then: the torrent's own copy takes the free path.
pub fn remove_old(plan: &Plan, trash: &Trash, progress: &Progress) -> Vec<String> {
    let mut warnings = Vec::new();
    for item in &plan.items {
        finish_landing(plan, item);
    }
    for item in &plan.items {
        progress.made();
        let old = plan.old(item);
        // One a crash caught as it was erased.
        if let Some((source, _)) = item.source
            && reached(&plan.from, &erasing(&item.path, source)).is_some()
            && let Err(e) = back_from_aside(&old, source, trash)
        {
            warnings.push(format!("{}: {e}", erasing(&old, source).display()));
        }
        let Some(m) = reached(&plan.from, &item.path) else { continue };
        let new = plan.arrival(item);
        // The same file: the old destination is the new one (never so, but never removed).
        if ino(&new) == Some(Ino::of(&m)) {
            continue;
        }
        let ours = item.source.is_some_and(|(source, _)| source == Ino::of(&m));
        if item.kept && ours {
            match meta(&new) {
                // The person's is gone by now: the torrent's own copy takes the free path.
                None => {
                    let placed = make_folders(&plan.to, item.at_new(), &mut Vec::new())
                        .map_err(|why| format!("{why:?}"))
                        .and_then(|()| take_place(&old, Ino::of(&m), &new, trash));
                    if let Err(e) = placed {
                        warnings.push(format!("{}, kept where it is: {e}", old.display()));
                    }
                }
                Some(m) if m.file_type().is_file() => {
                    if let Err(why) = trash.take(&old) {
                        warnings.push(format!("{}: {why:?}", old.display()));
                    }
                }
                Some(_) => warnings.push(format!("{}, kept where it is: no file at {}", old.display(), new.display())),
            }
        // Copied: it goes, unless it or its copy isn't as it was then.
        } else if ours
            && item.staged.is_some()
            && let Err(e) = erase(&old, Ino::of(&m), trash, &|old| plan.original_unwritten(item, old))
        {
            warnings.push(format!("{}: {e}", old.display()));
        }
    }
    match plan.within {
        true => tidy_within(plan),
        false => tidy_old(plan),
    }
    remove_empty(&plan.staging);
    warnings
}

/// Puts `item`'s staged file (`staged`) at its new path, checked just before: see [`land`].
fn place(
    plan: &Plan,
    item: &Item,
    staged: Ino,
    trash: &Trash,
    made: &mut Vec<PathBuf>,
    trashed: &mut Vec<(PathBuf, Option<PathBuf>)>,
) -> Result<(), NotMoved> {
    let (at, new) = (plan.staged(item), plan.arrival(item));
    // What's at its new path, as the gate's PlaceOver rows read it: the staged file itself is its own
    // once its staged name is gone (the rename landed); while that name is here, another name of it is
    // the person's (#863). A Move judges no size.
    let there = |m: Option<&std::fs::Metadata>| {
        let staged_here = ino(&at) == Some(staged);
        let note = if m.is_some_and(|m| Ino::of(m) == staged) { Noted::Same } else { Noted::None };
        let at = match m {
            None => There::Nothing,
            Some(m) if m.file_type().is_file() => There::FILE,
            Some(_) => There::NotFile,
        };
        let chose = m.is_some_and(|m| item.replaces.is_some_and(|s| s.is(m)));
        gate::may(Act::PlaceOver { staged_here }, &gate::File { note, at, gone: false }, chose)
    };
    // A copy of it a crash cut short (its staged name is still here): Phantom's own, taken back first.
    if ino(&at) == Some(staged) {
        drop_landing(plan, item, trash);
    }
    // Landed already: a start landing a move a crash cut short, its staged name gone. A name at the
    // path that is the staged file while its staged name is still here is the person's (#863): taken.
    if there(meta(&new).as_ref()) == May::Deny(Status::AsIs) {
        return Ok(());
    }
    if ino(&at) != Some(staged) {
        return Err(at_path(&new, |path| NotMoved::CopyGone { path }));
    }
    make_folders(&plan.to, item.at_new(), made)?;
    let now = meta(&new);
    match there(now.as_ref()) {
        May::Allow if now.is_none() => {}
        May::Allow => match trash.take(&new) {
            Ok(to) => {
                tracing::info!(path = %new.display(), to = ?to, "Replace sent the file at a new path to the Trash");
                trashed.push((new.clone(), to));
            }
            Err(why) => return Err(NotMoved::Failed { detail: format!("{}: {why:?}", new.display()) }),
        },
        May::Deny(_) => return Err(at_path(&new, |path| NotMoved::Taken { path })),
    }
    match rename_excl(&at, &new) {
        Err(e) if excl_unsupported(&e) => land_by_copy(plan, item, &at, &new, trash),
        done => done,
    }
    .map_err(|e| not_moved(&e, &plan.to, &new))
}

/// Whether a failed exclusive rename says the drive can't do one (exFAT: `renamex_np` fails with
/// ENOTSUP, #904), rather than that the rename failed.
fn excl_unsupported(e: &std::io::Error) -> bool {
    e.raw_os_error() == Some(libc::ENOTSUP)
}

/// Where a copy that lands `item` is noted in staging: the new file's volume and inode, written
/// before its first byte, so a crash, an [`unland`] and a [`restore`] know the file at the new path
/// as Phantom's own (made with `O_EXCL`: only ever where nothing was).
fn landing_note(plan: &Plan, item: &Item) -> PathBuf {
    plan.staging.join(format!(".phantom-landing-{}", item.index))
}

/// Puts the staged file at `at` at `new` on a drive with no exclusive rename: a new file created
/// with `O_EXCL` (so nothing there is ever replaced: EEXIST, which is Taken), noted in staging, then
/// the bytes copied and flushed to the drive (`sync_all` is `F_FULLFSYNC` on macOS). The staged name
/// stays, as the plan's own copy of it, until [`remove_old] (the landing is written ahead): so
/// [`unland`] and [`restore`] go back by removing the file at `new`, and a crash mid-copy is run
/// again from a clean path ([`drop_landing`]).
fn land_by_copy(plan: &Plan, item: &Item, at: &Path, new: &Path, trash: &Trash) -> std::io::Result<()> {
    let note = landing_note(plan, item);
    drop(std::fs::OpenOptions::new().write(true).create_new(true).open(&note)?);
    let tell = |m: Ino| {
        let mut file = std::fs::OpenOptions::new().write(true).truncate(true).open(&note)?;
        file.write_all(format!("{}:{}", m.dev, m.ino).as_bytes())?;
        file.sync_all()
    };
    let first = std::cell::Cell::new(None);
    let made = |dst: &std::fs::File| {
        let m = Ino::of(&dst.metadata()?);
        first.set(Some(m));
        tell(m)
    };
    match copy_noting(at, new, &mut |_| {}, &AtomicBool::new(false), &|| true, &made) {
        // exFAT and FAT give a file another inode at its first write, and an empty one as its time is set.
        Ok(_) => match ino(new) {
            Some(now) if first.get() != Some(now) => tell(now),
            _ => Ok(()),
        },
        // Nothing made: the path was taken (or couldn't be made); nothing of Phantom's is there.
        Err(Copy::Create(e)) => {
            let _ = std::fs::remove_file(&note);
            Err(e)
        }
        Err(failed) => {
            drop_landing(plan, item, trash);
            Err(match failed {
                Copy::Read(e) | Copy::Write(e) | Copy::Create(e) => e,
                Copy::Gone => std::io::ErrorKind::NotFound.into(),
                Copy::Stopped => std::io::Error::other("stopped"),
            })
        }
    }
}

/// The file [`land_by_copy`] made at `item`'s new path, if it's still the file noted (by inode), or
/// if the note was made before the file was and that's an empty one: removed (to the Trash if it's not
/// the staged file's copy any more, whole or cut short), and the note with it.
/// Anything else there is not Phantom's and stays.
fn drop_landing(plan: &Plan, item: &Item, trash: &Trash) {
    let note = landing_note(plan, item);
    let Ok(text) = std::fs::read_to_string(&note) else { return };
    let new = plan.arrival(item);
    let staged = plan.staged(item);
    match text.split_once(':').and_then(|(d, i)| Some(Ino { dev: d.parse().ok()?, ino: i.parse().ok()? })) {
        Some(noted) => {
            let _ = back_from_aside(&new, noted, trash);
            // Looked at before it's read through, so one written meanwhile isn't the same.
            let seen = meta(&new).map(|m| Seen::of(&m));
            let copy = as_copied(&staged, &new) || part_of(&new, &staged);
            let spare = |new: &Path| copy && meta(new).is_some_and(|m| seen.is_some_and(|seen| seen.is(&m)));
            if let Err(why) = erase(&new, noted, trash, &spare) {
                tracing::warn!(path = %new.display(), why, "a move left its copy of a file in its new destination");
            }
        }
        None if meta(&new).is_some_and(|m| m.file_type().is_file() && m.len() == 0) => drop(std::fs::remove_file(&new)),
        None => {}
    }
    let _ = std::fs::remove_file(&note);
}

/// The files a landing by copy made (#904), by index, as their notes tell: the files at their new
/// paths that are Phantom's own byte copies of its staged ones, so a torrent's note of the staged
/// file follows each (rule 1). Read before [`remove_old`] takes the notes away; a run a crash cut
/// short has none to tell, and its files are checked in full.
pub fn copied_by_landing(plan: &Plan) -> BTreeMap<usize, Ino> {
    let noted = |item: &Item| {
        let text = std::fs::read_to_string(landing_note(plan, item)).ok()?;
        let (d, i) = text.split_once(':')?;
        let noted = Ino { dev: d.parse().ok()?, ino: i.parse().ok()? };
        (ino(&plan.arrival(item)) == Some(noted) && ino(&plan.staged(item)) == item.staged).then_some(noted)
    };
    plan.items.iter().filter_map(|item| Some((item.index, noted(item)?))).collect()
}

/// A landing by copy that's written ahead as done: its staged name goes, and its note.
fn finish_landing(plan: &Plan, item: &Item) {
    let note = landing_note(plan, item);
    let Ok(text) = std::fs::read_to_string(&note) else { return };
    let noted = text.split_once(':').and_then(|(d, i)| Some(Ino { dev: d.parse().ok()?, ino: i.parse().ok()? }));
    let staged = plan.staged(item);
    if noted.is_some() && noted == ino(&plan.arrival(item)) && ino(&staged) == item.staged {
        let _ = std::fs::remove_file(&staged);
    }
    let _ = std::fs::remove_file(&note);
}

/// Sends what Replace chose at `item`'s new path to the Trash, for a file of which nothing is carried:
/// only the file the plan found there, as it was. Something else there blocks it, as in [`place`].
fn clear(plan: &Plan, item: &Item, trash: &Trash, trashed: &mut Vec<(PathBuf, Option<PathBuf>)>) -> Result<(), NotMoved> {
    let Some(seen) = item.replaces else { return Ok(()) };
    let new = plan.arrival(item);
    match meta(&new) {
        None => Ok(()),
        Some(m) if seen.is(&m) => match trash.take(&new) {
            Ok(to) => {
                tracing::info!(path = %new.display(), to = ?to, "Replace sent the file at a new path to the Trash");
                trashed.push((new, to));
                Ok(())
            }
            Err(why) => Err(NotMoved::Failed { detail: format!("{}: {why:?}", new.display()) }),
        },
        Some(_) => Err(at_path(&new, |path| NotMoved::Taken { path })),
    }
}

/// Renames `from` to `to` only if nothing is at `to`, as an error the system gives.
fn rename_excl(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(std::io::Error::other);
    let (from, to) = (c(from)?, c(to)?);
    #[cfg(test)]
    if tests::NO_EXCLUSIVE_RENAME.load(Ordering::SeqCst) {
        return Err(std::io::Error::from_raw_os_error(libc::ENOTSUP));
    }
    crate::platform::rename_excl(&from, &to)
}

/// Moves the file at `from` to `to` only if nothing is at `to`: renamed, or across drives copied
/// (holes stay holes) and then `file`, the one at `from`, removed ([`erase`]).
fn take_place(from: &Path, file: Ino, to: &Path, trash: &Trash) -> Result<(), String> {
    match rename_excl(from, to) {
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {}
        done => return done.map_err(|e| e.to_string()),
    }
    let made = std::cell::Cell::new(None);
    let note = |dst: &std::fs::File| {
        made.set(Some(Ino::of(&dst.metadata()?)));
        Ok(())
    };
    match copy_noting(from, to, &mut |_| {}, &AtomicBool::new(false), &|| true, &note) {
        Ok(original) => {
            let unwritten = |from: &Path| meta(from).is_some_and(|m| original.is_some_and(|o| o.unwritten(&m)));
            erase(from, file, trash, &unwritten)
        }
        Err(failed) => {
            if let Some(made) = made.get() {
                erase(to, made, trash, &|to| part_of(to, from))?;
            }
            Err(match failed {
                Copy::Read(e) | Copy::Write(e) | Copy::Create(e) => e.to_string(),
                Copy::Gone => "gone".to_owned(),
                Copy::Stopped => "stopped".to_owned(),
            })
        }
    }
}

/// Puts back what [`stage`] did: each staged file that is its source (renamed) back to its path in
/// the old destination, the folders on its way made again where they're gone (never through a
/// link), never over anything there; each other (copied) removed, while its original is there as
/// the plan found it. One whose original is gone (deleted by hand meanwhile) stays gone: its copy
/// goes to the Trash, the Trash's own way, and so does one renamed whose old path can't be had
/// (something of the person's there now, or where a folder goes). Then the staging folder goes. A
/// start after a crash runs it again: what's back already is.
pub fn restore(plan: &Plan, trash: &Trash, progress: &Progress) -> Restored {
    let mut restored = Restored::default();
    for item in plan.items.iter().filter(|i| !i.kept) {
        progress.made();
        // A landing by copy a crash cut short: the copy at the new path goes, the staged file is whole.
        drop_landing(plan, item, trash);
        let (Some((source, len)), Some(at)) = (item.source, meta(&plan.staged(item)).filter(|m| m.file_type().is_file())) else {
            continue;
        };
        let (staged, old) = (plan.staged(item), plan.old(item));
        let undone = match Ino::of(&at) == source {
            true => match meta(&old) {
                None => make_folders(&plan.from, &item.path, &mut Vec::new())
                    .map_err(|why| format!("{why:?}"))
                    .and_then(|()| rename_excl(&staged, &old).map_err(|e| e.to_string())),
                Some(_) => Err("something else is at its path".into()),
            },
            false => match reached(&plan.from, &item.path).is_some_and(|m| Ino::of(&m) == source && m.len() == len) {
                // What's staged under its name isn't its copy: the person's, taken back with it.
                true if item.staged.is_some_and(|copy| copy.ino != at.ino()) => Err("another file took its place".into()),
                true if item.staged.is_some() && !plan.copy_unwritten(item, &staged) => Err("it was written since it was copied".into()),
                true => std::fs::remove_file(&staged).map_err(|e| e.to_string()),
                false => Err("its original is gone".into()),
            },
        };
        if let Err(why) = undone {
            match trash.take(&staged) {
                Ok(to) => {
                    tracing::info!(path = %old.display(), to = ?to, why, "a move going back sent the torrent's copy of a file to the Trash")
                }
                Err(e) => restored.warnings.push(format!("{}: {why}, and it couldn't go to the Trash: {e:?}", staged.display())),
            }
        }
    }
    remove_empty(&plan.staging);
    restored
}

/// The folders of the torrent's own folder in the old destination left with nothing but litter go.
fn tidy_old(plan: &Plan) {
    let own: BTreeSet<PathBuf> = plan.items.iter().filter_map(|i| i.path.components().next()).map(|c| plan.from.join(c)).collect();
    for folder in own.into_iter().filter(|f| meta(f).is_some_and(|m| m.file_type().is_dir())) {
        trash::tidy(&folder);
    }
}

/// The folders a Place (#358) emptied go, with `rmdir` (only an empty one goes: a `.DS_Store` or a file of
/// the person's keeps it), from each moved file's old folder up to, and never, the torrent's own folder.
fn tidy_within(plan: &Plan) {
    let moved = plan.items.iter().filter(|i| i.staged.is_some() && i.renamed.is_some());
    let folders: BTreeSet<PathBuf> =
        moved.flat_map(|i| i.path.ancestors().skip(1).filter(|a| a.components().count() > 1).map(Path::to_owned)).collect();
    // Deepest first.
    for folder in folders.iter().rev() {
        let at = plan.from.join(folder);
        if meta(&at).is_some_and(|m| m.file_type().is_dir()) {
            let _ = std::fs::remove_dir(at);
        }
    }
}

/// Removes `dir` and the folders in it, deepest first, while they're empty; never through a link.
fn remove_empty(dir: &Path) {
    if !meta(dir).is_some_and(|m| m.file_type().is_dir()) {
        return;
    }
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            remove_empty(&e.path());
        }
    }
    let _ = std::fs::remove_dir(dir);
}

#[cfg(test)]
pub(crate) mod tests;
