//! The Recycle Bin: items moved into it by a rename, as the shell does, and never by asking the shell.
//!
//! The shell's own way (`IFileOperation`) erases: a file larger than the bin may hold is gone for good, told as recycled,
//! with every flag that forbids it and a sink that refuses whatever isn't to be recycled (seen on Windows Server 2025,
//! #597). A rename can't erase, takes a folder whole or not at all, and where the item went is known because it's chosen here.
//!
//! A drive's bin is `$Recycle.Bin\<the user's SID>` at its root, made by Windows as the bin is asked about. An item in it
//! is two entries: `$R<six characters><its extension>`, the item, and `$I<the same>`, where it was, its size and when it
//! went. Microsoft doesn't document them, but Explorer lists and restores what's put there so, which a test asks of it. If
//! a later Windows writes them otherwise, an item may not show in the bin, but it's there and an undo finds it.
//!
//! `$I` is written first: a crash after it leaves an entry of no item, which Explorer doesn't list; the other way round it
//! would leave an item nobody is shown.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use proto::KeptWhy;
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumeNameForVolumeMountPointW};
use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::System::WindowsProgramming::DRIVE_FIXED;
use windows_sys::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};

use super::moves::{rename_excl, zero_ended};
use super::volume::{open, plain, real, root, space, text};

/// Moves `path` to the Recycle Bin of the drive it's really on; where it went. A drive with no bin says so
/// ([`KeptWhy::NoTrash`]): one that isn't a fixed disk (a stick, a network drive), or whose bin the person turned off. An
/// item the bin has no room for is kept, as is any while how much it may hold isn't known: Windows clears a bin that's
/// too full, older items first.
pub fn trash(path: &Path) -> Result<Option<PathBuf>, KeptWhy> {
    let failed = |e: io::Error| KeptWhy::Failed { detail: e.to_string() };
    let kept = |why: &str| Err(KeptWhy::Failed { detail: why.into() });
    let bin = Bin::of(path).map_err(failed)?.ok_or(KeptWhy::NoTrash)?;
    let size = size(path).map_err(failed)?;
    let Some(most) = bin.holds else { return kept("how much its drive's Recycle Bin may hold can't be told") };
    if size > most {
        return kept("it's larger than its drive's Recycle Bin may hold");
    }
    // Held till the item is in, so no other goes into the same room.
    let mut contents = CONTENTS.lock().unwrap_or_else(PoisonError::into_inner);
    if size > most.saturating_sub(contents.of(&bin.drive).map_err(failed)?) {
        return kept("its drive's Recycle Bin has too little room left: empty it and try again");
    }
    let went = bin.take(path, size).map_err(failed)?;
    contents.size += size;
    Ok(Some(went))
}

/// An item at `in_trash` was put back out of the bin: its `$I` goes.
pub fn untrashed(in_trash: &Path) {
    if let Some(info) = info_of(in_trash) {
        let _ = std::fs::remove_file(info);
        *CONTENTS.lock().unwrap_or_else(PoisonError::into_inner) = Contents::NONE;
    }
}

/// The bin last asked about, how much is in it, and when it was asked. Windows adds up a bin's items one by one, so a
/// Delete of many files asks once a second at most and counts what it puts in itself.
struct Contents {
    asked: Option<(PathBuf, Instant)>,
    size: u64,
}

static CONTENTS: Mutex<Contents> = Mutex::new(Contents::NONE);

impl Contents {
    const NONE: Self = Self { asked: None, size: 0 };

    /// The bytes in this user's bin on `drive`.
    fn of(&mut self, drive: &Path) -> io::Result<u64> {
        if !self.asked.as_ref().is_some_and(|(of, at)| of == drive && at.elapsed() < Duration::from_secs(1)) {
            self.size = ask(drive)?;
            self.asked = Some((drive.to_owned(), Instant::now()));
        }
        Ok(self.size)
    }
}

