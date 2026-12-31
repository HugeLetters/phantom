//! Real disks for the tests that need one: images `hdiutil` makes and mounts, out of Finder's sight. Every
//! such test gets its disk here.
//!
//! Under load `hdiutil` is busy or stops answering (#1181), so these tests are nextest's group `disk-image`, which
//! runs one at a time. A call that fails in one of the ways [`Failed::may_pass`] lists is tried again. A GitHub
//! runner that still can't has no disk to test on: the test is skipped, and the CI job says so ([`or_skip`]).
//! Anywhere else, and for any other failure, the test fails.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// How many times a call is made before it has failed: once where an earlier test was skipped already.
const TRIES: usize = 3;

/// How long `hdiutil` gets to answer: a healthy one takes seconds, a stuck one minutes.
const ANSWERS_WITHIN: Duration = Duration::from_secs(30);

/// The file in a runner's temp folder that lists the tests skipped, which the job shows as warnings (`ci.yml`):
/// nextest hides what a passing test prints.
const SKIPS: &str = "disk-image-skips";

/// Why an `hdiutil` call failed.
#[derive(Debug, Clone, PartialEq)]
enum Failed {
    /// What it said.
    Said(String),
    /// Nothing for [`ANSWERS_WITHIN`]: it was killed.
    NoAnswer,
}

impl Failed {
    /// Whether the system may do it a moment later, asked the same: it's busy, or didn't see the volume yet.
    fn may_pass(&self) -> bool {
        match self {
            Failed::Said(said) => ["Resource busy", "Resource temporarily unavailable", "no mountable file systems"]
                .iter()
                .any(|passing| said.contains(passing)),
            Failed::NoAnswer => true,
        }
    }
}

/// `call`, made again while it fails in a way that may pass, `wait` run before each, `tries` times in all.
fn tried<T>(tries: usize, mut call: impl FnMut() -> Result<T, Failed>, mut wait: impl FnMut(&Failed)) -> Result<T, Failed> {
    for _ in 1..tries {
        match call() {
            Err(why) if why.may_pass() => wait(&why),
            ended => return ended,
        }
    }
    call()
}

/// What `made` has, or none where the test is to be skipped: on a GitHub runner (`runner`: its temp folder), for a
/// failure that may pass and didn't. The skip is written to [`SKIPS`] there. Any other failure panics.
fn or_skip<T>(made: Result<T, Failed>, runner: Option<&Path>) -> Option<T> {
    match (made, runner) {
        (Ok(made), _) => Some(made),
        (Err(why), Some(runner)) if why.may_pass() => {
            let test = std::thread::current().name().unwrap_or("a test").to_owned();
            let mut skips = std::fs::File::options().create(true).append(true).open(runner.join(SKIPS)).unwrap();
            skips.write_all(format!("{test}: this runner can't mount a disk image: {why:?}\n").as_bytes()).unwrap();
            None
        }
        (Err(why), _) => panic!("no disk image: {why:?}"),
    }
}

/// The GitHub runner's temp folder, if this is one.
fn runner() -> Option<PathBuf> {
    std::env::var_os("GITHUB_ACTIONS")?;
    std::env::var_os("RUNNER_TEMP").map(PathBuf::from)
}

/// How many times a call is made here.
fn tries() -> usize {
    if runner().is_some_and(|runner| runner.join(SKIPS).exists()) { 1 } else { TRIES }
}

/// Runs `hdiutil args` once: what it printed.
fn once(args: &[&str]) -> Result<String, Failed> {
    let _spawning = crate::spawn_lock::spawning();
    let child = Command::new("hdiutil").args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let pid = child.id();
    let (done, answer) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(child.wait_with_output().unwrap()));
    let Ok(out) = answer.recv_timeout(ANSWERS_WITHIN) else {
        let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
        return Err(Failed::NoAnswer);
    };
    match out.status.success() {
        true => Ok(String::from_utf8(out.stdout).unwrap()),
        false => Err(Failed::Said(String::from_utf8_lossy(&out.stderr).trim().to_owned())),
    }
}

/// [`once`], [tried] again, each failure printed.
fn hdiutil(args: &[&str]) -> Result<String, Failed> {
    tried(
        tries(),
        || once(args),
        |why| {
            eprintln!("hdiutil {args:?}: {why:?}, tried again");
            std::thread::sleep(Duration::from_secs(1));
        },
    )
}

