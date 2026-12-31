//! Windows. What the engine does with files is real: which file one is, opening, reading and writing it (`fs`), renames
//! and flushed folders (`moves`), drives and what they hold (`volume`). So are the log's cap (`log`), being asked to quit
//! (`quit`), keeping awake (`power`) and the private data folder. The rest, below, stands in for what
//! `unix.rs`, `macos.rs` or `linux.rs` do, and fails as unsupported: the service doesn't run there yet
//! (docs/platform-parity.md, "Windows gaps").

use std::convert::Infallible;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::Result;
use proto::KeptWhy;
use proto::platform::own::Descriptor;
use windows_sys::Win32::Security::Authorization::{SE_FILE_OBJECT, SetNamedSecurityInfoW};
use windows_sys::Win32::Security::{DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

use super::Interface;

pub mod fs;
mod log;
mod moves;
mod power;
mod quit;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
mod volume;

pub use log::rotate_stderr;
pub use moves::*;
pub use power::*;
pub use quit::Quit;
#[cfg(test)]
pub use testing::*;
pub use volume::*;

fn unsupported(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, format!("unsupported on Windows: {what}"))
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

/// Lets no other user into `folder`, nor at what's in it already: here each file has its own say, which the folder's doesn't
/// overrule. A drive that keeps no such thing (FAT) fails it.
pub fn make_private(folder: &Path) -> io::Result<()> {
    let (path, mine) = (wide(folder)?, Descriptor::private_folder()?);
    let none = std::ptr::null_mut();
    let what = DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
    // SAFETY: a path that ends in a zero, and a list that lives through the call.
    match unsafe { SetNamedSecurityInfoW(path.as_ptr(), SE_FILE_OBJECT, what, none, none, mine.list()?, std::ptr::null()) } {
        0 => Ok(()),
        code => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

/// Fills `bits` from the system's random source.
pub fn random(bits: &mut [u8]) -> io::Result<()> {
    use windows_sys::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    // SAFETY: no algorithm of its own, as the flag asks, and a buffer as long as told.
    let status = unsafe { BCryptGenRandom(std::ptr::null_mut(), bits.as_mut_ptr(), bits.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if status < 0 { Err(io::Error::other(format!("no random bits: status {status:#x}"))) } else { Ok(()) }
}

pub fn interfaces() -> Vec<Interface> {
    Vec::new()
}

/// What the limit was and is, as on Unix (`nofile::Raised`).
pub struct Raised {
    pub was: u64,
    pub now: u64,
}

/// There's none to raise: Windows' own handles, which Rust and SQLite open files with, have no such limit.
pub fn raise_open_files() -> io::Result<Raised> {
    Ok(Raised { was: open_files_limit(), now: open_files_limit() })
}

pub fn socket_path_fits(_path: &Path) -> io::Result<()> {
    Err(unsupported("the service's socket"))
}

/// How many files the service holds open at most, by choice: a folder with one open in it can't be renamed.
pub fn open_files_limit() -> u64 {
    512
}

/// Ends the process at once with `code`: `std::process::exit` runs what every library has for a process's end, any of which
/// could wait on what the thread that's stuck holds.
pub fn exit_now(code: i32) -> ! {
    // SAFETY: the process's own pseudo handle.
    unsafe { TerminateProcess(GetCurrentProcess(), code as u32) };
    unreachable!("the process has ended")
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
