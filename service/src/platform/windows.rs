//! Windows: nothing works yet. Each stands in for what `unix.rs`, `macos.rs` or `linux.rs` do, so
//! the service type-checks there, and fails as unsupported (docs/platform-parity.md, "Windows gaps").

use std::convert::Infallible;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::Result;
use proto::KeptWhy;

use super::{Drive, Figures, Hold, Interface};

fn unsupported(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, format!("unsupported on Windows: {what}"))
}

/// None can be had.
pub struct Assertion(Infallible);

pub const HOLDS: &[Hold] = &[Hold::Sleep];

pub fn prevent_idle_sleep(_name: &str, _hold: Hold) -> Result<Assertion> {
    Err(unsupported("keeping awake").into())
}

pub fn release(assertion: Assertion) -> Result<()> {
    match assertion.0 {}
}

pub(super) fn figures(_folder: &Path, _fresh: super::Fresh) -> Option<Figures> {
    None
}

/// No drive is told from another.
pub fn drive_at(_path: &Path) -> Option<PathBuf> {
    None
}

pub fn drive(_path: &Path) -> Option<Drive> {
    None
}

/// Told of none.
pub(super) struct MountEvents(Infallible);

impl MountEvents {
    pub(super) fn new() -> io::Result<Self> {
        Err(unsupported("word of mounts"))
    }

    pub(super) fn wait(&mut self) -> io::Result<()> {
        match self.0 {}
    }
}

pub fn fs_kind(_path: &Path) -> Option<String> {
    None
}

pub fn tick(_path: &Path) -> std::time::Duration {
    std::time::Duration::from_secs(2)
}

pub const FOLDED_EVENTS: bool = false;

pub const LOCAL_NETWORK_PRIVACY: bool = false;

pub fn trash(_path: &Path) -> Result<Option<PathBuf>, KeptWhy> {
    Err(KeptWhy::Failed { detail: unsupported("the Recycle Bin").to_string() })
}

pub fn untrashed(_in_trash: &Path) {}

/// The tests' drive with no exclusive rename (`unix.rs`): every rename is one here.
#[cfg(test)]
pub static NO_EXCLUSIVE_RENAME: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn rename_excl(_from: &Path, _to: &Path) -> io::Result<()> {
    Err(unsupported("a rename that never replaces"))
}

pub fn put(_from: &Path, _to: &Path) -> io::Result<()> {
    Err(unsupported("a move that never replaces"))
}

pub fn sync_dir(_dir: &Path) -> io::Result<()> {
    Err(unsupported("flushing a folder"))
}

pub(super) fn cases(_folder: &Path) -> Option<bool> {
    None
}

pub(super) fn largest_file(_folder: &Path) -> Option<u64> {
    None
}

pub(super) fn windows_names(_folder: &Path) -> bool {
    true
}

pub fn takes_length(_path: &Path) -> bool {
    true
}

pub(super) fn composed(name: &str) -> String {
    name.to_owned()
}

pub fn make_private(_folder: &Path) -> io::Result<()> {
    Err(unsupported("a folder only this user may reach"))
}

pub fn rotate_stderr(_log: &Path, _cap: u64) -> io::Result<bool> {
    Err(unsupported("rotating the log"))
}

pub fn interfaces() -> Vec<Interface> {
    Vec::new()
}

/// What the limit was and is, as on Unix (`nofile::Raised`).
pub struct Raised {
    pub was: u64,
    pub now: u64,
}

pub fn raise_open_files() -> io::Result<Raised> {
    Err(unsupported("the open files limit"))
}

pub fn socket_path_fits(_path: &Path) -> io::Result<()> {
    Err(unsupported("the service's socket"))
}

/// How many files the service may hold open: the C runtime's default.
pub fn open_files_limit() -> u64 {
    512
}

pub fn exit_now(code: i32) -> ! {
    std::process::exit(code)
}

pub struct Quit(Infallible);

impl Quit {
    pub fn watch() -> io::Result<Self> {
        Err(unsupported("being asked to quit"))
    }

    pub async fn asked(&mut self) -> &'static str {
        match self.0 {}
    }
}

/// The service's socket: none can be bound.
pub mod socket {
    use std::convert::Infallible;
    use std::io;
    use std::path::Path;
    use std::pin::Pin;
    use std::task::{Context, Poll};

    use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

