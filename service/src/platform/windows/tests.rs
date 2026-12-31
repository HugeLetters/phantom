//! What only Windows does with files, on the drive the tests' folder is on (NTFS on GitHub's runner). What every system
//! does is `file_tests.rs`.

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION};
use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

use super::fs::{self, FileExt, MetadataExt, OpenOptionsExt, Why, why};
use super::*;
use crate::platform::{Names, disk};

fn folder() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(fs_kind(dir.path()).as_deref(), Some("ntfs"), "these tests are of NTFS");
    dir
}

fn junction(to: &Path, at: &Path) {
    let made = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(at).arg(to).output().unwrap();
    assert!(made.status.success(), "{made:?}");
}

/// NTFS gives a file made where another was just deleted that one's creation time ("tunneling"), so only the number tells
/// them apart: it's never given again.
#[test]
fn a_file_made_where_one_was_deleted_never_has_its_number() {
    let dir = folder();
    let at = dir.path().join("a");
    let mut seen = std::collections::HashSet::new();
    let mut born = std::collections::HashSet::new();
    for n in 0..500 {
        std::fs::write(&at, b"a").unwrap();
        let there = fs::metadata(&at).unwrap();
        assert!(seen.insert(there.ino()), "the {n}th has a number one before it had");
        born.insert(there.created().unwrap());
        std::fs::remove_file(&at).unwrap();
    }
    println!("{} numbers, {} creation times", seen.len(), born.len());
}

/// Another program may read, write, rename and delete a file Phantom has open. One deleted so has no name left, and its
/// bytes stay for who has it open; another can be made at its path at once.
#[test]
fn an_open_file_can_be_renamed_and_deleted() {
    let dir = folder();
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    std::fs::write(&a, b"mine").unwrap();
    let held = File::options().read(true).write(true).open_no_follow(&a).unwrap();
    let is = fs::opened(&held).unwrap().ino();
    OpenOptions::new().append(true).open(&a).unwrap().write_all(b"!").unwrap();
    std::fs::rename(&a, &b).unwrap();
    assert_eq!(fs::metadata(&b).unwrap().ino(), is);
    std::fs::remove_file(&b).unwrap();
    let gone = fs::opened(&held).unwrap();
    assert_eq!((gone.ino(), gone.nlink()), (is, 0), "deleted, open");
    assert_eq!(fs::symlink_metadata(&b).unwrap_err().kind(), ErrorKind::NotFound);
    let mut bytes = [0; 5];
    held.read_exact_at(&mut bytes, 0).unwrap();
    assert_eq!(&bytes, b"mine!");
    std::fs::write(&b, b"another").unwrap();
    assert_ne!(fs::metadata(&b).unwrap().ino(), is);
}

/// The way a program that knows nothing of POSIX deletes deletes: Explorer's and older ones' (`FileDispositionInfo`). The
/// name stays, and nothing can be opened or made there, until the last one lets go.
#[test]
fn a_file_deleted_the_old_way_holds_its_name_until_its_let_go_of() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_DISPOSITION_INFO, FileDispositionInfo, SetFileInformationByHandle};
    let dir = folder();
    let a = dir.path().join("a");
    std::fs::write(&a, b"mine").unwrap();
    let held = File::open(&a).unwrap();
    let theirs = OpenOptions::new().access_mode(DELETE).open(&a).unwrap();
    let delete = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: an open handle, and the class's own struct.
    let done = unsafe { SetFileInformationByHandle(theirs.as_raw_handle(), FileDispositionInfo, (&raw const delete).cast(), 1) };
    assert_ne!(done, 0, "{}", std::io::Error::last_os_error());
    drop(theirs);
    let looked = fs::symlink_metadata(&a).map(|m| m.nlink());
    let made = OpenOptions::new().write(true).create_new(true).open_no_follow(&a).map(drop);
    println!("while it's held: looked {looked:?}, made {made:?}");
    assert_eq!(fs::opened(&held).unwrap().nlink(), 0, "no name left");
    assert_eq!(why(&looked.unwrap_err()), Some(Why::Denied), "not nothing there, so not a missing file");
    assert_eq!(why(&made.unwrap_err()), Some(Why::Denied));
    drop(held);
    assert_eq!(fs::symlink_metadata(&a).unwrap_err().kind(), ErrorKind::NotFound);
}

