//! The contract between the service and its clients: every request a client can make, every
//! answer, and the data they carry. Pure data, except [`files`], which holds all of proto's I/O, and [`platform`], where the user's folders are; clients reach the service
//! through the `client` crate. Data, not sentences: a refusal is a [`Refusal`] with its facts, which `client` words.
//!
//! Wire format: one JSON object per line over a Unix socket at [`files::socket_path`]. Cap'n Proto and
//! QUIC were considered and rejected: the messages are tiny (a few KB per second) and both sides
//! are on the same machine, so JSON's simplicity and debuggability win.

pub mod build_folder;
pub mod files;
mod fnv;
pub mod layout;
mod magnet;
mod number_keys;
pub mod platform;
pub use fnv::fnv1a;
pub use magnet::magnet;
pub mod tolerant;

use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroU16, NonZeroU32};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Deserializer, Serialize};

/// Given by the service when a torrent is added, before its info arrives, and kept for as long
/// as the torrent is in the list, across restarts of the service.
pub type TorrentId = u64;

/// What a client asks of the service, one JSON line each; the service answers with a [`Response`].
/// A new request: `proto/RECIPES.md`.
#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    Hello,
    /// Turns the connection into a stream of [`Response::Snapshot`]s: one at once, then one after
    /// each change, at most about every 100 ms (a slow client skips to the latest, never backs
    /// up), with the details of the torrents `watching` that have info. Sent again, with the same
    /// torrents or others, it's answered with a snapshot at once, built for them. Nothing else is
    /// asked on it after; closing it ends the stream. Refused while the service is stopping, which
    /// also ends a stream.
    Subscribe {
        watching: Vec<TorrentId>,
    },
    /// Answered with `Added` as soon as the torrent is in the list, while its info is still being
    /// fetched; a .torrent URL is downloaded first (failing to is a failed add). Its files go into
    /// `destination`, or without one the default destination: refused with
    /// [`Refusal::NoDestination`] without either, and with [`Refusal::Destination`] when it can't
    /// be reached.
    Add {
        source: AddSource,
        paused: bool,
        destination: Option<AbsolutePath>,
    },
    /// `command` for each of `ids`, answered with `Commanded` once each did as asked or failed.
    /// A Remove or a Delete of several is one step of the undo stack, one entry, which one `Undo`
    /// takes back whole (#235); any other command is one for each.
    Torrents {
        ids: Vec<TorrentId>,
        command: TorrentCommand,
    },
    /// Move each of `moves` into `to`, one step each in the order given, so they run one after
    /// another in it (#270), each with the choice made for its own clash. Answered as `Torrents`
    /// is, once each is moved or failed.
    Moves {
        to: AbsolutePath,
        moves: Vec<MoveOf>,
    },
    /// Which of `ids` a Move into `to` would find files at already (#270), asked before the Move
    /// of a selection so each clash is decided before anything moves; answered with `Clashes`,
    /// in the order of `ids`. Nothing is started or changed. A torrent that can't move at all is
    /// left out: its Move is refused as it would be on its own. One whose files would go where
    /// another listed torrent's are is in, with that torrent ([`Clashing::other`]).
    ///
    /// `names` (#1019) are the names some of them would take there, as `MoveOf::name` gives them: a
    /// torrent of it is asked about as its Move under that name would be, what's at the name's paths
    /// being what clashes. It's how a client asks again about a name the person typed for Rename….
    Clashes {
        ids: Vec<TorrentId>,
        to: AbsolutePath,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty", with = "number_keys")]
        names: BTreeMap<TorrentId, FileName>,
    },
    /// A name torrent `id` could take in the folder `to`, as its Move's Rename… (#270) offers: its
    /// own with ` (2)`, ` (3)`… added (before the extension, for a torrent of one file), the first
    /// that nothing is at in `to` and no other torrent has a path at; answered with `FreeName`.
    /// Decided on the disk as it is when asked. Nothing is started or changed.
    FreeName {
        id: TorrentId,
        to: AbsolutePath,
    },
    /// The folders on disk inside torrent `id`'s own folder, for Move to Folder…'s list (#1331): real
    /// folders only, every level down, answered with `Folders`, each as a path in the torrent's folder.
    /// Not one that's a symlink or on another volume (a mount point), nor what's in it, so a file
    /// placed in one stays inside the torrent's folder; nor Phantom's own (`.phantom`), nor one whose
    /// name a file can't have ([`FileName`]). Read from the disk as it is when asked; none when the
    /// folder isn't there. Nothing is started or changed. Refused as a Place is for a torrent of one
    /// file or one not in the list.
    Folders {
        id: TorrentId,
    },
    /// A URL to stream file `file` (its [`File::index`]) of torrent `id` from while it downloads (#126),
    /// answered with `Stream`: the same one each time, until the torrent leaves the list, the service
    /// stops, or nothing has been connected for an hour. Nothing of the torrent is started or changed: one that's paused stays so, and a player gets
    /// what's there.
    Stream {
        id: TorrentId,
        file: usize,
    },
    /// The service's settings, answered with `Settings`.
    Settings,
    /// Change one setting, answered with `SettingSet`: all of them, as they are now, once the change
    /// applies, and the change it made, if it made one. A default destination is refused as an add's is ([`Refusal::DefaultDestination`]).
    /// A new port or UPnP restarts the torrents, which come back as they were. One that changes the
    /// value goes on the service's settings changes ([`Configured::changes`]), `by` the client's
    /// own id for it, if it gave one, so the client knows it there (#221).
    SetSetting {
        setting: Setting,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<u64>,
    },
    /// Undo the newest of the service's settings changes, whoever made it: its setting goes back to
    /// the value it had before, answered with [`Response::SettingUndone`]; refused with
    /// [`Refusal::NothingToUndo`] without one. It's taken off at once and gone whatever the answer:
    /// an undo refused, as the value set by hand would be, is dropped. A default folder that
    /// can't be reached now goes back all the same (#221).
    UndoSetting,
    /// Whether peers on the internet can connect to this machine, answered with `Reach` (#9).
    Reach,
    /// Undo the last Remove, Delete or Move to Trash on the service's undo stack ([`Snapshot::undo`]),
    /// whether it's done or still running (#190): taken off the stack at once, answered with
    /// `Undone` once it's back, refused with [`Refusal::NothingToUndo`], or with [`Refusal::Undo`]
    /// when it can't be undone, which drops it.
    Undo,
    Shutdown,
}

/// What a client can ask of one torrent. A torrent's [`TorrentInfo::actions`] are those that do
/// something to it now; the others are refused, or (Pause on a paused torrent) do nothing.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum TorrentCommand {
    /// Stop it. A check that's running ends first.
    Pause,
    /// Start it. One that's Missing files is checked first, then downloads them again. Refused
    /// while its destination is unavailable, and with [`TorrentRefusal::AsksFirst`] where its files
    /// don't match: only [`TorrentCommand::Replace`] answers that. Once one of them, or a missing one,
    /// changed since it was last read and is its full size, it's checked instead.
    Resume,
    /// Check its files on disk against its info, keeping what's valid; it then runs or stays
    /// stopped as it's wanted. Refused while it's fetching info or its destination is unavailable.
    Check,
    /// Stop a check that's running. What it had learned is lost: the torrent is Unchecked until
    /// it's checked again (Check or Resume). Refused unless it's being checked.
    CancelCheck,
    /// Take it off the list, keeping its files. A torrent fetching info stops.
    Remove,
    /// Remove it and move its files to the Trash; nothing else in its destination moves. Refused
    /// while its destination is unavailable.
    Delete,
    /// Set the priority of the files at `files` (their [`File::index`]). Every file Off is fine:
    /// the torrent is then finished. While it's being checked the change is held and applied when
    /// the check ends.
    SetPriority { files: Vec<usize>, priority: Priority },
    /// Set the files at `files` to Off, then move those on disk to the Trash, in that order, so the
    /// torrent is never missing a file it's getting. It does what Set priority does, to the same
    /// torrents: refused when that is. A Trash move that moved something can be undone.
    TrashFiles { files: Vec<usize> },
    /// Move its files into the folder `to`, its destination from then on (#24): renamed on the same
    /// drive, copied to another, then the originals removed. Answered once it's moved, or back where
    /// it was. Refused with [`TorrentRefusal::Clash`] when something is at a path one of its files
    /// would take there and `clash` doesn't say what to do with it, with
    /// [`TorrentRefusal::ClashChanged`] when what's there isn't what `clash` was answered for, and
    /// with [`Refusal::Destination`] when `to` can't be reached. File by file (rule 7): a missing file
    /// stays missing there, the person's is left where it is, and the torrent's own at its new path is
    /// used as it is (#517). Refused with [`TorrentRefusal::Unchecked`] until a Check. Under `name`
    /// there, if it's given one (#270): a folder already there is merged into, as `to` is; refused
    /// with [`TorrentRefusal::NameOfAnother`] when that's another listed torrent's place.
    Move {
        to: AbsolutePath,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clash: Option<Answered>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<FileName>,
    },
    /// Give it a new name on disk (#331): a torrent of one file's file, a torrent of several's own
    /// folder (the files in it keep theirs), renamed where it is, as a Move on the same drive.
    /// Answered once it's renamed. On the undo stack: an `Undo` renames it back. What's at the new
    /// name is decided as for a Move: a folder there is merged into, the torrent's own files at its
    /// new paths are used as they are (#517), and anything else at one of them is a
    /// [`TorrentRefusal::Clash`] unless `clash` answers it, as a Move's does (refused with
    /// [`TorrentRefusal::ClashChanged`] when what's there isn't what it was answered for). Refused
    /// with [`TorrentRefusal::NameOfAnother`] when it's another listed torrent's. Its own name does
    /// nothing. Its undo answers no clash: one at the old name refuses it.
    Rename {
        name: FileName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clash: Option<Answered>,
    },
    /// Place files of a torrent of several files elsewhere inside its own folder (#358): Move to Folder…
    /// and Rename… of files. Each file in `to`, by its index as listed (padding takes none, as in
    /// `SetPriority`), goes to its path there, relative to the torrent's own folder. Done as a Rename
    /// is: the torrent leaves librqbit, each of its own files is renamed (never copied), and it's added
    /// back with its pieces. File by file (rule 7): its own on disk is carried, a missing one stays
    /// missing at its new path, and the person's is left where it is. Its own already at a new path
    /// (moved there in Finder) is used as it is. Anything else at a new path is a
    /// [`TorrentRefusal::Clash`] unless `clash` answers it. Refused with [`TorrentRefusal::NotPlaced`]
    /// for a torrent of one file, or when two of its files would share a path or one would be on
    /// another's way, now or after; with [`TorrentRefusal::OnlyCase`] or
    /// [`TorrentRefusal::OnlyNormalization`] for a file's own path in another spelling, on a drive that
    /// takes both for the same name. A file sent to
    /// the path it has does nothing. On the undo stack: an `Undo` places them back, asking no clash.
    PlaceFiles {
        #[serde(with = "number_keys")]
        to: BTreeMap<usize, FilePath>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clash: Option<Answered>,
    },
    /// Take a Move that waits its turn behind another's out of the queue (#270): it never starts,
    /// and its torrent stays where it is. Refused with [`TorrentRefusal::NotWaitingToMove`]
    /// unless one waits. It never waits on its torrent's lane, as it'd wait for what it cancels.
    CancelMove,
    /// Replace the files of a torrent whose files don't match (#374): each file at its path
    /// that isn't the torrent's goes to the Trash (nothing is erased), then the torrent is checked
    /// and downloads them from nothing; it also sets the torrent running, as the answer to Resume's
    /// question. The files in `keep` (by index) are the person's to keep (#1332): not trashed, and set
    /// Off first, so the torrent no longer wants them (rule 6: one Off that isn't its own stops nothing,
    /// and gets a stub, never a file at its path). A file in `keep` Replace wouldn't trash is left as it
    /// is. Refused with [`TorrentRefusal::NothingToReplace`] unless its files don't match.
    ///
    /// `asked`: the files the person was asked about, as [`TorrentRefusal::AsksFirst`] named them in
    /// `yours`. A file that doesn't match by now and isn't one of them refuses it with `AsksFirst`
    /// again, nothing changed. None: every one, whatever it is (the CLI's `resume --replace`).
    Replace { keep: BTreeSet<usize>, asked: Option<Vec<PathBuf>> },
}

