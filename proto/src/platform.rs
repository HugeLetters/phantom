//! Where the user's folders are, which is the system's to say: the home folder, the Downloads
//! folder in it, and where the service keeps its data by default. One place, not a copy in each
//! crate that asks. The one that has no home to start from ([`files::data_dir`], the service's
//! download folder) `expect`s it; the ones that can do without (a folder picker's start, a path
//! shown as `~/…`) take the `None`.
//!
//! macOS and Linux: `$HOME`; the Downloads folder is `~/Downloads`, or on Linux the desktop's own. Another system's home folder (`%USERPROFILE%` on Windows) comes here.

use std::path::PathBuf;

/// The user's home folder: `$HOME`.
pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// The folder downloads go to by default: `~/Downloads` on macOS; on Linux the desktop's own
/// (`XDG_DOWNLOAD_DIR`, from the environment or `user-dirs.dirs`, say `~/Загрузки`), else `~/Downloads`.
pub fn downloads() -> Option<PathBuf> {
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

/// `XDG_DOWNLOAD_DIR="$HOME/Downloads"` as `user-dirs.dirs` writes it: the last such line's value.
fn xdg_download_dir(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).rfind(|line| line.starts_with("XDG_DOWNLOAD_DIR="))?;
    let value = line["XDG_DOWNLOAD_DIR=".len()..].trim().strip_prefix('"')?.strip_suffix('"')?;
    Some(value.replace("\\\"", "\""))
}

/// A value's path: `$HOME` or `${HOME}` at its start is the home folder; anything else must be
/// absolute. The home folder itself (what the spec says to use for "no such folder") is none.
fn resolve_xdg(value: &str, home: &std::path::Path) -> Option<PathBuf> {
    let rest = value.strip_prefix("$HOME").or_else(|| value.strip_prefix("${HOME}"));
    let path = match rest {
        Some(rest) => PathBuf::from(format!("{}{rest}", home.display())),
        None => PathBuf::from(value),
    };
    (path.is_absolute() && path != home).then_some(path)
}

/// Where the service keeps its data unless `PHANTOM_DATA_DIR` says: `~/Library/Application
/// Support/Phantom` on macOS, `$XDG_DATA_HOME/phantom` elsewhere.
///
/// # Panics
/// When there's no home folder.
pub(crate) fn default_data_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        return home().expect("HOME is not set").join("Library/Application Support/Phantom");
    }
    data_home().expect("HOME is not set").join("phantom")
}

/// The user's data home on Linux: `$XDG_DATA_HOME` when it's an absolute path (the spec ignores a
/// relative one), else `~/.local/share`. Where the service's data, the menu entry and its icons go.
pub fn data_home() -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    xdg.or_else(|| Some(home()?.join(".local/share")))
}

/// `path` as a `file://` URI: every byte but a letter, digit, `-._~` and `/` percent-encoded, so
/// spaces, quotes and Unicode reach whoever reads it, and any text around it, unchanged.
pub fn file_uri(path: &std::path::Path) -> String {
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => uri.push(byte as char),
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

#[cfg(test)]
mod uri_tests {
    use super::file_uri;
    use std::path::Path;

    #[test]
    fn a_file_uri_encodes_all_but_the_plain_bytes() {
        assert_eq!(file_uri(Path::new("/home/me/My Films/it's #1.mkv")), "file:///home/me/My%20Films/it%27s%20%231.mkv");
        assert_eq!(file_uri(Path::new("/é")), "file:///%C3%A9");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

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
