//! Linux: an inhibitor for keeping awake, the FreeDesktop trash, and plain POSIX calls.

use std::ffi::CString;
use std::mem::ManuallyDrop;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use proto::KeptWhy;

use super::{Fs, Hold, freedesktop};

/// A held inhibitor (systemd's, or the desktop's screen saver's). Only [`release`] lets it go: one
/// dropped is held until the process ends, as on macOS.
pub struct Assertion(ManuallyDrop<keepawake::KeepAwake>);

/// Both of logind's block locks, then the `idle` one alone.
pub const HOLDS: &[Hold] = &[Hold::Sleep, Hold::Idle];

/// Holds off idle sleep under `name`, through `keepawake`: logind's `idle` block lock, and its
/// `sleep` one for [`Hold::Sleep`].
pub fn prevent_idle_sleep(name: &str, hold: Hold) -> Result<Assertion> {
    let sleep = match hold {
        Hold::Sleep => true,
        Hold::Idle => false,
    };
    let held = keepawake::Builder::default().idle(true).sleep(sleep).reason(name).app_name("Phantom").create().context("keepawake")?;
    Ok(Assertion(ManuallyDrop::new(held)))
}

/// Releases `assertion`: `keepawake` lets its locks go when dropped.
pub fn release(assertion: Assertion) -> Result<()> {
    drop(ManuallyDrop::into_inner(assertion.0));
    Ok(())
}

/// The file system `folder` is on, through `statvfs`, or `None` when it can't be reached. Linux's
/// has no mount point: it's the highest folder above `folder`'s real path on the same device.
pub fn disk(folder: &Path) -> Option<Fs> {
    let path = CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut fs: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `path` is a C string that lives through the call, and `fs` is a place for the answer.
    if unsafe { libc::statvfs(path.as_ptr(), &mut fs) } != 0 {
        return None;
    }
    let real = std::fs::canonicalize(folder).ok()?;
    let dev = std::fs::metadata(&real).ok()?.dev();
    let mount = real.ancestors().take_while(|a| std::fs::metadata(a).is_ok_and(|m| m.dev() == dev)).last()?.to_path_buf();
    let fsid = fs.f_fsid as u64;
    Some(Fs { mount, fsid: [fsid as i32, (fsid >> 32) as i32], free_bytes: (fs.f_bavail as u64).saturating_mul(fs.f_frsize as u64) })
}

/// The kind of file system `path` is on, named as macOS's `statfs` would (`ext4` for ext2–4 alike,
/// which share a magic number), from Linux's `statfs` magic number; `None` when it can't be reached,
/// or one not named here.
pub fn fs_kind(path: &Path) -> Option<String> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut fs: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: `path` is a C string that lives through the call, and `fs` is a place for the answer.
    if unsafe { libc::statfs(path.as_ptr(), &mut fs) } != 0 {
        return None;
    }
    let name = match fs.f_type as u64 {
        0xEF53 => "ext4",
        0x0102_1994 => "tmpfs",
        0x9123_683E => "btrfs",
        0x5846_5342 => "xfs",
        0x4d44 => "msdos",
        0x2011_BAB0 => "exfat",
        0x482b | 0x4244 => "hfs",
        _ => return None,
    };
    Some(name.to_owned())
}

/// How coarse the modified times of the file system `path` is on are ([`fs_kind`]): a write within
/// this of the last can leave a file's time as it was. Where the file system keeps nanoseconds
/// (ext4, tmpfs, Btrfs, XFS) the kernel stamps them from a coarse clock, as fine as its tick
/// ([`clock_grain`]); ext2 and ext3, which may keep seconds, a second; HFS+ a second; FAT two, exFAT's
/// finer field isn't relied on, and any other, or one that can't be reached, two.
pub fn tick(path: &Path) -> std::time::Duration {
    use std::time::Duration;
    match fs_kind(path).as_deref() {
        // ext2 to ext4 share a magic number: the mount says which.
        Some("ext4") if matches!(super::mounts::fs_type(path).as_deref(), Some("ext2" | "ext3")) => Duration::from_secs(1),
        Some("ext4" | "tmpfs" | "btrfs" | "xfs") => clock_grain(),
        Some("hfs") => Duration::from_secs(1),
        Some(_) | None => Duration::from_secs(2),
    }
}

/// The resolution of the clock the kernel stamps a file's times from (`CLOCK_REALTIME_COARSE`, one
/// timer tick, 1 to 10 ms), so two writes within it may leave the same time.
fn clock_grain() -> std::time::Duration {
    let mut res = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `res` is a place for the answer.
    if unsafe { libc::clock_getres(libc::CLOCK_REALTIME_COARSE, &mut res) } != 0 {
        return std::time::Duration::from_millis(10);
    }
    std::time::Duration::new(res.tv_sec as u64, res.tv_nsec as u32)
}

/// inotify's kinds are exact: a removal is a removal and a write is a write.
pub const FOLDED_EVENTS: bool = false;

/// Linux has no Local Network privacy.
pub const LOCAL_NETWORK_PRIVACY: bool = false;

/// Nothing the volume says of itself: a disk's free space is `statvfs`'s and its name its mount's.
pub fn volume(_folder: &Path) -> (Option<u64>, Option<String>) {
    (None, None)
}

