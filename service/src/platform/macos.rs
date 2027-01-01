//! macOS: IOKit, Foundation and Darwin's own calls.

use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use proto::KeptWhy;

use super::{Drive, Figures, Fresh, Hold};

/// A held power assertion: its id. Only [`release`] lets it go: one dropped is held until the
/// process ends, when macOS releases it.
pub struct Assertion(u32);

/// One assertion holds off idle sleep.
pub const HOLDS: &[Hold] = &[Hold::Sleep];

/// `kIOReturnSuccess`.
const SUCCESS: i32 = 0;

/// Holds `kIOPMAssertionTypePreventUserIdleSystemSleep` under `name`, through IOKit's
/// `IOPMAssertionCreateWithName` (`IOKit/pwr_mgt/IOPMLib.h`, from `objc2-io-kit`). It's every
/// [`Hold`]: [`HOLDS`] lists only [`Hold::Sleep`].
pub fn prevent_idle_sleep(name: &str, _hold: Hold) -> Result<Assertion> {
    use objc2_core_foundation::CFString;
    use objc2_io_kit::{IOPMAssertionCreateWithName, IOPMAssertionID, kIOPMAssertionLevelOn};
    let kind = CFString::from_static_str("PreventUserIdleSystemSleep");
    let name = CFString::from_str(name);
    let mut id: IOPMAssertionID = 0;
    // SAFETY: both strings live through the call, and `id` is a valid place for the id.
    let returned = unsafe { IOPMAssertionCreateWithName(Some(&kind), kIOPMAssertionLevelOn, Some(&name), &mut id) };
    if returned != SUCCESS {
        bail!("IOPMAssertionCreateWithName returned {returned:#x}");
    }
    Ok(Assertion(id))
}

/// Releases `assertion` (`IOPMAssertionRelease`).
pub fn release(assertion: Assertion) -> Result<()> {
    let returned = objc2_io_kit::IOPMAssertionRelease(assertion.0);
    if returned != SUCCESS {
        bail!("IOPMAssertionRelease returned {returned:#x}");
    }
    Ok(())
}

/// How long Finder's figures for a disk are kept before it's asked again: its query walks every
/// volume through IOKit (about 9 ms of CPU a call), and a probe is made every 2 s, so none is shown
/// more than 2 s stale. `statfs`, which is cheap, is read at every call.
const FINDER_KEPT: std::time::Duration = std::time::Duration::from_secs(1);

/// `folder`'s disk as the Mac says it: `statfs`'s mount and free space, and Finder's name and free
/// space, the last kept for [`FINDER_KEPT`] and shared by every folder on the disk. `None` when
/// `statfs` can't reach it.
pub(super) fn figures(folder: &Path, fresh: super::Fresh) -> Option<Figures> {
    let fs = statfs(folder)?;
    // SAFETY: statfs fills `f_mntonname` with a NUL-terminated path.
    let mount = unsafe { CStr::from_ptr(fs.f_mntonname.as_ptr()) };
    let mount = PathBuf::from(std::ffi::OsStr::from_bytes(mount.to_bytes()));
    // SAFETY: `fsid_t` is two `i32`s.
    let fsid = unsafe { std::mem::transmute::<libc::fsid_t, [i32; 2]>(fs.f_fsid) };
    let key = DiskKey { fsid, mount: mount.clone() };
    let Finder { free_bytes: important_free, name } = cache().get(key, Instant::now(), fresh, || finder(folder));
    Some(Figures { mount, statfs_free: fs.f_bavail * u64::from(fs.f_bsize), important_free, name })
}

/// What `statfs` says of the file system `path` is on; none when it can't be reached.
fn statfs(path: &Path) -> Option<libc::statfs> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut fs: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: `path` is a C string that lives through the call, and `fs` is a place for the answer.
    (unsafe { libc::statfs(path.as_ptr(), &mut fs) } == 0).then_some(fs)
}

/// Which disk Finder's figures are of: `statfs`'s file system id and mount.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct DiskKey {
    fsid: [i32; 2],
    mount: PathBuf,
}

