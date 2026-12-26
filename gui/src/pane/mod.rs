//! The details pane of the one selected torrent: which torrent it shows ([`machine`]), what the
//! service was told to watch for it, and the shown torrent's details, from the same snapshot as
//! the list, so everything in it is of one moment (#111).

pub mod machine;

use proto::{Details, TorrentId};
use rune_kit::TableState;

pub struct DetailsPane {
    pub state: machine::State,
    /// The shown torrent's details, from the latest snapshot, sorted as the files' table is.
    pub details: Option<Details>,
    /// SKETCH: those it showed last, for its way out.
    pub left: Option<Details>,
    /// What the service was last told to send the details of, for the pane.
    pub watching: Vec<TorrentId>,
    /// The torrents another part of the app needs the details of meanwhile: those Resume's dialog asks about.
    pub also: Vec<TorrentId>,
    /// Rows are keyed by file index.
    pub files: TableState,
}

impl DetailsPane {
    /// SKETCH: the details drawn: the shown torrent's, or on its way out the last ones.
    pub fn drawn(&self) -> Option<&Details> {
        self.details.as_ref().or(self.left.as_ref())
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