/// D2 of #597: with a file in it open, a folder can't be renamed, by Phantom or the person, whatever is shared. Closed, it can.
#[test]
fn a_folder_with_an_open_file_in_it_cant_be_renamed() {
    let dir = folder();
    let (pack, moved) = (dir.path().join("pack"), dir.path().join("moved"));
    std::fs::create_dir_all(pack.join("sub")).unwrap();
    std::fs::write(pack.join("sub").join("a"), b"a").unwrap();
    let held = File::open(pack.join("sub").join("a")).unwrap();
    let (ours, theirs) = (rename_excl(&pack, &moved), std::fs::rename(&pack, &moved));
    println!("ours {ours:?}, std's {theirs:?}");
    assert_eq!(ours.unwrap_err().raw_os_error(), Some(ERROR_ACCESS_DENIED as i32));
    assert!(theirs.is_err());
    drop(held);
    rename_excl(&pack, &moved).unwrap();
}

/// While Phantom has a file open to write, a program that lets no other write meanwhile can't open it: many do, and
/// Windows itself, to run a program. One Phantom only reads it can.
#[test]
fn a_file_open_to_write_is_refused_to_a_program_that_lets_no_other_write() {
    let dir = folder();
    let a = dir.path().join("a");
    std::fs::write(&a, b"mine").unwrap();
    let theirs = || OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&a);
    let writes = fs::open_again(&a, true).unwrap();
    assert_eq!(theirs().unwrap_err().raw_os_error(), Some(ERROR_SHARING_VIOLATION as i32));
    drop(writes);
    let _reads = fs::open_again(&a, false).unwrap();
    theirs().unwrap();
}

/// A file another program holds for itself is still there, and still told: neither gone nor another.
#[test]
fn a_file_another_program_holds_for_itself_is_told_but_not_opened() {
    let dir = folder();
    let a = dir.path().join("a");
    std::fs::write(&a, b"mine").unwrap();
    let is = fs::metadata(&a).unwrap().ino();
    let _theirs = OpenOptions::new().read(true).write(true).share_mode(0).open(&a).unwrap();
    assert_eq!(fs::symlink_metadata(&a).unwrap().ino(), is);
    let refused = fs::open_again(&a, false).unwrap_err();
    assert_eq!((refused.raw_os_error(), why(&refused)), (Some(ERROR_SHARING_VIOLATION as i32), None));
    assert!(rename_excl(&a, &dir.path().join("b")).is_err());
}

/// A junction is a link: never opened as a file nor taken for a folder of its own, but followed on the way to a file.
#[test]
fn a_junction_is_a_link() {
    let dir = folder();
    let (real, link) = (dir.path().join("real"), dir.path().join("link"));
    std::fs::create_dir(&real).unwrap();
    std::fs::write(real.join("a"), b"a").unwrap();
    junction(&real, &link);
    let there = fs::symlink_metadata(&link).unwrap();
    assert!(there.is_symlink() && !there.is_dir());
    assert_eq!(fs::metadata(&link).unwrap().ino(), fs::metadata(&real).unwrap().ino());
    assert_eq!(why(&fs::open_again(&link, false).unwrap_err()), Some(Why::Link));
    assert!(sync_dir(&link).is_err());
    fs::open_again(&link.join("a"), true).unwrap();
}

/// A file the system keeps compressed (WOF, `compact /exe`) is a reparse point that isn't a link: it's opened as what it holds.
#[test]
fn a_file_a_filter_reads_is_opened_whole() {
    let dir = folder();
    let a = dir.path().join("a");
    let bytes: Vec<u8> = (0..200_000u32).map(|n| (n / 1000) as u8).collect();
    std::fs::write(&a, &bytes).unwrap();
    let is = fs::metadata(&a).unwrap().ino();
    let packed = Command::new("compact").args(["/c", "/exe:lzx"]).arg(&a).output().unwrap();
    println!("{}", String::from_utf8_lossy(&packed.stdout));
    let there = fs::symlink_metadata(&a).unwrap();
    println!("attributes {:#x}, {} blocks", std::os::windows::fs::MetadataExt::file_attributes(&*there), there.blocks());
    assert!(there.is_file());
    assert_eq!((there.ino(), there.len()), (is, 200_000));
    let mut read = Vec::new();
    OpenOptions::new().read(true).open_no_follow(&a).unwrap().read_to_end(&mut read).unwrap();
    assert!(read == bytes);
}

