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
use proto::{Priority, TorrentId, TorrentInfo, UndoAction, Undoable};
use serde::{Deserialize, Serialize};
use tracing::warn;

use super::notes::Note;
use super::store::{Record, Saved};
use super::trash::{self, Trashed, identity};

const FILE: &str = "undo.json";
const STASHES: &str = "undo";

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
    /// How its torrent was listed when its step started: what clients see of it while it's undone,
    /// until it's back (#190).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listed: Option<Seen>,
}

/// A torrent as clients saw it listed when a step came, or a Remove or a Delete started. Its lifecycle meanwhile isn't
/// kept: it's what the step's undo brings back, rebuilt from the undo's own record
/// (`Actor::coming_back`), so it's the same after a restart.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Seen {
    pub info: TorrentInfo,
}

/// A step running (#190): its command came and it hasn't ended.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Running {
    pub name: String,
    pub info_hash: String,
    pub id: TorrentId,
    /// How its torrent was listed when the command came, then, of a Remove or a Delete, when it started:
    /// [`Entry::listed`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listed: Option<Seen>,
    pub doing: Doing,
}

/// What a running action does, with what that takes.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Doing {
    Remove,
    Delete,
    TrashFiles {
        /// The files, by index, as asked.
        asked: Vec<usize>,
        /// Once it starts: each file asked about with the priority it had. What it moves isn't
        /// written ahead: a crash while it moves them drops it (ADR 0015).
        previous: Vec<(usize, Priority, PathBuf)>,
    },
    /// A Rename (#331).
    Rename(Renaming),
    /// A Place (#358).
    PlaceFiles(Placing),
    /// A priority change (#1032): the files `asked`, set to `priority`.
    SetPriority {
        asked: Vec<usize>,
        priority: Priority,
    },
}

impl Doing {
    /// The action, as clients name it: a Move to Trash's and a Place's count is of the files asked
    /// about, until it ends.
    pub fn action(&self) -> UndoAction {
        match self {
            Doing::Remove => UndoAction::Remove,
            Doing::Delete => UndoAction::Delete,
            Doing::TrashFiles { asked, .. } => UndoAction::TrashFiles { count: asked.len() },
            Doing::Rename(_) => UndoAction::Rename,
            Doing::PlaceFiles(placing) => UndoAction::PlaceFiles { count: placing.to.len() },
            Doing::SetPriority { asked, .. } => UndoAction::SetPriority { count: asked.len() },
        }
    }
}

/// Where a Place's files go or were, by librqbit's index: each one's path in the torrent's own folder,
/// `None` its info's.
pub type Places = BTreeMap<usize, Option<proto::FilePath>>;

/// A Place under way (#358): where it puts the torrent's files, as asked, what its clash dialog answered
/// for what's there (none if it wasn't asked), and, once it starts, how it goes.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Placing {
    pub to: Places,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clash: Option<proto::Answered>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub going: Option<Going>,
}

/// Where each file of a Place under way is going (as decided, the files already there left out) and
/// where each was, which its undo gives back.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Going {
    pub to: Places,
    pub was: Places,
}

/// A Rename under way: the name it gives the torrent on disk, what its clash dialog answered for
/// what's there (none if it wasn't asked), and the name it had there as it started (none until
/// then) with where each of its files was in its own folder (`layout`, the record's map), which its
/// undo gives back: a file the answer renamed on the way (#1332) goes back to its name too.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Renaming {
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clash: Option<proto::Answered>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layout: BTreeMap<usize, proto::FilePath>,
}

/// The undos under way: what each part puts back.
#[cfg(test)]
pub fn undoing(state: &::undo::State<Running, Entry>) -> impl Iterator<Item = &Entry> {
    state.steps().flat_map(|(_, s)| match &s.what {
        ::undo::What::Undo { parts, .. } => parts.values().filter_map(Part::doing).collect(),
        ::undo::What::Action(_) | ::undo::What::Command(_) => Vec::new(),
    })
}