/// The disk (`/dev/disk9`) the image at `image` is attached as, in what `hdiutil info` prints.
fn disk_of(info: &str, image: &Path) -> Option<String> {
    let mut lines = info.lines().skip_while(|line| {
        line.strip_prefix("image-path").and_then(|l| l.trim_start().strip_prefix(':')).is_none_or(|path| Path::new(path.trim()) != image)
    });
    lines.next()?;
    let disk = lines.take_while(|line| !line.starts_with("image-path")).find(|line| line.starts_with("/dev/disk"))?;
    disk.split_whitespace().next().map(str::to_owned)
}

/// A disk image, mounted, and detached when dropped.
pub(in crate::engine) struct SmallDisk {
    image: PathBuf,
    pub mount: PathBuf,
    /// The RAM disks [`SmallDisk::renumber`] plugged in.
    others: Vec<String>,
}

impl SmallDisk {
    /// 4 MB of HFS+, mounted in `dir`. None where the test is to be skipped ([`or_skip`]).
    pub fn new(dir: &Path) -> Option<Self> {
        Self::of(dir, "4m", "HFS+")
    }

    /// `size` (as hdiutil takes it) of file system `fs`, mounted in `dir`. None where the test is to be skipped.
    pub fn of(dir: &Path, size: &str, fs: &str) -> Option<Self> {
        Self::at(dir, size, fs, &dir.join(name(fs)))
    }

    /// [`SmallDisk::of`], mounted at `mount`.
    pub fn at(dir: &Path, size: &str, fs: &str, mount: &Path) -> Option<Self> {
        if let Ok(group) = std::env::var("NEXTEST_TEST_GROUP") {
            assert_eq!(group, "disk-image", "a test that mounts a disk image goes in that group of .config/nextest.toml");
        }
        // As the system names it (`/private/var`), which `hdiutil info` prints.
        let image = dir.canonicalize().unwrap().join(format!("{}.dmg", name(fs)));
        let disk = Self { image, mount: mount.to_owned(), others: Vec::new() };
        let path = disk.image.to_str().unwrap();
        // `-ov`: over what a try before left.
        let made = hdiutil(&["create", "-ov", "-size", size, "-fs", fs, "-volname", "PhantomTest", path]);
        or_skip(made.and_then(|_| disk.plug(&[])), runner().as_deref())?;
        Some(disk)
    }

    /// Unplugs it, other drives taking its number, and plugs it in again under another one. None where the
    /// test is to be skipped.
    pub fn renumber(&mut self) -> Option<()> {
        use crate::platform::fs::MetadataExt;
        let mount = self.mount.clone();
        let number = || crate::platform::fs::metadata(&mount).unwrap().dev();
        let was = number();
        for _ in 0..10 {
            let other = self.unplug().and_then(|()| hdiutil(&["attach", "-nomount", "ram://2048"]));
            self.others.push(or_skip(other, runner().as_deref())?.trim().to_owned());
            or_skip(self.plug(&[]), runner().as_deref())?;
            if number() != was {
                return Some(());
            }
        }
        panic!("the drive kept its number");
    }

    /// Ejects it. None where the test is to be skipped.
    pub fn eject(&self) -> Option<()> {
        or_skip(self.unplug(), runner().as_deref())
    }

    /// Mounts it again where it was. None where the test is to be skipped.
    pub fn back(&self) -> Option<()> {
        or_skip(self.plug(&[]), runner().as_deref())
    }

    /// The same disk, attached again so that nothing can be written to it. None where the test is to be skipped.
    pub fn read_only(self) -> Option<Self> {
        or_skip(self.unplug().and_then(|()| self.plug(&["-readonly"])), runner().as_deref())?;
        Some(self)
    }

    /// What the service reads: Finder's figure (`space::disk`), which for an image volume may be
    /// `statfs`'s own.
    pub fn free(&self) -> u64 {
        crate::platform::disk(&self.mount, crate::platform::Fresh::Now).expect("mounted").free_bytes
    }

    /// Mounts it, with `options` too. A try that failed may have attached it without mounting it: it's
    /// detached before the next.
    fn plug(&self, options: &[&str]) -> Result<(), Failed> {
        let (mount, image) = (self.mount.to_str().unwrap(), self.image.to_str().unwrap());
        let args = [&["attach", "-nobrowse", "-mountpoint", mount], options, &[image]].concat();
        tried(
            tries(),
            || once(&args).map(drop),
            |why| {
                eprintln!("hdiutil {args:?}: {why:?}, tried again");
                let _ = self.unplug();
                std::thread::sleep(Duration::from_secs(1));
            },
        )
    }

