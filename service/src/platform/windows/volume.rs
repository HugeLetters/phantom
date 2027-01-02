//! The drives: which one a path is on and whether it's there, what it's called, what's free, and what it holds.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    ERROR_BAD_NET_NAME, ERROR_BAD_NETPATH, ERROR_CONNECTION_UNAVAIL, ERROR_DEV_NOT_EXIST, ERROR_FILE_NOT_FOUND, ERROR_INVALID_DRIVE,
    ERROR_NETNAME_DELETED, ERROR_NETWORK_UNREACHABLE, ERROR_NO_NET_OR_BAD_PATH, ERROR_NO_NETWORK, ERROR_NO_SUCH_DEVICE, ERROR_NOT_READY,
    ERROR_PATH_NOT_FOUND, ERROR_UNEXP_NET_ERR,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_CASE_SENSITIVE_INFO, FILE_FLAG_BACKUP_SEMANTICS, FileCaseSensitiveInfo, GetDiskFreeSpaceExW, GetFinalPathNameByHandleW,
    GetVolumeInformationByHandleW, GetVolumeInformationW, GetVolumePathNameW, VOLUME_NAME_DOS,
};

use super::super::{Drive, Figures, Fresh};
use super::moves::wide;

/// What's written in `buffer`, up to its first zero.
pub(super) fn text(buffer: &[u16]) -> OsString {
    OsString::from_wide(buffer.split(|c| *c == 0).next().unwrap_or_default())
}

/// `path` as a person writes it: without the `\\?\` a long one is asked with.
pub(super) fn plain(path: OsString) -> PathBuf {
    let Some(path) = path.to_str() else { return path.into() };
    match (path.strip_prefix(r"\\?\UNC\"), path.strip_prefix(r"\\?\")) {
        (Some(share), _) => PathBuf::from(format!(r"\\{share}")),
        (None, Some(rest)) if rest.as_bytes().get(1) == Some(&b':') => rest.into(),
        _ => path.into(),
    }
}

/// What's at `path`, open for nothing but to be asked about: a folder too, through links.
pub(super) fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new().access_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(path)
}

/// Where the file open as `file` really is, every link on the way followed.
pub(super) fn real(file: &File) -> Option<OsString> {
    let mut buffer = vec![0u16; 512];
    loop {
        // SAFETY: an open handle, and a place of the length told.
        let len =
            unsafe { GetFinalPathNameByHandleW(file.as_raw_handle(), buffer.as_mut_ptr(), buffer.len() as u32, VOLUME_NAME_DOS) } as usize;
        match len {
            0 => return None,
            len if len < buffer.len() => return Some(text(&buffer)),
            // How much room it needs.
            len => buffer.resize(len + 1, 0),
        }
    }
}

/// Where the volume `path` is on is mounted: `D:\`, or a folder. Ends with a `\`, as every call takes it.
pub(super) fn root(path: &Path) -> Option<OsString> {
    let path = wide(path).ok()?;
    let mut buffer = vec![0u16; path.len() + 2];
    // SAFETY: a path that ends in a zero, and a place of the length told; the root is no longer than the path.
    match unsafe { GetVolumePathNameW(path.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32) } {
        0 => None,
        _ => Some(text(&buffer)),
    }
}

/// Where the volume of `folder`, open as `there`, is mounted ([`root`]), once every link on the way is followed.
pub(super) fn real_root(there: &File, folder: &Path) -> Option<PathBuf> {
    root(&real(there).map_or_else(|| folder.to_owned(), PathBuf::from)).map(PathBuf::from)
}

/// What the volume mounted at `root` calls itself, if it can be asked.
fn label(root: &Path) -> io::Result<OsString> {
    let (root, mut buffer) = (wide(root)?, [0u16; 261]);
    let none = std::ptr::null_mut();
    // SAFETY: a path that ends in a zero, a place of the length told, and none for the rest.
    let told = unsafe {
        GetVolumeInformationW(root.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32, none, none, none, std::ptr::null_mut(), 0)
    };
    if told == 0 { Err(io::Error::last_os_error()) } else { Ok(text(&buffer)) }
}

/// What this person may use of a volume, in all and now, quotas counted.
pub(super) struct Space {
    pub whole: u64,
    pub free: u64,
}

/// That of the volume mounted at `root` (`GetDiskFreeSpaceExW`).
pub(super) fn space(root: &Path) -> Option<Space> {
    let (root, mut space) = (wide(root).ok()?, Space { whole: 0, free: 0 });
    // SAFETY: a path that ends in a zero, two places for the answers, and none for the third.
    let told = unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut space.free, &mut space.whole, std::ptr::null_mut()) };
    (told != 0).then_some(space)
}

/// The volume `folder` is really on, through any link: its root, its label (none if it has none, as most of a computer's
/// own: it's called by its root then) and what this person may still use of it ([`space`]).
/// Windows shows no other figure for free space.
pub(in super::super) fn figures(folder: &Path, _fresh: Fresh) -> Option<Figures> {
    let there = open(folder).ok()?;
    let root = real_root(&there, folder)?;
    let free = space(&root)?.free;
    let name = label(&root).ok().map(|name| name.to_string_lossy().into_owned());
    Some(Figures { mount: plain(root.into()), statfs_free: free, important_free: None, name })
}

