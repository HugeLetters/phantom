//! Windows. What the engine does with files is real: which file one is, opening, reading and writing it (`fs`), renames
//! and flushed folders (`moves`), drives and what they hold (`volume`). The rest, below, stands in for what
//! `unix.rs`, `macos.rs` or `linux.rs` do, and fails as unsupported: the service doesn't run there yet
//! (docs/platform-parity.md, "Windows gaps").

use std::convert::Infallible;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::Result;
use proto::KeptWhy;

use super::{Hold, Interface};

pub mod fs;
mod moves;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
mod volume;

pub use moves::*;
#[cfg(test)]
pub use testing::*;
pub use volume::*;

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

pub const FOLDED_EVENTS: bool = false;

pub const LOCAL_NETWORK_PRIVACY: bool = false;

pub fn trash(_path: &Path) -> Result<Option<PathBuf>, KeptWhy> {
    Err(KeptWhy::Failed { detail: unsupported("the Recycle Bin").to_string() })
}

pub fn untrashed(_in_trash: &Path) {}

/// `name` as it is: NTFS tells Unicode's forms apart.
pub(super) fn composed(name: &str) -> String {
    name.to_owned()
}

pub fn make_private(_folder: &Path) -> io::Result<()> {
    Err(unsupported("a folder only this user may reach"))
}

/// Fills `bits` from the system's random source.
pub fn random(bits: &mut [u8]) -> io::Result<()> {
    use windows_sys::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    // SAFETY: no algorithm of its own, as the flag asks, and a buffer as long as told.
    let status = unsafe { BCryptGenRandom(std::ptr::null_mut(), bits.as_mut_ptr(), bits.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if status < 0 { Err(io::Error::other(format!("no random bits: status {status:#x}"))) } else { Ok(()) }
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
