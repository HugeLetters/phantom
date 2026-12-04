//! The notes of a torrent's files (#374, gate PR 5): which file at each path is the torrent's,
//! kept in its record. A torrent added back with the pieces librqbit saved is checked in full when
//! a file it gets isn't the one noted (#393), and an undo of a Move to Trash tells Phantom's own new
//! copy by its note, after a restart too.

use super::*;

/// Other bytes of `path`'s size, written by hand as a person would: a new file moved into place.
fn overwrite(dir: &Path, path: &Path) {
    let len = std::fs::metadata(path).unwrap().len() as usize;
    let new = dir.join("new.bin");
    std::fs::write(&new, vec![0xee; len]).unwrap();
    std::fs::rename(&new, path).unwrap();
}

async fn notes(engine: &Engine, id: u64) -> std::collections::BTreeMap<usize, super::super::notes::Note> {
    engine.inspect(move |a| a.torrents[&id].record.notes.clone()).await
}

/// #393: a file overwritten by hand, then another let go of (set Off and deleted), which adds the
/// torrent back with its saved pieces. librqbit's look at a few of them passes the overwritten
/// file, so it was still counted and offered; it isn't the one noted, so it's checked in full, which
/// finds less of it than was had: it isn't the torrent's, and nothing writes into it (#374).
#[tokio::test(flavor = "multi_thread")]
async fn a_file_overwritten_by_hand_is_checked_when_another_is_let_go_of() {
    let temp = temp();
    let dir = temp.path();
    let engine = engine(dir).await;
    let id = add(&engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let (a, b) = (index_of(&engine, id, "a.bin").await, index_of(&engine, id, "b.bin").await);
    overwrite(dir, &file(dir, "b.bin"));
    engine.command(id, TorrentCommand::SetPriority { files: vec![a], priority: Priority::Off }).await.unwrap();
    std::fs::remove_file(file(dir, "a.bin")).unwrap();
    wait_for(&engine, id, Status::FilesDontMatch).await;
    let details = engine.details(id).await.unwrap();
    assert!(details.files[b].mismatched && details.files[b].progress_bytes.is_none(), "checked: none of it is the torrent's");
    assert!(!notes(&engine, id).await.contains_key(&b), "not noted");
    assert!(std::fs::read(file(dir, "b.bin")).unwrap().iter().all(|&x| x == 0xee), "the person's, as it was");
    engine.stop().await;
}

/// #393 at a start: a file overwritten by hand while the service was stopped is checked in full, not
/// trusted from the pieces librqbit saved, and its files don't match (#374). One left as it was is
/// resumed without a check.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_overwritten_while_stopped_is_checked_at_the_start() {
    side_by_side(2, [false, true], |overwritten| async move {
        let temp = temp();
        let dir = temp.path();
        let engine = engine(dir).await;
        let id = add(&engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let b = index_of(&engine, id, "b.bin").await;
        let noted = notes(&engine, id).await;
        assert_eq!(noted.len(), 3, "each file the check read");
        assert!(noted.values().all(|n| n.why == super::super::notes::Why::Matched));
        engine.stop().await;
        if overwritten {
            overwrite(dir, &file(dir, "b.bin"));
        }
        let engine = super::engine(dir).await;
        if overwritten {
            wait_for(&engine, id, Status::FilesDontMatch).await;
            let details = engine.details(id).await.unwrap();
            assert!(details.files[b].mismatched, "checked in full");
            assert!(details.files.iter().all(|f| f.progress_bytes.is_none()), "stopped: no file shows a number");
        } else {
            sampled(&engine, id).await;
            wait_for(&engine, id, Status::Seeding).await;
            assert_eq!(notes(&engine, id).await, noted, "kept across the restart");
            assert_eq!(engine.inspect(move |a| a.torrents[&id].lifecycle.phase.clone()).await, lifecycle::Phase::Ready);
        }
        engine.stop().await;
    })
    .await;
}

/// A file a person put where a trashed one was, before a restart: after it, the undo leaves that
/// file alone, the old copy stays in the Trash, and the undo says so (rule 9).
#[tokio::test(flavor = "multi_thread")]
async fn the_undo_of_a_move_to_trash_leaves_a_persons_file_after_a_restart() {
    let temp = temp();
    let dir = temp.path();
    let engine = engine(dir).await;
    let id = add(&engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let b = index_of(&engine, id, "b.bin").await;
    let path = file(dir, "b.bin");
    engine.command(id, TorrentCommand::TrashFiles { files: vec![b] }).await.unwrap();
    engine.stop().await;
    std::fs::write(&path, b"mine").unwrap();
    let engine = super::engine(dir).await;
    wait_for(&engine, id, Status::Seeding).await;
    let undone = engine.undo().await.expect("answered");
    assert_eq!(undone.stayed.iter().map(|s| s.why.clone()).collect::<Vec<_>>(), [proto::Stayed::Taken]);
    assert_eq!(std::fs::read(&path).unwrap(), b"mine", "the person's file stays");
    engine.stop().await;
}