/// A name a file or folder can have on macOS, which a Rename gives (#331): parsed once, at the
/// edge, so the service never renames to one it can't hold.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "String", into = "String")]
pub struct FileName(String);

/// Why a name isn't one a file or folder can have ([`FileName::new`]).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NameProblem {
    /// Nothing, or only spaces.
    Empty,
    /// `/`, which separates folders in a path.
    Slash,
    /// `:`, which Finder shows as `/` and older programs read as a folder's end.
    Colon,
    /// `.` or `..`, which name a folder itself or the one it's in.
    Dots,
    /// More than [`FileName::MAX_BYTES`] bytes, as UTF-8: longer than macOS keeps.
    TooLong,
    /// A NUL character, which ends a path for the system.
    Nul,
    /// A name of Phantom's own: its folder (`.phantom`) or what starts with `.phantom-`, which it
    /// keeps for its work in a destination.
    Phantoms,
}

impl FileName {
    /// The longest name macOS keeps, in bytes of UTF-8.
    pub const MAX_BYTES: usize = 255;

    /// The highest number a suggested name (`A (2)`, `A (3)`…) is tried with.
    pub const MAX_NUMBER: usize = 999;

    pub fn new(name: impl Into<String>) -> Result<Self, NameProblem> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(NameProblem::Empty);
        }
        if name.contains('/') {
            return Err(NameProblem::Slash);
        }
        if name.contains(':') {
            return Err(NameProblem::Colon);
        }
        if name == "." || name == ".." {
            return Err(NameProblem::Dots);
        }
        if name.contains('\0') {
            return Err(NameProblem::Nul);
        }
        if name.len() > Self::MAX_BYTES {
            return Err(NameProblem::TooLong);
        }
        // Phantom's folder, `.phantom`, in any case (APFS folds it), and what starts with `.phantom-`.
        if name.to_lowercase() == ".phantom" || name.starts_with(".phantom-") {
            return Err(NameProblem::Phantoms);
        }
        Ok(Self(name))
    }

    /// `stem`, ` (n)` and `extension`, as one name: the stem is cut (on a character's edge) as far
    /// as it takes to stay within [`FileName::MAX_BYTES`], the extension kept. None if it still
    /// isn't a name.
    pub fn numbered(stem: &str, n: usize, extension: &str) -> Option<Self> {
        let tail = format!(" ({n}){extension}");
        let room = Self::MAX_BYTES.saturating_sub(tail.len());
        let mut end = stem.len().min(room);
        while !stem.is_char_boundary(end) {
            end -= 1;
        }
        Self::new(format!("{}{tail}", &stem[..end])).ok()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for FileName {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for FileName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for FileName {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        Self::new(name.clone()).map_err(|problem| format!("{name:?} isn't a name: {problem:?}"))
    }
}

impl From<FileName> for String {
    fn from(name: FileName) -> String {
        name.0
    }
}

/// A file's path inside its torrent's own folder, where Move to Folder… or Rename… placed it (#358):
/// relative, each part a [`FileName`] and none of Phantom's own (`.phantom`), parsed once at the edge.
/// Written with `/` between its parts, as the record keeps it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "String", into = "String")]
pub struct FilePath(String);

impl FilePath {
    /// `path`, its parts split at `/`: refused with the first part's problem.
    pub fn new(path: impl Into<String>) -> Result<Self, NameProblem> {
        let path = path.into();
        for part in path.split('/') {
            FileName::new(part)?;
        }
        Ok(Self(path))
    }

    /// Its parts, first to last.
    pub fn parts(&self) -> impl Iterator<Item = &str> {
        self.0.split('/')
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn to_path_buf(&self) -> PathBuf {
        self.parts().collect()
    }

    /// `name` in the folder this path is in.
    pub fn beside(&self, name: &FileName) -> FilePath {
        match self.0.rsplit_once('/') {
            Some((folder, _)) => FilePath(format!("{folder}/{name}")),
            None => FilePath(name.to_string()),
        }
    }

    /// This path with its last part numbered `n` (` (n)` before its extension, the stem cut to fit:
    /// [`FileName::numbered`]). None if that isn't a name.
    pub fn numbered(&self, n: usize) -> Option<FilePath> {
        let name = self.0.rsplit_once('/').map_or(self.0.as_str(), |(_, name)| name);
        let (stem, extension) = match name.rfind('.') {
            Some(dot) if dot > 0 && dot + 1 < name.len() => name.split_at(dot),
            _ => (name, ""),
        };
        Some(self.beside(&FileName::numbered(stem, n, extension)?))
    }
}

impl std::fmt::Display for FilePath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for FilePath {
    type Error = String;

    fn try_from(path: String) -> Result<Self, String> {
        Self::new(path.clone()).map_err(|problem| format!("{path:?} isn't a path in a torrent's folder: {problem:?}"))
    }
}

impl From<FilePath> for String {
    fn from(path: FilePath) -> String {
        path.0
    }
}
/// What a clash's answer does with what's at the new path of each clashing file it doesn't name
/// ([`Answered::rest`]). Cancel is the client's own: it doesn't send the command again.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Clash {
    /// Keep what's there, as the torrent's: the torrent is checked there once it's moved.
    UseExisting,
    /// Put the torrent's own over it: what's there goes to the Trash.
    Replace,
    /// Leave what's there, and put the torrent's file beside it under its name numbered (` (2)`,
    /// ` (3)`… before the extension, as [`FilePath::numbered`] numbers it): the first free.
    Rename,
}

/// What a clash's answer does with what's at one file's new path ([`Answered::files`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "choice", rename_all = "snake_case")]
pub enum Choice {
    /// As [`Clash::UseExisting`].
    UseExisting,
    /// As [`Clash::Replace`].
    Replace,
    /// Leave what's there, and put the torrent's file under `name`, in the folder of its new path. That
    /// path must be free: anything at it, or another of the torrent's files, refuses the command.
    Rename { name: FileName },
}

impl From<Clash> for Option<Choice> {
    /// A rest's choice for one file: none for Rename, whose name the service picks.
    fn from(clash: Clash) -> Self {
        match clash {
            Clash::UseExisting => Some(Choice::UseExisting),
            Clash::Replace => Some(Choice::Replace),
            Clash::Rename => None,
        }
    }
}

/// A clash answered (#270, #1332): a choice for each clashing file, `files`' by the torrent's file
/// index, `rest`'s for every other, about the files the clash was told with, and only those, as they
/// were then (`found`). When the command runs, anything at its paths that isn't one of them, or isn't
/// as it was (another file put at that path since, or this one written), refuses it with
/// [`TorrentRefusal::ClashChanged`]: nothing goes to the Trash, or is taken as the torrent's, that
/// the person wasn't asked about. One of them gone since is no clash any more, and its choice does
/// nothing; so does a choice for a file that doesn't clash.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Answered {
    pub rest: Clash,
    #[serde(with = "number_keys")]
    pub files: BTreeMap<usize, Choice>,
    pub found: Vec<Found>,
}

impl Answered {
    /// One choice for every file: the quick path.
    pub fn all(rest: Clash, found: Vec<Found>) -> Self {
        Answered { rest, files: BTreeMap::new(), found }
    }

    /// The choice for the torrent's file `index`: its own, else the rest's. `None`: Rename, under the
    /// name the service numbers.
    pub fn choice(&self, index: usize) -> Option<Choice> {
        self.files.get(&index).cloned().or_else(|| self.rest.into())
    }
}

/// A folder on disk inside a torrent's own folder ([`Request::Folders`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FolderOnDisk {
    pub path: FilePath,
    /// How many files and folders are directly in it, but those whose names start with `.`, as Finder shows it.
    pub items: usize,
}

/// A file a command found at a path its torrent's file `index` takes (a Move's or a Rename's in the
/// new place, a Place's in its own folder), as it was then: its volume and inode (which a rename
/// keeps), its length and its modification time tell it from another put at that path since, or
/// from itself written since.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The torrent's file whose new path it's at.
    pub index: usize,
    pub path: AbsolutePath,
    pub dev: u64,
    pub ino: u64,
    pub len: u64,
    pub secs: i64,
    pub nanos: i64,
}

impl Found {
    /// The paths of `found`, as a clash names them.
    pub fn paths(found: &[Found]) -> Vec<AbsolutePath> {
        found.iter().map(|f| f.path.clone()).collect()
    }
}

impl TorrentCommand {
    pub fn action(&self) -> Action {
        match self {
            TorrentCommand::Pause => Action::Pause,
            TorrentCommand::Resume => Action::Resume,
            TorrentCommand::Check => Action::Check,
            TorrentCommand::CancelCheck => Action::CancelCheck,
            TorrentCommand::Remove => Action::Remove,
            TorrentCommand::Delete => Action::Delete,
            TorrentCommand::SetPriority { .. } => Action::SetPriority,
            TorrentCommand::TrashFiles { .. } => Action::TrashFiles,
            TorrentCommand::Move { .. } => Action::Move,
            TorrentCommand::Rename { .. } => Action::Rename,
            TorrentCommand::PlaceFiles { .. } => Action::PlaceFiles,
            TorrentCommand::CancelMove => Action::CancelMove,
            TorrentCommand::Replace { .. } => Action::Replace,
        }
    }
}

/// Where a player streams a file from (#126): on this machine, over HTTP. Whoever has it can read the
/// file, so it's never logged or saved; `Debug` keeps it to itself.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(transparent)]
pub struct StreamUrl(String);

impl StreamUrl {
    pub fn new(url: String) -> Self {
        Self(url)
    }

    /// The URL, for the player alone.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for StreamUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StreamUrl(…)")
    }
}

/// What an add names, parsed by the client (`client::add_source`), so the service never guesses.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AddSource {
    /// A magnet link with an info hash; a bare info hash arrives as one.
    Magnet(String),
    /// The http(s) URL of a .torrent file, which the service downloads.
    TorrentUrl(String),
    /// Contents of a .torrent file.
    TorrentFile(Vec<u8>),
}

