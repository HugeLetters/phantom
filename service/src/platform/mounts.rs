//! Which drive a path is on, as Linux tells it: by its mount points, with nothing asked of the drive
//! itself, which may have stopped answering (#835).
//!
//! What's mounted is the kernel's list (`/proc/self/mountinfo`). When nothing is mounted at a mount point its
//! folder may stay, an empty one of the disk above it, and looks like any other: Phantom would take it for
//! the drive with everything gone, and download into it. So a mount point is told by name too:
//!
//! - one `/etc/fstab` or a systemd unit names
//! - `/run/media/<user>/<name>` and `/media/<user>/<name>`, where desktops mount what's plugged in
//!
//! One mounted by hand and named nowhere is known only while it's mounted. The disk with the home folder
//! isn't a drive, nor the one `/` is on.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{Read, Seek};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::Drive;

/// Where the drive `path` is on is mounted, or would be; `None` if it's on none. Asks nothing of the drive.
pub fn drive_at(path: &Path) -> Option<PathBuf> {
    let table = table(path);
    table.drive(&resolved(path, |at| table.mounted.contains(at))).map(|(at, _)| at.to_owned())
}

/// The drive `path` is on. Follows the path's links, so it may ask the drive.
pub fn drive(path: &Path) -> Option<Drive> {
    let path_there = resolved(path, |_| false);
    let table = table(path);
    let (at, connected) = table.drive(&path_there)?;
    Some(Drive { name: at.file_name()?.to_string_lossy().into_owned(), connected })
}

/// The mount points there are.
#[derive(Debug, Default)]
struct Table {
    mounted: BTreeSet<PathBuf>,
    /// Those named to be mounted at, whether or not anything is.
    named: BTreeSet<PathBuf>,
    user: Option<OsString>,
    home: Option<PathBuf>,
}

impl Table {
    /// The mount point `path`, with no link in it, is under, and whether anything is mounted there.
    fn drive<'a>(&self, path: &'a Path) -> Option<(&'a Path, bool)> {
        let is = |at: &&Path| at.parent().is_some() && (self.mounted.contains(*at) || self.named.contains(*at) || self.plugged(at));
        let at = path.ancestors().find(is)?;
        let system = self.home.as_ref().is_some_and(|home| home.starts_with(at));
        (!system).then(|| (at, self.mounted.contains(at)))
    }

    /// Whether `at` is where a desktop mounts what's plugged in. `/media/<name>` isn't one: it may be a
    /// plain folder of the user's.
    fn plugged(&self, at: &Path) -> bool {
        let Some(users) = at.parent() else { return false };
        users.parent() == Some(Path::new("/run/media")) || self.user.as_ref().is_some_and(|user| users == Path::new("/media").join(user))
    }

    /// As `mountinfo` has it now, with the rest read again.
    fn read(mountinfo: &[u8]) -> Self {
        let mounted: BTreeSet<PathBuf> = mount_points(mountinfo).collect();
        let on_root = |path: PathBuf| resolved(&path, |at| mounted.contains(at));
        let fstab = std::fs::read("/etc/fstab").unwrap_or_default();
        let units =
            std::fs::read_dir("/etc/systemd/system").into_iter().flatten().flatten().filter_map(|unit| mounted_by(&unit.file_name()));
        let named = named_in(&fstab).chain(units).map(on_root).collect();
        let user = ["USER", "LOGNAME"].into_iter().find_map(std::env::var_os).filter(|user| !user.is_empty());
        let home = std::env::var_os("HOME").map(|home| on_root(home.into()));
        Self { mounted, named, user, home }
    }
}

/// The mount points `/proc/self/mountinfo` lists: the fifth field of each line.
fn mount_points(mountinfo: &[u8]) -> impl Iterator<Item = PathBuf> {
    mountinfo.split(|&b| b == b'\n').filter_map(|line| line.split(|&b| b == b' ').nth(4)).map(unescaped)
}

/// The mount points `/etc/fstab` names: the second field of each line, `none` for a swap.
fn named_in(fstab: &[u8]) -> impl Iterator<Item = PathBuf> {
    let fields = |line: &[u8]| line.split(u8::is_ascii_whitespace).filter(|f| !f.is_empty()).map(<[u8]>::to_owned).collect::<Vec<_>>();
    let lines = fstab.split(|&b| b == b'\n').map(fields).filter(|fields| fields.first().is_some_and(|f| !f.starts_with(b"#")));
    lines.filter_map(|fields| fields.get(1).map(|f| unescaped(f))).filter(|at| at.is_absolute()).collect::<Vec<_>>().into_iter()
}

/// A path as `mountinfo` and `fstab` write one: a space is `\040`.
fn unescaped(field: &[u8]) -> PathBuf {
    let mut bytes = Vec::new();
    let mut left = field;
    while let Some((&byte, rest)) = left.split_first() {
        let octal = rest.get(..3).filter(|_| byte == b'\\').and_then(|o| u8::from_str_radix(std::str::from_utf8(o).ok()?, 8).ok());
        bytes.push(octal.unwrap_or(byte));
        left = if octal.is_some() { &rest[3..] } else { rest };
    }
    OsString::from_vec(bytes).into()
}

