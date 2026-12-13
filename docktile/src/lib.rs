//! Phantom's Dock tile plugin (#71). While Phantom runs, it sets its own Dock icon; once it quits,
//! a pinned tile shows the bundle's compiled icon. The Dock loads a plugin named by the app's
//! `NSDockTilePlugIn` key, even when the app isn't running, and asks it for the tile's look: this one
//! shows the icon Phantom last kept for it.
//!
//! The plugin runs in the Dock's process, which can't read `gui.json`: the app keeps the icon's
//! picture in its own preferences under [`ICON_KEY`] (`gui/src/platform/app_icon/tile.rs`), and tells
//! the plugin of a change with the distributed notification [`CHANGED`]. No picture kept: the
//! bundle's own icon.
//!
//! A pair of icons (a Light and a Dark one) is kept as two pictures, [`ICON_KEY` and `DARK_ICON_KEY`]: the
//! app can't tell the plugin which Appearance is on, since it has quit, so the plugin watches the
//! system's and picks ([`pick`]). One icon is kept under [`ICON_KEY`] alone.
//!
//! Everything system-specific is in [`platform`]; elsewhere this crate holds only the names below.

pub mod platform;

use std::path::Path;

/// The key under which the app keeps the tile's picture (the bytes of an image file) in its preferences.
pub const ICON_KEY: &str = "DockTileIcon";

/// The key under which the app keeps the Dark half's picture, when it differs from the Light one's.
pub const DARK_ICON_KEY: &str = "DockTileIconDark";

/// The distributed notification the app posts when the picture under [`ICON_KEY`] changed.
pub const CHANGED: &str = "io.github.hugeletters.phantom.dockTileIconChanged";

/// What the app keeps for the two halves, given the picture each shows (`None`: the bundle's own
/// icon, whose picture is `bundle`): the pictures under [`ICON_KEY`] and [`DARK_ICON_KEY`]. Two
/// halves that show the same keep one, the bundle's own none; a pair keeps both, naming the bundle's
/// icon by its picture, as the plugin takes an absent Dark picture for the Light one's.
pub fn halves<'a>(light: Option<&'a [u8]>, dark: Option<&'a [u8]>, bundle: Option<&'a [u8]>) -> (Option<&'a [u8]>, Option<&'a [u8]>) {
    if light == dark { (light, None) } else { (light.or(bundle), dark.or(bundle)) }
}

/// The picture to show in an Appearance, from what the app kept: the Dark one in the dark
/// Appearance if there is one, else the one picture. `None`: the bundle's own icon.
pub fn pick<T>(light: Option<T>, dark: Option<T>, dark_appearance: bool) -> Option<T> {
    if dark_appearance { dark.or(light) } else { light }
}

/// Whether an `NSAppearance`'s name (`NSAppearanceNameDarkAqua`, `…VibrantDark`, …) is a dark one.
pub fn is_dark(appearance_name: &str) -> bool {
    appearance_name.contains("Dark")
}

/// The Objective-C class the bundle's `NSPrincipalClass` names.
pub const CLASS: &str = "PhantomDockTilePlugIn";

/// The app a plugin sits in, from the plugin's own path: `X.app/Contents/PlugIns/Y.docktileplugin`
/// gives `X.app`. The plugin asks that bundle for the preferences domain to read, so it follows the
/// app's identifier wherever it is. `None` for a plugin anywhere else.
pub fn app_of(plugin: &Path) -> Option<&Path> {
    let app = plugin.parent()?.parent()?.parent()?;
    let inside = plugin.parent()?.file_name()? == "PlugIns" && plugin.parent()?.parent()?.file_name()? == "Contents";
    (inside && app.extension()? == "app").then_some(app)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{app_of, halves, is_dark, pick};

    #[test]
    fn a_pair_shows_each_half_in_its_appearance() {
        let (light, dark) = halves(Some(b"sun"), Some(b"moon"), Some(b"own"));
        assert_eq!(pick(light, dark, false), Some(&b"sun"[..]));
        assert_eq!(pick(light, dark, true), Some(&b"moon"[..]));
    }

    #[test]
    fn one_picture_shows_in_both_appearances() {
        let (light, dark) = halves(Some(b"one"), Some(b"one"), Some(b"own"));
        assert_eq!((light, dark), (Some(&b"one"[..]), None));
        assert_eq!(pick(light, dark, true), Some(&b"one"[..]));
        assert_eq!(pick(light, dark, false), Some(&b"one"[..]));
    }

    #[test]
    fn the_bundles_own_icon_alone_keeps_nothing() {
        let (light, dark) = halves(None, None, Some(b"own"));
        assert_eq!((light, dark), (None, None));
        assert_eq!(pick::<&[u8]>(light, dark, true), None);
    }

    #[test]
    fn a_pair_with_the_bundles_icon_as_a_half_keeps_its_picture() {
        let (light, dark) = halves(Some(b"sun"), None, Some(b"own"));
        assert_eq!(pick(light, dark, true), Some(&b"own"[..]));
        assert_eq!(pick(light, dark, false), Some(&b"sun"[..]));
        let (light, dark) = halves(None, Some(b"moon"), Some(b"own"));
        assert_eq!(pick(light, dark, false), Some(&b"own"[..]));
        assert_eq!(pick(light, dark, true), Some(&b"moon"[..]));
    }

    #[test]
    fn dark_appearances_are_told_by_name() {
        for name in ["NSAppearanceNameDarkAqua", "NSAppearanceNameVibrantDark", "NSAppearanceNameAccessibilityHighContrastDarkAqua"] {
            assert!(is_dark(name), "{name}");
        }
        for name in ["NSAppearanceNameAqua", "NSAppearanceNameVibrantLight", "NSAppearanceNameAccessibilityHighContrastAqua"] {
            assert!(!is_dark(name), "{name}");
        }
    }

    #[test]
    fn the_app_is_three_levels_above_the_plugin() {
        let plugin = Path::new("/Users/me/Applications/Phantom.app/Contents/PlugIns/Phantom.docktileplugin");
        assert_eq!(app_of(plugin), Some(Path::new("/Users/me/Applications/Phantom.app")));
    }

    #[test]
    fn a_plugin_outside_an_app_has_none() {
        for path in [
            "/tmp/Phantom.docktileplugin",
            "/tmp/Phantom.app/Contents/MacOS/Phantom.docktileplugin",
            "/tmp/x/Contents/PlugIns/Phantom.docktileplugin",
            "/Phantom.docktileplugin",
        ] {
            assert_eq!(app_of(Path::new(path)), None, "{path}");
        }
    }
}
