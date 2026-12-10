//! Undo ([ADR 0008]): what a Remove or a Delete changed, kept as what it takes to reverse it, an
//! [`Entry`], on a stack of the last [`::undo::DEPTH`] ([`machine`]). An undo is a command of its
//! own: it puts back from the Trash what Delete moved there ([`super::trash::put_back`]), then adds
//! the torrent again as it was, from its [`Stash`]: the .torrent and librqbit's `.bitv` (the pieces
//! it had), so it comes back with its progress and without a full check. librqbit deletes both
//! from its session folder when a torrent goes, so they're hard-linked aside first, while the
//! torrent is still whole: a link shares the file, so librqbit's last save, as it drops the
//! torrent, lands in the stash too.
//!
//! Every step is on the stack from the moment its command comes (#190), running ([`Running`]) until
//! it ends with what reverses it, an [`Entry`].
//!
//! Kept in the data dir, next to the store: `undo.json`, the stack and the steps under way (what a
//! crash cut short is dropped at the next start, with the entries of the torrents it touched: rule
//! 9), and `undo/`, a folder per stash. A stash goes once neither the stack nor a torrent's record
//! names it.
//!
//! [ADR 0008]: ../../../docs/adr/0008-undo-is-inverse-commands-in-the-service.md

pub mod machine;

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use ::undo::Part;
use anyhow::{Context, Result};
use proto::{Named, Priority, TorrentCommand, TorrentId, TorrentInfo, UndoAction, Undoable};
use serde::{Deserialize, Serialize};
use tracing::warn;

use super::notes::Note;
use super::store::{Record, Saved};
use super::trash::{Identity, Trashed, identity};

const FILE: &str = "undo.json";
const STASHES: &str = "undo";
/// Where an older build kept what librqbit wrote into the files Moves to Trash took: deleted at a
/// start (`parts.rs` keeps it now).
pub const OLD_PARTS: &str = "undo-parts";

/// What it takes to reverse one Remove, Delete, Move to Trash, Rename, Place or priority change.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Entry {
    pub action: UndoAction,
    /// The torrent's name, or its info hash.
    pub name: String,
    pub info_hash: String,
    /// The id it had, which it gets again.
    pub id: TorrentId,
    pub back: Back,
    /// What Delete moved to the Trash, which goes back first: none for a Remove.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub put_back: Vec<Trashed>,
    /// How its torrent was listed when the command came: what clients see of it while it's undone,
    /// until it's back (#190).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listed: Option<Seen>,
}

/// A torrent as clients saw it listed when a step's command came. Its lifecycle meanwhile isn't
/// kept: it's what the step's undo brings back, rebuilt from the undo's own record
/// (`Actor::coming_back`), so it's the same after a restart.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Seen {
    pub info: TorrentInfo,
}

/// A step running (#190): its command came and it hasn't ended.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Running {
    /// A Move to Trash's count is of the files asked about, until it ends.
    pub action: UndoAction,
    pub name: String,
    pub info_hash: String,
    pub id: TorrentId,
    /// How its torrent was listed when the command came, as [`Entry::listed`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listed: Option<Seen>,
    /// A Move to Trash's, once it starts: each file asked about with the priority it had. What it
    /// moves isn't written ahead: a crash drops it (ADR 0015).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub previous: Vec<(usize, Priority, PathBuf)>,
    /// A Move to Trash's files, by index, as asked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asked: Vec<usize>,
    /// A Rename's (#331): the name it gives, and, written ahead once it starts, the one it had.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renaming: Option<Renaming>,
    /// A Place's (#358): where its files go, and, written ahead once it starts, where they were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placing: Option<Placing>,
    /// A priority change's (#1032): the priority it sets the files `asked`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setting: Option<Priority>,
}

/// Where a Place's files go or were, by librqbit's index: each one's path in the torrent's own folder,
/// `None` its info's.
pub type Places = BTreeMap<usize, Option<proto::FilePath>>;

/// A Place under way (#358): where it puts the torrent's files, as asked, what its clash dialog answered
/// for what's there (none if it wasn't asked), and, once it starts, where each of them is going (as
/// decided, the files already there left out) and where each was, which its undo gives back.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Placing {
    pub to: Places,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clash: Option<proto::Answered>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<Places>,
}

/// A Rename under way: the name it gives the torrent on disk, what its clash dialog answered for
/// what's there (none if it wasn't asked), and the name it had there as it started (none until
/// then), which its undo gives it back.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Renaming {
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clash: Option<proto::Answered>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
}

