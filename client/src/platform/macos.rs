//! macOS: the socket's peer by `LOCAL_PEERPID`, its executable by `proc_pidpath`, a process told to
//! quit by `kill(pid)` once its executable and start time are checked, and an installed app's service started as
//! its own *responsible process*.
//!
//! Local Network privacy then judges the service by its own signing identifier, which
//! `scripts/package-mac.sh` fixes, not by the GUI that started it, so it keeps its access once that
//! GUI quits (#818; docs/research/launch-agent.md, "Disclaimed spawn").

use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

use super::Stream;
use super::unix::{Error, Result, gone, kill};
use crate::connection::TellRefusal;

/// Starts `exe` with no input and `log` as its output.
pub fn service(exe: &Path, log: File) -> std::io::Result<()> {
    if in_app_bundle(exe) {
        return disclaimed::spawn(exe, &[], &log, true).map(drop);
    }
    super::unix::spawn(exe, log)
}

/// A service run from `target/` (tests, `cargo run`) stays attributed to whoever started it:
/// disclaimed, each build would be a new Local Network identity, and a new prompt.
fn in_app_bundle(exe: &Path) -> bool {
    exe.parent().is_some_and(|dir| dir.ends_with("Contents/MacOS"))
}

/// What tells the process to signal from another that got its pid since: when it started, in seconds and microseconds. macOS
/// has nothing public to hold one by, so it's looked at again just before the signal.
pub struct Held(
    /// `None`: only in tests.
    Option<(u64, u64)>,
);

impl Held {
    pub fn open(pid: libc::pid_t) -> Result<Self> {
        match info(pid) {
            Ok(info) => Ok(Self(Some(started(&info)))),
            Err(e) if gone(&e) => Err(Error::Gone),
            Err(e) => Err(TellRefusal::CantHold { pid, error: e.into() }.into()),
        }
    }

    /// `signal` to `pid`, unless it's another process by now.
    pub fn signal(&self, pid: libc::pid_t, signal: libc::c_int) -> std::io::Result<()> {
        if let Some(held) = self.0
            && started(&info(pid)?) != held
        {
            return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
        }
        kill(pid, signal)
    }

    #[cfg(test)]
    pub fn none() -> Self {
        Self(None)
    }
}

/// What the system keeps of `pid`.
fn info(pid: libc::pid_t) -> std::io::Result<libc::proc_bsdinfo> {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: `info` is valid for writing `size` bytes.
    let got = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size) };
    if got != size {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: written whole.
    Ok(unsafe { info.assume_init() })
}

fn started(info: &libc::proc_bsdinfo) -> (u64, u64) {
    (info.pbi_start_tvsec, info.pbi_start_tvusec)
}

/// The peer's pid and user.
pub fn of(stream: &Stream) -> Result<(libc::pid_t, libc::uid_t)> {
    let fd = stream.as_raw_fd();
    let mut pid: libc::pid_t = 0;
    let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: `pid` and `len` are valid for writing, and `len` is `pid`'s size.
    let got = unsafe { libc::getsockopt(fd, libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &mut len) };
    let (mut uid, mut gid) = (0, 0);
    // SAFETY: `uid` and `gid` are valid for writing.
    if got != 0 || unsafe { libc::getpeereid(fd, &mut uid, &mut gid) } != 0 {
        return Err(TellRefusal::CantName(std::io::Error::last_os_error().into()).into());
    }
    Ok((pid, uid))
}

/// The executable `pid` runs: only its name, kept from its start, once the file was deleted or replaced, as an update does.
pub fn exe(pid: libc::pid_t) -> std::io::Result<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: `buf` is valid for writing its whole length.
    let len = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if len <= 0 {
        let e = std::io::Error::last_os_error();
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e);
        }
        buf = info(pid)?.pbi_name.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    } else {
        buf.truncate(len as usize);
    }
    Ok(PathBuf::from(std::ffi::OsStr::from_bytes(&buf)))
}

mod disclaimed {
    use std::ffi::{CString, c_char, c_int};
    use std::fs::File;
    use std::io::{Error, Result};
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::null_mut;

    use libc::{pid_t, posix_spawn_file_actions_t, posix_spawnattr_t};

    /// `responsibility_spawnattrs_setdisclaim`: private, but in libSystem for years and used by
    /// Terminal, iTerm2, VS Code and Chrome. Looked up at run time, so a macOS without it still
    /// starts the service, attributed to its parent as before.
    fn setdisclaim() -> Option<unsafe extern "C" fn(*mut posix_spawnattr_t, c_int) -> c_int> {
        // SAFETY: a lookup by a NUL-terminated name; a found symbol has this C signature.
        unsafe {
            let f = libc::dlsym(libc::RTLD_DEFAULT, c"responsibility_spawnattrs_setdisclaim".as_ptr());
            (!f.is_null())
                .then(|| std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn(*mut posix_spawnattr_t, c_int) -> c_int>(f))
        }
    }

    fn check(code: c_int) -> Result<()> {
        if code == 0 { Ok(()) } else { Err(Error::from_raw_os_error(code)) }
    }

    fn cstring(bytes: &[u8]) -> Result<CString> {
        CString::new(bytes).map_err(|e| Error::new(std::io::ErrorKind::InvalidInput, e))
    }

