//! Names a drive can't hold (#1157): the torrent downloads, under the nearest it can.

use std::path::PathBuf;

#[cfg(target_os = "macos")]
use super::moving::moved;
use super::*;

/// What file `n` of a torrent here holds.
fn bytes(n: usize) -> Vec<u8> {
    (0..2 * PIECE).map(|at| (at * 7 + n * 31) as u8).collect()
}

/// A .torrent named `pack` of files at `paths`, each of [`bytes`].
fn pack(paths: &[&str]) -> AddSource {
    pack_with(paths, None)
}

/// [`pack`], with a last file of `big` bytes no one has, if given.
fn pack_with(paths: &[&str], big: Option<(&str, u64)>) -> AddSource {
    let mut files = String::new();
    let mut pieces = Vec::new();
    for (n, path) in paths.iter().enumerate() {
        let parts: String = path.split('/').map(|p| format!("{}:{p}", p.len())).collect();
        files += &format!("d6:lengthi{}e4:pathl{parts}ee", 2 * PIECE);
        for piece in bytes(n).chunks(PIECE) {
            use sha1w::ISha1;
            let mut sha = sha1w::Sha1::new();
            sha.update(piece);
            pieces.extend(sha.finish());
        }
    }
    if let Some((name, len)) = big {
        files += &format!("d6:lengthi{len}e4:pathl{}:{name}ee", name.len());
        pieces.extend(std::iter::repeat_n(7, 20 * len.div_ceil(PIECE as u64) as usize));
    }
    let mut file = format!("d4:infod5:filesl{files}e4:name4:pack12:piece lengthi{PIECE}e6:pieces{}:", pieces.len()).into_bytes();
    file.extend(pieces);
    file.extend(b"ee");
    AddSource::TorrentFile(file)
}

async fn paths(engine: &Engine, id: u64) -> Vec<String> {
    engine.details(id).await.unwrap().files.iter().map(|f| slashed(&f.path)).collect()
}

fn told(engine: &Engine) -> Vec<proto::SavedAs> {
    engine.snapshot.borrow().snapshot.saved_as.clone()
}

/// A name too long for any drive here, and the one its file gets.
fn long() -> (String, String) {
    (format!("{}.txt", "long ".repeat(60)), format!("{}l.txt", "long ".repeat(50)))
}

/// A `.` that starts a path names no folder: `./dot` and `dot` are one file on disk, so the second is numbered, and each
/// is found in its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_path_starting_with_a_dot_and_the_same_without_it_are_two_files() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    std::fs::write(downloads.join("pack/dot"), bytes(0)).unwrap();
    std::fs::write(downloads.join("pack/dot (2)"), bytes(1)).unwrap();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, pack(&["./dot", "dot"]), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(paths(&engine, id).await, ["dot", "dot (2)"]);
}
/// The files are at names the drive has room for as they're added, and after a restart; added over a copy saved so
/// before, they're found. It's told once, with both names.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_too_long_for_the_drive_is_cut_and_the_torrent_downloads() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let (name, cut) = long();
    let files = ["a.txt", &format!("sub/{name}"), &name];
    let want = ["a.txt".to_owned(), format!("sub/{cut}"), cut.clone()];
    std::fs::create_dir_all(downloads.join("pack/sub")).unwrap();
    for (n, path) in want.iter().enumerate() {
        std::fs::write(downloads.join("pack").join(path), bytes(n)).unwrap();
    }
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, pack(&files), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(paths(&engine, id).await, want);
    let saved = [(files[1], &want[1]), (files[2], &want[2])].map(|(a, b)| (PathBuf::from(a), PathBuf::from(b)));
    assert_eq!(told(&engine), [proto::SavedAs { torrent: "pack".into(), files: saved.to_vec(), too_big: Vec::new() }]);
    engine.stop().await;

    let engine = super::engine(dir.path()).await;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(paths(&engine, id).await, want);
    assert!(told(&engine).is_empty());
    engine.stop().await;
}