/// Where the systemd unit `name` mounts, which its name says: `mnt-my\x2dnas.mount` is `/mnt/my-nas`.
fn mounted_by(name: &OsStr) -> Option<PathBuf> {
    let name = name.as_bytes();
    let mut left = name.strip_suffix(b".mount").or(name.strip_suffix(b".automount"))?;
    let mut bytes = vec![b'/'];
    while let Some((&byte, rest)) = left.split_first() {
        let hex = left.strip_prefix(b"\\x").and_then(|h| u8::from_str_radix(std::str::from_utf8(h.get(..2)?).ok()?, 16).ok());
        bytes.push(hex.unwrap_or(if byte == b'-' { b'/' } else { byte }));
        left = if hex.is_some() { &left[4..] } else { rest };
    }
    Some(OsString::from_vec(bytes).into())
}

/// `path` with the links on it followed, but none from `stop` on, which isn't looked at.
fn resolved(path: &Path, stop: impl Fn(&Path) -> bool) -> PathBuf {
    let parts = |path: &Path| path.components().rev().map(|c| c.as_os_str().to_owned()).collect::<Vec<_>>();
    let mut left = parts(path);
    let mut at = PathBuf::new();
    let mut stopped = false;
    // As many as the kernel follows.
    let mut links = 40;
    while let Some(part) = left.pop() {
        if Path::new(&part).components().next() == Some(Component::ParentDir) {
            at.pop();
            continue;
        }
        let here = at.join(part);
        stopped |= stop(&here);
        match std::fs::read_link(&here).ok().filter(|_| !stopped && links > 0) {
            Some(to) => {
                links -= 1;
                // An absolute link starts from its own `/`, which `join` keeps.
                left.extend(parts(&to));
            }
            None => at = here,
        }
    }
    at
}

