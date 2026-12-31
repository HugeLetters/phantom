//! Rule 10 of how Phantom treats your files: a Delete a crash cut short is finished at the next
//! start (ADR 0015 step 2). It runs the Delete again on what's still at its paths, and leaves nothing
//! to undo (rule 9). One that can't finish (its drive away, no Trash there) fails as any Delete does:
//! Error, with what's left, and the person's Delete again finishes it, with one undo for everything
//! it moved, before the crash and after. A crash in the middle of a Delete's undo never has the start
//! finish the Delete: nothing put back goes to the Trash again.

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
/// torrent is off the list), then a start: it's finished, the person's own file stays, and there's
/// nothing to undo (rule 9).
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_cut_short_at_each_point_is_finished_at_start_with_nothing_to_undo() {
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
        assert_eq!(stack(&engine).await, [], "moved {moved}: dropped");
        assert!(matches!(engine.undo().await, Err(Failure::Refused(_))), "moved {moved}: nothing to undo");
        assert!(ours.iter().all(|(n, _)| !pack.join(n).exists()), "moved {moved}");
        engine.stop().await;
    })
    .await;
}

/// A Delete's undo cut short by a crash at each point (after each file it put back, and after the
/// last, before its torrent is added again), then a start: nothing finishes the Delete, so what was
/// put back stays where it is, the rest stays in the Trash, the torrent isn't listed, and the undo is
/// gone (rule 9). The person's own file stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_deletes_undo_cut_short_at_each_point_leaves_what_it_put_back() {
    side_by_side(3, 1..=3usize, |back| async move {
        let dir = temp();
        let pack = dir.path().join("downloads/pack");
        let ours = {
            let (engine, gate, id) = gated_pack(dir.path()).await;
            wait_for(&engine, id, Status::Paused).await;
            let ours = bytes_of(&pack);
            std::fs::write(pack.join("mine.txt"), b"mine").unwrap();
            let abandons = AbandonsTrash(gate.clone());
            engine.command(id, TorrentCommand::Delete).await.unwrap();
            // The last moved goes back first.
            super::super::trash::hold_under(&gate, &pack.join(["c.bin", "b.bin", "a.bin"][back - 1]));
            let undoing = tokio::spawn(engine.undo_later());
            held_at_the_gate(&gate).await;
            engine.kill().await;
            drop(abandons);
            let _ = undoing.await;
            ours
        };
        let is_back: Vec<bool> = ours.iter().map(|(n, _)| pack.join(n).exists()).collect();
        assert_eq!(is_back.iter().filter(|b| **b).count(), back, "{back} back before the crash");

        let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), Default::default()).await;
        until_actor(&engine, "what the crash cut short ends", |a| a.steps.machine().steps().next().is_none()).await;
        size_checks(&engine, 2).await;
        assert!(engine.listing().await.is_empty(), "{back} back: not added again");
        assert_eq!(stack(&engine).await, [], "{back} back: dropped");
        let now: Vec<bool> = ours.iter().map(|(n, _)| pack.join(n).exists()).collect();
        assert_eq!(now, is_back, "{back} back: as the crash left them");
        for (n, bytes) in ours.iter().filter(|(n, _)| pack.join(n).exists()) {
            assert_eq!(&std::fs::read(pack.join(n)).unwrap(), bytes, "{back} back: {n} as it was");
        }
        assert_eq!(std::fs::read(pack.join("mine.txt")).unwrap(), b"mine", "{back} back: the person's file stays");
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

