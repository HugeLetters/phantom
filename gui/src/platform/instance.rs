//! Who Phantom is to the desktop on Linux: the app id its windows report (Wayland's `app_id`,
//! X11's `WM_CLASS`), which the launcher `<APP_ID>.desktop` matches so the dock shows its icon
//! and one entry, and the one running GUI a later launch hands itself to (`rune::single_instance`),
//! which brings the main window back (`on_reopen`). macOS does both itself, by the bundle.

use std::ffi::OsStr;

/// The app's id, the macOS bundle's too (`scripts/install-mac.sh`), and on Linux the launcher's
/// name without `.desktop` (`scripts/install-linux.sh`).
pub const APP_ID: &str = "io.github.hugeletters.phantom";

/// The id a GUI claims to be the only one by: the app's, unless `PHANTOM_DATA_DIR` points
/// elsewhere. A GUI on another data dir talks to another service, so it runs beside the user's
/// own rather than handing its launch to it; two on the same dir are still one.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn instance_id(data_dir: Option<&OsStr>) -> String {
    match data_dir {
        None => APP_ID.to_owned(),
        // A bus name's element can't start with a digit, hence the letters before the hash.
        Some(dir) => format!("{APP_ID}.data_{:016x}", fnv1a(dir.as_encoded_bytes())),
    }
}

/// Sets the app id and makes this the app's only GUI before it opens a window. False when another
/// GUI of it runs: that one brought its main window back, so this one exits.
#[cfg(not(target_os = "macos"))]
pub fn claim() -> bool {
    rune::set_app_id(APP_ID);
    rune::single_instance(&instance_id(std::env::var_os("PHANTOM_DATA_DIR").as_deref()))
}

/// FNV-1a, 64-bit: the same in every build, unlike std's hashers.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSTALL_LINUX: &str = include_str!("../../../scripts/install-linux.sh");
    const INSTALL_MAC: &str = include_str!("../../../scripts/install-mac.sh");

    #[test]
    fn the_launcher_is_named_after_the_app_id() {
        assert!(INSTALL_LINUX.contains(&format!("\nAPP_ID={APP_ID}\n")), "install-linux.sh's APP_ID is {APP_ID}");
        assert!(INSTALL_LINUX.contains("cat > \"$APPS/$APP_ID.desktop\""), "it writes the launcher as <APP_ID>.desktop");
        assert!(INSTALL_LINUX.contains("\nStartupWMClass=$APP_ID\n"), "and names the X11 class");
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
