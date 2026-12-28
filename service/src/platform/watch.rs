//! Linux's file watcher: inotify, asked for only what the engine's watcher uses (#931). notify's own
//! inotify backend watches `OPEN | MODIFY | CLOSE_WRITE` too, which notify 8 can't narrow: every
//! `pwrite` into a downloading file and every `opendir` of a watched folder woke its thread
//! (131 wakeups a second at 2 MiB/s, 32 while seeding), for events `engine/files.rs` drops at once.
//!
//! What it watches: `CREATE | DELETE | MOVED_FROM | MOVED_TO | ATTRIB`, and `DELETE_SELF | MOVE_SELF`
//! on a folder asked for. Events come out as notify's, so what listens is the same on both OSes.
//! A recursive watch adds one for each folder made or moved in, as notify's does; unlike it, it
//! doesn't follow symbolic links to folders.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use inotify::{EventMask, Inotify, WatchDescriptor, WatchMask, Watches};
use notify::event::{CreateKind, Flag, ModifyKind, RemoveKind, RenameMode};
use notify::{Event, EventKind};

/// What's watched of a folder: each change to what's in it, and to it.
const IN_FOLDER: WatchMask =
    WatchMask::CREATE.union(WatchMask::DELETE).union(WatchMask::MOVED_FROM).union(WatchMask::MOVED_TO).union(WatchMask::ATTRIB);
/// And, of a folder asked for, its own removal and move.
const OF_ITSELF: WatchMask = WatchMask::DELETE_SELF.union(WatchMask::MOVE_SELF);

/// What's watched, which `wd` is which path.
#[derive(Default)]
struct Tree {
    /// Each watched path, its watch, and whether what's made in it is watched too.
    by_path: HashMap<PathBuf, (WatchDescriptor, bool)>,
    by_watch: HashMap<WatchDescriptor, PathBuf>,
}

impl Tree {
    fn forget(&mut self, path: &Path) -> Vec<WatchDescriptor> {
        let under: Vec<PathBuf> = self.by_path.keys().filter(|p| p.starts_with(path)).cloned().collect();
        under
            .into_iter()
            .filter_map(|p| {
                let (wd, _) = self.by_path.remove(&p)?;
                self.by_watch.remove(&wd);
                Some(wd)
            })
            .collect()
    }
}

/// The kernel's events as they came, each with its mask and name, for a test of what's asked for.
#[cfg(test)]
type Delivered = Arc<Mutex<Vec<(EventMask, Option<std::ffi::OsString>)>>>;

type Handler = Box<dyn FnMut(notify::Result<Event>) + Send>;

/// A set of watched folders; each change in them goes to the handler, on a thread of its own, which
/// sleeps in the kernel until there's one. Dropping it ends the thread.
pub struct Listener {
    watches: Watches,
    tree: Arc<Mutex<Tree>>,
    /// Written to once to end the thread.
    stop: Arc<OwnedFd>,
    /// Every event the kernel delivered, whether it means anything here or not: for a test of what's asked for.
    #[cfg(test)]
    delivered: Delivered,
}

impl Listener {
    pub fn new(handler: impl FnMut(notify::Result<Event>) + Send + 'static) -> notify::Result<Self> {
        let inotify = Inotify::init()?;
        // SAFETY: `eventfd` makes a descriptor nothing else has; `OwnedFd` closes it.
        let stop = unsafe {
            let fd = libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK);
            if fd < 0 {
                return Err(io::Error::last_os_error().into());
            }
            Arc::new(OwnedFd::from_raw_fd(fd))
        };
        let (watches, tree) = (inotify.watches(), Arc::new(Mutex::new(Tree::default())));
        let (reading, ends, own) = (tree.clone(), stop.clone(), inotify.watches());
        #[cfg(test)]
        let delivered = Delivered::default();
        #[cfg(test)]
        let counting = delivered.clone();
        std::thread::Builder::new().name("phantom-inotify".into()).spawn(move || {
            read(
                inotify,
                own,
                &reading,
                &ends,
                Box::new(handler),
                #[cfg(test)]
                &counting,
            )
        })?;
        Ok(Self {
            watches,
            tree,
            stop,
            #[cfg(test)]
            delivered,
        })
    }

    /// Watches `path` (and, if `recursive`, every folder under it, now and as they're made).
    pub fn watch(&mut self, path: &Path, recursive: bool) -> notify::Result<()> {
        let mut tree = self.tree.lock().unwrap();
        add(&mut self.watches.clone(), &mut tree, path, recursive, true)?;
        Ok(())
    }

    /// Stops watching `path` and what's under it.
    pub fn unwatch(&mut self, path: &Path) -> notify::Result<()> {
        let mut tree = self.tree.lock().unwrap();
        let gone = tree.forget(path);
        let mut watches = self.watches.clone();
        for wd in gone {
            let _ = watches.remove(wd);
        }
        Ok(())
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: eight bytes to a descriptor of ours.
        unsafe { libc::write(self.stop.as_raw_fd(), &1u64 as *const u64 as *const libc::c_void, 8) };
    }
}

