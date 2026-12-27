//! #374: a check writes nothing. Each add opens the files closed; only a start opens them for
//! writing, and only those still the ones the check read, the torrent's own to write.

use std::os::unix::fs::MetadataExt;

use super::*;

const PIECE: usize = 16384;

pub(super) fn bytes(len: usize, by: u8) -> Vec<u8> {
    (0..len).map(|n| (n % 241) as u8 ^ by).collect()
}

/// What's at `path`: its inode, length, bytes and modification time; `None`: nothing.
pub(super) fn as_it_is(path: &Path) -> Option<(u64, u64, Vec<u8>, i64, i64)> {
    let m = std::fs::symlink_metadata(path).ok()?;
    Some((m.ino(), m.len(), std::fs::read(path).ok()?, m.mtime(), m.mtime_nsec()))
}

/// A seeded pack of `a.bin` and `b.bin`, three pieces each.
pub(super) async fn pack(dir: &Path) -> (Arc<librqbit::Session>, AddSource, Vec<u8>, Vec<u8>) {
    let seeded = dir.join("seed/pack");
    std::fs::create_dir_all(&seeded).unwrap();
    let (a, b) = (bytes(3 * PIECE, 3), bytes(3 * PIECE, 5));
    std::fs::write(seeded.join("a.bin"), &a).unwrap();
    std::fs::write(seeded.join("b.bin"), &b).unwrap();
    let (seeder, torrent, _, _) = seed(dir, &seeded, PIECE as u32).await;
    (seeder, AddSource::TorrentFile(torrent), a, b)
}

/// Added stopped, then checked: a short file isn't grown and one not there isn't made, with its
/// folder; nothing is touched. Both come once it starts.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_of_a_stopped_torrent_changes_nothing_on_disk() {
    let dir = temp();
    let (_seeder, source, a, b) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    std::fs::write(downloads.join("pack/a.bin"), &a[..PIECE]).unwrap();
    let before = as_it_is(&downloads.join("pack/a.bin"));
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, source, true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    for step in ["added", "checked"] {
        assert_eq!(as_it_is(&downloads.join("pack/a.bin")), before, "{step}: the short one as it was");
        assert!(!downloads.join("pack/b.bin").exists(), "{step}: nothing made");
        assert_eq!(engine.details(id).await.unwrap().files.iter().filter_map(|f| f.progress_bytes).sum::<u64>(), PIECE as u64);
        engine.command(id, TorrentCommand::Check).await.unwrap();
        until(&engine, id, |s| *s == Status::Paused).await;
    }
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    assert!(std::fs::read(downloads.join("pack/a.bin")).unwrap() == a);
    assert!(std::fs::read(downloads.join("pack/b.bin")).unwrap() == b);
    engine.stop().await;
}

/// #1157: files Phantom may read but not write are checked and seeded, after a restart too, and
/// nothing on disk changes; with one not whole, it's an Error that says why.
#[tokio::test(flavor = "multi_thread")]
async fn files_that_may_only_be_read_are_checked_and_seeded() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp();
    let (_seeder, source, a, b) = pack(dir.path()).await;
    let pack = dir.path().join("downloads/pack");
    std::fs::create_dir_all(&pack).unwrap();
    let mode = |mode: u32| {
        for path in [file(dir.path(), "a.bin"), file(dir.path(), "b.bin"), pack.clone()] {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        }
    };
    std::fs::write(pack.join("a.bin"), &a).unwrap();
    std::fs::write(pack.join("b.bin"), &b).unwrap();
    mode(0o555);
    let was = || ["a.bin", "b.bin"].map(|name| as_it_is(&file(dir.path(), name)));
    let before = was();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    until(&engine, id, |s| matches!(s, Status::Seeding | Status::Error { .. })).await;
    assert_eq!(find(&engine, id).await.status, Status::Seeding);
    engine.stop().await;
    let engine = self::engine(dir.path()).await;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(was(), before, "as they were");

    engine.command(id, TorrentCommand::Pause).await.unwrap();
    mode(0o755);
    std::fs::write(pack.join("b.bin"), &b[..PIECE]).unwrap();
    mode(0o555);
    let before = was();
    engine.command(id, TorrentCommand::Check).await.unwrap();
    until(&engine, id, |s| *s == Status::Paused).await;
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    until(&engine, id, |s| matches!(s, Status::Error { .. })).await;
    assert!(format!("{:?}", find(&engine, id).await.status).contains("ermission denied"));
    assert_eq!(was(), before, "as they were");
    mode(0o755);
    engine.stop().await;
}

