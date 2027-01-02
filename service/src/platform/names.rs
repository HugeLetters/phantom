//! How a drive takes names, asked of the drive: what differs is the drive, not only the system.

use std::path::Path;

/// How one drive takes names: which of them are one name there. By default, as one that tells the least
/// apart: two names it takes for two are two on every drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Names {
    tells_cases: bool,
    /// Windows' names only, as FAT and exFAT are held to on Linux.
    windows: bool,
    /// The largest file it holds, if it has a limit short of any file's (FAT32's 4 GiB).
    largest_file: Option<u64>,
}

impl Default for Names {
    /// On Windows its rules are every drive's, one that hasn't answered too: a name it reads as a path (`C:x`) or a device
    /// (`NUL`) leads elsewhere.
    fn default() -> Self {
        Self { tells_cases: false, windows: cfg!(windows), largest_file: None }
    }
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

    /// What holds on every drive of this system, with none asked: on Windows its rules, elsewhere nothing.
    pub fn unasked() -> Option<Self> {
        cfg!(windows).then(Self::default)
    }

    /// Those of a drive held to Windows' names.
    #[cfg(test)]
    pub fn windows() -> Self {
        Self { windows: true, ..Self::default() }
    }

    /// Whether the drive has a place for each character of `name`, where that's known without asking it: some
    /// say so only as a file is made.
    pub fn has_characters_for(&self, name: &str) -> bool {
        let refused = |c: char| c.is_control() || "\"*:<>?\\|".contains(c);
        let taken = || windows_reads_otherwise(name);
        !self.windows || !(name.contains(refused) || name.ends_with('.') || name.encode_utf16().count() > 255 || taken())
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

/// `name` as one part of a path, whatever it is: never a drive (`C:` on Windows, in any part: each path after it starts
/// anew), a second stream of a file there (`a:b`), nor several parts.
pub fn one_name(name: &str) -> String {
    name.replace(|c| std::path::is_separator(c) || cfg!(windows) && c == ':', "_")
}

/// Whether Windows itself, not a drive, takes `name` for something else: a device (`NUL`, `com1.txt`), or the name without
/// the space it ends in. Linux keeps such names on FAT and exFAT, but Windows, given the drive, opens none of them.
fn windows_reads_otherwise(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or(name).trim_end_matches(' ').to_uppercase();
    let numbered =
        |port: &str| base.strip_prefix(port).is_some_and(|n| n.chars().count() == 1 && n.contains(|c| "123456789¹²³".contains(c)));
    name.ends_with(' ') || ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&base.as_str()) || numbered("COM") || numbered("LPT")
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Asked with nothing in the folder, and by looking too: as a file written there says.
    #[cfg(unix)]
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
