//! Windows' known folders (`directories`, which asks the shell): a person may have moved any of
//! them, so none is built from the profile folder's path.

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::null;

use directories::{BaseDirs, UserDirs};
use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, HWND, LPARAM};
use windows_sys::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources, RmStartSession,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetWindowThreadProcessId};
use windows_sys::core::BOOL;

pub mod own;

/// The hidden window through which the service is asked to quit (`WM_CLOSE`, as `taskkill` asks), by its class.
pub const QUIT_WINDOW: &str = "PhantomService";

/// `text` as Windows' calls take it.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// A call's yes or no as a result, with Windows' own word on a no.
pub fn succeeded(done: windows_sys::core::BOOL) -> std::io::Result<()> {
    if done == 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
}

/// The window of class `class` that process `pid` has. All windows are listed first: `FindWindowExW`, going from one to the
/// next, ends early if the one it found last, another program's, has closed since.
pub fn window_of(pid: u32, class: &str) -> Option<HWND> {
    unsafe extern "system" fn list(window: HWND, into: LPARAM) -> BOOL {
        // SAFETY: the list below, for as long as `EnumWindows` runs.
        unsafe { &mut *(into as *mut Vec<HWND>) }.push(window);
        1
    }
    let mut windows: Vec<HWND> = Vec::new();
    // SAFETY: a function of the kind asked for, and the list it writes in. If it fails, less is found.
    unsafe { EnumWindows(Some(list), &raw mut windows as LPARAM) };
    let class = wide(class);
    windows.into_iter().find(|&window| {
        let (mut of, mut name) = (0, [0u16; 256]);
        // SAFETY: a window, or one gone since, and places for its process and its class, of the length told.
        let len = unsafe {
            GetWindowThreadProcessId(window, &mut of);
            GetClassNameW(window, name.as_mut_ptr(), name.len() as i32)
        };
        of == pid && name[..len as usize] == class[..class.len() - 1]
    })
}

/// The processes that have any of `files` open now, as Restart Manager tells it, which installers use.
pub fn users_of(files: &[PathBuf]) -> io::Result<Vec<RM_PROCESS_INFO>> {
    let session = Session::start()?;
    let names: Vec<Vec<u16>> = files.iter().map(|file| file.as_os_str().encode_wide().chain([0]).collect()).collect();
    let names: Vec<*const u16> = names.iter().map(|name| name.as_ptr()).collect();
    // SAFETY: as many names as told, each ending in a zero, which outlive the call.
    told(unsafe { RmRegisterResources(session.0, names.len() as u32, names.as_ptr(), 0, null(), 0, null()) })?;
    let mut list: Vec<RM_PROCESS_INFO> = Vec::new();
    loop {
        let (mut needed, mut count, mut reasons) = (0, list.len() as u32, 0);
        // SAFETY: room for as many as told.
        match unsafe { RmGetList(session.0, &mut needed, &mut count, list.as_mut_ptr(), &mut reasons) } {
            // More may start before it's asked again.
            ERROR_MORE_DATA => list.resize(needed as usize + 4, RM_PROCESS_INFO::default()),
            code => {
                told(code)?;
                list.truncate(count as usize);
                return Ok(list);
            }
        }
    }
}

/// One question to Restart Manager. It tells what was so as it was asked, so each look is a new one.
struct Session(u32);

impl Session {
    fn start() -> io::Result<Self> {
        let (mut session, mut key) = (0, [0u16; CCH_RM_SESSION_KEY as usize + 1]);
        // SAFETY: room for the key and its zero.
        told(unsafe { RmStartSession(&mut session, 0, key.as_mut_ptr()) })?;
        Ok(Self(session))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: started here, and ended once.
        unsafe { RmEndSession(self.0) };
    }
}

fn told(code: u32) -> io::Result<()> {
    if code == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(code as i32)) }
}

/// The profile folder, `C:\Users\<name>`.
pub(super) fn home() -> Option<PathBuf> {
    Some(BaseDirs::new()?.home_dir().to_owned())
}

/// The Downloads folder.
pub(super) fn downloads() -> Option<PathBuf> {
    UserDirs::new()?.download_dir().map(PathBuf::from)
}

/// `%LOCALAPPDATA%`: the user's own, and left on this machine by a roaming profile.
pub(super) fn local_data() -> Option<PathBuf> {
    Some(BaseDirs::new()?.data_local_dir().to_owned())
}

/// The service's pipe for the data folder `dir`. Every build must name it alike, to find an older one's service.
pub(super) fn pipe_of(dir: &Path) -> PathBuf {
    // As Windows itself writes it: one name however its case, a link or a relative path leads there. A folder not made yet has
    // no service.
    let whole = std::fs::canonicalize(dir).or_else(|_| std::path::absolute(dir)).unwrap_or_else(|_| dir.to_owned());
    let path: Vec<u8> = whole.as_os_str().encode_wide().flat_map(u16::to_le_bytes).collect();
    format!(r"\\.\pipe\phantom-{:016x}", crate::fnv1a(&path)).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_has_one_pipe_however_its_written_and_another_folder_another() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("Data");
        std::fs::create_dir(&data).unwrap();
        let pipe = pipe_of(&data);
        for same in [dir.path().join("dATA"), dir.path().join(r"Data\..\Data\"), std::fs::canonicalize(&data).unwrap()] {
            assert_eq!(pipe_of(&same), pipe, "{}", same.display());
        }
        assert_ne!(pipe_of(dir.path()), pipe);
    }

    #[test]
    fn the_folders_are_the_persons_own() {
        let home = home().unwrap();
        for folder in [home.clone(), downloads().unwrap(), local_data().unwrap()] {
            assert!(folder.is_absolute() && folder.is_dir(), "{}", folder.display());
        }
        assert_eq!(crate::platform::default_data_dir(), local_data().unwrap().join("Phantom"));
        assert_eq!(std::env::var_os("USERPROFILE").map(PathBuf::from), Some(home));
    }
}