impl Running {
    pub fn undoable(&self, seq: u64) -> Undoable {
        Undoable { seq, action: self.action, torrents: vec![Named { id: self.id, name: self.name.clone() }] }
    }
}

/// What clients see of the undo stack, oldest first: each action, running or done.
pub fn stacked(state: &::undo::State<Running, Entry, TorrentCommand>) -> Vec<Undoable> {
    state.stack().iter().filter_map(|p| undoable(state, p.seq)).collect()
}

/// The undos under way: what each part puts back.
#[cfg(test)]
pub fn undoing(state: &::undo::State<Running, Entry, TorrentCommand>) -> impl Iterator<Item = &Entry> {
    state.steps().flat_map(|(_, s)| match &s.what {
        ::undo::What::Undo { parts, .. } => parts.values().filter_map(Part::doing).collect(),
        ::undo::What::Action(_) | ::undo::What::Command(_) => Vec::new(),
    })
}

/// What clients see of action `seq` on the stack, running or done: its torrents, but those whose
/// part changed nothing.
pub fn undoable(state: &::undo::State<Running, Entry, TorrentCommand>, seq: u64) -> Option<Undoable> {
    let done = state.stack().iter().find(|p| p.seq == seq).and_then(|p| p.done.as_ref());
    let parts: Vec<Undoable> = match (done, state.step(seq).map(|s| &s.what)) {
        (Some(done), _) => done.values().map(|e| e.undoable(seq)).collect(),
        (None, Some(::undo::What::Action(parts))) => parts
            .values()
            .filter_map(|p| match p {
                Part::Doing(r) => Some(r.undoable(seq)),
                Part::Over(Some(e)) => Some(e.undoable(seq)),
                Part::Over(None) => None,
            })
            .collect(),
        (None, Some(::undo::What::Undo { .. } | ::undo::What::Command(_)) | None) => Vec::new(),
    };
    merged(parts)
}

/// The parts of one entry as one: a Delete if any part is one (a Delete of a torrent without info
/// is a Remove), its torrents in order.
fn merged(parts: Vec<Undoable>) -> Option<Undoable> {
    let mut parts = parts.into_iter();
    let mut one = parts.next()?;
    for part in parts {
        if part.action == UndoAction::Delete {
            one.action = UndoAction::Delete;
        }
        one.torrents.extend(part.torrents);
    }
    Some(one)
}

/// How the torrent comes back.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Back {
    /// It left the list: it's added again with this record (its destination, what's wanted, its
    /// seeding round), from `source`.
    Gone { saved: Saved, source: Source },
    /// It's still in the list, stopped, its files partly in the Trash (a partial Delete): it's
    /// taken out and added again from its stash, with its record as it is then: a Pause since
    /// its Delete holds.
    InList { stash: Stash },
    /// Only files were moved (#151): the torrent never left the list. Undoing puts back from the
    /// Trash those of them still there, and each file asked about (every file the trash was asked
    /// for, by index and path, including those that weren't on disk) back to its priority
    /// `previous`, except a file that was moved and didn't come back, which stays Off. Then it checks
    /// the torrent (ADR 0014): librqbit let go of their pieces as they went. What's at a file's path
    /// since, Phantom's new download there among it, isn't put back over (ADR 0015).
    Files {
        previous: Vec<(usize, Priority, PathBuf)>,
        /// The notes of the files as they went (#374): each put back as the same file is the torrent's
        /// again, as it was, before the check, which would take one it had nothing of for the person's.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        notes: BTreeMap<usize, Note>,
    },
    /// A Rename (#331): the torrent never left the list, and its undo renames it back to `name` on
    /// disk, from where it is and whatever name it has then (#1032), as a Rename does: never over
    /// anything at that name.
    Renamed { name: String },
    /// A Place (#358): its undo places the files back where they `was`, from wherever they are then
    /// (#1032), as a Place does, asking no clash.
    Placed { was: Places },
    /// A priority change (#1032): its undo sets each file it changed back to the priority it had,
    /// `previous`, by index, as the person's command does; never Normal over a file at its path that
    /// no note names (`CantUndo::Changed`).
    Priorities { previous: Vec<(usize, Priority)> },
}

/// What a torrent is added again from.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Stash(Stash),
    /// One without info has nothing in librqbit to keep: its magnet link, made from its info hash,
    /// name and trackers.
    Magnet(String),
}