/// When a write's time shows: at once through the handle it was made with, and to who looks at the path. Phantom's notes
/// and its watch for edits rest on it.
#[test]
fn a_writes_time_is_seen_while_its_file_is_open() {
    let dir = folder();
    let a = dir.path().join("a");
    std::fs::write(&a, vec![0; 100_000]).unwrap();
    let writer = File::options().read(true).write(true).open(&a).unwrap();
    let mut before = (fs::opened(&writer).unwrap().modified().unwrap(), fs::metadata(&a).unwrap().modified().unwrap());
    for n in 0..5u8 {
        std::thread::sleep(Duration::from_millis(50));
        let began = std::time::SystemTime::now();
        writer.write_all_at(&[n + 1; 100], 0).unwrap();
        let now = (fs::opened(&writer).unwrap().modified().unwrap(), fs::metadata(&a).unwrap().modified().unwrap());
        println!("write {n}: handle {}, path {}, began {:?} before", now.0 > before.0, now.1 > before.1, now.0.duration_since(began));
        assert!(now.0 > before.0 && now.1 > before.1, "write {n} isn't seen: {before:?} {now:?}");
        before = now;
    }
    drop(writer);
    assert_eq!(fs::metadata(&a).unwrap().modified().unwrap(), before.1, "closing it changes nothing");
}

/// How finely writes are told apart.
#[test]
fn two_writes_have_two_times() {
    let dir = folder();
    let a = dir.path().join("a");
    let file = File::options().write(true).create_new(true).open(&a).unwrap();
    let mut times = Vec::new();
    for n in 0..2000u32 {
        file.write_all_at(&n.to_le_bytes(), 0).unwrap();
        times.push(fs::opened(&file).unwrap().modified().unwrap());
    }
    let same = times.windows(2).filter(|w| w[0] == w[1]).count();
    let step = times.windows(2).filter_map(|w| w[1].duration_since(w[0]).ok()).filter(|d| !d.is_zero()).min();
    println!("{same} of 1999 writes have the time of the one before; the least step is {step:?}");
}

#[test]
fn a_hole_takes_no_room() {
    let dir = folder();
    let (plain, holes) = (dir.path().join("plain"), dir.path().join("holes"));
    let file = File::create(&plain).unwrap();
    file.set_len(50 << 20).unwrap();
    let blocks = fs::opened(&file).unwrap().blocks() * 512;
    assert_eq!(blocks, 50 << 20, "all of it is taken as it's lengthened");
    drop(File::create(&holes).unwrap());
    let made = Command::new("fsutil").args(["sparse", "setflag"]).arg(&holes).output().unwrap();
    assert!(made.status.success(), "{made:?}");
    let file = File::options().write(true).open(&holes).unwrap();
    file.set_len(50 << 20).unwrap();
    file.write_all_at(&[1; 1000], 40 << 20).unwrap();
    file.sync_all().unwrap();
    let there = fs::opened(&file).unwrap();
    println!("{} bytes of {}", there.blocks() * 512, there.len());
    assert!(there.len() == 50 << 20 && (1000..1 << 20).contains(&(there.blocks() * 512)));
}

