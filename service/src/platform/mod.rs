//! The few things the service asks of the OS that differ between macOS and Linux. Each is a thin function; what's done
//! with its answer stays in the module that asks. What Windows does is below the tables.
//!
//! | What | macOS | Linux |
//! |---|---|---|
//! | [`Assertion`]: keeping the machine awake (`awake.rs`), as hard as each of [`HOLDS`] | IOKit's power assertion | `keepawake` (an inhibitor): logind's `idle` and `sleep` locks, else `idle` alone |
//! | [`disk`]: a folder's disk, its mount, name and free space (`engine/space.rs`, `engine/moving.rs`), | `statfs`, with Finder's name and free space (purgeable counted), kept 1 s per disk for [`Fresh::Recent`] | `statvfs`, the mount found by device and its last part as the name |
//! | [`fs_kind`]: which kind of file system a path is on | `statfs`'s `f_fstypename` | `statfs`'s `f_type`, named |
//! | [`tick`]: how coarse a drive's modified times are (`engine/moving.rs`, `engine/notes.rs`) | by [`fs_kind`] | by [`fs_kind`] and, for ext2 and ext3, the mount's type |
//! | [`FOLDED_EVENTS`]: whether the file watcher folds a removal into a write's flags (`engine/files.rs`) | yes: FSEvents | no: inotify is exact |
//! | [`LOCAL_NETWORK_PRIVACY`]: whether the system refuses a local-network ask as "host unreachable" (`engine/reach.rs`) | yes | no |
//! | [`drive_at`], [`drive`]: which drive a path is on, told without asking it, and whether it's connected (`engine/drives.rs`, `engine/files.rs`) | `/Volumes/<name>` | the mount point above it: mounted, or named by `fstab` or systemd, or a desktop's for what's plugged in ([`mounts`]) |
//! | [`mounts()`]: word of anything mounted or unmounted (`engine/drive_watch.rs`) | a kernel queue's `EVFILT_FS` | waiting on `/proc/self/mountinfo` |
//! | [`trash`]: moving to the Trash (`engine/trash.rs`) | `NSFileManager trashItemAtURL` | the FreeDesktop trash (`trash`), never one on another drive ([`freedesktop`]) |
//! | [`untrashed`]: an item put back from the Trash | nothing to do | its `.trashinfo` deleted ([`freedesktop`]) |
//! | [`rename_excl`]: a rename that never replaces, and how a drive says it can't do one (`NO_EXCLUSIVE`) | `renamex_np(RENAME_EXCL)`; ENOTSUP | `renameat2(RENAME_NOREPLACE)`; EINVAL, ENOSYS |
//! | [`sync_dir`]: a folder's entries flushed to the drive itself (`engine/moving.rs`) | [`sync`]: `F_FULLFSYNC`, else `fsync` | `fsync` |
//! | `cases`: whether a drive tells cases apart ([`Names::of`]) | `pathconf` | a name that's there, looked up in another case |
//! | `largest_file`: the largest file a drive holds ([`Names::largest_file`]) | `pathconf` | FAT, by [`fs_kind`] |
//! | `windows_names`: whether a drive takes only names Windows does ([`Names::has_characters_for`]) | no | FAT and exFAT, by [`fs_kind`] |
//! | `composed`: Unicode's forms of a name as one ([`Names`]) | Foundation's NFC | as it is |
//!
//! What's the same on both, as on any Unix, is `unix.rs`:
//!
//! | What | How |
//! |---|---|
//! | [`room`]: whether items may all go to the Trash at once (`engine/trash.rs`) | yes: only Windows' bin erases what's too much |
//! | [`socket`]: the service's socket (`run.rs`) | a Unix socket, tokio's |
//! | [`leave_start_folder`]: letting go of the folder it was started in (`main.rs`) | nothing to do |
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
//! What Windows does with files (`windows/`); each says why there:
//!
//! | What | How |
//! |---|---|
//! | [`fs`]: which file is which | the volume's serial number and the file's, asked of a handle (`GetFileInformationByHandle`); a drive that isn't NTFS, or a share that doesn't say it is, is refused |
//! | [`fs`]: opening one never through a link | `FILE_FLAG_OPEN_REPARSE_POINT`, then the reparse tag; shared to read, write and delete |
//! | [`rename_excl`], [`put`] | `MoveFileExW`, to replace and copy nothing, written through; tried again while something is in use, 2 s for a whole operation |
//! | [`rename_at_once`]: [`rename_excl`] where a copy follows if it fails (`engine/moving.rs`) | not tried again; on Unix nothing is |
//! | [`trash`], [`untrashed`] | a rename into the drive's `$Recycle.Bin`, with the entry Explorer lists it by; never the shell's own way, which may erase. What's larger than the bin may hold is refused whole first (`room`) |
//! | [`sync_dir`], [`sync_name`] | `FlushFileBuffers` on the folder, which no share takes; on the file renamed, which Unix has no need of |
//! | [`disk`], [`drive_at`], [`drive`] | the volume the folder's files are on; the drive's letter or share in the path |
//! | [`rename_reaches`]: whether a rename goes from one folder of a volume to another (`engine/moving.rs`) | not between two shares of one drive, nor a share and the drive itself; on Unix always |
//! | [`fs_kind`], [`tick`], `largest_file` | `GetVolumeInformationW`; none for NTFS, else 2 s; FAT's |
//! | `cases` | the folder's own flag (`FileCaseSensitiveInfo`) |
//! | `windows_names`, `composed` | every drive; as it is |
//!
//! What else the service asks of it:
//!
//! | What | How |
//! |---|---|
//! | [`socket`] | a named pipe, tokio's: this user's alone, and none of the network's |
//! | [`leave_start_folder`] | the working folder moved to the top of the data folder's drive |
//! | [`Assertion`] | a power request, for the system alone |
//! | [`mounts()`] | the same hidden window's `WM_DEVICECHANGE`: a letter given to a drive or a share, or taken from it |
//! | [`interfaces`] | `GetAdaptersAddresses`; a tunnel by the adapter's type |
//! | [`Quit`] | a hidden window's `WM_CLOSE` and `WM_ENDSESSION`; Ctrl+C, Ctrl+Break and the terminal closed |
//! | [`make_private`] | a folder that's this user's: its own list of rights, passed on to what's in it: this user, the system, its administrators. An elevated service makes it, and all it makes later, this user's |
//! | [`rotate_stderr`] | the file renamed, a new one made stderr's handle |
//! | [`raise_open_files`] | nothing to raise |
//! | [`exit_now`] | `TerminateProcess` |
//!
//! An [`Assertion`] (from `prevent_idle_sleep`) is let go by `release` only, on both: one dropped
//! is held until the process ends. Which [`Hold`] to ask for, and what to do when it's refused, is
//! `awake`'s.

