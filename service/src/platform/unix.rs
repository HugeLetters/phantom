//! What macOS and Linux do alike.

use std::ffi::CString;
use std::fs::{self, OpenOptions, Permissions};
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use tokio::signal::unix::{Signal, SignalKind, signal};

use super::Interface;

/// The service's socket, and a client's connection to it.
pub mod socket {
    pub use tokio::net::unix::{OwnedReadHalf as ReadHalf, OwnedWriteHalf as WriteHalf};
    pub use tokio::net::{UnixListener as Listener, UnixStream as Stream};

    /// Removes the socket at `path`, if one is there.
    pub fn remove(path: &std::path::Path) {
        let _ = std::fs::remove_file(path);
    }

    /// A client's end, for a test.
    #[cfg(test)]
    pub async fn connect(path: &std::path::Path) -> std::io::Result<Stream> {
        Stream::connect(path).await
    }
}

/// Nothing here: the folder a program was started in can be renamed and deleted all the same.
///
/// # Safety
/// None needed; Windows' own has a rule.
pub unsafe fn leave_start_folder() -> io::Result<()> {
    Ok(())
}

/// Flushes `dir`'s entries to the drive itself (`F_FULLFSYNC`; `fsync` where that isn't had), so
/// what was renamed or made in it is there before anything relies on it.
pub fn sync_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let d = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(dir)?;
    if super::full_fsync(&d) {
        return Ok(());
    }
    d.sync_all()
}

/// Flushes the entries of `dir`, a folder of Phantom's own data, which the person may have made a link to another: through it.
pub fn sync_own_dir(dir: &Path) -> io::Result<()> {
    fs::File::open(dir)?.sync_all()
}

/// Whether a socket can be at `path`: a Unix socket's address holds about a hundred bytes (104 on a
/// Mac, 108 on Linux), `bind` says only "path must be shorter than SUN_LEN" otherwise, which a
/// person who sees "the service didn't start" can't act on (#1157).
pub fn socket_path_fits(path: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: an all-zero sockaddr_un is valid.
    let room = unsafe { std::mem::zeroed::<libc::sockaddr_un>() }.sun_path.len() - 1;
    let len = path.as_os_str().as_bytes().len();
    if len <= room {
        return Ok(());
    }
    let folder = path.parent().map_or(0, |p| p.as_os_str().len());
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        format!(
            "the data folder's path is too long: the service's socket, {} ({len} bytes), can be at most {room}; use a data folder whose path is at most {} bytes (now {folder})",
            path.display(),
            room.saturating_sub(len - folder),
        ),
    ))
}

/// A drive with no exclusive rename, for tests: while it's set, [`rename_excl`] fails as this
/// system's call does on one (Linux's EINVAL, macOS's ENOTSUP). A flag of the process (a test runs in a
/// process of its own), as the engine's tasks run on other threads.
#[cfg(test)]
pub static NO_EXCLUSIVE_RENAME: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Renames `from` to `to` only if nothing is at `to`: the check and the move are one step. A drive
/// that can't do that fails with ENOTSUP, whatever the system said (`NO_EXCLUSIVE`: Linux's NFS and
/// FUSE say EINVAL), so [`super::fs::why`] says [`super::Why::CantDo`] on both. Linux's EINVAL also
/// means a folder moved into itself, which no caller asks: each renames a file, or an item in the Trash
/// back to the path it had.
pub fn rename_excl(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(test)]
    let renamed = match NO_EXCLUSIVE_RENAME.load(std::sync::atomic::Ordering::SeqCst) {
        true => Err(io::Error::from_raw_os_error(super::NO_EXCLUSIVE[0])),
        false => super::rename_noreplace(from, to),
    };
    #[cfg(not(test))]
    let renamed = super::rename_noreplace(from, to);
    match renamed {
        Err(e) if e.raw_os_error().is_some_and(|code| super::NO_EXCLUSIVE.contains(&code)) => {
            Err(io::Error::from_raw_os_error(libc::ENOTSUP))
        }
        done => done,
    }
}

/// [`rename_excl`], which never waits here, for a caller that copies what can't be renamed.
pub fn rename_at_once(from: &Path, to: &Path) -> io::Result<()> {
    rename_excl(from, to)
}