/// Added while its drive doesn't answer, the drive can't be asked: it is as the torrent is added to librqbit
/// again, by a Check.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_added_while_its_drive_didnt_answer_gets_names_it_takes_later() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let (name, cut) = long();
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    let engine = engine(dir.path()).await;
    let patience = super::super::drives::Patience { wait: Duration::from_millis(100), unavailable_after: Duration::from_secs(60) };
    let (source, destination) = (super::super::fetched(pack(&["a.txt", &name])).await.unwrap(), parsed(&downloads));
    let silence = super::super::drives::silence(&downloads, patience);
    let id = engine.add(source, true, destination).await.unwrap().id;
    until(&engine, id, |s| *s == Status::Paused).await;
    // Windows' own rules hold on any drive, so there it has its name at once.
    let meanwhile = if cfg!(windows) { cut.clone() } else { name };
    assert_eq!(paths(&engine, id).await, ["a.txt".to_owned(), meanwhile]);
    drop(silence);
    // The drive's thread returns from the question it was stuck on a moment after the silence ends, on a
    // loaded machine a long one; until then a Check's question to it is found silent, not answered.
    let mut answered = false;
    for _ in 0..4000 {
        if super::super::drives::ask(&downloads, || ()).is_ok() {
            answered = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(answered, "the drive answers again within 20 s");
    std::fs::write(downloads.join("pack/a.txt"), bytes(0)).unwrap();
    std::fs::write(downloads.join("pack").join(&cut), bytes(1)).unwrap();
    engine.command(id, TorrentCommand::Check).await.unwrap();
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(paths(&engine, id).await, ["a.txt".to_owned(), cut]);
    assert_eq!(told(&engine).len(), 1);
    engine.stop().await;
}

/// Two names a drive takes for one are downloaded, the second under another; two it takes for two are left as they
/// are. Which are one is the drive's and the system's: a name's case where the drive folds it (a Mac's usually does,
/// Linux's usually doesn't), a name's Unicode form where the system composes it (a Mac does, Linux keeps it as it is).
#[tokio::test(flavor = "multi_thread")]
async fn names_a_drive_takes_for_one_are_told_apart_and_names_it_takes_for_two_are_left() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let folds = !tells_cases(&downloads);
    let composes = cfg!(target_os = "macos");
    let files = ["README.txt", "Readme.txt", "S/é", "s/e\u{301}"];
    let fitted = [
        files[0].to_owned(),
        if folds { "Readme (2).txt".to_owned() } else { files[1].to_owned() },
        files[2].to_owned(),
        if folds && composes { "s/e\u{301} (2)".to_owned() } else { files[3].to_owned() },
    ];
    for (n, path) in fitted.iter().enumerate() {
        let at = downloads.join("pack").join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, bytes(n)).unwrap();
    }
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, pack(&files), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(paths(&engine, id).await, fitted, "folding cases: {folds}, composing forms: {composes}");
    assert_eq!(told(&engine).len(), usize::from(fitted.iter().zip(files).any(|(f, o)| f != o)), "told only of names given others");
    engine.stop().await;
}

/// Two names that a Mac's drives take for one: each file is downloaded, the second under another. A Move to a
/// drive that can't hold the names it has gives it others, which it keeps when it moves back.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn two_names_that_are_one_on_the_drive_are_told_apart_as_added_and_as_moved() {
    let dir = temp();
    let Some(disk) = super::SmallDisk::of(dir.path(), "64m", "Case-sensitive APFS") else { return };
    let files = ["README.txt", "Readme.txt", "S/é", "s/e\u{301}"];
    let fitted = ["README.txt", "Readme (2).txt", "S/é", "s/e\u{301} (2)"];
    for (folder, want) in
        [(dir.path().join("downloads"), fitted), (disk.mount.join("on"), ["README.txt", "Readme.txt", "S/é", "s/e\u{301}"])]
    {
        for (n, path) in want.iter().enumerate() {
            let at = folder.join("pack").join(path);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, bytes(n)).unwrap();
        }
    }
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), pack(&files), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(paths(&engine, id).await, fitted);
    engine.command(id, TorrentCommand::Delete).await.unwrap();

    let id = add(&engine, &disk.mount.join("on"), pack(&files), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(paths(&engine, id).await, files);
    for to in [dir.path().join("elsewhere"), disk.mount.join("again")] {
        std::fs::create_dir_all(&to).unwrap();
        let to_there = TorrentCommand::Move { to: AbsolutePath::new(&to).unwrap(), clash: None, name: None };
        engine.command(id, to_there).await.unwrap();
        moved(&engine, id).await;
        wait_for(&engine, id, Status::Seeding).await;
        assert_eq!(paths(&engine, id).await, fitted);
        let on_disk = |path: &&str| std::fs::read(to.join("pack").join(path)).unwrap();
        assert!(fitted.iter().enumerate().all(|(n, path)| on_disk(path) == bytes(n)), "every file, whole");
    }
    assert_eq!(told(&engine).len(), 2, "as it was added, and as it moved");
    engine.stop().await;
}

