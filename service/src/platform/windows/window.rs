//! The service's hidden window. Windows tells a program what follows only through a window of its own, and this one is there for
//! that alone.
//!
//! **Asked to quit** ([`Quit`]), as Windows has no SIGTERM:
//!
//! - **`WM_CLOSE`**: what `taskkill` sends, and a client that replaces a service of another build.
//! - **`WM_ENDSESSION`**: the person logs off or shuts the computer down, or an installer needs the files. Windows ends the
//!   process once this is answered, so it isn't: the service stops meanwhile and exits. It has about 5 seconds, then Windows
//!   ends it, which leaves the disk as a crash would.
//!
//! Run in a terminal by hand it hears Ctrl+C, Ctrl+Break and the terminal's closing too. Only programs of the same session
//! reach the window: one started over ssh can't ask one the app started.
//!
//! **Drives that come and go** ([`MountEvents`]): `WM_DEVICECHANGE`, which Windows sends every window once a letter leads to a
//! drive, or no longer does: a stick, a card in its reader, a disk image, a share given a letter. Nothing is said of a share
//! used by its own name (`\\server\share`), nor of a server that goes: the drive watch's poll finds those.

use std::io;
use std::sync::{Mutex, OnceLock, mpsc as plain};

use proto::platform::{QUIT_WINDOW, wide};
use tokio::signal::windows::{CtrlBreak, CtrlC, CtrlClose, ctrl_break, ctrl_c, ctrl_close};
use tokio::sync::mpsc;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassW,
    WM_CLOSE, WM_DEVICECHANGE, WM_ENDSESSION, WNDCLASSW,
};

pub struct Quit {
    window: mpsc::UnboundedReceiver<&'static str>,
    ctrl_c: CtrlC,
    ctrl_break: CtrlBreak,
    closed: CtrlClose,
}

/// Where the window's messages go: a window's procedure is a plain function.
static ASKED: OnceLock<mpsc::UnboundedSender<&'static str>> = OnceLock::new();
static DRIVES: OnceLock<plain::Sender<()>> = OnceLock::new();

impl Quit {
    /// From here on it's told. Once per process.
    pub fn watch() -> io::Result<Self> {
        let (asked, window) = mpsc::unbounded_channel();
        ASKED.set(asked).map_err(|_| io::Error::other("watched already"))?;
        open()?;
        Ok(Self { window, ctrl_c: ctrl_c()?, ctrl_break: ctrl_break()?, closed: ctrl_close()? })
    }

    /// Waits until it is, and says how.
    pub async fn asked(&mut self) -> &'static str {
        tokio::select! {
            Some(how) = self.window.recv() => how,
            _ = self.ctrl_c.recv() => "Ctrl+C",
            _ = self.ctrl_break.recv() => "Ctrl+Break",
            _ = self.closed.recv() => "the terminal closed",
        }
    }
}

/// Word of drives that come and go.
pub(crate) struct MountEvents(plain::Receiver<()>);

impl MountEvents {
    /// From here on it's told. Once per process.
    pub(crate) fn new() -> io::Result<Self> {
        let (moved, drives) = plain::channel();
        DRIVES.set(moved).map_err(|_| io::Error::other("told of already"))?;
        open()?;
        Ok(Self(drives))
    }

    /// Till there's word since it was last waited for, or since it's made.
    pub(crate) fn wait(&mut self) -> io::Result<()> {
        self.0.recv().map_err(io::Error::other)
    }
}

/// Opens the process's one window, if it isn't yet.
fn open() -> io::Result<()> {
    static OPEN: Mutex<bool> = Mutex::new(false);
    let mut is_open = OPEN.lock().unwrap();
    if !*is_open {
        let (made, is_made) = plain::channel();
        std::thread::Builder::new().name("window".into()).spawn(move || run_window(&made))?;
        is_made.recv().map_err(io::Error::other)??;
        *is_open = true;
    }
    Ok(())
}

/// Makes the window, says so to `made`, and answers its messages for as long as the process runs: Windows sends a window's
/// messages to the thread that made it.
fn run_window(made: &plain::Sender<io::Result<()>>) {
    let (class, title, none) = (wide(QUIT_WINDOW), wide("Phantom"), std::ptr::null_mut());
    // SAFETY: a class with a name and a procedure, then a window of it; the names outlive the calls. A window with no parent,
    // never shown: one made for messages alone (`HWND_MESSAGE`) isn't told that the session ends.
    let window = unsafe {
        let program = GetModuleHandleW(std::ptr::null());
        let described = WNDCLASSW { lpfnWndProc: Some(answer), hInstance: program, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        match RegisterClassW(&described) {
            0 => none,
            _ => CreateWindowExW(0, class.as_ptr(), title.as_ptr(), 0, 0, 0, 0, 0, none, none, program, none),
        }
    };
    let is_made = if window.is_null() { Err(io::Error::last_os_error()) } else { Ok(()) };
    let goes_on = is_made.is_ok();
    let _ = made.send(is_made);
    let mut message = MSG::default();
    // SAFETY: this thread's own messages, into a place for one.
    while goes_on && unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) } > 0 {
        // SAFETY: the message just got.
        unsafe { DispatchMessageW(&message) };
    }
}

unsafe extern "system" fn answer(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let ask = |how| ASKED.get().is_some_and(|asked| asked.send(how).is_ok());
    match message {
        // Not closed: the process goes once the service has stopped.
        WM_CLOSE => {
            ask("WM_CLOSE");
            0
        }
        // It does end (`w`: not called off by another program).
        WM_ENDSESSION if w != 0 && ask("WM_ENDSESSION") => loop {
            std::thread::park();
        },
        // Which drive isn't asked: whoever hears looks at its own.
        WM_DEVICECHANGE if matches!(w as u32, DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE) => {
            let _ = DRIVES.get().map(|drives| drives.send(()));
            1
        }
        // SAFETY: the message as it came.
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}
