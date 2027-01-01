//! A torrent's files, opened before librqbit is given it (#1407). librqbit makes a torrent's storage with its
//! whole session locked, so an open that hangs there, on a drive that's dying, would hold up every torrent.
//! [`FoundFiles`] opens them first, on their drive's own thread ([`drives`]), a [`SLICE`] at a time, so what else
//! asks that drive is answered between; the storage then takes them over ([`Factory::for_add`]) and asks no
//! disk.
//!
//! It changes nothing on disk: each file is opened to read only, and closed again at once
//! ([`Opened::Closed`]). Each is looked at before it's opened, so one edited after that differs from what its
//! note comes to keep (rule 10). On a network drive, one that may be written into next is asked about anew right before
//! (`look::ask`, #1897): if that fails, its destination can't be reached. What it was then is also what a torrent added back with its saved pieces is compared by
//! (`actor/recheck.rs`): no other question is asked for that.
//!
//! [`Factory::for_add`]: super::files::Factory::for_add

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use lifecycle::disk::Stamp;
use proto::{AbsolutePath, Unavailable};
use tokio::sync::oneshot;

use super::drives;
use super::files::{self, Folder, InitIn};
use super::look::{self, At};
use super::notes::{self, Identity};
use super::slots::{Opened, Slots};

/// How long files are opened before the drive's thread is given up to whatever else waits for it. A file being
/// opened is let finish.
pub const SLICE: Duration = Duration::from_millis(500);

/// How far a slice got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slice {
    /// Every file is found, or the destination can't be reached.
    Done,
    /// Files are left for another.
    More,
    /// Another folder is at the destination than the one the slices before found files in: begin again.
    Again,
}

/// A torrent's files as found at their paths.
pub struct FoundFiles {
    slots: Arc<Slots>,
    init_in: InitIn,
    destination: AbsolutePath,
    /// Each file's path, by index; none for padding, which is never opened.
    paths: Vec<Option<PathBuf>>,
    /// Those that may be written into once they're added: their drive is asked anew of each ([`look::ask`]).
    anew: BTreeSet<usize>,
    files: Vec<(Option<PathBuf>, Opened)>,
    /// Each file there, as it was just before it was opened.
    at: BTreeMap<usize, (Stamp, Identity)>,
    /// The folder at the destination as the first slice began.
    folder: Option<Folder>,
    /// Why the destination can't be reached, or went as they were opened: the storage touches nothing.
    away: Option<Unavailable>,
}

impl FoundFiles {
    pub(super) fn new(
        slots: Arc<Slots>,
        init_in: InitIn,
        destination: AbsolutePath,
        paths: Vec<Option<PathBuf>>,
        anew: BTreeSet<usize>,
    ) -> Self {
        Self { slots, init_in, destination, paths, anew, files: Vec::new(), at: BTreeMap::new(), folder: None, away: None }
    }

    /// Whether its files are looked for at `paths`, padding's aside.
    pub fn is_at(&self, paths: &[PathBuf]) -> bool {
        self.paths.len() == paths.len() && self.paths.iter().zip(paths).all(|(own, path)| own.as_ref().is_none_or(|own| own == path))
    }

    /// The file at the path of file `index` just before it was opened, if there was one.
    pub fn at(&self, index: usize) -> Option<(Stamp, Identity)> {
        self.at.get(&index).copied()
    }

    /// Each file as it was just before it was opened.
    pub fn before(&self) -> notes::Before {
        self.at.iter().map(|(&i, (stamp, _))| (i, *stamp)).collect()
    }

    /// The files, for the storage; none if the destination couldn't be reached.
    pub(super) fn files(self) -> Option<Vec<(Option<PathBuf>, Opened)>> {
        self.away.is_none().then_some(self.files)
    }

    /// Opens files for `slice`, one at least. On the drive's thread.
    pub fn go_on(&mut self, slice: Duration) -> Result<Slice> {
        let until = Instant::now() + slice;
        if let Some(reason) = files::reachable(&self.destination) {
            return Ok(self.gone(reason));
        }
        let now = files::folder(&self.destination);
        if self.folder.is_some() && self.folder != now {
            return Ok(Slice::Again);
        }
        self.folder = now;
        let (init_in, destination) = (self.init_in.clone(), self.destination.clone());
        let mut done = false;
        let there = init_in(&destination, &mut || {
            done = self.open_until(until)?;
            Ok(())
        })?;
        if !there {
            let path = self.destination.clone();
            return Ok(self.gone(files::reachable(&path).unwrap_or(Unavailable::CantOpen { path })));
        }
        if !done {
            return Ok(Slice::More);
        }
        Ok(Slice::Done)
    }

    /// Whether a slice opened some.
    pub fn begun(&self) -> bool {
        !self.files.is_empty()
    }

    /// Why its destination couldn't be reached, if it couldn't.
    pub fn away(&self) -> Option<Unavailable> {
        self.away.clone()
    }

    fn gone(&mut self, reason: Unavailable) -> Slice {
        self.away = Some(reason);
        Slice::Done
    }

    /// Whether every file is opened.
    fn open_until(&mut self, until: Instant) -> Result<bool> {
        while let Some(path) = self.paths.get(self.files.len()) {
            let index = self.files.len();
            let opened = match path {
                None => Opened::Closed(None),
                Some(path) => {
                    if self.anew.contains(&index)
                        && let Err(e) = look::ask(path)
                    {
                        self.away = Some(files::cant_open(&e, path));
                        return Ok(true);
                    }
                    if let Some(there) = At::of(path).ok().and_then(|at| at.file) {
                        self.at.insert(index, there);
                    }
                    super::storage::open_closed(&self.slots, path)?
                }
            };
            self.files.push((path.clone(), opened));
            if self.files.len() < self.paths.len() && Instant::now() >= until {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// `begin`'s files, all of them, for a torrent's first add, off the actor: however long the drive takes, with no
/// thread of the runtime's waiting meanwhile, so the add can be stopped. A drive already silent isn't waited for:
/// the torrent is added with its files out of reach.
pub async fn all(begin: impl Fn() -> FoundFiles) -> Result<FoundFiles> {
    let mut found = begin();
    if let Some(reason) = files::unavailable(&found.destination) {
        found.gone(reason);
        return Ok(found);
    }
    loop {
        let (answer, answered) = oneshot::channel();
        drives::tell_behind(&found.destination.clone(), move || {
            let went = found.go_on(SLICE);
            let _ = answer.send((found, went));
        });
        let (so_far, went) = answered.await.context("opening its files stopped")?;
        found = match went? {
            Slice::Done => return Ok(so_far),
            Slice::More => so_far,
            Slice::Again => begin(),
        };
    }
}
