//! Which FreeDesktop trash the `trash` crate (5.4) would move an item to, so that Phantom refuses
//! before it moves anything across drives. The crate takes the trash at the top of the item's drive
//! (`.Trash/<uid>`, else `.Trash-<uid>`, made if need be) and, when that's refused for want of
//! permission, the home trash; an item on another drive than the home trash then goes by copying
//! it there and deleting it after (`move_items_no_replace`). A stop in between loses the original,
//! and its copy is no item Undo knows. macOS's Trash never does this: a drive without one says so
//! (`KeptWhy::NoTrash`), and so does Linux now. [`goes`] and [`verdict`] decide from what
//! [`look`] saw on the disks; Linux's [`crate::platform::trash`] asks [`guarded`] first.
//!
//! It also keeps a trash's list (`<trash>/info/<name>.trashinfo`, one per item in
//! `<trash>/files`) as the engine moves items: where an item went ([`Look::went`], read in the one
//! trash [`goes`] picked, never every drive's), and its entry taken away ([`untrashed`]) as an undo
//! puts it back.
//!
//! On macOS it's built for the engine's tests of [`guarded`], so what only Linux calls goes unused.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use proto::KeptWhy;

/// The sticky bit of a mode (`S_ISVTX`, whose type differs between platforms).
const STICKY: u32 = 0o1000;

/// What the crate decides from, for one item: devices are `st_dev`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    /// The item's device.
    pub item: u64,
    /// The item is on the drive the home trash is on (the same top): the crate takes the home trash.
    pub home_drive: bool,
    /// `<top>/.Trash/<uid>`, under a `.Trash` that's a folder, not a symbolic link, with the
    /// sticky bit: the crate takes it first, and only it, when it's there.
    pub shared: Option<Folder>,
    /// `<top>/.Trash-<uid>`.
    pub own: Option<Folder>,
    /// The top of the item's drive, where the crate makes `.Trash-<uid>` when there's none.
    pub top: Folder,
    /// The home trash's device (of the nearest folder above it that's there, if it isn't yet).
    pub home: u64,
}

/// A folder the crate would write into: its device (of its `files`, where an item lands, when
/// that's there) and whether this user may write there, into its `files` and `info` too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Folder {
    pub dev: u64,
    pub writable: bool,
}

/// Which trash the crate would move the item to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goes {
    /// One at the top of the item's drive, on device `.0`.
    Drive(u64),
    /// The home trash.
    Home,
}

/// Which trash the crate would take for an item, as it chooses (`delete_all_canonicalized`): the
/// home trash on the home trash's drive; elsewhere the drive's own, falling back to the home trash
/// when it may not write there.
fn goes(seen: &Seen) -> Goes {
    if seen.home_drive {
        return Goes::Home;
    }
    let picked = seen.shared.or(seen.own).unwrap_or(seen.top);
    if picked.writable { Goes::Drive(picked.dev) } else { Goes::Home }
}

/// Whether the item may go to the trash: only to one on its own device, where it's renamed and
/// never copied. Elsewhere it's kept, as on a Mac's drive with no Trash.
fn verdict(seen: &Seen) -> Result<(), KeptWhy> {
    let dev = match goes(seen) {
        Goes::Drive(dev) => dev,
        Goes::Home => seen.home,
    };
    if dev == seen.item { Ok(()) } else { Err(KeptWhy::NoTrash) }
}

/// Runs `take` (the crate's trashing of `path`) only if [`verdict`] lets the item go, on what
/// `look` sees of it. What can't be seen (the item is gone, say) is left to `take` to report.
pub fn guarded<T>(path: &Path, look: impl FnOnce(&Path) -> Option<Seen>, take: impl FnOnce() -> Result<T, KeptWhy>) -> Result<T, KeptWhy> {
    if let Some(seen) = look(path) {
        verdict(&seen)?;
    }
    take()
}

/// What [`look`] saw for an item, and where the trashes it chose between are.
#[derive(Debug, Clone)]
pub struct Look {
    pub seen: Seen,
    /// The top of the item's drive.
    top: PathBuf,
    /// The home trash.
    home: PathBuf,
    uid: u32,
}

