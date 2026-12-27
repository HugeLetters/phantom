//! #1502: a crash (a kill, never a quit) at each point of a Move to Trash, and what ⌘Z finds after it. Once its
//! files are all in the Trash it's undone as ever, whatever the crash found left of it; before that it leaves
//! nothing to undo (rule 9). Every Trash here is the test's own folder.

use super::super::actor::letgo::CrashAt;
use super::super::drives::{self, Patience, Silence};
use super::letgo::crashed_letting_go;
use super::*;

/// The files of [`valid_pack`] at their paths, by index, and their priorities.
async fn files(engine: &Engine, id: u64) -> Vec<(bool, Priority)> {
    let paths = engine.inspect(move |a| a.torrents[&id].record.own_paths()).await;
    let priorities = engine.details(id).await.unwrap().files.into_iter().map(|f| f.priority);
    paths.iter().map(|p| p.exists()).zip(priorities).collect()
}

/// Its drive's folder answers and nothing in it does, however long.
fn hangs(downloads: &Path) -> Silence {
    let drive = drives::silence(downloads, Patience { wait: Duration::from_millis(500), unavailable_after: Duration::from_secs(120) });
    drive.folder_answers();
    drive
}

const OFF: (bool, Priority) = (false, Priority::Off);
const THERE: (bool, Priority) = (true, Priority::Normal);
const TRASH_ONE: proto::UndoAction = proto::UndoAction::TrashFiles { count: 1 };

/// Undoes the Move to Trash of file 0, on top of the stack: it's back, and the torrent seeds whole.
async fn undone(engine: &Engine, id: u64, case: &str) {
    until_actor(engine, "what the crash cut short ends", |a| a.steps.machine().steps().next().is_none()).await;
    assert_eq!(stack(engine).await.last(), Some(&TRASH_ONE), "{case}: its undo is kept");
    assert_eq!(files(engine, id).await[0], OFF, "{case}: it's in the Trash");
    assert_eq!(unnumbered(engine.undo().await.unwrap()).action, TRASH_ONE, "{case}");
    assert_eq!(files(engine, id).await[0], THERE, "{case}: back");
    until(engine, id, |s| *s == Status::Seeding).await;
    assert_eq!(engine.inspect(move |a| a.torrents[&id].lib.torrent().unwrap().stats().progress_bytes).await, 131_072, "{case}: whole");
}

/// What comes behind the Move to Trash while it waits for its look.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Behind {
    Nothing,
    /// A Move to Trash of the other file, which never starts.
    Another,
    /// Its ⌘Z.
    Undo,
}

/// Its file is in the Trash, and its drive hangs as it's looked at once more: the crash leaves its undo, and the
/// older ones of its torrent. One queued behind it never ran: its file is untouched. An undo the crash cut
/// short is gone, as ever (rule 9), the file in the Trash.
#[tokio::test(flavor = "multi_thread")]
async fn a_crash_while_a_move_to_trash_waits_for_its_look_keeps_its_undo() {
    side_by_side(3, [Behind::Nothing, Behind::Another, Behind::Undo], |behind| async move {
        let case = &format!("behind it: {behind:?}");
        let dir = temp();
        let downloads = dir.path().join("downloads");
        let gate = super::super::trash::Gate::default();
        let _opens = OpensTrash(gate.clone());
        let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), gate.clone()).await;
        let source = valid_pack(dir.path()).await;
        let id = add(&engine, &downloads, source, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        engine.command(id, TorrentCommand::SetPriority { files: vec![1], priority: Priority::High }).await.unwrap();
        settled(&engine).await;
        super::super::trash::hold(&gate, true);
        let trashing = tokio::spawn(engine.command_later(id, TorrentCommand::TrashFiles { files: vec![0] }));
        held_at_the_gate(&gate).await;
        let drive = hangs(&downloads);
        super::super::trash::hold(&gate, false);
        until_actor(&engine, "its file went, and it waits for its look", move |a| a.awaits_look(id) && a.waits_once_gone(id)).await;
        let next = match behind {
            Behind::Nothing => None,
            Behind::Another => {
                let next = tokio::spawn(engine.sent(id, TorrentCommand::TrashFiles { files: vec![1] }).await);
                until_actor(&engine, "the other is queued", move |a| a.steps_on(id) == 2).await;
                Some(next)
            }
            Behind::Undo => {
                let undo = engine.undo_sent().await;
                tokio::spawn(undo);
                engine.inspect(|_| ()).await;
                None
            }
        };
        engine.kill().await;
        drop(drive);
        let _ = trashing.await;
        if let Some(next) = next {
            let _ = next.await;
        }
        let engine = super::engine(dir.path()).await;
        if behind == Behind::Undo {
            until_actor(&engine, "what the crash cut short ends", |a| a.steps.machine().steps().next().is_none()).await;
            assert_eq!(stack(&engine).await, [], "{case}");
            assert_eq!(files(&engine, id).await, [OFF, (true, Priority::High)], "{case}");
            assert_eq!(std::fs::read_dir(dir.path().join("trash")).unwrap().count(), 1, "{case}: in the Trash");
            return engine.stop().await;
        }
        undone(&engine, id, case).await;
        assert_eq!(files(&engine, id).await, [THERE, (true, Priority::High)], "{case}");
        assert_eq!(stack(&engine).await, [proto::UndoAction::SetPriority { count: 1 }], "{case}: the older one too");
        engine.undo().await.unwrap();
        assert_eq!(files(&engine, id).await, [THERE, THERE], "{case}");
        engine.stop().await;
    })
    .await;
}

/// The crash comes just before the look, or anywhere in the let-go that follows it.
#[tokio::test(flavor = "multi_thread")]
async fn a_crash_as_a_move_to_trash_lets_go_of_its_file_keeps_its_undo() {
    side_by_side(5, [CrashAt::Went, CrashAt::Flagged, CrashAt::TakenOut, CrashAt::AddedBack, CrashAt::LetGo], |at| async move {
        let dir = temp();
        let (id, _) = crashed_letting_go(dir.path(), at).await;
        let engine = engine(dir.path()).await;
        undone(&engine, id, &format!("{at:?}")).await;
        assert_eq!(stack(&engine).await, []);
        engine.stop().await;
    })
    .await;
}

/// The crash comes as it waits for the look before anything moves: nothing of it happened.
#[tokio::test(flavor = "multi_thread")]
async fn a_crash_before_a_move_to_trash_moves_anything_leaves_the_files_as_they_were() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, valid_pack(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    settled(&engine).await;
    let drive = hangs(&downloads);
    let trashing = tokio::spawn(engine.sent(id, TorrentCommand::TrashFiles { files: vec![0] }).await);
    until_actor(&engine, "it waits for its look", move |a| a.awaits_look(id)).await;
    engine.kill().await;
    drop(drive);
    let _ = trashing.await;
    let engine = super::engine(dir.path()).await;
    until(&engine, id, |s| *s == Status::Seeding).await;
    assert_eq!((stack(&engine).await, files(&engine, id).await), (vec![], vec![THERE, THERE]));
    engine.stop().await;
}
