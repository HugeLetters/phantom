//! What the engine does with files that `std::fs` can't say here the way it does on Unix (`fs.rs`): which file
//! one is, opening one never through a link, and reading and writing at an offset.
//!
//! **Which file it is** is asked of an open handle (`FILE_ID_INFO`): the volume's serial number, and a file id of 128
//! bits, of which NTFS uses the low 64. A drive that gives no such id (FAT, exFAT), or a longer one (ReFS may),
//! is refused ([`Metadata`] can't be had there): everything that protects a person's files rests on telling them
//! apart, and a made-up number wouldn't. NTFS counts a file's reuse of its slot in the id, so a new file doesn't
//! have the id of one just deleted. When it was made tells nothing ([`Metadata::created`]).
//!
//! **A link** is any reparse point that stands for another name (`IsReparseTagNameSurrogate`): a symbolic link, a
//! junction, a volume mounted in a folder. Other reparse points are the file itself, which a filter of the
//! system's reads: a file OneDrive keeps online, one compressed by the system or deduplicated.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{FileExt as _, MetadataExt as _, OpenOptionsExt as _};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use proto::{AbsolutePath, Unavailable};
use windows_sys::Wdk::Storage::FileSystem::{FileFsDeviceInformation, NtQueryVolumeInformationFile};
use windows_sys::Wdk::System::SystemServices::{FILE_FS_DEVICE_INFORMATION, FILE_REMOTE_DEVICE};
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_CALL_NOT_IMPLEMENTED, ERROR_CANT_RESOLVE_FILENAME, ERROR_DIRECTORY, ERROR_DISK_FULL,
    ERROR_DISK_QUOTA_EXCEEDED, ERROR_FILE_EXISTS, ERROR_HANDLE_DISK_FULL, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER,
    ERROR_NETWORK_ACCESS_DENIED, ERROR_NOT_SAME_DEVICE, ERROR_NOT_SUPPORTED, ERROR_PATH_NOT_FOUND, ERROR_REPARSE_POINT_ENCOUNTERED,
    ERROR_WRITE_PROTECT, RtlNtStatusToDosError,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_COMPRESSED, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SPARSE_FILE, FILE_ATTRIBUTE_TAG_INFO, FILE_BASIC_INFO,
    FILE_COMPRESSION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO, FILE_INFO_BY_HANDLE_CLASS,
    FILE_STANDARD_INFO, FileAttributeTagInfo, FileBasicInfo, FileCompressionInfo, FileIdInfo, FileStandardInfo,
    GetFileInformationByHandleEx,
};

use windows_sys::Win32::System::IO::{DeviceIoControl, IO_STATUS_BLOCK};
use windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE;

pub use super::super::Why;
use super::volume;

/// What `T` holds, `class`, of the file open as `file`.
///
/// # Safety
/// `T` must be the plain struct `class` fills, for which zeroes are a value too.
pub(super) unsafe fn asked<T>(file: &File, class: FILE_INFO_BY_HANDLE_CLASS) -> io::Result<T> {
    let mut answer = std::mem::MaybeUninit::<T>::zeroed();
    // SAFETY: an open handle, and a place of the size told for the answer.
    let told = unsafe { GetFileInformationByHandleEx(file.as_raw_handle(), class, answer.as_mut_ptr().cast(), size_of::<T>() as u32) };
    if told == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: zeroed, then filled as a `T`, by this function's own terms.
    Ok(unsafe { answer.assume_init() })
}

/// What's known of a file: std's, and what std doesn't say.
#[derive(Debug, Clone)]
pub struct Metadata {
    std: std::fs::Metadata,
    volume: u64,
    id: u64,
    names: u64,
    on_disk: u64,
    changed: u64,
}

impl Metadata {
    /// Never told: NTFS gives a file put at a path another just left that one's time (its "tunneling"), as Replace does, so
    /// it isn't the file's own. Its number is: another has it only once NTFS's 16-bit count of its slot's reuse comes round.
    pub fn created(&self) -> io::Result<std::time::SystemTime> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

impl std::ops::Deref for Metadata {
    type Target = std::fs::Metadata;

    fn deref(&self) -> &std::fs::Metadata {
        &self.std
    }
}

/// What's at `path`, through a link there.
pub fn metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    look(path.as_ref(), FILE_FLAG_BACKUP_SEMANTICS)
}

/// What's at `path`, a link itself if one is.
pub fn symlink_metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    look(path.as_ref(), FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
}