/// A file larger than its drive holds (FAT32's 4 GiB): the rest downloads, and it shows why it isn't, as the notice
/// says; set Off, it doesn't any more. A Move of a torrent with one into such a drive is refused before anything is
/// copied.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn a_file_too_big_for_the_drive_isnt_downloaded_and_the_rest_is() {
    let dir = temp();
    let Some(disk) = super::SmallDisk::of(dir.path(), "64m", "MS-DOS FAT32") else { return };
    let on = disk.mount.join("on");
    std::fs::create_dir_all(on.join("pack")).unwrap();
    std::fs::write(on.join("pack/a.txt"), bytes(0)).unwrap();
    let big = 5 << 30;
    let engine = engine(dir.path()).await;
    let id = add(&engine, &on, pack_with(&["a.txt"], Some(("big.mkv", big))), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let files = engine.details(id).await.unwrap().files;
    assert_eq!(files[1].too_big, Some(u64::from(u32::MAX)), "{files:?}");
    assert_eq!(files[0].too_big, None);
    assert_eq!(told(&engine), [proto::SavedAs { torrent: "pack".into(), files: Vec::new(), too_big: vec!["big.mkv".into()] }]);
    assert!(!on.join("pack/big.mkv").exists(), "nothing made of it");
    engine.command(id, TorrentCommand::SetPriority { files: vec![1], priority: proto::Priority::Off }).await.unwrap();
    assert_eq!(engine.details(id).await.unwrap().files[1].too_big, None, "Off, it's nothing to download");
    engine.command(id, TorrentCommand::Remove).await.unwrap();
    std::fs::remove_dir_all(on.join("pack")).unwrap();

    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(elsewhere.join("pack")).unwrap();
    std::fs::write(elsewhere.join("pack/a.txt"), bytes(0)).unwrap();
    let id = add(&engine, &elsewhere, pack_with(&["a.txt"], Some(("big.mkv", big))), true).await.unwrap().id;
    until(&engine, id, |s| *s == Status::Paused).await;
    let refused = engine.command(id, TorrentCommand::Move { to: AbsolutePath::new(&on).unwrap(), clash: None, name: None }).await;
    let why = proto::NotMoved::TooBig { path: AbsolutePath::new(on.join("pack/big.mkv")).unwrap(), largest: u64::from(u32::MAX) };
    assert!(
        matches!(&refused, Err(Failure::Refused(proto::Refusal::Torrent { why: TorrentRefusal::NotMoved { why: w, .. }, .. })) if *w == why),
        "{refused:?}"
    );
    assert!(!on.join("pack").exists(), "nothing copied");
    engine.stop().await;
}

/// #1924: names Windows forbids, as a .torrent has them: each file is one, in its folder, by its letters, and it's told.
/// The torrent's own name too, a file's and a folder's.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn a_name_windows_forbids_keeps_its_letters_and_its_folder() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let files = ["CON.txt", "sub/aux", "a:b.txt", "sub/c:d.txt", "a_b.txt"];
    let want = ["CON_.txt", "sub/aux_", "a_b (2).txt", "sub/c_d.txt", "a_b.txt"];
    std::fs::create_dir_all(downloads.join("pack/sub")).unwrap();
    for (n, path) in want.iter().enumerate() {
        std::fs::write(downloads.join("pack").join(path), bytes(n)).unwrap();
    }
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, pack(&files), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(paths(&engine, id).await, want);
    let saved: Vec<_> = files.iter().zip(want).take(4).map(|(a, b)| (PathBuf::from(a), PathBuf::from(b))).collect();
    assert_eq!(told(&engine), [proto::SavedAs { torrent: "pack".into(), files: saved, too_big: Vec::new() }]);

    let odd = |path, name| super::super::odd::torrent(Some(name), &[(path, 2 * PIECE, false)]);
    let folder = AddSource::TorrentFile(odd("a.mkv", "M: films"));
    std::fs::create_dir_all(downloads.join("M_ films")).unwrap();
    std::fs::write(downloads.join("M_ films/a.mkv"), super::super::odd::bytes(0)).unwrap();
    let id = add(&engine, &downloads, folder, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(engine.details(id).await.unwrap().location, downloads.join("M_ films"));

    let hashes = match pack(&["a"]) {
        AddSource::TorrentFile(of) => of[of.len() - 42..].to_vec(),
        other => panic!("{other:?}"),
    };
    let mut one = format!("d4:infod6:lengthi{}e4:name11:M: film.mkv12:piece lengthi{PIECE}e6:pieces40:", 2 * PIECE).into_bytes();
    one.extend(hashes);
    std::fs::write(downloads.join("M_ film.mkv"), bytes(0)).unwrap();
    let id = add(&engine, &downloads, AddSource::TorrentFile(one), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(engine.details(id).await.unwrap().location, downloads.join("M_ film.mkv"));
    let own: Vec<_> = told(&engine).into_iter().flat_map(|t| t.files).skip(4).collect();
    assert_eq!(own, [("M: films", "M_ films"), ("M: film.mkv", "M_ film.mkv")].map(|(a, b)| (PathBuf::from(a), PathBuf::from(b))));
    engine.stop().await;
}