/// A crash as a Delete begins, its torrent Deleting and none of its files moved yet, then a start: it's
/// finished, a first Delete and one again after it failed partway (#1058). What the person put at its
/// files' paths meanwhile stays, as does their own file beside them.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_a_crash_cuts_short_as_it_begins_is_finished_at_start() {
    let cases = [(false, false), (false, true), (true, false), (true, true)];
    side_by_side(4, cases, |(again, theirs)| async move {
        let case = format!("again: {again}, the person's own files there: {theirs}");
        let dir = temp();
        let refusing = Arc::new(Mutex::new(Vec::new()));
        let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, refusing.clone(), Default::default()).await;
        let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        std::fs::write(file(dir.path(), "mine.txt"), b"mine").unwrap();
        if again {
            *refusing.lock().unwrap() = vec![file(dir.path(), "a.bin")];
            refusal(engine.command(id, TorrentCommand::Delete).await);
            refusing.lock().unwrap().clear();
        }
        let crashed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let armed = crashed.clone();
        engine.inspect(move |a| a.hooks.crash_deleting = Some(armed)).await;
        super::moving::crashes(&engine, id, TorrentCommand::Delete, &crashed).await;
        drop(engine);
        assert!(file(dir.path(), "a.bin").exists() && file(dir.path(), "b.bin").exists() != again, "{case}: nothing more moved");
        let mut left = vec![("mine.txt".to_string(), b"mine".to_vec())];
        if theirs {
            // Over one still to go, and, deleted again, where one already in the Trash was.
            for name in ["a.bin", "b.bin"] {
                // Made before the one there goes, so it never gets its inode.
                std::fs::write(dir.path().join("theirs"), b"theirs").unwrap();
                std::fs::rename(dir.path().join("theirs"), file(dir.path(), name)).unwrap();
                left.insert(left.len() - 1, (name.into(), b"theirs".to_vec()));
            }
        }

        let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), Default::default()).await;
        finished(&engine).await;
        assert!(engine.listing().await.is_empty(), "{case}: deleted");
        assert_eq!(pack_bytes(dir.path()), left, "{case}: the person's files stay, no other");
        assert_eq!(stack(&engine).await, [], "{case}: nothing to undo");
        engine.stop().await;
    })
    .await;
}

/// A Delete again that's refused (its drive away) deletes nothing at a later start: the torrent waits,
/// partly deleted, its files where they are, what an undo put back included.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_delete_again_is_not_taken_up_by_a_start() {
    let dir = temp();
    let destination = elsewhere(dir.path());
    let pack = destination.join("pack");
    let refusing = Arc::new(Mutex::new(Vec::new()));
    // No size check but the commands' own, so none comes between the refusal and the crash.
    let engine = engine_with(dir.path(), Duration::from_secs(600), refusing.clone(), Default::default()).await;
    let id = add_to(&engine, multi_file_torrent(&["a.bin", "b.bin", "c.bin"]), true, &destination).await.unwrap().id;
    granted(&engine, id).await;
    wait_for(&engine, id, Status::Paused).await;
    std::fs::write(pack.join("mine.txt"), b"mine").unwrap();
    *refusing.lock().unwrap() = vec![pack.join("a.bin"), pack.join("c.bin")];
    refusal(engine.command(id, TorrentCommand::Delete).await);
    *refusing.lock().unwrap() = vec![pack.join("a.bin")];
    refusal(engine.command(id, TorrentCommand::Delete).await);
    engine.undo().await.unwrap();
    assert!(pack.join("a.bin").exists() && pack.join("c.bin").exists(), "the undo put c.bin back");
    refusing.lock().unwrap().clear();

    take_away(&destination);
    refusal(engine.command(id, TorrentCommand::Delete).await);
    // As another torrent's change would save every record.
    engine.inspect(|a| a.save()).await;
    engine.kill().await;
    drop(engine);
    bring_back(&destination);
    let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), Default::default()).await;
    size_checks(&engine, 2).await;
    listed_as(&engine, id, |s| matches!(s, Status::Error { .. })).await;
    assert!(pack.join("a.bin").exists() && pack.join("c.bin").exists(), "nothing went");
    engine.stop().await;
}

