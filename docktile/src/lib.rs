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
//! Everything system-specific is in [`platform`]; elsewhere this crate holds only the names below.

pub mod platform;

use std::path::Path;

/// The key under which the app keeps the tile's picture (the bytes of an image file) in its preferences.
pub const ICON_KEY: &str = "DockTileIcon";

/// The distributed notification the app posts when the picture under [`ICON_KEY`] changed.
pub const CHANGED: &str = "io.github.hugeletters.phantom.dockTileIconChanged";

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

    use super::app_of;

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
