//! `service.log`'s cap, as `unix.rs` has it: the full log renamed, and a new one in its place.
//!
//! Windows has no `dup2`: the new file is a new handle, which `SetStdHandle` makes stderr. What's writing at that moment
//! still has the old handle, so it's closed only at the next rotation: closed at once, its number could be another file's
//! by the time of the write.

use std::fs::{self as std_fs, File, OpenOptions};
use std::io;
use std::mem::ManuallyDrop;
use std::os::windows::io::{FromRawHandle, IntoRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_DISK, GetFileType};
use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};

use super::fs::{self, MetadataExt};

/// The log before this one, while something may still write to it.
static RETIRED: Mutex<Option<OwnedHandle>> = Mutex::new(None);

/// Rotates `log`, if it's the file stderr writes to and has reached `cap`: true when it did.
pub fn rotate_stderr(log: &Path, cap: u64) -> io::Result<bool> {
    // SAFETY: takes nothing but which.
    let (err, out) = unsafe { (GetStdHandle(STD_ERROR_HANDLE), GetStdHandle(STD_OUTPUT_HANDLE)) };
    // SAFETY: stderr's handle or none, only asked what it is.
    if err.is_null() || unsafe { GetFileType(err) } != FILE_TYPE_DISK {
        return Ok(false);
    }
    // SAFETY: open for as long as it's stderr, and not closed here.
    let now = ManuallyDrop::new(unsafe { File::from_raw_handle(err) });
    let Some(new) = rotate_if_full(log, cap, &now)? else { return Ok(false) };
    let new = new.into_raw_handle();
    // SAFETY: an open handle, stderr's from here on.
    unsafe {
        SetStdHandle(STD_ERROR_HANDLE, new);
        // Stdout is the same handle where the client started the service, and would be left closed.
        if out == err {
            SetStdHandle(STD_OUTPUT_HANDLE, new);
        }
    }
    // SAFETY: neither stderr's nor stdout's any more.
    let old = unsafe { OwnedHandle::from_raw_handle(err) };
    *RETIRED.lock().unwrap_or_else(|e| e.into_inner()) = Some(old);
    Ok(true)
}

/// The rotated file's name: `service.log.1`, the one before the current log.
fn rotated(log: &Path) -> PathBuf {
    let mut name = log.as_os_str().to_owned();
    name.push(".1");
    name.into()
}

/// Rotates `log` if it's the file open as `now` and has reached `cap`: the new one, to write to from then on.
fn rotate_if_full(log: &Path, cap: u64, now: &File) -> io::Result<Option<File>> {
    if now.metadata()?.len() < cap {
        return Ok(None);
    }
    // Not the data dir's log (a test's own file), or already moved by another process.
    let Ok(at_path) = fs::metadata(log) else { return Ok(None) };
    let open = fs::opened(now)?;
    if (at_path.dev(), at_path.ino()) != (open.dev(), open.ino()) {
        return Ok(None);
    }
    // The new file first: if it can't be made, the log keeps growing as before.
    let new = rotated(log).with_extension("new");
    let next = OpenOptions::new().create(true).append(true).open(&new)?;
    // The one replaced below takes no more room only once it's let go of.
    drop(RETIRED.lock().unwrap_or_else(|e| e.into_inner()).take());
    std_fs::rename(log, rotated(log))?;
    // With no file at its path the log would never be rotated again: it goes back, and the next check tries.
    std_fs::rename(new, log).inspect_err(|_| _ = std_fs::rename(rotated(log), log))?;
    Ok(Some(next))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn append(log: &Path) -> File {
        OpenOptions::new().create(true).append(true).open(log).unwrap()
    }

    #[test]
    fn a_full_log_becomes_the_rotated_one_while_it_is_still_open() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("service.log");
        let mut out = append(&log);
        out.write_all(b"0123456789").unwrap();
        assert!(rotate_if_full(&log, 11, &out).unwrap().is_none(), "below the cap: nothing moves");
        assert!(!rotated(&log).exists());

        let mut next = rotate_if_full(&log, 10, &out).unwrap().expect("rotated");
        // What was writing as it rotated still ends up in the old one.
        out.write_all(b"late").unwrap();
        next.write_all(b"new").unwrap();
        assert_eq!(std_fs::read(rotated(&log)).unwrap(), b"0123456789late");
        assert_eq!(std_fs::read(&log).unwrap(), b"new");

        // Another rotation replaces the rotated file, still open or not: only one is kept.
        next.write_all(b"1234567").unwrap();
        assert!(rotate_if_full(&log, 10, &next).unwrap().is_some());
        assert_eq!(std_fs::read(rotated(&log)).unwrap(), b"new1234567");
        assert_eq!(std_fs::read_dir(dir.path()).unwrap().count(), 2, "no stray file");
    }

    #[test]
    fn a_rotation_that_fails_halfway_is_tried_again() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("service.log");
        let mut out = append(&log);
        out.write_all(b"0123456789").unwrap();
        // The new file held by a program that lets it be read and written, not renamed.
        let held = OpenOptions::new().append(true).create(true).share_mode(1 | 2).open(dir.path().join("service.log.new")).unwrap();
        assert!(rotate_if_full(&log, 10, &out).is_err());
        assert_eq!(std_fs::read(&log).unwrap(), b"0123456789", "the log is back");
        drop(held);
        assert!(rotate_if_full(&log, 10, &out).unwrap().is_some());
        assert_eq!(std_fs::read(rotated(&log)).unwrap(), b"0123456789");
    }

    #[test]
    fn a_file_that_isnt_the_log_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("service.log");
        let mut own = append(&dir.path().join("own.log"));
        own.write_all(b"0123456789").unwrap();
        // No service.log at all, then one that is another file.
        assert!(rotate_if_full(&log, 1, &own).unwrap().is_none());
        append(&log);
        assert!(rotate_if_full(&log, 1, &own).unwrap().is_none());
        assert!(!rotated(&log).exists());
    }

    /// Stderr itself: what's written after a rotation is in the new file, and stdout, the same handle, follows.
    #[test]
    fn stderr_and_stdout_follow_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("service.log");
        let handle = append(&log).into_raw_handle();
        // SAFETY: an open handle of our own; the test has its process to itself.
        let before = unsafe {
            let before = (GetStdHandle(STD_ERROR_HANDLE), GetStdHandle(STD_OUTPUT_HANDLE));
            SetStdHandle(STD_ERROR_HANDLE, handle);
            SetStdHandle(STD_OUTPUT_HANDLE, handle);
            before
        };
        for n in 0..5 {
            io::stderr().write_all(format!("err {n}").as_bytes()).unwrap();
            assert!(rotate_stderr(&log, 1).unwrap(), "rotation {n}");
            assert_eq!(std_fs::read(rotated(&log)).unwrap(), format!("err {n}").as_bytes());
        }
        io::stderr().write_all(b"after").unwrap();
        // SAFETY: takes nothing but which, and the handles stderr and stdout had.
        let same = unsafe {
            let same = GetStdHandle(STD_ERROR_HANDLE) == GetStdHandle(STD_OUTPUT_HANDLE);
            SetStdHandle(STD_ERROR_HANDLE, before.0);
            SetStdHandle(STD_OUTPUT_HANDLE, before.1);
            same
        };
        assert!(same, "stdout isn't left on a closed handle");
        assert_eq!(std_fs::read(&log).unwrap(), b"after");
    }
}