/// What the service sends back: the answer to a [`Request`], or a [`Snapshot`] pushed to a
/// subscribed connection.
#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Hello {
        build_id: String,
        service_version: String,
    },
    /// A hello's answer while the service stops, where every other request is refused
    /// ([`Refusal::Stopping`]): how far its stop has got, a count that rises as it goes on
    /// ([`STOP_WITHIN`]). A client that asked it to stop waits as long as the count rises (#625).
    Stopping {
        progress: u64,
    },
    /// Pushed to a subscribed connection.
    Snapshot(Snapshot),
    Added(Added),
    /// The torrents a `Clashes` found files for.
    Clashes {
        clashing: Vec<Clashing>,
    },
    /// The name a `FreeName` found.
    FreeName {
        name: FileName,
    },
    /// The folders a `Folders` found, by path.
    Folders {
        folders: Vec<FolderOnDisk>,
    },
    /// The URL a `Stream` asked for; none: the file isn't one to stream now (it's whole, or of a kind that
    /// can't be, or set Off, or its torrent isn't Ready), and Open opens it from the disk.
    Stream {
        url: Option<StreamUrl>,
    },
    Settings(Settings),
    Reach(Reach),
    /// What an `Undo` undid.
    Undone(Undone),
    /// What an `UndoSetting` undid, and the settings now.
    SettingUndone(SettingUndone),
    /// What a `SetSetting` did.
    SettingSet(SettingSet),
    /// How a `Torrents` command went: the torrents that didn't do as asked, with why (none: all
    /// did). One taken back by an Undo before it ended is refused with [`Refusal::Undone`].
    Commanded {
        failed: Vec<TorrentFailed>,
    },
    /// Refused, for a reason the client may act on.
    Refused(Refusal),
    /// Failed otherwise, for a reason clients word.
    Error {
        error: ServiceError,
    },
}

/// Why a request failed without being refused: the case, which clients word, and the text of
/// what's not Phantom's own (librqbit's, the network's, the OS's), kept as it is in `detail`
/// (#100).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServiceError {
    /// The line sent isn't a [`Request`]; `detail` is what serde says of it.
    BadRequest { detail: String },
    /// An add's .torrent URL doesn't start with `http://` or `https://`.
    NotHttpUrl { url: String },
    /// Downloading an add's .torrent URL was answered with a status other than a success.
    /// `phrase` is its reason phrase ("Not Found"), when it has one.
    TorrentUrlStatus { url: String, status: u16, phrase: Option<String> },
    /// An add's .torrent URL couldn't be downloaded.
    TorrentDownload { detail: String },
    /// An add's magnet link isn't one librqbit can read.
    InvalidMagnet,
    /// An add's magnet link has no BitTorrent v1 info hash.
    NoV1InfoHash,
    /// An add's .torrent file isn't one librqbit can read.
    InvalidTorrentFile { detail: String },
    /// An add's .torrent file is BitTorrent v2 only (BEP 52: `meta version` 2, no `pieces`), which
    /// the service can't run yet.
    TorrentV2Only,
    /// Adding torrent `id` to librqbit again, as a check does, failed after taking it out.
    AddAgainFailed { id: TorrentId, detail: String },
    /// A setting that restarts the torrents was applied, and they didn't start again.
    NotRestarted { detail: String },
    /// Anything else, with the text of the error as it is.
    Internal { detail: String },
}

/// Why the service refused a request: the facts, which clients word.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "refusal", rename_all = "snake_case")]
pub enum Refusal {
    /// An add names no destination and there's no default destination.
    NoDestination,
    /// An add's destination can't be reached.
    Destination { reason: Unavailable },
    /// The default destination being set can't be reached.
    DefaultDestination { reason: Unavailable },
    /// A command for torrent `id`, or its details.
    Torrent { id: TorrentId, why: TorrentRefusal },
    /// The service is stopping: every request is refused from then on, but a hello, answered with
    /// how far the stop has got ([`Response::Stopping`]). A client waits for it to go, then starts a
    /// new one.
    Stopping,
    /// An `Undo` with nothing on the undo stack.
    NothingToUndo,
    /// The command was taken back by an Undo before it ended (#190): what it did so far is put
    /// back, and the Undo is answered for that.
    Undone,
    /// `undo` can't be undone, for `why`: it's dropped from the stack, and nothing of it moved.
    Undo { undo: Undoable, why: CantUndo },
}

/// A torrent of a selection's Move, and what to do with the files it finds in the new destination.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct MoveOf {
    pub id: TorrentId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clash: Option<Answered>,
    /// The name it takes there, its own folder's or its one file's (a clash's Rename…, #270): as a
    /// Rename's, decided at its turn: a folder there is merged into, a file at one of its paths is a clash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<FileName>,
}

/// A torrent a Move would meet files at, in the new destination (#270): those files, as found.
/// With `other`, they're where that torrent in the list has its files (even with nothing at them
/// now), which a Move never replaces nor takes: only a new name moves it there.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Clashing {
    pub id: TorrentId,
    pub files: Vec<Found>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other: Option<TorrentId>,
}

/// A torrent of a `Torrents` command that didn't do as asked, and why.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TorrentFailed {
    pub id: TorrentId,
    pub failure: Fault,
}

/// Why a request failed: refused, or failed otherwise ([`Response::Refused`], [`Response::Error`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "fault", rename_all = "snake_case")]
pub enum Fault {
    Refused { refusal: Refusal },
    Error { error: ServiceError },
}

/// How long a client waits for a service it asked to go, or saw stopping, before it tells it to
/// quit (`client::connection`). For one it asked, counted from the last rise it saw in the stop's
/// progress ([`Response::Stopping`]), so a long stop that goes on is never cut short (#625).
pub const REPLACE_WITHIN: Duration = Duration::from_secs(30);

/// How long a service's stop may go without progress before the service exits without finishing
/// it, leaving its torrents as after a crash. Shorter than [`REPLACE_WITHIN`], which a client counts
/// from the last progress it saw, so a stop that sticks, at its start or after going on for a
/// while, is gone by itself before a client would tell it to quit.
pub const STOP_WITHIN: Duration = Duration::from_secs(20);

const _: () =
    assert!(STOP_WITHIN.as_secs() < REPLACE_WITHIN.as_secs(), "a stop that sticks ends by itself before a client tells it to quit");

/// How many actions the undo stack holds: the oldest goes past it.
pub const UNDO_DEPTH: usize = 20;

/// A subscription's snapshots of the engine's changes come at most one per this, so a busy engine
/// doesn't flood a client; a change of the settings and a new subscription come at once.
pub const SNAPSHOTS_EVERY: Duration = Duration::from_millis(100);

/// What an Undo would undo, or did: the action and the torrents it was done to, one step of the
/// stack (a Remove or a Delete of several is one: #235).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Undoable {
    /// Which entry of the stack it is: each has its own, larger than any before.
    pub seq: u64,
    pub action: UndoAction,
    /// Each torrent, by id (the one it had, and has again once it's back), in order. Never empty.
    pub torrents: Vec<Named>,
}

/// A torrent of an undo entry: its id and its name, or its info hash without one.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub id: TorrentId,
    pub name: String,
}

/// What an `Undo` undid: the entry, with the torrents that came back in `undo`, and those of it
/// that couldn't, each with why (an undo of several torrents brings back each on its own), and the
/// files or folders of those back that stayed in the Trash ([`InTrash`]). One whose torrents none
/// came back is refused instead ([`Refusal::Undo`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Undone {
    pub undo: Undoable,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<NotBack>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stayed: Vec<InTrash>,
}

/// A torrent of an undo that didn't come back, and why: nothing of it moved. `action` is what it
/// undid of that torrent (of a Delete's selection, a torrent without info was removed).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct NotBack {
    pub torrent: Named,
    pub action: UndoAction,
    pub why: CantUndo,
}

/// A file or folder an undo didn't put back (ADR 0015, rule 9): `path` is the one it had, and
/// `why` why it's where it went.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct InTrash {
    pub path: AbsolutePath,
    pub why: Stayed,
}

/// Why an item an undo would put back stayed in the Trash, or gone from it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Stayed {
    /// Something else is at its path: it stays in the Trash.
    Taken,
    /// It's gone from the Trash (emptied, or taken out by hand) and isn't at its path: it stays gone.
    Emptied,
    /// A folder on its way back is a symbolic link or a file: it stays in the Trash.
    NotAFolder,
    /// Moving it back failed: `detail` is the system's text. It stays in the Trash.
    Failed { detail: String },
}

/// The actions Undo can undo.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UndoAction {
    Remove,
    Delete,
    /// Files moved to the Trash and set Off, `count` of them (those that were on disk).
    TrashFiles {
        count: usize,
    },
    /// A Rename (#331): its undo renames it back.
    Rename,
    /// `count` files placed elsewhere in their torrent's folder (#358): its undo places them back.
    PlaceFiles {
        count: usize,
    },
    /// The priority of `count` files set (#1032): its undo sets the ones they had back.
    SetPriority {
        count: usize,
    },
}

/// Why an Undo can't be carried out, found before anything moves (but [`CantUndo::AddFailed`] and
/// [`CantUndo::PriorityFailed`]): it's dropped from the stack. An item that can't go back doesn't
/// refuse it: it stays in the Trash, and the undo says so ([`InTrash`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CantUndo {
    /// The torrent is in the list again: added since.
    InList,
    /// Another torrent in the list has the files now (#371): at the torrent's paths, or its own
    /// folder, in any spelling, or a Move of it that is waiting or under way. Bringing the torrent
    /// back would have two torrents write the same files. `other` is that torrent, `path` the one of
    /// the undone torrent's files (or its folder) where they clash. `magnet` is the
    /// undone torrent's own magnet link (its info hash, name and trackers), which stays valid after
    /// the entry is dropped; none for a torrent without an info hash.
    AnotherHasFiles { other: Named, path: AbsolutePath, magnet: Option<String> },
    /// A failed Delete's torrent, or the one whose files were moved, isn't in the list any more.
    NotInList,
    /// A Delete of the torrent is under way, or it's partly deleted.
    Deleting,
    /// A file or folder Delete moved isn't in the Trash any more: the Trash was emptied, or it was
    /// put back or moved by hand.
    NotInTrash { path: AbsolutePath },
    /// Something is at the path a file or folder would go back to.
    PathTaken { path: AbsolutePath },
    /// A folder on the way back is a symbolic link or a file, not a real folder.
    NotAFolder { path: AbsolutePath },
    /// A Move to Trash's files aren't at the paths they went to the Trash from any more: a newer
    /// undo of the torrent (a Rename's, a Place's) was refused, so the torrent stays as that left it
    /// (#1032). Its files stay in the Trash.
    Changed,
    /// The torrent's record names no destination.
    NoDestination,
    /// What was kept of the torrent to add it again can't be read.
    NotKept,
    /// Adding the torrent again failed once its files were back: `detail` is why.
    AddFailed { detail: String },
    /// The torrent's destination can't be reached.
    Destination { reason: Unavailable },
    /// A Move to Trash's files were back, but setting their priorities again failed: `detail` is why.
    PriorityFailed { detail: String },
    /// The undo failed for a reason that isn't one of the above (the service couldn't finish it, say):
    /// `detail` is why. Nothing is known to have been left half done beyond what the others say.
    Failed { detail: String },
    /// The service failed it, for this reason, which clients word as any other.
    Error { error: ServiceError },
    /// The service refused what the undo asked of it, for this reason.
    Refused { refusal: Box<Refusal> },
}

/// A share ratio, uploaded ÷ Size, in hundredths (2.0 is 200): from 0.01 to 1000.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "u64", into = "u64")]
pub struct Ratio(NonZeroU32);

impl Ratio {
    pub const MAX_HUNDREDTHS: u64 = 100_000;

    pub fn new(hundredths: u64) -> Result<Self, LimitProblem> {
        match hundredths {
            0 => Err(LimitProblem::TooLow),
            1..=Self::MAX_HUNDREDTHS => Ok(Self(NonZeroU32::new(hundredths as u32).expect("at least 1"))),
            _ => Err(LimitProblem::TooHigh),
        }
    }

    pub fn hundredths(self) -> u64 {
        self.0.get().into()
    }
}

impl TryFrom<u64> for Ratio {
    type Error = String;

