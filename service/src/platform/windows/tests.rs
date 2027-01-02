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
use crate::platform::{Hold, Names, disk};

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
        born.insert(std::fs::metadata(&at).unwrap().created().unwrap());
        std::fs::remove_file(&at).unwrap();
    }
    assert_eq!(born.len(), 1, "one creation time for all");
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
    sync_dir(&link).unwrap();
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
    assert!(packed.status.success(), "{packed:?}");
    let there = fs::symlink_metadata(&a).unwrap();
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
    // Set back before each write, through another handle: one that sets a time itself is no longer stamped.
    let long_ago = std::time::UNIX_EPOCH + Duration::from_secs(1);
    let mut last = long_ago;
    for n in 0..5u8 {
        File::options().write(true).open(&a).unwrap().set_modified(long_ago).unwrap();
        writer.write_all_at(&[n + 1; 100], 0).unwrap();
        let now = (fs::opened(&writer).unwrap().modified().unwrap(), fs::metadata(&a).unwrap().modified().unwrap());
        assert!(now.0 > long_ago && now.1 > long_ago, "write {n} isn't seen: {now:?}");
        last = now.1;
    }
    drop(writer);
    assert_eq!(fs::metadata(&a).unwrap().modified().unwrap(), last, "closing it changes nothing");
}

/// How finely writes are told apart: not by NTFS's 100 ns but by Windows' clock, whose step [`tick`] takes as none.
#[test]
fn two_writes_within_a_step_of_the_clock_have_one_time() {
    let dir = folder();
    let a = dir.path().join("a");
    let file = File::options().write(true).create_new(true).open(&a).unwrap();
    let mut times = Vec::new();
    for n in 0..2000u32 {
        file.write_all_at(&n.to_le_bytes(), 0).unwrap();
        times.push(fs::opened(&file).unwrap().modified().unwrap());
    }
    let steps = || times.windows(2).map(|w| w[1].duration_since(w[0]).expect("never an earlier one"));
    assert!(steps().any(|step| step.is_zero()), "finer than the clock was thought to be");
    let step = steps().filter(|step| !step.is_zero()).min();
    assert!(step.is_none_or(|step| step < Duration::from_millis(20)), "{step:?}");
}

