//! How a drive takes names, asked of the drive: what differs is the drive, not only the system.

use std::path::Path;

/// How one drive takes names: which of them are one name there. By default, as one that tells the least
/// apart: two names it takes for two are two on every drive.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Names {
    tells_cases: bool,
    /// Windows' names only, as FAT and exFAT are held to on Linux.
    windows: bool,
    /// The largest file it holds, if it has a limit short of any file's (FAT32's 4 GiB).
    largest_file: Option<u64>,
}

/// How two spellings of one name differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Same {
    /// Not at all, or by Unicode form (`é` as one character, and as `e` and an accent).
    ButForForm,
    /// By case.
    ButForCase,
}

impl Names {
    /// How the drive of `folder` takes them. Asks it, so it may hang as the drive does: the engine asks
    /// through [`crate::engine`]'s `drives::names`.
    pub fn of(folder: &Path) -> Self {
        Self {
            tells_cases: super::cases(folder).unwrap_or(false),
            windows: super::windows_names(folder),
            largest_file: super::largest_file(folder),
        }
    }

    /// Whether the drive has a place for each character of `name`, where that's known without asking it: some
    /// say so only as a file is made.
    pub fn has_characters_for(&self, name: &str) -> bool {
        let refused = |c: char| c.is_control() || "\"*:<>?\\|".contains(c);
        !self.windows || !(name.contains(refused) || name.ends_with('.') || name.encode_utf16().count() > 255)
    }

    /// The largest file it holds, if it has a limit short of any file's.
    pub fn largest_file(&self) -> Option<u64> {
        self.largest_file
    }

    /// Whether `a.txt` and `A.txt` are two names.
    pub fn tells_cases(&self) -> bool {
        self.tells_cases
    }

    /// `path` in the one spelling all that are one path there share.
    pub fn key(&self, path: &Path) -> String {
        proto::layout::folded(&super::composed(&path.to_string_lossy()), self.tells_cases)
    }

    /// Whether `a` and `b` are one path there, and how they differ.
    pub fn same(&self, a: &Path, b: &Path) -> Option<Same> {
        let exact = Names { tells_cases: true, ..*self };
        (self.key(a) == self.key(b)).then(|| if exact.key(a) == exact.key(b) { Same::ButForForm } else { Same::ButForCase })
    }
}

impl proto::layout::Spelling for Names {
    fn key(&self, name: &str) -> String {
        Names::key(self, Path::new(name))
    }

    fn composed(&self, name: &str) -> String {
        super::composed(name)
    }
}

/// Whether the drive has a place for a name as long as each part of `path`, asked of it: it's looked up, so nothing
/// is made.
#[cfg(unix)]
pub fn takes_length(path: &Path) -> bool {
    !std::fs::symlink_metadata(path).is_err_and(|e| e.raw_os_error() == Some(libc::ENAMETOOLONG))
}

/// Whether the drive of `folder` tells cases apart, asked by a name that's there: something in it, else it or a
/// folder it's in on the same drive, looked up with each letter's case swapped. `None`: no name there has a letter.
#[cfg(unix)]
pub(super) fn cases_by_looking(folder: &Path) -> Option<bool> {
    use super::fs::{MetadataExt, metadata, symlink_metadata};
    let asked = |path: &Path| {
        let name = path.file_name()?.to_str()?;
        let swap = |c: char| if c.is_ascii_lowercase() { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() };
        let swapped: String = name.chars().map(swap).collect();
        if swapped == name {
            return None;
        }
        let file = || symlink_metadata(path).ok().map(|m| (m.dev(), m.ino()));
        let there = file()?;
        match symlink_metadata(path.with_file_name(swapped)) {
            Ok(other) => Some((other.dev(), other.ino()) != there),
            // Not for the file itself gone meanwhile.
            Err(e) => (e.kind() == std::io::ErrorKind::NotFound && file() == Some(there)).then_some(true),
        }
    };
    let dev = metadata(folder).ok()?.dev();
    // One whose own folder is on the drive too: a drive's root is named in the one it's mounted in.
    let above = folder.ancestors().take_while(|a| a.parent().is_some_and(|p| metadata(p).is_ok_and(|m| m.dev() == dev)));
    let inside = std::fs::read_dir(folder).ok()?.flatten().find_map(|e| asked(&e.path()));
    inside.or_else(|| above.into_iter().find_map(asked))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// Asked with nothing in the folder, and by looking too: as a file written there says.
    #[test]
    fn a_drive_says_whether_it_tells_cases_apart() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, empty) = (dir.path().join("a"), dir.path().join("empty"));
        std::fs::create_dir(&folder).unwrap();
        std::fs::create_dir(&empty).unwrap();
        let tells = !dir.path().join("A").exists();
        for at in [dir.path(), &folder, &empty] {
            assert_eq!(Names::of(at).tells_cases(), tells, "{}", at.display());
            assert_eq!(cases_by_looking(at), Some(tells), "{}", at.display());
        }
    }

    #[test]
    fn two_spellings_of_one_name_are_told_by_how_they_differ() {
        let same = |names: Names, a: &str, b: &str| names.same(a.as_ref(), b.as_ref());
        let (alike, apart) = (Names::default(), Names { tells_cases: true, ..Names::default() });
        for (a, b) in [("a.txt", "A.txt"), ("ς", "Σ"), ("ß", "ẞ"), ("Я/й", "я/Й")] {
            assert_eq!(same(alike, a, b), Some(Same::ButForCase), "{a} {b}");
            assert_eq!(same(apart, a, b), None, "{a} {b}");
        }
        let one_form = cfg!(target_os = "macos").then_some(Same::ButForForm);
        assert_eq!(same(apart, "é", "e\u{301}"), one_form);
        assert_eq!(same(alike, "a", "b"), None);
    }
}