    fn try_from(hundredths: u64) -> Result<Self, String> {
        Self::new(hundredths).map_err(|problem| format!("{hundredths} hundredths isn't a ratio: {problem:?}"))
    }
}

impl From<Ratio> for u64 {
    fn from(ratio: Ratio) -> u64 {
        ratio.hundredths()
    }
}

/// How long to seed, in whole minutes: from a minute to ten years.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "u64", into = "u64")]
pub struct SeedTime(NonZeroU32);

impl SeedTime {
    pub const MAX_MINUTES: u64 = 10 * 366 * 24 * 60;

    pub fn new(minutes: u64) -> Result<Self, LimitProblem> {
        match minutes {
            0 => Err(LimitProblem::TooLow),
            1..=Self::MAX_MINUTES => Ok(Self(NonZeroU32::new(minutes as u32).expect("at least 1"))),
            _ => Err(LimitProblem::TooHigh),
        }
    }

    pub fn minutes(self) -> u64 {
        self.0.get().into()
    }

    pub fn duration(self) -> Duration {
        Duration::from_secs(self.minutes() * 60)
    }
}

impl TryFrom<u64> for SeedTime {
    type Error = String;

    fn try_from(minutes: u64) -> Result<Self, String> {
        Self::new(minutes).map_err(|problem| format!("{minutes} minutes isn't a seeding time: {problem:?}"))
    }
}

impl From<SeedTime> for u64 {
    fn from(time: SeedTime) -> u64 {
        time.minutes()
    }
}

/// When a finished torrent stops seeding, for all of them: at a ratio, after a time, whichever
/// comes first; `None` never.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SeedingLimits {
    pub ratio: Option<Ratio>,
    pub time: Option<SeedTime>,
}

/// One of the two seeding limits.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum SeedingLimit {
    Ratio,
    Time,
}

/// The seeding limit a torrent reached, at its value: why it's Done.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(tag = "limit", content = "at", rename_all = "snake_case")]
pub enum Reached {
    Ratio(Ratio),
    Time(SeedTime),
}

/// Which way data goes: downloaded from peers, or uploaded to them.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Download,
    Upload,
}

impl Direction {
    pub const BOTH: [Direction; 2] = [Direction::Download, Direction::Upload];
}

/// A speed limit for all torrents together, in bytes per second: from [`SpeedLimit::MIN`] to
/// [`SpeedLimit::MAX`].
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "u64", into = "u64")]
pub struct SpeedLimit(NonZeroU32);

/// Why a number can't be a [`SpeedLimit`], a [`Ratio`] or a [`SeedTime`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitProblem {
    /// Below the least it holds.
    TooLow,
    /// Above the most it holds.
    TooHigh,
}

impl SpeedLimit {
    /// One 16 KiB block a second: librqbit asks its rate limiter for a whole block at once. Below one,
    /// upstream's librqbit fails every request; only our fork goes on (#933).
    pub const MIN: u64 = 16 * 1024;
    /// The most librqbit's limiter holds: `u32::MAX`, just under 4 GiB/s.
    pub const MAX: u64 = u32::MAX as u64;

    pub fn new(bytes_per_sec: u64) -> Result<Self, LimitProblem> {
        match bytes_per_sec {
            ..Self::MIN => Err(LimitProblem::TooLow),
            Self::MIN..=Self::MAX => Ok(Self(NonZeroU32::new(bytes_per_sec as u32).expect("at least MIN"))),
            _ => Err(LimitProblem::TooHigh),
        }
    }

    pub fn bytes_per_sec(self) -> NonZeroU32 {
        self.0
    }
}

impl TryFrom<u64> for SpeedLimit {
    type Error = String;

    fn try_from(bytes_per_sec: u64) -> Result<Self, String> {
        Self::new(bytes_per_sec).map_err(|problem| format!("{bytes_per_sec} B/s isn't a speed limit: {problem:?}"))
    }
}

impl From<SpeedLimit> for u64 {
    fn from(limit: SpeedLimit) -> u64 {
        limit.0.get().into()
    }
}

/// The speed limits for all torrents together, each way; `None` is unlimited.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SpeedLimits {
    pub download: Option<SpeedLimit>,
    pub upload: Option<SpeedLimit>,
}

impl SpeedLimits {
    pub fn get(&self, direction: Direction) -> Option<SpeedLimit> {
        match direction {
            Direction::Download => self.download,
            Direction::Upload => self.upload,
        }
    }

    pub fn set(&mut self, direction: Direction, limit: Option<SpeedLimit>) {
        match direction {
            Direction::Download => self.download = limit,
            Direction::Upload => self.upload = limit,
        }
    }
}

/// A path from the root, as every path on disk in the protocol is: clients resolve theirs (against
/// their own working directory) before sending, so the service never sees a relative one. One
/// that isn't absolute doesn't deserialize.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(transparent)]
pub struct AbsolutePath(PathBuf);

impl AbsolutePath {
    /// `Err` hands the path back if it isn't absolute.
    pub fn new(path: impl Into<PathBuf>) -> Result<Self, PathBuf> {
        let path = path.into();
        if path.is_absolute() { Ok(Self(path)) } else { Err(path) }
    }

    pub fn into_path_buf(self) -> PathBuf {
        self.0
    }
}

impl std::ops::Deref for AbsolutePath {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl PartialEq<Path> for AbsolutePath {
    fn eq(&self, other: &Path) -> bool {
        self.0 == other
    }
}

impl PartialEq<PathBuf> for AbsolutePath {
    fn eq(&self, other: &PathBuf) -> bool {
        &self.0 == other
    }
}

impl AsRef<Path> for AbsolutePath {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl<'de> Deserialize<'de> for AbsolutePath {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let path = PathBuf::deserialize(deserializer)?;
        Self::new(path).map_err(|path| serde::de::Error::custom(format!("not an absolute path: {}", path.display())))
    }
}

/// Why a torrent can't do what it's asked.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TorrentRefusal {
    /// No torrent in the list has the id.
    NotInList,
    NoInfoYet,
    /// Cancel check on a torrent that isn't being checked.
    NotChecking,
    /// Replace on a torrent whose files all match (#374): nothing at its paths is
    /// another's.
    NothingToReplace,
    /// Resume on a torrent whose files don't match: it asks first (rule 4), "Replace your files
    /// with the torrent's? Yours go to the Trash." Only Replace answers yes. Not refused once a file
    /// changed since it was read: it's checked. `yours`: the files of the person's that go to the
    /// Trash, as it says (those that don't match, not the missing), each below the folder the torrent
    /// was added into, so it starts with the torrent's own folder; a single-file torrent's is its
    /// file name. The service fills it as it refuses; the lifecycle's own refusal has none.
    AsksFirst {
        yours: Vec<PathBuf>,
    },
    /// Replace on a torrent whose file at `path`, which doesn't match, is another torrent
    /// in the list's own, `other`'s (its note names it, #374): trashing it would take it from that
    /// one. Nothing moved.
    UsedBy {
        other: Named,
        path: AbsolutePath,
    },
    /// Fetching its info failed, so it never will have it.
    FetchFailed,
    /// Delete is moving its files to the Trash: nothing else is done to it until that ends.
    Deleting,
    /// Delete moved some of its files to the Trash: resuming or checking it would make them
    /// again, so only Delete (again) and Remove apply.
    PartlyDeleted,
    /// Its destination can't be reached, so it can't do `action`.
    DestinationUnavailable {
        action: Action,
        reason: Unavailable,
    },
    /// It has no file at this index.
    NoFile {
        index: usize,
    },
    /// Delete couldn't move these to the Trash: they're still where they were. Nothing moved, so
    /// it's still in the list as it was; or some did, and it's stopped there until Delete is tried
    /// again.
    NotTrashed {
        /// The torrent's name, for the sentence that says it.
        name: String,
        kept: Vec<Kept>,
    },
    /// A Move to Trash couldn't move these files to the Trash: they're Off all the same, and still
    /// where they were. What did move can be undone.
    FilesNotTrashed {
        /// The torrent's name, for the sentence that says it.
        name: String,
        kept: Vec<Kept>,
    },
    /// Its files are being moved to a new destination (#24): Check and another Move wait for it
    /// to end, and are refused meanwhile.
    Moving,
    /// Its Move waits its turn behind another's (#270): another Move of it is refused.
    WaitingToMove,
    /// Cancel move on a torrent whose Move isn't waiting: it's under way, or there's none.
    NotWaitingToMove,
    /// An Undo is putting it back (its files, or what an aborted Delete moved): none of its
    /// commands applies until its part of the undo is over, and nothing waits for it (#468).
    BeingPutBack,
    /// A Move or a Rename: something is at these paths in the new destination (or under the new
    /// name), which the torrent's files would take, as they are now. The client asks what to do with them and sends the Move again with
    /// its [`Answered`], which holds these.
    Clash {
        files: Vec<Found>,
    },
    /// A Move whose clash was answered (#270): what's at `path` in the new destination wasn't there
    /// when it was answered, or isn't as it was (an earlier Move put a file there, say, or one was
    /// written). Nothing moved; asking again would show it.
    ClashChanged {
        path: AbsolutePath,
    },
    /// A clash answered with a Rename for a file (#1332): its new path under that name, `path`, is
    /// taken: something is at it on disk, another torrent's file, or another of this torrent's files
    /// would be there or on the way to it. Nothing moved.
    NameTaken {
        path: AbsolutePath,
    },
    /// A Move (#270): the file at `path` in the new destination is one of another torrent's in the
    /// list (where it is, or where its Move takes it), however it's reached. It's never replaced,
    /// nor taken as this torrent's, whatever the clash's answer: nothing moved.
    AnothersFiles {
        path: AbsolutePath,
    },
    /// A Move into a folder inside the torrent's own (the same folder on disk, however it's spelled).
    IntoItself,
    /// A Move into the folder its files are in already (the same folder on disk, however it's
    /// spelled: through a link, in another case, with `..`): nothing moves.
    AlreadyThere,
    /// A Move didn't happen, for `why`: what it had copied is gone, and it's back where it was.
    NotMoved {
        name: String,
        why: NotMoved,
    },
    /// A Move or a Rename while it's Unchecked (rule 5): nothing is known of which files are its own
    /// until a Check, so nothing moves.
    Unchecked,
    /// A Move or a Rename while a check that started from Unchecked runs, the person's first or
    /// Phantom's own (after an undo, a crash): the files it would carry are the check's to say. Not
    /// queued; asked again once it's done.
    Checking,
    /// A Rename: `path`, the new name in its destination, is where another torrent in the list,
    /// `other`, keeps its files.
    NameOfAnother {
        path: AbsolutePath,
        other: String,
    },
    /// A Rename to the name it has but in another case, on a drive that doesn't tell cases apart.
    OnlyCase,
    /// A Rename to the name it has but in another Unicode form (`é` as one character or as `e` and an
    /// accent), which a drive that doesn't tell them apart takes for the same name.
    OnlyNormalization,
    /// A Rename didn't happen, for `why`: it keeps the name it had.
    NotRenamed {
        name: String,
        why: NotMoved,
    },
    /// Files weren't placed (#358), `files` as listed, for `why`: each is where it was.
    NotPlaced {
        files: Vec<String>,
        why: NotPlaced,
    },
}

/// Why files weren't placed in their torrent's folder (#358).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NotPlaced {
    /// A torrent of one file has no folder: its file's name is the torrent's, which Rename gives.
    OneFile,
    /// Two of its files would be at `path` (as the drive compares names), now or once placed: a
    /// swap or a chain of places isn't done in one go.
    SamePath { path: FilePath },
    /// A file would be at `path`, where a folder on the way to another of its files is, now or once
    /// placed, or the other way round.
    OnTheWay { path: FilePath },
    /// Placing them failed, for `why`: what moved went back.
    Failed { why: NotMoved },
}

