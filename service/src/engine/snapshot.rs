//! What clients see of the torrents at one moment: the list, and the details of the torrents
//! watched. The actor builds one after every event it handles and publishes it on a `watch`
//! channel when it changed, numbered ([`Published`]); each subscriber gets the latest
//! ([`Published::for_client`]), so everything a client gets comes from one moment.

use std::collections::BTreeMap;

use proto::{Details, TorrentId, TorrentInfo};

/// The latest snapshot, and how many changes there were before it.
#[derive(Debug, Clone, Default)]
pub struct Published {
    /// This run of the engine's: the time it started, in nanoseconds, so a later run's is larger.
    pub(super) epoch: u64,
    pub(super) version: u64,
    pub(super) snapshot: Snapshot,
}

impl Published {
    /// What a subscriber watching `watching` gets, with the settings `reset` at start and where
    /// the records were `set_aside`, if they were, and the torrents whose records were `unreadable`.
    pub fn for_client(
        &self,
        watching: &[TorrentId],
        reset: &[String],
        set_aside: Option<&std::path::Path>,
        unreadable: &[Option<String>],
    ) -> proto::Snapshot {
        let Snapshot { torrents, details, volumes, undo, left, default_unavailable, hard_to_reach, saved_as } = &self.snapshot;
        proto::Snapshot {
            epoch: self.epoch,
            version: self.version,
            watching: watching.to_vec(),
            torrents: torrents.clone(),
            details: watching.iter().filter_map(|id| details.get(id).cloned()).collect(),
            reset: reset.to_vec(),
            records_set_aside: set_aside.map(Into::into),
            records_unreadable: unreadable.to_vec(),
            volumes: volumes.clone(),
            undo: undo.clone(),
            left: left.clone(),
            default_destination_unavailable: default_unavailable.clone(),
            hard_to_reach: *hard_to_reach,
            saved_as: saved_as.clone(),
            // The service's own, which it adds.
            settings: None,
        }
    }

    /// Whether torrent `id` is in the list.
    pub fn lists(&self, id: TorrentId) -> bool {
        self.snapshot.torrents.iter().any(|t| t.id == id)
    }

    /// Whether some torrent is Downloading, Fetching info or Checking: the work that keeps the
    /// computer awake (#122). Seeding, Paused, Done, Deleting and the rest aren't.
    pub fn downloading(&self) -> bool {
        use proto::Status::{Checking, Downloading, FetchingInfo};
        self.snapshot.torrents.iter().any(|t| matches!(t.status, Downloading | FetchingInfo | Checking))
    }
}

#[cfg(test)]
use super::Failure;
#[cfg(test)]
use lifecycle::Refusal;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Snapshot {
    /// Every torrent, including those fetching info, by id.
    pub torrents: Vec<TorrentInfo>,
    /// The details of the watched torrents that have info.
    pub details: BTreeMap<TorrentId, Details>,
    /// The disks torrents still need space on ([`super::space`]).
    pub volumes: Vec<proto::Volume>,
    /// The undo stack, oldest first.
    pub undo: Vec<proto::Undoable>,
    /// Why the entries that left it did (#200).
    pub left: Vec<proto::Left>,
    /// The files saved under other names in this run.
    pub saved_as: Vec<proto::SavedAs>,
    /// Why the default destination can't be reached, if it can't ([`super::default_folder`]).
    pub default_unavailable: Option<proto::Unavailable>,
    /// Why peers on the internet likely can't connect ([`super::reach`]).
    pub hard_to_reach: Option<proto::HardToReach>,
}

impl Snapshot {
    /// Torrent `id`'s details, or why there are none, as a client's snapshot says ([`proto::Snapshot::details_of`]).
    #[cfg(test)]
    pub fn details(&self, id: TorrentId) -> Result<Details, Failure> {
        let torrent = self.torrents.iter().find(|t| t.id == id);
        self.details.get(&id).cloned().ok_or_else(|| Failure::torrent(id, Refusal::without_details(torrent)))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use proto::{AbsolutePath, Status, TorrentInfo, Unavailable};

    use super::*;

    fn status() -> impl Strategy<Value = Status> {
        let reason = Unavailable::FolderMissing { path: AbsolutePath::new("/x").unwrap() };
        proptest::sample::select(vec![
            Status::FetchingInfo,
            Status::Checking,
            Status::Downloading,
            Status::Seeding,
            Status::Paused,
            Status::Done { reached: None },
            Status::Done { reached: Some(proto::Reached::Ratio(proto::Ratio::new(200).unwrap())) },
            Status::MissingFiles,
            Status::DestinationUnavailable { reason },
            Status::Moving { done: 0, total: 0, reached: None },
            Status::Error { failure: proto::TorrentFailure::Librqbit { detail: "x".into() } },
        ])
    }

    fn torrent(id: u64, status: Status) -> TorrentInfo {
        TorrentInfo {
            id,
            info_hash: format!("{id:040x}"),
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
            actions: Default::default(),
        }
    }

    proptest! {
        /// What prevents sleep (#122): something is downloading exactly when some torrent's status
        /// is Downloading, Fetching info or Checking. Seeding, Paused, Done, Deleting and the rest aren't.
        #[test]
        fn downloading_exactly_when_some_torrent_is_downloading_fetching_or_checking(statuses in proptest::collection::vec(status(), 0..8)) {
            prop_assert_eq!(downloading(&statuses), statuses.iter().any(|s| matches!(s, Status::Downloading | Status::FetchingInfo | Status::Checking)));
        }
    }

    /// Each status alone, so a status added to or dropped from the set can't slip past the sampling.
    #[test]
    fn every_status_alone() {
        proptest!(|(status in status())| {
            let counts = matches!(status, Status::Downloading | Status::FetchingInfo | Status::Checking);
            prop_assert_eq!(downloading(&[status]), counts);
        });
    }

    fn downloading(statuses: &[Status]) -> bool {
        let torrents = statuses.iter().cloned().enumerate().map(|(id, s)| torrent(id as u64, s)).collect();
        Published { snapshot: Snapshot { torrents, ..Snapshot::default() }, ..Published::default() }.downloading()
    }
}
