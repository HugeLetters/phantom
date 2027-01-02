//! Ends the Phantom that runs from this program's own folder, so that an installer can replace its files: `phantom quit`.
//!
//! **What's in the way is asked of Windows** (Restart Manager, which installers use): every process that has one of the three
//! programs open. So it's whatever runs them, for any data folder and of any build, and a stranger that holds a file is named
//! too. This process itself isn't counted: its file is free once it has ended.
//!
//! **The app goes first,** as it starts the service again if that stops while it runs. Each is asked as Windows asks it when the
//! person logs off, and nothing is ended by force: what's being written is finished. A `phantom` that follows the service
//! (`watch`, `keepalive`) ends with it.

use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use proto::platform::{QUIT_WINDOW, SERVICE_EXE, succeeded, wide};
use windows_sys::Win32::Foundation::{ERROR_INVALID_WINDOW_HANDLE, ERROR_MORE_DATA, HWND, LPARAM};
use windows_sys::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources, RmStartSession,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ENDSESSION_CLOSEAPP, EnumWindows, GetClassNameW, GetWindowThreadProcessId, PostMessageW, SendNotifyMessageW, WM_CLOSE, WM_ENDSESSION,
};
use windows_sys::core::BOOL;

const APP_EXE: &str = "phantom-gui.exe";
const CLI_EXE: &str = "phantom.exe";
/// Rune's hidden window, which hears that the session ends or that an installer wants the app closed. Closing the main window
/// wouldn't do: Phantom runs on without one.
const APP_WINDOW: &str = "RuneSession";

/// How soon to look again at what there's nothing to wait on for: a program that has only just started has no window to be
/// asked through yet, and another user's process can't be waited for.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// Asks the app to quit and then the service to stop, and returns once nobody has the programs' files. What still does after
/// `within` is the error.
pub fn quit(within: Duration) -> Result<()> {
    let until = Instant::now() + within;
    let here = std::env::current_exe()?;
    let files: Vec<PathBuf> =
        [APP_EXE, SERVICE_EXE, CLI_EXE].map(|name| here.with_file_name(name)).into_iter().filter(|f| f.exists()).collect();
    let mut asked: Vec<u32> = Vec::new();
    loop {
        let users = users(&files).context("can't tell which programs use Phantom's files")?;
        if users.is_empty() {
            return Ok(());
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            let users: Vec<String> = users.iter().map(|user| format!("{} (process {})", user.name, user.pid)).collect();
            bail!("still running after {} s: {}", within.as_secs(), users.join(", "));
        }
        let app = users.iter().any(|user| user.is(APP_EXE));
        let next: Vec<&User> = users.iter().filter(|user| !app || user.is(APP_EXE)).collect();
        let mut all_asked = true;
        for user in next.iter().filter(|user| user.is(APP_EXE) || user.is(SERVICE_EXE)) {
            if !asked.contains(&user.pid) {
                match user.ask() {
                    Ok(()) => asked.push(user.pid),
                    Err(_) => all_asked = false,
                }
            }
        }
        // One at a time: whatever is left then is looked at anew.
        next[0].wait(if all_asked { left } else { left.min(LOOK_AGAIN) });
    }
}

/// A process that has one of the programs' files open.
struct User {
    pid: u32,
    /// Its file's name, or what Windows calls it where that isn't told.
    name: String,
    /// Held so that its pid can't become another's. None where Windows refuses it, or it's gone.
    process: Option<OwnedHandle>,
}

impl User {
    fn of(told: &RM_PROCESS_INFO) -> Self {
        let pid = told.Process.dwProcessId;
        // SAFETY: takes no pointer.
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid) };
        // SAFETY: just opened, and nobody else's.
        let process = (!process.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(process) });
        let name = process.as_ref().and_then(|process| exe_name(process).ok()).unwrap_or_else(|| {
            let end = told.strAppName.iter().position(|&c| c == 0).unwrap_or(told.strAppName.len());
            String::from_utf16_lossy(&told.strAppName[..end])
        });
        Self { pid, name, process }
    }

    fn is(&self, exe: &str) -> bool {
        self.name.eq_ignore_ascii_case(exe)
    }

    /// Asks it to quit, through its hidden window; fails where there's none to be seen.
    fn ask(&self) -> io::Result<()> {
        if self.is(APP_EXE) {
            let window = self.window(APP_WINDOW)?;
            // Sent, as Windows sends it, and not waited for.
            // SAFETY: a message that carries no pointer.
            succeeded(unsafe { SendNotifyMessageW(window, WM_ENDSESSION, 1, ENDSESSION_CLOSEAPP as isize) })
        } else {
            let window = self.window(QUIT_WINDOW)?;
            // SAFETY: as above.
            succeeded(unsafe { PostMessageW(window, WM_CLOSE, 0, 0) })
        }
    }

    fn window(&self, class: &str) -> io::Result<HWND> {
        window_of(self.pid, class).ok_or_else(|| io::Error::from_raw_os_error(ERROR_INVALID_WINDOW_HANDLE as i32))
    }

    /// Until it has ended, for `within` at most.
    fn wait(&self, within: Duration) {
        match &self.process {
            Some(process) => {
                let within = u32::try_from(within.as_millis()).unwrap_or(u32::MAX - 1).max(1);
                // SAFETY: an open process.
                unsafe { WaitForSingleObject(process.as_raw_handle(), within) };
            }
            None => std::thread::sleep(within.min(LOOK_AGAIN)),
        }
    }
}

/// The window of class `class` that process `pid` has. All windows are listed first: `FindWindowExW`, going from one to the
/// next, ends early if the one it found last, another program's, has closed since.
fn window_of(pid: u32, class: &str) -> Option<HWND> {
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

/// The name of the file `process` runs.
fn exe_name(process: &OwnedHandle) -> io::Result<String> {
    let mut path = vec![0u16; 1 << 15];
    let mut len = path.len() as u32;
    // SAFETY: a buffer of the length told.
    succeeded(unsafe { QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut len) })?;
    let path = PathBuf::from(std::ffi::OsString::from_wide(&path[..len as usize]));
    Ok(path.file_name().unwrap_or_default().to_string_lossy().into_owned())
}

/// The processes that have any of `files` open now, without this one.
fn users(files: &[PathBuf]) -> io::Result<Vec<User>> {
    let session = Session::start()?;
    let names: Vec<Vec<u16>> = files.iter().map(|file| path(file)).collect();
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
                return Ok(list.iter().filter(|user| user.Process.dwProcessId != std::process::id()).map(User::of).collect());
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

fn path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}