impl TorrentRefusal {
    /// Why a torrent has no details, as the list has it (`None`: not in it): not in the list,
    /// fetching its info failed, or it has none yet.
    pub fn without_details(torrent: Option<&TorrentInfo>) -> Self {
        match torrent.map(|t| &t.status) {
            None => Self::NotInList,
            Some(Status::Error { failure: TorrentFailure::FetchFailed { .. } }) => Self::FetchFailed,
            Some(_) => Self::NoInfoYet,
        }
    }
}

/// Why a Move didn't happen.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NotMoved {
    /// The old or the new destination can't be reached any more.
    Unavailable { reason: Unavailable },
    /// The new destination's disk is full.
    DiskFull,
    /// A file copied into the new destination is gone from there: deleted by hand, say.
    CopyGone { path: AbsolutePath },
    /// Something on the way to `path` in the new destination is a symbolic link or a file, not a
    /// real folder: nothing is moved through it.
    NotAFolder { path: AbsolutePath },
    /// Something was put at `path` in the new destination while the files were copied: nothing goes
    /// over it.
    Taken { path: AbsolutePath },
    /// A Remove or a Delete of it came first.
    Cancelled,
    /// Phantom stopped (or crashed) while it moved.
    Interrupted,
    /// The new destination's drive holds no file as large as `path`, only up to `largest` bytes: refused before
    /// anything is copied.
    TooBig { path: AbsolutePath, largest: u64 },
    /// The folder at `path`, inside the torrent's folder, is a volume of its own: no file is renamed across its edge.
    OtherVolume { path: AbsolutePath },
    /// Copying failed otherwise; `detail` is the system's text.
    Failed { detail: String },
}

/// A file or folder of a torrent's that Delete couldn't move to the Trash.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Kept {
    pub path: AbsolutePath,
    pub why: KeptWhy,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeptWhy {
    /// Its volume has no Trash, such as some external drives and network shares: Phantom won't
    /// erase it instead. On Linux, also a drive with no trash Phantom may write, whose items would
    /// go to the home trash on another drive: copied there and deleted, which Phantom never does.
    NoTrash,
    /// Moving it failed otherwise, e.g. it's locked; `detail` is the system's text.
    Failed { detail: String },
    /// Phantom stopped (or crashed) before it was moved.
    Interrupted,
}

/// The answer to an add.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Added {
    pub id: TorrentId,
    pub name: Option<String>,
    /// A torrent with the same info hash was already in the list, and `id` is that torrent's.
    pub already_existed: bool,
}

/// What the service found wrong at its start: the same for the whole run, in every [`Snapshot`].
/// All empty when nothing was.
#[derive(Serialize, Deserialize, Debug, Default, Clone, PartialEq, Eq)]
pub struct StartReport {
    /// The names, as `settings.json` has them, of the settings the service found invalid when it
    /// read the file and reset to their defaults.
    pub reset: Vec<String>,
    /// Where the service kept the torrents' database (`records.db`) aside, when it started because
    /// it couldn't read it, and so with an empty list. `None` at every other start, and in a run
    /// after the first (a restart of the engine after a setting).
    pub records_set_aside: Option<PathBuf>,
    /// The name of each torrent whose saved record the service couldn't read at its first start:
    /// it's left out of the list, its row moved to `records.unreadable.json` and its files untouched.
    /// `None` where the name can't be read either.
    pub records_unreadable: Vec<Option<String>>,
}

/// What clients see of the torrents at one moment: the list, and the files of those a subscriber
/// watches. Everything a client shows comes from one, so it can't contradict itself.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
pub struct Snapshot {
    /// Which run of the engine it's from: a later one is larger. A client orders snapshots by
    /// `(epoch, version)` and keeps the latest, so one from another connection, or from before
    /// the service restarted, never replaces a newer one.
    pub epoch: u64,
    /// Counts up with every change in the torrents, within an epoch; not with what's watched.
    pub version: u64,
    /// The torrents it was built for (its `Subscribe`'s `watching`): it has the details of those
    /// that have info, and says nothing of others'.
    pub watching: Vec<TorrentId>,
    /// Every torrent, including those fetching info, by id.
    pub torrents: Vec<TorrentInfo>,
    /// The details of the watched torrents that have info, by id.
    pub details: Vec<Details>,
    /// What the service had to tell of its start.
    pub start: StartReport,
    /// Each disk torrents download to that still need space on it: what they need and what's
    /// free. Warnings follow from it ([`Volume::short`], [`Volume::too_big`]); none ever blocks
    /// an add.
    pub volumes: Vec<Volume>,
    /// The service's undo stack, oldest first: an `Undo` undoes the last.
    pub undo: Vec<Undoable>,
    /// Why the entries that left the undo stack last did, oldest first: the last
    /// [`Left::KEPT`], kept across restarts. A client that sees an entry in its notice
    /// gone from `undo` reads here whether it was undone, refused, pushed past the last 20, taken
    /// by a newer Delete or dropped. Repeated in every snapshot until newer ones push them out.
    pub left: Vec<Left>,
    /// Why the default destination can't be reached now (the drive isn't connected, the folder is
    /// gone, no permission), if it can't; the service watches it as it does a torrent's
    /// destination. `None` while it can, or there's none.
    pub default_destination_unavailable: Option<Unavailable>,
    /// Why peers on the internet likely can't connect, while that's likely ([`Reach::Hard`]).
    #[serde(default)]
    pub hard_to_reach: Option<HardToReach>,
    /// The files saved under other names since the service's engine started, their drive having no room for
    /// those they have, oldest first.
    #[serde(default)]
    pub saved_as: Vec<SavedAs>,
    /// The settings and their changes, as they are now (#221): a change from any client shows in
    /// every client at once.
    pub settings: Option<Configured>,
}

/// Files of a torrent saved under other names, as its drive can't hold those they have (#1157): too long, with a
/// character it doesn't take, or the same as another's there.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SavedAs {
    pub torrent: String,
    /// Each one's path in the torrent, as it was and as it's saved; or the torrent's own name.
    pub files: Vec<(PathBuf, PathBuf)>,
    /// Those too big for the drive, which aren't downloaded there ([`File::too_big`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub too_big: Vec<PathBuf>,
}

impl Snapshot {
    /// Torrent `id` as the list has it, if it's there.
    pub fn torrent(&self, id: TorrentId) -> Option<&TorrentInfo> {
        self.torrents.iter().find(|t| t.id == id)
    }

    /// Torrent `id`'s details, or why there are none ([`TorrentRefusal::without_details`]). A
    /// snapshot has the details only of the torrents it watches.
    pub fn details_of(&self, id: TorrentId) -> Result<&Details, TorrentRefusal> {
        self.details.iter().find(|d| d.id == id).ok_or_else(|| TorrentRefusal::without_details(self.torrent(id)))
    }
}

/// Whether peers on the internet can connect to this machine (#9), from what the service has seen:
/// it asks nobody. It starts over with the engine and with this machine's address.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    #[default]
    Unknown,
    /// They can: one did, the last time at `last`.
    Reachable { last: SystemTime },
    /// They likely can't: none did in an hour of running torrents with peers, and `cause` was
    /// there all along.
    Hard { cause: HardToReach },
}

/// Why peers on the internet likely can't connect.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HardToReach {
    /// macOS's Local Network privacy keeps Phantom from the router.
    LocalNetwork,
    /// No router answered.
    NoRouter,
    /// The router refused to forward the port.
    Refused,
    /// The router forwards the port, and has no public address itself: there's another in front.
    NoPublicAddress,
    /// The UPnP setting is off.
    UpnpOff,
}

impl HardToReach {
    pub const ALL: [Self; 5] = [Self::LocalNetwork, Self::NoRouter, Self::Refused, Self::NoPublicAddress, Self::UpnpOff];
}

/// The service's settings at one moment, and the changes it can undo.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Configured {
    /// Counts up with every change of the settings, from the service's start in nanoseconds, so a
    /// later service's are larger: a client keeps the settings of the largest it has seen, as
    /// snapshots from different connections can come in either order.
    pub at: u64,
    pub settings: Settings,
    /// The settings changes an `UndoSetting` can undo, oldest first: the last
    /// [`SettingChange::KEPT`], in memory only, so a restart of the service clears them.
    pub changes: Vec<SettingChange>,
}

/// A change of one setting that an `UndoSetting` can undo.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SettingChange {
    /// Which change it is: each has its own, larger than any before, from the service's start in
    /// nanoseconds.
    pub seq: u64,
    pub name: SettingName,
    /// The id its client gave it (`SetSetting`'s `by`), if it gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<u64>,
}

impl SettingChange {
    /// How many changes are kept.
    pub const KEPT: usize = 20;
}

/// What a `SetSetting` did: the settings now, and the change it made on the service's settings
/// changes, which a client places by it whatever comes first, this or a snapshot listing it; `None`
/// when the value was already that.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SettingSet {
    pub settings: Settings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<SettingChange>,
    /// [`Configured::at`] once the change was made: a snapshot's settings from before it are older.
    pub at: u64,
}

/// What an `UndoSetting` undid, and the settings now: its setting back to what it was.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SettingUndone {
    pub change: SettingChange,
    pub settings: Settings,
}

/// A service setting, by what changes: each [`Setting`] sets one.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum SettingName {
    DefaultDestination,
    ListenPort,
    Upnp,
    KeepAwake,
    DownloadLimit,
    UploadLimit,
    SeedRatio,
    SeedTime,
}

impl SettingName {
    /// Every setting: a new one is a row here (`service/RECIPES.md`).
    pub const ALL: [SettingName; 8] = [
        SettingName::DefaultDestination,
        SettingName::ListenPort,
        SettingName::Upnp,
        SettingName::KeepAwake,
        SettingName::DownloadLimit,
        SettingName::UploadLimit,
        SettingName::SeedRatio,
        SettingName::SeedTime,
    ];

    /// Its name in `settings.json`.
    pub const fn key(self) -> &'static str {
        match self {
            SettingName::DefaultDestination => "default_destination",
            SettingName::ListenPort => "listen_port",
            SettingName::Upnp => "upnp",
            SettingName::KeepAwake => "keep_awake",
            SettingName::DownloadLimit => "download_limit",
            SettingName::UploadLimit => "upload_limit",
            SettingName::SeedRatio => "seed_ratio",
            SettingName::SeedTime => "seed_time",
        }
    }
}

impl Setting {
    /// The setting it sets.
    pub fn name(&self) -> SettingName {
        match self {
            Setting::DefaultDestination(_) => SettingName::DefaultDestination,
            Setting::ListenPort(_) => SettingName::ListenPort,
            Setting::Upnp(_) => SettingName::Upnp,
            Setting::KeepAwake(_) => SettingName::KeepAwake,
            Setting::SpeedLimit { direction: Direction::Download, .. } => SettingName::DownloadLimit,
            Setting::SpeedLimit { direction: Direction::Upload, .. } => SettingName::UploadLimit,
            Setting::SeedRatio(_) => SettingName::SeedRatio,
            Setting::SeedTime(_) => SettingName::SeedTime,
        }
    }
}

/// An entry that left the undo stack, and why.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Left {
    /// The entry's [`Undoable::seq`].
    pub seq: u64,
    pub why: Leave,
}

impl Left {
    /// How many are kept.
    pub const KEPT: usize = 64;
}

