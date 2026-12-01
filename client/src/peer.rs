//! The process at the other end of a connection to the service's socket, and telling it to quit
//! (SIGTERM) once it's certain that's a `phantom-service` of this user. Linux and macOS; any other
//! Unix refuses, and Windows has no `Target` to make (`lib.rs`).
//!
//! On Linux the process is held as a pidfd, so the signal can only reach it, never another that
//! took its pid since. Without one (a kernel before 5.3, or a sandbox that blocks `pidfd_open`:
//! ENOSYS) it's `kill(pid)` after the executable check, as on macOS: a pid reused in between
//! (a window of microseconds) could be signalled. A process that has gone by then is no failure:
//! [`Error::Gone`].

use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use anyhow::anyhow;

/// Why a process can't be told to quit.
#[derive(Debug)]
pub enum Error {
    /// It's gone: there's nothing to tell.
    Gone,
    /// It can't or mustn't be told, for the reason given.
    Refused(anyhow::Error),
}

impl From<anyhow::Error> for Error {
    fn from(e: anyhow::Error) -> Self {
        Self::Refused(e)
    }
}

type Result<T, E = Error> = std::result::Result<T, E>;

/// Whether `e` says the process isn't there (any more).
fn gone(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::NotFound || e.raw_os_error() == Some(libc::ESRCH)
}

/// Whom a Terminate tells: the process on a connection, fixed when the connection is made, before
/// anything is said on it. On Linux it's held as a pidfd, so the signal can only reach that
/// process, never another that took its pid since.
pub struct Target {
    pid: libc::pid_t,
    /// `None` where the kernel has no pidfds.
    #[cfg(target_os = "linux")]
    pidfd: Option<std::os::fd::OwnedFd>,
}