/// A torrent kept aside: a folder in `undo/` with its .torrent and the pieces it had. Where its
/// files go and which it gets are its record's (#45).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stash {
    pub dir: PathBuf,
    /// Each of its files as it was when kept ([`super::trash::identity`]; `None`: not there). The
    /// pieces it had hold only while every one is still so.
    #[serde(default)]
    pub files: Vec<(PathBuf, Option<Identity>)>,
}

impl Entry {
    pub fn undoable(&self, seq: u64) -> Undoable {
        Undoable { seq, action: self.action, torrents: vec![Named { id: self.id, name: self.name.clone() }] }
    }

    /// A Delete takes the place of a Delete of the same torrent (by id: one added again since is
    /// another) before it: its partial Delete, whose items its own hold too, or itself, ended
    /// again at a start after a crash.
    pub fn absorbs(&self, older: &Entry) -> bool {
        self.action == UndoAction::Delete && older.action == UndoAction::Delete && self.id == older.id
    }

    /// The stashes it names.
    fn stashes(&self) -> impl Iterator<Item = &Path> {
        let (named, saved) = match &self.back {
            Back::Gone { saved, source } => (
                match source {
                    Source::Stash(s) => Some(s),
                    Source::Magnet(_) => None,
                },
                saved.stash.as_ref(),
            ),
            Back::InList { stash } => (Some(stash), None),
            Back::Files { .. } | Back::Renamed { .. } | Back::Placed { .. } | Back::Priorities { .. } => (None, None),
        };
        named.into_iter().chain(saved).map(|s| s.dir.as_path())
    }
}

impl Stash {
    /// The .torrent's bytes.
    pub fn torrent(&self) -> Result<Vec<u8>> {
        std::fs::read(self.dir.join("torrent")).with_context(|| format!("the stash in {} has no .torrent", self.dir.display()))
    }

    /// Whether every file is the one it kept, or none is at its path as none was: a rename, as to the
    /// Trash and back, keeps a file so, and so does an edit in place (only its pieces are checked again,
    /// `notes::edited`); another put there instead doesn't.
    pub fn same_files(&self) -> bool {
        self.files.iter().all(|(path, seen)| match (identity(path), seen) {
            (Some(now), Some(seen)) => now.is(seen) && now.file.is_some() == seen.file.is_some(),
            (now, seen) => now.is_none() && seen.is_none(),
        })
    }

    /// Whether its .torrent can be read and parsed: whether it can be added again.
    pub fn readable(&self) -> bool {
        self.torrent().is_ok_and(|bytes| librqbit::torrent_from_bytes(&bytes).is_ok())
    }

    /// Puts the pieces it had where librqbit looks for them when it adds the torrent: a copy, so
    /// librqbit's writes don't change the stash, which stays until the undo is over. Written anew and
    /// renamed in (`bitv::put`), never copied over: a torrent librqbit didn't have while it was aside
    /// (halted, Missing files) left its pieces file the stash's own, hard-linked, and a copy of a file
    /// onto itself empties it (#894).
    pub fn restore_pieces(&self, bitv: &Path) -> Result<()> {
        let saved = self.dir.join("bitv");
        if saved.exists() {
            let pieces = std::fs::read(&saved).with_context(|| format!("failed to read {}", saved.display()))?;
            super::bitv::put(bitv, &pieces).with_context(|| format!("failed to put back {}", bitv.display()))?;
        }
        Ok(())
    }

    /// The pieces it had, for waiting on librqbit's last save.
    pub fn bitv(&self) -> PathBuf {
        self.dir.join("bitv")
    }
}

/// Keeps the torrent with `info_hash` aside: its .torrent, `torrent`'s bytes, and its `.bitv`,
/// hard-linked from librqbit's `session` folder; with each of its `files` as it is now.
pub fn stash(data_dir: &Path, info_hash: &str, torrent: &[u8], files: &[PathBuf]) -> Result<Stash> {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dir = data_dir.join(STASHES).join(format!("{info_hash}-{nanos}"));
    std::fs::create_dir_all(&dir).with_context(|| format!("failed to make {}", dir.display()))?;
    let session = super::session_folder(data_dir);
    std::fs::write(dir.join("torrent"), torrent).context("failed to keep the .torrent")?;
    // No pieces saved yet: it comes back checked.
    let _ = std::fs::hard_link(super::bitv::path(&session, info_hash), dir.join("bitv"));
    let files = files.iter().map(|f| (f.clone(), identity(f))).collect();
    Ok(Stash { dir, files })
}