/// Why an entry left the undo stack.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Leave {
    /// Its undo finished: what it did is undone (a partly emptied Trash's too). Of a selection,
    /// `refused` are its torrents that didn't come back, each with why (#235); the rest did.
    /// `stayed`: what of those back stayed in the Trash.
    Undone {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        refused: Vec<NotBack>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        stayed: Vec<InTrash>,
    },
    /// Its undo was refused, whoever asked: nothing was undone, and the entry is dropped.
    Refused { why: CantUndo },
    /// Newer ones pushed it past the last 20.
    Aged,
    /// A Move of the whole torrent, or Replace, came for its torrent since (#1032): what its undo
    /// would put back no longer fits where the torrent's files are. What's in the Trash stays there.
    Changed,
    /// It changed nothing, or a stop dropped it while it waited: there was nothing to undo.
    Dropped,
}

/// A disk (a volume) and the torrents downloading to it that still need space there, at one
/// moment.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    /// Where it's mounted, as `statfs` says: `/System/Volumes/Data` for the startup disk's data,
    /// `/Volumes/MyDisk` for a drive. It tells which disk a folder is on.
    pub mount: AbsolutePath,
    /// What Finder calls the disk ("Macintosh HD", "MyDisk"); empty when the disk has none, which clients then call by its mount.
    pub name: String,
    /// What can still be written there; `None` while the disk doesn't answer (a stalled network
    /// volume, say): then nothing on it is short.
    pub free_bytes: Option<u64>,
    /// Each torrent that still needs space here, by id: one wanted running, with info, and what's
    /// left of the files it's getting (files set Off don't count). Never empty.
    pub needs: Vec<Needs>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Needs {
    pub id: TorrentId,
    pub bytes: u64,
}

impl Volume {
    /// What the torrents on it need together.
    pub fn needs_bytes(&self) -> u64 {
        self.needs.iter().map(|n| n.bytes).sum()
    }

    /// The torrents together need more than is free: the disk's warning. Downloads run at once,
    /// so no one torrent is the one that doesn't fit.
    pub fn short(&self) -> bool {
        self.free_bytes.is_some_and(|free| self.needs_bytes() > free)
    }

    /// What torrent `id` needs, when it alone needs more than is free: its own warning.
    pub fn too_big(&self, id: TorrentId) -> Option<u64> {
        let free = self.free_bytes?;
        self.needs.iter().find(|n| n.id == id).map(|n| n.bytes).filter(|&bytes| bytes > free)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct TorrentInfo {
    pub id: TorrentId,
    pub info_hash: String,
    /// While fetching info: from the magnet's `dn=`, if there is one.
    pub name: Option<String>,
    pub status: Status,
    /// Its files' sizes and progress: `None` until its info arrives.
    pub content: Option<Content>,
    pub uploaded_bytes: u64,
    pub download_bytes_per_sec: u64,
    pub upload_bytes_per_sec: u64,
    pub live_peers: u32,
    /// Its info's own name, when it's been renamed to another (#331): `name` is the one on disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_name: Option<String>,
    /// The trackers it names (a magnet's `tr=`, a .torrent's announce list), for its magnet link.
    pub trackers: Vec<String>,
    /// Where it is on disk: the file itself for a single-file torrent, the torrent's folder
    /// otherwise. It may not exist yet. `None` until its info arrives.
    pub location: Option<AbsolutePath>,
    /// What each action would do to it now, as the service decides: clients offer those that
    /// [`Answer::Does`] something, and say why the others don't.
    pub actions: Actions,
}

/// A torrent's files, summed: what it has of the files it's getting.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Content {
    /// The torrent's Size: the files you're getting.
    pub size_bytes: u64,
    /// The torrent's Full size: all its files, whatever their priority.
    pub full_size_bytes: u64,
    /// What it has of the files it's getting; `None` while it's halted ([`Halted`]): no number.
    pub progress_bytes: Option<u64>,
}

impl Content {
    /// Downloaded fraction, 0.0 to 1.0. With every file Off nothing is left: 1.0. `None` while
    /// it's halted.
    pub fn progress(&self) -> Option<f32> {
        self.progress_bytes.map(|had| fraction(had, self.size_bytes))
    }

    /// Whether it has every file it's getting; never while it's halted.
    pub fn complete(&self) -> bool {
        self.progress_bytes.is_some_and(|had| had >= self.size_bytes)
    }

    /// How long what's left takes at `bytes_per_sec`; `None` with nothing left, no speed, or
    /// halted.
    pub fn eta(&self, bytes_per_sec: u64) -> Option<Duration> {
        let left = self.size_bytes.saturating_sub(self.progress_bytes?);
        if left == 0 || bytes_per_sec == 0 {
            return None;
        }
        Some(Duration::from_secs(left / bytes_per_sec))
    }
}

/// What an action would do to a torrent now (#89): something, nothing (with why), or it's
/// refused (with the same reason the command would get).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum Answer {
    Does,
    DoesNothing { why: Why },
    Refused { why: TorrentRefusal },
}

/// Why an action would do nothing to a torrent: answered Ok, but nothing changes.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// Pause on one wanted stopped.
    AlreadyStopped,
    /// Resume on one wanted running.
    AlreadyRunning,
    /// Check on one being checked, or about to be.
    AlreadyChecking,
    /// Delete on one fetching info: it has no files to delete (it's removed).
    NoFilesYet,
    /// Open or Reveal on one whose files are gone from disk.
    FilesMissing,
}

/// Each [`Action`]'s [`Answer`] for one torrent: one field per action, so a new action needs its
/// answer.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Actions {
    pub pause: Answer,
    pub resume: Answer,
    pub check: Answer,
    pub cancel_check: Answer,
    pub set_priority: Answer,
    pub trash_files: Answer,
    pub remove: Answer,
    pub delete: Answer,
    /// Move to another destination.
    #[serde(rename = "move")]
    pub move_to: Answer,
    pub rename: Answer,
    /// Place its files elsewhere in its own folder (#358).
    pub place_files: Answer,
    /// Take its Move out of the queue.
    pub cancel_move: Answer,
    pub replace: Answer,
    pub open: Answer,
    pub reveal: Answer,
}

impl Actions {
    /// Each action's answer, as `answer` says.
    pub fn new(answer: impl Fn(Action) -> Answer) -> Self {
        Self {
            pause: answer(Action::Pause),
            resume: answer(Action::Resume),
            check: answer(Action::Check),
            cancel_check: answer(Action::CancelCheck),
            set_priority: answer(Action::SetPriority),
            trash_files: answer(Action::TrashFiles),
            remove: answer(Action::Remove),
            delete: answer(Action::Delete),
            move_to: answer(Action::Move),
            rename: answer(Action::Rename),
            place_files: answer(Action::PlaceFiles),
            cancel_move: answer(Action::CancelMove),
            replace: answer(Action::Replace),
            open: answer(Action::Open),
            reveal: answer(Action::Reveal),
        }
    }

    pub fn get(&self, action: Action) -> &Answer {
        match action {
            Action::Pause => &self.pause,
            Action::Resume => &self.resume,
            Action::Check => &self.check,
            Action::CancelCheck => &self.cancel_check,
            Action::SetPriority => &self.set_priority,
            Action::TrashFiles => &self.trash_files,
            Action::Remove => &self.remove,
            Action::Delete => &self.delete,
            Action::Move => &self.move_to,
            Action::Rename => &self.rename,
            Action::PlaceFiles => &self.place_files,
            Action::CancelMove => &self.cancel_move,
            Action::Replace => &self.replace,
            Action::Open => &self.open,
            Action::Reveal => &self.reveal,
        }
    }

    /// Whether `action` does something now: what clients offer.
    pub fn does(&self, action: Action) -> bool {
        *self.get(action) == Answer::Does
    }
}

/// Before the service has said: nothing is known to do anything.
impl Default for Actions {
    fn default() -> Self {
        Self::new(|_| Answer::Refused { why: TorrentRefusal::NoInfoYet })
    }
}

/// What can be done to a torrent: its [`TorrentCommand`]s without their arguments, and Open and
/// Reveal, which a client does itself with the torrent's [`TorrentInfo::location`].
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Pause,
    Resume,
    Check,
    /// Stop a running check; the torrent is then Unchecked.
    CancelCheck,
    SetPriority,
    /// Set files Off and move them to the Trash.
    TrashFiles,
    Remove,
    /// Remove, moving its files to the Trash.
    Delete,
    /// Move its files to another destination.
    Move,
    /// Give it a new name on disk (#331).
    Rename,
    /// Place its files elsewhere in its own folder (#358): Move to Folder… and Rename… of files.
    PlaceFiles,
    /// Take a Move that waits its turn out of the queue (#270).
    CancelMove,
    /// Move the files at its paths that aren't its own to the Trash, and download them (#374).
    Replace,
    /// Open its [`TorrentInfo::location`]: the file in its default app, or the folder in Finder.
    /// Offered while its files are on disk (even unfinished ones), not while it's fetching info,
    /// missing files, or its destination is unavailable.
    Open,
    /// Show its [`TorrentInfo::location`] in Finder, selected. Offered when Open is.
    Reveal,
}

impl Action {
    pub const ALL: [Action; 15] = [
        Action::Pause,
        Action::Resume,
        Action::Check,
        Action::CancelCheck,
        Action::SetPriority,
        Action::TrashFiles,
        Action::Remove,
        Action::Delete,
        Action::Move,
        Action::Rename,
        Action::PlaceFiles,
        Action::CancelMove,
        Action::Replace,
        Action::Open,
        Action::Reveal,
    ];
}

#[cfg(test)]
mod actions_tests {
    use super::{Action, Actions, Answer};

    /// `Action::ALL` is every action `Actions` answers for, in its order: a new one can't drop out of
    /// what a client asks of each (the GUI's `commands::put_back`, #468).
    #[test]
    fn every_action_is_in_all() {
        let asked = std::cell::RefCell::new(Vec::new());
        let _ = Actions::new(|a| {
            asked.borrow_mut().push(a);
            Answer::Does
        });
        assert_eq!(asked.into_inner(), Action::ALL);
    }
}

/// The service's settings, the answer to `Settings`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Where an add that names no destination goes. Without one, clients ask for a destination
    /// on every add.
    pub default_destination: Option<AbsolutePath>,
    /// Why `default_destination` can't be reached now, if it can't: the same as every snapshot
    /// says, as the service watches it. `None` while it can, or there's none.
    pub default_destination_unavailable: Option<Unavailable>,
    pub listen_port: ListenPort,
    /// The port peers reach it on now: `listen_port`'s, or a temporary one while a pinned port is
    /// taken by another program.
    pub listening_on: NonZeroU16,
    /// Ask the router to forward the port (UPnP).
    pub upnp: bool,
    /// Keep the computer from going to sleep while a torrent downloads, fetches its info or checks; the display still may.
    pub keep_awake: bool,
    /// For all torrents together; applied at once, without restarting them.
    pub speed_limits: SpeedLimits,
    /// When a finished torrent stops seeding.
    pub seeding: SeedingLimits,
}

/// The port for incoming peer connections: picked once at random and kept, so a forward set up by
/// hand on a router keeps working, or pinned by the user and never changed automatically.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ListenPort {
    /// Picked by the service; replaced only when another program has taken it.
    Picked(NonZeroU16),
    /// Set by the user; while another program has it, the service listens on a temporary port.
    Pinned(NonZeroU16),
}

impl ListenPort {
    pub fn port(self) -> NonZeroU16 {
        match self {
            ListenPort::Picked(port) | ListenPort::Pinned(port) => port,
        }
    }
}

