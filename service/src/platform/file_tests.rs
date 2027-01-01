//! What the engine counts on of [`fs`](super::fs), [`rename_excl`] and the rest, the same on every system: these run on each.

use std::fs::{File, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::fs::{self, FileExt, MetadataExt, OpenOptionsExt, Why, why};
use super::{rename_excl, symlink, sync_dir};

/// A folder for a test, and files in it.
struct Dir(tempfile::TempDir);

impl Dir {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    /// The file `name`, holding `bytes`.
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        std::fs::write(self.at(name), bytes).unwrap();
        self.at(name)
    }

    fn folder(&self, name: &str) -> PathBuf {
        std::fs::create_dir(self.at(name)).unwrap();
        self.at(name)
    }
}

/// Which file `path` is, a link itself if it's one.
fn which(path: &Path) -> (u64, u64) {
    let there = fs::symlink_metadata(path).unwrap();
    (there.dev(), there.ino())
}

#[test]
fn a_file_is_one_file_by_any_name_and_handle_and_no_other() {
    let dir = Dir::new();
    let (a, b, folder) = (dir.file("a", b"same"), dir.file("b", b"same"), dir.folder("folder"));
    let is = which(&a);
    let handle = File::open(&a).unwrap();
    let held = fs::opened(&handle).unwrap();
    assert_eq!((held.dev(), held.ino(), held.nlink()), (is.0, is.1, 1));
    assert_ne!(which(&b), is, "another of the same bytes");
    assert_eq!(which(&b).0, is.0, "on the same drive");
    assert_ne!(which(&folder), is);

    std::fs::hard_link(&a, dir.at("linked")).unwrap();
    assert_eq!(which(&dir.at("linked")), is);
    assert_eq!(fs::metadata(&a).unwrap().nlink(), 2);
    assert_eq!(fs::opened(&handle).unwrap().nlink(), 2);

    // Its number stays with it wherever it goes, and another at its path has its own.
    rename_excl(&a, &folder.join("moved")).unwrap();
    assert_eq!(which(&folder.join("moved")), is);
    dir.file("a", b"same");
    assert_ne!(which(&a), is);
    assert_eq!(fs::symlink_metadata(dir.at("none")).unwrap_err().kind(), ErrorKind::NotFound);
}

#[test]
fn a_files_time_and_size_are_told_whole() {
    let dir = Dir::new();
    let a = dir.file("a", &[7; 5000]);
    // Finer than a microsecond, on every drive that keeps it.
    let time = std::time::UNIX_EPOCH + std::time::Duration::new(1_700_000_000, 123_456_700);
    File::options().write(true).open(&a).unwrap().set_modified(time).unwrap();
    let there = fs::metadata(&a).unwrap();
    assert_eq!((there.len(), there.mtime(), there.mtime_nsec()), (5000, 1_700_000_000, 123_456_700));
    assert_eq!(there.modified().unwrap(), time);
    assert!(there.blocks() * 512 >= 5000, "{}", there.blocks());
}

#[test]
fn reads_and_writes_go_where_theyre_told() {
    let dir = Dir::new();
    let a = dir.file("a", b"0123456789");
    let file = File::options().read(true).write(true).open(&a).unwrap();
    let mut some = [0; 4];
    file.read_exact_at(&mut some, 3).unwrap();
    assert_eq!(&some, b"3456");
    assert_eq!(file.read_at(&mut some, 8).unwrap(), 2, "up to its end");
    assert_eq!(file.read_at(&mut some, 10).unwrap(), 0, "at its end");
    assert_eq!(file.read_at(&mut some, 99).unwrap(), 0, "past it");
    assert_eq!(file.read_exact_at(&mut some, 8).unwrap_err().kind(), ErrorKind::UnexpectedEof);
    file.write_all_at(b"xy", 4).unwrap();
    file.write_all_at(b"end", 13).unwrap();
    assert_eq!(std::fs::read(&a).unwrap(), b"0123xy6789\0\0\0end");
}

/// Many at once through one handle, as peers' pieces come: each lands whole at its own place.
#[test]
fn reads_and_writes_at_once_through_one_handle_dont_mix() {
    const EACH: usize = 16 << 10;
    let dir = Dir::new();
    let file = File::options().read(true).write(true).create_new(true).open(dir.at("a")).unwrap();
    file.set_len(8 * 32 * EACH as u64).unwrap();
    std::thread::scope(|all| {
        for thread in 0..8 {
            let file = &file;
            all.spawn(move || {
                for n in 0..32 {
                    let at = ((n * 8 + thread) * EACH) as u64;
                    let bytes = vec![(n * 8 + thread) as u8; EACH];
                    file.write_all_at(&bytes, at).unwrap();
                    let mut back = vec![0; EACH];
                    file.read_exact_at(&mut back, at).unwrap();
                    assert!(back == bytes, "piece {n} of {thread}");
                }
            });
        }
    });
    let whole = std::fs::read(dir.at("a")).unwrap();
    assert!(whole.chunks(EACH).enumerate().all(|(n, bytes)| bytes.iter().all(|b| *b == n as u8)));
}