/// How the torrent comes back.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Back {
    /// It left the list: it's added again with this record (its destination, what's wanted, its
    /// seeding round), from `source`.
    Gone { saved: Saved, source: Source },
    /// It's still in the list, stopped, its files partly in the Trash (a Delete that failed partway):
    /// those it moved go back, and it's as it was before. `kept`: what a Delete that failed before
    /// this one left, which its torrent is listed with again (#1032); none, it was whole.
    InList {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        kept: Vec<proto::Kept>,
    },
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
    /// anything at that name. The files its clash's answer renamed on the way (#1332) go back where
    /// they `placed` in the same move, as a Place's undo puts them.
    Renamed { name: String, placed: Places },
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
    pub files: Vec<(PathBuf, Option<trash::Seen>)>,
}

impl Entry {
    pub fn undoable(&self, seq: u64) -> Undoable {
        let (action, torrent) = ::undo::Holds::named(self);
        Undoable { seq, action, torrents: vec![torrent] }
    }

    /// The stashes it names.
    fn stashes(&self) -> impl Iterator<Item = &Path> {
        let (named, saved) = match &self.back {
            Back::Gone { saved, source } => (
                match source {
                    Source::Stash(s) => Some(s),
                    Source::Magnet(_) => None,
                },
                saved.phase.stash(),
            ),
            Back::InList { .. } | Back::Files { .. } | Back::Renamed { .. } | Back::Placed { .. } | Back::Priorities { .. } => (None, None),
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
            (Some(now), Some(seen)) => now.is.is(&seen.is) && now.file.is_some() == seen.file.is_some(),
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
/// must start. A file that doesn't read whole (not JSON, or an older or newer build's), or that reads
/// but contradicts itself ([`::undo::State::loaded`]), is no stack: it's kept beside it as `undo.invalid.json`, as a bad `settings.json` is, before the next save
/// writes over it. Nothing in it is repaired.
pub fn load(dir: &Path) -> ::undo::State<Running, Entry> {
    let path = dir.join(FILE);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return ::undo::State::default(),
        Err(e) => {
            warn!(error = %e, "can't read {FILE}: nothing to undo");
            return ::undo::State::default();
        }
    };
    let read = serde_json::from_slice::<::undo::Kept<Running, Entry>>(&bytes).map_err(|e| e.to_string());
    match read.and_then(|kept| ::undo::State::loaded(kept).map_err(str::to_owned)) {
        Ok(state) => state,
        Err(e) => {
            warn!(error = %e, "{FILE} doesn't read: nothing to undo, the file kept as undo.invalid.json");
            if let Err(e) = std::fs::write(proto::files::invalid_copy(&path), &bytes) {
                warn!(error = %e, "failed to keep the invalid {FILE}");
            }
            ::undo::State::default()
        }
    }
}

pub fn save(dir: &Path, state: &::undo::State<Running, Entry>) -> Result<()> {
    // Every list any engine test saves must load: one refused would lose the person's history.
    #[cfg(test)]
    if let Err(rule) = ::undo::State::loaded(state.kept()) {
        panic!("a list that wouldn't load, {rule}: {state:?}");
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(&serde_json::to_vec_pretty(&state.kept())?)?;
    tmp.as_file().sync_all()?;
    tmp.persist(dir.join(FILE))?;
    Ok(())
}

/// The ids the entries of `state` bring torrents back under: none of them may be given to another
/// torrent, whatever the records hold (a database set aside at a start holds none).
pub fn ids(state: &::undo::State<Running, Entry>) -> impl Iterator<Item = TorrentId> + '_ {
    entries(state).flat_map(|e| {
        let saved = match &e.back {
            Back::Gone { saved, .. } => Some(saved.id),
            Back::InList { .. } | Back::Files { .. } | Back::Renamed { .. } | Back::Placed { .. } | Back::Priorities { .. } => None,
        };
        std::iter::once(e.id).chain(saved)
    })
}

/// Every entry on the stack, and of the steps under way, an undo's or an action's part over.
pub fn entries(state: &::undo::State<Running, Entry>) -> impl Iterator<Item = &Entry> {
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
    state: &::undo::State<Running, Entry>,
    records: impl Iterator<Item = &'a Record>,
    aside: impl Iterator<Item = &'a Stash>,
) {
    let mut named: BTreeSet<&Path> = entries(state).flat_map(Entry::stashes).collect();
    named.extend(aside.map(|s| s.dir.as_path()));
    for saved in records {
        let moving = saved.phase.moving().and_then(|m| m.stash.as_ref());
        named.extend(saved.phase.stash().into_iter().chain(moving).map(|s| s.dir.as_path()));
    }
    for entry in std::fs::read_dir(dir.join(STASHES)).into_iter().flatten().flatten().collect::<Vec<_>>() {
        if !named.contains(entry.path().as_path())
            && let Err(e) = std::fs::remove_dir_all(entry.path())
        {
            warn!(path = %entry.path().display(), error = %e, "failed to remove a stash");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use proptest::collection::{btree_map, btree_set, vec};
    use proptest::option::of;
    use proptest::prelude::*;
    use proptest::sample::select;
    use proto::TorrentCommand;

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

    /// A few of each number the maps are keyed by, and the ends of the range.
    fn index() -> impl Strategy<Value = usize> {
        prop_oneof![0..4usize, Just(usize::MAX)]
    }

    fn time() -> impl Strategy<Value = std::time::SystemTime> {
        (1..5_000_000_000u64, 0..1_000_000_000u32).prop_map(|(s, n)| std::time::UNIX_EPOCH + std::time::Duration::new(s, n))
    }

    fn name() -> impl Strategy<Value = proto::FileName> {
        prop_oneof!["[a-z]{1,4}", "\\PC{1,6}"].prop_filter_map("a name", |n| proto::FileName::new(n).ok())
    }

    fn file_path() -> impl Strategy<Value = proto::FilePath> {
        vec(name(), 1..3).prop_map(|parts| proto::FilePath::new(parts.iter().map(|p| p.as_str()).collect::<Vec<_>>().join("/")).unwrap())
    }

    fn path() -> impl Strategy<Value = PathBuf> {
        file_path().prop_map(|p| proto::platform::test_path("/d").join(p.to_path_buf()))
    }

    fn absolute() -> impl Strategy<Value = proto::AbsolutePath> {
        path().prop_map(|p| proto::AbsolutePath::new(p).unwrap())
    }

    fn priority() -> impl Strategy<Value = Priority> {
        select(Priority::ALL.to_vec())
    }

    fn file_identity() -> impl Strategy<Value = super::super::notes::Identity> {
        (any::<u64>(), any::<u64>(), of(time())).prop_map(|(dev, ino, birth)| super::super::notes::Identity { dev, ino, birth })
    }

    fn seen_on_disk() -> impl Strategy<Value = trash::Seen> {
        let stamp = (any::<u64>(), any::<i64>(), any::<i64>()).prop_map(|(len, secs, nanos)| trash::Stamp { len, secs, nanos });
        (file_identity(), of(stamp)).prop_map(|(is, file)| trash::Seen { is, file })
    }

    fn a_stash() -> impl Strategy<Value = Stash> {
        (path(), vec((path(), of(seen_on_disk())), 0..3)).prop_map(|(dir, files)| Stash { dir, files })
    }

    fn a_note() -> impl Strategy<Value = Note> {
        use super::super::notes::Why;
        let kept = (any::<u64>(), of(time())).prop_map(|(len, modified)| lifecycle::disk::Kept { len, modified });
        (file_identity(), select(vec![Why::Made, Why::Matched, Why::Chosen]), of(kept)).prop_map(|(file, why, kept)| Note {
            file,
            why,
            kept,
        })
    }

    fn trashed() -> impl Strategy<Value = Trashed> {
        (path(), of(path()), of(seen_on_disk())).prop_map(|(from, to, seen)| Trashed { from, to, seen })
    }

    /// A clash dialog's answer: a map keyed by number inside the tagged commands.
    fn answered() -> impl Strategy<Value = proto::Answered> {
        use proto::{Choice, Clash};
        let choice = prop_oneof![Just(Choice::UseExisting), Just(Choice::Replace), name().prop_map(|name| Choice::Rename { name })];
        let found = (index(), absolute(), any::<[u64; 3]>(), any::<[i64; 2]>())
            .prop_map(|(index, path, [dev, ino, len], [secs, nanos])| proto::Found { index, path, dev, ino, len, secs, nanos });
        (select(vec![Clash::UseExisting, Clash::Replace, Clash::Rename]), btree_map(index(), choice, 0..3), vec(found, 0..3))
            .prop_map(|(rest, files, found)| proto::Answered { rest, files, found })
    }

    fn cant_undo() -> impl Strategy<Value = proto::CantUndo> {
        use proto::{CantUndo, TorrentRefusal, Unavailable};
        prop_oneof![
            Just(CantUndo::InList),
            absolute().prop_map(|path| CantUndo::PathTaken { path }),
            absolute().prop_map(|path| CantUndo::Destination { reason: Unavailable::FolderMissing { path } }),
            (any::<u64>(), "\\PC{0,6}").prop_map(|(id, name)| CantUndo::Refused {
                refusal: Box::new(proto::Refusal::Torrent {
                    id,
                    why: TorrentRefusal::NotPlaced {
                        files: vec![name],
                        why: proto::NotPlaced::Failed { why: proto::NotMoved::Interrupted }
                    },
                }),
            }),
        ]
    }

    fn in_trash() -> impl Strategy<Value = proto::InTrash> {
        use proto::Stayed;
        let why = prop_oneof![Just(Stayed::Taken), "\\PC{0,6}".prop_map(|detail| Stayed::Failed { detail })];
        (absolute(), why).prop_map(|(path, why)| proto::InTrash { path, why })
    }

    fn listed() -> impl Strategy<Value = Seen> {
        (any::<u64>(), of("\\PC{0,6}"), of(absolute())).prop_map(|(id, name, location)| Seen {
            info: TorrentInfo {
                id,
                info_hash: format!("{id:040x}"),
                name,
                status: proto::Status::Done { reached: Some(proto::Reached::Ratio(proto::Ratio::new(200).unwrap())) },
                content: Some(proto::Content { size_bytes: id, full_size_bytes: u64::MAX, progress_bytes: None }),
                uploaded_bytes: id,
                download_bytes_per_sec: 0,
                upload_bytes_per_sec: 0,
                live_peers: 0,
                original_name: None,
                trackers: vec!["http://t/announce".into()],
                location,
                actions: Default::default(),
            },
        })
    }

    fn doing() -> impl Strategy<Value = Doing> {
        let places = || btree_map(index(), of(file_path()), 0..3);
        let going = (places(), places()).prop_map(|(to, was)| Going { to, was });
        prop_oneof![
            Just(Doing::Remove),
            Just(Doing::Delete),
            (vec(index(), 0..3), vec((index(), priority(), path()), 0..3))
                .prop_map(|(asked, previous)| Doing::TrashFiles { asked, previous }),
            (name(), of(answered()), of("\\PC{1,6}"), btree_map(index(), file_path(), 0..3))
                .prop_map(|(to, clash, was, layout)| Doing::Rename(Renaming { to: to.to_string(), clash, was, layout })),
            (places(), of(answered()), of(going)).prop_map(|(to, clash, going)| Doing::PlaceFiles(Placing { to, clash, going })),
            (vec(index(), 0..3), priority()).prop_map(|(asked, priority)| Doing::SetPriority { asked, priority }),
        ]
    }

    fn an_entry() -> impl Strategy<Value = Entry> {
        let deleting =
            (vec(path(), 0..2), vec(trashed(), 0..2), of(a_stash()), any::<bool>()).prop_map(|(files, trashed, stash, unchecked)| {
                crate::engine::store::RecordPhase::Deleting { files, trashed, stash, unchecked }
            });
        let saved = (deleting, btree_map(index(), a_note(), 0..3), btree_map(index(), file_path(), 0..3))
            .prop_map(|(phase, notes, layout)| Saved { phase, notes, layout, ..Saved::sample() });
        let source = prop_oneof![a_stash().prop_map(Source::Stash), "\\PC{0,6}".prop_map(Source::Magnet)];
        let kept = absolute().prop_map(|path| proto::Kept { path, why: proto::KeptWhy::Interrupted });
        let back = prop_oneof![
            (saved, source).prop_map(|(saved, source)| Back::Gone { saved, source }),
            vec(kept, 0..2).prop_map(|kept| Back::InList { kept }),
            (vec((index(), priority(), path()), 0..3), btree_map(index(), a_note(), 0..3))
                .prop_map(|(previous, notes)| Back::Files { previous, notes }),
            (name(), btree_map(index(), of(file_path()), 0..3)).prop_map(|(name, placed)| Back::Renamed { name: name.to_string(), placed }),
            btree_map(index(), of(file_path()), 0..3).prop_map(|was| Back::Placed { was }),
            vec((index(), priority()), 0..3).prop_map(|previous| Back::Priorities { previous }),
        ];
        let action = prop_oneof![
            select(vec![UndoAction::Remove, UndoAction::Delete, UndoAction::Rename]),
            index().prop_map(|count| UndoAction::PlaceFiles { count }),
        ];
        (action, "\\PC{0,6}", 0..3u64, back, vec(trashed(), 0..3), of(listed())).prop_map(|(action, name, id, back, put_back, listed)| {
            Entry { action, name, info_hash: format!("{id:040x}"), id, back, put_back, listed }
        })
    }

    /// What happens to the machine, as the actor makes it happen: a part is picked by number, of
    /// those under way.
    #[derive(Debug, Clone)]
    enum Op {
        Action(BTreeSet<TorrentId>, Doing),
        Command(TorrentId, TorrentCommand),
        Undo,
        Moved(usize, Doing),
        /// An action's part over with what undoes it, or not; an undo's carried out; a command's done.
        End(usize, Option<Box<Entry>>, Vec<proto::InTrash>),
        Refused(usize, proto::CantUndo),
        Dequeue(TorrentId),
        Stopping,
        Restarting,
        /// The engine starts again from what it saved.
        Restarted(BTreeSet<TorrentId>),
    }

    fn op() -> impl Strategy<Value = Op> {
        let torrent = || 0..3u64;
        let command = prop_oneof![
            Just(TorrentCommand::Resume),
            (absolute(), of(answered()), of(name())).prop_map(|(to, clash, name)| TorrentCommand::Move { to, clash, name }),
            (btree_set(index(), 0..3), of(vec(path(), 0..3))).prop_map(|(keep, asked)| TorrentCommand::Replace { keep, asked }),
        ];
        let entry = of(an_entry().prop_map(Box::new));
        prop_oneof![
            5 => (btree_set(torrent(), 1..3), doing()).prop_map(|(t, d)| Op::Action(t, d)),
            2 => (torrent(), command).prop_map(|(t, c)| Op::Command(t, c)),
            3 => Just(Op::Undo),
            2 => (any::<usize>(), doing()).prop_map(|(n, d)| Op::Moved(n, d)),
            5 => (any::<usize>(), entry, vec(in_trash(), 0..2)).prop_map(|(n, e, s)| Op::End(n, e, s)),
            1 => (any::<usize>(), cant_undo()).prop_map(|(n, why)| Op::Refused(n, why)),
            1 => torrent().prop_map(Op::Dequeue),
            1 => Just(Op::Stopping),
            1 => Just(Op::Restarting),
            1 => btree_set(torrent(), 0..2).prop_map(Op::Restarted),
        ]
    }

    /// The engine's records and entries are of their own torrent.
    fn of_torrent(mut entry: Entry, t: TorrentId) -> Entry {
        entry.id = t;
        if let Back::Gone { saved, .. } = &mut entry.back {
            saved.id = t;
        }
        entry
    }

    fn running(t: TorrentId, doing: Doing) -> Running {
        Running { name: format!("t{t}"), info_hash: format!("{t:040x}"), id: t, listed: None, doing }
    }

    type Machine = ::undo::State<Running, Entry>;

    /// The parts under way.
    fn under_way(state: &Machine) -> Vec<(u64, TorrentId)> {
        use ::undo::{StepPhase, What};
        state
            .steps()
            .filter(|(_, s)| s.phase != StepPhase::Queued)
            .flat_map(|(seq, s)| {
                let doing = |t: &TorrentId| match &s.what {
                    What::Action(parts) => parts[t].doing().is_some(),
                    What::Undo { parts, .. } => parts[t].doing().is_some(),
                    What::Command(_) => true,
                };
                s.torrents.iter().filter(move |t| doing(t)).map(move |t| (seq, *t))
            })
            .collect()
    }

    /// `state` once `op` happens: as it was, where it can't.
    fn after(state: Machine, op: &Op) -> Machine {
        use ::undo::{Arrival, Command, Event, Observed, What, decide};
        let part = |n: usize| {
            let parts = under_way(&state);
            (!parts.is_empty()).then(|| parts[n % parts.len()])
        };
        let over = |n: usize, entry: Option<&Entry>, how: Result<Vec<proto::InTrash>, proto::CantUndo>| {
            let (seq, t) = part(n)?;
            Some(match &state.step(seq)?.what {
                What::Action(_) => Observed::ActionOver(seq, t, entry.map(|e| of_torrent(e.clone(), t))),
                What::Undo { .. } => Observed::UndoOver(seq, t, how),
                What::Command(_) => Observed::CommandOver(seq, t),
            })
        };
        let observed = |what| Some(Event::Observed(what));
        let event = match op {
            Op::Action(torrents, doing) => {
                let parts = torrents.iter().map(|&t| (t, running(t, doing.clone()))).collect();
                observed(Observed::Arrived { seq: 0, what: Arrival::Action(parts) })
            }
            Op::Command(t, c) => observed(Observed::Arrived { seq: 0, what: Arrival::Command(*t, c.clone()) }),
            Op::Undo => Some(Event::Command(Command::Undo)),
            Op::Moved(n, doing) => part(*n).and_then(|(seq, t)| observed(Observed::Moved(seq, t, running(t, doing.clone())))),
            Op::End(n, entry, stayed) => over(*n, entry.as_deref(), Ok(stayed.clone())).map(Event::Observed),
            Op::Refused(n, why) => over(*n, None, Err(why.clone())).map(Event::Observed),
            Op::Dequeue(t) => Some(Event::Command(Command::Dequeue(*t))),
            Op::Stopping => observed(Observed::Stopping),
            Op::Restarting => observed(Observed::Restarting),
            Op::Restarted(touched) => {
                let loaded = read_back(&state);
                return decide(&loaded, &Event::Observed(Observed::Restarted { touched: touched.clone() })).unwrap();
            }
        };
        match event.and_then(|e| decide(&state, &e).ok()) {
            Some(next) => next,
            None => state,
        }
    }

    /// `state` as written and read again, which it must pass: [`load`] without the disk.
    fn read_back(state: &Machine) -> Machine {
        let bytes = serde_json::to_vec(&state.kept()).unwrap();
        let loaded = Machine::loaded(serde_json::from_slice(&bytes).unwrap());
        loaded.unwrap_or_else(|rule| panic!("wouldn't load, {rule}: {state:?}"))
    }

    /// A state the machine reaches, every one on the way loading; `full`, from a stack at its limit.
    fn reached() -> impl Strategy<Value = Machine> {
        (any::<bool>(), vec(an_entry(), ::undo::DEPTH + 2), vec(op(), 0..40)).prop_map(|(full, entries, ops)| {
            let fill = entries.into_iter().flat_map(|e| {
                let t = [e.id % 3].into();
                [Op::Action(t, Doing::Delete), Op::End(0, Some(Box::new(e)), Vec::new())]
            });
            let ops = fill.filter(|_| full).chain(ops);
            ops.fold(Machine::default(), |state, op| {
                let next = after(state, &op);
                read_back(&next);
                next
            })
        })
    }

    proptest! {
        /// Every state the machine reaches, a running action's, an undo's and a full stack's among
        /// them, loads back whole, and saves again as the same bytes; cut short anywhere, it's no
        /// stack, and is kept aside.
        #[test]
        fn a_stack_loads_back_as_saved_or_not_at_all(state in reached(), cut in any::<prop::sample::Index>()) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(FILE);
            save(dir.path(), &state).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let loaded = load(dir.path());
            prop_assert_eq!(&loaded, &::undo::State::restored(state.kept()));
            prop_assert!(!proto::files::invalid_copy(&path).exists());
            save(dir.path(), &loaded).unwrap();
            prop_assert_eq!(std::fs::read(&path).unwrap(), &bytes[..]);

            let short = &bytes[..cut.index(bytes.len())];
            std::fs::write(&path, short).unwrap();
            prop_assert_eq!(load(dir.path()), ::undo::State::default());
            prop_assert_eq!(std::fs::read(proto::files::invalid_copy(&path)).unwrap(), short);
        }
    }

    /// A file that doesn't read whole is no stack, however much of it would: nothing is repaired
    /// (no migration code), and the file is kept aside.
    #[test]
    fn a_stack_that_doesnt_read_whole_is_reset_and_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("undo.json");
        let good = serde_json::to_value(machine::sample_state().kept()).unwrap();
        let mut one_bad = good.clone();
        one_bad["stack"].as_array_mut().unwrap().insert(1, serde_json::json!({"action": "move"}));
        for bytes in [b"not json".to_vec(), b"[1, 2]".to_vec(), serde_json::to_vec(&one_bad).unwrap()] {
            std::fs::write(&path, &bytes).unwrap();
            let _ = std::fs::remove_file(dir.path().join("undo.invalid.json"));
            assert_eq!(load(dir.path()), ::undo::State::default());
            assert_eq!(std::fs::read(dir.path().join("undo.invalid.json")).unwrap(), bytes, "kept aside");
        }
    }

    /// One that reads but breaks a rule of a list Phantom writes (#1386) is reset as one that doesn't.
    #[test]
    fn a_stack_that_contradicts_itself_is_reset_and_kept_aside() {
        use serde_json::{Value, json};
        let good = serde_json::to_value(machine::sample_state().kept()).unwrap();
        // The sample: entries 1 to 3 committed, 4 running with its step, 5 an undo, 6 committed.
        type Break = (&'static str, fn(&mut Value));
        let breaks: &[Break] = &[
            ("two entries with one seq", |k| k["stack"][1]["seq"] = json!(1)),
            ("entries out of order", |k| k["stack"].as_array_mut().unwrap().swap(0, 1)),
            ("a seq past the last", |k| k["last"] = json!(5)),
            ("no room above the last", |k| k["last"] = json!(u64::MAX)),
            ("no room above a step", |k| {
                k["steps"]["18446744073709551615"] = k["steps"]["4"].clone();
                k["last"] = json!(u64::MAX);
            }),
            ("a committed entry of no torrent", |k| k["stack"][0]["done"] = json!({})),
            ("a committed entry still with a step", |k| k["stack"][3]["done"] = k["stack"][0]["done"].clone()),
            ("an unfinished entry without a step", |k| drop(k["steps"].as_object_mut().unwrap().remove("4"))),
            ("an unfinished entry whose step is a command", |k| k["steps"]["4"]["what"] = json!({"command": proto::TorrentCommand::Pause})),
            ("an entry on the stack aborting", |k| k["steps"]["4"]["phase"] = json!("aborting")),
            ("an undo aborting", |k| k["steps"]["5"]["phase"] = json!("aborting")),
            ("a step of no torrent", |k| {
                k["steps"]["4"]["torrents"] = json!([]);
                k["steps"]["4"]["what"]["action"] = json!({});
            }),
            ("a step on a torrent it has no part for", |k| k["steps"]["4"]["torrents"] = json!([9, 10])),
            ("a step with a part for a torrent it isn't on", |k| k["steps"]["4"]["torrents"] = json!([10])),
            ("a step with every part over", |k| k["steps"]["4"]["what"]["action"]["9"] = json!({"over": null})),
            ("a command of two torrents", |k| {
                k["steps"]["7"] = json!({"torrents": [1, 2], "what": {"command": proto::TorrentCommand::Pause}, "phase": "queued"});
                k["last"] = json!(7);
            }),
            ("two steps under way on a torrent", |k| {
                k["steps"]["7"] = json!({"torrents": [9], "what": {"command": proto::TorrentCommand::Pause}, "phase": "running"});
                k["last"] = json!(7);
            }),
            ("an entry of another torrent", |k| k["stack"][0]["done"]["0"]["id"] = json!(7)),
            ("a part of another torrent", |k| k["steps"]["4"]["what"]["action"]["9"]["doing"]["id"] = json!(7)),
            ("a record of another torrent", |k| k["stack"][0]["done"]["0"]["back"]["gone"]["saved"]["id"] = json!(7)),
            ("a torrent id with no room above it", |k| {
                let mut entry = k["stack"][0]["done"]["0"].clone();
                entry["id"] = json!(u64::MAX);
                entry["back"]["gone"]["saved"]["id"] = json!(u64::MAX);
                k["stack"][0]["done"] = json!({ u64::MAX.to_string(): entry });
            }),
            ("a relative path in the Trash", |k| k["stack"][1]["done"]["1"]["put_back"] = json!([{"from": "a", "to": null}])),
            ("a rename to a path", |k| k["stack"][4]["done"]["8"]["back"] = json!({"renamed": {"name": "../a", "placed": {}}})),
        ];
        for (what, change) in breaks {
            let dir = tempfile::tempdir().unwrap();
            let mut kept = good.clone();
            change(&mut kept);
            assert_ne!(kept, good, "{what}");
            let bytes = serde_json::to_vec(&kept).unwrap();
            serde_json::from_slice::<::undo::Kept<Running, Entry>>(&bytes).unwrap_or_else(|e| panic!("{what} reads: {e}"));
            std::fs::write(dir.path().join(FILE), &bytes).unwrap();
            assert_eq!(load(dir.path()), ::undo::State::default(), "{what}");
            assert_eq!(std::fs::read(dir.path().join("undo.invalid.json")).unwrap(), bytes, "{what}: kept aside");
        }
    }

    #[test]
    fn a_stash_goes_once_nothing_names_it() {
        let dir = tempfile::tempdir().unwrap();
        let kept = stash(dir.path(), "aa", b"t", &[]).unwrap();
        let named_by_a_record = stash(dir.path(), "bb", b"t", &[]).unwrap();
        let unnamed = stash(dir.path(), "cc", b"t", &[]).unwrap();
        let mut entry = machine::samples(1).pop().unwrap();
        entry.back = Back::Gone { saved: Saved::sample(), source: Source::Stash(kept.clone()) };
        let done = Some(BTreeMap::from([(entry.id, entry)]));
        let kept_stack = vec![::undo::Pressed { seq: 1, done }];
        let state =
            ::undo::State::restored(::undo::Kept { stack: kept_stack, steps: Default::default(), left: Default::default(), last: 1 });
        let destination = proto::platform::test_path("/x");
        let mut record = Record::new("bb".into(), 1, None, destination, Vec::new(), Default::default());
        record.phase = crate::engine::store::RecordPhase::Deleting {
            files: Vec::new(),
            trashed: Vec::new(),
            stash: Some(named_by_a_record.clone()),
            unchecked: false,
        };
        tidy(dir.path(), &state, std::iter::once(&record), std::iter::empty());
        assert!(kept.dir.exists() && named_by_a_record.dir.exists());
        assert!(!unnamed.dir.exists());
        assert_eq!(std::fs::read(kept.dir.join("torrent")).unwrap(), b"t", "the .torrent, without one in the session folder");
    }
}
