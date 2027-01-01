//! Windows' known folders (`directories`, which asks the shell): a person may have moved any of
//! them, so none is built from the profile folder's path.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use directories::{BaseDirs, UserDirs};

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