/// The stash `stash` made for the torrent with `info_hash` while its destination was away, found again
/// after a restart: its folder in `undo/` is named by the hash, the newest one if several. One whose
/// .torrent can't be read or parsed, or whose pieces can't be read, is none: never trusted (rule 10 then
/// checks the torrent in full).
pub fn found(data_dir: &Path, info_hash: &str) -> Option<Stash> {
    let prefix = format!("{info_hash}-");
    let newest = std::fs::read_dir(data_dir.join(STASHES))
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with(&prefix)))
        .max_by_key(|e| e.file_name())?;
    let stash = Stash { dir: newest.path(), files: Vec::new() };
    (stash.readable() && std::fs::read(stash.bitv()).is_ok()).then_some(stash)
}

/// The stack as kept, loaded at start: never failing, as Undo is a convenience and the service
/// must start. A file that doesn't read whole (not JSON, or an older or newer build's) is no stack:
/// it's kept beside it as `undo.invalid.json`, as a bad `settings.json` is, before the next save
/// writes over it. Nothing in it is repaired.
pub fn load(dir: &Path) -> ::undo::State<Running, Entry, TorrentCommand> {
    let path = dir.join(FILE);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return ::undo::State::default(),
        Err(e) => {
            warn!(error = %e, "can't read {FILE}: nothing to undo");
            return ::undo::State::default();
        }
    };
    match serde_json::from_slice::<Kept>(&bytes) {
        Ok(kept) => ::undo::State::restored(kept.stack, kept.steps, kept.left, kept.last),
        Err(e) => {
            warn!(error = %e, "{FILE} doesn't read: nothing to undo, the file kept as undo.invalid.json");
            if let Err(e) = std::fs::write(proto::files::invalid_copy(&path), &bytes) {
                warn!(error = %e, "failed to keep the invalid {FILE}");
            }
            ::undo::State::default()
        }
    }
}

/// What `undo.json` holds: the stack, the steps under way, why entries left, the last seq given.
#[derive(Deserialize)]
struct Kept {
    stack: Vec<::undo::Pressed<Entry>>,
    steps: BTreeMap<u64, ::undo::Step<Running, Entry, TorrentCommand>>,
    left: Vec<proto::Left>,
    last: u64,
}

pub fn save(dir: &Path, state: &::undo::State<Running, Entry, TorrentCommand>) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(&serde_json::to_vec_pretty(state)?)?;
    tmp.as_file().sync_all()?;
    tmp.persist(dir.join(FILE))?;
    Ok(())
}

/// The ids the entries of `state` bring torrents back under: none of them may be given to another
/// torrent, whatever the records hold (a database set aside at a start holds none).
pub fn ids(state: &::undo::State<Running, Entry, TorrentCommand>) -> impl Iterator<Item = TorrentId> + '_ {
    entries(state).flat_map(|e| {
        let saved = match &e.back {
            Back::Gone { saved, .. } => Some(saved.id),
            Back::InList { .. } | Back::Files { .. } | Back::Renamed { .. } | Back::Placed { .. } | Back::Priorities { .. } => None,
        };
        std::iter::once(e.id).chain(saved)
    })
}

/// Every entry on the stack, and of the steps under way, an undo's or an action's part over.
fn entries(state: &::undo::State<Running, Entry, TorrentCommand>) -> impl Iterator<Item = &Entry> {
    let done = state.stack().iter().filter_map(|p| p.done.as_ref()).flat_map(|d| d.values());
    // An action's parts over hold what undoes them until the action is committed.
    let undoing = state.steps().flat_map(|(_, s)| match &s.what {
        ::undo::What::Undo { parts, .. } => parts.values().filter_map(Part::doing).collect(),
        ::undo::What::Action(parts) => parts
            .values()
            .filter_map(|p| match p {
                Part::Over(Some(e)) => Some(e),
                Part::Over(None) | Part::Doing(_) => None,
            })
            .collect(),
        ::undo::What::Command(_) => Vec::<&Entry>::new(),
    });
    done.chain(undoing)
}

