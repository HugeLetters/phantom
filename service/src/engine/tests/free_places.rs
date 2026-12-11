//! #1019: `FreePlaces`, the free names the clash dialog's Rename… offers for a Place: the same paths,
//! the clashing ones numbered (` (2)`, ` (3)`…) before the extension, so a Place sent with them clashes
//! with nothing. Decided on the disk as it is when asked; nothing is started or changed.

use std::collections::BTreeMap;

use proto::FilePath;

use super::moving::{album, bytes_in, moved};
use super::*;

fn path(p: &str) -> FilePath {
    FilePath::new(p).unwrap()
}

fn paths(to: &[(usize, &str)]) -> BTreeMap<usize, FilePath> {
    to.iter().map(|(i, p)| (*i, path(p))).collect()
}

/// The complete pack, seeding, with b.bin's and c.bin's indices and its own folder.
async fn pack(engine: &Engine, dir: &Path) -> (u64, usize, usize, PathBuf) {
    let id = add(engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(engine, id, Status::Seeding).await;
    let (b, c) = (index_of(engine, id, "b.bin").await, index_of(engine, id, "c.bin").await);
    (id, b, c, dir.join("downloads/pack"))
}

/// A person's file at a new path is numbered, the files that clash with nothing are as sent, and a
/// Place sent with what comes back asks nothing and moves both. Nothing was started by asking.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_file_at_a_new_path_is_numbered_and_the_rest_stay() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let (id, b, c, pack) = pack(&engine, dir.path()).await;
    std::fs::create_dir(pack.join("S1")).unwrap();
    std::fs::write(pack.join("S1/b.bin"), b"mine").unwrap();
    let before = bytes_in(&pack);

    let free = engine.free_places(id, paths(&[(b, "S1/b.bin"), (c, "S1/c.bin")])).await.unwrap();
    assert_eq!(free, paths(&[(b, "S1/b (2).bin"), (c, "S1/c.bin")]));
    assert_eq!(bytes_in(&pack), before, "nothing moved");
    assert!(super::stack(&engine).await.is_empty(), "nothing to undo");

    // A second (2) taken: the next number.
    std::fs::write(pack.join("S1/b (2).bin"), b"mine too").unwrap();
    let free = engine.free_places(id, paths(&[(b, "S1/b.bin")])).await.unwrap();
    assert_eq!(free, paths(&[(b, "S1/b (3).bin")]));

    let free = engine.free_places(id, paths(&[(b, "S1/b.bin"), (c, "S1/c.bin")])).await.unwrap();
    engine.command(id, TorrentCommand::PlaceFiles { to: free, clash: None }).await.unwrap();
    moved(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(std::fs::read(pack.join("S1/b.bin")).unwrap(), b"mine", "theirs untouched");
    assert!(pack.join("S1/b (3).bin").exists() && pack.join("S1/c.bin").exists());
    engine.stop().await;
}

/// A name that is another of the torrent's own files is taken too, as is a file's own place when
/// it's the same path (a file sent where it is stays as sent: nothing to place).
#[tokio::test(flavor = "multi_thread")]
async fn another_of_the_torrents_files_holds_its_path() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let (id, b, _, _) = pack(&engine, dir.path()).await;
    let free = engine.free_places(id, paths(&[(b, "c.bin")])).await.unwrap();
    assert_eq!(free, paths(&[(b, "c (2).bin")]));
    let free = engine.free_places(id, paths(&[(b, "b.bin")])).await.unwrap();
    assert_eq!(free, paths(&[(b, "b.bin")]), "where it is");
    engine.stop().await;
}

