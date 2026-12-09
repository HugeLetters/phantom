//! #358: a torrent's files placed away from their info's paths, inside its own folder, by the
//! record's map (`Record::layout`). Set by hand here, as no command places one yet: librqbit reads and
//! writes each at its place, it's listed there, a size check looks there, and a Move, a Delete and its
//! undo carry it along, placed.

use std::collections::BTreeMap;

use proto::FilePath;

use super::moving::{move_to, moved};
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
