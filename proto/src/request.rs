//! What a client asks, and what the service answers.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::*;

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
    /// be reached. `paused`, or with [`Settings::start_new_torrents`] off, it waits for a Resume, nothing
    /// of it on disk till then.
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
    /// own with ` (2)`, ` (3)`… added (before the extension, for a torrent that is a file), the first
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

/// A folder on disk inside a torrent's own folder ([`Request::Folders`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FolderOnDisk {
    pub path: FilePath,
    /// How many files and folders are directly in it, but those whose names start with `.`, as Finder shows it.
    pub items: usize,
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

/// The answer to an add.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Added {
    pub id: TorrentId,
    pub name: Option<String>,
    /// A torrent with the same info hash was already in the list, and `id` is that torrent's.
    pub already_existed: bool,
}
