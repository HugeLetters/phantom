//! Any system the service doesn't run on (Windows for now): nothing connects, nothing starts, and
//! a Terminate fails saying so. [`Stream`] is a stand-in whose [`connect`](Stream::connect) fails,
//! so the client and its callers still type-check (a gap in docs/platform-parity.md, "Windows gaps").

use std::fs::File;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::connection::TellRefusal;

/// Starts `exe` with no input and `log` as its output. Not detached yet (a creation flag would do
/// it); the service can't run here either.
pub fn service(exe: &Path, log: File) -> std::io::Result<()> {
    let mut command = Command::new(exe);
    command.stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log);
    command.spawn().map(drop)
}

/// The connection's stand-in: it never connects.
pub struct Stream(());

fn unsupported() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::Unsupported, "unsupported on Windows: the service's socket")
}

impl Stream {
    pub fn connect(_: impl AsRef<Path>) -> std::io::Result<Self> {
        Err(unsupported())
    }

    pub fn try_clone(&self) -> std::io::Result<Self> {
        Ok(Self(()))
    }

    pub fn set_read_timeout(&self, _: Option<std::time::Duration>) -> std::io::Result<()> {
        Ok(())
    }

    pub fn shutdown(&self, _: std::net::Shutdown) -> std::io::Result<()> {
        Ok(())
    }
}

impl std::io::Read for Stream {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        Err(unsupported())
    }
}

impl std::io::Write for Stream {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(unsupported())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(unsupported())
    }
}

/// Whom a Terminate tells: nobody, off Unix there's no process on a socket to tell.
pub struct Target;

/// Why a process can't be told to quit.
#[derive(Debug)]
pub enum Error {
    #[allow(dead_code, reason = "the Unix peer's arm, matched alike; nothing here to be gone")]
    Gone,
    Refused(TellRefusal),
}

impl Target {
    pub fn of(_: &Stream) -> Result<Self, Error> {
        Err(Error::Refused(TellRefusal::Unsupported))
    }

    pub fn terminate(self) -> Result<(), Error> {
        Err(Error::Refused(TellRefusal::Unsupported))
    }
}
