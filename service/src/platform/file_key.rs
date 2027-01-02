//! What tells a file from any other once it's been closed and opened again (#1157): the one answer the files in
//! use (`engine/in_use.rs`) check at each open, and whether that answer can be trusted ([`FileKey::tells_again`]),
//! so they have no case per drive.
//!
//! | Drive | The key | Told again once closed |
//! |---|---|---|
//! | One whose file numbers last while it's mounted, and that keeps when each file was made | its drive, inode and that time: no other file has all three, a later one at the same inode neither | yes |
//! | Windows' NTFS, whose file numbers count each reuse of their slot (in 16 bits), and a network drive there, which says it's NTFS and is believed (Samba may give a number again) | its drive and number: the time a file was made may be another's there | yes |
//! | Any other (on Linux FAT and exFAT, which it numbers anew as it loads them, network and unknown ones; one without a time made) | its size and modified time, as a restart compares them (rule 10) | no: another of the same size and time (`cp -p`, or a copy within FAT's 2 s tick) is taken for it |

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use super::fs::{Metadata, MetadataExt};

/// A file's key on its drive, as [`Keys::key`] says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKey {
    Made { dev: u64, ino: u64, birth: Option<SystemTime> },
    Stamp { len: u64, modified: Option<SystemTime> },
}

impl FileKey {
    /// Whether a file closed with this key is told from any other once it's opened again. Only then may a
    /// running torrent's file be closed to keep the files open few (the user, #1187's review B2: "held
    /// there"); a pause, a Move and the rest let go of it whatever this says.
    pub fn tells_again(&self) -> bool {
        match self {
            Self::Made { .. } => true,
            Self::Stamp { .. } => false,
        }
    }
}

/// How a drive's files are told apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    lasting: bool,
}

impl Keys {
    /// Those of the drive `path` is on: asks it its kind (`statfs`).
    pub fn of_drive(path: &Path) -> Self {
        Self { lasting: lasting_numbers(super::fs_kind(path).as_deref()) }
    }

    /// As a drive whose file numbers last, or not, for a test.
    #[cfg(test)]
    pub fn lasting(lasting: bool) -> Self {
        Self { lasting }
    }

    /// The key of the file `meta` is of.
    pub fn key(&self, meta: &Metadata) -> FileKey {
        // A time at or before 1970 isn't a real one (file systems without it report zero).
        let birth = meta.created().ok().filter(|b| *b > UNIX_EPOCH);
        // Windows tells no time made (`fs.rs`), and its number alone does.
        if self.lasting && (birth.is_some() || cfg!(windows)) {
            FileKey::Made { dev: meta.dev(), ino: meta.ino(), birth }
        } else {
            FileKey::Stamp { len: meta.len(), modified: meta.modified().ok() }
        }
    }
}

/// Whether a file system of kind `kind` (`fs_kind`) keeps a file's number while it's mounted, closed or not.
/// macOS does on every one, FAT and exFAT too once a file has a byte (#1119); Linux makes up FAT's and exFAT's
/// as it loads them, so one closed may come back under another.
#[cfg(target_os = "macos")]
fn lasting_numbers(_kind: Option<&str>) -> bool {
    true
}

#[cfg(target_os = "linux")]
fn lasting_numbers(kind: Option<&str>) -> bool {
    matches!(kind, Some("ext4" | "btrfs" | "xfs" | "tmpfs" | "hfs"))
}

/// NTFS's file number counts how often its slot was used: a file has it for good, and one after it only once that count,
/// of 16 bits, comes round.
#[cfg(windows)]
fn lasting_numbers(kind: Option<&str>) -> bool {
    kind == Some("ntfs")
}
