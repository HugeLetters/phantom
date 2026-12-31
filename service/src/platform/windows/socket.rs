//! The service's socket on Windows: a named pipe ([`proto::files::socket_path`]), which many clients open at once, each its
//! own instance of it. One instance always waits for the next client, so the name never goes while the service runs.
//!
//! **Who may connect:** this user, as the pipe's own list of rights says, from this computer: Windows refuses a pipe's clients
//! from the network where it's told to. Another user's program could have taken the name first; then the service would only
//! add to that program's pipe, with its rights. So the pipe is asked whose it is before anyone is answered. That's instead of
//! asking Windows for a new name (`FILE_FLAG_FIRST_PIPE_INSTANCE`), which also fails while a client still holds a connection
//! to a service that died.

use std::io;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use proto::platform::own::{Descriptor, owns};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::Mutex;

pub type ReadHalf = tokio::io::ReadHalf<NamedPipeServer>;
pub type WriteHalf = tokio::io::WriteHalf<NamedPipeServer>;

/// A client's connection.
pub struct Stream(NamedPipeServer);

impl Stream {
    pub fn into_split(self) -> (ReadHalf, WriteHalf) {
        tokio::io::split(self.0)
    }
}

pub struct Listener {
    path: PathBuf,
    rights: Descriptor,
    /// The instance the next client gets.
    next: Mutex<NamedPipeServer>,
}

impl Listener {
    pub fn bind(path: impl AsRef<Path>) -> io::Result<Self> {
        let (path, rights) = (path.as_ref().to_owned(), Descriptor::private()?);
        let taken =
            |why: &str| io::Error::new(io::ErrorKind::PermissionDenied, format!("another program has the pipe {}{why}", path.display()));
        let first = match instance(&path, &rights) {
            Ok(first) => first,
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return Err(taken(&format!(": {e}"))),
            Err(e) => return Err(e),
        };
        if !owns(first.as_raw_handle())? {
            return Err(taken(""));
        }
        Ok(Self { path, rights, next: Mutex::new(first) })
    }

    pub async fn accept(&self) -> io::Result<(Stream, ())> {
        let mut next = self.next.lock().await;
        next.connect().await?;
        // Before the one that connected is let go: a client meanwhile waits, rather than finding nothing.
        let after = instance(&self.path, &self.rights)?;
        Ok((Stream(std::mem::replace(&mut *next, after)), ()))
    }
}

fn instance(path: &Path, rights: &Descriptor) -> io::Result<NamedPipeServer> {
    let mut attributes = rights.attributes();
    // SAFETY: attributes whose descriptor lives through the call, which copies it.
    unsafe { ServerOptions::new().reject_remote_clients(true).create_with_security_attributes_raw(path, (&raw mut attributes).cast()) }
}

/// Nothing to remove: a pipe goes with its last instance.
pub fn remove(_path: &Path) {}

/// A client's end, for a test.
#[cfg(test)]
pub async fn connect(path: &Path) -> io::Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    tokio::net::windows::named_pipe::ClientOptions::new().open(path)
}