/// Moves the file or folder `from` to `to`, on the same drive, never over anything at `to`: renamed
/// ([`rename_excl`]), or on a drive that can't do that (NFS, some FUSE): a file linked at `to` (a hard
/// link never replaces: EEXIST) and then its name at `from` removed; a folder renamed only if nothing
/// is at `to`, since a folder's rename fails over anything but an empty folder (ENOTEMPTY, ENOTDIR),
/// and an empty one put there in between leaves what a merge into it would (rule 9). Keeps the file or
/// folder itself: its inode. A drive with no hard links either (exFAT) fails with the link's error.
/// A file cut short between its link and the removal has both names, one file.
pub fn put(from: &Path, to: &Path) -> io::Result<()> {
    match rename_excl(from, to) {
        Err(e) if super::fs::why(&e) == Some(super::Why::CantDo) => {}
        done => return done,
    }
    if !fs::symlink_metadata(from)?.file_type().is_dir() {
        fs::hard_link(from, to)?;
        return fs::remove_file(from);
    }
    match fs::symlink_metadata(to) {
        Ok(_) => Err(io::Error::from_raw_os_error(libc::EEXIST)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::rename(from, to),
        Err(e) => Err(e),
    }
}

/// Has the client of the network drive `path` is on ask the server what the file there is now: opened for writing, with nothing
/// written (macOS's SMB asks only then), or to read only if it may only be read, and flushed (its NFS only then).
pub(super) fn ask_server(path: &Path) -> io::Result<()> {
    let ask = || {
        let file = super::fs::open_again(path, true)
            .or_else(|e| if super::fs::why(&e) == Some(super::fs::Why::Denied) { super::fs::open_again(path, false) } else { Err(e) })?;
        // SAFETY: a file open through the call. Not `sync_all`, macOS's `F_FULLFSYNC`, which Samba's shares may refuse.
        match unsafe { libc::fsync(file.as_raw_fd()) } {
            0 => super::sys::forget(&file, path),
            _ => Err(io::Error::last_os_error()),
        }
    };
    // Another file took its place since it was last asked: that one is asked about then.
    ask().or_else(|e| if e.kind() == io::ErrorKind::StaleNetworkFileHandle { ask() } else { Err(e) })
}

/// `path` as a system call takes it.
pub(super) fn c_path(path: &Path) -> io::Result<CString> {
    use std::os::unix::ffi::OsStrExt;
    CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other)
}

/// Whether the folder at `path` is on a network drive Phantom can't use: only Windows has any.
pub fn refuses_network_drive(_path: &Path) -> bool {
    false
}

/// Nothing more to do for a file's new name once its folder is flushed (`sync_dir`).
pub fn sync_name(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// The process asked to quit. Until [`watch`](Quit::watch) it ends at once; from then on it doesn't.
pub struct Quit {
    sigterm: Signal,
    sigint: Signal,
}

impl Quit {
    pub fn watch() -> io::Result<Self> {
        Ok(Self { sigterm: signal(SignalKind::terminate())?, sigint: signal(SignalKind::interrupt())? })
    }

    /// Waits until it is, and says how.
    pub async fn asked(&mut self) -> &'static str {
        tokio::select! {
            _ = self.sigterm.recv() => "SIGTERM",
            _ = self.sigint.recv() => "SIGINT",
        }
    }
}

/// Lets no other user into `folder`.
pub fn make_private(folder: &Path) -> io::Result<()> {
    fs::set_permissions(folder, Permissions::from_mode(0o700))
}

/// Fills `bits` from the system's random source.
pub fn random(bits: &mut [u8]) -> io::Result<()> {
    io::Read::read_exact(&mut fs::File::open("/dev/urandom")?, bits)
}

/// Lets a test take the folder `at` away, as a drive taken out goes, while files in it are open: any folder can be renamed.
#[cfg(test)]
pub fn removable(_at: &Path) {}

/// Ends the process at once with `code`: no destructors, no `atexit` handlers, no flushing, any of
/// which could wait on what the thread that's stuck holds. What's logged is already out: the log
/// goes to stderr, which nothing buffers.
pub fn exit_now(code: i32) -> ! {
    // SAFETY: `_exit` takes no pointer and never returns.
    unsafe { libc::_exit(code) }
}

