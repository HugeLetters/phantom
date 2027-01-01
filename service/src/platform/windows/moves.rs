//! Paths as Windows' own calls take them, renames that never replace, and folders flushed.

use std::cell::Cell;
use std::fs::OpenOptions;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Component, Path, Prefix};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_APPEND_DATA, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, MOVEFILE_WRITE_THROUGH, MoveFileExW,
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

/// `text` as it is, ended by a zero: for the calls that take no `\\?\`.
pub(super) fn zero_ended(text: &Path) -> Vec<u16> {
    text.as_os_str().encode_wide().chain([0]).collect()
}

/// The tests' drive with no exclusive rename (`unix.rs`): while it's set, [`rename_excl`] fails as one would.
#[cfg(test)]
pub static NO_EXCLUSIVE_RENAME: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Renames `from` to `to` only if nothing is at `to`: NTFS looks and moves in one step. A name that differs from its own
/// only by case is free, as `to` is then the file itself. On another drive it fails ([`super::super::Why::OtherDrive`]):
/// Windows would copy only if asked to. Returns once it's on the drive (`MOVEFILE_WRITE_THROUGH`).
pub fn rename_excl(from: &Path, to: &Path) -> io::Result<()> {
    can()?;
    rename(from, to)
}

/// [`rename_excl`] for a caller that copies what can't be renamed: what's in use fails at once.
pub fn rename_at_once(from: &Path, to: &Path) -> io::Result<()> {
    can()?;
    try_rename(from, to)
}

fn can() -> io::Result<()> {
    #[cfg(test)]
    if NO_EXCLUSIVE_RENAME.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(io::Error::from_raw_os_error(windows_sys::Win32::Foundation::ERROR_NOT_SUPPORTED as i32));
    }
    Ok(())
}

/// How long the renames of one operation wait in all for what's in use: as long as Go's own tools do for one, and a tenth
/// of what a stop of the service allows with no item moved.
const PATIENCE: Duration = Duration::from_secs(2);

thread_local! {
    /// When a rename on this thread last found something in use, and how long they had waited by then. An operation runs on
    /// one thread, its renames one right after the other: one more than a second later is taken for another operation's.
    static WAITED: Cell<Option<(Instant, Duration)>> = const { Cell::new(None) };
}

/// Renames `from` to `to`, never over anything. A file held by a program that lets no other rename it, or a folder with
/// any file in it open, is tried again while the operation has [`PATIENCE`]: an antivirus and Phantom's own looks hold one
/// for a moment, and Windows tells nobody when it's let go of. One still in use then fails as Windows says it: of a folder,
/// only that access is denied.
pub(super) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    patiently(|| try_rename(from, to), |e| in_use(e, from, to))
}

/// Does `what`, again while it fails with what `in_use` says is something in use, as long as the operation has [`PATIENCE`].
fn patiently(what: impl Fn() -> io::Result<()>, in_use: impl Fn(&io::Error) -> bool) -> io::Result<()> {
    let before = WAITED.get().filter(|(last, _)| last.elapsed() < Duration::from_secs(1)).map_or(Duration::ZERO, |(_, waited)| waited);
    let (began, mut pause) = (Instant::now(), Duration::from_millis(1));
    loop {
        let Err(e) = what() else { return Ok(()) };
        if !in_use(&e) {
            return Err(e);
        }
        let waited = before + began.elapsed();
        WAITED.set(Some((Instant::now(), waited)));
        if waited >= PATIENCE {
            return Err(e);
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(50));
    }
}

fn try_rename(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (wide(from)?, wide(to)?);
    // SAFETY: two paths that end in a zero and live through the call.
    match unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) } {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}
/// Whether renaming `from` to `to` failed, as `e`, because something is in use. A folder with an open file in it is refused
/// as one this user may not rename is, so what's left is that they may: take it from where it is, and put one where it goes.
fn in_use(e: &io::Error, from: &Path, to: &Path) -> bool {
    let may = |folder: &Path, what| {
        let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
        OpenOptions::new().access_mode(what).custom_flags(flags).open(folder).is_ok()
    };
    match e.raw_os_error().map(|code| code as u32) {
        Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION) => true,
        Some(ERROR_ACCESS_DENIED) => {
            let folder = std::fs::symlink_metadata(from).is_ok_and(|m| m.is_dir());
            folder && may(from, DELETE) && to.parent().is_some_and(|parent| may(parent, FILE_APPEND_DATA))
        }
        _ => false,
    }
}

/// Moves the file or folder `from` to `to`, on the same drive, never over anything at `to`: every drive Phantom
/// takes here can, even as a test has [`rename_excl`] fail.
pub fn put(from: &Path, to: &Path) -> io::Result<()> {
    rename(from, to)
}

/// Has the name the file at `path` was just given be on the drive (`FlushFileBuffers` on the file, which Windows documents to
/// write all there is of it and have the drive keep it, as it doesn't of a folder). One a program lets no other write is
/// waited for as [`rename`] waits, then fails.
pub fn sync_name(path: &Path) -> io::Result<()> {
    let flush = || OpenOptions::new().access_mode(FILE_APPEND_DATA).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path)?.sync_all();
    patiently(flush, |e| e.raw_os_error().is_some_and(|code| matches!(code as u32, ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)))
}

/// Flushes `dir`'s entries to the drive (`FlushFileBuffers` on the folder), as `fsync` of it does on Unix.
///
/// NTFS writes what's made, renamed and deleted to its log, in order, and a crash keeps a beginning of that order: so
/// nothing is ever half there, and what's lost is only the latest. This asks for the log to be on the drive now. Windows
/// documents that for files and volumes, not for folders: that NTFS does it for a folder too is shown by
/// `a_new_name_outlives_a_power_cut`, on a drive made of a file. A Move to another drive, which erases the originals next,
/// asks it of each file as well ([`sync_name`]).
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