/// One setting with its new value; `None` unsets it, which is its default.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "name", content = "value", rename_all = "snake_case")]
pub enum Setting {
    /// A folder that exists; `None`: no default, so every add asks.
    DefaultDestination(Option<AbsolutePath>),
    /// Pin the port; `None`: the service picks it, keeping a pinned one (as picked) until another
    /// program takes it.
    ListenPort(Option<NonZeroU16>),
    /// `None`: on.
    Upnp(Option<bool>),
    /// `None`: off.
    KeepAwake(Option<bool>),
    /// `None`: unlimited.
    SpeedLimit { direction: Direction, limit: Option<SpeedLimit> },
    /// Stop seeding at this ratio; `None`: never.
    SeedRatio(Option<Ratio>),
    /// Stop seeding after this long; `None`: never.
    SeedTime(Option<SeedTime>),
}

/// A torrent's files and where they are, in a [`Snapshot`] for a torrent watched.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Details {
    pub id: TorrentId,
    pub files: Vec<File>,
    /// Where the torrent is on disk: the file itself for a single-file torrent, the torrent's
    /// folder otherwise. It may not exist yet.
    pub location: AbsolutePath,
    /// The drive it's on tells `a.txt` from `A.txt`, so they're two names (#1157): not while the
    /// service knows of none.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tells_cases: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// Names the file in `SetPriority` and `TrashFiles`; stays the same for the torrent's whole life.
    /// Counts from 0 over the files shown: BEP 47 padding, which is never shown, takes no number.
    pub index: usize,
    /// Inside the torrent, e.g. `disc 1/track 01.flac`: where it's placed (#358), if it is.
    pub path: PathBuf,
    /// Its path as the torrent names it, while it's placed elsewhere (#358).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<PathBuf>,
    pub size_bytes: u64,
    /// What the torrent has of it; `None` while the torrent is halted ([`Halted`]), whatever the file.
    pub progress_bytes: Option<u64>,
    pub priority: Priority,
    /// Gone from disk (or of a size it can't have) since it was last checked. Only a file whose
    /// priority is Normal is missing.
    pub missing: bool,
    /// At its path is a file that isn't the torrent's (#374): nothing writes into it. Only while the
    /// torrent's files don't match; never missing too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mismatched: bool,
    /// At its path, as the service last looked: what Open, Reveal and Move to Trash act on. Not one
    /// in the Trash, nor one set Off that was never made, nor one set Off whose torrent's file is a
    /// stub in Phantom's folder (rule 6): what's at its path, if anything, is the person's.
    pub on_disk: bool,
    /// Its drive holds no file as large, only up to this many bytes (FAT32's 4 GiB, #1157): it isn't downloaded
    /// there, and the rest of the torrent is. Only while it's set to be downloaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub too_big: Option<u64>,
}

impl File {
    /// Downloaded fraction, 0.0 to 1.0; `None` while the torrent is halted.
    pub fn progress(&self) -> Option<f32> {
        self.progress_bytes.map(|had| fraction(had, self.size_bytes))
    }
}

/// `had` of `size`, 0.0 to 1.0: 1.0 of nothing.
fn fraction(had: u64, size: u64) -> f32 {
    if size == 0 { 1.0 } else { (had as f64 / size as f64) as f32 }
}

/// Why a torrent is halted where it shows no progress number (ADR 0015, rule 3): a theme draws
/// each its own way. Unchecked isn't a problem; the rest are.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Halted {
    Unchecked,
    MissingFiles,
    FilesDontMatch,
    DestinationUnavailable,
    /// Not a problem: its drive hasn't answered yet, as the service starts.
    WaitingForDrive,
    Error,
}

impl Status {
    /// The [`Halted`] this status is, if it's one: a torrent shown so has no progress number.
    pub fn halted(&self) -> Option<Halted> {
        match self {
            Status::Unchecked => Some(Halted::Unchecked),
            Status::MissingFiles => Some(Halted::MissingFiles),
            Status::FilesDontMatch => Some(Halted::FilesDontMatch),
            Status::DestinationUnavailable { .. } => Some(Halted::DestinationUnavailable),
            Status::WaitingForDrive => Some(Halted::WaitingForDrive),
            Status::Error { .. } => Some(Halted::Error),
            Status::FetchingInfo
            | Status::Checking
            | Status::Downloading
            | Status::Seeding
            | Status::Paused
            | Status::Done { .. }
            | Status::Moving { .. }
            | Status::WaitingToMove { .. } => None,
        }
    }

    /// The seeding limit it stopped at: Done's, kept by Moving and Waiting to move while a Move or a
    /// Rename of it runs.
    pub fn reached(&self) -> Option<Reached> {
        match self {
            Status::Done { reached } | Status::Moving { reached, .. } | Status::WaitingToMove { reached } => *reached,
            Status::FetchingInfo
            | Status::Checking
            | Status::Unchecked
            | Status::Downloading
            | Status::Seeding
            | Status::Paused
            | Status::MissingFiles
            | Status::FilesDontMatch
            | Status::DestinationUnavailable { .. }
            | Status::WaitingForDrive
            | Status::Error { .. } => None,
        }
    }
}

/// Whether a file is downloaded, and in what order: a torrent's High files before its Normal ones,
/// and those before its Low ones, by name within each. An order, not a wait: peers without any of
/// the first give of the next. Ordered as a list sorted by priority reads.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    High,
    Normal,
    Low,
    /// Not downloaded.
    Off,
}

impl Priority {
    /// Every one, High first.
    pub const ALL: [Self; 4] = [Self::High, Self::Normal, Self::Low, Self::Off];

    /// Whether a file of it is downloaded, and counts in the torrent's Size and progress.
    pub const fn gets(self) -> bool {
        match self {
            Priority::High | Priority::Normal | Priority::Low => true,
            Priority::Off => false,
        }
    }
}

/// What a torrent is doing right now, in the glossary's words. Ordered as a list sorted by
/// status reads.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    FetchingInfo,
    /// Verifying files already on disk.
    Checking,
    /// A check was cancelled: what's on disk isn't verified, so nothing is known of its progress
    /// until it's checked again.
    Unchecked,
    Downloading,
    Seeding,
    /// Paused before it was complete.
    Paused,
    /// Complete and stopped: paused, or `reached` a seeding limit.
    Done {
        reached: Option<Reached>,
    },
    /// Files it had downloaded are gone from disk; resuming downloads them again.
    MissingFiles,
    /// Files at its paths aren't its own (#374): nothing writes into them. Check checks them again;
    /// Replace moves them to the Trash and downloads the torrent's.
    FilesDontMatch,
    /// Its destination can't be reached, e.g. the drive isn't connected.
    DestinationUnavailable {
        reason: Unavailable,
    },
    /// Its destination's drive hasn't answered yet, as the service starts ([`Unavailable::WaitingForDrive`]): kept away
    /// from its files as at Destination unavailable, which it becomes once the drive has been silent for about 10 s,
    /// else goes on as it was.
    WaitingForDrive,
    /// Its files are being moved to a new destination: `done` of `total` bytes copied (both none
    /// while nothing is copied: a rename on the same drive, or a move ending or going back).
    /// `reached`: the seeding limit it stopped at, as [`Status::Done`] has it, kept while it moves.
    Moving {
        done: u64,
        total: u64,
        reached: Option<Reached>,
    },
    /// Its Move waits for the one before it to end (#270): the Moves of a selection run one after
    /// another. `reached`: the seeding limit it stopped at, kept while it waits, as Moving keeps it.
    WaitingToMove {
        reached: Option<Reached>,
    },
    Error {
        failure: TorrentFailure,
    },
}

/// What went wrong with a torrent: the case, which clients word, and librqbit's own text, kept as
/// it is (#100).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TorrentFailure {
    /// Fetching its info failed, so it never had any.
    FetchFailed { detail: String },
    /// Adding it to librqbit again, as a check does, failed after taking it out.
    AddAgainFailed { detail: String },
    /// librqbit stopped it with this error.
    Librqbit { detail: String },
    /// Its disk is full (ENOSPC): free some space, then Resume.
    DiskFull,
    /// Delete moved some of its files to the Trash, but not these: it's halted until Delete is
    /// tried again.
    NotTrashed { kept: Vec<Kept> },
}

/// Why a destination can't be reached.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Unavailable {
    /// Its drive isn't mounted: one under `/Volumes`, or on Linux at a mount point.
    DriveNotConnected {
        name: String,
    },
    FolderMissing {
        path: AbsolutePath,
    },
    NoPermission {
        path: AbsolutePath,
    },
    /// Something other than a folder is at `path`.
    NotAFolder {
        path: AbsolutePath,
    },
    /// It can't be opened for another reason, e.g. a disk error.
    CantOpen {
        path: AbsolutePath,
    },
    /// Its drive hasn't answered yet, as the service starts, and hasn't been silent long enough to be out of
    /// reach: shown as [`Status::WaitingForDrive`], not as Destination unavailable. A command to a running
    /// drive in its first seconds of silence is refused with it too (its row holds what it last found).
    WaitingForDrive,
}

impl Status {
    /// What a torrent whose destination can't be reached for `reason` shows: Destination unavailable, or
    /// Waiting for drive while its drive hasn't answered yet.
    pub fn away(reason: Unavailable) -> Self {
        match reason {
            Unavailable::WaitingForDrive => Status::WaitingForDrive,
            Unavailable::DriveNotConnected { .. }
            | Unavailable::FolderMissing { .. }
            | Unavailable::NoPermission { .. }
            | Unavailable::NotAFolder { .. }
            | Unavailable::CantOpen { .. } => Status::DestinationUnavailable { reason },
        }
    }
}

