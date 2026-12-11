//! The files in use (#1157, 3b): a torrent's file as its storage has it ([`File`]), which knows which file
//! it is. Whoever reads or writes one asks it for a handle ([`File::open`]), and gets that very file or
//! why not; nothing else holds one open.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::notes::Identity;
use crate::platform::fs;

/// A torrent's file, as it was found at its path or made there.
pub(super) struct File {
    path: PathBuf,
    is: Identity,
    handle: Arc<std::fs::File>,
}

impl File {
    /// The file at `path`, open as `handle`. One that's to be written has its first byte by now
    /// ([`super::storage::lasting`]).
    pub fn new(path: &Path, handle: impl Into<Arc<std::fs::File>>) -> io::Result<Arc<Self>> {
        let handle = handle.into();
        let is = Identity::of(&fs::opened(&handle)?);
        Ok(Arc::new(Self { path: path.to_owned(), is, handle }))
    }

    /// That very file, whatever is at its path now.
    pub fn open(&self) -> io::Result<Arc<std::fs::File>> {
        Ok(self.handle.clone())
    }

    /// Which file it is. Asks no disk.
    pub fn is(&self) -> Identity {
        self.is
    }

    /// Whether it's what's at its path now: the same file, not a link to it.
    pub fn is_at_its_path(&self) -> bool {
        let there = fs::symlink_metadata(&self.path).ok().filter(fs::Metadata::is_file);
        there.map(|m| Identity::of(&m)).is_some_and(|at| at.dev == self.is.dev && at.is(&self.is))
    }
}
