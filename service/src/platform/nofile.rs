//! How many files the service may hold open (#1157, item 3a). A Mac app starts with a soft limit of 256:
//! a torrent of a few hundred files went to Error with "Too many open files" while every file was held
//! open. Now only those in use are (`engine/in_use.rs`, 3b), capped from this limit.

use std::io;

/// The most the service asks for. A child started later inherits the number, and a program that
/// closes every descriptor up to it at its start (many do) takes time in step with it; this is a
/// few milliseconds.
const CAP: u64 = 65_536;

/// What the limit was and is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Raised {
    pub was: u64,
    pub now: u64,
}

/// Raises the soft limit on open files towards the hard one, as far as [`CAP`] and the system allow
/// (macOS refuses more than `kern.maxfilesperproc`, whatever the hard limit says). Never lowers it.
pub fn raise_open_files() -> io::Result<Raised> {
    let mut now = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: `now` is a valid out pointer.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut now) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let was = now.rlim_cur;
    let want = target(was, now.rlim_max, system_cap());
    if want <= was {
        return Ok(Raised { was, now: was });
    }
    now.rlim_cur = want;
    // SAFETY: `now` is a valid rlimit.
    if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &now) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Raised { was, now: want })
}

/// How many files the service may hold open now: its soft limit, or 256 (a Mac app's) if it won't say.
pub fn open_files_limit() -> u64 {
    let mut now = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: `now` is a valid out pointer.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut now) } != 0 {
        return 256;
    }
    now.rlim_cur
}

/// The soft limit to ask for, given the one now, the hard limit and what the system takes at most.
fn target(soft: u64, hard: u64, system: u64) -> u64 {
    soft.max(hard.min(system).min(CAP))
}

/// What a process may hold open at most, if the system says (macOS: `kern.maxfilesperproc`).
#[cfg(target_os = "macos")]
fn system_cap() -> u64 {
    let mut value: libc::c_int = 0;
    let mut size = std::mem::size_of::<libc::c_int>();
    // SAFETY: the name is NUL-ended, and `value` and `size` match.
    let rc = unsafe { libc::sysctlbyname(c"kern.maxfilesperproc".as_ptr(), (&raw mut value).cast(), &mut size, std::ptr::null_mut(), 0) };
    // OPEN_MAX, which the system has always taken, if it won't say.
    if rc == 0 && value > 0 { value as u64 } else { 10_240 }
}

#[cfg(not(target_os = "macos"))]
fn system_cap() -> u64 {
    u64::MAX
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn target_goes_towards_the_hard_limit_within_the_cap() {
        assert_eq!(target(256, 1_048_576, u64::MAX), CAP);
        assert_eq!(target(256, 4096, u64::MAX), 4096);
        assert_eq!(target(256, u64::MAX, 10_240), 10_240);
        // Never lower.
        assert_eq!(target(1_000_000, 1_000_000, 10_240), 1_000_000);
    }

    /// The test process itself, started as a Mac app starts the service (`ulimit -Sn 256`): holds a
    /// thousand files open, which it can't before.
    #[test]
    fn a_service_started_with_256_holds_a_thousand_files() {
        const CHILD: &str = "PHANTOM_NOFILE_TEST_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let dir = tempfile::tempdir().unwrap();
            let first = std::fs::File::create(dir.path().join("0")).and_then(|_| {
                (1..1000).try_fold(Vec::new(), |mut held, i| {
                    held.push(std::fs::File::create(dir.path().join(i.to_string()))?);
                    Ok::<_, io::Error>(held)
                })
            });
            assert!(first.is_err(), "256 should not hold 1000 files");
            let raised = raise_open_files().unwrap();
            assert_eq!(raised.was, 256);
            assert!(raised.now >= 4096, "{raised:?}");
            let held: Vec<_> = (1000..2000).map(|i| std::fs::File::create(dir.path().join(i.to_string())).unwrap()).collect();
            assert_eq!(held.len(), 1000);
            return;
        }
        let _spawning = crate::spawn_lock::spawning();
        let out = Command::new("sh")
            .arg("-c")
            .arg("ulimit -Sn 256; exec \"$0\" --exact platform::nofile::tests::a_service_started_with_256_holds_a_thousand_files --nocapture")
            .arg(std::env::current_exe().unwrap())
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    }
}