#[test]
fn a_hole_takes_no_room() {
    let dir = folder();
    let (plain, holes) = (dir.path().join("plain"), dir.path().join("holes"));
    let file = File::create(&plain).unwrap();
    file.set_len(50 << 20).unwrap();
    let blocks = fs::opened(&file).unwrap().blocks() * 512;
    assert_eq!(blocks, 50 << 20, "all of it is taken as it's lengthened");
    let file = File::create(&holes).unwrap();
    fs::leave_holes(&file);
    file.set_len(50 << 20).unwrap();
    file.write_all_at(&[1; 1000], 40 << 20).unwrap();
    file.sync_all().unwrap();
    let there = fs::opened(&file).unwrap();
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
    let mount = |at: &Path| disk(at, crate::platform::Fresh::Now).map(|disk| disk.mount);
    assert!(mount(&deep).is_some() && mount(&deep) == mount(dir.path()));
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
    assert!(set.status.success(), "{set:?}");
    assert_eq!(cases(&wsl), Some(true));
    std::fs::create_dir(wsl.join("in")).unwrap();
    assert_eq!(cases(&wsl.join("in")), Some(true), "as the folder it's made in");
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
    for (name, read) in [("a.", r"C:\folder\a"), ("a ", r"C:\folder\a"), ("NUL", r"\\.\NUL")] {
        assert_eq!(std::path::absolute(Path::new(r"C:\folder").join(name)).unwrap(), Path::new(read), "{name:?} is another to Windows");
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

/// A letter given to a share or a folder, and taken from it, is told of by Windows, once the drive is there or gone.
#[tokio::test]
async fn a_letter_given_and_taken_is_told_of() {
    let dir = folder();
    let whole = dir.path().to_str().unwrap().to_owned();
    let share = format!(r"\\localhost\{}", whole.replacen(':', "$", 1));
    let mut moves = crate::platform::mounts().expect("the system tells");
    let commands: [(&str, [&[&str]; 2]); 2] = [
        ("X:", [&["net", "use", "X:", &share], &["net", "use", "X:", "/delete", "/y"]]),
        ("Y:", [&["subst", "Y:", &whole], &["subst", "Y:", "/d"]]),
    ];
    for (letter, both) in commands {
        let there = || drive(Path::new(&format!(r"{letter}\a"))).unwrap().connected;
        assert!(!there(), "{letter} is taken");
        for (command, comes) in both.into_iter().zip([true, false]) {
            let out = Command::new(command[0]).args(&command[1..]).output().unwrap();
            assert!(out.status.success(), "{command:?}: {out:?}");
            let told = async { while moves.changed().await.is_ok() && there() != comes {} };
            tokio::time::timeout(Duration::from_secs(20), told).await.unwrap_or_else(|_| panic!("never told of {command:?}"));
            assert_eq!(there(), comes, "{command:?}");
        }
    }
}

/// A folder's disk is the one its files are really on, through a junction, whatever its path is written as.
#[test]
fn a_folders_disk_is_where_its_files_are() {
    let dir = folder();
    let there = disk(dir.path(), crate::platform::Fresh::Now).unwrap();
    assert!(there.mount.to_string_lossy().ends_with(r":\"), "{there:?}");
    let link = dir.path().join("link");
    junction(dir.path(), &link);
    assert_eq!(disk(&link, crate::platform::Fresh::Now).map(|d| d.mount), Some(there.mount));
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
        // A rename replaces nothing there either.
        let _ = std::fs::remove_file(root.join("b"));
        rename_excl(&a, &root.join("b")).unwrap();
        std::fs::write(&a, b"a").unwrap();
        assert_eq!(why(&rename_excl(&a, &root.join("b")).unwrap_err()), Some(Why::Taken), "{kind}");
        assert_eq!(largest_file(root), (kind == "msdos").then_some(u64::from(u32::MAX)));
        assert_eq!(tick(root).is_zero(), kind == "ntfs");
        assert_eq!(disk(root, crate::platform::Fresh::Now).unwrap().mount.to_path_buf(), root);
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

/// A network drive is refused whatever it's called, even one of this computer's own, with why: a file there, a folder, and
/// one open.
#[test]
fn a_network_drive_is_refused_by_letter_and_by_name() {
    let dir = folder();
    let whole = dir.path().to_str().unwrap();
    std::fs::write(dir.path().join("a"), b"a").unwrap();
    assert!(fs::metadata(dir.path().join("a")).is_ok(), "the same file, by its own path");
    let share = format!(r"\\localhost\{}", whole.replacen(':', "$", 1));
    let net = |args: &[&str]| {
        let out = Command::new("net").arg("use").args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
    };
    net(&["N:", &share]);
    let refused = [PathBuf::from(&share), PathBuf::from(r"N:\")].map(|root| {
        let a = root.join("a");
        let open = fs::opened(&File::open(&a).unwrap()).map(drop);
        [fs::metadata(&a).map(drop), fs::symlink_metadata(&a).map(drop), fs::metadata(&root).map(drop), open]
    });
    net(&["N:", "/delete", "/y"]);
    let refused_drive = |path: &Path| fs::refused_drive(&proto::AbsolutePath::new(path).unwrap());
    assert!(matches!(refused_drive(Path::new(&share)), Some(proto::Unavailable::NetworkDrive { .. })));
    assert_eq!(refused_drive(dir.path()), None);
    for refused in refused.into_iter().flatten() {
        let e = refused.unwrap_err();
        assert!(why(&e) == Some(Why::CantDo) && e.to_string().contains("network drive"), "{e}");
    }
}

/// A new name that can't be flushed is told, once it's been waited for: here a program lets no other write.
#[test]
fn a_name_that_cant_be_flushed_is_told() {
    let dir = folder();
    let a = dir.path().join("a");
    std::fs::write(&a, b"a").unwrap();
    sync_name(&a).unwrap();
    let held = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&a).unwrap();
    assert_eq!(sync_name(&a).unwrap_err().raw_os_error(), Some(ERROR_SHARING_VIOLATION as i32));
    drop(held);
    assert_eq!(sync_name(&dir.path().join("none")).unwrap_err().kind(), ErrorKind::NotFound);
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

/// Whoever could read or write in the folder, and in what was in it already, no longer can.
#[test]
fn a_private_folder_is_nobody_elses_nor_whats_in_it() {
    let dir = folder();
    let icacls = |path: &Path, args: &[&str]| {
        let out = Command::new("icacls").arg(path).args(args).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    // Everyone, by the SID.
    icacls(dir.path(), &["/grant", "*S-1-1-0:(OI)(CI)F"]);
    let data = dir.path().join("data");
    std::fs::create_dir(&data).unwrap();
    let before = data.join("before");
    std::fs::write(&before, b"a").unwrap();
    assert!(icacls(&before, &[]).contains("Everyone"), "as it was");
    make_private(&data).unwrap();
    // Again changes nothing.
    make_private(&data).unwrap();
    let after = data.join("after");
    std::fs::write(&after, b"a").unwrap();
    for path in [&data, &before, &after] {
        let rights = icacls(path, &[]);
        assert_eq!(rights.matches(":(").count(), 3, "me, the system and its administrators: {rights}");
        assert!(!rights.contains("Everyone"), "{rights}");
    }
    assert_eq!(std::fs::read(&before).unwrap(), b"a", "still mine");
}

/// Its owner can always rewrite its rights, so another's folder can't be made private.
#[test]
fn another_users_folder_is_refused() {
    let dir = folder();
    // The system's, by the SID: CI's runner is an administrator, who may hand a folder to anyone.
    let out = Command::new("icacls").arg(dir.path()).args(["/setowner", "*S-1-5-18"]).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let refused = make_private(dir.path()).unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied, "{refused}");
    assert!(refused.to_string().contains("isn't this user's folder"), "{refused}");
}

/// A first run as administrator leaves nothing a normal run can't use: its data folder, which was the administrators', is the
/// user's, and so is what it makes from then on.
#[test]
fn what_an_elevated_service_makes_is_the_users() {
    use proto::platform::own::{elevated, owner_of, user};
    assert!(elevated().unwrap(), "CI's runner is an administrator");
    let (dir, me) = (folder(), user().unwrap());
    let [data, theirs] = ["data", "theirs"].map(|name| dir.path().join(name));
    let icacls = |path: &Path, args: &[&str]| {
        let out = Command::new("icacls").arg(path).args(args).output().unwrap();
        assert!(out.status.success(), "{out:?}");
    };
    for folder in [&data, &theirs] {
        std::fs::create_dir(folder).unwrap();
        std::fs::write(folder.join("before"), b"a").unwrap();
        icacls(folder, &["/setowner", "*S-1-5-32-544", "/t"]);
    }
    icacls(&theirs, &["/inheritance:r", "/grant", "*S-1-5-32-544:(OI)(CI)F"]);
    // The temp folder may have given the user rights of their own.
    icacls(&theirs, &["/remove:g", &format!("*{me}")]);
    make_private(&data).unwrap();
    let (after, sub) = (data.join("after"), data.join("sub"));
    std::fs::write(&after, b"a").unwrap();
    std::fs::create_dir(&sub).unwrap();
    for path in [&data, &after, &sub] {
        assert_eq!(owner_of(path).unwrap().as_ref(), Some(&me), "{}", path.display());
    }
    as_a_normal_user(|| {
        assert!(std::fs::write(theirs.join("new"), b"b").is_err(), "no administrator any more");
        assert_eq!(owner_of(&data).unwrap().as_ref(), Some(&me), "what a normal run asks of it");
        for path in [data.join("before"), after.clone(), sub.join("new")] {
            std::fs::write(&path, b"b").unwrap();
            std::fs::rename(&path, path.with_extension("old")).unwrap();
            std::fs::remove_file(path.with_extension("old")).unwrap();
        }
    });
}

/// Runs `f` with what this user may do without an administrator's rights.
fn as_a_normal_user(f: impl FnOnce()) {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr::null;
    use windows_sys::Win32::Security::{
        CreateRestrictedToken, CreateWellKnownSid, DISABLE_MAX_PRIVILEGE, ImpersonateLoggedOnUser, RevertToSelf, SID_AND_ATTRIBUTES,
        TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY, WinBuiltinAdministratorsSid,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let (mut mine, mut normal) = (std::ptr::null_mut(), std::ptr::null_mut());
    // Room for the longest there is.
    let (mut administrators, mut len) = ([0u64; 9], 72);
    // SAFETY: this process's own handle, places for a name and two tokens, each then owned here, and nothing for the other lists.
    let _tokens = unsafe {
        assert_ne!(CreateWellKnownSid(WinBuiltinAdministratorsSid, std::ptr::null_mut(), administrators.as_mut_ptr().cast(), &mut len), 0);
        let not = SID_AND_ATTRIBUTES { Sid: administrators.as_mut_ptr().cast(), Attributes: 0 };
        assert_ne!(OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY, &mut mine), 0);
        let mine = OwnedHandle::from_raw_handle(mine);
        assert_ne!(CreateRestrictedToken(mine.as_raw_handle(), DISABLE_MAX_PRIVILEGE, 1, &not, 0, null(), 0, null(), &mut normal), 0);
        assert_ne!(ImpersonateLoggedOnUser(normal), 0, "{}", std::io::Error::last_os_error());
        (mine, OwnedHandle::from_raw_handle(normal))
    };
    f();
    // SAFETY: takes nothing. A panic before leaves the thread so, which ends with the test.
    assert_ne!(unsafe { RevertToSelf() }, 0);
}

#[test]
fn a_folder_is_this_users_or_an_elevated_ones_administrators() {
    let (me, other, administrators) = ("S-1-5-21-1", "S-1-5-21-2", "S-1-5-32-544");
    for elevated in [false, true] {
        assert!(is_theirs(me, me, elevated));
        assert!(!is_theirs(other, me, elevated));
        assert_eq!(is_theirs(administrators, me, elevated), elevated);
    }
}

/// Windows itself lists what keeps the computer awake while it's held, and no longer once it's let go. `powercfg` answers
/// only an administrator, as CI's runner is.
#[test]
fn windows_lists_what_keeps_it_awake_while_held() {
    let name = format!("Phantom's test {}", std::process::id());
    let listed = || {
        let out = Command::new("powercfg").arg("/requests").output().unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8_lossy(&out.stdout).contains(&name)
    };
    let held = prevent_idle_sleep(&name, Hold::Sleep).unwrap();
    assert!(listed(), "held");
    release(held).unwrap();
    assert!(!listed(), "let go");
}

/// Asked as `taskkill` asks, and told that the session ends: heard each time, and the process isn't ended meanwhile.
#[tokio::test]
async fn the_process_is_asked_to_quit_through_its_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE, WM_ENDSESSION, WM_QUERYENDSESSION};
    let mut quit = Quit::watch().unwrap();
    let window = quit_window();
    let post = |message, w| {
        // SAFETY: a window of this process, and a message that carries no pointer.
        assert_ne!(unsafe { PostMessageW(window, message, w, 0) }, 0, "{}", std::io::Error::last_os_error());
    };
    post(WM_CLOSE, 0);
    assert_eq!(quit.asked().await, "WM_CLOSE");
    // Another program may call the end off: then it's none.
    post(WM_QUERYENDSESSION, 0);
    post(WM_ENDSESSION, 0);
    post(WM_CLOSE, 0);
    assert_eq!(quit.asked().await, "WM_CLOSE", "an end called off isn't one");
    post(WM_ENDSESSION, 1);
    assert_eq!(quit.asked().await, "WM_ENDSESSION");
}

/// The window this process is asked to quit through.
fn quit_window() -> windows_sys::Win32::Foundation::HWND {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};
    let class = proto::platform::wide(proto::platform::QUIT_WINDOW);
    let none = std::ptr::null_mut();
    let mut window = none;
    loop {
        // SAFETY: a class name that ends in a zero, and the window found before.
        window = unsafe { FindWindowExW(none, window, class.as_ptr(), std::ptr::null()) };
        assert!(!window.is_null(), "it has none");
        let mut pid = 0;
        // SAFETY: a window, and a place for its process.
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        if pid == std::process::id() {
            return window;
        }
    }
}

fn pipe_name(of: &str) -> std::path::PathBuf {
    format!(r"\\.\pipe\phantom-test-{of}-{}", std::process::id()).into()
}

/// Many clients at once, each its own connection, whether or not the ones before it were answered.
#[tokio::test]
async fn many_clients_have_the_pipe_at_once() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let path = pipe_name("many");
    let listener = socket::Listener::bind(&path).unwrap();
    let mut both = Vec::new();
    for n in 0..20u8 {
        let client = socket::connect(&path).await.unwrap();
        both.push((n, client, listener.accept().await.unwrap().0.into_split()));
    }
    for (n, client, (_, writer)) in &mut both {
        writer.write_all(&[*n]).await.unwrap();
        assert_eq!(client.read_u8().await.unwrap(), *n);
    }
}

/// The name taken first by a program that isn't this user's service: it isn't served through.
#[tokio::test]
async fn a_pipe_another_program_made_isnt_served_on() {
    let path = pipe_name("taken");
    let _taken = proto::platform::testing::Listener::bind_as_any_program(&path).unwrap();
    let refused = socket::Listener::bind(&path).err().expect("refused");
    assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
    assert!(refused.to_string().contains("another program has the pipe"), "{refused}");
}

/// Windows' own word on who may use the pipe: this user, and nobody else.
#[tokio::test]
async fn only_this_user_may_use_the_pipe() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1, SE_KERNEL_OBJECT,
    };
    use windows_sys::Win32::Security::{DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION};
    let path = pipe_name("rights");
    let _listener = socket::Listener::bind(&path).unwrap();
    let client = socket::connect(&path).await.unwrap();
    let asked = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let (none, mut descriptor, mut text) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: an open pipe and places for the answers; the text ends in a zero, and both are freed once, after their last use.
    let said = unsafe {
        let told = GetSecurityInfo(client.as_raw_handle(), SE_KERNEL_OBJECT, asked, none, none, none.cast(), none.cast(), &mut descriptor);
        assert_eq!(told, 0, "{}", std::io::Error::from_raw_os_error(told as i32));
        let written =
            ConvertSecurityDescriptorToStringSecurityDescriptorW(descriptor, SDDL_REVISION_1, asked, &mut text, std::ptr::null_mut());
        assert_ne!(written, 0, "{}", std::io::Error::last_os_error());
        let len = (0..).take_while(|&n| *text.add(n) != 0).count();
        let said = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        LocalFree(descriptor);
        said
    };
    let me = proto::platform::own::user().unwrap();
    let rights: Vec<&str> = said.split('(').skip(1).collect();
    assert_eq!(rights.len(), 1, "one right: {said}");
    // `LA`: how Windows shortens the built-in Administrator's.
    assert!(rights[0].starts_with("A;;") && (rights[0].contains(&me) || rights[0].ends_with(";LA)")), "mine: {said}");
}