impl Look {
    /// The trash the crate moves the item to, as [`goes`] decides: `<top>/.Trash/<uid>`, else
    /// `<top>/.Trash-<uid>` (made there if need be), or the home trash.
    fn trash(&self) -> PathBuf {
        match goes(&self.seen) {
            Goes::Home => self.home.clone(),
            Goes::Drive(_) if self.seen.shared.is_some() => self.top.join(".Trash").join(self.uid.to_string()),
            Goes::Drive(_) => self.top.join(format!(".Trash-{}", self.uid)),
        }
    }

    /// Where the item went once trashed: the one listed in [`Look::trash`] (and no other trash: one on a
    /// network drive that doesn't answer would hang it, #1157) whose device and inode are `was`.
    pub fn went(&self, was: (u64, u64)) -> Option<PathBuf> {
        let trash = self.trash();
        let trash = trash.canonicalize().unwrap_or(trash);
        let infos: Vec<PathBuf> = std::fs::read_dir(trash.join("info")).ok()?.flatten().map(|e| e.path()).collect();
        went_to(infos.iter().map(PathBuf::as_path), was)
    }
}

/// What the disks hold for trashing `path`, for this user, with the home trash the crate's.
pub fn look(path: &Path) -> Option<Look> {
    // SAFETY: `getuid` reads no memory and can't fail.
    look_with(path, &home_trash()?, unsafe { libc::getuid() })
}

/// The home trash, as the crate finds it: `$XDG_DATA_HOME/Trash`, else
/// `$HOME/.local/share/Trash`.
fn home_trash() -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    set("XDG_DATA_HOME").map(|d| d.join("Trash")).or_else(|| set("HOME").map(|h| h.join(".local/share/Trash")))
}

/// [`look`] with the home trash at `home_trash` and the user `uid`.
fn look_with(path: &Path, home_trash: &Path, uid: u32) -> Option<Look> {
    // As the crate has it: the parent's real path, and the item's own name.
    let item = path.parent()?.canonicalize().ok()?.join(path.file_name()?);
    let dev = std::fs::symlink_metadata(&item).ok()?.dev();
    let top = top(&item, dev)?;
    let top_dev = std::fs::metadata(&top).ok()?.dev();
    let home = existing(home_trash)?;
    let home_dev = std::fs::metadata(&home).ok()?.dev();
    let shared = top.join(".Trash");
    let shared = std::fs::symlink_metadata(&shared)
        .is_ok_and(|m| m.is_dir() && m.mode() & STICKY != 0)
        .then(|| folder(&shared.join(uid.to_string())))
        .flatten();
    let seen = Seen {
        item: dev,
        home_drive: self::top(&home, home_dev).as_deref() == Some(top.as_path()),
        shared,
        own: folder(&top.join(format!(".Trash-{uid}"))),
        top: Folder { dev: top_dev, writable: writable(&top) },
        home: home_dev,
    };
    Some(Look { seen, top, home: home_trash.to_owned(), uid })
}

/// The top of the drive `path` (a real path) is on, as the crate finds it: the mount point nearest
/// above it in the kernel's list (`/` if none is), which a folder mounted elsewhere too (a bind
/// mount) or a btrfs subvolume mounted with its parent makes another than the highest folder on its
/// device. Asks no drive (#1157).
#[cfg(target_os = "linux")]
fn top(path: &Path, _dev: u64) -> Option<PathBuf> {
    Some(super::mounts::mount_point(path))
}

/// Off Linux (the engine's tests of [`guarded`] on macOS), no list of mounts: the highest folder on
/// `path`'s device `dev` it's in, or is.
#[cfg(not(target_os = "linux"))]
fn top(path: &Path, dev: u64) -> Option<PathBuf> {
    path.ancestors().take_while(|a| std::fs::symlink_metadata(a).is_ok_and(|m| m.dev() == dev)).last().map(Path::to_path_buf)
}