/// Asks Windows how many bytes are in this user's bin on `drive`. It makes the bin if there's none.
fn ask(drive: &Path) -> io::Result<u64> {
    let mut told = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    // SAFETY: a path that ends in a zero, and a place for the answer that says its size.
    match unsafe { SHQueryRecycleBinW(zero_ended(drive).as_ptr(), &mut told) } {
        failed if failed < 0 => Err(io::Error::from_raw_os_error(failed)),
        _ => Ok(told.i64Size as u64),
    }
}

/// The most a bin may hold, in bytes, on a volume of which this user may use `whole` in all: what's set for it, in MB,
/// else what Windows takes, a tenth of the first 40 GB and a twentieth of the rest
/// (<https://devblogs.microsoft.com/oldnewthing/20140701-00>); never more than the policy's `percent`.
pub(super) fn limit(set: Option<u32>, percent: Option<u32>, whole: Option<u64>) -> Option<u64> {
    let usual = |whole: u64| {
        let first = whole.min(40 << 30);
        first / 10 + (whole - first) / 20
    };
    let most = set.map(|mb| u64::from(mb) << 20).or(whole.map(usual))?;
    let Some(percent) = percent else { return Some(most) };
    Some(most.min(whole? / 100 * u64::from(percent)))
}

/// The `$I` of the item at `item`, if it's a `$R` in a bin.
pub(super) fn info_of(item: &Path) -> Option<PathBuf> {
    let name = item.file_name()?.to_str()?.strip_prefix("$R")?;
    let in_bin = item.parent()?.parent()?.file_name()?.eq_ignore_ascii_case("$Recycle.Bin");
    in_bin.then(|| item.with_file_name(format!("$I{name}")))
}

/// This user's bin on a drive.
struct Bin {
    drive: PathBuf,
    at: PathBuf,
    /// The most it may hold, in bytes ([`limit`]).
    holds: Option<u64>,
}

impl Bin {
    /// That of the drive `path` is really on, if there's one that's on.
    fn of(path: &Path) -> io::Result<Option<Self>> {
        let folder = open(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        let drive = real(&folder).and_then(|folder| root(&PathBuf::from(folder))).ok_or_else(io::Error::last_os_error)?;
        let drive = plain(drive);
        // SAFETY: a path that ends in a zero.
        if unsafe { GetDriveTypeW(zero_ended(&drive).as_ptr()) } != DRIVE_FIXED {
            return Ok(None);
        }
        let at = drive.join("$Recycle.Bin").join(user()?);
        let there = || std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_dir());
        if !there() {
            let _ = ask(&drive);
        }
        let own = |name| Ok::<_, io::Error>(setting(HKEY_CURRENT_USER, &volume(&drive)?, name));
        let policy = |name| [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().filter_map(move |of| setting(of, POLICIES, name));
        if !there() || own("NukeOnDelete")?.is_some_and(|off| off != 0) || policy("NoRecycleFiles").any(|off| off != 0) {
            return Ok(None);
        }
        let holds = limit(own("MaxCapacity")?, policy("RecycleBinSize").min(), space(&drive).map(|space| space.whole));
        Ok(Some(Self { drive, at, holds }))
    }

    /// Moves `path`, of `size` bytes, in.
    fn take(&self, path: &Path, size: u64) -> io::Result<PathBuf> {
        let info = info(path, size)?;
        // Longer ones wouldn't leave room for the rest of the name; what the bin shows is in `$I`.
        let extension = path.extension().and_then(|e| e.to_str()).filter(|e| e.len() < 200).map(|e| format!(".{e}")).unwrap_or_default();
        loop {
            let name = format!("{}{extension}", six()?);
            let (item, about) = (self.at.join(format!("$R{name}")), self.at.join(format!("$I{name}")));
            // An item whose `$I` is gone.
            if std::fs::symlink_metadata(&item).is_ok() {
                continue;
            }
            let mut file = match std::fs::File::options().write(true).create_new(true).open(&about) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                made => made?,
            };
            let moved = file.write_all(&info).and_then(|()| file.sync_all()).and_then(|()| rename_excl(path, &item));
            drop(file);
            return match moved {
                Ok(()) => Ok(item),
                Err(e) => {
                    // Whatever is there even so stays listed.
                    if std::fs::symlink_metadata(&item).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
                        let _ = std::fs::remove_file(&about);
                    }
                    if e.kind() == io::ErrorKind::AlreadyExists {
                        continue;
                    }
                    Err(e)
                }
            };
        }
    }
}

