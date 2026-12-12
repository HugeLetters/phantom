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