/// Whether a rename can go from the folder `a` to `b`, on one volume by its number: two shares of one drive both have the
/// drive's, and Windows renames nothing from one to the other, nor between a share and the drive itself.
pub fn rename_reaches(a: &Path, b: &Path) -> bool {
    let root = |folder: &Path| real_root(&open(folder).ok()?, folder).map(|root| root.to_string_lossy().to_lowercase());
    matches!((root(a), root(b)), (Some(a), Some(b)) if a == b)
}

/// The kind of file system `path` is on, named as macOS's `statfs` would (`ntfs`, `refs`, `exfat`, and `msdos` for every
/// FAT), or `None` when it can't be reached.
pub fn fs_kind(path: &Path) -> Option<String> {
    let name = fs_name(&open(path).ok()?)?.to_lowercase();
    Some(if name.starts_with("fat") { "msdos".to_owned() } else { name })
}

/// The file system of what's open as `there`, as Windows names it: `NTFS`, `exFAT`, `FAT32`.
pub(super) fn fs_name(there: &File) -> Option<String> {
    let mut buffer = [0u16; 64];
    let none = std::ptr::null_mut();
    // SAFETY: an open handle, a place of the length told, and none for the rest.
    let told = unsafe {
        GetVolumeInformationByHandleW(
            there.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            none,
            none,
            none,
            buffer.as_mut_ptr(),
            buffer.len() as u32,
        )
    };
    (told != 0).then(|| text(&buffer).to_string_lossy().into_owned())
}

/// How coarse the modified times of the file system `path` is on are ([`fs_kind`]): NTFS keeps them to 100 ns, so none,
/// though Windows stamps them from a clock of 1 to 16 ms (its timer's), taken as exact as Linux's is (#1157). Any other, or
/// one that can't be reached, two seconds, FAT's.
pub fn tick(path: &Path) -> Duration {
    match fs_kind(path).as_deref() {
        Some("ntfs") => Duration::ZERO,
        Some(_) | None => Duration::from_secs(2),
    }
}

/// The largest file the drive of `folder` holds: FAT's 4 GiB less a byte.
pub(in super::super) fn largest_file(folder: &Path) -> Option<u64> {
    (fs_kind(folder).as_deref() == Some("msdos")).then_some(u64::from(u32::MAX))
}

/// Whether `folder` tells cases apart: on NTFS each folder says for itself, no unless something (WSL) set it so, and those
/// made in it are as it is.
pub(in super::super) fn cases(folder: &Path) -> Option<bool> {
    let there = open(folder).ok()?;
    // SAFETY: the class's own struct, a plain number.
    let told = unsafe { super::fs::asked::<FILE_CASE_SENSITIVE_INFO>(&there, FileCaseSensitiveInfo) };
    Some(told.is_ok_and(|told| told.Flags & 1 != 0))
}

/// Windows takes only its own names, whatever the drive.
pub(in super::super) fn windows_names(_folder: &Path) -> bool {
    true
}

/// Whether every part of `path` is a name of a length Windows' file systems hold (255 UTF-16 units), and all of it a path
/// they take (32,767, a few kept for what Windows puts before it).
pub fn takes_length(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let len = |part: &std::ffi::OsStr| part.encode_wide().count();
    path.iter().all(|part| len(part) <= 255) && len(path.as_os_str()) < 32_000
}

/// The drive `path` is on, if it's one that may come and go: `D:\`, `\\server\share\`. None on the drive Windows is on. Asks
/// nothing of the drive.
///
/// A drive mounted in a folder isn't told, as one mounted by hand isn't on the Mac (docs/platform-parity.md), and another
/// drive given the letter of one that's out is taken for it.
pub fn drive_at(path: &Path) -> Option<PathBuf> {
    let Some(Component::Prefix(prefix)) = path.components().next() else { return None };
    match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            let at = format!("{}:", char::from(letter.to_ascii_uppercase()));
            let own = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
            (!at.eq_ignore_ascii_case(&own)).then(|| PathBuf::from(at + r"\"))
        }
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            Some(PathBuf::from(format!(r"\\{}\{}\", server.to_string_lossy(), share.to_string_lossy())))
        }
        _ => None,
    }
}

/// The drive `path` is on ([`drive_at`]). It isn't connected when Windows has no volume there: no drive has the letter, a
/// reader has no card in it, a share's server isn't reached. One that's there and refuses to be asked is connected.
pub fn drive(path: &Path) -> Option<Drive> {
    let at = drive_at(path)?;
    let away = |code: i32| {
        matches!(
            code as u32,
            ERROR_FILE_NOT_FOUND
                | ERROR_PATH_NOT_FOUND
                | ERROR_INVALID_DRIVE
                | ERROR_NOT_READY
                | ERROR_BAD_NETPATH
                | ERROR_DEV_NOT_EXIST
                | ERROR_UNEXP_NET_ERR
                | ERROR_NETNAME_DELETED
                | ERROR_BAD_NET_NAME
                | ERROR_NO_SUCH_DEVICE
                | ERROR_CONNECTION_UNAVAIL
                | ERROR_NO_NET_OR_BAD_PATH
                | ERROR_NO_NETWORK
                | ERROR_NETWORK_UNREACHABLE
        )
    };
    let connected = !label(&at).is_err_and(|e| e.raw_os_error().is_some_and(away));
    Some(Drive { name: at.to_string_lossy().trim_end_matches('\\').to_owned(), connected })
}
