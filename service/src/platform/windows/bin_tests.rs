//! The Recycle Bin itself, on the drive the tests' folder is on and on those CI made (`PHANTOM_TEST_DRIVES`). Each test
//! takes what it put in the bin out again. What Delete and Undo do with it: `engine/trash.rs`.

use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use proto::KeptWhy;
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION};
use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;

use super::bin::{info_of, limit, setting, volume};
use super::fs::{self, MetadataExt};
use super::volume::space;
use super::*;

/// An item in the bin, erased at the end.
struct InBin(PathBuf);

impl InBin {
    fn info(&self) -> PathBuf {
        info_of(&self.0).unwrap()
    }
}

impl Drop for InBin {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.info());
        let _ = std::fs::remove_file(&self.0).or_else(|_| std::fs::remove_dir_all(&self.0));
    }
}

fn take(path: &Path) -> InBin {
    InBin(trash(path).unwrap().unwrap())
}

/// The drives CI made, which it always has.
fn drives() -> Vec<PathBuf> {
    let drives = std::env::var("PHANTOM_TEST_DRIVES").unwrap_or_default();
    let drives: Vec<PathBuf> = drives.split(';').filter(|root| !root.is_empty()).map(PathBuf::from).collect();
    assert!(std::env::var_os("CI").is_none() || drives.iter().any(|root| is_ntfs(root)), "{drives:?}");
    drives
}

fn is_ntfs(root: &Path) -> bool {
    fs_kind(root).as_deref() == Some("ntfs")
}

/// Held by a test that uses the bins of [`drives`], as one changes their settings.
fn alone() -> File {
    let lock = File::create(std::env::temp_dir().join("phantom-bin-tests.lock")).unwrap();
    lock.lock().unwrap();
    lock
}

/// As another operation: on a thread of its own.
fn apart<T: Send>(what: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| scope.spawn(what).join().unwrap())
}

fn os_error(code: u32) -> String {
    std::io::Error::from_raw_os_error(code as i32).to_string()
}

/// Explorer's own list of the bin holds the items taken here, each by its folder and size, and its Restore puts them back.
/// An `$I` of no item, as a crash leaves it, isn't listed.
#[test]
fn explorer_lists_and_restores_what_phantom_put_in_the_bin() {
    let dir = tempfile::tempdir().unwrap();
    let pack = dir.path().join("my pack.v1");
    std::fs::create_dir(&pack).unwrap();
    std::fs::write(pack.join("a"), vec![1; 5000]).unwrap();
    let file = dir.path().join("фильм.mkv");
    std::fs::write(&file, vec![2; 70_000]).unwrap();
    let ino = |path: &Path| fs::symlink_metadata(path).unwrap().ino();
    let were = [ino(&pack), ino(&file)];
    let went = [take(&pack), take(&file)];
    assert!(!pack.exists() && !file.exists());
    assert_eq!([ino(&went[0].0), ino(&went[1].0)], were, "the same ones, in the bin");
    let no_item = InBin(went[1].0.with_file_name("$RPHGONE.mkv"));
    std::fs::copy(went[1].info(), no_item.info()).unwrap();

    let script = r#"[Console]::OutputEncoding = [Text.Encoding]::UTF8
        $all = @((New-Object -ComObject Shell.Application).NameSpace(10).Items())
        $ours = @($env:AT -split '\|')
        foreach ($at in $ours) {
            $i = $all | ? { $_.Path -eq $at }
            $age = ((Get-Date).ToUniversalTime() - $i.ExtendedProperty('System.Recycle.DateDeleted')).TotalMinutes
            "$($i.ExtendedProperty('System.Recycle.DeletedFrom'))|$($i.ExtendedProperty('System.Size'))|$([Math]::Abs($age) -lt 5)"
            $i.InvokeVerb('undelete')
        }
        "$(@($all | ? { $_.Path -like '*PHGONE*' }).Count) of no item"
        $till = (Get-Date).AddSeconds(8)
        while (($ours | ? { Test-Path -LiteralPath $_ }) -and (Get-Date) -lt $till) { Start-Sleep -Milliseconds 50 }"#;
    let at = format!("{}|{}", went[0].0.display(), went[1].0.display());
    let done = Command::new("powershell").args(["-NoProfile", "-Command", script]).env("AT", at).output().unwrap();
    assert!(done.status.success(), "{done:?}");
    let listed = String::from_utf8_lossy(&done.stdout);
    let from = dir.path().display();
    let expected = [format!("{from}|5000|True"), format!("{from}|70000|True"), "0 of no item".to_owned()];
    assert_eq!(listed.lines().collect::<Vec<_>>(), expected, "from where, how large, and just now");
    assert_eq!([ino(&pack), ino(&file)], were, "back where they were");
    assert_eq!(std::fs::read(pack.join("a")).unwrap().len(), 5000);
}