/// `e`, from opening `path`, as "not found" if `path` is a file being deleted. Windows keeps its name until the last
/// program that has it open closes it, and refuses it meanwhile with the code of a file there's no right to. Only the
/// system's own status tells the two apart, so the file is asked for again, by that call, from its folder. In a folder
/// that's being deleted itself, it stays refused.
fn unless_being_deleted(e: io::Error, path: &Path) -> io::Error {
    use std::os::windows::ffi::OsStrExt as _;
    use std::os::windows::io::{FromRawHandle as _, OwnedHandle};

    use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
    use windows_sys::Wdk::Storage::FileSystem::{FILE_OPEN, FILE_OPEN_REPARSE_POINT, NtCreateFile};
    use windows_sys::Win32::Foundation::{OBJ_CASE_INSENSITIVE, STATUS_DELETE_PENDING, UNICODE_STRING};
    use windows_sys::Win32::Storage::FileSystem::{FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE};
    use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

    if e.raw_os_error() != Some(ERROR_ACCESS_DENIED as i32) {
        return e;
    }
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else { return e };
    let Ok(folder) = OpenOptions::new().access_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(folder) else { return e };
    let mut name: Vec<u16> = name.encode_wide().collect();
    let Ok(bytes) = u16::try_from(name.len() * 2) else { return e };
    let name = UNICODE_STRING { Length: bytes, MaximumLength: bytes, Buffer: name.as_mut_ptr() };
    let object = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: folder.as_raw_handle(),
        ObjectName: &name,
        Attributes: OBJ_CASE_INSENSITIVE,
        ..Default::default()
    };
    let (mut file, mut done) = (std::ptr::null_mut(), IO_STATUS_BLOCK::default());
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let none = std::ptr::null();
    // SAFETY: the name, its folder's open handle and the two places for the answer all outlive the call.
    let status = unsafe {
        NtCreateFile(
            &mut file,
            FILE_READ_ATTRIBUTES,
            &object,
            &mut done,
            none,
            0,
            share,
            FILE_OPEN,
            FILE_OPEN_REPARSE_POINT,
            none.cast(),
            0,
        )
    };
    if status >= 0 {
        // SAFETY: opened just now, and nobody else's: closed here.
        drop(unsafe { OwnedHandle::from_raw_handle(file) });
    }
    if status == STATUS_DELETE_PENDING { io::ErrorKind::NotFound.into() } else { e }
}

/// Opened for nothing but its attributes, which another program's exclusive hold of the file doesn't refuse.
fn look(path: &Path, flags: u32) -> io::Result<Metadata> {
    opened(&OpenOptions::new().access_mode(0).custom_flags(flags).open(path).map_err(|e| told(unless_being_deleted(e, path), path))?)
}

/// What's known of the file open as `file`.
pub fn opened(file: &File) -> io::Result<Metadata> {
    if refused_as_network(file)? {
        return Err(refused("this is a network drive, which Phantom can't use on Windows yet: an edit there may show too late to be kept"));
    }
    let std = file.metadata()?;
    // SAFETY: each class's own struct, of plain numbers.
    let (id, standard) = unsafe { (asked::<FILE_ID_INFO>(file, FileIdInfo), asked::<FILE_STANDARD_INFO>(file, FileStandardInfo)?) };
    let id = id.map_err(|e| match e.raw_os_error().map(|code| code as u32) {
        // FAT and exFAT say the first.
        Some(ERROR_INVALID_PARAMETER | ERROR_NOT_SUPPORTED | ERROR_INVALID_FUNCTION | ERROR_CALL_NOT_IMPLEMENTED) => no_id(&e.to_string()),
        _ => e,
    })?;
    let (low, high) = {
        let id = u128::from_le_bytes(id.FileId.Identifier);
        (id as u64, (id >> 64) as u64)
    };
    // All ones is how a file system says there's no such id.
    if high != 0 || low == 0 || low == u64::MAX {
        return Err(no_id("its file numbers are longer than 64 bits"));
    }
    let holes = std.file_attributes() & (FILE_ATTRIBUTE_SPARSE_FILE | FILE_ATTRIBUTE_COMPRESSED) != 0;
    let on_disk = match holes {
        // SAFETY: as above.
        true => unsafe { asked::<FILE_COMPRESSION_INFO>(file, FileCompressionInfo)? }.CompressedFileSize,
        false => standard.AllocationSize,
    };
    // Deleted, and kept only by who has it open: no name is left, as Unix counts it.
    let names = if standard.DeletePending { 0 } else { u64::from(standard.NumberOfLinks) };
    // SAFETY: as above.
    let changed = unsafe { asked::<FILE_BASIC_INFO>(file, FileBasicInfo)? }.ChangeTime as u64;
    Ok(Metadata { std, volume: id.VolumeSerialNumber, id: low, names, on_disk: u64::try_from(on_disk).unwrap_or(0), changed })
}

fn no_id(why: &str) -> io::Error {
    refused(&format!("this drive doesn't tell its files apart for good, as NTFS does: {why}"))
}

/// A drive Phantom takes no file of, and why, as the person is told it.
fn refused(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, why)
}