/// Has `disk` be as a power cut now would leave it: what Windows had written to it by now, and nothing it only meant to.
fn cut_the_power(disk: &VirtualDisk) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER};
    let volume = File::open(format!(r"\\.\{}", disk.mount.to_str().unwrap().trim_end_matches('\\'))).unwrap();
    let (mut is, mut len, none) = (STORAGE_DEVICE_NUMBER::default(), 0, std::ptr::null_mut());
    let (at, size) = ((&raw mut is).cast(), size_of::<STORAGE_DEVICE_NUMBER>() as u32);
    // SAFETY: an open handle, and a place of the size told for the answer.
    let told =
        unsafe { DeviceIoControl(volume.as_raw_handle(), IOCTL_STORAGE_GET_DEVICE_NUMBER, none, 0, at, size, &mut len, none.cast()) };
    assert_ne!(told, 0, "{}", std::io::Error::last_os_error());
    // Read from below Windows' cache. All but what the image ends with, which says what it is.
    let mut written = vec![0; std::fs::metadata(&disk.image).unwrap().len() as usize - 512];
    let mut raw = File::open(format!(r"\\.\PhysicalDrive{}", is.DeviceNumber)).unwrap();
    written.chunks_mut(1 << 20).for_each(|chunk| raw.read_exact(chunk).unwrap());
    drop((raw, volume));
    disk.eject();
    OpenOptions::new().write(true).open(&disk.image).unwrap().write_all(&written).unwrap();
    disk.back();
}

