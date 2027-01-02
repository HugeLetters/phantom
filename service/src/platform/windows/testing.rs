//! What the tests ask of Windows in place of Unix's modes and descriptors.

use std::fs::File;
use std::io;
use std::mem::ManuallyDrop;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_DISK, GetFileType};

use super::fs::{MetadataExt, opened};

/// Gives what's at `path` rights as near as Windows has to Unix's `mode`. A file that may not be written is read-only. In a
/// folder that may not be written nothing can be made or removed; what's in one that may not be read can't be either,
/// which Unix gets by closing the way through it.
pub fn set_mode(path: impl AsRef<Path>, mode: u32) -> io::Result<()> {
    let path = path.as_ref();
    let me = format!(r"{}\{}", std::env::var("USERDOMAIN").unwrap(), std::env::var("USERNAME").unwrap());
    let icacls = |args: &[&str]| {
        let done = Command::new("icacls").arg(path).args(args).output()?;
        if done.status.success() { Ok(()) } else { Err(io::Error::other(format!("{done:?}"))) }
    };
    icacls(&["/remove:d", &me])?;
    let mut now = std::fs::symlink_metadata(path)?;
    let (reads, writes) = (mode & 0o400 != 0, mode & 0o200 != 0);
    if now.is_file() {
        let mut permissions = now.permissions();
        permissions.set_readonly(!writes);
        std::fs::set_permissions(path, permissions)?;
        now = std::fs::symlink_metadata(path)?;
    }
    match (reads, writes) {
        (false, _) if now.is_dir() => icacls(&["/deny", &format!("{me}:(OI)(CI)(RX,W)")]),
        (false, _) => icacls(&["/deny", &format!("{me}:(RX,W)")]),
        (true, false) if now.is_dir() => icacls(&["/deny", &format!("{me}:(WD,AD,DC)")]),
        _ => Ok(()),
    }
}

/// Makes `link` a symbolic link to `to`, a file, a folder or nothing: Windows has one for files and one for folders.
pub fn symlink(to: impl AsRef<Path>, link: impl AsRef<Path>) -> io::Result<()> {
    match to.as_ref().is_dir() {
        true => std::os::windows::fs::symlink_dir(to, link),
        false => std::os::windows::fs::symlink_file(to, link),
    }
}

/// The folder at `path`, on a drive of this computer's, by the share Windows has of each for administrators, as CI's user is.
pub fn shared(path: &Path) -> String {
    format!(r"\\localhost\{}", path.to_str().unwrap().replacen(':', "$", 1))
}

/// A folder of this computer's shared under a name of its own, until it's dropped.
pub struct Share {
    name: String,
    of: PathBuf,
}

impl Share {
    pub fn new(of: &Path, name: &str) -> Self {
        let share = Self { name: format!("phantom-{name}-{}", std::process::id()), of: of.to_owned() };
        share.comes();
        share
    }

    pub fn path(&self) -> PathBuf {
        PathBuf::from(format!(r"\\localhost\{}", self.name))
    }

    /// Shares it, and waits till it can be read there.
    pub fn comes(&self) {
        let what = format!("{}={}", self.name, self.of.display());
        let out = Command::new("net").args(["share", &what, &format!("/grant:{},FULL", std::env::var("USERNAME").unwrap())]).output();
        let (out, began) = (out.unwrap(), Instant::now());
        assert!(out.status.success(), "{out:?}");
        while let Err(e) = std::fs::read_dir(self.path()) {
            assert!(began.elapsed() < Duration::from_secs(20), "{e}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// As its server goes away: with what's open in it.
    pub fn goes(&self) {
        let out = Command::new("net").args(["share", &self.name, "/delete", "/y"]).output().unwrap();
        assert!(out.status.success(), "{out:?}");
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        let _ = Command::new("net").args(["share", &self.name, "/delete", "/y"]).output();
    }
}

/// Lets a test take the folder `at` away, as a drive taken out goes, while files in it are open. Windows renames no folder
/// with an open file in it, so `at` is made a link to a folder beside it, and the link is renamed. Nothing where `at`, or
/// what it led to before, is there already.
pub fn removable(at: &Path) {
    let on = at.with_extension("drive");
    if on.exists() || std::fs::symlink_metadata(at).is_ok() {
        return;
    }
    std::fs::create_dir_all(&on).unwrap();
    std::os::windows::fs::symlink_dir(&on, at).unwrap();
}

/// What tells `file`'s handle from the process's others, in [`open_handles`].
pub fn handle_number(file: &File) -> usize {
    file.as_raw_handle() as usize
}

/// Every handle this process has open to a file on a drive, and the drive and number of the file each is of.
pub fn open_handles() -> Vec<(usize, (u64, u64))> {
    // Handles are multiples of 4, the low ones first.
    let of = |n: usize| {
        let handle = n as std::os::windows::io::RawHandle;
        // SAFETY: fails on a number that isn't open.
        if unsafe { GetFileType(handle) } != FILE_TYPE_DISK {
            return None;
        }
        // SAFETY: only asked about, and never closed here. One closed meanwhile fails, as does one that's no file.
        let file = ManuallyDrop::new(unsafe { File::from_raw_handle(handle) });
        opened(&file).ok().map(|m| (n, (m.dev(), m.ino())))
    };
    (4..40_000).step_by(4).filter_map(of).collect()
}
