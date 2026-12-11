//! Where the user's folders are, which is the system's to say: the home folder, the Downloads
//! folder in it, and where the service keeps its data by default. One place, not a copy in each
//! crate that asks. The one that has no home to start from ([`files::data_dir`], the service's
//! download folder) `expect`s it; the ones that can do without (a folder picker's start, a path
//! shown as `~/…`) take the `None`.
//!
//! macOS and Linux: `$HOME`. Another system's home folder (`%USERPROFILE%` on Windows) comes here.

use std::path::PathBuf;

/// The user's home folder: `$HOME`.
pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// `~/Downloads`.
pub fn downloads() -> Option<PathBuf> {
    home().map(|home| home.join("Downloads"))
}

/// Where the service keeps its data unless `PHANTOM_DATA_DIR` says: `~/Library/Application
/// Support/Phantom` on macOS, `$XDG_DATA_HOME/phantom` elsewhere.
///
/// # Panics
/// When there's no home folder.
pub(crate) fn default_data_dir() -> PathBuf {
    let home = home().expect("HOME is not set");
    if cfg!(target_os = "macos") {
        return home.join("Library/Application Support/Phantom");
    }
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share")).join("phantom")
}
