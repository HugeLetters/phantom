//! A torrent and its files as clients see them.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::*;

/// Given by the service when a torrent is added, before its info arrives, and kept for as long
/// as the torrent is in the list, across restarts of the service.
pub type TorrentId = u64;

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
    /// Where it is on disk: the file itself for a torrent that is a file, the torrent's folder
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

/// A torrent's files and where they are, in a [`Snapshot`] for a torrent watched.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Details {
    pub id: TorrentId,
    /// The torrent is a file, straight in its destination, as its info says; otherwise a folder, however
    /// many files it holds: one too (#1426).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_file: bool,
    pub files: Vec<File>,
    /// Where the torrent is on disk: the file itself for a torrent that is a file, the torrent's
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

/// `had` of `size`, 0.0 to 1.0: 1.0 of nothing, and of all of it alone, however little is missing.
fn fraction(had: u64, size: u64) -> f32 {
    if had >= size { 1.0 } else { ((had as f64 / size as f64) as f32).min(1.0 - f32::EPSILON) }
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
    /// It's on a network drive, which Phantom can't use on Windows yet: an edit there may show too late to be kept.
    NetworkDrive {
        path: AbsolutePath,
    },
    /// It's on a drive that isn't NTFS, which Phantom can't use on Windows: its files can't be told apart for good.
    /// `path` is that drive's root.
    UnsupportedDrive {
        path: AbsolutePath,
        file_system: String,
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
            | Unavailable::CantOpen { .. }
            | Unavailable::NetworkDrive { .. }
            | Unavailable::UnsupportedDrive { .. } => Status::DestinationUnavailable { reason },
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

    #[test]
    fn an_unavailable_destination_travels_as_its_case() {
        let status = Status::DestinationUnavailable { reason: Unavailable::DriveNotConnected { name: "MyDisk".into() } };
        let json = serde_json::to_string(&status).unwrap();
        assert_eq!(json, r#"{"destination_unavailable":{"reason":{"kind":"drive_not_connected","name":"MyDisk"}}}"#);
        assert_eq!(serde_json::from_str::<Status>(&json).unwrap(), status);
    }
}
