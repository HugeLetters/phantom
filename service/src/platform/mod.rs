//! The few things the service asks of the OS that differ between macOS and Linux. Each is a thin function; what's done
//! with its answer stays in the module that asks. Windows only type-checks: `windows.rs` stands in
//! for each, and fails as unsupported (docs/platform-parity.md, "Windows gaps").
//!
//! | What | macOS | Linux |
//! |---|---|---|
//! | [`Assertion`]: keeping the machine awake (`awake.rs`), as hard as each of [`HOLDS`] | IOKit's power assertion | `keepawake` (an inhibitor): logind's `idle` and `sleep` locks, else `idle` alone |
//! | [`disk`]: a folder's file system (`engine/space.rs`, `engine/moving.rs`) | `statfs` | `statvfs`, the mount found by device |
//! | [`fs_kind`]: which kind of file system a path is on | `statfs`'s `f_fstypename` | `statfs`'s `f_type`, named |
//! | [`tick`]: how coarse a drive's modified times are (`engine/moving.rs`, `engine/notes.rs`) | by [`fs_kind`] | by [`fs_kind`] and, for ext2 and ext3, the mount's type |
//! | [`FOLDED_EVENTS`]: whether the file watcher folds a removal into a write's flags (`engine/files.rs`) | yes: FSEvents | no: inotify is exact |
//! | [`LOCAL_NETWORK_PRIVACY`]: whether the system refuses a local-network ask as "host unreachable" (`engine/reach.rs`) | yes | no |
//! | [`volume`]: what a volume says of itself, its name and free space (`engine/space.rs`) | Foundation's, as Finder shows them | none: `statvfs`'s free space, the mount's name |
//! | [`drive_at`], [`drive`]: which drive a path is on, told without asking it, and whether it's connected (`engine/drives.rs`, `engine/files.rs`) | `/Volumes/<name>` | the mount point above it: mounted, or named by `fstab` or systemd, or a desktop's for what's plugged in ([`mounts`]) |
//! | [`trash`]: moving to the Trash (`engine/trash.rs`) | `NSFileManager trashItemAtURL` | the FreeDesktop trash (`trash`), never one on another drive ([`freedesktop`]) |
//! | [`untrashed`]: an item put back from the Trash | nothing to do | its `.trashinfo` deleted ([`freedesktop`]) |
//! | [`rename_excl`]: a rename that never replaces, and how a drive says it can't do one (`NO_EXCLUSIVE`) | `renamex_np(RENAME_EXCL)`; ENOTSUP | `renameat2(RENAME_NOREPLACE)`; EINVAL, ENOSYS |
//! | [`sync_dir`]: a folder's entries flushed to the drive itself (`engine/moving.rs`) | `F_FULLFSYNC`, else `fsync` | `fsync` |
//! | `cases`: whether a drive tells cases apart ([`Names::of`]) | `pathconf` | a name that's there, looked up in another case |
//! | `largest_file`: the largest file a drive holds ([`Names::largest_file`]) | `pathconf` | FAT, by [`fs_kind`] |
//! | `windows_names`: whether a drive takes only names Windows does ([`Names::has_characters_for`]) | no | FAT and exFAT, by [`fs_kind`] |
//! | `composed`: Unicode's forms of a name as one ([`Names`]) | Foundation's NFC | as it is |
//!
//! What's the same on both, as on any Unix, is `unix.rs`:
//!
//! | What | How |
//! |---|---|
//! | [`socket`]: the service's socket (`run.rs`) | a Unix socket, tokio's |
//! | [`Quit`]: the process asked to quit (`run.rs`) | SIGTERM, SIGINT |
//! | [`make_private`]: a folder only this user may reach (`run.rs`, the data dir) | mode 0700 |
//! | [`rotate_stderr`]: `service.log`'s cap (`log.rs`) | the file renamed, a new one `dup2`ed over stderr |
//! | [`fs`]: which file is at a path or open, reading and writing one at an offset, opening one never through a link, and why one of these failed (`engine`) | `std::os::unix`, `O_NOFOLLOW`, `errno` (`fs.rs`) |
//! | [`interfaces`]: the network interfaces' addresses (`engine/reach.rs`) | `getifaddrs` |
//! | [`any_address`]: what the service listens on (`settings.rs`, `engine/mod.rs`) | `[::]`, else `0.0.0.0` where IPv6 is off |
//! | [`raise_open_files`]: the soft limit on open files, up to the hard one (`run.rs`, at the start) | `setrlimit`, within `kern.maxfilesperproc` |
//! | [`socket_path_fits`]: whether the socket's path fits a socket's address (`run.rs`, before the bind) | the address's length, 104 or 108 bytes |
//! | [`Listener`]: watching folders for changes (`engine/files.rs`) | FSEvents, through notify | inotify, asked for only what's used: no opens, no writes (#931) |
//! | [`put`]: a move within a drive that never replaces (`engine/trash.rs`, an undo's put back) | [`rename_excl`], else a file by hard link, a folder renamed where nothing is |
//! | [`exit_now`]: the process ended at once (`run.rs`, a stuck stop) | `_exit` |
//!
//! An [`Assertion`] (from `prevent_idle_sleep`) is let go by `release` only, on both: one dropped
//! is held until the process ends. Which [`Hold`] to ask for, and what to do when it's refused, is
//! `awake`'s.

