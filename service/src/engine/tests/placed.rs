//! #358: a torrent's files placed away from their info's paths, inside its own folder, by the
//! record's map (`Record::layout`). Set by hand here, as no command places one yet: librqbit reads and
//! writes each at its place, it's listed there, a size check looks there, and a Move, a Delete and its
//! undo carry it along, placed.

use std::collections::BTreeMap;

use proto::FilePath;

use super::moving::{PER_FILE, move_to, moved};
use super::*;

/// The complete pack, seeding, with its b.bin moved by hand to `Season 1/b.bin` and the record's map
/// saying so, as Move to Folder… will leave it; then restarted, so librqbit has it from the record.
async fn placed(dir: &Path) -> (Engine, u64) {
    let downloads = dir.join("downloads");
    let (id, b) = {
        let engine = engine(dir).await;
        let id = add(&engine, &downloads, complete_torrent(dir).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let b = index_of(&engine, id, "b.bin").await;
        engine.stop().await;
        (id, b)
    };
    let pack = downloads.join("pack");
    std::fs::create_dir(pack.join("Season 1")).unwrap();
    std::fs::rename(pack.join("b.bin"), pack.join("Season 1/b.bin")).unwrap();
    set_layout(dir, id, [(b, "Season 1/b.bin")].into()).await;
    let engine = engine(dir).await;
    sampled(&engine, id).await;
    (engine, id)
}

/// Sets torrent `id`'s map in the record in `dir`'s data, with no engine running there.
async fn set_layout(dir: &Path, id: u64, layout: BTreeMap<usize, &str>) {
    let layout: BTreeMap<usize, FilePath> = layout.into_iter().map(|(i, p)| (i, FilePath::new(p).unwrap())).collect();
    let engine = engine(dir).await;
    engine
        .inspect(move |a| {
            a.torrents.get_mut(&id).unwrap().record.layout = layout;
            a.save();
            a.publish();
        })
        .await;
    engine.stop().await;
}

/// Each file's path as listed, sorted.
async fn listed(engine: &Engine, id: u64) -> Vec<String> {
    let mut paths: Vec<String> = engine.details(id).await.unwrap().files.iter().map(|f| f.path.to_string_lossy().into_owned()).collect();
    paths.sort();
    paths
}

/// Added back from the record, librqbit reads the placed file at its place: the torrent seeds whole,
/// without a full check (its notes follow the file, as a rename keeps its identity), lists it there, and
/// makes nothing at its info's path.
#[tokio::test(flavor = "multi_thread")]
async fn a_placed_file_is_read_and_listed_at_its_place() {
    let dir = temp();
    let (engine, id) = placed(dir.path()).await;
    wait_for(&engine, id, Status::Seeding).await;
    let t = find(&engine, id).await;
    assert_eq!(t.content.unwrap().progress_bytes, Some((6 * PIECE) as u64), "whole");
    assert_eq!(listed(&engine, id).await, ["Season 1/b.bin", "a.bin", "c.bin"]);
    assert!(!dir.path().join("downloads/pack/b.bin").exists(), "nothing made at its info's path");
    engine.stop().await;
}

/// A placed file deleted by hand is missing at its place: the size check looks there.
#[tokio::test(flavor = "multi_thread")]
async fn a_placed_file_deleted_by_hand_is_missing_at_its_place() {
    let dir = temp();
    let (engine, id) = placed(dir.path()).await;
    wait_for(&engine, id, Status::Seeding).await;
    std::fs::remove_file(dir.path().join("downloads/pack/Season 1/b.bin")).unwrap();
    wait_for(&engine, id, Status::MissingFiles).await;
    let missing: Vec<_> = engine.details(id).await.unwrap().files.into_iter().filter(|f| f.missing).map(|f| f.path).collect();
    assert_eq!(missing, [PathBuf::from("Season 1/b.bin")]);
    engine.stop().await;
}

/// A Move of the torrent carries its placed file to its place in the new destination, with no full
/// check, and a Delete and its undo take it to the Trash and back there, placed.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_a_delete_and_its_undo_carry_a_placed_file_along() {
    let dir = temp();
    let (engine, id) = placed(dir.path()).await;
    wait_for(&engine, id, Status::Seeding).await;
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    engine.command(id, move_to(&elsewhere)).await.unwrap();
    moved(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;
    let placed = elsewhere.join("pack/Season 1/b.bin");
    assert!(placed.exists() && !elsewhere.join("pack/b.bin").exists(), "carried to its place");
    assert_eq!(listed(&engine, id).await, ["Season 1/b.bin", "a.bin", "c.bin"]);

    engine.command(id, TorrentCommand::Delete).await.unwrap();
    assert!(!placed.exists(), "to the Trash");
    engine.undo().await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    assert!(placed.exists(), "back at its place");
    assert_eq!(listed(&engine, id).await, ["Season 1/b.bin", "a.bin", "c.bin"]);
    engine.stop().await;
}

fn place(to: &[(usize, &str)]) -> TorrentCommand {
    TorrentCommand::PlaceFiles { to: to.iter().map(|(i, p)| (*i, FilePath::new(*p).unwrap())).collect(), clash: None }
}

/// The complete pack, seeding in the test's downloads, with b.bin's and c.bin's indices.
async fn seeding(engine: &Engine, dir: &Path) -> (u64, usize, usize) {
    seeding_from(engine, dir, complete_torrent(dir).await).await
}

/// [`seeding`], of the pack `source` makes.
async fn seeding_from(engine: &Engine, dir: &Path, source: AddSource) -> (u64, usize, usize) {
    let id = add(engine, &dir.join("downloads"), source, false).await.unwrap().id;
    wait_for(engine, id, Status::Seeding).await;
    (id, index_of(engine, id, "b.bin").await, index_of(engine, id, "c.bin").await)
}

/// #358: Move to Folder… and Rename… of files, as one Place: each renamed where it goes in the own folder
/// (a folder made for it), listed there with its info's path as its original, and seeding with what it
/// had, sampled, not checked in full; a restart keeps it so. One ⌘Z puts both back, the folder the
/// Place made goes (`rmdir`), and the files are where their info puts them, not placed.
#[tokio::test(flavor = "multi_thread")]
async fn a_place_moves_files_in_their_folder_keeps_what_they_had_and_undoes_back() {
    let dir = temp();
    let pack = dir.path().join("downloads/pack");
    let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (id, before) = {
        let engine = super::letgo::engine_counting(dir.path(), reads.clone()).await;
        let (id, b, c) = seeding_from(&engine, dir.path(), super::moving::many_pieces(dir.path()).await).await;
        let before = super::moving::bytes_in(&pack);
        reads.store(0, std::sync::atomic::Ordering::SeqCst);
        engine.command(id, place(&[(b, "Season 1/b.bin"), (c, "c2.bin")])).await.unwrap();
        moved(&engine, id).await;
        wait_for(&engine, id, Status::Seeding).await;
        let read = reads.load(std::sync::atomic::Ordering::SeqCst);
        assert!(read < 3 * PER_FILE / 2, "sampled, not checked in full: {read} reads");
        let files = engine.details(id).await.unwrap().files;
        assert_eq!(files[b].original, Some(PathBuf::from("b.bin")));
        assert!(files.iter().filter(|f| f.index != b && f.index != c).all(|f| f.original.is_none()), "a.bin isn't placed");
        assert_eq!(super::stack(&engine).await, [proto::UndoAction::PlaceFiles { count: 2 }]);
        engine.stop().await;
        (id, before)
    };
    let engine = engine(dir.path()).await;
    sampled(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(listed(&engine, id).await, ["Season 1/b.bin", "a.bin", "c2.bin"]);
    let placed = super::moving::bytes_in(&pack);
    assert_eq!(placed[Path::new("Season 1/b.bin")], before[Path::new("b.bin")]);
    assert_eq!(placed[Path::new("c2.bin")], before[Path::new("c.bin")]);
    assert_eq!(placed.len(), 3, "nothing left at the old paths");
    assert_eq!(find(&engine, id).await.content.unwrap().progress_bytes, Some((3 * PER_FILE * PIECE) as u64));

    engine.undo().await.unwrap();
    moved(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(super::moving::bytes_in(&pack), before, "back where they were");
    assert!(!pack.join("Season 1").exists(), "the folder it emptied goes");
    assert_eq!(listed(&engine, id).await, ["a.bin", "b.bin", "c.bin"]);
    assert!(engine.inspect(move |a| a.torrents[&id].record.layout.is_empty()).await, "nothing placed");
    assert!(super::stack(&engine).await.is_empty());
    engine.stop().await;
}

/// Each refusal before anything moves: a torrent of one file; onto another file's path, in a swap, or
/// where a folder on another's way is; its own path in another case, where the drive doesn't tell them
/// apart. Nothing moves, nothing is on the stack. A file sent where it is does nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_place_that_would_make_two_files_meet_is_refused_and_nothing_moves() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let (id, b, c) = seeding(&engine, dir.path()).await;
    let pack = dir.path().join("downloads/pack");
    let before = super::moving::bytes_in(&pack);
    let path = |p: &str| FilePath::new(p).unwrap();
    for (to, want) in [
        (place(&[(b, "c.bin")]), proto::NotPlaced::SamePath { path: path("c.bin") }),
        // A swap: the first of the two, by index, lands on the other.
        (place(&[(b, "c.bin"), (c, "b.bin")]), proto::NotPlaced::SamePath { path: path(if b < c { "c.bin" } else { "b.bin" }) }),
        (place(&[(b, "c.bin/b.bin")]), proto::NotPlaced::OnTheWay { path: path("c.bin/b.bin") }),
    ] {
        let (who, why) = refusal(engine.command(id, to.clone()).await);
        assert!(who == id && matches!(&why, TorrentRefusal::NotPlaced { why, .. } if *why == want), "{to:?}: {why:?}");
    }
    if !tells_cases(dir.path()) {
        let (_, why) = refusal(engine.command(id, place(&[(b, "B.bin")])).await);
        assert_eq!(why, TorrentRefusal::OnlyCase);
    }
    engine.command(id, place(&[(b, "b.bin")])).await.unwrap();
    assert_eq!(super::moving::bytes_in(&pack), before, "nothing moved");
    assert!(super::stack(&engine).await.is_empty(), "nothing to undo");

    let one = add(&engine, &dir.path().join("downloads"), super::renaming::one_file(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, one, Status::Seeding).await;
    let (_, why) = refusal(engine.command(one, place(&[(0, "x/one.bin")])).await);
    assert!(matches!(why, TorrentRefusal::NotPlaced { why: proto::NotPlaced::OneFile, .. }), "{why:?}");
    engine.stop().await;
}

/// #1157: on a drive that tells cases apart (Linux's, or a Mac's made so), a file takes its own name in another
/// case, and back; the client knows it may. A torrent whose folder differs from another's only by case isn't in
/// its way.
#[tokio::test(flavor = "multi_thread")]
async fn a_drive_that_tells_cases_apart_takes_a_name_in_another_case() {
    let dir = temp();
    #[cfg(target_os = "macos")]
    let Some(disk) = super::SmallDisk::of(dir.path(), "64m", "Case-sensitive APFS") else { return };
    #[cfg(target_os = "macos")]
    let dir = disk.mount.as_path();
    #[cfg(not(target_os = "macos"))]
    let dir = dir.path();
    if !tells_cases(dir) {
        return;
    }
    let engine = engine(dir).await;
    let (id, b, c) = seeding(&engine, dir).await;
    let pack = dir.join("downloads/pack");
    settled(&engine).await;
    assert!(engine.details(id).await.unwrap().tells_cases);
    let own = std::fs::read(pack.join("b.bin")).unwrap();
    engine.command(id, place(&[(b, "B.bin")])).await.unwrap();
    moved(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;
    assert!(std::fs::read(pack.join("B.bin")).unwrap() == own && !pack.join("b.bin").exists());
    engine.command(id, place(&[(c, "b.bin")])).await.unwrap();
    moved(&engine, id).await;
    assert_eq!(listed(&engine, id).await, ["B.bin", "a.bin", "b.bin"]);
    for _ in 0..2 {
        engine.undo().await.unwrap();
        moved(&engine, id).await;
    }
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(listed(&engine, id).await, ["a.bin", "b.bin", "c.bin"]);

    // Nothing of the other's is on disk, so its folder is told by its name alone.
    let other = add(&engine, &dir.join("downloads"), torrent_file("Theirs"), true).await.unwrap().id;
    until(&engine, other, |s| *s == Status::Paused).await;
    engine.command(id, super::renaming::rename("theirs")).await.unwrap();
    moved(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;
    let elsewhere = dir.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("mine.txt"), "mine").unwrap();
    for torrent in [other, id] {
        engine.command(torrent, move_to(&elsewhere)).await.unwrap();
        moved(&engine, torrent).await;
    }
    wait_for(&engine, id, Status::Seeding).await;
    engine.stop().await;
}

/// Rule 7 at a new path: the person's file there is a clash, asked about; Replace sends it to the
/// Trash and places the torrent's. Nothing is overwritten or erased.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_file_at_a_new_path_asks_and_replace_sends_it_to_the_trash() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let (id, b, _) = seeding(&engine, dir.path()).await;
    let pack = dir.path().join("downloads/pack");
    std::fs::create_dir(pack.join("S1")).unwrap();
    std::fs::write(pack.join("S1/b.bin"), b"mine").unwrap();
    let b_bin = std::fs::read(pack.join("b.bin")).unwrap();
    let (_, TorrentRefusal::Clash { files }) = refusal(engine.command(id, place(&[(b, "S1/b.bin")])).await) else { panic!("a clash") };
    assert_eq!(std::fs::read(pack.join("S1/b.bin")).unwrap(), b"mine", "nothing moved");
    let answered = TorrentCommand::PlaceFiles {
        to: [(b, FilePath::new("S1/b.bin").unwrap())].into(),
        clash: Some(proto::Answered::all(proto::Clash::Replace, files)),
    };
    engine.command(id, answered).await.unwrap();
    moved(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(std::fs::read(pack.join("S1/b.bin")).unwrap(), b_bin, "the torrent's own there");
    let trashed: Vec<Vec<u8>> = super::moving::bytes_in(&dir.path().join("trash")).into_values().collect();
    assert_eq!(trashed, [b"mine".to_vec()], "theirs in the Trash, not erased");
    engine.stop().await;
}

/// The Finder reconciliation (#358, Q2): a file moved by hand is missing at its path; a Place to where
/// it is now finds it by its note and uses it as it is, moving nothing, and the torrent seeds again
/// without a check. A missing file placed elsewhere is still missing, at its new path.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_moved_by_hand_is_used_where_it_is_once_placed_there() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let (id, b, c) = seeding(&engine, dir.path()).await;
    let pack = dir.path().join("downloads/pack");
    std::fs::create_dir(pack.join("S1")).unwrap();
    std::fs::rename(pack.join("b.bin"), pack.join("S1/b.bin")).unwrap();
    std::fs::remove_file(pack.join("c.bin")).unwrap();
    wait_for(&engine, id, Status::MissingFiles).await;
    engine.command(id, place(&[(b, "S1/b.bin"), (c, "S1/c.bin")])).await.unwrap();
    moved(&engine, id).await;
    wait_for(&engine, id, Status::MissingFiles).await;
    let missing: Vec<_> = engine.details(id).await.unwrap().files.into_iter().filter(|f| f.missing).map(|f| f.path).collect();
    assert_eq!(missing, [PathBuf::from("S1/c.bin")], "b.bin found where it is; c.bin missing at its new path");
    engine.stop().await;
}

/// #1032: a torrent's undo entries are a chain. A Place keeps the undo of a Move to Trash before it:
/// ⌘Z places the file back first, then puts the trashed one back where it went from.
#[tokio::test(flavor = "multi_thread")]
async fn a_place_keeps_the_undo_of_a_move_to_trash_before_it() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let (id, b, c) = seeding(&engine, dir.path()).await;
    let pack = dir.path().join("downloads/pack");
    let before = super::moving::bytes_in(&pack);
    engine.command(id, TorrentCommand::TrashFiles { files: vec![c] }).await.unwrap();
    engine.command(id, place(&[(b, "S1/b.bin")])).await.unwrap();
    moved(&engine, id).await;
    let stack = super::stack(&engine).await;
    assert_eq!(stack, [proto::UndoAction::TrashFiles { count: 1 }, proto::UndoAction::PlaceFiles { count: 1 }]);
    for _ in 0..2 {
        engine.undo().await.unwrap();
        moved(&engine, id).await;
        wait_for(&engine, id, Status::Seeding).await;
    }
    assert_eq!(listed(&engine, id).await, ["a.bin", "b.bin", "c.bin"]);
    assert_eq!(super::moving::bytes_in(&pack), before, "everything back where it was");
    engine.stop().await;
}

/// A crash at each point a Place writes ahead, as a Rename's: before the torrent is taken out of
/// librqbit, the next start puts its files back; once they're in place, before the record says it's
/// over, the next start finishes it. Either way the map is the one where its files are, and nothing is
/// on the stack to undo (rule 9).
#[tokio::test(flavor = "multi_thread")]
async fn a_crash_mid_place_is_put_back_or_finished_at_the_start() {
    for once_moved in [false, true] {
        let dir = temp();
        let pack = dir.path().join("downloads/pack");
        let id = {
            let engine = engine(dir.path()).await;
            let (id, b, _) = seeding(&engine, dir.path()).await;
            let crashed = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let hold = crashed.clone();
            match once_moved {
                false => engine.inspect(move |a| a.hooks.move_hold.crash_before_take_out = Some(hold)).await,
                true => engine.inspect(move |a| a.hooks.move_hold.crash_once_moved = Some(hold)).await,
            }
            super::moving::crashes(&engine, id, place(&[(b, "S1/b.bin")]), &crashed).await;
            id
        };
        let engine = engine(dir.path()).await;
        moved(&engine, id).await;
        wait_for(&engine, id, Status::Seeding).await;
        let want: &[&str] = if once_moved { &["S1/b.bin", "a.bin", "c.bin"] } else { &["a.bin", "b.bin", "c.bin"] };
        assert_eq!(listed(&engine, id).await, want, "once moved {once_moved}");
        assert_eq!(super::moving::bytes_in(&pack).len(), 3, "once moved {once_moved}");
        assert_eq!(find(&engine, id).await.content.unwrap().progress_bytes, Some(6 * PIECE as u64), "once moved {once_moved}");
        assert!(super::stack(&engine).await.is_empty(), "once moved {once_moved}: nothing to undo");
        engine.stop().await;
    }
}

/// Q3 and rule 9: a folder the Place empties keeps anything else in it (Finder's `.DS_Store`, a `._*` file of the
/// person's, which macOS's `rmdir` erases from a folder with nothing else in it); and,
/// the newer Place's undo refused, the older one's places the file back from where it is now
/// (#1032).
#[tokio::test(flavor = "multi_thread")]
async fn an_emptied_folder_with_litter_stays_and_an_older_places_undo_places_back_from_where_it_is() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let (id, b, _) = seeding(&engine, dir.path()).await;
    let pack = dir.path().join("downloads/pack");
    engine.command(id, place(&[(b, "S1/b.bin")])).await.unwrap();
    moved(&engine, id).await;
    std::fs::write(pack.join("S1/.DS_Store"), b"finder").unwrap();
    engine.command(id, place(&[(b, "S2/b.bin")])).await.unwrap();
    moved(&engine, id).await;
    assert!(pack.join("S1/.DS_Store").exists(), "kept, with its folder");
    std::fs::write(pack.join("S2/._mine"), b"mine").unwrap();
    engine.command(id, place(&[(b, "S3/b.bin")])).await.unwrap();
    moved(&engine, id).await;
    assert_eq!(std::fs::read(pack.join("S2/._mine")).unwrap(), b"mine", "the person's, kept with its folder");
    engine.undo().await.unwrap();
    moved(&engine, id).await;
    assert!(pack.join("S2/b.bin").exists());
    // The newer one's undo is refused for the person's file at its old path: it leaves the stack.
    std::fs::write(pack.join("S1/b.bin"), b"mine").unwrap();
    let refused = engine.undo().await.unwrap_err();
    assert!(format!("{refused:?}").contains("PathTaken"), "{refused:?}");
    engine.undo().await.unwrap();
    moved(&engine, id).await;
    assert!(pack.join("b.bin").exists() && !pack.join("S2/b.bin").exists(), "back at its first path");
    assert_eq!(std::fs::read(pack.join("S1/b.bin")).unwrap(), b"mine", "the person's untouched");
    assert_eq!(listed(&engine, id).await, ["a.bin", "b.bin", "c.bin"]);
    engine.stop().await;
}

/// Rule 9: placed back at its info's path, which can be one a file isn't placed at (a `:` in it), a file
/// that would meet another of the torrent's is refused, naming that path; nothing moves.
#[tokio::test(flavor = "multi_thread")]
#[cfg_attr(windows, ignore = "no file can be called `a:b.bin` on Windows")]
async fn an_undo_to_an_infos_path_no_file_is_placed_at_is_refused_with_that_path_and_nothing_moves() {
    let dir = temp();
    let dir = dir.path();
    let pack = dir.join("downloads/pack");
    for (i, name) in ["s/a:b.bin", "t/b.bin", "c.bin"].iter().enumerate() {
        let path = pack.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, (0..2 * PIECE).map(|n| (n * 7 + i * 31) as u8).collect::<Vec<u8>>()).unwrap();
    }
    let options = librqbit::CreateTorrentOptions {
        name: None,
        trackers: vec!["http://127.0.0.1:1/announce".into()],
        piece_length: Some(PIECE as u32),
    };
    let created = librqbit::create_torrent(&pack, options, &librqbit::spawn_utils::BlockingSpawner::new(1)).await.unwrap();
    let engine = engine(dir).await;
    let source = AddSource::TorrentFile(created.as_bytes().unwrap().to_vec());
    let id = add(&engine, &dir.join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let (a, b) = (index_of(&engine, id, "s/a:b.bin").await, index_of(&engine, id, "t/b.bin").await);
    for to in [(a, "x.bin"), (b, "s")] {
        engine.command(id, place(&[to])).await.unwrap();
        moved(&engine, id).await;
    }
    // The newer Place's undo is refused for the person's file, and leaves the stack: `s` stays a file.
    std::fs::create_dir_all(pack.join("t")).unwrap();
    std::fs::write(pack.join("t/b.bin"), b"mine").unwrap();
    engine.undo().await.unwrap_err();
    let before = super::moving::bytes_in(&pack);
    let refused = format!("{:?}", engine.undo().await.unwrap_err());
    assert!(refused.contains("another of its files is in the way at s/a:b.bin"), "{refused}");
    assert_eq!(super::moving::bytes_in(&pack), before, "nothing moved");
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(listed(&engine, id).await, ["c.bin", "s", "x.bin"]);
    engine.stop().await;
}