/// Paths over 260 characters are taken by every operation of the seam, as by std's.
#[test]
fn a_long_path_is_taken() {
    let dir = folder();
    let mut deep = dir.path().to_owned();
    for _ in 0..6 {
        deep.push("a long folder name, sixty characters or so, one in the other.x");
    }
    std::fs::create_dir_all(&deep).unwrap();
    assert!(deep.as_os_str().len() > 400);
    let (a, b) = (deep.join("a"), deep.join("b"));
    drop(OpenOptions::new().write(true).create_new(true).open_no_follow(&a).unwrap());
    let is = fs::metadata(&a).unwrap().ino();
    rename_excl(&a, &b).unwrap();
    assert_eq!(fs::symlink_metadata(&b).unwrap().ino(), is);
    sync_dir(&deep).unwrap();
    fs::open_again(&b, true).unwrap();
    assert_eq!(disk(&deep, crate::platform::Fresh::Now), disk(dir.path(), crate::platform::Fresh::Now));
    assert!(takes_length(&deep) && !takes_length(&dir.path().join("x".repeat(256))));
    assert!(!takes_length(&dir.path().join("я".repeat(256))) && takes_length(&dir.path().join("я".repeat(255))));
    std::fs::write(dir.path().join("я".repeat(255)), b"").unwrap();
    assert_eq!(fs::symlink_metadata(dir.path().join("x".repeat(256))).unwrap_err().kind(), ErrorKind::InvalidFilename);
}

/// A rename that only changes the case of a name is done: what's at the new name is the file itself.
#[test]
fn a_name_changes_its_case() {
    let dir = folder();
    let (a, upper) = (dir.path().join("a.txt"), dir.path().join("A.txt"));
    std::fs::write(&a, b"a").unwrap();
    let is = fs::metadata(&a).unwrap().ino();
    rename_excl(&a, &upper).unwrap();
    let names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["A.txt"]);
    assert_eq!(fs::metadata(&upper).unwrap().ino(), is);
}

#[test]
fn a_folder_says_whether_it_tells_cases_apart() {
    let dir = folder();
    assert_eq!(cases(dir.path()), Some(false));
    let wsl = dir.path().join("wsl");
    std::fs::create_dir(&wsl).unwrap();
    let set = Command::new("fsutil").args(["file", "setCaseSensitiveInfo"]).arg(&wsl).arg("enable").output().unwrap();
    println!("{set:?}");
    if set.status.success() {
        assert_eq!(cases(&wsl), Some(true));
        std::fs::create_dir(wsl.join("in")).unwrap();
        assert_eq!(cases(&wsl.join("in")), Some(true), "as the folder it's made in");
    }
    assert_eq!(cases(&dir.path().join("none")), None);
}

/// Every two characters NTFS takes for one, Phantom does too: else two of a torrent's files could be one on the drive.
#[test]
fn names_ntfs_takes_for_one_are_one_to_phantom() {
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlUpcaseUnicodeChar(from: u16) -> u16;
    }
    let names = Names::default();
    let of = |c: u16| char::from_u32(u32::from(c));
    let mut apart = Vec::new();
    for c in 1..=u16::MAX {
        // SAFETY: takes a character and gives one back.
        let upper = unsafe { RtlUpcaseUnicodeChar(c) };
        let (Some(a), Some(b)) = (of(c), of(upper)) else { continue };
        if a != b && names.same(Path::new(&a.to_string()), Path::new(&b.to_string())).is_none() {
            apart.push((a, b));
        }
    }
    assert!(apart.is_empty(), "one to NTFS and two to Phantom: {apart:?}");
}

/// Names Windows gives a meaning of its own or changes are refused before a file is made, so none leads elsewhere.
#[test]
fn names_windows_would_change_are_refused() {
    let names = Names::default();
    for name in [
        "CON",
        "con.txt",
        "nul",
        "NUL.tar.gz",
        "aux ",
        "COM1",
        "lpt9.x",
        "COM¹",
        "CONIN$",
        "a.",
        "a ",
        "a:b",
        "C:x",
        r"..\up",
        "a?",
        "x\u{1}",
    ] {
        assert!(!names.has_characters_for(name), "{name:?}");
    }
    for name in ["CONSOLE", "com", "COM10", "nullify.txt", ".a", "a.b", "я.mkv", "NUL-1"] {
        assert!(names.has_characters_for(name), "{name:?}");
        let at = Path::new(r"C:\folder").join(name);
        assert_eq!(std::path::absolute(&at).unwrap(), at, "Windows reads it as it is");
    }
    for name in ["CON", "con.txt", "NUL", "a.", "a ", "COM1"] {
        println!("{name:?} is {:?}", std::path::absolute(Path::new(r"C:\folder").join(name)));
    }
}