/// What's under a path longer than 260 characters, and a folder with a read-only file in it.
#[test]
fn an_item_goes_whole_and_comes_back_however_long_its_paths_or_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let long = "a long folder name, sixty characters or so, one in the other.x";
    let deep = (0..6).fold(dir.path().join(long), |at, _| at.join(long));
    std::fs::create_dir_all(&deep).unwrap();
    let file = deep.join("a");
    std::fs::write(&file, b"a").unwrap();
    let mut read_only = std::fs::metadata(&file).unwrap().permissions();
    read_only.set_readonly(true);
    std::fs::set_permissions(&file, read_only).unwrap();
    for item in [&file, &dir.path().join(long)] {
        let went = take(item);
        assert!(!item.exists());
        put(&went.0, item).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"a");
    }
}

/// A file or a folder in use for a moment goes once it's let go of; one that stays in use is kept whole, as Windows says it,
/// and nothing of it is left in the bin.
#[test]
fn an_item_in_use_is_waited_for_and_then_kept_whole() {
    let dir = tempfile::tempdir().unwrap();
    let pack = dir.path().join("pack");
    std::fs::create_dir_all(pack.join("sub")).unwrap();
    let inside = pack.join("sub").join("a");
    std::fs::write(&inside, b"a").unwrap();
    let other = dir.path().join("other");
    std::fs::write(&other, b"other").unwrap();
    let other = take(&other);
    let bin = other.0.parent().unwrap();
    // A folder is refused for any file in it open, a file for one opened as most players open it.
    for (item, says) in [(&pack, ERROR_ACCESS_DENIED), (&inside, ERROR_SHARING_VIOLATION)] {
        let held = held(&inside);
        let began = Instant::now();
        assert_eq!(apart(|| trash(item)), Err(KeptWhy::Failed { detail: os_error(says) }));
        assert!((2..10).contains(&began.elapsed().as_secs()), "{:?}", began.elapsed());
        assert!(inside.exists());
        let mut left = std::fs::read_dir(bin).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("$I"));
        let ours: Vec<u8> = item.to_str().unwrap().encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(!left.any(|e| std::fs::read(e.path()).is_ok_and(|info| info.ends_with(&[&ours[..], &[0, 0]].concat()))));
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        let went = apart(|| take(item));
        letting_go.join().unwrap();
        assert!(!item.exists());
        put(&went.0, item).unwrap();
    }
}

/// `file` open as most players open it: no other program may rename it.
fn held(file: &Path) -> File {
    OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE).open(file).unwrap()
}

/// The items of one Delete share one wait, however many are in use; a rename that a copy follows has none.
#[test]
fn many_items_in_use_are_waited_for_as_long_as_one() {
    let dir = tempfile::tempdir().unwrap();
    let files: Vec<PathBuf> = (0..20).map(|n| dir.path().join(n.to_string())).collect();
    files.iter().for_each(|file| std::fs::write(file, b"a").unwrap());
    let _held: Vec<File> = files.iter().map(|file| held(file)).collect();
    let began = Instant::now();
    assert!(rename_at_once(&files[0], &dir.path().join("b")).is_err());
    assert!(began.elapsed() < Duration::from_secs(1), "{:?}", began.elapsed());
    assert!(apart(|| files.iter().all(|file| trash(file).is_err())));
    assert!((2..8).contains(&began.elapsed().as_secs()), "{:?}", began.elapsed());
}
/// A folder this user may not rename is told at once, as that.
#[test]
fn a_folder_that_may_not_be_renamed_isnt_waited_for() {
    let dir = tempfile::tempdir().unwrap();
    let (from, to) = (dir.path().join("from"), dir.path().join("to"));
    std::fs::create_dir_all(from.join("pack")).unwrap();
    std::fs::create_dir(&to).unwrap();
    set_mode(&to, 0o500).unwrap();
    let began = Instant::now();
    let refused = rename_excl(&from.join("pack"), &to.join("pack")).unwrap_err();
    set_mode(&to, 0o700).unwrap();
    assert_eq!(refused.raw_os_error(), Some(ERROR_ACCESS_DENIED as i32));
    assert!(began.elapsed() < Duration::from_secs(1));
}

/// A share has no bin, even one of this computer's own: the file stays.
#[test]
fn a_network_drive_has_no_bin() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    std::fs::write(&a, b"a").unwrap();
    let shared = PathBuf::from(shared(&a));
    assert!(shared.exists(), "the share of the drive, for administrators: {}", shared.display());
    assert_eq!(trash(&shared), Err(KeptWhy::NoTrash));
    assert!(a.exists());
}

