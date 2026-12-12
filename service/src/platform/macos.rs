//! macOS: IOKit, Foundation and Darwin's own calls.

use std::ffi::{CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use proto::KeptWhy;

use super::{Drive, Fs, Hold};

/// Watches folders for changes, through FSEvents (notify's): what `engine/files.rs`'s watcher uses.
/// FSEvents reports no opens and coalesces writes, so nothing is narrowed here (#931).
pub struct Listener(notify::RecommendedWatcher);

impl Listener {
    /// A watcher that tells `handler` of each change, on a thread of its own.
    pub fn new(handler: impl FnMut(notify::Result<notify::Event>) + Send + 'static) -> notify::Result<Self> {
        notify::Watcher::new(handler, notify::Config::default()).map(Self)
    }

    /// Watches `path`, and everything under it if `recursive`.
    pub fn watch(&mut self, path: &Path, recursive: bool) -> notify::Result<()> {
        let mode = if recursive { notify::RecursiveMode::Recursive } else { notify::RecursiveMode::NonRecursive };
        notify::Watcher::watch(&mut self.0, path, mode)
    }

    /// Stops watching `path`.
    pub fn unwatch(&mut self, path: &Path) -> notify::Result<()> {
        notify::Watcher::unwatch(&mut self.0, path)
    }
}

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

/// The file system `folder` is on, through `statfs`, or `None` when it can't be reached.
pub fn disk(folder: &Path) -> Option<Fs> {
    let path = CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut fs: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: `path` is a C string that lives through the call, and `fs` is a place for the answer.
    if unsafe { libc::statfs(path.as_ptr(), &mut fs) } != 0 {
        return None;
    }
    // SAFETY: statfs fills `f_mntonname` with a NUL-terminated path.
    let mount = unsafe { CStr::from_ptr(fs.f_mntonname.as_ptr()) };
    let mount = PathBuf::from(std::ffi::OsStr::from_bytes(mount.to_bytes()));
    // SAFETY: `fsid_t` is two `i32`s.
    let fsid = unsafe { std::mem::transmute::<libc::fsid_t, [i32; 2]>(fs.f_fsid) };
    Some(Fs { mount, fsid, free_bytes: fs.f_bavail * u64::from(fs.f_bsize) })
}

/// The kind of file system `path` is on, as `statfs` names it (`apfs`, `hfs`, `msdos`, `exfat`…), or
/// `None` when it can't be reached.
pub fn fs_kind(path: &Path) -> Option<String> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut fs: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: `path` is a C string that lives through the call, and `fs` is a place for the answer.
    if unsafe { libc::statfs(path.as_ptr(), &mut fs) } != 0 {
        return None;
    }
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
pub fn volume(folder: &Path) -> (Option<u64>, Option<String>) {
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
pub fn rename_excl(from: &Path, to: &Path) -> std::io::Result<()> {
    let (from, to) = (super::unix::c_path(from)?, super::unix::c_path(to)?);
    // SAFETY: two NUL-terminated paths that live through the call.
    match unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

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
