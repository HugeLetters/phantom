//! What a client can ask of a torrent, and the answers to the clashes it meets.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::*;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
