//! What's specific to the system: the plugin itself is macOS's.

#[cfg(target_os = "macos")]
mod appkit;
#[cfg(target_os = "macos")]
mod oslog;

#[cfg(target_os = "macos")]
pub use appkit::{dark_icon_data, icon_data, tile_view};
#[cfg(target_os = "macos")]
pub use oslog::log;
