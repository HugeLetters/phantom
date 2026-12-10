//! #1032: a priority change is an undo step of its own, on the stack; its undo sets the priorities it
//! changed back, as the person's command does. A Move to Trash's undo under it sends the torrent's own
//! new copy at a path to the Trash first, and puts the old copy back (ADR 0015's Q3, amended).

use super::*;

/// What clients see of torrent `id`'s file `i`'s priority.
async fn priority(engine: &Engine, id: u64, i: usize) -> Priority {
    engine.details(id).await.unwrap().files[i].priority
}

/// A priority change is on the stack, one per command, counting the files it changed; one that changes
/// nothing isn't. ⌘Z sets the newest back, then the one under it.
#[tokio::test(flavor = "multi_thread")]
async fn a_priority_change_is_a_step_of_its_own_and_its_undo_sets_them_back() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let (a, b) = (index_of(&engine, id, "a.bin").await, index_of(&engine, id, "b.bin").await);
    let set = |files: Vec<usize>, priority| TorrentCommand::SetPriority { files, priority };
    engine.command(id, set(vec![a, b], Priority::Off)).await.unwrap();
    engine.command(id, set(vec![a], Priority::Off)).await.unwrap();
    let two = proto::UndoAction::SetPriority { count: 2 };
    assert_eq!(stack(&engine).await, [two], "the second changed nothing");
    engine.command(id, set(vec![a, b], Priority::Normal)).await.unwrap();
    engine.command(id, set(vec![b], Priority::Off)).await.unwrap();
    assert_eq!(stack(&engine).await, [two, two, proto::UndoAction::SetPriority { count: 1 }]);
    engine.undo().await.unwrap();
    assert_eq!((priority(&engine, id, a).await, priority(&engine, id, b).await), (Priority::Normal, Priority::Normal));
    engine.undo().await.unwrap();
    assert_eq!((priority(&engine, id, a).await, priority(&engine, id, b).await), (Priority::Off, Priority::Off));
    engine.undo().await.unwrap();
    assert_eq!((priority(&engine, id, a).await, priority(&engine, id, b).await), (Priority::Normal, Priority::Normal));
    assert!(stack(&engine).await.is_empty());
    wait_for(&engine, id, Status::Seeding).await;
    engine.stop().await;
}

/// A priority change's undo never sets a file Normal over the person's file at its path: refused as
/// changed, nothing set, the file untouched (rule 1). It never reaches Replace.
#[tokio::test(flavor = "multi_thread")]
async fn a_priority_changes_undo_is_refused_when_the_persons_file_is_at_the_path() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let b = index_of(&engine, id, "b.bin").await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![b], priority: Priority::Off }).await.unwrap();
    let path = file(dir.path(), "b.bin");
    std::fs::remove_file(&path).unwrap();
    std::fs::write(&path, b"the person's").unwrap();
    let (_, why) = cant_undo(engine.undo().await);
    assert_eq!(why, proto::CantUndo::Changed);
    assert_eq!(priority(&engine, id, b).await, Priority::Off);
    assert_eq!(std::fs::read(&path).unwrap(), b"the person's");
    assert!(stack(&engine).await.is_empty(), "a refused undo is dropped");
    engine.stop().await;
}

/// ADR 0015's Q3, amended (#1032): a file a Move to Trash took, set Normal again, is made at its path and
/// downloaded there. ⌘Z sets it back to Off, which leaves that new copy where it is (rule 6); ⌘Z again
/// sends the new copy, the torrent's own by its note, to the Trash, puts the old copy back, gives the
/// file the priority it had, and checks the torrent. Set Off before the move or not.
#[tokio::test(flavor = "multi_thread")]
async fn the_undo_of_a_move_to_trash_sends_a_new_download_to_the_trash_and_puts_the_old_copy_back() {
    for off in [false, true] {
        let dir = temp();
        let engine = engine(dir.path()).await;
        let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let b = index_of(&engine, id, "b.bin").await;
        let path = file(dir.path(), "b.bin");
        let old = std::fs::read(&path).unwrap();
        if off {
            engine.command(id, TorrentCommand::SetPriority { files: vec![b], priority: Priority::Off }).await.unwrap();
        }
        engine.command(id, TorrentCommand::TrashFiles { files: vec![b] }).await.unwrap();
        engine.command(id, TorrentCommand::SetPriority { files: vec![b], priority: Priority::Normal }).await.unwrap();
        until(&engine, id, |s| *s == Status::Downloading).await;
        assert!(eventually(10, || path.exists()).await, "made again at its path");
        let new = std::fs::read(&path).unwrap();
        assert_ne!(new, old);
        engine.undo().await.unwrap();
        assert_eq!(priority(&engine, id, b).await, Priority::Off, "the priority change undone first (off: {off})");
        assert!(path.exists(), "Off leaves the torrent's own file where it is (rule 6)");
        assert!(stayed_of(engine.undo().await).is_empty(), "nothing stayed in the Trash (off: {off})");
        assert_eq!(std::fs::read(&path).unwrap(), old, "the old copy is back (off: {off})");
        let trashed: Vec<Vec<u8>> =
            std::fs::read_dir(dir.path().join("trash")).unwrap().flatten().map(|e| std::fs::read(e.path()).unwrap()).collect();
        assert_eq!(trashed.len(), 1, "the new copy is in the Trash, nothing erased (off: {off})");
        assert_ne!(trashed[0], old);
        let had = if off { Priority::Off } else { Priority::Normal };
        assert_eq!(priority(&engine, id, b).await, had, "off: {off}");
        wait_for(&engine, id, Status::Seeding).await;
        let set_off = proto::UndoAction::SetPriority { count: 1 };
        assert_eq!(stack(&engine).await, if off { vec![set_off] } else { vec![] }, "the Off before the move is a step of its own");
        engine.stop().await;
    }
}