/// Moves `path` to the FreeDesktop trash (`trash`: the home trash, or the `.Trash-<uid>` at the top
/// of the drive it's on), only to one on its own drive: one the crate would copy it to, from
/// another drive, is refused as a drive with no Trash ([`freedesktop`]). Where it went: the
/// item in the trash that is the file that was at `path`, by device and inode, which the trash's
/// rename keeps; `None` if none is (its list can't be read).
pub fn trash(path: &Path) -> Result<Option<PathBuf>, KeptWhy> {
    let failed = |e: trash::Error| KeptWhy::Failed { detail: e.to_string() };
    let was = std::fs::symlink_metadata(path).ok().map(|m| (m.dev(), m.ino()));
    freedesktop::guarded(path, freedesktop::look, || trash::delete(path).map_err(failed))?;
    let (Some(was), Ok(items)) = (was, trash::os_limited::list()) else { return Ok(None) };
    Ok(freedesktop::went_to(items.iter().map(|i| Path::new(&i.id)), was))
}

/// An item put back out of the trash: its `.trashinfo` goes ([`freedesktop::untrashed`]).
pub fn untrashed(in_trash: &Path) {
    freedesktop::untrashed(in_trash);
}

/// Renames `from` to `to` only if nothing is at `to` (`renameat2` with `RENAME_NOREPLACE`): the
/// check and the move are one step.
pub fn rename_excl(from: &Path, to: &Path) -> std::io::Result<()> {
    let (from, to) = (super::unix::c_path(from)?, super::unix::c_path(to)?);
    // SAFETY: two NUL-terminated paths that live through the call, relative to the working folder.
    match unsafe { libc::renameat2(libc::AT_FDCWD, from.as_ptr(), libc::AT_FDCWD, to.as_ptr(), libc::RENAME_NOREPLACE) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

/// No `F_FULLFSYNC` on Linux: its `fsync`, which the caller falls back to, flushes to the drive.
pub(super) fn full_fsync(_dir: &std::fs::File) -> bool {
    false
}

pub(super) use super::names::cases_by_looking as cases;

/// The largest file the drive of `folder` holds: Linux doesn't say reliably, so by its kind, FAT's 4 GiB less a byte.
pub(super) fn largest_file(folder: &Path) -> Option<u64> {
    (fs_kind(folder).as_deref() == Some("msdos")).then_some(u64::from(u32::MAX))
}

pub(super) fn windows_names(folder: &Path) -> bool {
    fs_kind(folder).is_some_and(|kind| ["msdos", "exfat"].contains(&kind.as_str()))
}

/// `name` as it is: Linux's drives tell Unicode's forms apart, and the service has no table of them
/// without Foundation.
pub(super) fn composed(name: &str) -> String {
    name.to_owned()
}
/// A FreeDesktop home trash of a test's own: `XDG_DATA_HOME` points into a temp dir while it's
/// held, and the files the test trashes go in [`Sandbox::files`], in that same temp dir, so on the
/// same drive: the `trash` crate then takes them to that home trash, never to the user's.
#[cfg(test)]
pub mod sandbox {
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, MutexGuard};

    pub struct Sandbox {
        dir: tempfile::TempDir,
        previous: Option<std::ffi::OsString>,
        _one: MutexGuard<'static, ()>,
    }

    /// One sandbox at a time in a process: `XDG_DATA_HOME` is the process's.
    pub fn sandbox() -> Sandbox {
        static ONE: Mutex<()> = Mutex::new(());
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("data")).unwrap();
        std::fs::create_dir_all(dir.path().join("files")).unwrap();
        let previous = std::env::var_os("XDG_DATA_HOME");
        // SAFETY: nextest runs each test in a process of its own, and the tests that trash hold `ONE`.
        unsafe { std::env::set_var("XDG_DATA_HOME", dir.path().join("data")) };
        Sandbox { dir, previous, _one: one }
    }

    impl Sandbox {
        /// Where the test's files go.
        pub fn files(&self) -> PathBuf {
            self.dir.path().join("files")
        }

        /// The home trash: where everything the test trashes goes.
        pub fn trash(&self) -> PathBuf {
            self.dir.path().join("data").join("Trash")
        }

        /// Whether the trash lists an item at `in_trash`, with `original` as the path it had.
        pub fn lists(&self, in_trash: &Path, original: &Path) -> bool {
            assert!(in_trash.starts_with(self.trash()), "{} is in the test's trash", in_trash.display());
            let items = trash::os_limited::list().unwrap();
            items
                .iter()
                .any(|i| i.original_path() == original && super::freedesktop::in_trash(Path::new(&i.id)).as_deref() == Some(in_trash))
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            // SAFETY: as in `sandbox`, `ONE` still held.
            unsafe {
                match self.previous.take() {
                    Some(v) => std::env::set_var("XDG_DATA_HOME", v),
                    None => std::env::remove_var("XDG_DATA_HOME"),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where an item went is the one listed with the trashed file's device and inode, or none: never
    /// another item, such as an older one deleted from the same path.
    #[test]
    fn where_an_item_went_is_the_one_with_its_device_and_inode_or_none() {
        let sandbox = sandbox::sandbox();
        let file = sandbox.files().join("a.bin");
        std::fs::write(&file, b"old").unwrap();
        let to = trash(&file).unwrap().expect("the trash lists it");
        assert!(to.starts_with(sandbox.trash()), "{} went to the test's trash", to.display());
        let other = sandbox.files().join("b.bin");
        std::fs::write(&other, b"other").unwrap();
        let infos: Vec<PathBuf> = trash::os_limited::list().unwrap().into_iter().map(|i| PathBuf::from(i.id)).collect();
        let at = |p: &Path| std::fs::symlink_metadata(p).map(|m| (m.dev(), m.ino())).unwrap();
        assert_eq!(freedesktop::went_to(infos.iter().map(PathBuf::as_path), at(&to)), Some(to.clone()));
        assert_eq!(freedesktop::went_to(infos.iter().map(PathBuf::as_path), at(&other)), None, "no item is that file");
    }
}