/// `path`'s real path, or that of the nearest folder above it that's there.
fn existing(path: &Path) -> Option<PathBuf> {
    path.ancestors().find_map(|a| a.canonicalize().ok())
}

/// The trash folder at `path` (followed, as the crate does), if it's a folder.
fn folder(path: &Path) -> Option<Folder> {
    let m = std::fs::metadata(path).ok()?;
    if !m.is_dir() {
        return None;
    }
    let files = std::fs::metadata(path.join("files")).ok();
    let inside = ["files", "info"].map(|sub| path.join(sub)).into_iter().filter(|sub| sub.exists()).all(|sub| writable(&sub));
    Some(Folder { dev: files.map_or(m.dev(), |f| f.dev()), writable: writable(path) && inside })
}

/// Whether this user may make entries in the folder `path`.
fn writable(path: &Path) -> bool {
    let Ok(c) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return false };
    // SAFETY: a NUL-terminated path that lives through the call.
    unsafe { libc::access(c.as_ptr(), libc::W_OK | libc::X_OK) == 0 }
}

/// Of the items the `.trashinfo` files at `infos` are about, the one whose device and inode are
/// `was`. Every listed item is looked at, not only those listed with the path it had: a
/// `.Trash-<uid>` may record that path otherwise than as it was given.
pub fn went_to<'a>(infos: impl IntoIterator<Item = &'a Path>, was: (u64, u64)) -> Option<PathBuf> {
    let is = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| (m.dev(), m.ino()) == was);
    infos.into_iter().filter_map(in_trash).find(|p| is(p))
}

/// The item a `.trashinfo` file at `info` (`<trash>/info/<name>.trashinfo`) is about:
/// `<trash>/files/<name>`.
pub fn in_trash(info: &Path) -> Option<PathBuf> {
    let name = info.file_name()?.as_bytes().strip_suffix(b".trashinfo")?;
    Some(info.parent()?.parent()?.join("files").join(std::ffi::OsStr::from_bytes(name)))
}

/// Where the item at `in_trash` (`<trash>/files/<name>`) is listed: `<trash>/info/<name>.trashinfo`.
/// `None` if `in_trash` isn't in a trash's `files` folder.
fn info_of(in_trash: &Path) -> Option<PathBuf> {
    let (files, name) = (in_trash.parent()?, in_trash.file_name()?);
    let trash = files.parent().filter(|_| files.file_name() == Some(std::ffi::OsStr::new("files")))?;
    let mut info = name.to_owned();
    info.push(".trashinfo");
    Some(trash.join("info").join(info))
}

