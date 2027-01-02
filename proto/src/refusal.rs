//! Why something asked was refused or failed: facts, which clients word.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::*;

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

/// Why a request failed: refused, or failed otherwise ([`Response::Refused`], [`Response::Error`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "fault", rename_all = "snake_case")]
pub enum Fault {
    Refused { refusal: Refusal },
    Error { error: ServiceError },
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
    /// was added into, so it starts with the torrent's own folder; that of a torrent that is a file is its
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
    /// A torrent that is a file has no folder: its file's name is the torrent's, which Rename gives.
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
    /// What Replace would send to the Recycle Bin is larger than that may hold ([`KeptWhy::OverLimit`]): none of it went.
    OverLimit,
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
    /// Windows: with what was to go along, it's larger than its drive's Recycle Bin may hold, so Windows would erase some.
    OverLimit,
    /// Moving it failed otherwise, e.g. it's locked; `detail` is the system's text.
    Failed { detail: String },
    /// Phantom stopped (or crashed) before it was moved.
    Interrupted,
}

#[cfg(test)]
mod tests {
    use super::*;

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