/// A Move to another drive erases the originals once the copies have their names: each of what it does for that has the name
/// outlive a power cut right after. A plain rename doesn't, so the cut is a real one.
#[test]
fn a_new_name_outlives_a_power_cut() {
    let dir = folder();
    let disk = VirtualDisk::new(dir.path(), 'W');
    let at = |name: &str| disk.mount.join(name);
    std::fs::create_dir_all(at("landed")).unwrap();
    let kept = |rename: &dyn Fn(&Path, &Path)| {
        let (old, new) = (at("staged"), at("landed").join("a"));
        let _ = std::fs::remove_file(&new);
        std::fs::write(&old, [7; 100_000]).unwrap();
        File::options().write(true).open(&old).unwrap().sync_all().unwrap();
        sync_dir(&disk.mount).unwrap();
        rename(&old, &new);
        cut_the_power(&disk);
        let (old, new) = (std::fs::read(old).ok(), std::fs::read(new).ok());
        assert!(old.is_some() != new.is_some() && old.iter().chain(&new).all(|bytes| *bytes == [7; 100_000]), "one whole file");
        new.is_some()
    };
    let plain = |old: &Path, new: &Path| std::fs::rename(old, new).unwrap();
    // Windows writes what it holds back on its own once a second or so.
    assert!((0..5).any(|_| !kept(&plain)), "a plain rename was always on the drive");
    assert!(kept(&|old, new| rename_excl(old, new).unwrap()), "written through");
    let named = |old: &Path, new: &Path| {
        plain(old, new);
        sync_name(new).unwrap();
    };
    assert!(kept(&named), "the file flushed");
    let listed = |old: &Path, new: &Path| {
        plain(old, new);
        sync_dir(new.parent().unwrap()).unwrap();
    };
    assert!(kept(&listed), "its folder flushed");
}

