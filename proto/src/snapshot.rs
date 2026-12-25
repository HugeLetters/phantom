//! What the service pushes to a subscriber, and what comes with it.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::*;

/// A subscription's snapshots of the engine's changes come at most one per this, so a busy engine
/// doesn't flood a client; a change of the settings and a new subscription come at once.
pub const SNAPSHOTS_EVERY: Duration = Duration::from_millis(100);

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
    #[serde(deserialize_with = "Option::deserialize")]
    pub hard_to_reach: Option<HardToReach>,
    /// The files saved under other names since the service's engine started, their drive having no room for
    /// those they have, oldest first.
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Each is always sent, `null` included: `Option` alone would take an absent one.
    #[test]
    fn a_snapshot_without_a_field_it_always_has_does_not_arrive() {
        let sent = serde_json::to_value(Snapshot::default()).unwrap();
        for field in ["hard_to_reach", "saved_as"] {
            let mut cut = sent.clone();
            cut.as_object_mut().unwrap().remove(field).unwrap();
            assert!(serde_json::from_value::<Snapshot>(cut).is_err(), "{field}");
        }
    }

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
        let details =
            Details { id: 1, is_file: false, files: Vec::new(), location: AbsolutePath::new("/d/a").unwrap(), tells_cases: false };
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
