//! What each system calls its own things, for the words people read (`display`): one place, as a name used in ten sentences
//! has to be the same in all ten.
//!
//! | | macOS | Linux | Windows |
//! |---|---|---|---|
//! | [`trash!`](crate::trash) | Trash | Trash | Recycle Bin |
//! | the file manager | Finder | Files (GNOME's) | Explorer |
//! | where a program is ended | Activity Monitor | (the Mac's) | Task Manager |

/// Where Delete puts files, as this system calls it, for `concat!`: "the Trash", "the Recycle Bin".
#[cfg(not(windows))]
#[macro_export]
macro_rules! trash {
    () => {
        "Trash"
    };
}

/// Where Delete puts files, as this system calls it, for `concat!`: "the Trash", "the Recycle Bin".
#[cfg(windows)]
#[macro_export]
macro_rules! trash {
    () => {
        "Recycle Bin"
    };
}

/// [`trash!`](crate::trash), for `format!`.
pub const TRASH: &str = trash!();

/// A system, by the names it has for things.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum System {
    Mac,
    Linux,
    Windows,
}

impl System {
    /// The one this build is for.
    pub(crate) const HERE: System = if cfg!(target_os = "macos") {
        System::Mac
    } else if cfg!(windows) {
        System::Windows
    } else {
        System::Linux
    };
}
