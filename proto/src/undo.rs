//! The undo stack: its entries, and what became of them.

use serde::{Deserialize, Serialize};

use crate::*;

/// How many actions the undo stack holds: the oldest goes past it.
pub const UNDO_DEPTH: usize = 20;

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
    /// So is Phantom's own new file, which would make room, but those are larger than the Recycle Bin may hold
    /// ([`KeptWhy::OverLimit`](crate::KeptWhy::OverLimit)): it stays in the Trash.
    OverLimit,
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
