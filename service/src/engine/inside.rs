//! Where a torrent is in its destination, from the names its info, its magnet or its record give it: the one
//! place they become a path on disk (#1426). A .torrent is anyone's to write, and a record may come from an
//! older build: whatever they say, a torrent's place is strictly inside its destination, or it has none.

use std::path::{Path, PathBuf};

use crate::platform;

/// A path strictly inside a destination: one name or more, none of them `.` or `..`. Only [`Inside::new`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inside(PathBuf);

/// Why a name is no path inside a destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outside {
    /// It comes to the destination itself: it's empty, or only `.`.
    Nameless,
    /// It leads out of it: a `..`, or a path from the root.
    LeadsOut(PathBuf),
}

/// The path `names` come to, each in the one before it. Every name a torrent gives becomes a path here and nowhere
/// else: one that's relative, with no drive or root in any part of it, whatever the names are ([`platform::one_name`]).
pub fn joined<N: AsRef<str>>(names: &[N]) -> PathBuf {
    let names: Vec<String> = names.iter().map(|n| n.as_ref()).filter(|n| !n.is_empty()).map(platform::one_name).collect();
    names.join(std::path::MAIN_SEPARATOR_STR).into()
}

impl Inside {
    /// The path `name` comes to, its `.` and doubled or closing `/` left out: `./a/.` is `a`. As written it
    /// would name the same folder, but the system renames nothing whose path ends in `.`.
    pub fn new(name: impl AsRef<str>) -> Result<Self, Outside> {
        let name = name.as_ref();
        let parts: Vec<&str> = name.split(std::path::is_separator).filter(|part| !matches!(*part, "" | ".")).collect();
        if name.starts_with(std::path::is_separator) || parts.contains(&"..") {
            return Err(Outside::LeadsOut(name.into()));
        }
        if parts.is_empty() { Err(Outside::Nameless) } else { Ok(Self(joined(&parts))) }
    }

    pub fn as_path(&self) -> &Path {
        &self.0
    }
}

impl std::fmt::Display for Outside {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Nameless => write!(f, "it has no name, so it has no place of its own in its destination"),
            Self::LeadsOut(name) => write!(f, "its name, {}, leads out of its destination", name.display()),
        }
    }
}

impl std::error::Error for Outside {}

#[cfg(test)]
mod tests {
    use std::path::Component;

    use proptest::prelude::*;

    use super::*;

    #[test]
    fn a_name_is_the_path_it_comes_to() {
        for (name, path) in [("a", "a"), ("./a", "a"), ("a/.", "a"), ("a/", "a"), ("AC//DC", "AC/DC"), ("a/./b", "a/b"), (" ", " ")] {
            // As strings: paths compare part by part.
            let path: PathBuf = path.split('/').collect();
            assert_eq!(Inside::new(name).unwrap().as_path().as_os_str(), path.as_os_str(), "{name}");
        }
        // On Windows a drive's letter is a name like any, in any part of it.
        let drive = if cfg!(windows) { "C_" } else { "C:" };
        for (name, path) in [("C:", vec![drive]), ("a/C:/x", vec!["a", drive, "x"]), ("C:/x", vec![drive, "x"])] {
            assert_eq!(Inside::new(name).unwrap().as_path().iter().collect::<Vec<_>>(), path, "{name}");
        }
        for name in ["", ".", "./.", "./"] {
            assert_eq!(Inside::new(name), Err(Outside::Nameless), "{name}");
        }
        for name in ["..", "../out", "a/..", "a/../..", "/", "/out", "./.."] {
            assert_eq!(Inside::new(name), Err(Outside::LeadsOut(name.into())), "{name}");
        }
    }

    proptest! {
        /// Whatever the name, its place is below the destination, never it nor beside it; and no name but one with a
        /// `..`, a root or nothing in it is refused.
        #[test]
        fn a_place_is_strictly_inside(parts in proptest::collection::vec(prop_oneof![Just("."), Just(".."), Just(""), Just("a"), Just("b c")], 0..5)) {
            let name = parts.join("/");
            let names = parts.iter().filter(|p| !matches!(**p, "" | ".")).count();
            match Inside::new(&name) {
                Ok(inside) => {
                    let at = Path::new("/d").join(inside.as_path());
                    prop_assert!(at.starts_with("/d") && at.components().count() == 2 + names);
                    prop_assert!(at.components().all(|c| c != Component::ParentDir));
                    prop_assert_eq!(at.to_str().unwrap().split(std::path::is_separator).count(), 2 + names, "each part once, nothing between");
                }
                Err(Outside::Nameless) => prop_assert_eq!(names, 0),
                Err(Outside::LeadsOut(_)) => prop_assert!(parts.contains(&"..") || name.starts_with('/')),
            }
        }
    }
}