/// A Delete drops a Move that waits for its drive (#528), as a Remove does: what the Move copied stays
/// on that drive. So a start once the drive is back has no Move to go on with: a Delete a crash cut
/// short is finished (rule 10), and one that failed is listed with what's left, its ⌘Z putting back
/// what went (rule 9).
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_beside_a_move_waiting_for_its_drive_drops_the_move() {
    side_by_side(2, [true, false], |crash| async move {
        let dir = temp_taken_out();
        let dir = dir.path();
        let pack = dir.join("downloads/pack");
        let (drive, unplugged) = (dir.join("drive"), dir.join("unplugged"));
        let elsewhere = drive.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        let (refusing, gate) = (Arc::new(Mutex::new(Vec::new())), super::super::trash::Gate::default());
        // No size check but the commands' own: the Move waits till the start.
        let engine = engine_with(dir, Duration::from_secs(3600), refusing.clone(), gate.clone()).await;
        let id = add(&engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let ours = bytes_of(&pack);
        // So each file goes to the Trash on its own.
        std::fs::write(pack.join("mine.txt"), b"mine").unwrap();
        // The Move's copy is cut off by its drive going: it waits, and the torrent runs where it was.
        let copying = super::super::trash::Gate::default();
        super::moving::holding(&engine, true, Some(copying.clone())).await;
        super::super::trash::hold(&copying, true);
        let moving = tokio::spawn(engine.command_later(id, super::moving::move_to(&elsewhere)));
        held_at_the_gate(&copying).await;
        std::fs::rename(&drive, &unplugged).unwrap();
        super::super::trash::hold(&copying, false);
        assert!(moving.await.unwrap().is_err(), "crash {crash}: not moved");
        wait_for(&engine, id, Status::Seeding).await;
        assert!(engine.inspect(move |a| a.torrents[&id].record.phase.moving().is_some()).await, "crash {crash}: the Move waits");
        match crash {
            true => {
                let abandons = AbandonsTrash(gate.clone());
                super::super::trash::hold_under(&gate, &pack.join("a.bin"));
                let deleting = tokio::spawn(engine.command_later(id, TorrentCommand::Delete));
                held_at_the_gate(&gate).await;
                saved_as_moved(&dir.join("data"), &pack.join("a.bin")).await;
                engine.kill().await;
                drop(abandons);
                let _ = deleting.await;
            }
            false => {
                *refusing.lock().unwrap() = vec![pack.join("a.bin")];
                refusal(engine.command(id, TorrentCommand::Delete).await);
                engine.stop().await;
            }
        }
        std::fs::rename(&unplugged, &drive).unwrap();

        let engine = engine_with(dir, SIZE_CHECK_EVERY, Default::default(), Default::default()).await;
        if crash {
            finished(&engine).await;
            assert!(["a.bin", "b.bin", "c.bin"].iter().all(|n| !pack.join(n).exists()), "every file is in the Trash");
        } else {
            let left = |s: &Status| matches!(s, Status::Error { failure: proto::TorrentFailure::NotTrashed { kept } } if kept.len() == 1);
            listed_as(&engine, id, left).await;
            assert_eq!(stack(&engine).await, [proto::UndoAction::Delete]);
            engine.undo().await.unwrap();
            wait_for(&engine, id, Status::Seeding).await;
            assert_eq!(bytes_of(&pack), ours, "what went is back, where it was");
            assert!(engine.inspect(move |a| a.torrents[&id].record.phase.moving().is_none()).await, "no Move goes on");
        }
        assert!(!elsewhere.join("pack").exists(), "crash {crash}: nothing moved there");
        engine.stop().await;
    })
    .await;
}

/// #1144: a Delete that moves nothing (every file gone by hand) cut short by a crash as its torrent is to
/// leave the list leaves it as its files are at the next start: listed, Missing files, nothing to undo.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_that_moved_nothing_cut_short_leaves_its_torrent_as_its_files_are() {
    let dir = temp();
    let id = {
        let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), Default::default()).await;
        let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        std::fs::remove_dir_all(dir.path().join("downloads/pack")).unwrap();
        until(&engine, id, |s| *s == Status::MissingFiles).await;
        let crashed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let armed = crashed.clone();
        engine.inspect(move |a| a.hooks.crash_taking_off = Some(armed)).await;
        super::moving::crashes(&engine, id, TorrentCommand::Delete, &crashed).await;
        id
    };
    let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), Default::default()).await;
    listed_as(&engine, id, |s| *s == Status::MissingFiles).await;
    // Its step a crash cut short is dropped (rule 9).
    assert_eq!(stack(&engine).await, [], "nothing to undo");
    engine.stop().await;
    // And so again at the start after.
    let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), Default::default()).await;
    listed_as(&engine, id, |s| *s == Status::MissingFiles).await;
    engine.stop().await;
}