    /// Spawns `exe` with `args`, this process's environment, /dev/null as input and `out` as its
    /// output, in its own process group, and with `disclaim` as its own responsible process.
    pub fn spawn(exe: &Path, args: &[&str], out: &File, disclaim: bool) -> Result<pid_t> {
        let path = cstring(exe.as_os_str().as_bytes())?;
        let argv = std::iter::once(Ok(path.clone())).chain(args.iter().map(|a| cstring(a.as_bytes()))).collect::<Result<Vec<_>>>()?;
        let envp = std::env::vars_os().map(|(k, v)| cstring(&[k.as_bytes(), b"=", v.as_bytes()].concat())).collect::<Result<Vec<_>>>()?;
        let ptrs = |strings: &[CString]| strings.iter().map(|s| s.as_ptr().cast_mut()).chain([null_mut()]).collect::<Vec<*mut c_char>>();
        let (argv, envp) = (ptrs(&argv), ptrs(&envp));
        // SAFETY: attr and actions are initialized before use and destroyed on every path; every
        // pointer passed outlives the posix_spawn call.
        unsafe {
            let mut attr: posix_spawnattr_t = null_mut();
            check(libc::posix_spawnattr_init(&mut attr))?;
            let mut actions: posix_spawn_file_actions_t = null_mut();
            if let Err(e) = check(libc::posix_spawn_file_actions_init(&mut actions)) {
                libc::posix_spawnattr_destroy(&mut attr);
                return Err(e);
            }
            let spawned = (|| {
                check(libc::posix_spawnattr_setflags(&mut attr, libc::POSIX_SPAWN_SETPGROUP as _))?;
                check(libc::posix_spawnattr_setpgroup(&mut attr, 0))?;
                if disclaim && let Some(setdisclaim) = setdisclaim() {
                    check(setdisclaim(&mut attr, 1))?;
                }
                check(libc::posix_spawn_file_actions_addopen(&mut actions, 0, c"/dev/null".as_ptr(), libc::O_RDONLY, 0))?;
                check(libc::posix_spawn_file_actions_adddup2(&mut actions, out.as_raw_fd(), 1))?;
                check(libc::posix_spawn_file_actions_adddup2(&mut actions, out.as_raw_fd(), 2))?;
                let mut pid = 0;
                check(libc::posix_spawn(&mut pid, path.as_ptr(), &actions, &attr, argv.as_ptr(), envp.as_ptr()))?;
                Ok(pid)
            })();
            libc::posix_spawn_file_actions_destroy(&mut actions);
            libc::posix_spawnattr_destroy(&mut attr);
            spawned
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// `responsibility_get_pid_responsible_for_pid`, private like the setter: the pid macOS
    /// attributes `pid`'s Local Network use (and other privacy checks) to.
    fn responsible_for(pid: libc::pid_t) -> libc::pid_t {
        // SAFETY: a lookup by a NUL-terminated name; the symbol has this C signature.
        unsafe {
            let f = libc::dlsym(libc::RTLD_DEFAULT, c"responsibility_get_pid_responsible_for_pid".as_ptr());
            assert!(!f.is_null(), "responsibility_get_pid_responsible_for_pid is missing");
            std::mem::transmute::<*mut libc::c_void, unsafe extern "C" fn(libc::pid_t) -> libc::pid_t>(f)(pid)
        }
    }

    fn responsible_for_child(disclaim: bool) -> (libc::pid_t, libc::pid_t) {
        let out = std::fs::OpenOptions::new().write(true).open("/dev/null").unwrap();
        let pid = disclaimed::spawn(Path::new("/bin/sleep"), &["30"], &out, disclaim).unwrap();
        let responsible = responsible_for(pid);
        // SAFETY: plain syscalls on the child just spawned.
        unsafe {
            libc::kill(pid, libc::SIGKILL);
            libc::waitpid(pid, std::ptr::null_mut(), 0);
        }
        (pid, responsible)
    }

    #[test]
    fn a_disclaimed_child_is_its_own_responsible_process() {
        let (pid, responsible) = responsible_for_child(true);
        assert_eq!(responsible, pid);
    }

    /// Only where the test was attributed to its own parent: started from a tree that attributes
    /// nothing (an agent's terminal, where even a shell's children are their own responsible
    /// processes), a plain child is its own as well, and there's nothing to compare (#888).
    #[test]
    fn a_plain_child_is_attributed_to_its_parent() {
        let me = responsible_for(std::process::id() as libc::pid_t);
        // SAFETY: a plain syscall.
        if me != responsible_for(unsafe { libc::getppid() }) {
            assert!(std::env::var_os("GITHUB_ACTIONS").is_none(), "CI's runner attributes its children");
            eprintln!("skipped: this process isn't attributed to its parent's responsible process");
            return;
        }
        let (_, responsible) = responsible_for_child(false);
        assert_eq!(responsible, me);
    }

    /// A pid another process has by now: its start time isn't the one held, so it isn't signalled.
    #[test]
    fn another_process_with_the_pid_is_left_alone() {
        let mut other = std::process::Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let pid = other.id() as libc::pid_t;
        let Held(Some((secs, micros))) = Held::open(pid).unwrap() else { unreachable!("held") };
        let before = Held(Some((secs - 1, micros)));
        assert!(gone(&before.signal(pid, libc::SIGKILL).unwrap_err()));
        assert!(other.try_wait().unwrap().is_none(), "it still runs");
        Held::open(pid).unwrap().signal(pid, libc::SIGKILL).unwrap();
        other.wait().unwrap();
        assert!(matches!(Held::open(pid), Err(Error::Gone)));
    }

    #[test]
    fn only_an_app_bundles_service_is_disclaimed() {
        assert!(in_app_bundle(Path::new("/Applications/Phantom.app/Contents/MacOS/phantom-service")));
        assert!(!in_app_bundle(Path::new("/Users/me/phantom/target/debug/phantom-service")));
    }
}