mod file_key;
#[cfg(test)]
mod file_tests;
#[cfg(any(target_os = "linux", all(test, unix)))]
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

#[cfg(target_os = "linux")]
use linux as sys;
#[cfg(target_os = "macos")]
use macos as sys;
#[cfg(windows)]
use windows as sys;

use std::sync::OnceLock;

use proto::AbsolutePath;
use tokio::sync::watch as signal;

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

/// A folder's disk: where it's mounted, what it's called and what's free there ([`disk`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    /// Where its file system is mounted: folders with the same one are on the same disk.
    pub mount: AbsolutePath,
    /// "Macintosh HD", "MyDisk": the volume's localized name, else the mount's last part.
    pub name: String,
    /// As the system shows it: on the Mac Finder's figure, with purgeable space (caches, iCloud
    /// copies) counted as free; `statfs`'s or `statvfs`'s where the volume gives none.
    pub free_bytes: u64,
}

/// What a system says of a disk, before [`Disk`] settles on one figure and one name.
#[derive(Clone)]
struct Figures {
    mount: std::path::PathBuf,
    /// What's free there for an unprivileged process, as `statfs` or `statvfs` says.
    statfs_free: u64,
    /// What the system shows as free, purgeable space counted: Finder's
    /// (`NSURLVolumeAvailableCapacityForImportantUsageKey`), `None` where the volume gives none.
    important_free: Option<u64>,
    /// The volume's localized name, `None` where it gives none.
    name: Option<String>,
}

impl Disk {
    /// The one figure and name: Finder's free space unless it's below `statfs`'s, which counts what's
    /// purgeable on top of what `statfs` says is free, so one below isn't a figure (HFS+ and exFAT
    /// volumes answer 0, measured on disk images), and `statfs`'s stands for them, as it does when
    /// there's none. A name is the system's, else the mount's last part (the whole mount for `/`).
    fn from(figures: Figures) -> Option<Self> {
        let Figures { mount, statfs_free, important_free, name } = figures;
        let free_bytes = important_free.filter(|&f| f >= statfs_free).unwrap_or(statfs_free);
        let name =
            name.filter(|n| !n.is_empty()).unwrap_or_else(|| mount.file_name().unwrap_or(mount.as_os_str()).to_string_lossy().into_owned());
        Some(Self { mount: AbsolutePath::new(mount).ok()?, name, free_bytes })
    }
}

/// How fresh a [`disk`] reading must be: part of the question, so a caller says what it needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fresh {
    /// Asked of the system now (and kept for [`Fresh::Recent`]).
    Now,
    /// What was read within the last second or so will do, as the Mac keeps Finder's figures; where
    /// nothing is kept, the same as [`Fresh::Now`].
    Recent,
}

/// The disk `folder` is on, or `None` when it can't be reached. A call into the system: it may
/// block on a network volume that stops answering, so it's made from a probe's own thread, never the
/// actor's.
pub fn disk(folder: &std::path::Path, fresh: Fresh) -> Option<Disk> {
    #[cfg(test)]
    if let Some(figures) = fake::of(folder) {
        return Disk::from(figures);
    }
    Disk::from(sys::figures(folder, fresh)?)
}