impl TorrentInfo {
    /// What clients call it: its name, else its info hash.
    pub fn display_name(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.info_hash)
    }

    /// How long what's left takes at its speed now; `None` without info, with nothing left, or
    /// not downloading.
    pub fn eta(&self) -> Option<Duration> {
        self.content?.eta(self.download_bytes_per_sec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Why a torrent has no details, decided in one place for every client: not in the list, its
    /// fetch failed, or no info yet (fetching, or not watched).
    #[test]
    fn a_snapshot_says_why_a_torrent_has_no_details() {
        let torrent = |id, status| TorrentInfo {
            id,
            info_hash: format!("hash{id}"),
            name: None,
            status,
            content: None,
            uploaded_bytes: 0,
            download_bytes_per_sec: 0,
            upload_bytes_per_sec: 0,
            live_peers: 0,
            original_name: None,
            trackers: Vec::new(),
            location: None,
            actions: Actions::default(),
        };
        let failed = Status::Error { failure: TorrentFailure::FetchFailed { detail: "no peers".into() } };
        let details = Details { id: 1, files: Vec::new(), location: AbsolutePath::new("/d/a").unwrap(), tells_cases: false };
        let snapshot = Snapshot {
            torrents: vec![torrent(1, Status::Paused), torrent(2, Status::FetchingInfo), torrent(3, failed), torrent(4, Status::Paused)],
            details: vec![details.clone()],
            ..Snapshot::default()
        };
        assert_eq!(snapshot.details_of(1), Ok(&details));
        assert_eq!(snapshot.details_of(2), Err(TorrentRefusal::NoInfoYet));
        assert_eq!(snapshot.details_of(3), Err(TorrentRefusal::FetchFailed));
        assert_eq!(snapshot.details_of(4), Err(TorrentRefusal::NoInfoYet), "not watched");
        assert_eq!(snapshot.details_of(5), Err(TorrentRefusal::NotInList));
        assert_eq!(snapshot.torrent(3).map(|t| t.id), Some(3));
        assert_eq!(snapshot.torrent(5), None);
    }

    #[test]
    fn an_unavailable_destination_travels_as_its_case() {
        let status = Status::DestinationUnavailable { reason: Unavailable::DriveNotConnected { name: "MyDisk".into() } };
        let json = serde_json::to_string(&status).unwrap();
        assert_eq!(json, r#"{"destination_unavailable":{"reason":{"kind":"drive_not_connected","name":"MyDisk"}}}"#);
        assert_eq!(serde_json::from_str::<Status>(&json).unwrap(), status);
    }

    /// A Rename's name is one macOS can hold as a file's or a folder's, and isn't one of Phantom's
    /// own: each name refused says why, and one that isn't one never arrives.
    #[test]
    fn a_name_is_one_a_file_can_have() {
        let long = "é".repeat(128);
        for (name, problem) in [
            ("", NameProblem::Empty),
            ("   ", NameProblem::Empty),
            ("a/b", NameProblem::Slash),
            ("Album: Live", NameProblem::Colon),
            (".", NameProblem::Dots),
            ("..", NameProblem::Dots),
            ("a\0b", NameProblem::Nul),
            (long.as_str(), NameProblem::TooLong),
            (".phantom-moving-ab", NameProblem::Phantoms),
            (".phantom", NameProblem::Phantoms),
            (".Phantom", NameProblem::Phantoms),
        ] {
            assert_eq!(FileName::new(name), Err(problem), "{name:?}");
            assert!(serde_json::from_value::<FileName>(serde_json::json!(name)).is_err(), "{name:?} doesn't arrive");
        }
        let longest = "a".repeat(FileName::MAX_BYTES);
        for name in ["Album (2024)", "...and more", ".hidden", " spaced ", longest.as_str(), "日本語.mkv"] {
            assert_eq!(FileName::new(name).map(String::from), Ok(name.to_owned()), "{name:?}");
        }
    }

    /// A placed file's path (#358) is relative, inside the torrent's own folder: each part a name, none
    /// of Phantom's own; one that isn't never arrives.
    #[test]
    fn a_file_path_is_names_inside_the_torrents_folder() {
        for (path, problem) in [
            ("", NameProblem::Empty),
            ("/abs", NameProblem::Empty),
            ("a//b", NameProblem::Empty),
            ("a/", NameProblem::Empty),
            ("a/../b", NameProblem::Dots),
            ("./a", NameProblem::Dots),
            ("a/b:c", NameProblem::Colon),
            ("a\0", NameProblem::Nul),
            (".phantom/a", NameProblem::Phantoms),
            ("a/.Phantom", NameProblem::Phantoms),
            ("a/.phantom-moving-ab", NameProblem::Phantoms),
        ] {
            assert_eq!(FilePath::new(path), Err(problem), "{path:?}");
            assert!(serde_json::from_value::<FilePath>(serde_json::json!(path)).is_err(), "{path:?} doesn't arrive");
        }
        for path in ["e01.mkv", "Season 1/e01.mkv", ".hidden/a b/日本語.mkv", ".phantoms"] {
            let parsed = FilePath::new(path).unwrap();
            assert_eq!(parsed.to_path_buf(), PathBuf::from(path), "{path:?}");
            assert_eq!(serde_json::to_value(&parsed).unwrap(), serde_json::json!(path));
        }
    }
    #[test]
    fn a_relative_path_does_not_deserialize() {
        assert_eq!(serde_json::from_str::<AbsolutePath>(r#""/Users/me""#).unwrap(), AbsolutePath::new("/Users/me").unwrap());
        assert!(serde_json::from_str::<AbsolutePath>(r#""Films""#).is_err());
    }

    /// A map keyed by number arrives (#1328): JSON writes its keys as strings, and a tagged enum
    /// reads its fields only after its tag, from what it kept of them, where a key is a string.
    #[test]
    fn a_map_keyed_by_number_travels() {
        let to = BTreeMap::from([(0, FilePath::new("haha/a.srt").unwrap()), (7, FilePath::new("haha/b.srt").unwrap())]);
        let requests = [
            Request::Torrents { ids: vec![1], command: TorrentCommand::PlaceFiles { to: to.clone(), clash: None } },
            Request::Clashes {
                ids: vec![1],
                to: AbsolutePath::new("/d").unwrap(),
                names: BTreeMap::from([(1, FileName::new("haha").unwrap())]),
            },
        ];
        for request in requests {
            let json = serde_json::to_string(&request).unwrap();
            let arrived = serde_json::from_str::<Request>(&json).unwrap_or_else(|e| panic!("{json} doesn't arrive: {e}"));
            assert_eq!(serde_json::to_string(&arrived).unwrap(), json);
        }
    }

    /// A clash's answer arrives inside each command that carries one (#1332): a choice for the rest,
    /// per-file choices by index, a Rename's name; and Replace with the files it keeps.
    #[test]
    fn a_clash_answer_travels_with_its_choices_per_file() {
        let found = Found { index: 2, path: AbsolutePath::new("/d/t/a").unwrap(), dev: 1, ino: 2, len: 3, secs: 4, nanos: 5 };
        let files =
            BTreeMap::from([(2, Choice::Rename { name: FileName::new("a (2)").unwrap() }), (5, Choice::UseExisting), (7, Choice::Replace)]);
        let answer = Answered { rest: Clash::Rename, files, found: vec![found] };
        let to = AbsolutePath::new("/d").unwrap();
        let commands = [
            TorrentCommand::Move { to: to.clone(), clash: Some(answer.clone()), name: None },
            TorrentCommand::Rename { name: FileName::new("t2").unwrap(), clash: Some(answer.clone()) },
            TorrentCommand::PlaceFiles { to: BTreeMap::from([(2, FilePath::new("x/a").unwrap())]), clash: Some(answer.clone()) },
            TorrentCommand::Replace { keep: BTreeSet::from([1, 3]), asked: Some(vec!["t/a".into()]) },
        ];
        let requests = commands
            .into_iter()
            .map(|command| Request::Torrents { ids: vec![1], command })
            .chain([Request::Moves { to, moves: vec![MoveOf { id: 1, clash: Some(answer.clone()), name: None }] }]);
        for request in requests {
            let json = serde_json::to_string(&request).unwrap();
            let arrived = serde_json::from_str::<Request>(&json).unwrap_or_else(|e| panic!("{json} doesn't arrive: {e}"));
            assert_eq!(serde_json::to_string(&arrived).unwrap(), json);
        }
        assert_eq!(answer.choice(2), Some(Choice::Rename { name: FileName::new("a (2)").unwrap() }));
        assert_eq!(answer.choice(5), Some(Choice::UseExisting));
        assert_eq!(answer.choice(9), None, "the rest's Rename: a numbered name");
    }

    #[test]
    fn a_refusal_travels_as_its_facts() {
        let refused = Response::Refused(Refusal::Torrent { id: 3, why: TorrentRefusal::NoFile { index: 5 } });
        let json = serde_json::to_string(&refused).unwrap();
        assert_eq!(json, r#"{"type":"refused","refusal":"torrent","id":3,"why":{"kind":"no_file","index":5}}"#);
        assert!(matches!(serde_json::from_str(&json).unwrap(), Response::Refused(Refusal::Torrent { id: 3, .. })));
    }

    #[test]
    fn an_error_travels_as_its_case_and_the_text_that_isnt_ours() {
        let failed =
            Response::Error { error: ServiceError::TorrentUrlStatus { url: "http://x/a.torrent".into(), status: 404, phrase: None } };
        let json = serde_json::to_string(&failed).unwrap();
        assert_eq!(json, r#"{"type":"error","error":{"kind":"torrent_url_status","url":"http://x/a.torrent","status":404,"phrase":null}}"#);
        assert!(matches!(
            serde_json::from_str(&json).unwrap(),
            Response::Error { error: ServiceError::TorrentUrlStatus { status: 404, .. } }
        ));
        // What an older service sent: not a case this protocol has, so a clean error, not a guess.
        assert!(serde_json::from_str::<Response>(r#"{"type":"error","message":"bad request: x"}"#).is_err());
    }
}

#[cfg(test)]
mod volume_tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        /// Right at the edge: a disk is short, and a torrent too big, exactly when what's needed is
        /// more than is free, a byte either way.
        #[test]
        fn short_exactly_when_needs_exceed_free(needs in proptest::collection::vec(1..1000u64, 1..5), edge in -1i64..=1, pick in any::<prop::sample::Index>()) {
            let needs: Vec<Needs> = needs.iter().enumerate().map(|(id, &bytes)| Needs { id: id as TorrentId, bytes }).collect();
            let total: u64 = needs.iter().map(|n| n.bytes).sum();
            let volume = |free_bytes| Volume { mount: AbsolutePath::new("/").unwrap(), name: "Disk".into(), free_bytes, needs: needs.clone() };
            let disk = volume(Some(total.saturating_add_signed(edge)));
            prop_assert_eq!(disk.short(), edge < 0);
            let one = needs[pick.index(needs.len())];
            let alone = volume(Some(one.bytes.saturating_add_signed(edge)));
            prop_assert_eq!(alone.too_big(one.id), (edge < 0).then_some(one.bytes));
            // Free space unknown: no warning, whatever's needed.
            prop_assert!(!volume(None).short() && volume(None).too_big(one.id).is_none());
        }
    }
}

#[cfg(test)]
mod speed_limit_tests {
    use proptest::prelude::*;

    use super::*;

    /// A limit as a setting is read at its bounds, and one past either doesn't decode, so the
    /// request that holds it is a bad one.
    #[test]
    fn a_setting_holds_a_limit_up_to_its_bounds() {
        let speed = |n: u64| format!(r#"{{"name":"speed_limit","value":{{"direction":"upload","limit":{n}}}}}"#);
        let ratio = |n: u64| format!(r#"{{"name":"seed_ratio","value":{n}}}"#);
        let time = |n: u64| format!(r#"{{"name":"seed_time","value":{n}}}"#);
        type Case = (fn(u64) -> String, u64, u64);
        let settings: [Case; 3] =
            [(speed, SpeedLimit::MIN, SpeedLimit::MAX), (ratio, 1, Ratio::MAX_HUNDREDTHS), (time, 1, SeedTime::MAX_MINUTES)];
        for (json, min, max) in settings {
            for (n, holds) in [(min - 1, false), (min, true), (max, true), (max + 1, false)] {
                let read = serde_json::from_str::<Setting>(&json(n));
                assert_eq!(read.is_ok(), holds, "{}: {read:?}", json(n));
                if let Ok(setting) = read {
                    assert_eq!(serde_json::to_string(&setting).unwrap(), json(n), "and written as read");
                }
            }
        }
    }

    proptest! {
        /// A number is a limit exactly from MIN to MAX, and goes over the wire as it is; any other
        /// is refused, why, and doesn't decode.
        #[test]
        fn a_limit_is_a_number_from_min_to_max(bytes in prop_oneof![0..SpeedLimit::MIN, SpeedLimit::MIN..=SpeedLimit::MAX, SpeedLimit::MAX + 1..=u64::MAX]) {
            let expected = match bytes {
                ..SpeedLimit::MIN => Err(LimitProblem::TooLow),
                SpeedLimit::MIN..=SpeedLimit::MAX => Ok(bytes),
                _ => Err(LimitProblem::TooHigh),
            };
            prop_assert_eq!(SpeedLimit::new(bytes).map(u64::from), expected);
            let decoded = serde_json::from_value::<SpeedLimit>(bytes.into());
            prop_assert_eq!(decoded.ok().map(u64::from), expected.ok());
        }
    }
}
