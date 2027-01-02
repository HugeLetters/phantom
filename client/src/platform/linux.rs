//! Linux: the socket's peer by `SO_PEERCRED`, its executable from `/proc`, a process told to quit
//! through a pidfd, and a service started as a plain child in its own process group.
//!
//! The process is held as a pidfd, so the signal can only reach it, never another that took its
//! pid since. Without one (a kernel before 5.3, or a sandbox that blocks `pidfd_open`: ENOSYS) it's
//! `kill(pid)` after the executable check, as on macOS: a pid reused in between (a window of
//! microseconds) could be signalled.

use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};

use super::Stream;
use super::unix::{Error, Result, kill};
use crate::connection::TellRefusal;

/// Starts `exe` with no input and `log` as its output.
pub fn service(exe: &Path, log: File) -> std::io::Result<()> {
    super::unix::spawn(exe, log)
}

/// What holds the process to signal, apart from its pid: its pidfd.
pub struct Held(
    /// `None` where the kernel has no pidfds.
    Option<OwnedFd>,
);

impl Held {
    pub fn open(pid: libc::pid_t) -> Result<Self> {
        pidfd_open(pid).map(Self)
    }

    /// `signal` to the process held, or to `pid` where nothing holds it.
    pub fn signal(&self, pid: libc::pid_t, signal: libc::c_int) -> std::io::Result<()> {
        match &self.0 {
            Some(pidfd) => match pidfd_send_signal(pidfd, signal) {
                Err(e) if e.raw_os_error() == Some(libc::ENOSYS) => kill(pid, signal),
                sent => sent,
            },
            None => kill(pid, signal),
        }
    }

    #[cfg(test)]
    pub fn none() -> Self {
        Self(None)
    }
}

/// The process as a descriptor; `None` where the kernel has no pidfds (ENOSYS).
fn pidfd_open(pid: libc::pid_t) -> Result<Option<OwnedFd>> {
    // SAFETY: pidfd_open takes a pid and flags, and returns a new descriptor or -1.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if fd < 0 {
        let e = std::io::Error::last_os_error();
        return match e.raw_os_error() {
            Some(libc::ENOSYS) => Ok(None),
            Some(libc::ESRCH) => Err(Error::Gone),
            _ => Err(TellRefusal::CantHold { pid, error: e.into() }.into()),
        };
    }
    // SAFETY: `fd` is a descriptor pidfd_open just opened, owned by nothing else.
    Ok(Some(unsafe { OwnedFd::from_raw_fd(fd as i32) }))
}

fn pidfd_send_signal(pidfd: &OwnedFd, signal: libc::c_int) -> std::io::Result<()> {
    // SAFETY: a valid pidfd, a signal number, no siginfo, no flags.
    let sent = unsafe { libc::syscall(libc::SYS_pidfd_send_signal, pidfd.as_raw_fd(), signal, std::ptr::null::<libc::siginfo_t>(), 0) };
    if sent != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// The peer's pid and user.
pub fn of(stream: &Stream) -> Result<(libc::pid_t, libc::uid_t)> {
    let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `cred` and `len` are valid for writing, and `len` is `cred`'s size.
    let got = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut cred).cast(), &mut len) };
    if got != 0 {
        return Err(TellRefusal::CantName(std::io::Error::last_os_error().into()).into());
    }
    Ok((cred.pid, cred.uid))
}

/// The executable `pid` runs: on Linux one deleted or replaced on disk since it started still
/// counts.
pub fn exe(pid: libc::pid_t) -> std::io::Result<PathBuf> {
    let exe = std::fs::read_link(format!("/proc/{pid}/exe"))?;
    let exe = exe.to_string_lossy();
    Ok(PathBuf::from(exe.strip_suffix(" (deleted)").unwrap_or(&exe)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::unix::gone;

    /// A pidfd opened before the process ends: the signal finds nobody, and none can be opened for it any more.
    #[test]
    fn a_pidfd_of_a_process_that_has_gone_finds_nobody() {
        let mut gone_child = std::process::Command::new("true").spawn().unwrap();
        let pid = gone_child.id() as libc::pid_t;
        gone_child.wait().unwrap();
        let mut child = std::process::Command::new("sleep").arg("60").spawn().unwrap();
        let pidfd = pidfd_open(child.id() as libc::pid_t).unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(gone(&pidfd_send_signal(pidfd.as_ref().unwrap(), 0).unwrap_err()));
        assert!(matches!(pidfd_open(pid), Err(Error::Gone)));
    }
}
