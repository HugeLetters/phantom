//! #402: a file set Off and gone from its path, none of which was had, set Normal again downloads
//! from nothing into the file at its path, not into the one librqbit has open elsewhere. Every Trash
//! here is the test's own folder.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Gone {
    /// Moved out of its folder by hand, whole.
    Hand,
    Trash,
}

struct Case {
    gone: Gone,
    running: bool,
    restart: bool,
    /// `a.bin` is there as the torrent is added, and shares a piece with `b.bin`, whichever of them
    /// comes first in the torrent: unnoted, it stops at Files don't match (#858). Else neither is there, and they
    /// share none.
    shared: bool,
    /// A check is under way as it's set Normal, held at its reads.
    checking: bool,
}

const PIECE: usize = 16384;

/// Every item under `dir`, by its bytes.
fn contents(dir: &Path) -> Vec<Vec<u8>> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| std::fs::read(e.path()).ok()).collect()
}

async fn run(case: Case) {
    let dir = temp();
    let dir = dir.path();
    let pack = dir.join("seed/pack");
    std::fs::create_dir_all(&pack).unwrap();
    let bytes = |len: usize, by: u32| (0..len as u32).map(|n| (n.wrapping_mul(by) >> 13) as u8).collect::<Vec<u8>>();
    let half = if case.shared { PIECE / 2 } else { 0 };
    let (a, b) = (bytes(3 * PIECE + half, 2_654_435_761), bytes(4 * PIECE + half, 2_246_822_519));
    std::fs::write(pack.join("a.bin"), &a).unwrap();
    std::fs::write(pack.join("b.bin"), &b).unwrap();
    let (_seeder, torrent, hash, _) = seed(dir, &pack, PIECE as u32).await;
    let downloads = dir.join("downloads");
    let path = downloads.join("pack/b.bin");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();

    let gate = Arc::new(super::super::files::Gate::default());
    let mut engine = engine_gated(dir, &gate).await;
    let _opens = Opens(gate.clone());
    if case.shared {
        std::fs::write(downloads.join("pack/a.bin"), &a).unwrap();
        // ADR 0015, Q1, strict for a file no note names (#858): a.bin, whole, isn't noted, so it may be the
        // person's. Pieces here are one block, and its bytes in the piece it shares with b.bin, not
        // downloaded yet, fill that block: a v1 piece can't say whose they are, so they're other bytes.
        // It stops at Files don't match, and nothing is written into it.
        let id = add(&engine, &downloads, AddSource::TorrentFile(torrent), true).await.unwrap().id;
        wait_for(&engine, id, Status::FilesDontMatch).await;
        settled(&engine).await;
        assert_eq!(std::fs::read(downloads.join("pack/a.bin")).unwrap(), a, "as it was");
        engine.stop().await;
        return;
    }
    let id = add_made(&engine, &downloads, AddSource::TorrentFile(torrent), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    let (first, file) = (index_of(&engine, id, "a.bin").await, index_of(&engine, id, "b.bin").await);
    let files = vec![file];
    if case.gone == Gone::Hand {
        engine.command(id, TorrentCommand::SetPriority { files: files.clone(), priority: Priority::Off }).await.unwrap();
        std::fs::create_dir_all(dir.join("theirs")).unwrap();
        std::fs::rename(&path, dir.join("theirs/b.bin")).unwrap();
        size_checks(&engine, 3).await;
    } else {
        engine.command(id, TorrentCommand::TrashFiles { files: files.clone() }).await.unwrap();
    }
    if case.restart {
        engine.stop().await;
        engine = engine_gated(dir, &gate).await;
        until(&engine, id, |s| matches!(s, Status::Paused | Status::Done { .. })).await;
    }
    let normal = TorrentCommand::SetPriority { files, priority: Priority::Normal };
    if case.running {
        engine.command(id, TorrentCommand::Resume).await.unwrap();
        until(&engine, id, |s| *s == Status::Seeding || *s == Status::Downloading).await;
    }
    if case.checking {
        // A let-go's sampling held at the gate would hold the Check, and its answer, for good (#920).
        sampled(&engine, id).await;
        gate.hold(true);
        engine.command(id, TorrentCommand::Check).await.unwrap();
        for _ in 0..1000 {
            if gate.waiting() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(gate.waiting(), "its check is under way");
        engine.command(id, normal).await.unwrap();
        gate.hold(false);
    } else {
        engine.command(id, normal).await.unwrap();
    }
    if !case.running {
        // What's let go of is, at the size checks.
        settled(&engine).await;
        let has = engine.inspect(move |t| t.torrents[&id].lib.torrent().map(|h| h.stats().file_progress).unwrap()).await;
        assert_eq!((has[first], has[file]), (0, 0), "no piece is had");
        assert_eq!(super::letgo::saved_pieces(dir, &hash), 0);
    }
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    until(&engine, id, |s| *s == Status::Seeding).await;
    for _ in 0..200 {
        if std::fs::read(&path).ok().as_ref() == Some(&b) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let now = std::fs::read(&path).unwrap();
    assert!(now == b, "Seeding, its file isn't the torrent's: {} bytes, zeros: {}", now.len(), now.iter().all(|byte| *byte == 0));
    assert_eq!(std::fs::read(downloads.join("pack/a.bin")).unwrap(), a);
    // What was taken away is as it went: the zeros librqbit made it with.
    let went = contents(&dir.join(if case.gone == Gone::Hand { "theirs" } else { "trash" }));
    assert!(!went.is_empty() && went.iter().all(|w| w.iter().all(|byte| *byte == 0)), "what went is as it was");
    engine.stop().await;
}

macro_rules! cases {
    ($($name:ident: $gone:ident, running $running:literal, restart $restart:literal, shared $shared:literal, checking $checking:literal;)*) => { $(
        #[tokio::test(flavor = "multi_thread")]
        async fn $name() {
            run(Case { gone: Gone::$gone, running: $running, restart: $restart, shared: $shared, checking: $checking }).await;
        }
    )* };
}

cases! {
    moved_by_hand_set_normal_while_stopped: Hand, running false, restart false, shared false, checking false;
    in_the_trash_set_normal_while_stopped: Trash, running false, restart false, shared false, checking false;
    moved_by_hand_set_normal_while_stopped_after_a_restart: Hand, running false, restart true, shared false, checking false;
    in_the_trash_set_normal_while_stopped_after_a_restart: Trash, running false, restart true, shared false, checking false;
    moved_by_hand_set_normal_while_running: Hand, running true, restart false, shared false, checking false;
    in_the_trash_set_normal_while_running: Trash, running true, restart false, shared false, checking false;
    in_the_trash_set_normal_while_running_after_a_restart: Trash, running true, restart true, shared false, checking false;
    moved_by_hand_set_normal_while_stopped_its_neighbour_had: Hand, running false, restart false, shared true, checking false;
    in_the_trash_set_normal_while_stopped_its_neighbour_had: Trash, running false, restart false, shared true, checking false;
    moved_by_hand_set_normal_during_a_check: Hand, running false, restart false, shared false, checking true;
    in_the_trash_set_normal_during_a_check: Trash, running false, restart false, shared false, checking true;
}

/// A torrent of a.bin and b.bin, sharing no piece, stopped, neither had: the engine, its id, b.bin's
/// index and the bytes of it.
async fn stopped_pack(dir: &Path) -> (std::sync::Arc<librqbit::Session>, Engine, u64, usize, Vec<u8>) {
    let pack = dir.join("seed/pack");
    std::fs::create_dir_all(&pack).unwrap();
    let bytes = |len: usize, by: u32| (0..len as u32).map(|n| (n.wrapping_mul(by) >> 13) as u8).collect::<Vec<u8>>();
    let (a, b) = (bytes(3 * PIECE, 2_654_435_761), bytes(4 * PIECE, 2_246_822_519));
    std::fs::write(pack.join("a.bin"), &a).unwrap();
    std::fs::write(pack.join("b.bin"), &b).unwrap();
    let (seeder, torrent, _, _) = seed(dir, &pack, PIECE as u32).await;
    let engine = engine(dir).await;
    let downloads = dir.join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let id = add_made(&engine, &downloads, AddSource::TorrentFile(torrent), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    let file = index_of(&engine, id, "b.bin").await;
    (seeder, engine, id, file, b)
}

async fn set(engine: &Engine, id: u64, file: usize, priority: Priority) {
    engine.command(id, TorrentCommand::SetPriority { files: vec![file], priority }).await.unwrap();
}

/// Set Normal, Off and Normal again, before and after the let-go of the first is looked at.
#[tokio::test(flavor = "multi_thread")]
async fn in_the_trash_set_normal_off_and_normal_again() {
    for checks in [0, 5] {
        let dir = temp();
        let dir = dir.path();
        let (_seeder, engine, id, file, b) = stopped_pack(dir).await;
        engine.command(id, TorrentCommand::TrashFiles { files: vec![file] }).await.unwrap();
        // Off before the let-go is looked at.
        engine.inspect(|a| a.hooks.letting_go_held = true).await;
        set(&engine, id, file, Priority::Normal).await;
        set(&engine, id, file, Priority::Off).await;
        engine.inspect(|a| a.hooks.letting_go_held = false).await;
        size_checks(&engine, checks).await;
        set(&engine, id, file, Priority::Normal).await;
        engine.command(id, TorrentCommand::Resume).await.unwrap();
        until(&engine, id, |s| *s == Status::Seeding).await;
        let now = std::fs::read(dir.join("downloads/pack/b.bin")).unwrap();
        assert!(now == b, "{checks} size checks: Seeding, its file isn't the torrent's, zeros: {}", now.iter().all(|byte| *byte == 0));
        engine.stop().await;
    }
}

/// Set Normal while librqbit has the file it moved away with in use: the torrent is checked (rule 6),
/// which waits for librqbit to let go of the file, and nothing is downloaded into it, only at its path.
#[tokio::test(flavor = "multi_thread")]
async fn moved_by_hand_in_use_as_its_set_normal_while_running() {
    let dir = temp();
    let dir = dir.path();
    let (_seeder, engine, id, file, b) = stopped_pack(dir).await;
    set(&engine, id, file, Priority::Off).await;
    let (path, theirs) = (dir.join("downloads/pack/b.bin"), dir.join("theirs.bin"));
    std::fs::rename(&path, &theirs).unwrap();
    let before = std::fs::read(&theirs).unwrap();
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    until(&engine, id, |s| *s == Status::Seeding).await;
    engine.inspect(|a| a.hooks.letting_go_held = true).await;
    let storage = engine.inspect(move |a| (a.factory.storage().clone(), a.torrents[&id].record.info_hash.clone())).await;
    let (in_use, held) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let using = std::thread::spawn(move || {
        storage.0.in_use(&storage.1, || {
            in_use.send(()).unwrap();
            let _ = released.recv();
        })
    });
    held.recv().unwrap();
    let normal = engine.sent(id, TorrentCommand::SetPriority { files: vec![file], priority: Priority::Normal }).await;
    release.send(()).unwrap();
    using.join().unwrap();
    normal.await.unwrap();
    assert!(std::fs::read(&theirs).unwrap() == before, "downloaded into the file that was moved away");
    engine.inspect(|a| a.hooks.letting_go_held = false).await;
    for _ in 0..1000 {
        if std::fs::read(&path).ok().as_ref() == Some(&b) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(std::fs::read(&path).unwrap() == b, "downloaded at its path");
    assert!(std::fs::read(&theirs).unwrap() == before);
    engine.stop().await;
}

/// With nothing of it open (gone before the service started), set Normal: the torrent is checked
/// (rule 6), taken out of librqbit and added again once, and the file is downloaded at its path.
#[tokio::test(flavor = "multi_thread")]
async fn gone_before_a_start_set_normal_is_checked_and_downloaded() {
    let dir = temp();
    let dir = dir.path();
    let (_seeder, mut engine, id, file, b) = stopped_pack(dir).await;
    let path = dir.join("downloads/pack/b.bin");
    set(&engine, id, file, Priority::Off).await;
    engine.stop().await;
    std::fs::remove_file(&path).unwrap();
    engine = super::engine(dir).await;
    until(&engine, id, |s| matches!(s, Status::Paused | Status::Done { .. })).await;
    let added = engine.inspect(move |a| a.torrents[&id].added).await;
    set(&engine, id, file, Priority::Normal).await;
    size_checks(&engine, 3).await;
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    for _ in 0..1000 {
        if std::fs::read(&path).ok().as_ref() == Some(&b) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(std::fs::read(&path).unwrap() == b);
    assert_eq!(engine.inspect(move |a| a.torrents[&id].added).await, added + 1, "added again once, for the check");
    engine.stop().await;
}
