//! #757: a file Phantom made, noted Made, deleted by hand as its torrent is added back to librqbit
//! (a Move, a start, a let-go, an undo, its destination back): after the size check before the add,
//! and before librqbit's storage opens its files, or once it has and before the grant. It's Missing
//! files, never made again: a file that went is a surprise, and only the person's Check gets it from
//! nothing (ADR 0014, #688's decision). The grant made it, as one no check found (`O_EXCL`), or found
//! the file it had open gone, added the torrent again, and that check dropped its note.

use std::sync::atomic::{AtomicBool, Ordering};

use super::moving::{move_to, moved};
use super::*;

/// What adds the torrent back.
#[derive(Debug, Clone, Copy)]
enum AddedBy {
    Move,
    Restart,
    LetGo,
    Undo,
    DestinationReturns,
}

/// librqbit's storage opening torrent files in `destination`: once `armed`, the next one there has
/// `c.bin` deleted before it opens them, or right after (`opened`).
fn deleting(destination: PathBuf, armed: Arc<AtomicBool>, opened: bool) -> super::super::files::InitIn {
    Arc::new(move |at, init| {
        if at != destination || !armed.swap(false, Ordering::SeqCst) {
            return super::super::files::init_in(at, init);
        }
        let deleted = || std::fs::remove_file(destination.join("pack/c.bin")).unwrap();
        if !opened {
            deleted();
        }
        let done = super::super::files::init_in(at, init);
        if opened {
            deleted();
        }
        done
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_made_file_deleted_as_its_torrent_is_added_back_is_missing() {
    let backs = [AddedBy::Move, AddedBy::Restart, AddedBy::LetGo, AddedBy::Undo, AddedBy::DestinationReturns];
    let cases = backs.into_iter().flat_map(|back| [(back, false), (back, true)]);
    side_by_side(5, cases, |(back, opened)| async move {
        let temp = temp_taken_out();
        let dir = temp.path();
        let downloads = dir.join("downloads");
        let to = dir.join("moved");
        std::fs::create_dir_all(&to).unwrap();
        let destination = if matches!(back, AddedBy::Move) { to.clone() } else { downloads.clone() };
        let armed = Arc::new(AtomicBool::new(false));
        let factory = || super::super::files::Factory::new(deleting(destination.clone(), armed.clone(), opened));
        let mut engine = engine_factory(dir, factory()).await;
        let id = add(&engine, &downloads, complete_torrent(dir).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let (a, c) = (index_of(&engine, id, "a.bin").await, index_of(&engine, id, "c.bin").await);
        // Deleted by hand and checked: got from nothing, made by the grant and noted Made.
        std::fs::remove_file(file(dir, "c.bin")).unwrap();
        wait_for(&engine, id, Status::MissingFiles).await;
        engine.command(id, TorrentCommand::Check).await.unwrap();
        wait_for(&engine, id, Status::Downloading).await;
        let made = move |a: &super::super::actor::Actor| {
            a.torrents[&id].record.notes.get(&c).map(|n| n.why) == Some(super::super::notes::Why::Made)
        };
        until_actor(&engine, "made by the grant", made).await;
        match back {
            AddedBy::Move => {
                armed.store(true, Ordering::SeqCst);
                engine.command(id, move_to(&to)).await.unwrap();
                moved(&engine, id).await;
            }
            AddedBy::Restart => {
                engine.stop().await;
                armed.store(true, Ordering::SeqCst);
                engine = engine_factory(dir, factory()).await;
            }
            // a.bin set Off and deleted: it's let go of, and the torrent added back without it.
            AddedBy::LetGo => {
                engine.command(id, TorrentCommand::SetPriority { files: vec![a], priority: Priority::Off }).await.unwrap();
                armed.store(true, Ordering::SeqCst);
                std::fs::remove_file(file(dir, "a.bin")).unwrap();
            }
            AddedBy::Undo => {
                engine.command(id, TorrentCommand::Remove).await.unwrap();
                armed.store(true, Ordering::SeqCst);
                engine.undo().await.unwrap();
            }
            AddedBy::DestinationReturns => {
                take_away(&downloads);
                until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
                armed.store(true, Ordering::SeqCst);
                bring_back(&downloads);
            }
        }
        until(&engine, id, |_| !armed.load(Ordering::SeqCst)).await;
        let c_bin = destination.join("pack/c.bin");
        until(&engine, id, |s| *s == Status::MissingFiles || (*s == Status::Downloading && c_bin.exists())).await;
        settled(&engine).await;
        let status = find(&engine, id).await.status;
        let remade = destination.join("pack/c.bin").exists();
        engine.stop().await;
        assert_eq!((status, remade), (Status::MissingFiles, false), "{back:?}, storage opened: {opened}");
    })
    .await;
}
