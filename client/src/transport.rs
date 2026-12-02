//! The connection to the service, which is a Unix socket (`proto::files::socket_path`). Windows has no
//! such socket here yet: [`Stream`] there is a stand-in whose [`connect`](Stream::connect) fails,
//! so the client and its callers still type-check for Windows (a gap in docs/platform-parity.md,
//! "Windows gaps").

#[cfg(unix)]
pub use std::os::unix::net::UnixStream as Stream;

/// Keeps Ctrl+C in the client's terminal from reaching the service it starts.
#[cfg(unix)]
pub fn detached(command: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::unix::process::CommandExt;
    command.process_group(0)
}

/// Windows: nothing yet (a creation flag would do it); the service can't run there either.
#[cfg(not(unix))]
pub fn detached(command: &mut std::process::Command) -> &mut std::process::Command {
    command
}

/// The connection's stand-in off Unix: it never connects.
#[cfg(not(unix))]
pub struct Stream(());

#[cfg(not(unix))]
fn unsupported() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::Unsupported, "unsupported on Windows: the service's socket")
}

#[cfg(not(unix))]
impl Stream {
    pub fn connect(_: impl AsRef<std::path::Path>) -> std::io::Result<Self> {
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

#[cfg(not(unix))]
impl std::io::Read for Stream {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        Err(unsupported())
    }
}

#[cfg(not(unix))]
impl std::io::Write for Stream {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(unsupported())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(unsupported())
    }
}