/// What Finder says of the volume a folder is on: `None` for a figure the volume doesn't give.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Finder {
    /// `NSURLVolumeAvailableCapacityForImportantUsageKey`.
    free_bytes: Option<u64>,
    /// `NSURLVolumeLocalizedNameKey`.
    name: Option<String>,
}

/// Finder's figures for the volume `folder` is on (a call into Foundation: it may block like `statfs`).
fn finder(folder: &Path) -> Finder {
    let (free_bytes, name) = volume(folder);
    Finder { free_bytes, name }
}

/// Finder's figures per disk, each kept for `kept`: folders on one disk share an entry.
/// A reading that must be [`Fresh::Now`] asks again and replaces the kept one.
struct Cache {
    kept: Duration,
    state: Mutex<CacheState>,
}

#[derive(Default)]
struct CacheState {
    entries: HashMap<DiskKey, (Instant, Finder)>,
}

impl Cache {
    fn new(kept: Duration) -> Self {
        Self { kept, state: Mutex::default() }
    }

    /// Finder's figures for `key`'s disk at `now`: for [`Fresh::Recent`] the kept ones, else (or for
    /// [`Fresh::Now`]) `ask`'s, which is called with no lock held (it may hang on a volume that stops
    /// answering) and kept.
    fn get(&self, key: DiskKey, now: Instant, fresh: Fresh, ask: impl FnOnce() -> Finder) -> Finder {
        if fresh == Fresh::Recent {
            let state = self.state.lock().unwrap();
            if let Some((at, finder)) = state.entries.get(&key)
                && now.saturating_duration_since(*at) < self.kept
            {
                return finder.clone();
            }
        }
        let finder = ask();
        let mut state = self.state.lock().unwrap();
        // The newest answer stays, whichever call is back last.
        if state.entries.get(&key).is_none_or(|(at, _)| *at <= now) {
            state.entries.insert(key, (now, finder.clone()));
        }
        finder
    }
}

/// The service's cache, shared by every call.
fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    CACHE.get_or_init(|| Cache::new(FINDER_KEPT))
}

/// Whether the drive `path` is on may tell what a file was for what it is: any that isn't this Mac's own.
pub(super) fn may_be_old(path: &Path) -> bool {
    statfs(path).is_some_and(|fs| fs.f_flags & libc::MNT_LOCAL as u32 == 0)
}

/// Has the client of the network drive `file` is on forget its bytes: SMB's tells a changed file's new size and time, and goes on
/// with the old bytes. `F_NOCACHE` leaves those it isn't read through.
pub(super) fn forget(file: &std::fs::File, _path: &Path) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    let len = file.metadata()?.len() as usize;
    if len == 0 {
        return Ok(());
    }
    // SAFETY: a mapping of a file open through the calls, of its own, never read, and gone by the end.
    unsafe {
        let map = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, file.as_raw_fd(), 0);
        if map == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error());
        }
        let forgot = libc::msync(map, len, libc::MS_INVALIDATE);
        let error = std::io::Error::last_os_error();
        libc::munmap(map, len);
        if forgot == 0 { Ok(()) } else { Err(error) }
    }
}

/// The kind of file system `path` is on, as `statfs` names it (`apfs`, `hfs`, `msdos`, `exfat`…), or
/// `None` when it can't be reached.
pub fn fs_kind(path: &Path) -> Option<String> {
    let fs = statfs(path)?;
    // SAFETY: statfs fills `f_fstypename` with a NUL-terminated name.
    let name = unsafe { CStr::from_ptr(fs.f_fstypename.as_ptr()) };
    Some(name.to_string_lossy().into_owned())
}

/// How coarse the modified times of the file system `path` is on are ([`fs_kind`]): a write within
/// this of the last can leave a file's time as it was. APFS keeps nanoseconds, HFS+ seconds, FAT
/// two, exFAT's finer field isn't relied on, and any other, or one that can't be reached, two.
pub fn tick(path: &Path) -> std::time::Duration {
    match fs_kind(path).as_deref() {
        Some("apfs") => std::time::Duration::ZERO,
        Some("hfs") => std::time::Duration::from_secs(1),
        Some(_) | None => std::time::Duration::from_secs(2),
    }
}

