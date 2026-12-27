//! The details pane of the one selected torrent: which torrent it shows ([`machine`]), what the
//! service was told to watch for it, and the shown torrent's details, from the same snapshot as
//! the list, so everything in it is of one moment (#111).

pub mod machine;

use proto::{Details, Status, TorrentId, TorrentInfo};
use rune_kit::TableState;

pub struct DetailsPane {
    pub state: machine::State,
    /// The shown torrent's details, from the latest snapshot, sorted as the files' table is.
    pub details: Option<Details>,
    /// Those it showed last and their torrent's status, for its way out ([`Self::drawn`]).
    pub left: Option<(Details, Status)>,
    /// What the service was last told to send the details of, for the pane.
    pub watching: Vec<TorrentId>,
    /// The torrents another part of the app needs the details of meanwhile: those Resume's dialog asks about.
    pub also: Vec<TorrentId>,
    /// Rows are keyed by file index.
    pub files: TableState,
}

impl DetailsPane {
    /// The details drawn: the shown torrent's, or those it leaves with. Its rows read them as they're laid out.
    pub fn drawn(&self) -> Option<&Details> {
        self.details.as_ref().or(self.left.as_ref().map(|(details, _)| details))
    }

    /// It shows none any more: the last ones of `torrents` are kept to leave with.
    pub fn leave(&mut self, torrents: &[TorrentInfo]) {
        if let Some(details) = self.details.take() {
            let status = torrents.iter().find(|t| t.id == details.id).map_or(Status::Unchecked, |t| t.status.clone());
            self.left = Some((details, status));
        }
    }

    pub fn new() -> Self {
        Self {
            state: machine::State::Empty,
            details: None,
            left: None,
            watching: Vec::new(),
            also: Vec::new(),
            files: TableState::new().key("files").multi_select(true),
        }
    }

    /// Every torrent the service is to send the details of: what each snapshot is built for.
    pub fn watched(&self) -> Vec<TorrentId> {
        let also = self.also.iter().filter(|id| !self.watching.contains(id));
        self.watching.iter().chain(also).copied().collect()
    }
}

impl Default for DetailsPane {
    fn default() -> Self {
        Self::new()
    }
}
