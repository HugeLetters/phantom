//! What the engine does with files that `std::fs` can't say the same way on every OS: macOS's and
//! Linux's.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

pub use std::fs::{Metadata, metadata, symlink_metadata};
pub use std::os::unix::fs::{FileExt, MetadataExt};

pub use super::Why;

/// What's known of the file open as `file`.
pub fn opened(file: &File) -> io::Result<Metadata> {
    file.metadata()
}

/// Whether `e`, just returned by a look at a path, is of a file being deleted: never here, its name goes at once.
pub fn being_deleted(_e: &io::Error) -> bool {
    false
}

/// Has what's not written yet of `file` take no room once it's longer: every drive here that can does so by itself.
pub fn leave_holes(_file: &File) {}

/// Whether `text`, a system's error as text, says the drive or the quota is full. The quota's code differs by system.
pub fn says_full(text: &str) -> bool {
    let text = text.to_lowercase();
    ["no space left on device", "disk quota exceeded", "os error 28)"].iter().any(|full| text.contains(full))
}

pub trait OpenOptionsExt {
    /// Opens `path`, never through a symbolic link at it: one there fails it ([`Why::Link`], or
    /// [`Why::Taken`] where it was to be made).
    fn open_no_follow(&mut self, path: &Path) -> io::Result<File>;
}

impl OpenOptionsExt for OpenOptions {
    fn open_no_follow(&mut self, path: &Path) -> io::Result<File> {
        use std::os::unix::fs::OpenOptionsExt;
        self.custom_flags(libc::O_NOFOLLOW).open(path)
    }
}

/// The file at `path` opened again, for reading, and writing too if `writes`: never through a symbolic link
/// at it (one there fails it, [`Why::Link`]), and never waiting for a writer, as opening a pipe put there
/// would.
pub fn open_again(path: &Path, writes: bool) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new().read(true).write(writes).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)
}

/// Why `e`, if it's one a caller acts on.
pub fn why(e: &io::Error) -> Option<Why> {
    match e.raw_os_error()? {
        libc::EEXIST => Some(Why::Taken),
        libc::ELOOP => Some(Why::Link),
        // Over the quota is as full to the person it's for (#1157, item 14).
        libc::ENOSPC | libc::EDQUOT => Some(Why::Full),
        libc::EACCES | libc::EPERM | libc::EROFS => Some(Why::Denied),
        libc::EXDEV => Some(Why::OtherDrive),
        libc::ENOTSUP => Some(Why::CantDo),
        _ => None,
    }
}

/// When anything of a file last changed, its name and permissions too: no program can set it.
pub fn changed(m: &Metadata) -> (i64, i64) {
    (m.ctime(), m.ctime_nsec())
}

/// An error [`why`] says `why` of.
#[cfg(test)]
pub fn failed(why: Why) -> io::Error {
    io::Error::from_raw_os_error(match why {
        Why::Taken => libc::EEXIST,
        Why::Link => libc::ELOOP,
        Why::Full => libc::ENOSPC,
        Why::Denied => libc::EACCES,
        Why::OtherDrive => libc::EXDEV,
        Why::CantDo => libc::ENOTSUP,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quota_is_a_full_drive() {
        for code in [libc::ENOSPC, libc::EDQUOT] {
            assert_eq!(why(&io::Error::from_raw_os_error(code)), Some(Why::Full), "{code}");
        }
    }
}
