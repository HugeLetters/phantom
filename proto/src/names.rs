//! Names and paths, parsed once at the edge.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};

/// A name a file or folder can have on macOS, which a Rename gives (#331): parsed once, at the
/// edge, so the service never renames to one it can't hold.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "String", into = "String")]
pub struct FileName(String);

/// Why a name isn't one a file or folder can have ([`FileName::new`]).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NameProblem {
    /// Nothing, or only spaces.
    Empty,
    /// `/`, which separates folders in a path.
    Slash,
    /// `:`, which Finder shows as `/` and older programs read as a folder's end.
    Colon,
    /// `.` or `..`, which name a folder itself or the one it's in.
    Dots,
    /// More than [`FileName::MAX_BYTES`] bytes, as UTF-8: longer than macOS keeps.
    TooLong,
    /// A NUL character, which ends a path for the system.
    Nul,
    /// A name of Phantom's own: its folder (`.phantom`) or what starts with `.phantom-`, which it
    /// keeps for its work in a destination.
    Phantoms,
}

impl FileName {
    /// The longest name macOS keeps, in bytes of UTF-8.
    pub const MAX_BYTES: usize = 255;

    /// The highest number a suggested name (`A (2)`, `A (3)`…) is tried with.
    pub const MAX_NUMBER: usize = 999;

