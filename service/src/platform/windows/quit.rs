//! The process asked to quit. Windows has no SIGTERM: a program is asked through a window of its own. The service's is
//! hidden, and there for this alone:
//!
//! - **`WM_CLOSE`**: what `taskkill` sends, and a client that replaces a service of another build.
//! - **`WM_ENDSESSION`**: the person logs off or shuts the computer down, or an installer needs the files. Windows ends the
//!   process once this is answered, so it isn't: the service stops meanwhile and exits. It has about 5 seconds, then Windows
//!   ends it, which leaves the disk as a crash would.
//!
//! Run in a terminal by hand it hears Ctrl+C, Ctrl+Break and the terminal's closing too. Only programs of the same session
//! reach the window: one started over ssh can't ask one the app started.

use std::io;
use std::sync::OnceLock;

use proto::platform::own::{QUIT_WINDOW, wide};
use tokio::signal::windows::{CtrlBreak, CtrlC, CtrlClose, ctrl_break, ctrl_c, ctrl_close};
use tokio::sync::mpsc;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassW, WM_CLOSE, WM_ENDSESSION, WNDCLASSW,
};

pub struct Quit {
    window: mpsc::UnboundedReceiver<&'static str>,
    ctrl_c: CtrlC,
    ctrl_break: CtrlBreak,
    closed: CtrlClose,
}

/// Where the window's messages go: a window's procedure is a plain function.
static ASKED: OnceLock<mpsc::UnboundedSender<&'static str>> = OnceLock::new();

impl Quit {
    /// From here on it's told. Once per process.
    pub fn watch() -> io::Result<Self> {
        let (asked, window) = mpsc::unbounded_channel();
        ASKED.set(asked).map_err(|_| io::Error::other("watched already"))?;
        let (made, is_made) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("quit-window".into()).spawn(move || run_window(&made))?;
        is_made.recv().map_err(io::Error::other)??;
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

/// Makes the window, says so to `made`, and answers its messages for as long as the process runs: Windows sends a window's
/// messages to the thread that made it.
fn run_window(made: &std::sync::mpsc::Sender<io::Result<()>>) {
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
        // SAFETY: the message as it came.
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}
