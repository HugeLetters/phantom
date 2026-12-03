//! A file whose bytes changed in place while the torrent was out, with nothing Phantom can tell: the
//! same file at its path, the same size. librqbit, resuming the torrent at the next start, hashes the
//! first piece it saved of each file, and one that doesn't match makes it check every piece (the
//! fork's `validate_fastresume`, #765). Upstream librqbit kept the pieces it saved and seeded the
//! changed bytes as the torrent's. The file is still the one noted, so it's the torrent's own (ADR
//! 0014): it gets the torrent's bytes again.

use super::*;

const PIECE: usize = 16384;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_changed_in_place_while_out_makes_librqbit_check_in_full_and_get_it_again() {
    use std::os::unix::fs::{FileExt, MetadataExt};
    let dir = temp();
    let dir = dir.path();
    let pack = dir.join("seed/pack");
    std::fs::create_dir_all(&pack).unwrap();
    let bytes = |len: usize, by: u32| (0..len as u32).map(|n| (n.wrapping_mul(by) >> 13) as u8 | 1).collect::<Vec<u8>>();
    let (a, b) = (bytes(2 * PIECE, 2_654_435_761), bytes(2 * PIECE, 2_246_822_519));
    std::fs::write(pack.join("a.bin"), &a).unwrap();
    std::fs::write(pack.join("b.bin"), &b).unwrap();
    let (_seeder, torrent, hash, _) = seed(dir, &pack, PIECE as u32).await;
    let downloads = dir.join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    std::fs::write(downloads.join("pack/a.bin"), &a).unwrap();
    std::fs::write(downloads.join("pack/b.bin"), &b).unwrap();
    let path = downloads.join("pack/b.bin");

    let engine = engine(dir).await;
    let id = add(&engine, &downloads, AddSource::TorrentFile(torrent), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let file = index_of(&engine, id, "b.bin").await;
    engine.stop().await;
    let saved = super::super::bitv::path(&super::super::session_folder(&dir.join("data")), &hash);
    let saved_was = std::fs::metadata(&saved).unwrap().ino();
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().write_all_at(&[0xee; 2 * PIECE], 0).unwrap();

    let engine = super::engine(dir).await;
    sampled(&engine, id).await;
    settled(&engine).await;
    assert_ne!(std::fs::metadata(&saved).unwrap().ino(), saved_was, "librqbit trusted the pieces it saved: no check in full");
    let noted = engine.inspect(move |a| a.torrents[&id].record.notes.get(&file).map(|n| n.file)).await;
    assert!(noted.is_some_and(|n| n.is(&super::super::notes::Identity::at(&path).unwrap())), "the file noted is still its own");
    wait_for(&engine, id, Status::Seeding).await;
    for _ in 0..1000 {
        if std::fs::read(&path).unwrap() == b {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(std::fs::read(&path).unwrap() == b, "Seeding, with bytes that aren't the torrent's");
    assert_eq!(std::fs::read(downloads.join("pack/a.bin")).unwrap(), a);
    engine.stop().await;
}