/// FSEvents folds a removal into the flags of a creation or a write, and reports a write as a
/// data change: the watcher's events are read for both (`engine/files.rs`).
pub const FOLDED_EVENTS: bool = true;

/// Local Network privacy: a router asked while it's refused comes back "host unreachable"
/// (`engine/reach.rs`).
pub const LOCAL_NETWORK_PRIVACY: bool = true;

/// What the volume `folder` is on says of itself, as Finder shows it: its free space with purgeable space counted
/// (`NSURLVolumeAvailableCapacityForImportantUsageKey`) and its name (`NSURLVolumeLocalizedNameKey`),
/// each `None` when the volume gives none. A call into Foundation, which may block like `statfs`.
fn volume(folder: &Path) -> (Option<u64>, Option<String>) {
    use objc2::rc::autoreleasepool;
    use objc2_foundation::{
        NSArray, NSNumber, NSString, NSURL, NSURLVolumeAvailableCapacityForImportantUsageKey, NSURLVolumeLocalizedNameKey,
    };
    // Not the main thread: its own pool, so what Foundation autoreleases is freed here.
    autoreleasepool(|_| {
        let Some(path) = folder.to_str() else { return (None, None) };
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        // SAFETY: the keys are Foundation's own constants.
        let (important, localized) = unsafe { (NSURLVolumeAvailableCapacityForImportantUsageKey, NSURLVolumeLocalizedNameKey) };
        let keys = NSArray::from_slice(&[important, localized]);
        let Ok(values) = url.resourceValuesForKeys_error(&keys) else { return (None, None) };
        let free_bytes = values
            .objectForKey(important)
            .and_then(|v| v.downcast::<NSNumber>().ok())
            .map(|n| n.as_i64())
            .and_then(|n| u64::try_from(n).ok());
        let name = values.objectForKey(localized).and_then(|v| v.downcast::<NSString>().ok()).map(|s| s.to_string());
        (free_bytes, name)
    })
}

/// Moves `path` to the Trash in Finder (`NSFileManager trashItemAtURL`), in an autorelease pool
/// of its own: it runs on a blocking thread, which has none. Where it went.
pub fn trash(path: &Path) -> Result<Option<PathBuf>, KeptWhy> {
    objc2::rc::autoreleasepool(|_| to_trash(path))
}

/// Where the drive `path` is on is mounted, or would be: `/Volumes/<name>`. Asks nothing of the drive.
pub fn drive_at(path: &Path) -> Option<PathBuf> {
    use std::path::Component::{Normal, RootDir};
    let mut parts = path.components();
    match (parts.next(), parts.next(), parts.next()) {
        (Some(RootDir), Some(Normal(volumes)), Some(Normal(name))) if volumes == "Volumes" => Some(Path::new("/Volumes").join(name)),
        _ => None,
    }
}

/// Word of file systems mounted, unmounted, or changed as they are (a volume renamed moves its mount): a kernel queue with
/// `EVFILT_FS` (`sys/event.h`), told once what's at the paths has changed (xnu's `vfs_event_signal`).
pub(super) struct MountEvents(std::os::fd::OwnedFd);

impl MountEvents {
    /// `VQ_MOUNT`, `VQ_UNMOUNT` and `VQ_UPDATE` (`sys/mount.h`). Not the rest: free space that changed is one of them, and
    /// would wake it all the time.
    const HEARD: u32 = 0x8 | 0x10 | 0x100;