/// #1157: a read-only drive's torrent is checked and seeded.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_on_a_read_only_drive_is_checked_and_seeded() {
    let dir = temp();
    let Some(disk) = super::SmallDisk::new(dir.path()) else { return };
    let source = complete_torrent(&disk.mount).await;
    let Some(disk) = disk.read_only() else { return };
    assert!(std::fs::write(disk.mount.join("x"), "").is_err(), "read-only");
    let engine = engine(dir.path()).await;
    let id = add(&engine, &disk.mount.join("downloads"), source, false).await.unwrap().id;
    until(&engine, id, |s| matches!(s, Status::Seeding | Status::Error { .. })).await;
    assert_eq!(find(&engine, id).await.status, Status::Seeding);
    engine.stop().await;
}

/// A file longer than the torrent's (#903) and one with another name too (a hard link) that isn't
/// whole (#374, the hard-link rule) don't match: Files don't match, after Check and Resume too, and
/// neither is written. One whole with another name seeds.
#[tokio::test(flavor = "multi_thread")]
async fn a_longer_file_and_an_incomplete_hard_link_stop_the_torrent_and_are_never_written() {
    let dir = temp();
    let (_seeder, source, a, b) = pack(dir.path()).await;
    let downloads = dir.path().join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    let (theirs, mine) = (dir.path().join("theirs.bin"), dir.path().join("mine.bin"));
    std::fs::write(&theirs, [a.as_slice(), &[7; 10]].concat()).unwrap();
    std::fs::write(&mine, vec![9; b.len()]).unwrap();
    std::fs::hard_link(&theirs, downloads.join("pack/a.bin")).unwrap();
    std::fs::hard_link(&mine, downloads.join("pack/b.bin")).unwrap();
    let was = (as_it_is(&theirs), as_it_is(&mine));
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, source.clone(), false).await.unwrap().id;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    let marks = |files: Vec<proto::File>| {
        let mut marks: Vec<_> = files.iter().map(|f| (f.path.clone(), f.missing, f.mismatched)).collect();
        marks.sort();
        marks
    };
    let want = vec![("a.bin".into(), false, true), ("b.bin".into(), false, true)];
    // As a look finds them.
    settled(&engine).await;
    assert_eq!(marks(engine.details(id).await.unwrap().files), want, "longer, and linked: there, not its own");
    for command in [TorrentCommand::Check, TorrentCommand::Resume] {
        let sent = engine.command(id, command.clone()).await;
        match command {
            TorrentCommand::Resume => {
                assert!(matches!(super::deny::refusal_of(sent.unwrap_err()), TorrentRefusal::AsksFirst { .. }), "it asks first")
            }
            _ => sent.unwrap(),
        }
        size_checks(&engine, 4).await;
        wait_for(&engine, id, Status::FilesDontMatch).await;
        assert_eq!((as_it_is(&theirs), as_it_is(&mine)), was, "{command:?}: neither written");
    }
    engine.command(id, TorrentCommand::Remove).await.unwrap();

    // Whole, with another name: only read, it seeds.
    std::fs::remove_file(downloads.join("pack/a.bin")).unwrap();
    std::fs::remove_file(downloads.join("pack/b.bin")).unwrap();
    std::fs::write(&theirs, &a).unwrap();
    std::fs::write(&mine, &b).unwrap();
    std::fs::hard_link(&theirs, downloads.join("pack/a.bin")).unwrap();
    std::fs::hard_link(&mine, downloads.join("pack/b.bin")).unwrap();
    let id = add(&engine, &downloads, source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    assert!(std::fs::read(&theirs).unwrap() == a && std::fs::read(&mine).unwrap() == b);
    engine.stop().await;
}