/// Removes the stashes in `undo/` that nothing names any more: not `state`, nor any of `records`
/// (an undo's, or a move's), nor any torrent's `aside` (the pieces kept while its destination is away).
/// A let-go's is never named: it's gone once the let-go ends.
pub fn tidy<'a>(
    dir: &Path,
    state: &::undo::State<Running, Entry, TorrentCommand>,
    records: impl Iterator<Item = &'a Record>,
    aside: impl Iterator<Item = &'a Stash>,
) {
    let mut named: BTreeSet<&Path> = entries(state).flat_map(Entry::stashes).collect();
    named.extend(aside.map(|s| s.dir.as_path()));
    for saved in records {
        let moving = saved.moving.as_ref().and_then(|m| m.stash.as_ref());
        named.extend(saved.stash.iter().chain(moving).map(|s| s.dir.as_path()));
    }
    for entry in std::fs::read_dir(dir.join(STASHES)).into_iter().flatten().flatten() {
        if !named.contains(entry.path().as_path())
            && let Err(e) = std::fs::remove_dir_all(entry.path())
        {
            warn!(path = %entry.path().display(), error = %e, "failed to remove a stash");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn a_magnet_link_names_the_hash_name_and_trackers() {
        let hash = "00000000000000000000000000000000000000ab";
        let link = proto::magnet(hash, Some("Big Buck"), &["http://t/announce".into()]);
        assert_eq!(link, format!("magnet:?xt=urn:btih:{hash}&dn=Big%20Buck&tr=http%3A%2F%2Ft%2Fannounce"));
        let parsed = librqbit::Magnet::parse(&link).unwrap();
        assert_eq!((parsed.name.as_deref(), parsed.trackers), (Some("Big Buck"), vec!["http://t/announce".to_owned()]));
    }

    #[test]
    fn the_stack_loads_back_as_saved() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()), ::undo::State::default(), "nothing saved yet");
        let state = machine::sample_state();
        save(dir.path(), &state).unwrap();
        assert_eq!(load(dir.path()), state);
        assert!(!dir.path().join("undo.invalid.json").exists(), "nothing dropped, nothing kept aside");
    }

    /// A file that doesn't read whole is no stack, however much of it would: nothing is repaired
    /// (no migration code), and the file is kept aside.
    #[test]
    fn a_stack_that_doesnt_read_whole_is_reset_and_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("undo.json");
        let good = serde_json::to_value(machine::sample_state()).unwrap();
        let mut one_bad = good.clone();
        one_bad["stack"].as_array_mut().unwrap().insert(1, serde_json::json!({"action": "move"}));
        for bytes in [b"not json".to_vec(), b"[1, 2]".to_vec(), serde_json::to_vec(&one_bad).unwrap()] {
            std::fs::write(&path, &bytes).unwrap();
            let _ = std::fs::remove_file(dir.path().join("undo.invalid.json"));
            assert_eq!(load(dir.path()), ::undo::State::default());
            assert_eq!(std::fs::read(dir.path().join("undo.invalid.json")).unwrap(), bytes, "kept aside");
        }
    }

    #[test]
    fn a_stash_goes_once_nothing_names_it() {
        let dir = tempfile::tempdir().unwrap();
        let kept = stash(dir.path(), "aa", b"t", &[]).unwrap();
        let named_by_a_record = stash(dir.path(), "bb", b"t", &[]).unwrap();
        let unnamed = stash(dir.path(), "cc", b"t", &[]).unwrap();
        let mut entry = machine::samples(1).pop().unwrap();
        entry.back = Back::InList { stash: kept.clone() };
        let one = std::iter::once(entry.id).collect();
        let done = Some(BTreeMap::from([(entry.id, entry)]));
        let state = ::undo::State::restored(vec![::undo::Pressed { seq: 1, torrents: one, done }], Default::default(), [], 1);
        let destination = proto::AbsolutePath::new("/x").unwrap();
        let mut record = Record::new("bb".into(), 1, None, destination, Vec::new(), Default::default());
        record.stash = Some(named_by_a_record.clone());
        tidy(dir.path(), &state, std::iter::once(&record), std::iter::empty());
        assert!(kept.dir.exists() && named_by_a_record.dir.exists());
        assert!(!unnamed.dir.exists());
        assert_eq!(std::fs::read(kept.dir.join("torrent")).unwrap(), b"t", "the .torrent, without one in the session folder");
    }

    /// A Move to Trash takes the place of no entry and no entry takes its: the torrent stays in the
    /// list, so it's a step of its own on the stack.
    #[test]
    fn a_file_trash_absorbs_nothing_and_is_absorbed_by_nothing() {
        let entries = machine::samples(12);
        let files: Vec<&Entry> = entries.iter().filter(|e| matches!(e.back, Back::Files { .. })).collect();
        assert!(!files.is_empty());
        for f in &files {
            let same_torrent = Entry { id: f.id, action: UndoAction::Delete, ..entries[1].clone() };
            assert!(entries.iter().all(|e| !f.absorbs(e)), "it absorbs none");
            assert!(!same_torrent.absorbs(f), "a Delete of its torrent doesn't take its place");
        }
    }
}