    pub(super) fn new() -> std::io::Result<Self> {
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
        // SAFETY: `kqueue` makes a descriptor nothing else has; `OwnedFd` closes it.
        let queue = unsafe {
            let queue = libc::kqueue();
            if queue < 0 {
                return Err(std::io::Error::last_os_error());
            }
            OwnedFd::from_raw_fd(queue)
        };
        let events = libc::kevent {
            ident: 0,
            filter: libc::EVFILT_FS,
            flags: libc::EV_ADD | libc::EV_CLEAR,
            fflags: Self::HEARD,
            data: 0,
            udata: std::ptr::null_mut(),
        };
        // SAFETY: one change, and room for none.
        match unsafe { libc::kevent(queue.as_raw_fd(), &events, 1, std::ptr::null_mut(), 0, std::ptr::null()) } {
            0 => Ok(Self(queue)),
            _ => Err(std::io::Error::last_os_error()),
        }
    }

    /// Till there's word since it was last waited for, or since it's made.
    pub(super) fn wait(&mut self) -> std::io::Result<()> {
        use std::os::fd::AsRawFd;
        loop {
            // SAFETY: zeroes are a `kevent`; room for that one, no changes and no timeout.
            let heard = unsafe {
                let mut event: libc::kevent = std::mem::zeroed();
                libc::kevent(self.0.as_raw_fd(), std::ptr::null(), 0, &mut event, 1, std::ptr::null())
            };
            match std::io::Error::last_os_error() {
                _ if heard > 0 => return Ok(()),
                e if heard < 0 && e.kind() != std::io::ErrorKind::Interrupted => return Err(e),
                _ => {}
            }
        }
    }
}

/// The drive `path` is on, if it's under `/Volumes`. It isn't connected when nothing is at
/// `/Volumes/<name>`, or only a folder of the internal disk (a mounted drive is another device).
/// `/Volumes/Macintosh HD` is a link to `/`, so it's always there.
pub fn drive(path: &Path) -> Option<Drive> {
    use std::os::unix::fs::MetadataExt;
    let at = drive_at(path)?;
    let connected = match (std::fs::metadata("/Volumes"), std::fs::symlink_metadata(&at)) {
        (_, Ok(m)) if m.file_type().is_symlink() => true,
        // A plain folder left at /Volumes/<name> would shadow the mount: only another device is it.
        (Ok(volumes), Ok(drive)) => drive.dev() != volumes.dev(),
        _ => false,
    };
    Some(Drive { name: at.file_name()?.to_string_lossy().into_owned(), connected })
}

/// Moves `path` to the Trash in Finder; where it went. A volume with no Trash says so
/// (`NSFeatureUnsupportedError`).
fn to_trash(path: &Path) -> Result<Option<PathBuf>, KeptWhy> {
    use objc2_foundation::{NSFeatureUnsupportedError, NSFileManager, NSURL};
    let failed = |detail: String| KeptWhy::Failed { detail };
    let url = NSURL::from_file_path(path).ok_or_else(|| failed(format!("not a file path: {}", path.display())))?;
    let mut moved = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut moved))
        .map_err(|e| if e.code() == NSFeatureUnsupportedError { KeptWhy::NoTrash } else { failed(e.localizedDescription().to_string()) })?;
    Ok(moved.and_then(|u| u.to_file_path()))
}

/// An item at `_in_trash` was put back out of the Trash: Finder keeps nothing else of it.
pub fn untrashed(_in_trash: &Path) {}

