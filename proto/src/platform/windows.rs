//! Windows' known folders (`directories`, which asks the shell): a person may have moved any of
//! them, so none is built from the profile folder's path.

use std::path::PathBuf;

use directories::{BaseDirs, UserDirs};

pub mod own;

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

#[cfg(test)]
mod tests {
    use super::*;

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
