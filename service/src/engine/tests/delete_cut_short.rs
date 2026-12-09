//! Rule 10 of how Phantom treats your files: a Delete a crash cut short is finished at the next
//! start (ADR 0015 step 2). It runs the Delete again on what's still at its paths, and one undo
//! covers everything it moved, before the crash and after. One that can't finish (its drive away, no
//! Trash there) fails as any Delete does: Error, with what's left, and the person's Delete again
//! finishes it.

use super::*;

/// The three files' bytes by name, as `gated_pack` made them.
fn bytes_of(pack: &Path) -> Vec<(&'static str, Vec<u8>)> {
    ["a.bin", "b.bin", "c.bin"].into_iter().map(|n| (n, std::fs::read(pack.join(n)).unwrap())).collect()
}

/// Waits until the start has ended what the crash cut short: nothing runs, and no torrent is left.
async fn finished(engine: &Engine) {
    until_actor(engine, "the Delete the crash cut short is finished", |a| {
        a.steps.machine().steps().next().is_none() && a.torrents.is_empty()
    })
    .await;
}

/// Waits until torrent `id` is listed with a status `want` holds of: it isn't while its Delete runs.
async fn listed_as(engine: &Engine, id: u64, want: impl Fn(&Status) -> bool) {
    let mut seen = Vec::new();
    for _ in 0..2000 {
        seen = engine.listing().await.into_iter().filter(|t| t.id == id).map(|t| t.status).collect();
        if seen.iter().any(&want) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("torrent {id} is never listed as wanted: {seen:?}");
}

/// Torrent `id`'s Delete, going file by file (something of the person's is beside its files), cut
/// short by a crash once `moved` of its files are in the Trash. The engine in `dir` is added into
/// `destination` if there is one.
async fn cut_short_after(dir: &Path, moved: usize, destination: Option<&Path>) -> (u64, Vec<(&'static str, Vec<u8>)>) {
    let pack = destination.map_or_else(|| dir.join("downloads"), Path::to_owned).join("pack");
    let (engine, gate, id) = match destination {
        None => gated_pack(dir).await,
        Some(destination) => {
            let gate = super::super::trash::Gate::default();
            let engine = engine_with(dir, Duration::from_millis(20), Default::default(), gate.clone()).await;
            let id = add_to(&engine, multi_file_torrent(&["a.bin", "b.bin", "c.bin"]), true, destination).await.unwrap().id;
            granted(&engine, id).await;
            (engine, gate, id)
        }
    };
    wait_for(&engine, id, Status::Paused).await;
    let ours = bytes_of(&pack);
    std::fs::write(pack.join("mine.txt"), b"mine").unwrap();
    let abandons = AbandonsTrash(gate.clone());
    match moved {
        0 => super::super::trash::hold_before(&gate, &pack),
        n => super::super::trash::hold_under(&gate, &pack.join(["a.bin", "b.bin", "c.bin"][n - 1])),
    }
    let trashing = tokio::spawn(engine.command_later(id, TorrentCommand::Delete));
    held_at_the_gate(&gate).await;
    if moved > 0 {
        saved_as_moved(&dir.join("data"), &pack.join(["a.bin", "b.bin", "c.bin"][moved - 1])).await;
    }
    engine.kill().await;
    drop(abandons);
    let _ = trashing.await;
    (id, ours)
}

/// A crash at each point of a Delete (before its first file, after each, after the last, before its
/// torrent is off the list), then a start: it's finished, the person's own file stays, and one undo
/// brings every file back.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_cut_short_at_each_point_is_finished_at_start_and_one_undo_brings_everything_back() {
    side_by_side(4, 0..=3usize, |moved| async move {
        let dir = temp();
        let pack = dir.path().join("downloads/pack");
        let (_, ours) = cut_short_after(dir.path(), moved, None).await;
        let in_trash = ["a.bin", "b.bin", "c.bin"].iter().filter(|n| !pack.join(n).exists()).count();
        assert_eq!(in_trash, moved, "moved {moved} before the crash");

        let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), Default::default()).await;
        finished(&engine).await;
        assert!(engine.listing().await.is_empty(), "moved {moved}: deleted");
        assert!(["a.bin", "b.bin", "c.bin"].iter().all(|n| !pack.join(n).exists()), "moved {moved}: every file is in the Trash");
        assert_eq!(std::fs::read(pack.join("mine.txt")).unwrap(), b"mine", "moved {moved}: the person's file stays");
        assert_eq!(stack(&engine).await, [proto::UndoAction::Delete], "moved {moved}: one entry covers all");
        engine.undo().await.unwrap_or_else(|e| panic!("moved {moved}: {e:?}"));
        assert_eq!(bytes_of(&pack), ours, "moved {moved}: all back");
        assert_eq!(stack(&engine).await, [], "moved {moved}");
        engine.stop().await;
    })
    .await;
}

/// A Delete cut short whose drive is away at the start can't be finished: its torrent is listed, its
/// drive away, and once the drive is back it's an Error naming what's left. Delete again finishes it,
/// and one undo brings all back.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_cut_short_with_its_drive_away_at_start_is_an_error_until_delete_again() {
    let dir = temp();
    let destination = elsewhere(dir.path());
    let pack = destination.join("pack");
    let (id, ours) = cut_short_after(dir.path(), 1, Some(&destination)).await;
    assert!(!pack.join("a.bin").exists() && pack.join("b.bin").exists(), "a.bin is in the Trash");
    take_away(&destination);

    let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), Default::default()).await;
    listed_as(&engine, id, |s| *s == folder_gone(&destination)).await;
    bring_back(&destination);
    listed_as(&engine, id, |s| matches!(s, Status::Error { failure: proto::TorrentFailure::NotTrashed { .. } })).await;
    assert!(pack.join("b.bin").exists() && pack.join("c.bin").exists(), "nothing more went to the Trash");
    engine.command(id, TorrentCommand::Delete).await.unwrap();
    assert!(engine.listing().await.is_empty(), "Delete again finishes it");
    assert_eq!(stack(&engine).await, [proto::UndoAction::Delete], "one entry covers all");
    engine.undo().await.unwrap();
    assert_eq!(bytes_of(&pack), ours);
    engine.stop().await;
}

/// A Delete cut short whose Trash won't take a file at the start (a drive without one) fails as any
/// Delete: an Error naming what's left, nothing erased. Delete again, once it can, finishes it, and
/// one undo brings all back, the file the crash cut it after included.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_cut_short_that_the_trash_refuses_at_start_is_an_error_until_delete_again() {
    let dir = temp();
    let pack = dir.path().join("downloads/pack");
    let (id, ours) = cut_short_after(dir.path(), 1, None).await;

    let refusing: Arc<Mutex<Vec<PathBuf>>> = Arc::new(Mutex::new(vec![pack.join("b.bin")]));
    let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, refusing.clone(), Default::default()).await;
    let left = |s: &Status| matches!(s, Status::Error { failure: proto::TorrentFailure::NotTrashed { kept } } if kept.len() == 1 && kept[0].path.ends_with("b.bin"));
    listed_as(&engine, id, left).await;
    assert!(pack.join("b.bin").exists() && !pack.join("c.bin").exists(), "c.bin went, b.bin stays");
    refusing.lock().unwrap().clear();
    engine.command(id, TorrentCommand::Delete).await.unwrap();
    assert!(engine.listing().await.is_empty());
    assert_eq!(stack(&engine).await, [proto::UndoAction::Delete], "one entry covers all");
    engine.undo().await.unwrap();
    assert_eq!(bytes_of(&pack), ours);
    engine.stop().await;
}
