//! Windows: the app as a person starts it, its real window on the desktop (CI's runner has one), and the real service it starts
//! beside it, on a data folder of the test's own. Each step is waited for, 20 s at most.
#![cfg(windows)]

use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use client::Client;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
};

const MAGNET: &str = "magnet:?xt=urn:btih:00000000000000000000000000000000000000aa&dn=Big+Buck+Bunny";

/// What a start leaves behind is ended with the test, passed or not.
struct Started(Child);

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        if let Ok(mut client) = Client::open() {
            let _ = client.shutdown();
            let _ = client.wait_closed();
        }
    }
}

fn phantom(dir: &Path) -> Command {
    let mut gui = Command::new(env!("CARGO_BIN_EXE_phantom-gui"));
    gui.current_dir(dir)
        .env("PHANTOM_DATA_DIR", dir.join("data"))
        .env("PHANTOM_DOWNLOAD_DIR", dir.join("downloads"))
        .env("PHANTOM_UNFINISHED_WINDOWS", "1");
    gui
}

fn until<T>(what: &str, mut got: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(got) = got() {
            return got;
        }
        assert!(Instant::now() < deadline, "not in 20 s: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The window called `title` that the process `pid` shows, if it does.
fn window(pid: u32, title: &str) -> Option<isize> {
    struct Look<'a>(u32, &'a str, Option<isize>);
    unsafe extern "system" fn each(window: HWND, look: LPARAM) -> i32 {
        // SAFETY: the `Look` below, for as long as `EnumWindows` runs.
        let look = unsafe { &mut *(look as *mut Look<'_>) };
        let (mut pid, mut text) = (0, [0u16; 64]);
        // SAFETY: a window being listed, and buffers of the lengths told.
        let shown = unsafe {
            GetWindowThreadProcessId(window, &mut pid);
            IsWindowVisible(window) != 0
        };
        // SAFETY: as above.
        let len = unsafe { GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32) };
        if shown && pid == look.0 && String::from_utf16_lossy(&text[..len.max(0) as usize]) == look.1 {
            look.2 = Some(window as isize);
        }
        1
    }
    let mut look = Look(pid, title, None);
    // SAFETY: `each` takes the `Look` it's given here, which outlives the call.
    unsafe { EnumWindows(Some(each), &raw mut look as LPARAM) };
    look.2
}

/// The names of the service's torrents, once it has `count`. Connected as it is (`open`): `connect` looks for the service beside
/// this test's own program, which isn't where the app's is.
fn torrents(count: usize) -> Vec<String> {
    until(&format!("{count} torrents in the service"), || {
        let list = Client::open().ok()?.list().ok()?;
        (list.len() == count).then(|| list.into_iter().map(|t| t.name.unwrap_or_default()).collect())
    })
}

/// A later launch: it hands over what it was to open and ends.
fn launch(dir: &Path, args: &[&str]) {
    let mut later = Later(phantom(dir).args(args).spawn().unwrap());
    let status = until("a later launch ends", || later.0.try_wait().unwrap());
    assert!(status.success(), "{args:?}: {status}");
}

/// A later launch that hangs is ended, and the service left to the first.
struct Later(Child);

impl Drop for Later {
    fn drop(&mut self) {
        let _ = self.0.kill();
    }
}

#[test]
fn the_app_opens_its_window_starts_the_service_and_takes_a_later_launchs_links_and_files() {
    let dir = tempfile::tempdir().unwrap();
    // SAFETY: this binary holds one test, so nothing else reads the environment meanwhile.
    unsafe {
        std::env::set_var("PHANTOM_DATA_DIR", dir.path().join("data"));
        std::env::set_var("PHANTOM_DOWNLOAD_DIR", dir.path().join("downloads"));
    }
    // With no default folder the first add would ask for one.
    let downloads = dir.path().join("downloads");
    std::fs::create_dir(&downloads).unwrap();
    std::fs::create_dir(dir.path().join("data")).unwrap();
    let settings = serde_json::json!({ "default_destination": downloads, "upnp": false });
    std::fs::write(dir.path().join("data").join("settings.json"), settings.to_string()).unwrap();
    let from = dir.path().join("from");
    std::fs::create_dir(&from).unwrap();
    let app = Started(phantom(dir.path()).current_dir(&from).arg(MAGNET).spawn().unwrap());
    let pid = app.0.id();
    let main = until("the main window", || window(pid, "Phantom"));
    assert_eq!(torrents(1), ["Big Buck Bunny"], "the link it was launched with");
    std::fs::rename(&from, dir.path().join("renamed")).expect("nobody is in the folder it was started in");

    let piece = "x".repeat(20);
    let torrent = format!("d4:infod6:lengthi5e4:name9:album.txt12:piece lengthi16384e6:pieces20:{piece}ee");
    std::fs::write(dir.path().join("an album.torrent"), torrent).unwrap();
    launch(dir.path(), &["an album.torrent"]);
    let mut names = torrents(2);
    names.sort();
    assert_eq!(names, ["Big Buck Bunny", "album.txt"], "a file named from the later launch's own folder");

    // Closed, Phantom runs on; a launch with nothing to open brings its window back, in front.
    // SAFETY: takes no pointer.
    unsafe { PostMessageW(main as HWND, WM_CLOSE, 0, 0) };
    until("the window closed", || window(pid, "Phantom").is_none().then_some(()));
    launch(dir.path(), &[]);
    let again = until("the window back", || window(pid, "Phantom"));
    // SAFETY: takes nothing.
    until("the window in front", || (unsafe { GetForegroundWindow() } as isize == again).then_some(()));
}
