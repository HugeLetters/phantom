//! Which drive a path is on, as Linux tells it: by its mount points, with nothing asked of the drive
//! itself, which may have stopped answering (#835).
//!
//! What's mounted is the kernel's list (`/proc/self/mountinfo`). When nothing is mounted at a mount point its
//! folder may stay, an empty one of the disk above it, and looks like any other: Phantom would take it for
//! the drive with everything gone, and download into it. So a mount point is told by name too:
//!
//! - one `/etc/fstab` or an enabled systemd unit names
//! - `/run/media/<user>/<name>` and `/media/<user>/<name>`, where desktops mount what's plugged in
//!
//! One mounted by hand and named nowhere is known only while it's mounted. The disk with the home folder
//! isn't a drive, nor the one `/` is on.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Seek};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::Drive;

/// Where the drive `path` is on is mounted, or would be; `None` if it's on none. Asks nothing of the drive.
pub fn drive_at(path: &Path) -> Option<PathBuf> {
    let table = table(path)?;
    table.drive(&table.untouched(path, read_link)).map(|(at, _)| at.to_owned())
}

/// The drive `path` is on. Follows the path's links, so it may ask the drive.
pub fn drive(path: &Path) -> Option<Drive> {
    let real = resolved(path, |_| false, read_link);
    let table = table(path)?;
    let (at, connected) = table.drive(&real)?;
    Some(Drive { name: at.file_name()?.to_string_lossy().into_owned(), connected })
}

/// The mount point nearest above `path` (a path with no link in it) in the kernel's list, as the
/// `trash` crate finds the top of a file's drive: `/` when none is. Asks nothing of any drive.
pub fn mount_point(path: &Path) -> PathBuf {
    let table = table(path).unwrap_or_default();
    path.ancestors().find(|at| table.mounted.contains(*at)).unwrap_or(Path::new("/")).to_owned()
}

/// The mount points there are.
#[derive(Debug, Default)]
struct Table {
    mounted: BTreeSet<PathBuf>,
    /// The type of the file system at each, as the kernel names it.
    types: BTreeMap<PathBuf, String>,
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

    /// The type of the file system `path`, with no link in it, is on.
    fn fs_type(&self, path: &Path) -> Option<&String> {
        path.ancestors().find_map(|at| self.types.get(at))
    }

    /// Whether `at` is where a desktop mounts what's plugged in, not a folder of a drive mounted further up.
    /// `/media/<name>` isn't one: it may be a plain folder of the user's.
    fn plugged(&self, at: &Path) -> bool {
        let Some(users) = at.parent() else { return false };
        let mut above = users.ancestors().take_while(|a| *a != Path::new("/") && *a != Path::new("/run"));
        (users.parent() == Some(Path::new("/run/media")) || self.user.as_ref().is_some_and(|user| users == Path::new("/media").join(user)))
            && above.all(|a| !self.mounted.contains(a) && !self.named.contains(a))
    }

    /// `path` with its links followed as far as the disk `/` is on has them: nothing mounted on it is asked.
    fn untouched(&self, path: &Path, link: impl Fn(&Path) -> Option<PathBuf>) -> PathBuf {
        resolved(path, |at| at.parent().is_some() && self.mounted.contains(at), link)
    }

    /// As `mountinfo` has it now, with the rest read again.
    fn read(mountinfo: &[u8]) -> io::Result<Self> {
        let types = types(mountinfo);
        let mut table = Self { mounted: types.keys().cloned().collect(), types, ..Self::default() };
        let fstab = none_if_gone(std::fs::read("/etc/fstab"))?.unwrap_or_default();
        let units = enabled(Path::new("/etc/systemd/system"))?;
        table.named = named_in(&fstab).chain(units).map(|at| table.untouched(&at, read_link)).collect();
        table.user = ["USER", "LOGNAME"].into_iter().find_map(std::env::var_os).filter(|user| !user.is_empty());
        table.home = std::env::var_os("HOME").map(|home| table.untouched(Path::new(&home), read_link));
        Ok(table)
    }
}