    pub struct Listener(Infallible);
    pub struct Stream(Infallible);
    pub struct ReadHalf(Infallible);
    pub struct WriteHalf(Infallible);

    impl Listener {
        pub fn bind(_path: impl AsRef<Path>) -> io::Result<Self> {
            Err(super::unsupported("the service's socket"))
        }

        pub async fn accept(&self) -> io::Result<(Stream, ())> {
            match self.0 {}
        }
    }

    impl Stream {
        pub fn into_split(self) -> (ReadHalf, WriteHalf) {
            match self.0 {}
        }
    }

    impl AsyncRead for ReadHalf {
        fn poll_read(self: Pin<&mut Self>, _: &mut Context<'_>, _: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
            match self.0 {}
        }
    }

    impl AsyncWrite for WriteHalf {
        fn poll_write(self: Pin<&mut Self>, _: &mut Context<'_>, _: &[u8]) -> Poll<io::Result<usize>> {
            match self.0 {}
        }

        fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            match self.0 {}
        }

        fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            match self.0 {}
        }
    }
}

/// `fs.rs`: nothing can be told of a file, nor any read or written at an offset.
pub mod fs {
    use std::convert::Infallible;
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::path::Path;

    use super::unsupported;

    pub use super::super::Why;

    /// What's known of a file. The real one holds what `GetFileInformationByHandle` says beside
    /// std's, which doesn't say which file it is.
    pub struct Metadata(Infallible);

    impl std::ops::Deref for Metadata {
        type Target = std::fs::Metadata;

        fn deref(&self) -> &std::fs::Metadata {
            match self.0 {}
        }
    }

    pub fn metadata(_path: impl AsRef<Path>) -> io::Result<Metadata> {
        Err(unsupported("which file is at a path"))
    }

    pub fn symlink_metadata(_path: impl AsRef<Path>) -> io::Result<Metadata> {
        Err(unsupported("which file is at a path"))
    }

    pub fn opened(_file: &File) -> io::Result<Metadata> {
        Err(unsupported("which file is open"))
    }

    /// The same as std's for Unix, of what the engine uses.
    pub trait MetadataExt {
        fn dev(&self) -> u64;
        fn ino(&self) -> u64;
        fn nlink(&self) -> u64;
        fn blocks(&self) -> u64;
        fn mtime(&self) -> i64;
        fn mtime_nsec(&self) -> i64;
    }

    impl MetadataExt for Metadata {
        fn dev(&self) -> u64 {
            match self.0 {}
        }

        fn ino(&self) -> u64 {
            match self.0 {}
        }

        fn nlink(&self) -> u64 {
            match self.0 {}
        }

        fn blocks(&self) -> u64 {
            match self.0 {}
        }

        fn mtime(&self) -> i64 {
            match self.0 {}
        }

        fn mtime_nsec(&self) -> i64 {
            match self.0 {}
        }
    }

    /// The same as std's for Unix, of what the engine uses. std's for Windows (`seek_read`,
    /// `seek_write`) move the file's cursor.
    pub trait FileExt {
        fn read_at(&self, _buf: &mut [u8], _offset: u64) -> io::Result<usize> {
            Err(unsupported("reading at an offset"))
        }

        fn read_exact_at(&self, _buf: &mut [u8], _offset: u64) -> io::Result<()> {
            Err(unsupported("reading at an offset"))
        }

        fn write_all_at(&self, _buf: &[u8], _offset: u64) -> io::Result<()> {
            Err(unsupported("writing at an offset"))
        }
    }

    impl FileExt for File {}

    pub trait OpenOptionsExt {
        fn open_no_follow(&mut self, _path: &Path) -> io::Result<File> {
            Err(unsupported("opening a file that isn't a link"))
        }
    }

    impl OpenOptionsExt for OpenOptions {}

    pub fn open_again(_path: &Path, _writes: bool) -> io::Result<File> {
        Err(unsupported("opening a file again"))
    }

    /// Of the kinds std tells; a link's isn't one yet.
    pub fn why(e: &io::Error) -> Option<Why> {
        match e.kind() {
            io::ErrorKind::AlreadyExists => Some(Why::Taken),
            io::ErrorKind::StorageFull => Some(Why::Full),
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => Some(Why::Denied),
            io::ErrorKind::CrossesDevices => Some(Why::OtherDrive),
            io::ErrorKind::Unsupported => Some(Why::CantDo),
            _ => None,
        }
    }
}
