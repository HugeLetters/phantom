//! #765: librqbit's pieces file written into again in place, with the bits it holds, once the engine
//! took it for what a torrent added back resumes from: as the flusher of a session stopped before
//! does when its last save lands late. That's no check (ADR 0014): librqbit read only a few of the
//! pieces saved, and kept them though they didn't match. Nothing is noted, so a person's file at a
//! path of the torrent's is checked in full before it's written, and left as it was.

use super::*;

const PIECE: usize = 16384;

/// An engine whose storage, each time librqbit makes it for an add, first writes every pieces file
/// in the session folder again in place, with the bits it holds: after the add took the file it
/// resumes from, before librqbit reads it.
async fn engine_saving_late(dir: &Path) -> Engine {
    let session = super::super::session_folder(&dir.join("data"));
    let init_in: super::super::files::InitIn = Arc::new(move |destination, init| {
        write_saves_again(&session);
        super::super::files::init_in(destination, init)
    });
    engine_factory(dir, super::super::files::Factory::new(init_in)).await
}

fn write_saves_again(session: &Path) {
    use crate::platform::fs::FileExt;
    for entry in std::fs::read_dir(session).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "bitv")
            && let Ok(bits) = std::fs::read(&path)
            && let Ok(file) = std::fs::OpenOptions::new().write(true).open(&path)
        {
            file.write_all_at(&bits, 0).unwrap();
        }
    }
}

/// A file set Off, the person's own bytes put at its path, a restart, then set Normal again: the
/// start resumed it, saved late or not, so the file isn't noted, and set Normal it's checked in full
/// (#393). Files don't match, the person's bytes untouched. A file of one piece: the one librqbit
/// always reads of a file as it resumes, so all of it seemed read.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pieces_file_saved_late_in_place_is_no_check() {
    let dir = temp();
    let dir = dir.path();
    let pack = dir.join("seed/pack");
    std::fs::create_dir_all(&pack).unwrap();
    let bytes = |len: usize, by: u32| (0..len as u32).map(|n| (n.wrapping_mul(by) >> 13) as u8 | 1).collect::<Vec<u8>>();
    let (a, b) = (bytes(2 * PIECE, 2_654_435_761), bytes(PIECE, 2_246_822_519));
    std::fs::write(pack.join("a.bin"), &a).unwrap();
    std::fs::write(pack.join("b.bin"), &b).unwrap();
    let (_seeder, torrent, _, _) = seed(dir, &pack, PIECE as u32).await;
    let downloads = dir.join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    std::fs::write(downloads.join("pack/a.bin"), &a).unwrap();
    std::fs::write(downloads.join("pack/b.bin"), &b).unwrap();
    let path = downloads.join("pack/b.bin");

    let mut engine = engine_saving_late(dir).await;
    let id = add(&engine, &downloads, AddSource::TorrentFile(torrent), true).await.unwrap().id;
    until(&engine, id, |s| matches!(s, Status::Paused | Status::Done { .. })).await;
    let file = index_of(&engine, id, "b.bin").await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![file], priority: Priority::Off }).await.unwrap();
    let theirs = vec![0xee; PIECE];
    let aside = dir.join("theirs.bin");
    std::fs::write(&aside, &theirs).unwrap();
    std::fs::rename(&aside, &path).unwrap();
    size_checks(&engine, 2).await;

    engine.stop().await;
    engine = engine_saving_late(dir).await;
    sampled(&engine, id).await;
    settled(&engine).await;
    let person = super::super::notes::Identity::at(&path).unwrap();
    let noted = engine.inspect(move |a| a.torrents[&id].record.notes.get(&file).map(|n| n.file)).await;
    assert!(!noted.is_some_and(|n| n.is(&person)), "the start resumed it, and noted the person's file");

    // Set Normal, it's checked (its stub dropped, rule 6); a Resume once that's found it asks first.
    engine.command(id, TorrentCommand::SetPriority { files: vec![file], priority: Priority::Normal }).await.unwrap();
    let _ = engine.command(id, TorrentCommand::Resume).await;
    wait_for(&engine, id, Status::FilesDontMatch).await;
    settled(&engine).await;
    assert_eq!(std::fs::read(&path).unwrap(), theirs, "the person's bytes were written over");
    assert_eq!(std::fs::read(downloads.join("pack/a.bin")).unwrap(), a);
    engine.stop().await;
}