/// A person's file at the path of a file set Off: the piece it shares with a file the torrent gets
/// isn't written into it, but kept aside or in its stub in Phantom's folder (rule 6), and the other file
/// completes.
#[tokio::test(flavor = "multi_thread")]
async fn a_shared_piece_isnt_written_into_a_persons_file_at_an_off_files_path() {
    let dir = temp();
    // 24576 and 40960 bytes: piece 1 is a.bin's end and b.bin's start.
    let seeded = dir.path().join("seed/pack");
    std::fs::create_dir_all(&seeded).unwrap();
    let (a, b) = (bytes(24576, 3), bytes(40960, 5));
    std::fs::write(seeded.join("a.bin"), &a).unwrap();
    std::fs::write(seeded.join("b.bin"), &b).unwrap();
    let (_seeder, torrent, hash, _) = seed(dir.path(), &seeded, PIECE as u32).await;
    let downloads = dir.path().join("downloads");
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, AddSource::TorrentFile(torrent), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    let off = index_of(&engine, id, "b.bin").await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![off], priority: Priority::Off }).await.unwrap();
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    std::fs::write(downloads.join("pack/b.bin"), vec![9; b.len()]).unwrap();
    let was = as_it_is(&downloads.join("pack/b.bin"));
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    assert!(std::fs::read(downloads.join("pack/a.bin")).unwrap() == a, "complete");
    assert_eq!(as_it_is(&downloads.join("pack/b.bin")), was, "the person's file as it was");
    let aside = super::super::parts::dir(&dir.path().join("data")).join(&hash).join(off.to_string());
    let stub = engine.inspect(move |a| a.torrents[&id].record.stub_path(off)).await;
    assert!(aside.is_file() || stub.is_some_and(|s| s.is_file()), "kept aside, or in its stub");
    // #621: set Normal, it's checked, and what was kept aside over it isn't counted as its own.
    engine.command(id, TorrentCommand::SetPriority { files: vec![off], priority: Priority::Normal }).await.unwrap();
    wait_for(&engine, id, Status::FilesDontMatch).await;
    assert_eq!(as_it_is(&downloads.join("pack/b.bin")), was, "the person's file as it was, set Normal");
    engine.stop().await;
}

/// The bar is the pieces that were had, not their bytes (#374, option A). `b.bin`, set Off with the
/// person's file at its path, had only the piece it shares with `a.bin`, kept aside. The person puts
/// another file there, holding the torrent's bytes but for 8 KiB of their own at each end: three
/// times the torrent's bytes that were had, but not the shared piece, whichever end of `b.bin` it is
/// at (the torrent lists the files in the order the folder is read, which differs on Linux). Set
/// Normal, it isn't taken for the torrent's, so what was kept aside isn't written over it, whether
/// the file is a hard link or not.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_missing_a_piece_that_was_had_isnt_the_torrents_however_much_more_it_holds() {
    // 24576 and 40960 bytes: in either order one piece is a.bin's and b.bin's, and b.bin's other
    // pieces are its alone.
    let (a, b) = (bytes(24576, 3), bytes(40960, 5));
    side_by_side(2, [false, true], |linked| {
        let (a, b) = (a.clone(), b.clone());
        async move {
            let dir = temp();
            let seeded = dir.path().join("seed/pack");
            std::fs::create_dir_all(&seeded).unwrap();
            std::fs::write(seeded.join("a.bin"), &a).unwrap();
            std::fs::write(seeded.join("b.bin"), &b).unwrap();
            let (_seeder, torrent, hash, _) = seed(dir.path(), &seeded, PIECE as u32).await;
            let downloads = dir.path().join("downloads");
            let engine = engine(dir.path()).await;
            let id = add(&engine, &downloads, AddSource::TorrentFile(torrent), true).await.unwrap().id;
            wait_for(&engine, id, Status::Paused).await;
            let off = index_of(&engine, id, "b.bin").await;
            engine.command(id, TorrentCommand::SetPriority { files: vec![off], priority: Priority::Off }).await.unwrap();
            let path = downloads.join("pack/b.bin");
            std::fs::create_dir_all(downloads.join("pack")).unwrap();
            std::fs::write(&path, vec![9; b.len()]).unwrap();
            engine.command(id, TorrentCommand::Resume).await.unwrap();
            wait_for(&engine, id, Status::Seeding).await;
            assert!(std::fs::read(downloads.join("pack/a.bin")).unwrap() == a, "linked {linked}: a.bin complete");
            let kept = super::super::parts::dir(&dir.path().join("data")).join(&hash).join(off.to_string());
            let stub = engine.inspect(move |a| a.torrents[&id].record.stub_path(off)).await;
            assert!(kept.is_file() || stub.is_some_and(|s| s.is_file()), "linked {linked}: the shared piece kept aside, or in its stub");

            // The person's other file, put in its place.
            let own = bytes(8192, 9);
            let theirs = [&own, &b[8192..b.len() - 8192], &own].concat();
            std::fs::remove_file(&path).unwrap();
            if linked {
                let elsewhere = dir.path().join("theirs.bin");
                std::fs::write(&elsewhere, &theirs).unwrap();
                std::fs::hard_link(&elsewhere, &path).unwrap();
            } else {
                std::fs::write(&path, &theirs).unwrap();
            }
            let was = as_it_is(&path);
            engine.command(id, TorrentCommand::SetPriority { files: vec![off], priority: Priority::Normal }).await.unwrap();
            wait_for(&engine, id, Status::FilesDontMatch).await;
            assert_eq!(as_it_is(&path), was, "linked {linked}: the person's file as it was");
            engine.stop().await;
        }
    })
    .await;
}
