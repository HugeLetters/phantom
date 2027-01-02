//! Windows only: hands paths to the shell, which opens a file in its default app, and shows items selected in an Explorer
//! window, and the Recycle Bin's Properties. All may wait for what they start, so never on the UI thread.

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{
    FOLDERID_RecycleBinFolder, ILCreateFromPathW, ILFindLastID, ILFree, SEE_MASK_FLAG_NO_UI, SEE_MASK_IDLIST, SEE_MASK_INVOKEIDLIST,
    SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SHGetKnownFolderIDList, SHOpenFolderAndSelectItems, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use super::Show;

/// Shows `path` as `how`; `Err` is the system's reason.
pub fn show(path: &Path, how: Show) -> Result<(), String> {
    let _com = Com::start();
    match how {
        Show::Open => open(path),
        Show::Reveal => reveal(path.parent().unwrap_or(path), &[path]),
    }
    .map_err(|e| e.to_string())
}

/// Shows `paths` selected, those that share a folder in one window; the ones that couldn't be, and why.
pub fn reveal_together(paths: &[PathBuf]) -> Vec<(PathBuf, String)> {
    let _com = Com::start();
    let mut folders: Vec<(&Path, Vec<&Path>)> = Vec::new();
    for path in paths {
        let folder = path.parent().unwrap_or(path);
        match folders.iter_mut().find(|(f, _)| *f == folder) {
            Some((_, items)) => items.push(path),
            None => folders.push((folder, vec![path])),
        }
    }
    let mut failed = Vec::new();
    for (folder, items) in folders {
        if let Err(e) = reveal(folder, &items) {
            failed.extend(items.iter().map(|path| (path.to_path_buf(), e.to_string())));
        }
    }
    failed
}

/// A file in its default app (Windows asks which, where there's none), a folder in Explorer. It's told as the item itself: for a
/// path, Windows looks for a program of that name first, `Album.exe` for `Album`.
fn open(path: &Path) -> io::Result<()> {
    let (item, folder) = (Item::of(path)?, wide(path.parent().unwrap_or(path)));
    let mut ask = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // This thread ends right after; and what goes wrong is Phantom's to tell.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI | SEE_MASK_IDLIST,
        lpIDList: item.0.cast(),
        lpDirectory: folder.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: the struct with its size told, an item, and a name that ends in a zero, which outlive the call.
    if unsafe { ShellExecuteExW(&mut ask) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// The Recycle Bin's Properties, as its menu in Explorer opens them. The window is this process's, on a thread of the shell's.
/// What goes wrong Windows tells in a window of its own.
pub fn bin_properties() {
    let _com = Com::start();
    let mut bin = Item(null_mut());
    // SAFETY: a folder Windows knows, this user's, and a place for its list, which `Item` frees; none is left if it fails.
    unsafe { SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, 0, null_mut(), &mut bin.0) };
    let verb = wide(Path::new("properties"));
    let mut ask = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_INVOKEIDLIST,
        lpVerb: verb.as_ptr(),
        lpIDList: bin.0.cast(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: the struct with its size told, an item, and a name that ends in a zero, which outlive the call.
    unsafe { ShellExecuteExW(&mut ask) };
}

fn reveal(folder: &Path, items: &[&Path]) -> io::Result<()> {
    let folder = Item::of(folder)?;
    let items = items.iter().map(|item| Item::of(item)).collect::<io::Result<Vec<_>>>()?;
    // SAFETY: an item's list, whose last id is its name in its folder, within the same block.
    let names: Vec<*const ITEMIDLIST> = items.iter().map(|item| unsafe { ILFindLastID(item.0) }.cast_const()).collect();
    // SAFETY: lists that outlive the call, as many as told.
    match unsafe { SHOpenFolderAndSelectItems(folder.0, names.len() as u32, names.as_ptr(), 0) } {
        0.. => Ok(()),
        error => Err(io::Error::from_raw_os_error(error)),
    }
}

/// An item on disk as the shell names it.
struct Item(*mut ITEMIDLIST);

impl Item {
    fn of(path: &Path) -> io::Result<Self> {
        // SAFETY: a name that ends in a zero.
        let item = unsafe { ILCreateFromPathW(wide(path).as_ptr()) };
        if item.is_null() { Err(io::ErrorKind::NotFound.into()) } else { Ok(Self(item)) }
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        // SAFETY: made by the shell for this, and freed once.
        unsafe { ILFree(self.0) };
    }
}

/// The shell's calls need COM on their thread, for as long as this lives.
struct Com(bool);

impl Com {
    fn start() -> Self {
        // SAFETY: nothing reserved; it's ended on this same thread, as it can't be sent to another.
        Self(unsafe { CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32) } >= 0)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: begun here.
            unsafe { CoUninitialize() };
        }
    }
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// The window outlives the thread that asked for it, as the button's does.
    #[test]
    fn the_recycle_bins_properties_stay_open() {
        use windows_sys::Win32::System::Threading::GetCurrentProcessId;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            FindWindowExW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
        };
        // A dialog of this process that shows.
        let shown = || {
            let (mut at, class) = (null_mut(), wide(Path::new("#32770")));
            loop {
                // SAFETY: a class's name that ends in a zero, and the window found before it.
                at = unsafe { FindWindowExW(null_mut(), at, class.as_ptr(), null()) };
                let mut of = 0;
                // SAFETY: a window, gone or not, and a place for its process.
                unsafe { GetWindowThreadProcessId(at, &mut of) };
                // SAFETY: takes no pointer.
                if at.is_null() || (of == unsafe { GetCurrentProcessId() } && unsafe { IsWindowVisible(at) } != 0) {
                    return at;
                }
            }
        };
        std::thread::spawn(bin_properties).join().unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while shown().is_null() {
            assert!(Instant::now() < deadline, "not in 20 s: the window");
            std::thread::sleep(Duration::from_millis(20));
        }
        // SAFETY: takes no pointer.
        unsafe { PostMessageW(shown(), WM_CLOSE, 0, 0) };
    }

    /// By its name alone, Windows would sooner run `Album.cmd` than open the folder `Album` beside it, and so with a file whose
    /// name has no extension. A torrent may hold both.
    #[test]
    fn open_never_runs_a_program_named_as_the_item_is() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let program = |name: &str| std::fs::write(at(name), format!("@echo ran> \"%~dp0{name}.ran\"\r\n")).unwrap();
        std::fs::create_dir(at("Album")).unwrap();
        std::fs::write(at("README"), "words").unwrap();
        program("Album.cmd");
        program("README.cmd");
        program("last.cmd");
        show(&at("Album"), Show::Open).unwrap();
        // Nothing opens a file without an extension, and a runner has nobody to choose what does.
        let _ = show(&at("README"), Show::Open);
        // A program asked for by its own name runs: had either of the others been started, it was before this one.
        show(&at("last.cmd"), Show::Open).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while !at("last.cmd.ran").exists() {
            assert!(Instant::now() < deadline, "not in 20 s: the program asked for");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!at("Album.cmd.ran").exists(), "the folder's namesake ran");
        assert!(!at("README.cmd.ran").exists(), "the file's namesake ran");
    }
}