/// Why Phantom takes no folder of the drive `folder` is on, through any link: a network drive, or one that isn't NTFS.
pub fn refused_drive(folder: &AbsolutePath) -> Option<Unavailable> {
    let there = volume::open(folder).ok()?;
    if refused_as_network(&there).unwrap_or(false) {
        return Some(Unavailable::NetworkDrive { path: folder.to_owned() });
    }
    let file_system = volume::fs_name(&there).filter(|name| name != "NTFS")?;
    let really = volume::real(&there).map_or_else(|| folder.to_path_buf(), PathBuf::from);
    let path = AbsolutePath::new(volume::plain(volume::root(&really)?)).ok()?;
    Some(Unavailable::UnsupportedDrive { path, file_system })
}

/// Whether what's open as `file` is on a network drive, which its handle says whatever its path is. Every one is refused for
/// now: answering `Ok(false)` here lifts that, once what docs/platform-parity.md lists is tried.
fn refused_as_network(file: &File) -> io::Result<bool> {
    let (mut is, mut done) = (FILE_FS_DEVICE_INFORMATION::default(), IO_STATUS_BLOCK::default());
    let (at, size) = ((&raw mut is).cast(), size_of::<FILE_FS_DEVICE_INFORMATION>() as u32);
    // SAFETY: an open handle, and two places for the answer, the second of the size told.
    match unsafe { NtQueryVolumeInformationFile(file.as_raw_handle(), &mut done, at, size, FileFsDeviceInformation) } {
        0.. => Ok(is.Characteristics & FILE_REMOTE_DEVICE != 0),
        // SAFETY: takes a number.
        failed => Err(io::Error::from_raw_os_error(unsafe { RtlNtStatusToDosError(failed) } as i32)),
    }
}

/// `e`, from opening `path`, as Unix would say it: Windows doesn't tell a file on the way to `path` from nothing there.
fn told(e: io::Error, path: &Path) -> io::Error {
    if e.raw_os_error() != Some(ERROR_PATH_NOT_FOUND as i32) {
        return e;
    }
    match path.ancestors().skip(1).find_map(|at| std::fs::metadata(at).ok()) {
        Some(at) if !at.is_dir() => io::Error::from_raw_os_error(ERROR_DIRECTORY as i32),
        _ => e,
    }
}

/// The same as std's for Unix, of what the engine uses.
pub trait MetadataExt {
    /// The volume's serial number: the same whenever it's plugged in, and in a copy of the whole volume.
    fn dev(&self) -> u64;
    fn ino(&self) -> u64;
    /// None for a file deleted while it's open.
    fn nlink(&self) -> u64;
    /// The room it takes, in 512 bytes, holes not counted.
    fn blocks(&self) -> u64;
    fn mtime(&self) -> i64;
    fn mtime_nsec(&self) -> i64;
}

impl MetadataExt for Metadata {
    fn dev(&self) -> u64 {
        self.volume
    }

    fn ino(&self) -> u64 {
        self.id
    }

    fn nlink(&self) -> u64 {
        self.names
    }

    fn blocks(&self) -> u64 {
        self.on_disk.div_ceil(512)
    }

    fn mtime(&self) -> i64 {
        since_1970(self.last_write_time()).0
    }

    fn mtime_nsec(&self) -> i64 {
        since_1970(self.last_write_time()).1
    }
}

/// Windows' time (100 ns since 1601) as Unix has it: seconds since 1970, and nanoseconds within the second.
fn since_1970(at: u64) -> (i64, i64) {
    const SECOND: u64 = 10_000_000;
    const FROM_1601: i64 = 11_644_473_600;
    ((at / SECOND) as i64 - FROM_1601, (at % SECOND) as i64 * 100)
}

/// The same as std's for Unix, of what the engine uses. These move the file's cursor, which Unix's don't: nothing that
/// uses both on one handle may count on it. Nothing does: a file is read or written through its cursor only by who
/// opened it, start to end (`moving::copy`, `parts::read`), before any of these.
pub trait FileExt {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> io::Result<usize>;