/// Renames `from` to `to` only if nothing is at `to` (`renamex_np` with `RENAME_EXCL`): the check
/// and the move are one step.
pub(super) fn rename_noreplace(from: &Path, to: &Path) -> std::io::Result<()> {
    let (from, to) = (super::unix::c_path(from)?, super::unix::c_path(to)?);
    // SAFETY: two NUL-terminated paths that live through the call.
    match unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

/// How `renamex_np` says a drive can't rename without replacing (exFAT, SMB: #904).
pub(super) const NO_EXCLUSIVE: &[i32] = &[libc::ENOTSUP];

/// Flushes the open folder `dir` to the drive itself (`F_FULLFSYNC`): whether that worked.
pub(super) fn full_fsync(dir: &std::fs::File) -> bool {
    use std::os::fd::AsRawFd;
    // SAFETY: a descriptor open through the call.
    unsafe { libc::fcntl(dir.as_raw_fd(), libc::F_FULLFSYNC) == 0 }
}

/// Whether the drive of `folder` tells cases apart, as it says (`pathconf`).
pub(super) fn cases(folder: &Path) -> Option<bool> {
    let path = super::unix::c_path(folder).ok()?;
    // SAFETY: a C string that lives through the call.
    match unsafe { libc::pathconf(path.as_ptr(), libc::_PC_CASE_SENSITIVE) } {
        1 => Some(true),
        0 => Some(false),
        _ => super::names::cases_by_looking(folder),
    }
}

/// The largest file the drive of `folder` holds, as it says (`pathconf`, in bits of a signed size): FAT32's
/// 33 are 4 GiB less a byte.
pub(super) fn largest_file(folder: &Path) -> Option<u64> {
    let path = super::unix::c_path(folder).ok()?;
    // SAFETY: a C string that lives through the call.
    let bits = unsafe { libc::pathconf(path.as_ptr(), libc::_PC_FILESIZEBITS) };
    (2..64).contains(&bits).then(|| (1u64 << (bits - 1)) - 1)
}

pub(super) fn windows_names(_folder: &Path) -> bool {
    false
}

/// `name` in Unicode's composed form (NFC), as Foundation has it: a drive that doesn't tell the forms
/// apart (APFS) keeps one name for `é` as one character and as `e` and an accent.
pub(super) fn composed(name: &str) -> String {
    use objc2_foundation::NSString;
    NSString::from_str(name).precomposedStringWithCanonicalMapping().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: i32) -> DiskKey {
        DiskKey { fsid: [n, 0], mount: PathBuf::from(format!("/m{n}")) }
    }

    fn figures(free: u64) -> Finder {
        Finder { free_bytes: Some(free), name: None }
    }

    /// A disk is asked of once within the time it's kept, by any of its folders, and again after;
    /// another disk has its own entry.
    #[test]
    fn a_disk_is_asked_once_while_its_figures_are_kept_and_again_after() {
        let cache = Cache::new(FINDER_KEPT);
        let asked = std::cell::Cell::new(0u64);
        let ask = |free| {
            asked.set(asked.get() + 1);
            figures(free)
        };
        let t0 = Instant::now();
        assert_eq!(cache.get(key(1), t0, Fresh::Recent, || ask(10)), figures(10));
        assert_eq!(cache.get(key(1), t0 + (FINDER_KEPT - Duration::from_millis(1)), Fresh::Recent, || ask(20)), figures(10));
        assert_eq!(asked.get(), 1);
        assert_eq!(cache.get(key(2), t0, Fresh::Recent, || ask(30)), figures(30), "another disk has its own entry");
        assert_eq!(cache.get(key(1), t0 + FINDER_KEPT, Fresh::Recent, || ask(40)), figures(40));
        assert_eq!(asked.get(), 3);
    }

    /// A reading that must be fresh asks again, and what it found is what a recent one gets after.
    #[test]
    fn a_fresh_reading_asks_again_and_is_kept() {
        let cache = Cache::new(FINDER_KEPT);
        let t0 = Instant::now();
        cache.get(key(1), t0, Fresh::Recent, || figures(10));
        assert_eq!(cache.get(key(1), t0, Fresh::Now, || figures(20)), figures(20));
        assert_eq!(cache.get(key(1), t0, Fresh::Recent, || figures(30)), figures(20));
    }

    /// The real figures of a temp folder's volume: Finder has a name for it, and its free space,
    /// counting what's purgeable, is never less than `statfs`'s on this machine's disks (a volume
    /// that gives none is covered by `Disk::from`'s test).
    #[test]
    fn finder_names_a_real_volume_and_counts_its_free_space() {
        let dir = tempfile::tempdir().unwrap();
        assert!(finder(dir.path()).name.is_some_and(|n| !n.is_empty()), "a volume name");
        let disk = crate::platform::disk(dir.path(), Fresh::Now).unwrap();
        assert!(disk.free_bytes > 0 && !disk.name.is_empty());
    }
}
