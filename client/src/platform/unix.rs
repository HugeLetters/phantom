//! What macOS and Linux share: the connection is a Unix socket, the service starts in its own
//! process group, and a process is told to quit, or ended, once it's certain that's a `phantom-service` of
//! this user. What differs (naming the peer, its executable, what holds it) is the system's own.
//! A process that has gone by then is no failure: [`Error::Gone`].

use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::process::{Command, Stdio};

pub use super::Error;
use super::system::{Held, exe, of};
use crate::connection::TellRefusal;

pub use std::os::unix::net::UnixStream as Stream;

/// Starts `exe` with no input and `log` as its output, in its own process group: Ctrl+C in the
/// client's terminal doesn't reach it.
pub fn spawn(exe: &Path, log: File) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    let mut command = Command::new(exe);
    command.stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log);
    command.process_group(0).spawn().map(drop)
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Whether `e` says the process isn't there (any more).
pub fn gone(e: &std::io::Error) -> bool {
    e.raw_os_error() == Some(libc::ESRCH)
}

/// Whether the other end of `stream` is still open, so some process still has it. What was sent isn't taken.
fn open(stream: &Stream) -> bool {
    let mut byte = 0u8;
    // SAFETY: `byte` is valid for writing its one byte.
    let got = unsafe { libc::recv(stream.as_raw_fd(), (&raw mut byte).cast(), 1, libc::MSG_PEEK | libc::MSG_DONTWAIT) };
    got > 0 || got < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::WouldBlock
}

/// Whom a Signal tells to quit, or ends: the process on a connection, fixed when the connection is made, before
/// anything is said on it.
pub struct Target {
    pid: libc::pid_t,
    held: Held,
}

impl Target {
    /// The process at the other end of `stream`, if it's this user's.
    pub fn of(stream: &Stream) -> Result<Self> {
        let (pid, uid) = match of(stream) {
            // macOS names nobody once it's closed.
            Err(_) if !open(stream) => return Err(Error::Gone),
            told => told?,
        };
        if pid <= 0 {
            return Err(TellRefusal::NoPid { pid }.into());
        }
        // SAFETY: getuid has no preconditions.
        if uid != unsafe { libc::getuid() } {
            return Err(TellRefusal::AnotherUser { pid }.into());
        }
        let held = Held::open(pid)?;
        // Its end still open now that it's held: what's held is that process, not one that got its pid in between.
        if !open(stream) {
            return Err(Error::Gone);
        }
        Ok(Self { pid, held })
    }

    /// Only Windows has a connection that can't say who's at its other end.
    pub fn holding(_lock: &Path) -> Result<Self> {
        Err(TellRefusal::UnsupportedHere.into())
    }

    /// Tells it to quit, or ends it by `force`, one that's suspended too, once its executable is `phantom-service`.
    pub fn signal(self, force: bool) -> Result<()> {
        let pid = self.pid;
        let signal = if force { libc::SIGKILL } else { libc::SIGTERM };
        let exe = match exe(pid) {
            Ok(exe) => exe,
            // Whatever the reason, it may be that it's gone: signal 0 only asks.
            Err(_) if self.held.signal(pid, 0).is_err_and(|e| gone(&e)) => return Err(Error::Gone),
            Err(e) => return Err(TellRefusal::CantSee { pid, error: e.into() }.into()),
        };
        if exe.file_name() != Some("phantom-service".as_ref()) {
            return Err(TellRefusal::NotPhantomService { pid, exe }.into());
        }
        match self.held.signal(pid, signal) {
            Ok(()) => Ok(()),
            Err(e) if gone(&e) => Err(Error::Gone),
            Err(e) => Err(TellRefusal::CantSignal { pid, error: e.into() }.into()),
        }
    }
}

/// `signal` to `pid`, which is positive (checked in [`Target::of`]).
pub fn kill(pid: libc::pid_t, signal: libc::c_int) -> std::io::Result<()> {
    // SAFETY: kill has no memory preconditions.
    if unsafe { libc::kill(pid, signal) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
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

    /// A process that's gone by the time it's to be told isn't a failure (without a pidfd, a kernel
    /// with no pidfds, it's the executable that's no longer there; Linux's own test covers the pidfd).
    #[test]
    fn a_process_that_has_gone_is_gone() {
        let pid = gone_pid();
        let without = Target { pid, held: Held::none() };
        assert!(matches!(without.signal(false), Err(Error::Gone)));
    }

    /// What can't be seen of a process that's still there, a zombie here, is said, not taken for its end.
    #[cfg(target_os = "linux")]
    #[test]
    fn one_whose_executable_cant_be_read_isnt_taken_for_gone() {
        let mut child = Command::new("true").stdout(Stdio::piped()).spawn().unwrap();
        // It closes its output after it let go of its program.
        std::io::Read::read_to_end(&mut child.stdout.take().unwrap(), &mut Vec::new()).unwrap();
        let target = Target { pid: child.id() as libc::pid_t, held: Held::none() };
        assert!(matches!(target.signal(false), Err(Error::Refused(TellRefusal::CantSee { .. }))));
        child.wait().unwrap();
    }

    /// A copy of this test binary at `exe`, running `sleeper` to stay alive. It prints a line once it is running, so the signal
    /// never races its start.
    fn sleeping(exe: &Path) -> std::process::Child {
        let _ = std::fs::remove_file(exe);
        std::fs::copy(std::env::current_exe().unwrap(), exe).unwrap();
        let filter = sleeper_filter();
        let mut child = Command::new(exe)
            .args([filter.as_str(), "--exact", "--nocapture"])
            .env("PEER_SLEEPER", "1")
            .stdout(Stdio::piped())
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
        child
    }

    /// Told to quit and ended by force, with its program's file there, deleted, or replaced by a new one, as an update does; and
    /// by pid where there's no pidfd (ENOSYS). One of another name is left alone, its file deleted too.
    #[test]
    fn it_is_signalled_whatever_became_of_its_file() {
        let dir = std::env::temp_dir().join(format!("phantom-peer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let held = |pid| Held::open(pid).unwrap();
        for (file, hold) in [("there", (|_| Held::none()) as fn(libc::pid_t) -> Held), ("deleted", held), ("replaced", held)] {
            for force in [false, true] {
                let exe = dir.join("phantom-service");
                let mut child = sleeping(&exe);
                if file != "there" {
                    std::fs::remove_file(&exe).unwrap();
                }
                if file == "replaced" {
                    std::fs::write(&exe, "new").unwrap();
                }
                let pid = child.id() as libc::pid_t;
                let target = Target { pid, held: hold(pid) };
                let done = target.signal(force);
                if done.is_err() {
                    child.kill().unwrap();
                }
                let status = child.wait().unwrap();
                done.unwrap_or_else(|e| panic!("{file}, force {force}: {e:?}"));
                let by = if force { libc::SIGKILL } else { libc::SIGTERM };
                assert_eq!(std::os::unix::process::ExitStatusExt::signal(&status), Some(by), "{file}");
            }
        }
        let exe = dir.join("another");
        let mut child = sleeping(&exe);
        std::fs::remove_file(&exe).unwrap();
        let pid = child.id() as libc::pid_t;
        let refused = Target { pid, held: held(pid) }.signal(true);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(
            matches!(&refused, Err(Error::Refused(TellRefusal::NotPhantomService { exe, .. })) if exe.ends_with("another")),
            "{refused:?}"
        );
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