/// Watches `path` as a folder (or a file asked for), and under it if `recursive`.
fn add(watches: &mut Watches, tree: &mut Tree, path: &Path, recursive: bool, itself: bool) -> notify::Result<()> {
    // A folder asked for may be reached through a link; one found under it isn't followed.
    let folder = if itself { std::fs::metadata(path)?.is_dir() } else { std::fs::symlink_metadata(path)?.is_dir() };
    let mask = if itself { IN_FOLDER | OF_ITSELF } else { IN_FOLDER };
    let wd = watches.add(path, mask).map_err(|e| match e.raw_os_error() {
        Some(libc::ENOSPC) => notify::Error::new(notify::ErrorKind::MaxFilesWatch).add_path(path.to_owned()),
        _ if e.kind() == io::ErrorKind::NotFound => notify::Error::new(notify::ErrorKind::PathNotFound).add_path(path.to_owned()),
        _ => notify::Error::io(e).add_path(path.to_owned()),
    })?;
    tree.by_watch.insert(wd.clone(), path.to_owned());
    tree.by_path.insert(path.to_owned(), (wd, recursive && folder));
    if recursive && folder {
        for entry in std::fs::read_dir(path)?.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                // One that can't be watched (it went, or the limit's reached) isn't the whole watch's failure.
                let _ = add(watches, tree, &entry.path(), true, false);
            }
        }
    }
    Ok(())
}

/// The thread: waits for the kernel (or `stop`), and hands each event on as notify's.
fn read(
    mut inotify: Inotify,
    mut watches: Watches,
    tree: &Mutex<Tree>,
    stop: &OwnedFd,
    mut handler: Handler,
    #[cfg(test)] delivered: &Mutex<Vec<(EventMask, Option<std::ffi::OsString>)>>,
) {
    let mut buffer = [0u8; 4096];
    loop {
        let mut polled = [
            libc::pollfd { fd: inotify.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: stop.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        ];
        // SAFETY: two valid entries, and their count.
        let ready = unsafe { libc::poll(polled.as_mut_ptr(), 2, -1) };
        if ready < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return;
        }
        if polled[1].revents != 0 {
            return;
        }
        loop {
            let events = match inotify.read_events(&mut buffer) {
                Ok(events) => events,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => {
                    handler(Err(notify::Error::io(e)));
                    break;
                }
            };
            let mut any = false;
            for event in events {
                any = true;
                #[cfg(test)]
                delivered.lock().unwrap().push((event.mask, event.name.map(OsStr::to_os_string)));
                let mut tree = tree.lock().unwrap();
                for event in translate(&mut watches, &mut tree, event.wd, event.mask, event.name) {
                    handler(Ok(event));
                }
            }
            if !any {
                break;
            }
        }
    }
}

