//! Paths as Windows' own calls take them, renames that never replace, and folders flushed.

use std::fs::OpenOptions;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Component, Path, Prefix};

use windows_sys::Win32::Storage::FileSystem::{
    FILE_APPEND_DATA, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

/// `path` for a call of Windows', as long as it likes: read as std reads it (`std::path::absolute`), then written `\\?\`,
/// which lifts the limit of 260 characters, as std's own calls do.
pub(super) fn wide(path: &Path) -> io::Result<Vec<u16>> {
    let whole = std::path::absolute(path)?;
    let (starts, from) = match whole.components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::Disk(_) => (r"\\?\", 0),
            // `\\server\share` is `\\?\UNC\server\share`.
            Prefix::UNC(..) => (r"\\?\UNC", 1),
            _ => ("", 0),
        },
        _ => ("", 0),
    };
    let rest: Vec<u16> = whole.as_os_str().encode_wide().skip(from).collect();
    if rest.contains(&0) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "a path with a zero in it"));
    }
    Ok(starts.encode_utf16().chain(rest).chain([0]).collect())
}

/// The tests' drive with no exclusive rename (`unix.rs`): while it's set, [`rename_excl`] fails as one would.
#[cfg(test)]
pub static NO_EXCLUSIVE_RENAME: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Renames `from` to `to` only if nothing is at `to`: NTFS looks and moves in one step. A name that differs from its own
/// only by case is free, as `to` is then the file itself. On another drive it fails ([`super::super::Why::OtherDrive`]):
/// Windows would copy only if asked to. Returns once it's on the drive (`MOVEFILE_WRITE_THROUGH`).
pub fn rename_excl(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(test)]
    if NO_EXCLUSIVE_RENAME.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(io::Error::from_raw_os_error(windows_sys::Win32::Foundation::ERROR_NOT_SUPPORTED as i32));
    }
    rename(from, to)
}

fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (wide(from)?, wide(to)?);
    // SAFETY: two paths that end in a zero and live through the call.
    match unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) } {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

/// Moves the file or folder `from` to `to`, on the same drive, never over anything at `to`: every drive Phantom
/// takes here can, even as a test has [`rename_excl`] fail.
pub fn put(from: &Path, to: &Path) -> io::Result<()> {
    rename(from, to)
}

/// Flushes `dir`'s entries to the drive (`FlushFileBuffers` on the folder), as `fsync` of it does on Unix.
///
/// NTFS writes what's made, renamed and deleted to its log, in order, and a crash keeps a beginning of that order: so
/// nothing is ever half there, and what's lost is only the latest. This asks for the log to be on the drive now. Windows
/// documents that for files and volumes, not for folders: that NTFS does it for a folder too isn't proven here (no test
/// cuts the power). Without it, what a crash could lose is the last seconds of renames. Within one drive that loses no
/// file's bytes, each flushed on its own first. For a Move between two drives that's unproven: Microsoft documents
/// flushing for files and volumes, not for a folder's entries.
pub fn sync_dir(dir: &Path) -> io::Result<()> {
    flush(dir, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
}

/// [`sync_dir`] of a folder of Phantom's own data, which the person may have made a link to another: through it.
pub fn sync_own_dir(dir: &Path) -> io::Result<()> {
    flush(dir, FILE_FLAG_BACKUP_SEMANTICS)
}

fn flush(dir: &Path, flags: u32) -> io::Result<()> {
    // A flush needs write or append access (`NtFlushBuffersFileEx`). Append, on a folder the right to make one in it, is
    // all the top of `C:` gives a plain user.
    let dir = OpenOptions::new().access_mode(FILE_APPEND_DATA).custom_flags(flags).open(dir)?;
    if !dir.metadata()?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    dir.sync_all()
}
