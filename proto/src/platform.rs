//! Where the user's folders are, which is the system's to say: the home folder, the Downloads
//! folder in it, and where the service keeps its data by default. One place, not a copy in each
//! crate that asks. The one that has no home to start from ([`files::data_dir`], the service's
//! download folder) `expect`s it; the ones that can do without (a folder picker's start, a path
//! shown as `~/…`) take the `None`.
//!
//! macOS and Linux: `$HOME`; the Downloads folder is `~/Downloads`, or on Linux the desktop's own.
//! Windows: its known folders (`windows`), which the person may have moved.

use std::path::{Path, PathBuf};

#[cfg(feature = "harness")]
pub mod testing;
#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use windows::{QUIT_WINDOW, own, succeeded, users_of, wide, window_of};

/// The user's home folder: `$HOME`, on Windows the profile folder.
pub fn home() -> Option<PathBuf> {
    #[cfg(windows)]
    return windows::home();
    #[cfg(not(windows))]
    std::env::var_os("HOME").map(PathBuf::from)
}

/// The folder downloads go to by default: `~/Downloads` on macOS; on Linux the desktop's own
/// (`XDG_DOWNLOAD_DIR`, from the environment or `user-dirs.dirs`, say `~/Загрузки`), else `~/Downloads`;
/// on Windows the Downloads known folder.
pub fn downloads() -> Option<PathBuf> {
    #[cfg(windows)]
    return windows::downloads();
    #[cfg(not(windows))]
    {
        let home = home()?;
        if cfg!(target_os = "macos") {
            return Some(home.join("Downloads"));
        }
        let from_file = || {
            let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
            std::fs::read_to_string(config.join("user-dirs.dirs")).ok()
        };
        let value = std::env::var("XDG_DOWNLOAD_DIR").ok().or_else(|| from_file().and_then(|text| xdg_download_dir(&text)));
        Some(value.and_then(|value| resolve_xdg(&value, &home)).unwrap_or_else(|| home.join("Downloads")))
    }
}

/// `XDG_DOWNLOAD_DIR="$HOME/Downloads"` as `user-dirs.dirs` writes it: the last such line's value.
#[cfg(not(windows))]
fn xdg_download_dir(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).rfind(|line| line.starts_with("XDG_DOWNLOAD_DIR="))?;
    let value = line["XDG_DOWNLOAD_DIR=".len()..].trim().strip_prefix('"')?.strip_suffix('"')?;
    Some(value.replace("\\\"", "\""))
}

/// A value's path: `$HOME` or `${HOME}` at its start is the home folder; anything else must be
/// absolute. The home folder itself (what the spec says to use for "no such folder") is none.
#[cfg(not(windows))]
fn resolve_xdg(value: &str, home: &Path) -> Option<PathBuf> {
    let rest = value.strip_prefix("$HOME").or_else(|| value.strip_prefix("${HOME}"));
    let path = match rest {
        Some(rest) => PathBuf::from(format!("{}{rest}", home.display())),
        None => PathBuf::from(value),
    };
    (path.is_absolute() && path != home).then_some(path)
}

/// Where the service keeps its data unless `PHANTOM_DATA_DIR` says: `~/Library/Application
/// Support/Phantom` on macOS, `%LOCALAPPDATA%\Phantom` on Windows, `$XDG_DATA_HOME/phantom` elsewhere.
///
/// # Panics
/// When there's no home folder.
pub(crate) fn default_data_dir() -> PathBuf {
    #[cfg(windows)]
    return windows::local_data().expect("Windows names no local app data folder").join("Phantom");
    #[cfg(not(windows))]
    {
        if cfg!(target_os = "macos") {
            return home().expect("HOME is not set").join("Library/Application Support/Phantom");
        }
        data_home().expect("HOME is not set").join("phantom")
    }
}

/// The service's executable, next to every client's.
pub const SERVICE_EXE: &str = if cfg!(windows) { "phantom-service.exe" } else { "phantom-service" };

/// Where the service that keeps its data in `dir` listens: a Unix socket in it. On Windows a named pipe, which is in no folder:
/// its name is made from the folder's path, however that's written, so each folder has its own.
pub(crate) fn socket_in(dir: &Path) -> PathBuf {
    #[cfg(windows)]
    return windows::pipe_of(dir);
    #[cfg(not(windows))]
    dir.join("service.sock")
}

/// Why this program doesn't run here yet, for the person who started it: on Windows it isn't finished (#597). Phantom's
/// own tests say they know with `PHANTOM_UNFINISHED_WINDOWS`.
pub fn unfinished() -> Option<&'static str> {
    let refuses = cfg!(windows) && std::env::var_os("PHANTOM_UNFINISHED_WINDOWS").is_none();
    refuses.then_some("unsupported on Windows: Phantom isn't finished there (docs/platform-parity.md, Windows gaps)")
}

/// The user's data home on Linux: `$XDG_DATA_HOME` when it's an absolute path (the spec ignores a
/// relative one), else `~/.local/share`. Where the service's data, the menu entry and its icons go.
pub fn data_home() -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    xdg.or_else(|| Some(home()?.join(".local/share")))
}

/// A test's absolute path, written as Unix writes one: `/x/a` is itself, and `C:\x\a` on Windows,
/// where a path with no drive isn't absolute.
///
/// # Panics
/// When `path` doesn't start with `/`.
#[cfg(any(test, feature = "harness"))]
pub fn test_path(path: impl AsRef<str>) -> crate::AbsolutePath {
    let path = path.as_ref();
    assert!(path.starts_with('/'), "a test's path starts with /: {path}");
    crate::AbsolutePath::new(native(path)).expect("absolute")
}

/// A test's path, written as Unix writes one, as this system does: itself, and on Windows with `\` between its parts and from a
/// drive's root if it's from the root. One with a drive already keeps it.
#[cfg(any(test, feature = "harness"))]
pub fn native(path: impl AsRef<Path>) -> PathBuf {
    let path = path.as_ref();
    if !cfg!(windows) {
        return path.to_owned();
    }
    let written = path.to_str().expect("UTF-8").replace('/', r"\");
    if path.has_root() && !path.is_absolute() { PathBuf::from(format!("C:{written}")) } else { PathBuf::from(written) }
}

/// What `user-dirs.dirs` says, which Windows has none of.
#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    fn downloads_in(text: &str) -> Option<PathBuf> {
        xdg_download_dir(text).and_then(|value| resolve_xdg(&value, Path::new("/home/me")))
    }

    #[test]
    fn the_desktops_download_folder_is_read_from_user_dirs() {
        let text = "# comment\nXDG_DESKTOP_DIR=\"$HOME/Рабочий стол\"\nXDG_DOWNLOAD_DIR=\"$HOME/Загрузки\"\n";
        assert_eq!(downloads_in(text), Some(PathBuf::from("/home/me/Загрузки")));
        assert_eq!(downloads_in("XDG_DOWNLOAD_DIR=\"/mnt/big/dl\"\n"), Some(PathBuf::from("/mnt/big/dl")));
        assert_eq!(downloads_in("XDG_DOWNLOAD_DIR=\"${HOME}/dl\"\n"), Some(PathBuf::from("/home/me/dl")));
    }

    #[test]
    fn a_missing_relative_or_home_value_is_no_folder() {
        assert_eq!(downloads_in("XDG_MUSIC_DIR=\"$HOME/Music\"\n"), None);
        assert_eq!(downloads_in("XDG_DOWNLOAD_DIR=\"dl\"\n"), None);
        assert_eq!(downloads_in("XDG_DOWNLOAD_DIR=\"$HOME/\"\n"), None);
    }
}
