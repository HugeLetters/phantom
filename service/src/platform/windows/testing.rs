//! What the tests ask of Windows in place of Unix's modes and descriptors.

use std::fs::File;
use std::io;
use std::mem::ManuallyDrop;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::Path;
use std::process::Command;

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

pub fn open_under(at: &Path) -> Vec<String> {
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    let name = at.file_name().unwrap().to_string_lossy().into_owned();
    let named = |n: usize| {
        let mut buf = [0u16; 1024];
        // SAFETY: a buffer of the size told; fails on a number that isn't open.
        let len = unsafe {
            if GetFileType(n as std::os::windows::io::RawHandle) != FILE_TYPE_DISK {
                return None;
            }
            GetFinalPathNameByHandleW(n as std::os::windows::io::RawHandle, buf.as_mut_ptr(), 1024, 0)
        };
        Some(String::from_utf16_lossy(&buf[..(len as usize).min(1024)]))
    };
    (4..65536).step_by(4).filter_map(named).filter(|p| p.contains(&name)).collect()
}