fn none_if_gone<T>(read: io::Result<T>) -> io::Result<Option<T>> {
    match read {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        read => read.map(Some),
    }
}

/// The type of the file system mounted at the nearest mount point above `path`, as the kernel names it
/// when it's mounted (`ext3` for one the ext4 driver was asked to mount as that). `None` when
/// `mountinfo` can't be read.
pub fn fs_type(path: &Path) -> Option<String> {
    look()?.fs_type(&std::fs::canonicalize(path).ok()?).cloned()
}

/// The mount points `/proc/self/mountinfo` lists, the fifth field of each line, each with its type, the first after the `-`: of
/// two at one place, the last, which hides the other.
fn types(mountinfo: &[u8]) -> BTreeMap<PathBuf, String> {
    let fields = |line: &[u8]| {
        let mut parts = line.split(|&b| b == b' ');
        let point = unescaped(parts.nth(4)?);
        let kind = parts.skip_while(|p| *p != b"-").nth(1)?;
        Some((point, String::from_utf8_lossy(kind).into_owned()))
    };
    mountinfo.split(|&b| b == b'\n').filter_map(fields).collect()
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

/// Where the systemd units in `units` mount that are enabled: those a `.wants` or `.requires` folder there
/// links. One only lying there may be masked, or never used.
fn enabled(units: &Path) -> io::Result<Vec<PathBuf>> {
    let names = |folder: &Path| -> io::Result<Vec<OsString>> {
        none_if_gone(std::fs::read_dir(folder))?.into_iter().flatten().map(|entry| Ok(entry?.file_name())).collect()
    };
    let mut mounts = Vec::new();
    for folder in names(units)?.into_iter().map(|name| units.join(name)) {
        if folder.extension().is_some_and(|e| e == "wants" || e == "requires") {
            mounts.extend(names(&folder)?.iter().filter_map(|unit| mounted_by(unit)));
        }
    }
    Ok(mounts)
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

/// `path` with the links on it followed, as `link` reads one, but none from `stop` on, which isn't looked at.
fn resolved(path: &Path, stop: impl Fn(&Path) -> bool, link: impl Fn(&Path) -> Option<PathBuf>) -> PathBuf {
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
        stopped = stopped || stop(&here);
        let to = if stopped || links == 0 { None } else { link(&here) };
        match to {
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

fn read_link(at: &Path) -> Option<PathBuf> {
    std::fs::read_link(at).ok()
}

/// The table now, `None` if it can't be read. The kernel says when its list changed (a poll of it), so it's read
/// again only then.
fn look() -> Option<Arc<Table>> {
    static LAST: Mutex<Last> = Mutex::new(Last { list: None, table: None });
    struct Last {
        list: Option<File>,
        table: Option<Arc<Table>>,
    }
    let mut last = LAST.lock().unwrap();
    if last.list.as_ref().is_none_or(changed) {
        // Opened, or asked whether it changed, before it's read: a change meanwhile is the next one.
        let list = last.list.take();
        let read = || {
            let mut list = list.map_or_else(|| File::open("/proc/self/mountinfo"), Ok)?;
            let mut lines = Vec::new();
            list.rewind()?;
            list.read_to_end(&mut lines)?;
            io::Result::Ok((list, Table::read(&lines)?))
        };
        // One that fails (no file can be opened just now) leaves the last table, and is tried again next time.
        if let Ok((list, table)) = read() {
            *last = Last { list: Some(list), table: Some(Arc::new(table)) };
        }
    }
    last.table.clone()
}
/// Word of anything mounted or unmounted in this process's view: a wait for `mountinfo` to change.
pub(in crate::platform) struct MountEvents(File);

impl MountEvents {
    pub(in crate::platform) fn new() -> io::Result<Self> {
        File::open("/proc/self/mountinfo").map(Self)
    }

    /// Till there's word since it was last waited for, or since it's made.
    pub(in crate::platform) fn wait(&mut self) -> io::Result<()> {
        loop {
            let mut poll = libc::pollfd { fd: self.0.as_raw_fd(), events: libc::POLLPRI, revents: 0 };
            // SAFETY: one `pollfd`, of a file open through the call.
            let heard = unsafe { libc::poll(&mut poll, 1, -1) };
            match io::Error::last_os_error() {
                _ if heard > 0 && poll.revents & libc::POLLPRI != 0 => return Ok(()),
                // Without that it would be so again at once, for good.
                _ if heard > 0 => return Err(io::Error::other(format!("mountinfo says {:#x}", poll.revents))),
                e if heard < 0 && e.kind() != io::ErrorKind::Interrupted => return Err(e),
                _ => {}
            }
        }
    }
}

/// Whether what's mounted changed since `mountinfo` was opened or last asked.
fn changed(mountinfo: &File) -> bool {
    let mut poll = libc::pollfd { fd: mountinfo.as_raw_fd(), events: libc::POLLPRI, revents: 0 };
    // SAFETY: one `pollfd`, of a file open through the call, which doesn't wait.
    unsafe { libc::poll(&mut poll, 1, 0) != 0 }
}

#[cfg(not(test))]
fn table(_path: &Path) -> Option<Arc<Table>> {
    look()
}

/// What's [`pretend`]ed under, never this machine's own: `/tmp` is a mount on some.
#[cfg(test)]
fn table(path: &Path) -> Option<Arc<Table>> {
    let pretended = PRETENDED.lock().unwrap();
    Some(pretended.iter().find(|(under, _)| path.starts_with(under)).map(|(_, table)| table.clone()).unwrap_or_default())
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
        let mounted = [&[Path::new("/")], mounted].concat();
        let table = Table { mounted: set(&mounted), named: set(named), user: Some("me".into()), ..Table::default() };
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
            mounted: paths(&["/", "/home", "/run", "/mnt/nas", "/mnt/nas/inner", "/run/media/me/Films", "/run/media/you", "/media/stick"])
                .into_iter()
                .collect(),
            named: paths(&["/", "/home", "/mnt/nas", "/mnt/backup", "/mnt/nas/off"]).into_iter().collect(),
            user: Some("me".into()),
            home: Some("/home/me".into()),
            ..Table::default()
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
            // A folder on a drive mounted at what's else a folder of drives.
            ("/run/media/you/Music/a", Some(("/run/media/you", true))),
            ("/media/me", None),
        ] {
            assert_eq!(table.drive(Path::new(path)), drive.map(|(at, connected)| (Path::new(at), connected)), "{path}");
        }
    }

    /// The unit's link in `local-fs.target.wants` enables it. `tmp.mount` is often masked: there's never a drive there.
    #[test]
    fn a_systemd_unit_names_its_mount_point_once_enabled() {
        let dir = tempfile::tempdir().unwrap();
        let wants = dir.path().join("local-fs.target.wants");
        std::fs::create_dir(&wants).unwrap();
        for at in [dir.path().join("tmp.mount"), dir.path().join("mnt-off.mount"), wants.join("mnt-nas.mount"), wants.join("a.service")] {
            std::os::unix::fs::symlink("/dev/null", at).unwrap();
        }
        assert_eq!(enabled(dir.path()).unwrap(), paths(&["/mnt/nas"]));
    }

    #[test]
    fn a_path_is_on_the_file_system_type_of_the_nearest_mount_above_it() {
        let mountinfo = b"26 1 0:23 / / rw shared:1 - ext4 /dev/sda2 rw\n\
            90 26 0:44 / /mnt/My\\040Old rw - ext3 /dev/sdb1 rw\n\
            91 26 0:45 / /mnt rw - tmpfs tmpfs rw\n";
        let table = Table { types: types(mountinfo), ..Table::default() };
        let at = |p: &str| table.fs_type(Path::new(p)).map(String::as_str);
        assert_eq!(at("/home/me/a"), Some("ext4"));
        assert_eq!(at("/mnt/My Old/films/a.mkv"), Some("ext3"));
        assert_eq!(at("/mnt/Other"), Some("tmpfs"));
        assert_eq!(Table::default().fs_type(Path::new("/a")), None);
    }

    #[test]
    fn the_mount_points_are_read_as_the_kernel_and_fstab_and_systemd_write_them() {
        let mountinfo = b"26 1 0:23 / / rw,relatime shared:1 - btrfs /dev/sda2 rw\n\
            90 26 0:44 / /mnt/My\\040NAS rw - cifs //nas/films rw\n\n";
        assert_eq!(types(mountinfo).into_keys().collect::<Vec<_>>(), paths(&["/", "/mnt/My NAS"]));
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

    /// A drive that doesn't answer would hold up whoever so much as reads a link on it, at its mount point too.
    #[test]
    fn nothing_on_a_drive_is_looked_at_to_tell_which_it_is() {
        let table = Table { mounted: paths(&["/", "/mnt/nas"]).into_iter().collect(), ..Table::default() };
        let looked = std::cell::RefCell::new(Vec::new());
        let link = |at: &Path| {
            looked.borrow_mut().push(at.to_owned());
            (at == Path::new("/films")).then(|| "/mnt/nas/films".into())
        };
        assert_eq!(table.untouched(Path::new("/films/a"), link), Path::new("/mnt/nas/films/a"));
        assert_eq!(looked.into_inner(), paths(&["/", "/films", "/", "/mnt"]));
    }

    /// `/mnt` is a link on some systems, and the kernel lists a mount where the links lead.
    #[test]
    fn links_lead_to_the_drive() {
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
            let table = look().expect("read");
            assert!(table.mounted.contains(Path::new("/proc")), "{table:?}");
        }
    }

    /// A mount and an unmount are each heard of once they're done, and nothing between them. In a namespace of a child's own,
    /// so nothing is mounted for anyone else. Skipped where this user may make none; on CI it has to.
    #[test]
    fn a_mount_and_an_unmount_are_heard_of() {
        use std::io::{BufRead, BufReader, Write};
        use std::process::{Command, Stdio};
        let script = "echo $$; read a; mount -t tmpfs none /mnt; echo; read a; umount /mnt; echo; read a";
        let own = [&["unshare", "--user", "--map-root-user", "--mount"][..], &["sudo", "-n", "unshare", "--mount"]];
        let began = own.into_iter().find_map(|with| {
            let mut child = Command::new(with[0]);
            child.args(&with[1..]).args(["sh", "-ec", script]).stdin(Stdio::piped()).stdout(Stdio::piped());
            let mut child = child.spawn().ok()?;
            let (tell, mut said) = (child.stdin.take()?, BufReader::new(child.stdout.take()?));
            let mut pid = String::new();
            said.read_line(&mut pid).ok()?;
            let pid: u32 = pid.trim().parse().ok()?;
            Some((child, tell, said, pid))
        });
        let Some((mut child, mut tell, mut said, pid)) = began else {
            assert!(std::env::var_os("CI").is_none(), "no namespace of its own to mount in");
            eprintln!("skipped: this user may not mount in a namespace of its own");
            return;
        };
        let mut events = MountEvents(File::open(format!("/proc/{pid}/mountinfo")).unwrap());
        for what in ["the mount", "the unmount"] {
            assert!(!changed(&events.0), "before {what}");
            tell.write_all(b"\n").unwrap();
            said.read_line(&mut String::new()).unwrap();
            // Done by now: it says so at once.
            events.wait().unwrap();
        }
        assert!(!changed(&events.0), "said once");
        drop(tell);
        let _ = child.wait();
    }
}
