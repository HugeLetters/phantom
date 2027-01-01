//! What tests put in the service's place, or on a connection to it, on any system: blocking, one JSON line after another, as
//! the protocol is.

use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

#[cfg(unix)]
pub use unix::{Connection, Listener, connect, listening, server_pid};
#[cfg(windows)]
pub use windows::{Connection, Listener, connect, listening, server_pid};

impl Listener {
    /// The next client.
    pub fn accept(&self) -> io::Result<Connection> {
        loop {
            if let Some(connection) = self.accept_by(Instant::now() + Duration::from_secs(60))? {
                return Ok(connection);
            }
        }
    }

    /// The next client, if one comes by `until`.
    pub fn accept_by(&self, until: Instant) -> io::Result<Option<Connection>> {
        loop {
            if let Some(connection) = self.look()? {
                return Ok(Some(connection));
            }
            if Instant::now() >= until {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Waits until someone listens at `path`.
pub fn wait_until_listening(path: &Path) {
    let until = Instant::now() + Duration::from_secs(20);
    while !listening(path) {
        assert!(Instant::now() < until, "nobody ever listened at {}", path.display());
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(unix)]
mod unix {
    use std::io;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};

    pub type Connection = UnixStream;

    /// Dropped, its socket goes too.
    pub struct Listener(UnixListener, PathBuf);

    impl Listener {
        pub fn bind(path: &Path) -> io::Result<Self> {
            let listener = UnixListener::bind(path)?;
            listener.set_nonblocking(true)?;
            Ok(Self(listener, path.to_owned()))
        }

        pub(super) fn look(&self) -> io::Result<Option<Connection>> {
            match self.0.accept() {
                Ok((connection, _)) => connection.set_nonblocking(false).map(|()| Some(connection)),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
                Err(e) => Err(e),
            }
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.1);
        }
    }

    pub fn connect(path: &Path) -> io::Result<Connection> {
        UnixStream::connect(path)
    }

    /// Whether a socket is at `path`.
    pub fn listening(path: &Path) -> bool {
        path.exists()
    }

    /// The process that holds the lock beside the socket at `path`.
    pub fn server_pid(path: &Path) -> io::Result<u32> {
        let out = std::process::Command::new("lsof").arg("-t").arg(path.with_file_name("service.lock")).output()?;
        let told = String::from_utf8_lossy(&out.stdout).lines().next().and_then(|pid| pid.parse().ok());
        told.ok_or_else(|| io::Error::other(format!("nobody holds the lock: {out:?}")))
    }
}

#[cfg(windows)]
mod windows {
    use std::fs::File;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use windows_sys::Win32::Foundation::{
        ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeServerProcessId, PIPE_NOWAIT, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
        SetNamedPipeHandleState, WaitNamedPipeW,
    };

    use crate::platform::own::Descriptor;

    /// Reads and writes take turns: a write waits for the read before it.
    pub type Connection = File;

    pub struct Listener {
        path: PathBuf,
        /// Whether the pipe is this user's as the service's is, or as Windows makes one that's told nothing.
        private: bool,
        next: Mutex<File>,
    }

    impl Listener {
        pub fn bind(path: &Path) -> io::Result<Self> {
            Ok(Self { path: path.to_owned(), private: true, next: Mutex::new(instance(path, true)?) })
        }

        /// As a program that isn't Phantom makes one: whoever its token says owns it, open to the network, for anyone to read.
        pub fn bind_as_any_program(path: &Path) -> io::Result<Self> {
            Ok(Self { path: path.to_owned(), private: false, next: Mutex::new(instance(path, false)?) })
        }

        pub(super) fn look(&self) -> io::Result<Option<Connection>> {
            let mut next = self.next.lock().unwrap();
            // SAFETY: an open pipe that doesn't wait, so nothing is noted anywhere.
            if unsafe { ConnectNamedPipe(next.as_raw_handle(), std::ptr::null_mut()) } == 0 {
                match io::Error::last_os_error() {
                    e if e.raw_os_error() == Some(ERROR_PIPE_LISTENING as i32) => return Ok(None),
                    // Connected, or connected and gone.
                    e if [ERROR_PIPE_CONNECTED, ERROR_NO_DATA].map(|code| Some(code as i32)).contains(&e.raw_os_error()) => {}
                    e => return Err(e),
                }
            } else {
                return Ok(None);
            }
            let connection = std::mem::replace(&mut *next, instance(&self.path, self.private)?);
            let waits = PIPE_WAIT;
            // SAFETY: an open pipe, and what to make it.
            unsafe { SetNamedPipeHandleState(connection.as_raw_handle(), &waits, std::ptr::null(), std::ptr::null()) };
            Ok(Some(connection))
        }
    }

    fn instance(path: &Path, private: bool) -> io::Result<File> {
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let rights = Descriptor::private()?;
        let attributes = rights.attributes();
        let attributes = if private { &raw const attributes } else { std::ptr::null() };
        // SAFETY: a name that ends in a zero, and rights that live through the call.
        let pipe = unsafe {
            CreateNamedPipeW(name.as_ptr(), PIPE_ACCESS_DUPLEX, PIPE_NOWAIT, PIPE_UNLIMITED_INSTANCES, 1 << 16, 1 << 16, 0, attributes)
        };
        if pipe == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: just made, and nobody else's.
        Ok(unsafe { File::from_raw_handle(pipe) })
    }

    /// As a client does: for a moment after another was taken, the service has no instance free, which is waited for.
    pub fn connect(path: &Path) -> io::Result<Connection> {
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        loop {
            match File::options().read(true).write(true).open(path) {
                // SAFETY: a name that ends in a zero.
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && unsafe { WaitNamedPipeW(name.as_ptr(), 10_000) } != 0 => {}
                opened => return opened,
            }
        }
    }

    /// Whether a pipe has the name `path`: asked of the list of them all, as opening it would connect.
    pub fn listening(path: &Path) -> bool {
        let pipes = std::fs::read_dir(r"\\.\pipe\").expect("the list of pipes");
        pipes.flatten().any(|pipe| Some(pipe.file_name().as_os_str()) == path.file_name())
    }

    /// The process whose pipe is at `path`.
    pub fn server_pid(path: &Path) -> io::Result<u32> {
        let (pipe, mut pid) = (connect(path)?, 0);
        // SAFETY: an open pipe, and a place for the answer.
        match unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) } {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(pid),
        }
    }
}