    /// Detaches it, mounted or not; one that isn't attached is left so.
    fn unplug(&self) -> Result<(), Failed> {
        match disk_of(&hdiutil(&["info"])?, &self.image) {
            Some(disk) => hdiutil(&["detach", "-force", &disk]).map(drop),
            None => Ok(()),
        }
    }
}

impl Drop for SmallDisk {
    fn drop(&mut self) {
        let mut ended = vec![self.unplug()];
        ended.extend(self.others.iter().map(|disk| hdiutil(&["detach", "-force", disk]).map(drop)));
        for why in ended.into_iter().filter_map(Result::err) {
            eprintln!("a disk image stays attached: {why:?}");
        }
    }
}

/// What the image of file system `fs` is called.
fn name(fs: &str) -> String {
    fs.chars().filter(char::is_ascii_alphanumeric).collect()
}

/// #1181, what the runners' `hdiutil` said.
#[test]
fn a_call_that_may_pass_is_tried_again_and_any_other_failure_is_final() {
    let said = |said: &str| Failed::Said(said.into());
    let (busy, unmountable) = (said("hdiutil: detach failed - Resource busy"), said("hdiutil: attach failed - no mountable file systems"));
    let other = said("hdiutil: attach failed - image not recognized");
    let cases = [
        (vec![Ok(())], Ok(())),
        (vec![Err(unmountable.clone()), Err(Failed::NoAnswer), Ok(())], Ok(())),
        (vec![Err(busy.clone()); TRIES], Err(busy)),
        (vec![Err(unmountable), Err(other.clone())], Err(other)),
    ];
    for (answers, ended) in cases {
        let (mut left, mut waits) = (answers.iter().cloned(), 0);
        assert_eq!(tried(TRIES, || left.next().expect("asked no more"), |_| waits += 1), ended, "{answers:?}");
        assert_eq!((left.next(), waits), (None, answers.len() - 1), "{answers:?}");
    }
}

/// Only a runner skips, only for a failure that may pass, and it leaves word of it.
#[test]
fn only_a_runner_that_cant_mount_an_image_skips_and_it_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let skips = || std::fs::read_to_string(dir.path().join(SKIPS)).unwrap_or_default();
    let unmountable = || Failed::Said("hdiutil: attach failed - no mountable file systems".into());
    let fails = |why: Failed, runner: Option<&Path>| std::panic::catch_unwind(|| or_skip::<()>(Err(why), runner)).is_err();
    assert!(fails(unmountable(), None), "on a person's Mac it fails");
    assert!(fails(Failed::Said("hdiutil: attach failed - image not recognized".into()), Some(dir.path())), "another failure fails");
    assert_eq!(or_skip(Ok(1), Some(dir.path())), Some(1));
    assert_eq!(skips(), "");
    assert_eq!(or_skip::<()>(Err(unmountable()), Some(dir.path())), None);
    assert!(skips().contains("only_a_runner_that_cant_mount") && skips().contains("no mountable file systems"), "{}", skips());
}

#[test]
fn an_images_disk_is_found_in_what_hdiutil_info_prints() {
    let info = "framework       : 671\ndriver          : 671\n================================================\n\
        image-path      : /private/tmp/a b/HFS.dmg\nimage-type      : read/write\n/dev/disk4\tGUID_partition_scheme\t\n\
        /dev/disk4s1\tApple_HFS\t/private/tmp/a b/HFS\n================================================\n\
        image-path      : /private/tmp/none.dmg\n================================================\n\
        image-path      : /private/tmp/APFS.dmg\n/dev/disk12         \tGUID_partition_scheme\t\n";
    let disk = |image: &str| disk_of(info, Path::new(image));
    assert_eq!(disk("/private/tmp/a b/HFS.dmg").as_deref(), Some("/dev/disk4"));
    assert_eq!(disk("/private/tmp/APFS.dmg").as_deref(), Some("/dev/disk12"));
    assert_eq!(disk("/private/tmp/none.dmg"), None);
    assert_eq!(disk("/private/tmp/other.dmg"), None);
}
