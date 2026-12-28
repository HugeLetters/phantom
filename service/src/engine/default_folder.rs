//! The default destination, watched like a torrent's destination is (#209): whether it can be
//! reached now (a drive that isn't connected, a folder that's gone, no permission), probed off
//! the actor as every probe is ([`super::probes`]), and one that takes longer than [`super::space::STALLED_AFTER`]
//! is reported unreachable (`CantOpen`) until it answers. Every
//! snapshot then says why it can't be reached, so clients show it as it changes: Settings' row,
//! and `phantom settings`.
//!
//! The service tells the engine which folder it is ([`super::Engine::set_default_destination`]):
//! at start, and whenever the setting changes.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use proto::{AbsolutePath, Unavailable};
use tokio::sync::watch;

use super::probes::Probed;

/// How a folder is probed: [`probe`], or in tests one that stalls.
pub type Probe = Arc<dyn Fn(&AbsolutePath) -> Option<Unavailable> + Send + Sync>;

/// Why the folder can't be reached, if it can't: it only reads, never creates anything.
pub fn probe() -> Probe {
    Arc::new(super::files::unavailable)
}

/// What a probe of `folder` found, for the actor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub folder: AbsolutePath,
    pub unavailable: Option<Unavailable>,
}

/// The folder to probe, as [`super::probes::watch`] takes it: none, or the one.
pub type Folder = BTreeMap<AbsolutePath, ()>;

/// Probes the folder every `every`, and at once when it changes ([`super::probes::watch`]), and
/// tells `report` what it found, as it changes; while a probe is stuck, that the folder can't be opened.
pub fn watch(probe: Probe, folder: watch::Receiver<Folder>, every: Duration, report: impl Fn(Report) -> bool + Send + Sync + 'static) {
    let probe: super::probes::Probe<AbsolutePath, (), Option<Unavailable>> = Arc::new(move |folder, _| probe(folder));
    super::probes::watch(probe, folder, every, move |folder, found| {
        let unavailable = match found {
            Probed::Read(unavailable) => unavailable,
            Probed::Stalled => Some(Unavailable::CantOpen { path: folder.clone() }),
        };
        report(Report { folder, unavailable })
    });
}
