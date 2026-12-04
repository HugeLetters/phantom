//! A file whose bytes changed in place while the torrent was out: the same file at its path, the same
//! size, its second piece rewritten, which librqbit's sampling of the pieces it saved (its first had
//! piece of each file, and a few at random) may not read. Its modified time isn't the one its note
//! keeps: the start checks it in full (rule 10). The file is still the one noted, but it holds other
//! bytes now (ADR 0015, rule 2): Files don't match, and nothing is written into it.

use super::*;

const PIECE: usize = 16384;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_changed_in_place_while_out_is_checked_in_full_at_the_start_and_stops_at_files_dont_match() {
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
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().write_all_at(&[0xee; PIECE], PIECE as u64).unwrap();

    let engine = super::engine(dir).await;
    sampled(&engine, id).await;
    settled(&engine).await;
    assert_ne!(std::fs::metadata(&saved).unwrap().ino(), saved_was, "the pieces it saved trusted: no check in full");
    wait_for(&engine, id, Status::FilesDontMatch).await;
    let noted = engine.inspect(move |a| a.torrents[&id].record.notes.contains_key(&file)).await;
    assert!(!noted, "no longer noted as the torrent's");
    assert_eq!(std::fs::read(&path).unwrap()[PIECE..2 * PIECE], [0xee; PIECE], "its bytes as the person's edit left them");
    assert_eq!(std::fs::read(downloads.join("pack/a.bin")).unwrap(), a);
    engine.stop().await;
}
