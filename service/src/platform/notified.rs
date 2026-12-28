//! Watching folders where notify's own backend is what's wanted: FSEvents on macOS, which reports
//! no opens and coalesces writes, and Windows's. Linux asks inotify for less ([`super::watch`], #931).

use std::path::Path;

/// Watches folders for changes, through notify's own backend: what `engine/files.rs`'s watcher uses.
/// Nothing is narrowed here (#931). That macOS lost events (`Flag::Rescan`) notify 8.2 passes on only when it names a
/// folder watched here or one in it, not one above.
pub struct Listener(notify::RecommendedWatcher);

impl Listener {
    /// A watcher that tells `handler` of each change, on a thread of its own.
    pub fn new(handler: impl FnMut(notify::Result<notify::Event>) + Send + 'static) -> notify::Result<Self> {
        notify::Watcher::new(handler, notify::Config::default()).map(Self)
    }

    /// Watches `path`, and everything under it if `recursive`.
    pub fn watch(&mut self, path: &Path, recursive: bool) -> notify::Result<()> {
        let mode = if recursive { notify::RecursiveMode::Recursive } else { notify::RecursiveMode::NonRecursive };
        notify::Watcher::watch(&mut self.0, path, mode)
    }

    /// Stops watching `path`.
    pub fn unwatch(&mut self, path: &Path) -> notify::Result<()> {
        notify::Watcher::unwatch(&mut self.0, path)
    }
}