/// How much a bin may hold: what's set for it, else Windows' own figure, which the runner's drive has; no more than the
/// policy's share; unknown if there's nothing to tell it by.
#[test]
fn a_bins_limit_is_the_smallest_known() {
    const GB: u64 = 1 << 30;
    assert_eq!(limit(None, None, Some(30 * GB)), Some(3 * GB));
    assert_eq!(limit(None, None, Some(140 * GB)), Some(9 * GB));
    assert_eq!(limit(Some(2), None, Some(140 * GB)), Some(2 << 20));
    assert_eq!(limit(Some(2), None, None), Some(2 << 20));
    assert_eq!(limit(None, Some(1), Some(100 * GB)), Some(GB));
    assert_eq!(limit(Some(2), Some(1), Some(100 * GB)), Some(2 << 20));
    assert_eq!((limit(None, None, None), limit(Some(2), Some(1), None)), (None, None));

    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    std::fs::write(&a, b"a").unwrap();
    let went = take(&a);
    let drive = went.0.ancestors().nth(3).unwrap();
    let windows = u64::from(setting(HKEY_CURRENT_USER, &volume(drive).unwrap(), "MaxCapacity").expect("set as the bin was asked about"));
    let ours = limit(None, None, space(drive).map(|space| space.whole)).unwrap() >> 20;
    assert!(windows.abs_diff(ours) <= 1, "Windows: {windows} MB, by its rule: {ours} MB");
}

/// On CI's own NTFS drive, new: Windows makes its bin. What's in it doesn't count. Kept is an item larger than the bin may
/// hold, which the shell erases; a Delete of several that are larger together, all of them; one larger than Windows' own
/// limit where none is set; and any while it's off.
#[test]
fn only_what_is_larger_than_the_bin_may_hold_is_kept() {
    let _alone = alone();
    let Some(drive) = drives().into_iter().find(|root| is_ntfs(root)) else { return };
    let dir = tempfile::tempdir_in(&drive).unwrap();
    let file = |name: &str, mb: u64| {
        let file = dir.path().join(name);
        File::create(&file).unwrap().set_len(mb << 20).unwrap();
        file
    };
    let back = |item: InBin, to: &Path| {
        put(&item.0, to).unwrap();
        untrashed(&item.0);
    };
    let [a, b, c, d] = ["a", "b", "c", "d"].map(|name| file(name, 2));
    let large = file("large", 40);
    back(take(&a), &a);

    let key = volume(&drive).unwrap();
    let reg = |args: &[&str]| {
        let done = Command::new("reg").arg(args[0]).arg(format!(r"HKCU\{key}")).args(&args[1..]).arg("/f").output().unwrap();
        assert!(done.status.success(), "{done:?}");
    };
    let set = |name: &str, to: u32| reg(&["add", "/v", name, "/t", "REG_DWORD", "/d", &to.to_string()]);
    let was = setting(HKEY_CURRENT_USER, &key, "MaxCapacity").expect("set as the bin was asked about");
    let over = "That's more than the drive's Recycle Bin holds. You can raise its limit in Windows";
    let kept = |file: &Path| {
        assert_eq!(trash(file), Err(KeptWhy::Failed { detail: over.into() }));
        assert!(file.exists());
    };
    set("MaxCapacity", 1);
    kept(&a);
    set("MaxCapacity", 5);
    // With 4 of its 5 MB in it, a third goes all the same.
    let in_bin = [take(&a), take(&b), take(&c)];
    for (item, to) in in_bin.into_iter().zip([&a, &b, &c]) {
        back(item, to);
    }
    // Three that would each go, and don't together.
    let all = [a.clone(), b.clone(), c.clone()];
    assert_eq!(room(&all), Err(over.into()));
    assert_eq!(room(&all[..2]), Ok(()));
    assert_eq!(room(&[a.clone(), b.clone(), dir.path().join("gone")]), Ok(()), "what isn't there counts as nothing");
    reg(&["delete", "/v", "MaxCapacity"]);
    kept(&large);
    back(take(&d), &d);
    set("MaxCapacity", was);
    set("NukeOnDelete", 1);
    let (off, all_off) = (trash(&b), room(&all));
    set("NukeOnDelete", 0);
    assert_eq!((off, all_off), (Err(KeptWhy::NoTrash), Ok(())), "where there's no bin, each item says so");
    assert!(b.exists());
}
/// On every kind of drive CI has: the file is where it was, or in the bin where it's said to be; on NTFS, there, reached by
/// a junction from another drive too.
#[test]
fn on_no_kind_of_drive_is_an_item_lost() {
    let _alone = alone();
    let links = tempfile::tempdir().unwrap();
    for drive in drives() {
        let mut folders = vec![drive.clone()];
        if is_ntfs(&drive) {
            let link = links.path().join("junction");
            let made = Command::new("cmd").args(["/C", "mklink", "/J"]).args([&link, &drive]).output().unwrap();
            assert!(made.status.success(), "{made:?}");
            folders.push(link);
        }
        for folder in folders {
            let file = folder.join("kept.bin");
            std::fs::write(&file, b"kept").unwrap();
            match trash(&file) {
                Ok(to) => {
                    let went = InBin(to.unwrap());
                    assert!(went.0.starts_with(&drive), "{}", went.0.display());
                    assert_eq!(std::fs::read(&went.0).unwrap(), b"kept");
                }
                Err(why) => {
                    assert_eq!((why, std::fs::read(&file).unwrap()), (KeptWhy::NoTrash, b"kept".to_vec()), "{}", drive.display());
                    assert!(!is_ntfs(&drive));
                }
            }
        }
    }
}