impl Target {
    /// The process at the other end of `stream`, if it's this user's.
    pub fn of(stream: &UnixStream) -> Result<Self> {
        let (pid, uid) = of(stream)?;
        if pid <= 0 {
            return Err(anyhow!("can't tell which process the service is (pid {pid})").into());
        }
        // SAFETY: getuid has no preconditions.
        if uid != unsafe { libc::getuid() } {
            return Err(anyhow::anyhow!("the service's socket belongs to another user's process ({pid})").into());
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
        let exe = match exe(pid) {
            Ok(exe) => exe,
            Err(e) if gone(&e) => return Err(Error::Gone),
            Err(e) => return Err(anyhow::Error::from(e).context(format!("can't tell what process {pid} runs")).into()),
        };
        if exe.file_name() != Some("phantom-service".as_ref()) {
            return Err(anyhow!("the process on the service's socket ({pid}) is {}, not phantom-service", exe.display()).into());
        }
        match self.signal() {
            Ok(()) => Ok(()),
            Err(e) if gone(&e) => Err(Error::Gone),
            Err(e) => Err(anyhow::Error::from(e).context(format!("can't tell phantom-service ({pid}) to quit")).into()),
        }
    }

    #[cfg(target_os = "linux")]
    fn signal(&self) -> std::io::Result<()> {
        match &self.pidfd {
            Some(pidfd) => match linux::pidfd_send_signal(pidfd, libc::SIGTERM) {
                Err(e) if e.raw_os_error() == Some(libc::ENOSYS) => self.kill(),
                sent => sent,
            },
            None => self.kill(),
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn signal(&self) -> std::io::Result<()> {
        self.kill()
    }

    fn kill(&self) -> std::io::Result<()> {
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

    /// The process as a descriptor; `None` where the kernel has no pidfds (ENOSYS).
    pub fn pidfd_open(pid: libc::pid_t) -> super::Result<Option<OwnedFd>> {
        // SAFETY: pidfd_open takes a pid and flags, and returns a new descriptor or -1.
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
        if fd < 0 {
            let e = std::io::Error::last_os_error();
            return match e.raw_os_error() {
                Some(libc::ENOSYS) => Ok(None),
                Some(libc::ESRCH) => Err(super::Error::Gone),
                _ => Err(anyhow::Error::from(e).context(format!("can't hold process {pid}")).into()),
            };
        }
        // SAFETY: `fd` is a descriptor pidfd_open just opened, owned by nothing else.
        Ok(Some(unsafe { OwnedFd::from_raw_fd(fd as i32) }))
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
        return Err(anyhow::Error::from(std::io::Error::last_os_error()).context("can't tell which process the service is").into());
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
        return Err(anyhow::Error::from(std::io::Error::last_os_error()).context("can't tell which process the service is").into());
    }
    Ok((pid, uid))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn of(_: &UnixStream) -> Result<(libc::pid_t, libc::uid_t)> {
    Err(anyhow!("unsupported here: telling which process the service is").into())
}

/// The executable `pid` runs: on Linux one deleted or replaced on disk since it started still
/// counts.
#[cfg(target_os = "linux")]
fn exe(pid: libc::pid_t) -> std::io::Result<PathBuf> {
    let exe = std::fs::read_link(format!("/proc/{pid}/exe"))?;
    let exe = exe.to_string_lossy();
    Ok(PathBuf::from(exe.strip_suffix(" (deleted)").unwrap_or(&exe)))
}

#[cfg(target_os = "macos")]
fn exe(pid: libc::pid_t) -> std::io::Result<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: `buf` is valid for writing its whole length.
    let len = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if len <= 0 {
        return Err(std::io::Error::last_os_error());
    }
    buf.truncate(len as usize);
    Ok(PathBuf::from(std::ffi::OsStr::from_bytes(&buf)))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn exe(_: libc::pid_t) -> std::io::Result<PathBuf> {
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "unsupported here"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLEEPER_READY: &str = "peer sleeper ready";

    /// The full libtest path of `sleeper`, which `--exact` matches whole: the crate's own name
    /// is not part of it.
    fn sleeper_filter() -> String {
        let (_, path) = module_path!().split_once("::").expect("a module path below the crate");
        format!("{path}::sleeper")
    }

    /// A pid that was a process of ours a moment ago.
    fn gone_pid() -> libc::pid_t {
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id() as libc::pid_t;
        child.wait().unwrap();
        pid
    }

    /// A process that's gone by the time it's to be told isn't a failure, held by pidfd or not
    /// (without one, a kernel with no pidfds, it's the executable that's no longer there).
    #[test]
    fn a_process_that_has_gone_is_gone() {
        let pid = gone_pid();
        let without = Target {
            pid,
            #[cfg(target_os = "linux")]
            pidfd: None,
        };
        assert!(matches!(without.terminate(), Err(Error::Gone)));

        #[cfg(target_os = "linux")]
        {
            // A pidfd opened before the process ends: the signal finds nobody.
            let mut child = std::process::Command::new("sleep").arg("60").spawn().unwrap();
            let pidfd = linux::pidfd_open(child.id() as libc::pid_t).unwrap();
            child.kill().unwrap();
            child.wait().unwrap();
            assert!(gone(&linux::pidfd_send_signal(pidfd.as_ref().unwrap(), 0).unwrap_err()));
            // And none can be opened for it any more.
            assert!(matches!(linux::pidfd_open(pid), Err(Error::Gone)));
        }
    }

    /// Without pidfds (ENOSYS) the process is signalled by pid, once its executable is
    /// `phantom-service`.
    #[test]
    fn without_a_pidfd_it_is_signalled_by_pid() {
        let dir = std::env::temp_dir().join(format!("phantom-peer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let copy = dir.join("phantom-service");
        let _ = std::fs::remove_file(&copy);
        std::fs::copy(std::env::current_exe().unwrap(), &copy).unwrap();
        // A copy of this test binary named phantom-service, running `sleeper` to stay alive. It
        // prints a line once it is running, so the signal never races its start.
        let filter = sleeper_filter();
        let mut child = std::process::Command::new(&copy)
            .args([filter.as_str(), "--exact", "--nocapture"])
            .env("PEER_SLEEPER", "1")
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // libtest's own lines come first; if no test matched the filter the child ends and this hits EOF.
        let (mut printed, mut ready) = (Vec::new(), false);
        for line in std::io::BufRead::lines(std::io::BufReader::new(child.stdout.take().unwrap())) {
            let line = line.unwrap();
            if line == SLEEPER_READY {
                ready = true;
                break;
            }
            printed.push(line);
        }
        assert!(ready, "the sleeper never started (filter {filter:?}); it printed {printed:?}");
        assert!(child.try_wait().unwrap().is_none(), "the sleeper has already exited");
        let target = Target {
            pid: child.id() as libc::pid_t,
            #[cfg(target_os = "linux")]
            pidfd: None,
        };
        target.terminate().unwrap();
        let status = child.wait().unwrap();
        std::os::unix::process::ExitStatusExt::signal(&status).expect("ended by a signal");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sleeper() {
        if std::env::var_os("PEER_SLEEPER").is_some() {
            println!("{SLEEPER_READY}");
            std::io::Write::flush(&mut std::io::stdout()).unwrap();
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
    }
}
