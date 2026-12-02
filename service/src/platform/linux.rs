//! Linux: an inhibitor for keeping awake, the FreeDesktop trash, and plain POSIX calls. Linux isn't
//! a platform Phantom ships for: this is what lets the workspace build and its tests run there.

use std::ffi::{CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use proto::KeptWhy;

use super::Fs;

/// A held inhibitor (systemd's, or the desktop's screen saver's): released when dropped, and when
/// the process ends.
pub struct Assertion(#[allow(dead_code)] keepawake::KeepAwake);

/// Holds off idle sleep under `name`, through `keepawake`. It asks logind for two block locks,
/// `idle` and `sleep`: GNOME suspends an idle laptop itself and honors only the second. logind may
/// refuse `sleep` (polkit's default varies by machine; on the laptop, to a caller outside a local
/// session, a service started over ssh, with `InteractiveAuthorizationRequired`): then the `idle`
/// lock alone is taken, as before, rather than none.
pub fn prevent_idle_sleep(name: &str) -> Result<Assertion> {
    prevent_with(|sleep| {
        let held = keepawake::Builder::default().idle(true).sleep(sleep).reason(name).app_name("Phantom").create()?;
        Ok(Assertion(held))
    })
}

/// Asks `create` for a hold with sleep, and for one without when that is refused. The seam for tests.
fn prevent_with<T>(create: impl Fn(bool) -> Result<T>) -> Result<T> {
    create(true)
        .or_else(|e| {
            tracing::warn!(error = %format!("{e:#}"), "logind refused the sleep lock; holding off idle sleep only");
            create(false)
        })
        .context("keepawake")
}

/// Releases `assertion`: dropping it does.
pub fn release(assertion: Assertion) -> Result<()> {
    drop(assertion);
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

/// No Finder: no figures of its own, so a disk's free space is `statvfs`'s and its name its mount's.
pub fn finder(_folder: &Path) -> (Option<u64>, Option<String>) {
    (None, None)
}

/// Moves `path` to the FreeDesktop trash (`trash`: the home trash, or the `.Trash-<uid>` at the top
/// of the drive it's on), only to one on its own drive: one the crate would copy it to, from
/// another drive, is refused as a drive with no Trash ([`super::freedesktop`]). Where it went: the
/// item in the trash that is the file that was at `path`, by device and inode, which the trash's
/// rename keeps; `None` if none is (its list can't be read).
pub fn trash(path: &Path) -> Result<Option<PathBuf>, KeptWhy> {
    let failed = |e: trash::Error| KeptWhy::Failed { detail: e.to_string() };
    let was = std::fs::symlink_metadata(path).ok().map(|m| (m.dev(), m.ino()));
    super::freedesktop::guarded(path, super::freedesktop::look, || trash::delete(path).map_err(failed))?;
    let (Some(was), Ok(items)) = (was, trash::os_limited::list()) else { return Ok(None) };
    Ok(went_to(items.iter().map(|i| Path::new(&i.id)), was))
}

/// Of the items the `.trashinfo` files at `infos` are about, the one whose device and inode are
/// `was`. Every listed item is looked at, not only those listed with the path it had: a
/// `.Trash-<uid>` may record that path otherwise than as it was given.
fn went_to<'a>(infos: impl IntoIterator<Item = &'a Path>, was: (u64, u64)) -> Option<PathBuf> {
    let is = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| (m.dev(), m.ino()) == was);
    infos.into_iter().filter_map(in_trash).find(|p| is(p))
}

/// The item a `.trashinfo` file at `info` (`<trash>/info/<name>.trashinfo`) is about:
/// `<trash>/files/<name>`.
fn in_trash(info: &Path) -> Option<PathBuf> {
    let name = info.file_name()?.as_bytes().strip_suffix(b".trashinfo")?;
    Some(info.parent()?.parent()?.join("files").join(std::ffi::OsStr::from_bytes(name)))
}

/// Where the item at `in_trash` (`<trash>/files/<name>`) is listed: `<trash>/info/<name>.trashinfo`.
/// `None` if `in_trash` isn't in a trash's `files` folder.
fn info_of(in_trash: &Path) -> Option<PathBuf> {
    let (files, name) = (in_trash.parent()?, in_trash.file_name()?);
    let trash = files.parent().filter(|_| files.file_name() == Some(std::ffi::OsStr::new("files")))?;
    let mut info = name.to_owned();
    info.push(".trashinfo");
    Some(trash.join("info").join(info))
}

/// An item at `in_trash` (`<trash>/files/<name>`) was put back out of the trash: its
/// `<trash>/info/<name>.trashinfo` goes, so the trash doesn't list it any longer. An undo that
/// can't finish writes it again ([`retrashed`]).
pub fn untrashed(in_trash: &Path) {
    if let Some(info) = info_of(in_trash) {
        let _ = std::fs::remove_file(info);
    }
}

/// What an undo that can't finish put back from `original` went back to the trash at `in_trash`:
/// the trash item it's in is listed again, with a new `.trashinfo` (its path, and now as when it
/// was deleted), so the trash shows it and empties it. That item is `in_trash` itself, or the
/// folder there it's in, when only the torrent's own files of a folder went back
/// (`engine::trash::take_back`): then the first of them writes the folder's. Nothing is written
/// over a `.trashinfo` there.
pub fn retrashed(original: &Path, in_trash: &Path) {
    // The highest folder above that's an item in a trash's `files`, `in_trash` itself at the least.
    let item = in_trash.ancestors().enumerate().filter(|(_, a)| info_of(a).is_some_and(|i| i.parent().is_some_and(Path::is_dir))).last();
    let Some((depth, item)) = item else { return };
    let (Some(info), Some(original)) = (info_of(item), original.ancestors().nth(depth)) else { return };
    let Ok(mut file) = std::fs::OpenOptions::new().write(true).create_new(true).open(&info) else { return };
    let written =
        std::io::Write::write_all(&mut file, format!("[Trash Info]\nPath={}\nDeletionDate={}\n", uri_path(original), now()).as_bytes());
    if written.is_err() {
        drop(file);
        let _ = std::fs::remove_file(info);
    }
}

/// `path` as a `.trashinfo`'s `Path` holds it: each byte other than an unreserved one or `/`
/// percent-encoded.
fn uri_path(path: &Path) -> String {
    path.as_os_str()
        .as_bytes()
        .iter()
        .map(|&b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Now, in local time, as a `.trashinfo`'s `DeletionDate` holds it: `YYYY-MM-DDThh:mm:ss`.
fn now() -> String {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: `time` reads no pointer when given null; `localtime_r` writes only into `tm`.
    unsafe { libc::localtime_r(&libc::time(std::ptr::null_mut()), &mut tm) };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// Renames `from` to `to` only if nothing is at `to` (`renameat2` with `RENAME_NOREPLACE`): the
/// check and the move are one step.
pub fn rename_excl(from: &CStr, to: &CStr) -> std::io::Result<()> {
    // SAFETY: two NUL-terminated paths that live through the call, relative to the working folder.
    match unsafe { libc::renameat2(libc::AT_FDCWD, from.as_ptr(), libc::AT_FDCWD, to.as_ptr(), libc::RENAME_NOREPLACE) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

/// No `F_FULLFSYNC` on Linux: its `fsync`, which the caller falls back to, flushes to the drive.
pub fn full_fsync(_dir: &std::fs::File) -> bool {
    false
}

/// `name` as it is: Linux's drives tell Unicode's forms apart, and the service has no table of them
/// without Foundation.
pub fn normalized(name: &str) -> String {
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
            items.iter().any(|i| i.original_path() == original && super::in_trash(Path::new(&i.id)).as_deref() == Some(in_trash))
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
    use std::cell::RefCell;

    use anyhow::bail;

    use super::*;

    /// What the hold is asked for, in order, answered from `answers` (`true`: granted).
    fn asked(answers: &[bool]) -> (Result<&'static str>, Vec<bool>) {
        let calls = RefCell::new(Vec::new());
        let held = prevent_with(|sleep| {
            let granted = answers[calls.borrow().len()];
            calls.borrow_mut().push(sleep);
            if granted { Ok("held") } else { bail!("refused") }
        });
        (held, calls.into_inner())
    }

    #[test]
    fn the_hold_asks_for_idle_and_sleep_first() {
        let (held, calls) = asked(&[true]);
        assert_eq!(held.unwrap(), "held");
        assert_eq!(calls, [true]);
    }

    #[test]
    fn a_refused_sleep_lock_falls_back_to_idle_alone() {
        let (held, calls) = asked(&[false, true]);
        assert_eq!(held.unwrap(), "held");
        assert_eq!(calls, [true, false]);
    }

    #[test]
    fn both_refused_is_an_error() {
        let (held, calls) = asked(&[false, false]);
        assert!(held.is_err());
        assert_eq!(calls, [true, false]);
    }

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
        assert_eq!(went_to(infos.iter().map(PathBuf::as_path), at(&to)), Some(to.clone()));
        assert_eq!(went_to(infos.iter().map(PathBuf::as_path), at(&other)), None, "no item is that file");
    }
}
