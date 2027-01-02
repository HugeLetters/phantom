//! Who Phantom is to the desktop on Linux: the app id its windows report (Wayland's `app_id`,
//! X11's `WM_CLASS`), which the launcher `<APP_ID>.desktop` matches so the dock shows its icon
//! and one entry, and the one running GUI a later launch hands itself to (`rune::single_instance`),
//! which brings the main window back (`on_reopen`). macOS does both itself, by the bundle; Windows has only the second.

use std::ffi::OsStr;

/// The app's id, the macOS bundle's too (`scripts/install-mac.sh`), and on Linux the menu entry's
/// name without `.desktop` (`desktop_entry`).
pub const APP_ID: &str = "io.github.hugeletters.phantom";

/// The id a GUI claims to be the only one by: the app's, unless `PHANTOM_DATA_DIR` points
/// elsewhere. A GUI on another data dir talks to another service, so it runs beside the user's
/// own rather than handing its launch to it; two on the same dir are still one.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn instance_id(data_dir: Option<&OsStr>) -> String {
    match data_dir {
        None => APP_ID.to_owned(),
        // A bus name's element can't start with a digit, hence the letters before the hash.
        Some(dir) => format!("{APP_ID}.data_{:016x}", proto::fnv1a(dir.as_encoded_bytes())),
    }
}

/// Sets the app id and makes this the app's only GUI before it opens a window. False when another
/// GUI of it runs: that one brought its main window back, so this one exits.
#[cfg(not(target_os = "macos"))]
pub fn claim() -> bool {
    rune::set_app_id(APP_ID);
    // Windows: what a launch is to open is read from its arguments whole (`opened_args`), so none is Rune's to deliver.
    #[cfg(windows)]
    rune::url_schemes(std::iter::empty::<&str>());
    rune::single_instance(&instance_id(std::env::var_os("PHANTOM_DATA_DIR").as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSTALL_LINUX: &str = include_str!("../../../scripts/install-linux.sh");
    const INSTALL_MAC: &str = include_str!("../../../scripts/install-mac.sh");

    /// The installed GUI writes the menu entry (`desktop_entry`), named after this id.
    #[test]
    fn the_install_script_has_the_gui_write_the_menu_entry() {
        let flag = crate::platform::desktop_entry::WRITE_FLAG;
        assert!(INSTALL_LINUX.contains(&format!("\n\"$LIB/phantom-gui\" {flag}\n")), "install-linux.sh runs phantom-gui {flag}");
    }

    #[test]
    fn the_app_id_is_the_bundle_id() {
        assert!(INSTALL_MAC.contains(&format!("BUNDLE_ID=\"{APP_ID}\"")));
    }

    #[test]
    fn a_gui_on_another_data_dir_is_another_instance() {
        assert_eq!(instance_id(None), APP_ID);
        let a = instance_id(Some(OsStr::new("/tmp/a")));
        assert_ne!(a, APP_ID);
        assert_eq!(a, instance_id(Some(OsStr::new("/tmp/a"))), "the same dir, the same instance");
        assert_ne!(a, instance_id(Some(OsStr::new("/tmp/b"))));
        // A valid bus name: elements of letters, digits, `_` and `-`, none starting with a digit.
        assert!(a.split('.').all(|e| !e.is_empty()
            && !e.starts_with(|c: char| c.is_ascii_digit())
            && e.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')));
    }
}
