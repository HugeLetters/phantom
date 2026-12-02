//! The size cap of `service.log` (#573): the log is the service's stderr, a file the client opened
//! for append, so the service rotates it itself. When the file grows to [`CAP`] it is renamed to
//! `service.log.1` (replacing the one before) and a new `service.log` takes over fd 2, so what
//! else writes to stderr (a panic) follows. Two files of at most [`CAP`] each, plus one line.
//!
//! Only stderr that is the data dir's `service.log` rotates: a terminal, or a log a test or
//! script chose, is left alone.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The size at which `service.log` is rotated. Info lines are few (a command received isn't
/// logged), so 5 MiB holds weeks of a normal run, and two files bound the log at 10 MiB.
pub(crate) const CAP: u64 = 5 * 1024 * 1024;

/// The rotated file's name: `service.log.1`, the one before the current log.
pub(crate) fn rotated(log: &Path) -> PathBuf {
    let mut name = log.as_os_str().to_owned();
    name.push(".1");
    name.into()
}

/// Rotates `log` if `fd` is that file and has reached `cap`: true when it did.
fn rotate_if_full(log: &Path, cap: u64, fd: BorrowedFd<'_>) -> io::Result<bool> {
    // One fstat, no dup: the common path, a log below the cap, costs this alone.
    let mut open = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: `fd` is open for the call, and fstat fills `open` when it returns 0.
    if unsafe { libc::fstat(fd.as_raw_fd(), open.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fstat succeeded.
    let open = unsafe { open.assume_init() };
    if open.st_mode & libc::S_IFMT != libc::S_IFREG || (open.st_size as u64) < cap {
        return Ok(false);
    }
    // Not the data dir's log (a test's own file), or already moved by another process.
    let Ok(at_path) = fs::metadata(log) else { return Ok(false) };
    if (at_path.dev() as _, at_path.ino() as _) != (open.st_dev, open.st_ino) {
        return Ok(false);
    }
    // The new file first: if it can't be made, the log keeps growing as before.
    let new = OpenOptions::new().create(true).append(true).open(rotated(log).with_extension("new"))?;
    fs::rename(log, rotated(log))?;
    fs::rename(rotated(log).with_extension("new"), log)?;
    // SAFETY: both are open descriptors we own; dup2 replaces `fd`'s target atomically.
    if unsafe { libc::dup2(new.as_raw_fd(), fd.as_raw_fd()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(true)
}

/// Stderr, rotating the data dir's `service.log` first when it is full. For the `tracing`
/// subscriber: one value per event.
pub(crate) struct Stderr;

static ROTATING: Mutex<()> = Mutex::new(());

impl Write for Stderr {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        {
            let _one_at_a_time = ROTATING.lock().unwrap_or_else(|e| e.into_inner());
            // A failed rotation leaves the log as it was: it only keeps growing.
            let _ = rotate_if_full(&proto::files::data_dir().join("service.log"), CAP, io::stderr().as_fd());
        }
        io::stderr().write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        io::stderr().flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    fn append(log: &Path) -> File {
        OpenOptions::new().create(true).append(true).open(log).unwrap()
    }

    #[test]
    fn a_full_log_becomes_the_rotated_one_and_the_descriptor_follows() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("service.log");
        let mut out = append(&log);
        out.write_all(b"0123456789").unwrap();

        // Below the cap: nothing moves.
        assert!(!rotate_if_full(&log, 11, out.as_fd()).unwrap());
        assert!(!rotated(&log).exists());

        assert!(rotate_if_full(&log, 10, out.as_fd()).unwrap());
        assert_eq!(fs::read(rotated(&log)).unwrap(), b"0123456789");
        assert_eq!(fs::read(&log).unwrap(), b"");
        out.write_all(b"new").unwrap();
        assert_eq!(fs::read(&log).unwrap(), b"new");

        // Another rotation replaces the rotated file: only one is kept.
        out.write_all(b"1234567").unwrap();
        assert!(rotate_if_full(&log, 10, out.as_fd()).unwrap());
        assert_eq!(fs::read(rotated(&log)).unwrap(), b"new1234567");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2, "no stray file");
    }

    #[test]
    fn a_file_that_isnt_the_log_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("service.log");
        let mut own = append(&dir.path().join("own.log"));
        own.write_all(b"0123456789").unwrap();
        // No service.log at all, then one that is another file.
        assert!(!rotate_if_full(&log, 1, own.as_fd()).unwrap());
        append(&log);
        assert!(!rotate_if_full(&log, 1, own.as_fd()).unwrap());
        assert!(!rotated(&log).exists());
    }
}