/// The table now. The kernel says when its list changed (a poll of it), so it's read again only then.
fn look() -> Arc<Table> {
    static LAST: Mutex<Option<(File, Arc<Table>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((list, table)) = &*last
        && !changed(list)
    {
        return table.clone();
    }
    let mut read = || {
        // Opened, or asked whether it changed, before it's read: a change meanwhile is the next one.
        let mut list = match last.take() {
            Some((list, _)) => list,
            None => File::open("/proc/self/mountinfo")?,
        };
        let mut lines = Vec::new();
        list.rewind()?;
        list.read_to_end(&mut lines)?;
        std::io::Result::Ok((list, Arc::new(Table::read(&lines))))
    };
    // With no list, no drive is known rather than every named one taken for unplugged.
    let Ok((list, table)) = read() else { return Arc::default() };
    *last = Some((list, table.clone()));
    table
}

/// Whether what's mounted changed since `mountinfo` was opened or last asked.
fn changed(mountinfo: &File) -> bool {
    let mut poll = libc::pollfd { fd: mountinfo.as_raw_fd(), events: libc::POLLPRI, revents: 0 };
    // SAFETY: one `pollfd`, of a file open through the call, which doesn't wait.
    unsafe { libc::poll(&mut poll, 1, 0) != 0 }
}

#[cfg(not(test))]
fn table(_path: &Path) -> Arc<Table> {
    look()
}

/// What's [`pretend`]ed under, never this machine's own: `/tmp` is a mount on some.
#[cfg(test)]
fn table(path: &Path) -> Arc<Table> {
    let pretended = PRETENDED.lock().unwrap();
    pretended.iter().find(|(under, _)| path.starts_with(under)).map(|(_, table)| table.clone()).unwrap_or_default()
}

#[cfg(test)]
static PRETENDED: Mutex<Vec<(PathBuf, Arc<Table>)>> = Mutex::new(Vec::new());

/// Mount points under a test's folder, until it's dropped.
#[cfg(test)]
pub struct Pretend(PathBuf);

/// Paths under `under` have no mount points but those [`Pretend::set`].
#[cfg(test)]
pub fn pretend(under: &Path) -> Pretend {
    Pretend(under.to_owned())
}

#[cfg(test)]
impl Pretend {
    /// What's mounted under it, and what's named to be.
    pub fn set(&self, mounted: &[&Path], named: &[&Path]) {
        let set = |paths: &[&Path]| paths.iter().map(|p| p.to_path_buf()).collect();
        let table = Table { mounted: set(mounted), named: set(named), user: Some("me".into()), home: None };
        let mut pretended = PRETENDED.lock().unwrap();
        pretended.retain(|(under, _)| *under != self.0);
        pretended.push((self.0.clone(), Arc::new(table)));
    }
}

#[cfg(test)]
impl Drop for Pretend {
    fn drop(&mut self) {
        PRETENDED.lock().unwrap().retain(|(under, _)| *under != self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(paths: &[&str]) -> Vec<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn a_path_is_on_the_drive_at_the_mount_point_nearest_above_it_connected_while_mounted() {
        let table = Table {
            mounted: paths(&["/", "/home", "/run", "/mnt/nas", "/mnt/nas/inner", "/run/media/me/Films", "/media/stick"])
                .into_iter()
                .collect(),
            named: paths(&["/", "/home", "/mnt/nas", "/mnt/backup", "/mnt/nas/off"]).into_iter().collect(),
            user: Some("me".into()),
            home: Some("/home/me".into()),
        };
        for (path, drive) in [
            ("/srv/films", None),
            // The home folder's disk.
            ("/home/me/Downloads", None),
            ("/mnt/nas/films/a", Some(("/mnt/nas", true))),
            ("/mnt/nas", Some(("/mnt/nas", true))),
            ("/mnt/nasty", None),
            ("/mnt/nas/inner/a", Some(("/mnt/nas/inner", true))),
            ("/mnt/nas/off/a", Some(("/mnt/nas/off", false))),
            ("/mnt/backup", Some(("/mnt/backup", false))),
            ("/mnt/backup/films", Some(("/mnt/backup", false))),
            ("/run/media/me/Films/a", Some(("/run/media/me/Films", true))),
            ("/run/media/me/Music/a", Some(("/run/media/me/Music", false))),
            ("/media/me/Music/a", Some(("/media/me/Music", false))),
            ("/media/stick/a", Some(("/media/stick", true))),
            // May be plain folders.
            ("/media/plain/a", None),
            ("/media/me", None),
        ] {
            assert_eq!(table.drive(Path::new(path)), drive.map(|(at, connected)| (Path::new(at), connected)), "{path}");
        }
    }

    #[test]
    fn the_mount_points_are_read_as_the_kernel_and_fstab_and_systemd_write_them() {
        let mountinfo = b"26 1 0:23 / / rw,relatime shared:1 - btrfs /dev/sda2 rw\n\
            90 26 0:44 / /mnt/My\\040NAS rw - cifs //nas/films rw\n\n";
        assert_eq!(mount_points(mountinfo).collect::<Vec<_>>(), paths(&["/", "/mnt/My NAS"]));
        let fstab = b"# /dev/sdc1 /mnt/old ext4 defaults\n\nUUID=1\t/mnt/My\\040NAS\text4 noauto 0 0\n  //nas/b   /mnt/b cifs\nUUID=2 none swap sw\nbroken\n";
        assert_eq!(named_in(fstab).collect::<Vec<_>>(), paths(&["/mnt/My NAS", "/mnt/b"]));
        for (unit, at) in [
            ("mnt-my\\x2dnas.mount", Some("/mnt/my-nas")),
            ("mnt-films.automount", Some("/mnt/films")),
            ("sshd.service", None),
            ("mnt-films.mount.d", None),
        ] {
            assert_eq!(mounted_by(OsStr::new(unit)), at.map(PathBuf::from), "{unit}");
        }
    }

    /// `/mnt` is a link on some systems, and the kernel lists a mount where the links lead. A link past a mount
    /// point isn't read: that would ask the drive.
    #[test]
    fn links_lead_to_the_drive_and_none_on_it_is_looked_at_to_tell_it() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().canonicalize().unwrap();
        let (mnt, real) = (dir.join("mnt"), dir.join("real"));
        std::fs::create_dir_all(real.join("nas")).unwrap();
        std::os::unix::fs::symlink("real/../real", &mnt).unwrap();
        std::os::unix::fs::symlink(dir.join("mnt/nas"), dir.join("films")).unwrap();
        std::os::unix::fs::symlink(&real, real.join("nas/on-it")).unwrap();
        std::os::unix::fs::symlink("loop", dir.join("loop")).unwrap();
        let at = real.join("nas");
        let pretend = pretend(&dir);
        pretend.set(&[&at], &[&at]);
        for path in [mnt.join("nas/a"), dir.join("films/a"), dir.join("films")] {
            assert_eq!(drive_at(&path), Some(at.clone()), "{}", path.display());
            assert!(drive(&path).unwrap().connected);
        }
        assert_eq!(drive_at(&at.join("on-it/a")), Some(at.clone()), "by the mount point, its own link not looked at");
        assert!(drive(&at.join("on-it/a")).is_none(), "asked of the drive itself, the link is followed off it");
        assert_eq!(drive_at(&dir.join("loop/a")), None);
        pretend.set(&[], &[&at]);
        let found = drive(&dir.join("films/a")).unwrap();
        assert_eq!((found.name.as_str(), found.connected), ("nas", false));
    }

    #[test]
    fn this_machines_mounts_are_read() {
        for _ in 0..2 {
            assert!(look().mounted.contains(Path::new("/proc")), "{:?}", look());
        }
    }
}