/// What the kernel's event means, as notify's events, and what's watched after it.
fn translate(watches: &mut Watches, tree: &mut Tree, wd: WatchDescriptor, mask: EventMask, name: Option<&OsStr>) -> Vec<Event> {
    if mask.contains(EventMask::Q_OVERFLOW) {
        return vec![Event::new(EventKind::Other).set_flag(Flag::Rescan)];
    }
    let Some(root) = tree.by_watch.get(&wd).cloned() else { return Vec::new() };
    let path = name.map_or_else(|| root.clone(), |name| root.join(name));
    let dir = mask.contains(EventMask::ISDIR);
    let recursive = tree.by_path.get(&root).is_some_and(|(_, recursive)| *recursive);
    let mut found = Vec::new();
    if mask.contains(EventMask::IGNORED) {
        // The kernel dropped the watch itself (what it watched went).
        tree.by_watch.remove(&wd);
        if tree.by_path.get(&root).is_some_and(|(w, _)| *w == wd) {
            tree.by_path.remove(&root);
        }
    }
    if mask.contains(EventMask::MOVED_FROM) {
        found.push(Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::From))).add_path(path.clone()));
        for wd in tree.forget(&path) {
            let _ = watches.remove(wd);
        }
    }
    if mask.contains(EventMask::MOVED_TO) {
        found.push(Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::To))).add_path(path.clone()));
        if dir && recursive {
            let _ = add(watches, tree, &path, true, false);
        }
    }
    if mask.contains(EventMask::MOVE_SELF) {
        found.push(Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::From))).add_path(path.clone()));
    }
    if mask.contains(EventMask::CREATE) {
        found.push(Event::new(EventKind::Create(if dir { CreateKind::Folder } else { CreateKind::File })).add_path(path.clone()));
        if dir && recursive {
            let _ = add(watches, tree, &path, true, false);
        }
    }
    if mask.contains(EventMask::DELETE) {
        found.push(Event::new(EventKind::Remove(if dir { RemoveKind::Folder } else { RemoveKind::File })).add_path(path.clone()));
        for wd in tree.forget(&path) {
            let _ = watches.remove(wd);
        }
    }
    if mask.contains(EventMask::DELETE_SELF) {
        found.push(Event::new(EventKind::Remove(RemoveKind::Folder)).add_path(path.clone()));
    }
    if mask.contains(EventMask::ATTRIB) {
        found.push(Event::new(EventKind::Modify(ModifyKind::Metadata(notify::event::MetadataKind::Any))).add_path(path));
    }
    found
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    /// A listener of `folder`, and the events it hears.
    fn listening(folder: &Path, recursive: bool) -> (Listener, mpsc::Receiver<Event>) {
        let (events, heard) = mpsc::channel();
        let mut listener = Listener::new(move |event| {
            let _ = events.send(event.unwrap());
        })
        .unwrap();
        listener.watch(folder, recursive).unwrap();
        (listener, heard)
    }

    /// Every event heard until one that `last` says is the one waited for, inclusive.
    fn until(heard: &mpsc::Receiver<Event>, last: impl Fn(&Event) -> bool) -> Vec<Event> {
        let mut all = Vec::new();
        loop {
            let event = heard.recv_timeout(Duration::from_secs(20)).expect("the event never came");
            let done = last(&event);
            all.push(event);
            if done {
                return all;
            }
        }
    }

    fn created(path: PathBuf) -> impl Fn(&Event) -> bool {
        move |e| matches!(e.kind, EventKind::Create(_)) && e.paths == [path.clone()]
    }

    /// Writes, opens and reads of what's in a watched folder wake nothing (#931): the kernel isn't
    /// asked for them, so it delivers none. A file made after them is heard, and inotify's events come
    /// in order: by then the thread has been handed every event there was, and only that one.
    #[test]
    fn writes_and_opens_are_not_delivered() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.bin");
        std::fs::write(&file, b"one").unwrap();
        let (listener, heard) = listening(dir.path(), false);
        std::fs::write(&file, b"two").unwrap();
        std::fs::read(&file).unwrap();
        drop(std::fs::read_dir(dir.path()).unwrap());
        let marker = dir.path().join("marker");
        std::fs::write(&marker, b"").unwrap();
        let all = until(&heard, created(marker));
        let delivered = listener.delivered.lock().unwrap().clone();
        assert_eq!(delivered.len(), 1, "the kernel delivered more than the marker's creation: {delivered:?}, heard {all:?}");
    }

    /// What the engine's watcher acts on is heard: a removal, a rename (both halves), a change of
    /// metadata, and the folder's own removal.
    #[test]
    fn removals_renames_and_metadata_changes_are_heard() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("watched");
        std::fs::create_dir(&folder).unwrap();
        for name in ["gone", "from", "attr"] {
            std::fs::write(folder.join(name), b"x").unwrap();
        }
        let (_listener, heard) = listening(&folder, false);
        std::fs::remove_file(folder.join("gone")).unwrap();
        std::fs::rename(folder.join("from"), folder.join("to")).unwrap();
        std::fs::set_permissions(folder.join("attr"), std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        let own = folder.clone();
        let all = until(&heard, move |e| matches!(e.kind, EventKind::Remove(RemoveKind::Folder)) && e.paths == [own.clone()]);
        let has = |kind: fn(&EventKind) -> bool, path: &str| all.iter().any(|e| kind(&e.kind) && e.paths == [folder.join(path)]);
        assert!(has(|k| matches!(k, EventKind::Remove(_)), "gone"), "{all:?}");
        assert!(has(|k| matches!(k, EventKind::Modify(ModifyKind::Name(RenameMode::From))), "from"), "{all:?}");
        assert!(has(|k| matches!(k, EventKind::Modify(ModifyKind::Name(RenameMode::To))), "to"), "{all:?}");
        assert!(has(|k| matches!(k, EventKind::Modify(ModifyKind::Metadata(_))), "attr"), "{all:?}");
    }

    /// A recursive watch hears a folder made under it, and what happens in that folder after.
    #[test]
    fn a_folder_made_in_a_recursive_watch_is_watched_too() {
        let dir = tempfile::tempdir().unwrap();
        let (_listener, heard) = listening(dir.path(), true);
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        // Heard once it's watched: the watch is added before the event is passed on.
        until(&heard, created(sub.clone()));
        let deep = sub.join("deeper");
        std::fs::create_dir(&deep).unwrap();
        until(&heard, created(deep.clone()));
        std::fs::write(deep.join("x"), b"x").unwrap();
        std::fs::remove_file(deep.join("x")).unwrap();
        let x = deep.join("x");
        let all = until(&heard, move |e| matches!(e.kind, EventKind::Remove(_)) && e.paths == [x.clone()]);
        assert!(all.iter().any(|e| matches!(e.kind, EventKind::Create(_))), "{all:?}");
    }

    /// A folder watched at one level isn't watched below it; and one that isn't there isn't watched.
    #[test]
    fn a_one_level_watch_stops_at_the_level_and_a_missing_folder_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        let (mut listener, heard) = listening(dir.path(), false);
        // Nothing here is watched: the kernel says nothing of it.
        std::fs::write(sub.join("deep"), b"").unwrap();
        std::fs::remove_file(sub.join("deep")).unwrap();
        let marker = dir.path().join("marker");
        std::fs::write(&marker, b"").unwrap();
        let all = until(&heard, created(marker));
        assert_eq!(all.len(), 1, "{all:?}");
        assert!(listener.watch(&dir.path().join("none"), false).is_err());
    }

    /// More events than the kernel keeps for a listener that's held up: it drops the rest, and says so.
    #[test]
    fn events_the_kernel_dropped_are_told() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let files = ["a", "b"].map(|name| dir.path().join(name));
        for file in &files {
            std::fs::write(file, b"").unwrap();
        }
        let (events, heard) = mpsc::channel();
        let (go_on, held) = mpsc::channel::<()>();
        let mut listener = Listener::new(move |event| {
            // Held at the first, till the sender is gone.
            let _ = held.recv();
            let _ = events.send(event.unwrap());
        })
        .unwrap();
        listener.watch(dir.path(), false).unwrap();
        let kept: usize = std::fs::read_to_string("/proc/sys/fs/inotify/max_queued_events").unwrap().trim().parse().unwrap();
        // One file after the other: the same event twice in a row is kept once. What the listener has read already
        // (a buffer of 4 KiB) takes no room.
        for i in 0..kept + 1000 {
            std::fs::set_permissions(&files[i % 2], std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        drop(go_on);
        until(&heard, Event::need_rescan);
    }

    /// Unwatched, a folder says nothing more.
    #[test]
    fn an_unwatched_folder_says_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let (mut listener, heard) = listening(dir.path(), false);
        listener.watch(other.path(), false).unwrap();
        listener.unwatch(dir.path()).unwrap();
        std::fs::write(dir.path().join("a"), b"").unwrap();
        let marker = other.path().join("marker");
        std::fs::write(&marker, b"").unwrap();
        let all = until(&heard, created(marker));
        assert_eq!(all.len(), 1, "{all:?}");
    }
}