    pub fn new(name: impl Into<String>) -> Result<Self, NameProblem> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(NameProblem::Empty);
        }
        // Windows' `\\` too, there: a name with one would be a path.
        if name.contains(std::path::is_separator) {
            return Err(NameProblem::Slash);
        }
        if name.contains(':') {
            return Err(NameProblem::Colon);
        }
        if name == "." || name == ".." {
            return Err(NameProblem::Dots);
        }
        if name.contains('\0') {
            return Err(NameProblem::Nul);
        }
        if name.len() > Self::MAX_BYTES {
            return Err(NameProblem::TooLong);
        }
        // Phantom's folder, `.phantom`, in any case (APFS folds it), and what starts with `.phantom-`.
        if name.to_lowercase() == ".phantom" || name.starts_with(".phantom-") {
            return Err(NameProblem::Phantoms);
        }
        Ok(Self(name))
    }

    /// `stem`, ` (n)` and `extension`, as one name: the stem is cut (on a character's edge) as far
    /// as it takes to stay within [`FileName::MAX_BYTES`], the extension kept. None if it still
    /// isn't a name.
    pub fn numbered(stem: &str, n: usize, extension: &str) -> Option<Self> {
        let tail = format!(" ({n}){extension}");
        let room = Self::MAX_BYTES.saturating_sub(tail.len());
        let mut end = stem.len().min(room);
        while !stem.is_char_boundary(end) {
            end -= 1;
        }
        Self::new(format!("{}{tail}", &stem[..end])).ok()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for FileName {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for FileName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for FileName {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        Self::new(name.clone()).map_err(|problem| format!("{name:?} isn't a name: {problem:?}"))
    }
}

impl From<FileName> for String {
    fn from(name: FileName) -> String {
        name.0
    }
}

/// A file's path inside its torrent's own folder, where Move to Folder… or Rename… placed it (#358):
/// relative, each part a [`FileName`] and none of Phantom's own (`.phantom`), parsed once at the edge.
/// Written with `/` between its parts, as the record keeps it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "String", into = "String")]
pub struct FilePath(String);

impl FilePath {
    /// `path`, its parts split at `/`: refused with the first part's problem.
    pub fn new(path: impl Into<String>) -> Result<Self, NameProblem> {
        let path = path.into();
        for part in path.split('/') {
            FileName::new(part)?;
        }
        Ok(Self(path))
    }

    /// `path` as this system writes it: the same, with `/` between its parts.
    pub fn of(path: &Path) -> Result<Self, NameProblem> {
        Self::new(path.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/"))
    }

    /// Its parts, first to last.
    pub fn parts(&self) -> impl Iterator<Item = &str> {
        self.0.split('/')
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn to_path_buf(&self) -> PathBuf {
        self.parts().collect()
    }

    /// `name` in the folder this path is in.
    pub fn beside(&self, name: &FileName) -> FilePath {
        match self.0.rsplit_once('/') {
            Some((folder, _)) => FilePath(format!("{folder}/{name}")),
            None => FilePath(name.to_string()),
        }
    }

    /// This path with its last part numbered `n` (` (n)` before its extension, the stem cut to fit:
    /// [`FileName::numbered`]). None if that isn't a name.
    pub fn numbered(&self, n: usize) -> Option<FilePath> {
        let name = self.0.rsplit_once('/').map_or(self.0.as_str(), |(_, name)| name);
        let (stem, extension) = match name.rfind('.') {
            Some(dot) if dot > 0 && dot + 1 < name.len() => name.split_at(dot),
            _ => (name, ""),
        };
        Some(self.beside(&FileName::numbered(stem, n, extension)?))
    }
}

impl std::fmt::Display for FilePath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for FilePath {
    type Error = String;

    fn try_from(path: String) -> Result<Self, String> {
        Self::new(path.clone()).map_err(|problem| format!("{path:?} isn't a path in a torrent's folder: {problem:?}"))
    }
}

impl From<FilePath> for String {
    fn from(path: FilePath) -> String {
        path.0
    }
}

/// A path from the root, as every path on disk in the protocol is: clients resolve theirs (against
/// their own working directory) before sending, so the service never sees a relative one. One
/// that isn't absolute doesn't deserialize.
#[derive(Serialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(transparent)]
pub struct AbsolutePath(PathBuf);

impl AbsolutePath {
    /// `Err` hands the path back if it isn't absolute.
    pub fn new(path: impl Into<PathBuf>) -> Result<Self, PathBuf> {
        let path = path.into();
        if path.is_absolute() { Ok(Self(path)) } else { Err(path) }
    }

    pub fn into_path_buf(self) -> PathBuf {
        self.0
    }
}

impl std::ops::Deref for AbsolutePath {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl PartialEq<Path> for AbsolutePath {
    fn eq(&self, other: &Path) -> bool {
        self.0 == other
    }
}

impl PartialEq<PathBuf> for AbsolutePath {
    fn eq(&self, other: &PathBuf) -> bool {
        &self.0 == other
    }
}

impl AsRef<Path> for AbsolutePath {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl<'de> Deserialize<'de> for AbsolutePath {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let path = PathBuf::deserialize(deserializer)?;
        Self::new(path).map_err(|path| serde::de::Error::custom(format!("not an absolute path: {}", path.display())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Rename's name is one macOS can hold as a file's or a folder's, and isn't one of Phantom's
    /// own: each name refused says why, and one that isn't one never arrives.
    #[test]
    fn a_name_is_one_a_file_can_have() {
        let long = "é".repeat(128);
        for (name, problem) in [
            ("", NameProblem::Empty),
            ("   ", NameProblem::Empty),
            ("a/b", NameProblem::Slash),
            ("Album: Live", NameProblem::Colon),
            (".", NameProblem::Dots),
            ("..", NameProblem::Dots),
            ("a\0b", NameProblem::Nul),
            (long.as_str(), NameProblem::TooLong),
            (".phantom-moving-ab", NameProblem::Phantoms),
            (".phantom", NameProblem::Phantoms),
            (".Phantom", NameProblem::Phantoms),
        ] {
            assert_eq!(FileName::new(name), Err(problem), "{name:?}");
            assert!(serde_json::from_value::<FileName>(serde_json::json!(name)).is_err(), "{name:?} doesn't arrive");
        }
        let longest = "a".repeat(FileName::MAX_BYTES);
        for name in ["Album (2024)", "...and more", ".hidden", " spaced ", longest.as_str(), "日本語.mkv"] {
            assert_eq!(FileName::new(name).map(String::from), Ok(name.to_owned()), "{name:?}");
        }
    }

    /// A placed file's path (#358) is relative, inside the torrent's own folder: each part a name, none
    /// of Phantom's own; one that isn't never arrives.
    #[test]
    fn a_file_path_is_names_inside_the_torrents_folder() {
        for (path, problem) in [
            ("", NameProblem::Empty),
            ("/abs", NameProblem::Empty),
            ("a//b", NameProblem::Empty),
            ("a/", NameProblem::Empty),
            ("a/../b", NameProblem::Dots),
            ("./a", NameProblem::Dots),
            ("a/b:c", NameProblem::Colon),
            ("a\0", NameProblem::Nul),
            (".phantom/a", NameProblem::Phantoms),
            ("a/.Phantom", NameProblem::Phantoms),
            ("a/.phantom-moving-ab", NameProblem::Phantoms),
        ] {
            assert_eq!(FilePath::new(path), Err(problem), "{path:?}");
            assert!(serde_json::from_value::<FilePath>(serde_json::json!(path)).is_err(), "{path:?} doesn't arrive");
        }
        for path in ["e01.mkv", "Season 1/e01.mkv", ".hidden/a b/日本語.mkv", ".phantoms"] {
            let parsed = FilePath::new(path).unwrap();
            assert_eq!(parsed.to_path_buf(), PathBuf::from(path), "{path:?}");
            assert_eq!(serde_json::to_value(&parsed).unwrap(), serde_json::json!(path));
        }
    }

    #[test]
    fn a_relative_path_does_not_deserialize() {
        let me = crate::platform::test_path("/Users/me");
        assert_eq!(serde_json::from_value::<AbsolutePath>(serde_json::json!(*me)).unwrap(), me);
        assert!(serde_json::from_str::<AbsolutePath>(r#""Films""#).is_err());
    }
}
