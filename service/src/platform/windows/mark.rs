//! The mark of a file from the internet (#1927): a stream of the file's, `Zone.Identifier`, which Explorer, SmartScreen and
//! Office read before they open it. Browsers and qBittorrent write the same one.
//!
//! It's opened from the file's own handle, so it's that file's whatever is at its path by now.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::ptr::null;

use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_NON_DIRECTORY_FILE, FILE_OPEN, FILE_OPEN_IF, FILE_SYNCHRONOUS_IO_NONALERT, NTCREATEFILE_CREATE_DISPOSITION, NtCreateFile,
};
use windows_sys::Win32::Foundation::{FILETIME, OBJ_CASE_INSENSITIVE, RtlNtStatusToDosError, UNICODE_STRING};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ACCESS_RIGHTS, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, SetFileTime,
};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

/// Zone 3 is the internet. `about:internet` is what browsers write for an address they don't tell; a torrent has none.
const MARK: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=about:internet\r\n";

/// The longest mark carried to a copy: a browser's holds two addresses.
const LONGEST: u64 = 64 << 10;

/// Marks the file open as `file` as one from the internet, its modified time left as it was. One marked already keeps the
/// mark it has. Where it can't be, it's left without one.
pub fn mark_downloaded(file: &File) {
    if let Err(e) = write(file, MARK) {
        tracing::warn!("a file couldn't be marked as from the internet: {e}");
    }
}

/// Gives `to`, a copy of `from`, the mark `from` has, if any.
pub fn copy_mark(from: &File, to: &File) {
    let mut mark = Vec::new();
    let copied = match open(from, FILE_GENERIC_READ, FILE_OPEN) {
        Ok(has) => has.take(LONGEST).read_to_end(&mut mark).and_then(|_| write(to, &mark)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    };
    if let Err(e) = copied {
        tracing::warn!("a copy couldn't be given its original's mark: {e}");
    }
}

fn write(file: &File, bytes: &[u8]) -> io::Result<()> {
    let mut mark = open(file, FILE_GENERIC_WRITE, FILE_OPEN_IF)?;
    if mark.metadata()?.len() > 0 {
        return Ok(());
    }
    // All ones: what's written through this handle leaves the file's times alone.
    let leave = FILETIME { dwLowDateTime: u32::MAX, dwHighDateTime: u32::MAX };
    // SAFETY: an open handle, and a time that lives through the call.
    if unsafe { SetFileTime(mark.as_raw_handle(), null(), &leave, &leave) } == 0 {
        return Err(io::Error::last_os_error());
    }
    mark.write_all(bytes)
}

/// The mark of the file open as `file`, opened as `how` says.
fn open(file: &File, access: FILE_ACCESS_RIGHTS, how: NTCREATEFILE_CREATE_DISPOSITION) -> io::Result<File> {
    let mut name: Vec<u16> = ":Zone.Identifier".encode_utf16().collect();
    let bytes = size_of_val(&name[..]) as u16;
    let name = UNICODE_STRING { Length: bytes, MaximumLength: bytes, Buffer: name.as_mut_ptr() };
    let of = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: file.as_raw_handle(),
        ObjectName: &name,
        Attributes: OBJ_CASE_INSENSITIVE,
        ..Default::default()
    };
    let (mut mark, mut done) = (std::ptr::null_mut(), IO_STATUS_BLOCK::default());
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let options = FILE_NON_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT;
    // SAFETY: an open handle and a name that live through the call, and places for the two answers.
    let status = unsafe {
        NtCreateFile(
            &mut mark,
            access | FILE_READ_ATTRIBUTES,
            &of,
            &mut done,
            null(),
            FILE_ATTRIBUTE_NORMAL,
            share,
            how,
            options,
            null(),
            0,
        )
    };
    match status {
        // SAFETY: just opened, and nobody else's.
        0.. => Ok(unsafe { File::from_raw_handle(mark) }),
        // SAFETY: takes a number.
        failed => Err(io::Error::from_raw_os_error(unsafe { RtlNtStatusToDosError(failed) } as i32)),
    }
}