/// Every address of this machine's network interfaces; none if it won't say.
pub fn interfaces() -> Vec<Interface> {
    use std::net::{Ipv4Addr, Ipv6Addr};
    let mut first = std::ptr::null_mut();
    // SAFETY: `first` is a place for the list, which `freeifaddrs` frees below.
    if unsafe { libc::getifaddrs(&mut first) } != 0 {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut at = first;
    // SAFETY: each item is the list's, not freed yet; the last one's `ifa_next` is null.
    while let Some(interface) = unsafe { at.as_ref() } {
        at = interface.ifa_next;
        // SAFETY: null (an interface with no address) or the list's.
        let Some(address) = (unsafe { interface.ifa_addr.as_ref() }) else { continue };
        let ip = match i32::from(address.sa_family) {
            // SAFETY: the family says which address it is.
            libc::AF_INET => {
                Ipv4Addr::from(u32::from_be(unsafe { *interface.ifa_addr.cast::<libc::sockaddr_in>() }.sin_addr.s_addr)).into()
            }
            // SAFETY: as above.
            libc::AF_INET6 => Ipv6Addr::from(unsafe { *interface.ifa_addr.cast::<libc::sockaddr_in6>() }.sin6_addr.s6_addr).into(),
            _ => continue,
        };
        found.push(Interface { ip, tunnel: interface.ifa_flags & libc::IFF_POINTOPOINT as u32 != 0 });
    }
    // SAFETY: the list `getifaddrs` made, freed once.
    unsafe { libc::freeifaddrs(first) };
    found
}

/// Rotates `log`, if it's the file stderr writes to and has reached `cap`: true when it did.
pub fn rotate_stderr(log: &Path, cap: u64) -> io::Result<bool> {
    rotate_if_full(log, cap, io::stderr().as_fd())
}

/// The rotated file's name: `service.log.1`, the one before the current log.
fn rotated(log: &Path) -> PathBuf {
    let mut name = log.as_os_str().to_owned();
    name.push(".1");
    name.into()
}

/// Rotates `log` if `fd` is that file and has reached `cap`: true when it did.
fn rotate_if_full(log: &Path, cap: u64, fd: BorrowedFd<'_>) -> io::Result<bool> {
    // One fstat, no dup: the common path, a log below the cap, costs this alone.
    let mut open = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: `fd` is open for the call, and fstat fills `open` when it returns 0.
    if unsafe { libc::fstat(fd.as_raw_fd(), open.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fstat succeeded.
    let open = unsafe { open.assume_init() };
    if open.st_mode & libc::S_IFMT != libc::S_IFREG || (open.st_size as u64) < cap {
        return Ok(false);
    }
    // Not the data dir's log (a test's own file), or already moved by another process.
    let Ok(at_path) = fs::metadata(log) else { return Ok(false) };
    if (at_path.dev() as _, at_path.ino() as _) != (open.st_dev, open.st_ino) {
        return Ok(false);
    }
    // The new file first: if it can't be made, the log keeps growing as before.
    let new = OpenOptions::new().create(true).append(true).open(rotated(log).with_extension("new"))?;
    fs::rename(log, rotated(log))?;
    fs::rename(rotated(log).with_extension("new"), log)?;
    // SAFETY: both are open descriptors we own; dup2 replaces `fd`'s target atomically.
    if unsafe { libc::dup2(new.as_raw_fd(), fd.as_raw_fd()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(true)
}

/// Gives what's at `path` the permissions `mode`.
#[cfg(test)]
pub fn set_mode(path: impl AsRef<Path>, mode: u32) -> io::Result<()> {
    fs::set_permissions(path, Permissions::from_mode(mode))
}

/// Makes `link` a symbolic link to `to`, a file, a folder or nothing.
#[cfg(test)]
pub fn symlink(to: impl AsRef<Path>, link: impl AsRef<Path>) -> io::Result<()> {
    std::os::unix::fs::symlink(to, link)
}

/// What tells `file`'s handle from the process's others, in [`open_handles`].
#[cfg(test)]
pub fn handle_number(file: &fs::File) -> usize {
    file.as_raw_fd() as usize
}

/// Every handle this process has open, and the drive and number of the file each is of.
#[cfg(test)]
pub fn open_handles() -> Vec<(usize, (u64, u64))> {
    // SAFETY: takes nothing.
    let max = unsafe { libc::getdtablesize() };
    let of = |fd| {
        // SAFETY: `fstat` only writes into `stat`, and fails on a number that isn't open.
        let (told, stat) = unsafe {
            let mut stat: libc::stat = std::mem::zeroed();
            (libc::fstat(fd, &mut stat), stat)
        };
        (told == 0).then_some((fd as usize, (stat.st_dev as _, stat.st_ino as _)))
    };
    (0..max).filter_map(of).collect()
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::Write;

    use super::*;

    fn append(log: &Path) -> File {
        OpenOptions::new().create(true).append(true).open(log).unwrap()
    }

    /// A file that may only be read can be asked about all the same: a Move erases it once it's carried (#1897).
    #[test]
    fn a_file_that_may_only_be_read_can_be_asked_about() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        fs::write(&path, [1; 8]).unwrap();
        crate::platform::set_mode(&path, 0o444).unwrap();
        ask_server(&path).unwrap();
    }

    #[test]
    fn a_full_log_becomes_the_rotated_one_and_the_descriptor_follows() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("service.log");
        let mut out = append(&log);
        out.write_all(b"0123456789").unwrap();

        // Below the cap: nothing moves.
        assert!(!rotate_if_full(&log, 11, out.as_fd()).unwrap());
        assert!(!rotated(&log).exists());

        assert!(rotate_if_full(&log, 10, out.as_fd()).unwrap());
        assert_eq!(fs::read(rotated(&log)).unwrap(), b"0123456789");
        assert_eq!(fs::read(&log).unwrap(), b"");
        out.write_all(b"new").unwrap();
        assert_eq!(fs::read(&log).unwrap(), b"new");

        // Another rotation replaces the rotated file: only one is kept.
        out.write_all(b"1234567").unwrap();
        assert!(rotate_if_full(&log, 10, out.as_fd()).unwrap());
        assert_eq!(fs::read(rotated(&log)).unwrap(), b"new1234567");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2, "no stray file");
    }

    #[test]
    fn a_file_that_isnt_the_log_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("service.log");
        let mut own = append(&dir.path().join("own.log"));
        own.write_all(b"0123456789").unwrap();
        // No service.log at all, then one that is another file.
        assert!(!rotate_if_full(&log, 1, own.as_fd()).unwrap());
        append(&log);
        assert!(!rotate_if_full(&log, 1, own.as_fd()).unwrap());
        assert!(!rotated(&log).exists());
    }
}
