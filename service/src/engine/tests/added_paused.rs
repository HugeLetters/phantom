//! A torrent added paused, as every one is with *Start new torrents* off (#1962): listed with its files, and nothing
//! of it is on disk, no file, folder or stub, until it's resumed.

use std::collections::BTreeMap;

use super::*;

const PIECE: usize = 16384;

/// A seeded pack whose neighbours share pieces, one of its files empty and one in a folder: its bytes by path.
async fn pack(dir: &Path) -> (Arc<librqbit::Session>, Vec<u8>, String, u16, BTreeMap<&'static str, Vec<u8>>) {
    let seeded = dir.join("seed/pack");
    std::fs::create_dir_all(seeded.join("extra")).unwrap();
    let bytes = |len: usize, by: u32| (0..len as u32).map(|n| (n.wrapping_mul(by) >> 13) as u8 | 1).collect::<Vec<u8>>();
    let files = BTreeMap::from([
        ("a.bin", bytes(2 * PIECE + 100, 2_654_435_761)),
        ("b.bin", bytes(3 * PIECE + 7, 2_246_822_519)),
        ("empty.bin", Vec::new()),
        ("extra/c.bin", bytes(PIECE + 9, 3_266_489_917)),
    ]);
    for (path, bytes) in &files {
        std::fs::write(seeded.join(path), bytes).unwrap();
    }
    std::fs::create_dir_all(dir.join("downloads")).unwrap();
    let (seeder, torrent, hash, port) = seed(dir, &seeded, PIECE as u32).await;
    (seeder, torrent, hash, port, files)
}

/// What's in the destination, hidden or not.
fn on_disk(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir.join("downloads")).unwrap().map(|e| e.unwrap().path()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn one_added_paused_lists_its_files_and_makes_nothing_until_it_is_resumed() {
    let temp = temp();
    let dir = temp.path();
    let (_seeder, torrent, _, _, files) = pack(dir).await;
    let first = engine(dir).await;
    let id = add(&first, &dir.join("downloads"), AddSource::TorrentFile(torrent), true).await.unwrap().id;
    wait_for(&first, id, Status::Paused).await;
    let listed = first.details(id).await.unwrap().files;
    assert_eq!(listed.iter().map(|f| f.size_bytes).sum::<u64>(), files.values().map(|f| f.len() as u64).sum::<u64>());
    assert!(listed.len() == files.len() && listed.iter().all(|f| !f.on_disk && !f.missing), "{listed:?}");
    // b.bin shares a piece with each neighbour: its part of them goes into a stub, once they're downloaded.
    let off = index_of(&first, id, "b.bin").await;
    first.command(id, TorrentCommand::SetPriority { files: vec![off], priority: Priority::Off }).await.unwrap();
    settled(&first).await;
    assert_eq!(on_disk(dir), Vec::<PathBuf>::new(), "added, and a file set Off");

    first.stop().await;
    let engine = engine(dir).await;
    wait_for(&engine, id, Status::Paused).await;
    settled(&engine).await;
    assert_eq!(on_disk(dir), Vec::<PathBuf>::new(), "after a restart");

    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    for (path, bytes) in &files {
        let there = std::fs::read(file(dir, path)).ok();
        assert!(there == (path != &"b.bin").then(|| bytes.clone()), "{path}: {:?} bytes", there.map(|b| b.len()));
    }
    engine.stop().await;
}

/// Its info arriving doesn't start it: it's Paused then, its files listed.
#[tokio::test(flavor = "multi_thread")]
async fn a_magnet_added_paused_fetches_its_files_and_waits_paused() {
    let temp = temp();
    let dir = temp.path();
    let (_seeder, _, hash, port, files) = pack(dir).await;
    let link = format!("magnet:?xt=urn:btih:{hash}&tr={}", tracker(port));
    let engine = engine(dir).await;
    let id = add(&engine, &dir.join("downloads"), AddSource::Magnet(link), true).await.unwrap().id;
    until(&engine, id, |s| {
        assert!(!matches!(s, Status::Downloading | Status::Seeding), "{s:?}");
        *s == Status::Paused
    })
    .await;
    settled(&engine).await;
    assert_eq!(find(&engine, id).await.status, Status::Paused);
    assert_eq!(engine.details(id).await.unwrap().files.len(), files.len());
    assert_eq!(on_disk(dir), Vec::<PathBuf>::new());
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    engine.stop().await;
}