/// Moves whenever something was mounted or unmounted, wherever; `None` where the system doesn't say, and its sender gone once
/// it stops saying. One thread for the process hears of it, started at the first call, asleep in the kernel till then.
pub fn mounts() -> Option<signal::Receiver<()>> {
    static MOVES: OnceLock<Option<signal::Receiver<()>>> = OnceLock::new();
    let hears = || -> std::io::Result<_> {
        let mut events = MountEvents::new()?;
        let (moves, moved) = signal::channel(());
        std::thread::Builder::new().name("mounts".into()).spawn(move || {
            loop {
                if let Err(e) = events.wait() {
                    return tracing::warn!(error = %e, "no longer told of mounts and unmounts");
                }
                moves.send_replace(());
            }
        })?;
        Ok(moved)
    };
    let started = MOVES.get_or_init(|| hears().inspect_err(|e| tracing::warn!(error = %e, "not told of mounts and unmounts")).ok());
    started.clone()
}

/// Every drive is one with no `F_FULLFSYNC`, for the process.
#[cfg(all(test, unix))]
pub static NO_FULL_SYNC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Flushes `file` to the drive itself. `sync_all` on a Mac is `F_FULLFSYNC` alone, which Samba's shares may not have (ENOTSUP):
/// `fsync` then, which has the server told to flush it.
pub fn sync(file: &std::fs::File) -> std::io::Result<()> {
    #[cfg(all(test, unix))]
    let synced = match NO_FULL_SYNC.load(std::sync::atomic::Ordering::SeqCst) {
        true => Err(fs::failed(Why::CantDo)),
        false => file.sync_all(),
    };
    #[cfg(not(all(test, unix)))]
    let synced = file.sync_all();
    match synced {
        #[cfg(unix)]
        Err(e) if fs::why(&e) == Some(Why::CantDo) => unix::fsync(file),
        synced => synced,
    }
}

/// Before a file just written is given its time: a Mac sends what was written to an SMB share only as it's flushed, and the server
/// may then stamp it with that moment instead.
pub fn sent(file: &std::fs::File) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    unix::fsync(file)?;
    let _ = file;
    Ok(())
}

#[cfg(test)]
mod fake {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use super::Figures;

    static DISKS: Mutex<Vec<(PathBuf, Figures)>> = Mutex::new(Vec::new());

    /// The fake disk `folder` is under, if one was made.
    pub fn of(folder: &Path) -> Option<Figures> {
        let disks = DISKS.lock().unwrap();
        let (_, figures) = disks.iter().rev().find(|(under, _)| folder.starts_with(under))?;
        Some(figures.clone())
    }

    pub fn add(under: &Path, figures: Figures) {
        DISKS.lock().unwrap().push((under.to_path_buf(), figures));
    }
}

/// Makes every folder under `under` a disk of its own mounted there, with `statfs_free` free as
/// `statfs` says and `important_free` as the system shows it, purgeable space counted. For tests
/// of what reads a disk's free space.
#[cfg(test)]
pub fn fake_disk(under: &std::path::Path, statfs_free: u64, important_free: Option<u64>) {
    fake::add(under, Figures { mount: under.to_path_buf(), statfs_free, important_free, name: None });
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        /// A disk's free space is the system's figure (Finder's, purgeable counted) when the volume
        /// gives one and it's never below `statfs`'s; `statfs`'s is the fallback when it gives
        /// nothing, or less (some network, HFS+ or FAT volumes). A disk is called by the system's
        /// name, else by its mount's last part.
        #[test]
        fn the_systems_figure_is_used_and_statfs_is_the_fallback(important in proptest::option::of(any::<u64>()), statfs in any::<u64>(), name in proptest::option::of("[A-Za-z ]{0,8}")) {
            let mount = if cfg!(windows) { r"C:\Backup" } else { "/Volumes/Backup" };
            let disk = Disk::from(Figures { mount: mount.into(), statfs_free: statfs, important_free: important, name: name.clone() }).unwrap();
            prop_assert_eq!(disk.free_bytes, match important {
                Some(f) if f >= statfs => f,
                _ => statfs,
            });
            prop_assert_eq!(disk.name.as_str(), match &name {
                Some(n) if !n.is_empty() => n.as_str(),
                _ => "Backup",
            });
        }
    }

    #[test]
    fn the_root_with_no_name_is_called_by_its_mount() {
        let mount = if cfg!(windows) { r"C:\" } else { "/" };
        let root = Figures { mount: mount.into(), statfs_free: 0, important_free: None, name: None };
        assert_eq!(Disk::from(root).unwrap().name, mount);
    }

    /// The system itself, which can't be generated: a temp folder is on a disk whose mount is on that
    /// same disk (not always above it as a path: macOS links `/private/var` into the data volume),
    /// and a missing folder on none.
    #[test]
    fn the_system_names_the_disk_a_folder_is_on() {
        let dir = tempfile::tempdir().unwrap();
        let disk = disk(dir.path(), Fresh::Now).expect("a disk");
        assert_eq!(super::disk(disk.mount.as_ref(), Fresh::Now).map(|d| d.mount), Some(disk.mount.clone()));
        assert!(disk.free_bytes > 0);
        assert_eq!(super::disk(&dir.path().join("missing"), Fresh::Now), None);
    }
}