/// The mark of a file from the internet leaves the file's time as it was, also once every handle of it is closed; any other
/// write into a stream of it changes that.
#[test]
fn a_mark_leaves_its_files_time() {
    let dir = folder();
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    for (at, marks) in [(&a, true), (&b, false)] {
        std::fs::write(at, b"mine").unwrap();
        let file = File::options().read(true).write(true).open_no_follow(at).unwrap();
        file.set_modified(std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)).unwrap();
        let file = file.try_clone().unwrap();
        let before = fs::opened(&file).unwrap();
        match marks {
            true => mark_downloaded(&file),
            false => std::fs::write(format!("{}:Zone.Identifier", at.display()), b"x").unwrap(),
        }
        let (held, is) = (fs::opened(&file).unwrap(), fs::metadata(at).unwrap());
        drop(file);
        let stream = std::fs::read_to_string(format!("{}:Zone.Identifier", at.display())).unwrap();
        assert_eq!(stream.contains("\r\nZoneId=3\r\n"), marks, "{stream}");
        let after = fs::metadata(at).unwrap();
        for now in [&held, &is, &after] {
            assert_eq!(now.modified().unwrap() == before.modified().unwrap(), marks, "{}", at.display());
            assert_eq!((now.ino(), now.len()), (before.ino(), 4));
        }
    }
}

