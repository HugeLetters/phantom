//! Windows. What the engine does with files: which file one is, opening, reading and writing it (`fs`), renames and flushed
//! folders (`moves`), drives and what they hold (`volume`), the Recycle Bin (`bin`), the mark of a file from the
//! internet (`mark`). What the service asks beside them: the log's cap (`log`), being asked to quit and word of drives (`window`), keeping awake (`power`), the clients' connections
//! (`socket`), the network's addresses (`network`), the private data folder and the rest, below.

use std::io;
use std::path::Path;

use proto::platform::own::{self, Descriptor};
use windows_sys::Win32::Security::Authorization::{SE_FILE_OBJECT, SetNamedSecurityInfoW};
use windows_sys::Win32::Security::{DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

mod bin;
#[cfg(test)]
mod bin_tests;
pub mod fs;
mod log;
mod mark;
mod moves;
mod network;
mod power;
pub mod socket;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod virtual_disk;
mod volume;
mod window;

pub use bin::{trash, untrashed};
pub use fs::refused_drive;
pub use log::rotate_stderr;
pub use mark::{copy_mark, mark_downloaded};
pub use moves::*;
pub use network::interfaces;
pub use power::*;
#[cfg(test)]
pub use testing::*;
#[cfg(test)]
pub use virtual_disk::VirtualDisk;
pub use volume::*;
pub(super) use window::MountEvents;
pub use window::Quit;

pub const FOLDED_EVENTS: bool = false;

pub const LOCAL_NETWORK_PRIVACY: bool = false;

/// `name` as it is: NTFS tells Unicode's forms apart.
pub(super) fn composed(name: &str) -> String {
    name.to_owned()
}

/// Lets no other user into `folder`, which must be this user's: its owner can always rewrite its rights. What's in it takes the
/// folder's rights, but a file with rights of its own keeps them. A drive that keeps no such thing (FAT) fails it.
///
/// An elevated service gives the user a folder that's the administrators', and from here on all it makes, anywhere: one run
/// without an administrator's rights later takes the folder for its own.
pub fn make_private(folder: &Path) -> io::Result<()> {
    let (user, elevated) = (own::user()?, own::elevated()?);
    let Some(owner) = own::owner_of(folder)?.filter(|owner| is_theirs(owner, &user, elevated)) else {
        let why = format!("{} isn't this user's folder", folder.display());
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, why));
    };
    if elevated {
        own::make_as_user()?;
    }
    let (path, mine) = (wide(folder)?, Descriptor::private_folder()?);
    let none = std::ptr::null_mut();
    // Only where it has to change: that takes a right an owner has no claim to.
    let whose = if owner == user { 0 } else { OWNER_SECURITY_INFORMATION };
    let what = whose | DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
    // SAFETY: a path that ends in a zero, and an owner and a list that live through the call.
    match unsafe { SetNamedSecurityInfoW(path.as_ptr(), SE_FILE_OBJECT, what, mine.owner()?, none, mine.list()?, std::ptr::null()) } {
        0 => Ok(()),
        code => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

/// Whether what `owner` has is `user`'s. What an elevated program makes is the administrators' (`S-1-5-32-544`).
fn is_theirs(owner: &str, user: &str, elevated: bool) -> bool {
    owner == user || elevated && owner == "S-1-5-32-544"
}

/// Fills `bits` from the system's random source.
pub fn random(bits: &mut [u8]) -> io::Result<()> {
    use windows_sys::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    // SAFETY: no algorithm of its own, as the flag asks, and a buffer as long as told.
    let status = unsafe { BCryptGenRandom(std::ptr::null_mut(), bits.as_mut_ptr(), bits.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if status < 0 { Err(io::Error::other(format!("no random bits: status {status:#x}"))) } else { Ok(()) }
}

/// What the limit was and is, as on Unix (`nofile::Raised`).
pub struct Raised {
    pub was: u64,
    pub now: u64,
}

/// There's none to raise: Windows' own handles, which Rust and SQLite open files with, have no such limit.
pub fn raise_open_files() -> io::Result<Raised> {
    Ok(Raised { was: open_files_limit(), now: open_files_limit() })
}

/// Whatever the data folder's path, its pipe's name is as long.
pub fn socket_path_fits(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// Leaves the folder this program was started in, which couldn't be renamed or deleted while it runs: for the top of the data
/// folder's drive. The folders the environment names are written out first, as a relative one is one in the folder left.
///
/// # Safety
/// No other thread may use the environment meanwhile.
pub unsafe fn leave_start_folder() -> io::Result<()> {
    for name in ["PHANTOM_DATA_DIR", "PHANTOM_DOWNLOAD_DIR"] {
        if let Some(path) = std::env::var_os(name).filter(|path| !path.is_empty()) {
            // SAFETY: nobody else uses it, by this function's own terms.
            unsafe { std::env::set_var(name, std::path::absolute(path)?) };
        }
    }
    let data = std::path::absolute(proto::files::data_dir())?;
    std::env::set_current_dir(data.ancestors().last().unwrap_or(&data))
}

/// How many files the service holds open at most, by choice: a folder with one open in it can't be renamed.
pub fn open_files_limit() -> u64 {
    512
}

/// Ends the process at once with `code`: `std::process::exit` runs what every library has for a process's end, any of which
/// could wait on what the thread that's stuck holds.
pub fn exit_now(code: i32) -> ! {
    // SAFETY: the process's own pseudo handle.
    unsafe { TerminateProcess(GetCurrentProcess(), code as u32) };
    unreachable!("the process has ended")
}