/// What `$I` holds of `path`, of `size` bytes, going now: its version (2, since Windows 10), the size, the time, and the path with
/// its length in characters, each followed by the next.
fn info(path: &Path, size: u64) -> io::Result<Vec<u8>> {
    let path = zero_ended(&std::path::absolute(path)?);
    let since_1970 = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let now = (since_1970.as_nanos() / 100) as u64 + 11_644_473_600 * 10_000_000;
    let mut info = Vec::new();
    [2, size, now].iter().for_each(|n| info.extend(n.to_le_bytes()));
    info.extend((path.len() as u32).to_le_bytes());
    path.iter().for_each(|c| info.extend(c.to_le_bytes()));
    Ok(info)
}

/// The bytes of the file at `path`, or of every file under the folder there, no link followed.
fn size(path: &Path) -> io::Result<u64> {
    let mut size = 0;
    let mut left = vec![(path.to_owned(), std::fs::symlink_metadata(path)?)];
    while let Some((at, m)) = left.pop() {
        if m.is_dir() {
            for entry in std::fs::read_dir(at)? {
                let entry = entry?;
                left.push((entry.path(), entry.metadata()?));
            }
        } else {
            size += m.len();
        }
    }
    Ok(size)
}

/// Six characters as the shell names items by.
fn six() -> io::Result<String> {
    const OF: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut bits = [0; 6];
    super::random(&mut bits)?;
    Ok(bits.iter().map(|b| char::from(OF[usize::from(b % 32)])).collect())
}

const POLICIES: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";

/// Where the person's settings of the bin on the volume mounted at `drive` are.
pub(super) fn volume(drive: &Path) -> io::Result<String> {
    let (drive, mut name) = (zero_ended(drive), [0u16; 64]);
    // SAFETY: a path that ends in a zero, and a place of the length told.
    if unsafe { GetVolumeNameForVolumeMountPointW(drive.as_ptr(), name.as_mut_ptr(), name.len() as u32) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // `\\?\Volume{…}\`
    let name = text(&name).to_string_lossy().into_owned();
    let id = name.trim_start_matches(r"\\?\Volume").trim_end_matches('\\');
    Ok(format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{id}"))
}

/// The number `name` in the registry's `key` of `of`.
pub(super) fn setting(of: HKEY, key: &str, name: &str) -> Option<u32> {
    let [key, name] = [key, name].map(|s| zero_ended(Path::new(s)));
    let (mut value, mut len) = (0u32, size_of::<u32>() as u32);
    // SAFETY: two texts that end in a zero, and a place of the length told, which only a number of that length is put in.
    let told =
        unsafe { RegGetValueW(of, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&raw mut value).cast(), &mut len) };
    (told == 0).then_some(value)
}

/// The SID of the user this process runs as, as text.
fn user() -> io::Result<String> {
    let mut token = std::ptr::null_mut();
    // SAFETY: this process, and a place for the handle, closed below.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // A SID is 68 bytes at most, after the struct that points to it.
    let mut user = [0u64; 32];
    let mut len = 0;
    // SAFETY: an open token, and a place of the length told, aligned as the struct is.
    let told = unsafe { GetTokenInformation(token, TokenUser, user.as_mut_ptr().cast(), size_of_val(&user) as u32, &mut len) };
    let failed = io::Error::last_os_error();
    // SAFETY: opened above.
    unsafe { CloseHandle(token) };
    if told == 0 {
        return Err(failed);
    }
    let mut sid = std::ptr::null_mut();
    // SAFETY: filled as a `TOKEN_USER`, whose SID is in `user`; the text is Windows' own till it's freed below.
    if unsafe { ConvertSidToStringSidW((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut sid) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a text that ends in a zero, read before it's freed.
    unsafe {
        let len = (0..).take_while(|&n| *sid.add(n) != 0).count();
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(sid, len));
        LocalFree(sid.cast());
        Ok(text)
    }
}
