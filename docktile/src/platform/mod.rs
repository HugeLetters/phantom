//! What's specific to the system: the plugin itself is macOS's.

#[cfg(target_os = "macos")]
mod appkit;

#[cfg(target_os = "macos")]
pub use appkit::icon_data;