/// A file just written, and written into again through a handle from before its mark, keeps its own writes' times.
#[test]
fn a_write_after_the_mark_still_shows() {
    let dir = folder();
    let a = dir.path().join("a");
    let file = File::options().read(true).write(true).create_new(true).open_no_follow(&a).unwrap();
    mark_downloaded(&file);
    // Through another handle: the one a time is set through keeps it.
    let earlier = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    File::options().write(true).open(&a).unwrap().set_modified(earlier).unwrap();
    file.write_all_at(b"more", 0).unwrap();
    assert!(fs::metadata(&a).unwrap().modified().unwrap() > earlier);
}

/// Marked while another program has it open and lets nobody else write into it, as some players do; and the mark is that very
/// file's, renamed meanwhile and with another put at its path.
#[test]
fn a_mark_is_put_on_the_file_thats_open() {
    let dir = folder();
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    let mark = |at: &Path| std::fs::read_to_string(format!("{}:Zone.Identifier", at.display())).ok();
    std::fs::write(&a, b"mine").unwrap();
    let player = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&a).unwrap();
    mark_downloaded(&fs::open_again(&a, false).unwrap());
    assert!(mark(&a).unwrap().contains("ZoneId=3"));
    drop(player);
    let copy = File::create_new(dir.path().join("copy")).unwrap();
    std::fs::rename(&a, &b).unwrap();
    std::fs::write(&a, b"theirs").unwrap();
    copy_mark(&fs::open_again(&b, false).unwrap(), &copy);
    copy_mark(&fs::open_again(&a, false).unwrap(), &File::create_new(dir.path().join("plain")).unwrap());
    assert_eq!(mark(&dir.path().join("copy")), mark(&b));
    assert_eq!((mark(&a), mark(&dir.path().join("plain"))), (None, None), "one with none");
}

/// A drive that holds no marks (FAT, exFAT) has the file left as it was, with no error.
#[test]
fn a_drive_that_holds_no_marks_leaves_the_file_as_it_was() {
    let drives = std::env::var("PHANTOM_TEST_DRIVES").unwrap_or_default();
    for root in drives.split(';').filter(|root| !root.is_empty()) {
        let at = Path::new(root).join("marked");
        std::fs::write(&at, b"mine").unwrap();
        let file = File::options().read(true).write(true).open(&at).unwrap();
        let before = file.metadata().unwrap().modified().unwrap();
        mark_downloaded(&file);
        copy_mark(&file, &file);
        drop(file);
        let marked = std::fs::read(format!("{}:Zone.Identifier", at.display())).is_ok();
        assert_eq!(marked, !matches!(fs_kind(&at).as_deref(), Some("msdos" | "exfat")), "{root}");
        assert_eq!(std::fs::metadata(&at).unwrap().modified().unwrap(), before, "{root}");
        assert_eq!(std::fs::read(&at).unwrap(), b"mine");
        std::fs::remove_file(&at).unwrap();
    }
}
