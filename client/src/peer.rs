//! The process at the other end of a connection to the service's socket, and telling it to quit
//! (SIGTERM) once it's certain that's a `phantom-service` of this user. Linux and macOS; any other
//! Unix refuses, and Windows has no `Target` to make (`lib.rs`).

use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};

/// Whom a Terminate tells: the process on a connection, fixed when the connection is made, before
/// anything is said on it. On Linux it's held as a pidfd, so the signal can only reach that
/// process, never another that took its pid since.
pub struct Target {
    pid: libc::pid_t,
    #[cfg(target_os = "linux")]
    pidfd: std::os::fd::OwnedFd,
}

impl Target {
    /// The process at the other end of `stream`, if it's this user's.
    pub fn of(stream: &UnixStream) -> Result<Self> {
        let (pid, uid) = of(stream)?;
        if pid <= 0 {
            bail!("can't tell which process the service is (pid {pid})");
        }
        // SAFETY: getuid has no preconditions.
        if uid != unsafe { libc::getuid() } {
            bail!("the service's socket belongs to another user's process ({pid})");
        }
        Ok(Self {
            pid,
            #[cfg(target_os = "linux")]
            pidfd: linux::pidfd_open(pid)?,
        })
    }

    /// Tells it to quit, once its executable is `phantom-service`.
    pub fn terminate(self) -> Result<()> {
        let pid = self.pid;
        let exe = exe(pid)?;
        if exe.file_name() != Some("phantom-service".as_ref()) {
            bail!("the process on the service's socket ({pid}) is {}, not phantom-service", exe.display());
        }
        self.signal().with_context(|| format!("can't tell phantom-service ({pid}) to quit"))
    }

    #[cfg(target_os = "linux")]
    fn signal(&self) -> std::io::Result<()> {
        linux::pidfd_send_signal(&self.pidfd, libc::SIGTERM)
    }

    #[cfg(not(target_os = "linux"))]
    fn signal(&self) -> std::io::Result<()> {
        // SAFETY: kill has no memory preconditions; `pid` is positive, checked in `of`.
        if unsafe { libc::kill(self.pid, libc::SIGTERM) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    pub fn pidfd_open(pid: libc::pid_t) -> anyhow::Result<OwnedFd> {
        // SAFETY: pidfd_open takes a pid and flags, and returns a new descriptor or -1.
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
        if fd < 0 {
            return Err(anyhow::Error::from(std::io::Error::last_os_error()).context(format!("can't hold process {pid}")));
        }
        // SAFETY: `fd` is a descriptor pidfd_open just opened, owned by nothing else.
        Ok(unsafe { OwnedFd::from_raw_fd(fd as i32) })
    }

    pub fn pidfd_send_signal(pidfd: &OwnedFd, signal: libc::c_int) -> std::io::Result<()> {
        // SAFETY: a valid pidfd, a signal number, no siginfo, no flags.
        let sent = unsafe { libc::syscall(libc::SYS_pidfd_send_signal, pidfd.as_raw_fd(), signal, std::ptr::null::<libc::siginfo_t>(), 0) };
        if sent != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
}

/// The peer's pid and user.
#[cfg(target_os = "linux")]
fn of(stream: &UnixStream) -> Result<(libc::pid_t, libc::uid_t)> {
    use std::os::fd::AsRawFd;
    let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `cred` and `len` are valid for writing, and `len` is `cred`'s size.
    let got = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut cred).cast(), &mut len) };
    if got != 0 {
        return Err(std::io::Error::last_os_error()).context("can't tell which process the service is");
    }
    Ok((cred.pid, cred.uid))
}

#[cfg(target_os = "macos")]
fn of(stream: &UnixStream) -> Result<(libc::pid_t, libc::uid_t)> {
    use std::os::fd::AsRawFd;
    let fd = stream.as_raw_fd();
    let mut pid: libc::pid_t = 0;
    let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: `pid` and `len` are valid for writing, and `len` is `pid`'s size.
    let got = unsafe { libc::getsockopt(fd, libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &mut len) };
    let (mut uid, mut gid) = (0, 0);
    // SAFETY: `uid` and `gid` are valid for writing.
    if got != 0 || unsafe { libc::getpeereid(fd, &mut uid, &mut gid) } != 0 {
        return Err(std::io::Error::last_os_error()).context("can't tell which process the service is");
    }
    Ok((pid, uid))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn of(_: &UnixStream) -> Result<(libc::pid_t, libc::uid_t)> {
    bail!("unsupported here: telling which process the service is")
}

/// The executable `pid` runs: on Linux one deleted or replaced on disk since it started still
/// counts.
#[cfg(target_os = "linux")]
fn exe(pid: libc::pid_t) -> Result<PathBuf> {
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).with_context(|| format!("can't tell what process {pid} runs"))?;
    let exe = exe.to_string_lossy();
    Ok(PathBuf::from(exe.strip_suffix(" (deleted)").unwrap_or(&exe)))
}

#[cfg(target_os = "macos")]
fn exe(pid: libc::pid_t) -> Result<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: `buf` is valid for writing its whole length.
    let len = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if len <= 0 {
        return Err(std::io::Error::last_os_error()).with_context(|| format!("can't tell what process {pid} runs"));
    }
    buf.truncate(len as usize);
    Ok(PathBuf::from(std::ffi::OsStr::from_bytes(&buf)))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn exe(pid: libc::pid_t) -> Result<PathBuf> {
    bail!("unsupported here: telling what process {pid} runs")
}