#[test]
fn a_link_is_never_opened_through_but_one_on_the_way_is() {
    let dir = Dir::new();
    let (mine, folder) = (dir.file("mine", b"mine"), dir.folder("folder"));
    std::fs::write(folder.join("in"), b"in").unwrap();
    for (link, to) in [("to a file", &mine), ("to nothing", &dir.at("none")), ("to a folder", &folder)] {
        symlink(to, dir.at(link)).unwrap();
        for writes in [false, true] {
            let opened = OpenOptions::new().read(true).write(writes).open_no_follow(&dir.at(link));
            assert_eq!(why(&opened.unwrap_err()), Some(Why::Link), "{link}, writing: {writes}");
            assert_eq!(why(&fs::open_again(&dir.at(link), writes).unwrap_err()), Some(Why::Link), "{link}, again");
        }
        let made = OpenOptions::new().write(true).create_new(true).open_no_follow(&dir.at(link));
        assert!(matches!(why(&made.unwrap_err()), Some(Why::Taken | Why::Link)), "{link}, made");
        let there = fs::symlink_metadata(dir.at(link)).unwrap();
        assert!(there.is_symlink() && !there.is_file() && !there.is_dir(), "{link}");
    }
    assert!(!dir.at("none").exists(), "nothing made through a link");
    assert_eq!(std::fs::read(&mine).unwrap(), b"mine");
    assert_eq!(fs::metadata(dir.at("to a file")).unwrap().ino(), which(&mine).1, "asked through it, it's the file");
    // A folder on the way is where the person wants the files.
    let through = OpenOptions::new().read(true).open_no_follow(&dir.at("to a folder").join("in")).unwrap();
    assert_eq!(fs::opened(&through).unwrap().ino(), which(&folder.join("in")).1);
}

#[test]
fn a_file_on_the_way_isnt_nothing_there() {
    let dir = Dir::new();
    let under = dir.file("a", b"a").join("b").join("c");
    assert_eq!(fs::symlink_metadata(&under).unwrap_err().kind(), ErrorKind::NotADirectory);
    assert_eq!(OpenOptions::new().read(true).open_no_follow(&under).unwrap_err().kind(), ErrorKind::NotADirectory);
    assert_eq!(fs::symlink_metadata(dir.at("none").join("b")).unwrap_err().kind(), ErrorKind::NotFound);
}

#[test]
fn a_rename_replaces_nothing() {
    for no_exclusive in [false, cfg!(unix)] {
        #[cfg(unix)]
        super::NO_EXCLUSIVE_RENAME.store(no_exclusive, std::sync::atomic::Ordering::SeqCst);
        let dir = Dir::new();
        let (a, mine, folder) = (dir.file("a", b"a"), dir.file("mine", b"mine"), dir.folder("folder"));
        let own = dir.folder("own");
        symlink(dir.at("none"), dir.at("link")).unwrap();
        for (from, to) in [(&a, &mine), (&a, &folder), (&a, &dir.at("link")), (&own, &folder), (&own, &mine)] {
            let (was, there) = (which(from), which(to));
            let refused = rename_excl(from, to).unwrap_err();
            assert_eq!(why(&refused), Some(Why::Taken), "{from:?} to {to:?}, {no_exclusive}: {refused}");
            assert_eq!((which(from), which(to)), (was, there));
        }
        assert_eq!(std::fs::read(&mine).unwrap(), b"mine");
        assert_eq!(rename_excl(&dir.at("none"), &dir.at("b")).unwrap_err().kind(), ErrorKind::NotFound);
        assert_eq!(rename_excl(&a, &dir.at("none").join("b")).unwrap_err().kind(), ErrorKind::NotFound);

        let (was, folder_was) = (which(&a), which(&own));
        rename_excl(&a, &folder.join("a")).unwrap();
        rename_excl(&own, &folder.join("own")).unwrap();
        assert_eq!((which(&folder.join("a")), which(&folder.join("own"))), (was, folder_was));
        assert!(!a.exists() && !own.exists());
    }
}

/// On a drive with no exclusive rename, one that fails once its path is taken leaves nothing there.
#[cfg(unix)]
#[test]
fn a_rename_that_fails_leaves_its_new_path_free() {
    super::NO_EXCLUSIVE_RENAME.store(true, std::sync::atomic::Ordering::SeqCst);
    let dir = Dir::new();
    let folder = dir.folder("folder");
    std::fs::write(folder.join("a"), b"a").unwrap();
    super::set_mode(&folder, 0o500).unwrap();
    let failed = rename_excl(&folder.join("a"), &dir.at("b"));
    super::set_mode(&folder, 0o700).unwrap();
    assert_eq!(why(&failed.unwrap_err()), Some(Why::Denied));
    assert!(folder.join("a").exists() && fs::symlink_metadata(dir.at("b")).is_err());
}
#[test]
fn a_folder_is_flushed_through_a_link_too() {
    let dir = Dir::new();
    let folder = dir.folder("folder");
    std::fs::write(folder.join("a"), b"a").unwrap();
    sync_dir(&folder).unwrap();
    symlink(&folder, dir.at("link")).unwrap();
    sync_dir(&dir.at("link")).unwrap();
    assert!(sync_dir(&folder.join("a")).is_err());
    assert_eq!(sync_dir(&dir.at("none")).unwrap_err().kind(), ErrorKind::NotFound);
}