/// Two files sent to one name: the lower index keeps it, the other is numbered. A number already
/// taken by a person is skipped, and a case-only difference is the same name.
#[tokio::test(flavor = "multi_thread")]
async fn two_files_taking_one_name_get_two_names() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let (id, b, c, pack) = pack(&engine, dir.path()).await;
    std::fs::create_dir(pack.join("S1")).unwrap();
    std::fs::write(pack.join("S1/n (2).bin"), b"mine").unwrap();
    let (first, second) = (b.min(c), b.max(c));
    let free = engine.free_places(id, paths(&[(b, "S1/n.bin"), (c, "S1/n.bin")])).await.unwrap();
    assert_eq!((free[&first].as_str(), free[&second].as_str()), ("S1/n.bin", "S1/n (3).bin"), "{free:?}");
    // Only the case differs: the same name, where the drive takes them for one.
    let free = engine.free_places(id, paths(&[(b, "S1/m.bin"), (c, "S1/M.bin")])).await.unwrap();
    if super::tells_cases(dir.path()) {
        assert_eq!(free, paths(&[(b, "S1/m.bin"), (c, "S1/M.bin")]));
        return engine.stop().await;
    }
    assert_eq!(
        (free[&first].as_str(), free[&second].as_str()),
        (if first == b { "S1/m.bin" } else { "S1/M.bin" }, if second == b { "S1/m (2).bin" } else { "S1/M (2).bin" }),
        "{free:?}"
    );
    let free = engine.free_places(id, paths(&[(b, "S1/n.bin"), (c, "S1/n.bin")])).await.unwrap();
    engine.command(id, TorrentCommand::PlaceFiles { to: free, clash: None }).await.unwrap();
    moved(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;
    engine.stop().await;
}

/// Another torrent's path is taken though nothing is on the disk there now (its file deleted by hand):
/// a Place there is refused outright, never a question, so the name must change.
#[tokio::test(flavor = "multi_thread")]
async fn another_torrents_files_hold_their_paths() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let (id, b, _, pack) = pack(&engine, dir.path()).await;
    let other = album(dir.path(), "S1", 5).await;
    std::fs::rename(dir.path().join("downloads/S1"), pack.join("S1")).unwrap();
    let theirs = add(&engine, &pack, other, false).await.unwrap().id;
    wait_for(&engine, theirs, Status::Seeding).await;
    std::fs::remove_file(pack.join("S1/x.bin")).unwrap();
    wait_for(&engine, theirs, Status::MissingFiles).await;

    let free = engine.free_places(id, paths(&[(b, "S1/x.bin")])).await.unwrap();
    assert_eq!(free, paths(&[(b, "S1/x (2).bin")]));
    engine.stop().await;
}

/// A name of 255 bytes keeps its extension: the stem is cut to fit the number, on a character's edge.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_of_255_bytes_is_cut_to_fit_its_number() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let (id, b, c, pack) = pack(&engine, dir.path()).await;
    let long = format!("{}.bin", "f".repeat(251));
    assert_eq!(long.len(), 255);
    std::fs::create_dir(pack.join("S1")).unwrap();
    std::fs::write(pack.join("S1").join(&long), b"mine").unwrap();
    let wide = format!("{}.bin", "é".repeat(125)); // 254 bytes
    std::fs::write(pack.join("S1").join(&wide), b"mine").unwrap();

    let free = engine.free_places(id, paths(&[(b, &format!("S1/{long}")), (c, &format!("S1/{wide}"))])).await.unwrap();
    assert_eq!(free[&b].as_str(), format!("S1/{} (2).bin", "f".repeat(247)));
    assert_eq!(free[&c].as_str(), format!("S1/{} (2).bin", "é".repeat(123)));
    for p in free.values() {
        assert!(p.parts().all(|part| part.len() <= proto::FileName::MAX_BYTES), "{p}");
    }
    engine.command(id, TorrentCommand::PlaceFiles { to: free, clash: None }).await.unwrap();
    moved(&engine, id).await;
    engine.stop().await;
}

/// Refused as a Place is: a torrent of one file, a file that isn't listed, a torrent not in the list.
#[tokio::test(flavor = "multi_thread")]
async fn it_is_refused_as_a_place_is() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let (id, b, _, _) = pack(&engine, dir.path()).await;
    let (_, why) = refusal(engine.free_places(id, paths(&[(99, "x.bin")])).await);
    assert_eq!(why, TorrentRefusal::NoFile { index: 99 });
    let (_, why) = refusal(engine.free_places(77, paths(&[(b, "x.bin")])).await);
    assert_eq!(why, TorrentRefusal::NotInList);
    let one = add(&engine, &dir.path().join("downloads"), super::renaming::one_file(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, one, Status::Seeding).await;
    let (_, why) = refusal(engine.free_places(one, paths(&[(0, "x/one.bin")])).await);
    assert!(matches!(why, TorrentRefusal::NotPlaced { why: proto::NotPlaced::OneFile, .. }), "{why:?}");
    engine.stop().await;
}