    fn read_exact_at(&self, mut buf: &mut [u8], mut offset: u64) -> io::Result<()> {
        while !buf.is_empty() {
            match self.read_at(buf, offset) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => (buf, offset) = (&mut buf[n..], offset + n as u64),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn write_all_at(&self, buf: &[u8], offset: u64) -> io::Result<()>;
}

impl FileExt for File {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> io::Result<usize> {
        self.seek_read(buf, offset)
    }

    fn write_all_at(&self, mut buf: &[u8], mut offset: u64) -> io::Result<()> {
        while !buf.is_empty() {
            match self.seek_write(buf, offset) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => (buf, offset) = (&buf[n..], offset + n as u64),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

/// Has what's not written yet of `file` take no room once it's longer, and no time: without it NTFS gives a file all its room
/// at once, and a write far into it waits till everything before is written as zeros. The mark stays on the file. On a drive
/// that can't, it's as without.
pub fn leave_holes(file: &File) {
    let mut wrote = 0;
    let none = std::ptr::null_mut();
    // SAFETY: an open handle; the call takes nothing and gives nothing but the count.
    unsafe { DeviceIoControl(file.as_raw_handle(), FSCTL_SET_SPARSE, none, 0, none, 0, &mut wrote, none.cast()) };
}

/// Whether `text`, Windows' error as text, says the drive or the quota is full: by its code, as its words are in the person's
/// language.
pub fn says_full(text: &str) -> bool {
    [ERROR_DISK_FULL, ERROR_HANDLE_DISK_FULL, ERROR_DISK_QUOTA_EXCEEDED].iter().any(|code| text.contains(&format!("os error {code})")))
}

pub trait OpenOptionsExt {
    /// Opens `path`, never through a link at it: one there fails it ([`Why::Link`], or [`Why::Taken`] where it was
    /// to be made). Shared with every program, as std opens: others may read, write, rename and delete it meanwhile.
    fn open_no_follow(&mut self, path: &Path) -> io::Result<File>;
}

impl OpenOptionsExt for OpenOptions {
    fn open_no_follow(&mut self, path: &Path) -> io::Result<File> {
        let itself = self.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path).map_err(|e| {
            // A link to a folder is refused as a folder is, before it can be asked what it is.
            let denied = e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32);
            if denied && std::fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink()) { link() } else { told(e, path) }
        })?;
        // SAFETY: the class's own struct, of plain numbers.
        let is = unsafe { asked::<FILE_ATTRIBUTE_TAG_INFO>(&itself, FileAttributeTagInfo)? };
        if is.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
            return Ok(itself);
        }
        if is_link(is.ReparseTag) {
            return Err(link());
        }
        // The file itself, read through the system's filter, which opening the reparse point goes around. A link put
        // there between the two opens leads to another file, so it's told by its id.
        let read = self.custom_flags(0).open(path).map_err(|e| told(e, path))?;
        let which = |file: &File| opened(file).map(|m| (m.dev(), m.ino()));
        if which(&itself)? == which(&read)? { Ok(read) } else { Err(link()) }
    }
}

/// `IsReparseTagNameSurrogate`.
fn is_link(tag: u32) -> bool {
    tag & 0x2000_0000 != 0
}

fn link() -> io::Error {
    io::Error::from_raw_os_error(ERROR_REPARSE_POINT_ENCOUNTERED as i32)
}

/// The file at `path` opened again, for reading, and writing too if `writes`: never through a link at it (one there
/// fails it, [`Why::Link`]).
pub fn open_again(path: &Path, writes: bool) -> io::Result<File> {
    OpenOptions::new().read(true).write(writes).open_no_follow(path)
}

/// Why `e`, if it's one a caller acts on. Not a file another program holds for itself (`ERROR_SHARING_VIOLATION`),
/// which is none of them.
pub fn why(e: &io::Error) -> Option<Why> {
    let Some(code) = e.raw_os_error() else { return (e.kind() == io::ErrorKind::Unsupported).then_some(Why::CantDo) };
    match code as u32 {
        ERROR_FILE_EXISTS | ERROR_ALREADY_EXISTS => Some(Why::Taken),
        ERROR_REPARSE_POINT_ENCOUNTERED | ERROR_CANT_RESOLVE_FILENAME => Some(Why::Link),
        ERROR_DISK_FULL | ERROR_HANDLE_DISK_FULL | ERROR_DISK_QUOTA_EXCEEDED => Some(Why::Full),
        ERROR_ACCESS_DENIED | ERROR_WRITE_PROTECT | ERROR_NETWORK_ACCESS_DENIED => Some(Why::Denied),
        ERROR_NOT_SAME_DEVICE => Some(Why::OtherDrive),
        ERROR_NOT_SUPPORTED | ERROR_INVALID_FUNCTION | ERROR_CALL_NOT_IMPLEMENTED => Some(Why::CantDo),
        _ => None,
    }
}

/// When anything of a file last changed, its name and attributes too: a program that sets the modified time moves it on.
pub fn changed(m: &Metadata) -> (i64, i64) {
    since_1970(m.changed)
}

/// An error [`why`] says `why` of.
#[cfg(test)]
pub fn failed(why: Why) -> io::Error {
    io::Error::from_raw_os_error(match why {
        Why::Taken => ERROR_ALREADY_EXISTS,
        Why::Link => ERROR_REPARSE_POINT_ENCOUNTERED,
        Why::Full => ERROR_DISK_FULL,
        Why::Denied => ERROR_ACCESS_DENIED,
        Why::OtherDrive => ERROR_NOT_SAME_DEVICE,
        Why::CantDo => ERROR_NOT_SUPPORTED,
    } as i32)
}