mod file_key;
#[cfg(any(target_os = "linux", test))]
pub mod freedesktop;
#[cfg(unix)]
pub mod fs;
#[cfg(target_os = "linux")]
mod linux;
mod listen;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
mod mounts;
mod names;
#[cfg(unix)]
mod nofile;
#[cfg(not(target_os = "linux"))]
mod notified;
#[cfg(unix)]
mod unix;
#[cfg(target_os = "linux")]
mod watch;
#[cfg(windows)]
mod windows;

pub use file_key::{FileKey, Keys};
#[cfg(target_os = "linux")]
pub use linux::*;
pub use listen::{any_address, ipv4_only};
#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(target_os = "linux")]
pub use mounts::*;
#[cfg(unix)]
pub use names::takes_length;
pub use names::{Names, Same};
#[cfg(unix)]
pub use nofile::{open_files_limit, raise_open_files};
#[cfg(not(target_os = "linux"))]
pub use notified::Listener;
#[cfg(unix)]
pub use unix::*;
#[cfg(target_os = "linux")]
pub use watch::Listener;
#[cfg(windows)]
pub use windows::*;

/// An address of one of this machine's network interfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Interface {
    pub ip: std::net::IpAddr,
    /// The interface has only another end (`IFF_POINTOPOINT`), as a VPN's has.
    pub tunnel: bool,
}

/// What `prevent_idle_sleep` holds off. Each OS lists in [`HOLDS`] those it can ask for, the most
/// first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// Sleep, whatever the desktop does when idle: macOS's assertion; on Linux, logind's `idle` and
    /// `sleep` block locks (GNOME suspends an idle laptop itself, and honors only the second).
    Sleep,
    /// Linux's `idle` lock alone: logind may refuse `sleep` (polkit's default varies by machine; on
    /// the laptop, to a caller outside a local session, a service started over ssh, with
    /// `InteractiveAuthorizationRequired`), and this one is better than none.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Idle,
}

/// Why the OS wouldn't do what was asked of a file, where a caller acts on it ([`fs::why`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Something is at the path already.
    Taken,
    /// A symbolic link is at the path.
    Link,
    /// The drive is full.
    Full,
    /// This user may not, or the drive can't be written to.
    Denied,
    /// The two paths are on different drives.
    OtherDrive,
    /// The drive can't do it.
    CantDo,
}

/// The drive a path is on ([`drive`]).
pub struct Drive {
    /// What it's called: its mount point's name.
    pub name: String,
    pub connected: bool,
}

/// What [`disk`] says of the file system a folder is on.
pub struct Fs {
    /// Where it's mounted.
    pub mount: std::path::PathBuf,
    /// The file system's id, which with the mount tells one disk from another.
    pub fsid: [i32; 2],
    /// What's free there for an unprivileged process, in bytes.
    pub free_bytes: u64,
}