/// An item at `in_trash` (`<trash>/files/<name>`) was put back out of the trash: its
/// `<trash>/info/<name>.trashinfo` goes, so the trash doesn't list it any longer.
pub fn untrashed(in_trash: &Path) {
    if let Some(info) = info_of(in_trash) {
        let _ = std::fs::remove_file(info);
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const ITEM: u64 = 1;
    const OTHER: u64 = 2;

    fn at(dev: u64, writable: bool) -> Folder {
        Folder { dev, writable }
    }

    /// An item on a drive of its own, its top read-only and no trash there, the home trash elsewhere.
    fn bare() -> Seen {
        Seen { item: ITEM, home_drive: false, shared: None, own: None, top: at(ITEM, false), home: OTHER }
    }

    #[test]
    fn the_home_trash_on_another_drive_is_refused_with_no_trash() {
        assert_eq!(goes(&bare()), Goes::Home);
        assert_eq!(verdict(&bare()), Err(KeptWhy::NoTrash));
    }

    #[test]
    fn the_drives_own_trash_is_taken_when_it_can_be_written() {
        assert_eq!(verdict(&Seen { own: Some(at(ITEM, true)), ..bare() }), Ok(()));
        assert_eq!(verdict(&Seen { shared: Some(at(ITEM, true)), ..bare() }), Ok(()));
        assert_eq!(verdict(&Seen { top: at(ITEM, true), ..bare() }), Ok(()), "`.Trash-<uid>` is made there");
    }

    /// The crate tries `.Trash/<uid>` alone when it's there: a `.Trash-<uid>` it could use doesn't help.
    #[test]
    fn a_shared_trash_that_cant_be_written_sends_it_home_whatever_else_is_there() {
        let seen = Seen { shared: Some(at(ITEM, false)), own: Some(at(ITEM, true)), top: at(ITEM, true), ..bare() };
        assert_eq!(goes(&seen), Goes::Home);
        assert_eq!(verdict(&seen), Err(KeptWhy::NoTrash));
    }

    #[test]
    fn a_trash_on_the_drive_that_links_to_another_is_refused() {
        assert_eq!(verdict(&Seen { own: Some(at(OTHER, true)), ..bare() }), Err(KeptWhy::NoTrash));
    }

    #[test]
    fn on_the_home_trashs_drive_it_goes_home() {
        let seen = Seen { home_drive: true, home: ITEM, own: Some(at(ITEM, true)), ..bare() };
        assert_eq!(goes(&seen), Goes::Home);
        assert_eq!(verdict(&seen), Ok(()));
    }

    /// The real look, on one drive: a temp dir holds the item and the home trash.
    #[test]
    fn an_item_beside_the_home_trash_is_on_its_drive_and_may_go() {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(target_os = "linux")]
        let mounted = crate::platform::mounts::pretend(dir.path());
        #[cfg(target_os = "linux")]
        mounted.set(&[dir.path()], &[]);
        let item = dir.path().join("a.bin");
        std::fs::write(&item, b"a").unwrap();
        // SAFETY: as in `look`.
        let seen = look_with(&item, &dir.path().join("data/Trash"), unsafe { libc::getuid() }).unwrap().seen;
        assert!(seen.home_drive, "{seen:?}");
        assert_eq!((seen.item, seen.home), (seen.top.dev, seen.item));
        assert_eq!(guarded(&item, |_| Some(seen), || Ok("taken")), Ok("taken"));
    }

    /// Where an item went is looked for in the trash it went to alone (#1157): the same file listed
    /// in another trash (a hard link) isn't taken for where it went.
    #[test]
    fn where_an_item_went_is_looked_for_in_its_own_trash_alone() {
        let dir = tempfile::tempdir().unwrap();
        // Its real path: macOS's temp dir is under a link (`/var`), and where it went is told by real path.
        let real = dir.path().canonicalize().unwrap();
        let uid = 501;
        let top = real.join("drive");
        let home = real.join("home/Trash");
        let trashes = [top.join(".Trash").join(uid.to_string()), top.join(format!(".Trash-{uid}")), home.clone()];
        let mut listed = Vec::new();
        for (n, trash) in trashes.iter().enumerate() {
            std::fs::create_dir_all(trash.join("files")).unwrap();
            std::fs::create_dir_all(trash.join("info")).unwrap();
            let file = trash.join("files/a.bin");
            match listed.first() {
                None => std::fs::write(&file, b"a").unwrap(),
                Some(first) => std::fs::hard_link(first, &file).unwrap(),
            }
            std::fs::write(trash.join("info/a.bin.trashinfo"), format!("[Trash Info]\nPath=/x/{n}\n")).unwrap();
            listed.push(file);
        }
        let m = std::fs::metadata(&listed[0]).unwrap();
        let was = (m.dev(), m.ino());
        let on = |shared, own, home_drive| Look {
            seen: Seen { home_drive, shared, own, top: at(ITEM, true), ..bare() },
            top: top.clone(),
            home: home.clone(),
            uid,
        };
        assert_eq!(on(Some(at(ITEM, true)), Some(at(ITEM, true)), false).went(was).as_ref(), Some(&listed[0]), "`.Trash/<uid>` first");
        assert_eq!(on(None, Some(at(ITEM, true)), false).went(was).as_ref(), Some(&listed[1]), "`.Trash-<uid>`");
        assert_eq!(on(None, None, false).went(was).as_ref(), Some(&listed[1]), "`.Trash-<uid>`, made there");
        assert_eq!(on(None, None, true).went(was).as_ref(), Some(&listed[2]), "the home trash");
        assert_eq!(on(None, None, true).went((m.dev(), m.ino() + 1)), None, "no item is that file");
    }

    /// A folder mounted inside the home trash's drive, on the same device (a bind mount): the crate
    /// takes the trash at that mount point, and so does the look, where the item is then found.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_folder_mounted_on_the_same_device_has_its_own_trash() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().canonicalize().unwrap();
        let drive = dir.join("drive");
        std::fs::create_dir_all(&drive).unwrap();
        let mounted = crate::platform::mounts::pretend(&dir);
        mounted.set(&[&drive], &[]);
        let item = drive.join("a.bin");
        std::fs::write(&item, b"a").unwrap();
        // SAFETY: as in `look`.
        let uid = unsafe { libc::getuid() };
        let look = look_with(&item, &dir.join("home/Trash"), uid).unwrap();
        assert!(!look.seen.home_drive, "{look:?}");
        assert_eq!(verdict(&look.seen), Ok(()));
        let trash = drive.join(format!(".Trash-{uid}"));
        assert_eq!(look.trash(), trash);
        std::fs::create_dir_all(trash.join("info")).unwrap();
        std::fs::create_dir_all(trash.join("files")).unwrap();
        let m = std::fs::metadata(&item).unwrap();
        std::fs::rename(&item, trash.join("files/a.bin")).unwrap();
        std::fs::write(trash.join("info/a.bin.trashinfo"), "[Trash Info]\n").unwrap();
        assert_eq!(look.went((m.dev(), m.ino())), Some(trash.join("files/a.bin")));
    }

    fn folder_() -> impl Strategy<Value = Folder> {
        (1..=3u64, any::<bool>()).prop_map(|(dev, writable)| Folder { dev, writable })
    }

    fn seen() -> impl Strategy<Value = Seen> {
        (1..=3u64, any::<bool>(), prop::option::of(folder_()), prop::option::of(folder_()), folder_(), 1..=3u64)
            .prop_map(|(item, home_drive, shared, own, top, home)| Seen { item, home_drive, shared, own, top, home })
    }

    proptest! {
        /// Nothing is ever let go to a trash on another device than the item's, and a refusal is
        /// always the Mac's "no Trash".
        #[test]
        fn it_goes_only_to_a_trash_on_its_own_device(seen in seen()) {
            let device = match goes(&seen) { Goes::Drive(dev) => dev, Goes::Home => seen.home };
            match verdict(&seen) {
                Ok(()) => prop_assert_eq!(device, seen.item),
                Err(why) => {
                    prop_assert_eq!(why, KeptWhy::NoTrash);
                    prop_assert_ne!(device, seen.item);
                }
            }
        }

        /// Off the home trash's drive, the trash the crate picks there (`.Trash/<uid>`, else
        /// `.Trash-<uid>`, else the top it's made in) decides alone when it can be written: where the
        /// home trash is doesn't matter. When it can't, the home trash on another device refuses.
        #[test]
        fn off_the_home_drive_the_drives_pick_decides(seen in seen(), home in 1..=3u64) {
            prop_assume!(!seen.home_drive);
            let picked = seen.shared.or(seen.own).unwrap_or(seen.top);
            let moved = Seen { home, ..seen };
            if picked.writable {
                prop_assert_eq!(verdict(&seen), verdict(&moved));
                prop_assert_eq!(verdict(&seen).is_ok(), picked.dev == seen.item);
            } else {
                prop_assert_eq!(verdict(&moved).is_ok(), home == seen.item);
            }
        }

        /// A refused item is never handed to the crate.
        #[test]
        fn a_refused_item_is_never_taken(seen in seen()) {
            let mut taken = false;
            let result = guarded(Path::new("/x"), |_| Some(seen), || { taken = true; Ok(()) });
            prop_assert_eq!(taken, verdict(&seen).is_ok());
            prop_assert_eq!(result, verdict(&seen));
        }
    }
}