#[test]
fn a_drive_is_told_by_its_path() {
    let at = |path: &str| drive_at(Path::new(path)).map(|at| at.to_string_lossy().into_owned());
    let own = std::env::var("SystemDrive").unwrap();
    assert_eq!(at(&format!(r"{own}\Users\x")), None, "the system's");
    for path in [r"Q:\films\a", r"q:\", r"\\?\Q:\films"] {
        assert_eq!(at(path).as_deref(), Some(r"Q:\"), "{path}");
    }
    for path in [r"\\nas\films\a", r"\\?\UNC\nas\films\a"] {
        assert_eq!(at(path).as_deref(), Some(r"\\nas\films\"), "{path}");
    }
    let q = drive(Path::new(r"Q:\films")).unwrap();
    assert_eq!((q.name.as_str(), q.connected), ("Q:", false), "no drive has the letter");
    let share = drive(Path::new(r"\\localhost\none such\a")).unwrap();
    assert_eq!((share.name.as_str(), share.connected), (r"\\localhost\none such", false));
}

/// A folder's disk is the one its files are really on, through a junction, whatever its path is written as.
#[test]
fn a_folders_disk_is_where_its_files_are() {
    let dir = folder();
    let there = disk(dir.path(), crate::platform::Fresh::Now).unwrap();
    println!("{there:?}");
    assert!(there.mount.to_string_lossy().ends_with(r":\"), "{there:?}");
    let link = dir.path().join("link");
    junction(dir.path(), &link);
    assert_eq!(disk(&link, crate::platform::Fresh::Now).map(|d| d.mount), Some(there.mount));
    for letter in 'A'..='Z' {
        let root = PathBuf::from(format!(r"{letter}:\"));
        println!("{letter}: {:?} {:?} {:?}", disk(&root, crate::platform::Fresh::Now), fs_kind(&root), drive(&root).map(|d| d.connected));
    }
}

/// Drives of other kinds, where CI made some (`PHANTOM_TEST_DRIVES`, each root after a `;`): one whose files can't be told
/// apart for good is refused, whatever is asked of a file there.
#[test]
fn a_drive_that_doesnt_number_its_files_for_good_is_refused() {
    let drives = std::env::var("PHANTOM_TEST_DRIVES").unwrap_or_default();
    for root in drives.split(';').filter(|root| !root.is_empty()) {
        let root = Path::new(root);
        let kind = fs_kind(root).unwrap();
        let a = root.join("a");
        std::fs::write(&a, b"a").unwrap();
        let there = fs::metadata(&a);
        println!("{root:?}: {kind}, {there:?}, {:?}, {:?}", tick(root), disk(root, crate::platform::Fresh::Now));
        println!("rename {:?}, flush {:?}, taken {:?}", rename_excl(&a, &root.join("b")), sync_dir(root), {
            std::fs::write(&a, b"a").unwrap();
            rename_excl(&a, &root.join("b"))
        });
        println!("cases {:?}, largest {:?}", cases(root), largest_file(root));
        assert_eq!(kind == "ntfs", there.is_ok(), "{kind}");
        if let Err(e) = there {
            assert_eq!(why(&e), Some(Why::CantDo), "{e}");
        }
        assert_eq!(rename_excl(&dir_file(), &root.join("c")).map_err(|e| why(&e)), Err(Some(Why::OtherDrive)));
    }
}

/// A file on the tests' own drive.
fn dir_file() -> PathBuf {
    let dir = tempfile::tempdir().unwrap().keep();
    std::fs::write(dir.join("c"), b"c").unwrap();
    dir.join("c")
}

/// Unused rights are given up: sharing is what std's own opens share.
#[test]
fn a_program_that_shares_less_is_the_one_refused() {
    let dir = folder();
    let a = dir.path().join("a");
    std::fs::write(&a, b"a").unwrap();
    let _held = fs::open_again(&a, true).unwrap();
    // As most players open a file: others may read and write, not delete.
    let player = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE).open(&a).unwrap();
    assert!(rename_excl(&a, &dir.path().join("b")).is_err(), "renamed under a player that doesn't allow it");
    drop(player);
    rename_excl(&a, &dir.path().join("b")).unwrap();
}
