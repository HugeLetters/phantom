//! A drive unplugged and plugged in again, which macOS gives another number (#1157): its files are still
//! known. A real disk, an image `hdiutil` makes.

use super::moving::{bytes_in, holding, move_to, moved};
use super::*;
use crate::engine::trash;

/// What's under way on the drive as it's unplugged.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Under {
    /// Nothing: its torrent was deleted.
    Deleted,
    /// A crash cut its torrent's Move on the drive short, some files staged.
    Staged,
    /// Or some in their places.
    Landing,
}

/// ⌘Z of the Delete puts its files back, and the Moves go back or end: none to the Trash.
#[tokio::test(flavor = "multi_thread")]
async fn a_drive_plugged_in_again_under_another_number_keeps_its_files() {
    let dir = temp();
    let Some(mut disk) = SmallDisk::of(dir.path(), "16m", "HFS+") else { return };
    let mount = disk.mount.clone();
    let on = |under: Under, folder: &str| mount.join(format!("{under:?}")).join(folder);
    let engine = |under: Under, gate: trash::Gate| {
        let (data, trash) = (dir.path().join(format!("{under:?}")), mount.join(format!("{under:?}/trash")));
        async move { engine_with_trash(&data, SIZE_CHECK_EVERY, trash::into(trash, Arc::default(), gate)).await }
    };
    let mut all = Vec::new();
    for under in [Under::Deleted, Under::Staged, Under::Landing] {
        let (downloads, elsewhere) = (on(under, "downloads"), on(under, "elsewhere"));
        std::fs::create_dir_all(&elsewhere).unwrap();
        let gate = trash::Gate::default();
        let engine = engine(under, gate.clone()).await;
        let torrent = complete_torrent(downloads.parent().unwrap()).await;
        let id = add_to(&engine, torrent, false, &downloads).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let before = bytes_in(&downloads);
        let held = gate.clone();
        match under {
            Under::Deleted => engine.command(id, TorrentCommand::Delete).await.unwrap(),
            Under::Staged => holding(&engine, false, Some(held)).await,
            Under::Landing => engine.inspect(move |a| a.hooks.move_hold.finish_gate = Some(held)).await,
        }
        if under == Under::Deleted {
            engine.stop().await;
        } else {
            trash::hold(&gate, true);
            let moving = tokio::spawn(engine.command_later(id, move_to(&elsewhere)));
            held_at_the_gate(&gate).await;
            engine.kill().await;
            trash::abandon(&gate);
            let _ = moving.await;
        }
        all.push((under, id, before));
    }
    if disk.renumber().is_none() {
        return;
    }
    for (under, id, before) in all {
        let engine = engine(under, Default::default()).await;
        if under == Under::Deleted {
            engine.undo().await.unwrap();
        } else {
            moved(&engine, id).await;
        }
        let at = |folder: &str| bytes_in(&on(under, folder));
        assert!(at("trash").is_empty(), "{under:?}: {:?} in the Trash", at("trash").keys());
        let (there, not) = if under == Under::Landing { ("elsewhere", "downloads") } else { ("downloads", "elsewhere") };
        assert!(at(there) == before, "{under:?}: {:?}", at(there).keys());
        assert!(at(not).is_empty(), "{under:?}: {:?}", at(not).keys());
        wait_for(&engine, id, Status::Seeding).await;
        engine.stop().await;
    }
}
