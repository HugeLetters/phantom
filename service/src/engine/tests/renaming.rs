//! #331: a Rename gives a torrent a new name on disk where it is (a torrent of several files' own
//! folder, a torrent of one file's file), as a Move within its destination: taken out of librqbit,
//! renamed, and added back with the pieces librqbit had. It's on the undo stack: ⌘Z renames it
//! back. Every destination is the test's own temp dir, and so is the Trash.

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use proto::{CantUndo, FileName, Leave, UndoAction};

use super::letgo::{engine_counting, saved_pieces};
use super::moving::{PER_FILE, bytes_in, many_pieces, move_to, moved};
use super::*;

fn rename(name: &str) -> TorrentCommand {
    TorrentCommand::Rename { name: FileName::new(name).unwrap(), clash: None }
}

/// A .torrent of one file, `one.bin` (two pieces), written into the download dir: complete once
/// added.
pub(super) async fn one_file(dir: &Path) -> AddSource {
    let downloads = dir.join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let bytes: Vec<u8> = (0..2 * PIECE).map(|n| (n * 11) as u8).collect();
    std::fs::write(downloads.join("one.bin"), bytes).unwrap();
    let options = librqbit::CreateTorrentOptions {
        name: None,
        trackers: vec!["http://127.0.0.1:1/announce".into()],
        piece_length: Some(PIECE as u32),
    };
    let spawner = librqbit::spawn_utils::BlockingSpawner::new(1);
    let created = librqbit::create_torrent(&downloads.join("one.bin"), options, &spawner).await.unwrap();
    AddSource::TorrentFile(created.as_bytes().unwrap().to_vec())
}

fn at(path: PathBuf) -> Option<AbsolutePath> {
    Some(AbsolutePath::new(path).unwrap())
}

/// A torrent renamed while it runs, while it's paused and while it's checked: its files are under
/// the new name, nothing at the old one, and it's listed by the new name, its info's as its
/// original. One that ran keeps what it had without a full check, as a Move on the same drive
/// does: librqbit only samples the pieces it saved.
#[tokio::test(flavor = "multi_thread")]
async fn a_renamed_torrent_keeps_its_progress_running_paused_or_checked() {
    let pieces = 3 * PER_FILE;
    for paused in [false, true] {
        let dir = temp();
        let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let engine = engine_counting(dir.path(), reads.clone()).await;
        let downloads = dir.path().join("downloads");
        let id = add(&engine, &downloads, many_pieces(dir.path()).await, paused).await.unwrap().id;
        let settled = if paused { Status::Done { reached: None } } else { Status::Seeding };
        wait_for(&engine, id, settled.clone()).await;
        let hash = find(&engine, id).await.info_hash;
        let before = bytes_in(&downloads.join("pack"));
        reads.store(0, Ordering::SeqCst);

        engine.command(id, rename("Album (2024)")).await.unwrap();
        moved(&engine, id).await;

        wait_for(&engine, id, settled).await;
        let t = find(&engine, id).await;
        assert_eq!((t.name.as_deref(), t.original_name.as_deref()), (Some("Album (2024)"), Some("pack")), "paused {paused}");
        assert_eq!(t.location, at(downloads.join("Album (2024)")));
        assert_eq!(bytes_in(&downloads.join("Album (2024)")), before, "paused {paused}: every file, under the new name");
        assert!(!downloads.join("pack").exists(), "paused {paused}: nothing at the old name");
        assert_eq!(t.content.unwrap().progress_bytes, Some((pieces * PIECE) as u64), "paused {paused}: everything it had");
        assert_eq!(saved_pieces(dir.path(), &hash), pieces as u64);
        let read = reads.load(Ordering::SeqCst);
        assert!(read < pieces / 2, "paused {paused}: sampled, not checked in full ({pieces} pieces): {read} reads");
        assert_eq!(super::stack(&engine).await, [UndoAction::Rename], "paused {paused}: on the undo stack");
        engine.stop().await;
    }
}

/// A torrent whose files are noted (complete, seeding), checked by the person and renamed while the
/// check is under way: the Rename is handled while the check is held, so it lands mid-Check (never
/// after it ends, whatever the disk). The check is taken out with it and done again under the new
/// name: every file is carried, nothing is left at the old name, and the torrent isn't Missing
/// files (ADR 0015: its files are noted, so they're the torrent's, not a person's). #843.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_renamed_while_it_is_checked_is_checked_again_under_its_new_name() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = super::Opens(gate.clone());
    let engine = super::engine_gated(dir.path(), &gate).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, super::complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let before = bytes_in(&downloads.join("pack"));
    assert_eq!(before.len(), 3, "every file, noted by the first check");

    // The person starts a Check, held at the gate: it stays under way until the test opens it.
    gate.hold(true);
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::Checking).await;
    until_waiting(&gate).await;

    // The Rename is sent, then the actor is made to handle everything sent before the gate opens.
    let renamed = engine.sent(id, rename("Checked")).await;
    engine.inspect(|_| ()).await;
    assert!(gate.is_held() && gate.waiting(), "the Rename landed while the Check was held");

    gate.hold(false);
    renamed.await.unwrap();
    moved(&engine, id).await;
    until(&engine, id, |s| !matches!(s, Status::Checking)).await;
    let t = find(&engine, id).await;
    assert_eq!(t.location, at(downloads.join("Checked")));
    assert_eq!(bytes_in(&downloads.join("Checked")), before, "every file, under the new name");
    assert!(!downloads.join("pack").exists(), "nothing at the old name");
    assert!(!matches!(t.status, Status::Error { .. } | Status::MissingFiles), "{:?}", t.status);
    engine.stop().await;
}

/// A Move or a Rename during a check Phantom started itself (a new torrent's first, here) is refused as
/// one of a torrent Unchecked is (rule 5, #843): which files are its own is that check's to say, so a Move
/// can't carry them yet.
#[tokio::test(flavor = "multi_thread")]
async fn a_rename_during_a_first_check_is_refused_until_it_ends() {
    let dir = temp();
    let (engine, gate, _opens) = super::checking_engine(dir.path()).await;
    let id = super::checking_torrent(&engine, dir.path()).await;
    let t = find(&engine, id).await;
    assert!(!t.actions.does(proto::Action::Rename) && !t.actions.does(proto::Action::Move), "not offered");
    assert_eq!(super::refusal(engine.command(id, rename("Checked")).await), (id, TorrentRefusal::Checking));
    // Cancelled, it's Unchecked, and still refused.
    engine.command(id, TorrentCommand::CancelCheck).await.unwrap();
    gate.hold(false);
    assert_eq!(find(&engine, id).await.status, Status::Unchecked);
    assert_eq!(super::refusal(engine.command(id, rename("Checked")).await), (id, TorrentRefusal::Unchecked));
    engine.stop().await;
}

/// Returns once something waits at `gate`: the check's first read.
async fn until_waiting(gate: &super::super::files::Gate) {
    while !gate.waiting() {
        tokio::task::yield_now().await;
    }
}

/// A torrent of one file: its file is renamed, the extension too if the name says so, and after
/// a restart librqbit opens it under its new name (never makes one at the info's), so it's still
/// complete, unchecked.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_of_one_file_has_its_file_renamed_and_keeps_it_after_a_restart() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let id = {
        let engine = engine(dir.path()).await;
        let id = add(&engine, &downloads, one_file(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        engine.command(id, rename("renamed.bin")).await.unwrap();
        moved(&engine, id).await;
        wait_for(&engine, id, Status::Seeding).await;
        assert_eq!(engine.details(id).await.unwrap().files[0].path, PathBuf::from("renamed.bin"), "its file, as listed");
        engine.stop().await;
        id
    };
    let engine = engine(dir.path()).await;
    sampled(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;
    let t = find(&engine, id).await;
    assert_eq!((t.name.as_deref(), t.original_name.as_deref()), (Some("renamed.bin"), Some("one.bin")));
    assert_eq!(t.location, at(downloads.join("renamed.bin")));
    assert_eq!(t.content.unwrap().progress_bytes, Some((2 * PIECE) as u64));
    assert!(!downloads.join("one.bin").exists(), "nothing made at the info's name");
    engine.stop().await;
}

/// Something at the new name that isn't a folder, a file or a link (dangling or not): in the way,
/// refused with its path, nothing moved, nothing followed or written over, and nothing on the undo
/// stack. A name that is another listed torrent's place, its files not there (yet), is refused too.
/// A folder there is merged into: `a_folder_at_the_new_name_is_merged_into_unless_a_file_clashes`.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_taken_on_disk_or_by_another_torrent_is_refused_and_nothing_moves() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    let other = add(&engine, &downloads, torrent_file("Theirs"), true).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    // Its file not on disk (deleted by hand, or never made): only the list says the name is taken.
    let _ = std::fs::remove_file(downloads.join("Theirs"));
    let before = bytes_in(&downloads.join("pack"));
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(downloads.join("A file"), b"mine").unwrap();
    std::os::unix::fs::symlink(&elsewhere, downloads.join("A link")).unwrap();
    std::os::unix::fs::symlink(dir.path().join("nowhere"), downloads.join("A dangling link")).unwrap();

    for name in ["A file", "A link", "A dangling link"] {
        let (who, why) = refusal(engine.command(id, rename(name)).await);
        let path = AbsolutePath::new(downloads.join(name)).unwrap();
        assert_eq!(who, id);
        assert!(
            matches!(why, TorrentRefusal::NotRenamed { why: proto::NotMoved::NotAFolder { path: ref p }, .. } if *p == path),
            "{name}: {why:?}"
        );
    }
    let why = refusal(engine.command(id, rename("theirs")).await);
    let path = AbsolutePath::new(downloads.join("theirs")).unwrap();
    assert_eq!(why, (id, TorrentRefusal::NameOfAnother { path, other: "Theirs".into() }), "another torrent's, in any case");
    assert_eq!(bytes_in(&downloads.join("pack")), before, "nothing moved");
    assert_eq!(std::fs::read(downloads.join("A file")).unwrap(), b"mine", "nothing written over");
    assert!(bytes_in(&elsewhere).is_empty() && !dir.path().join("nowhere").exists(), "no link followed");
    assert_eq!(find(&engine, id).await.status, Status::Seeding);
    assert!(super::stack(&engine).await.is_empty(), "nothing to undo");
    let _ = other;
    engine.stop().await;
}

/// Q2 of ADR 0015's step 5: a Rename onto the person's file at one of its paths under the new name
/// asks Move's clash dialog (rule 7: Rename follows Move). Unanswered, it's refused with that file,
/// nothing moves and there's nothing to undo; sent again with the answer, it renames. Use existing
/// keeps that file and checks the torrent there (the person's bytes aren't its own: it has none of
/// that file), its own copy in the Trash; Replace sends theirs to the Trash and puts the torrent's
/// own in its place. The person's other files there stay, and either is on the undo stack.
#[tokio::test(flavor = "multi_thread")]
async fn a_rename_onto_the_persons_file_asks_and_each_answer_does_as_it_says() {
    for choice in [proto::Clash::UseExisting, proto::Clash::Replace] {
        let dir = temp();
        let engine = engine(dir.path()).await;
        let downloads = dir.path().join("downloads");
        let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let new = downloads.join("New");
        let (theirs, other) = (new.join("a.bin"), new.join("mine.txt"));
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(&theirs, vec![9; 2 * PIECE]).unwrap();
        std::fs::write(&other, b"mine").unwrap();
        let before = bytes_in(&downloads.join("pack"));
        let a_bin = before[&PathBuf::from("a.bin")].clone();

        let (who, TorrentRefusal::Clash { files: found }) = refusal(engine.command(id, rename("New")).await) else { panic!("a clash") };
        assert_eq!((who, proto::Found::paths(&found)), (id, vec![AbsolutePath::new(&theirs).unwrap()]));
        assert_eq!(bytes_in(&downloads.join("pack")), before, "{choice:?}: nothing moved");
        assert!(super::stack(&engine).await.is_empty(), "{choice:?}: nothing to undo");

        let answered = TorrentCommand::Rename { name: FileName::new("New").unwrap(), clash: Some(proto::Answered { choice, found }) };
        engine.command(id, answered).await.unwrap();
        moved(&engine, id).await;
        until(&engine, id, |s| *s != Status::Checking).await;
        let t = find(&engine, id).await;
        assert_eq!(t.location, at(new.clone()), "{choice:?}: renamed");
        let a = index_of(&engine, id, "a.bin").await;
        let progress = engine.details(id).await.unwrap().files[a].progress_bytes;
        let trashed = bytes_in(&dir.path().join("trash")).into_values().collect::<Vec<_>>();
        match choice {
            proto::Clash::UseExisting => {
                assert_eq!(std::fs::read(&theirs).unwrap(), vec![9; 2 * PIECE], "theirs kept");
                assert_eq!(progress, None, "checked there: theirs isn't the torrent's file, so it's stopped");
                assert_eq!(trashed, vec![a_bin], "its own copy in the Trash, not erased");
            }
            proto::Clash::Replace => {
                assert_eq!((progress, t.status), (Some(FULL), Status::Seeding), "the torrent's own");
                assert_eq!(std::fs::read(&theirs).unwrap(), a_bin, "its own at the path");
                assert_eq!(trashed, vec![vec![9; 2 * PIECE]], "theirs in the Trash, not erased");
            }
        }
        assert_eq!(std::fs::read(&other).unwrap(), b"mine", "{choice:?}: the person's other file stays");
        assert!(!downloads.join("pack").exists(), "{choice:?}: nothing left at the old name");
        assert_eq!(super::stack(&engine).await, vec![UndoAction::Rename], "{choice:?}");
        engine.stop().await;
    }
}

/// Its own name does nothing: nothing moves, and there's nothing to undo.
#[tokio::test(flavor = "multi_thread")]
async fn its_own_name_does_nothing() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, rename("pack")).await.unwrap();
    let t = find(&engine, id).await;
    assert_eq!((t.status, t.original_name), (Status::Seeding, None));
    assert!(super::stack(&engine).await.is_empty());
    engine.stop().await;
}

/// ⌘Z renames it back, as one step: its files under the old name, which is its info's again (no
/// original name shown). With the person's file at one of its paths under the old name by then, the
/// undo is refused with that path ("path taken": an undo asks nothing) and dropped, and nothing is
/// written over: it keeps its new name.
#[tokio::test(flavor = "multi_thread")]
async fn undo_renames_it_back_unless_something_is_at_the_old_name() {
    for taken in [false, true] {
        let dir = temp();
        let engine = engine(dir.path()).await;
        let downloads = dir.path().join("downloads");
        let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let before = bytes_in(&downloads.join("pack"));
        engine.command(id, rename("New")).await.unwrap();
        moved(&engine, id).await;
        let seq = super::seqs(&engine)[0];
        if taken {
            std::fs::create_dir_all(downloads.join("pack")).unwrap();
            std::fs::write(downloads.join("pack/a.bin"), b"mine").unwrap();
        }

        let undone = engine.undo().await;
        moved(&engine, id).await;
        let t = find(&engine, id).await;
        match taken {
            false => {
                let undone = undone.unwrap();
                assert_eq!((undone.undo.seq, undone.undo.action), (seq, UndoAction::Rename));
                assert_eq!((t.name.as_deref(), t.original_name, t.location), (Some("pack"), None, at(downloads.join("pack"))));
                assert_eq!(bytes_in(&downloads.join("pack")), before);
                assert!(!downloads.join("New").exists());
            }
            true => {
                let path = AbsolutePath::new(downloads.join("pack/a.bin")).unwrap();
                assert!(
                    matches!(&undone, Err(Failure::Refused(proto::Refusal::Undo { why: CantUndo::PathTaken { path: p }, .. })) if *p == path),
                    "{undone:?}"
                );
                assert_eq!(t.location, at(downloads.join("New")), "it keeps its new name");
                assert_eq!(bytes_in(&downloads.join("New")), before);
                assert_eq!(bytes_in(&downloads.join("pack")), BTreeMap::from([(PathBuf::from("a.bin"), b"mine".to_vec())]));
                let left = super::left(&engine);
                let why = Leave::Refused { why: CantUndo::PathTaken { path } };
                assert!(left.contains(&proto::Left { seq, why }), "{left:?}");
            }
        }
        wait_for(&engine, id, Status::Seeding).await;
        assert!(super::stack(&engine).await.is_empty(), "taken {taken}: off the stack either way");
        engine.stop().await;
    }
}

/// ⌘Z on a Rename whose torrent is moving to another folder now is refused at once rather than
/// wait for the move: the move goes on, and the Rename is off the stack.
#[tokio::test(flavor = "multi_thread")]
async fn undo_of_a_rename_whose_torrent_is_moving_is_refused_rather_than_wait() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, rename("New")).await.unwrap();
    moved(&engine, id).await;
    let gate = super::super::trash::Gate::default();
    engine
        .inspect({
            let gate = gate.clone();
            move |a| a.hooks.move_hold = super::super::actor::moving::Hold { gate: Some(gate), copies: true, ..Default::default() }
        })
        .await;
    super::super::trash::hold(&gate, true);
    let _opens = OpensTrash(gate.clone());
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let moving = tokio::spawn(engine.command_later(id, move_to(&elsewhere)));
    until(&engine, id, |s| matches!(s, Status::Moving { done, .. } if *done > 0)).await;

    let undone = tokio::time::timeout(Duration::from_secs(2), engine.undo()).await.expect("answered at once");
    assert!(matches!(&undone, Err(Failure::Refused(proto::Refusal::Undo { why: CantUndo::Busy, .. }))), "{undone:?}");
    super::super::trash::hold(&gate, false);
    moving.await.unwrap().expect("moved");
    moved(&engine, id).await;
    assert_eq!(find(&engine, id).await.location, at(elsewhere.join("New")), "moved, under the new name");
    assert!(super::stack(&engine).await.is_empty());
    engine.stop().await;
}

/// A crash at each point a rename writes ahead: before the torrent is taken out of librqbit, the
/// next start puts it back under its old name, nothing staged, and nothing is on the stack to
/// undo; once its files are in place, before the record says it's over, the next start finishes
/// it under the new name, and ⌘Z renames it back.
#[tokio::test(flavor = "multi_thread")]
async fn a_crash_mid_rename_is_put_back_or_finished_at_the_start() {
    for once_moved in [false, true] {
        let dir = temp();
        let downloads = dir.path().join("downloads");
        let (id, hash, before) = {
            let engine = engine(dir.path()).await;
            let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
            wait_for(&engine, id, Status::Seeding).await;
            let before = bytes_in(&downloads.join("pack"));
            let crashed = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let hold = crashed.clone();
            match once_moved {
                false => engine.inspect(move |a| a.hooks.move_hold.crash_before_take_out = Some(hold)).await,
                true => engine.inspect(move |a| a.hooks.move_hold.crash_once_moved = Some(hold)).await,
            }
            super::moving::crashes(&engine, id, rename("New"), &crashed).await;
            (id, find(&engine, id).await.info_hash, before)
        };
        let engine = engine(dir.path()).await;
        moved(&engine, id).await;
        wait_for(&engine, id, Status::Seeding).await;
        assert!(!downloads.join(format!(".phantom-moving-{hash}")).exists(), "once moved {once_moved}: nothing staged");
        let (name, other) = if once_moved { ("New", "pack") } else { ("pack", "New") };
        let t = find(&engine, id).await;
        assert_eq!((t.name.as_deref(), t.location), (Some(name), at(downloads.join(name))), "once moved {once_moved}");
        assert_eq!(bytes_in(&downloads.join(name)), before, "once moved {once_moved}");
        assert!(!downloads.join(other).exists(), "once moved {once_moved}");
        assert_eq!(t.content.unwrap().progress_bytes, Some(3 * FULL), "once moved {once_moved}");
        match once_moved {
            false => assert!(super::stack(&engine).await.is_empty(), "put back: nothing to undo"),
            true => {
                assert_eq!(super::stack(&engine).await, [UndoAction::Rename]);
                engine.undo().await.unwrap();
                moved(&engine, id).await;
                assert_eq!(bytes_in(&downloads.join("pack")), before, "renamed back");
            }
        }
        engine.stop().await;
    }
}

/// A restart keeps the name: its record has it, as it has its destination.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_keeps_the_new_name() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let id = {
        let engine = engine(dir.path()).await;
        let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        engine.command(id, rename("Kept")).await.unwrap();
        moved(&engine, id).await;
        engine.stop().await;
        id
    };
    let engine = engine(dir.path()).await;
    sampled(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;
    let t = find(&engine, id).await;
    assert_eq!((t.name.as_deref(), t.original_name.as_deref(), t.location), (Some("Kept"), Some("pack"), at(downloads.join("Kept"))));
    assert_eq!(t.content.unwrap().progress_bytes, Some(3 * FULL));
    assert!(!downloads.join("pack").exists(), "nothing made at the info's name");
    assert_eq!(super::stack(&engine).await, [UndoAction::Rename], "still undoable");
    engine.stop().await;
}

/// ⌘Z while a Rename runs (here held mid-copy, as on a drive that can't rename) stops it after
/// the chunk in flight and puts it back: its files under the old name, nothing staged, nothing on
/// the stack; its client hears it was undone.
#[tokio::test(flavor = "multi_thread")]
async fn undo_while_a_rename_runs_puts_it_back() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let (before, hash) = (bytes_in(&downloads.join("pack")), find(&engine, id).await.info_hash);
    let gate = super::super::trash::Gate::default();
    engine
        .inspect({
            let gate = gate.clone();
            move |a| a.hooks.move_hold = super::super::actor::moving::Hold { gate: Some(gate), copies: true, ..Default::default() }
        })
        .await;
    super::super::trash::hold(&gate, true);
    let _opens = OpensTrash(gate.clone());
    let renaming = tokio::spawn(engine.command_later(id, rename("New")));
    until(&engine, id, |s| matches!(s, Status::Moving { done, .. } if *done > 0)).await;

    let undo = tokio::spawn(engine.undo_later());
    aborting(&engine).await;
    super::super::trash::hold(&gate, false);
    undo.await.unwrap().expect("undone");
    assert!(matches!(renaming.await.unwrap(), Err(Failure::Refused(proto::Refusal::Undone))), "its client hears it was undone");
    moved(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(find(&engine, id).await.location, at(downloads.join("pack")));
    assert_eq!(bytes_in(&downloads.join("pack")), before);
    assert!(!downloads.join("New").exists() && !downloads.join(format!(".phantom-moving-{hash}")).exists());
    assert!(super::stack(&engine).await.is_empty());
    engine.stop().await;
}

/// Waits until a step is aborting: a ⌘Z took it while it ran.
async fn aborting(engine: &Engine) {
    for _ in 0..500 {
        let aborting = engine.inspect(|a| a.steps.machine().steps().any(|(_, s)| s.phase == ::undo::StepPhase::Aborting)).await;
        if aborting {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nothing aborting");
}

/// #335 review: a Rename, then a Move to Trash, both undone: the file put back whole is counted, as
/// when the Rename never came between them, and the torrent ends Seeding without a manual check.
/// The Move to Trash's undo checks the torrent (ADR 0015), the Rename's adds it back.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_put_back_after_a_rename_is_counted() {
    for file in 0..3 {
        let dir = temp();
        let engine = engine(dir.path()).await;
        let downloads = dir.path().join("downloads");
        let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let before = bytes_in(&downloads.join("pack"));
        engine.command(id, rename("New")).await.unwrap();
        moved(&engine, id).await;
        engine.command(id, TorrentCommand::TrashFiles { files: vec![file] }).await.unwrap();
        for _ in 0..2 {
            engine.undo().await.unwrap();
            moved(&engine, id).await;
            // An undo's check is Phantom's, from Unchecked: a Move or a Rename is refused until it's done.
            wait_for(&engine, id, Status::Seeding).await;
        }
        assert_eq!(bytes_in(&downloads.join("pack")), before, "file {file}: everything is back");
        wait_for(&engine, id, Status::Seeding).await;
        let counted = engine.details(id).await.unwrap().files.iter().map(|f| f.progress_bytes).collect::<Vec<_>>();
        assert_eq!(counted, [Some(FULL); 3], "file {file}: the file put back is counted");
        engine.stop().await;
    }
}

/// ADR 0015 (amending ADR 0008's Rename): a Rename drops the undo of a Move to Trash of its torrent
/// before it, as a Move does: its files would go back under the old name. ⌘Z undoes the Rename, and
/// the file stays in the Trash, Off; nothing else is on the stack.
#[tokio::test(flavor = "multi_thread")]
async fn a_rename_drops_the_undo_of_a_move_to_trash_before_it() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, TorrentCommand::TrashFiles { files: vec![0] }).await.unwrap();
    assert_eq!(super::stack(&engine).await, [UndoAction::TrashFiles { count: 1 }]);
    engine.command(id, rename("New")).await.unwrap();
    moved(&engine, id).await;
    assert_eq!(super::stack(&engine).await, [UndoAction::Rename], "the Move to Trash's undo is dropped");
    let left = engine.subscribe().borrow().snapshot.left.clone();
    assert!(left.iter().any(|l| l.why == Leave::Moved), "dropped as moved: {left:?}");
    engine.undo().await.unwrap();
    moved(&engine, id).await;
    assert!(super::stack(&engine).await.is_empty());
    let pack = downloads.join("pack");
    let listed = |dir: &Path| std::fs::read_dir(dir).map(|d| d.map(|e| e.unwrap().file_name()).collect::<Vec<_>>());
    assert!(pack.is_dir(), "renamed back: {:?}", listed(&downloads));
    assert_eq!(listed(&pack).unwrap().len(), 2, "the file stays in the Trash");
    assert_eq!(engine.details(id).await.unwrap().files[0].priority, Priority::Off);
    engine.stop().await;
}

/// #335 review, rule 7: a folder made at the new name while the rename runs (after its start found
/// nothing there) is merged into, as a Move's destination is: the person's file there stays as it
/// is, beside the torrent's. One with the person's file at a path of the torrent's refuses it at the
/// end, as a failed Move is: its files back under the old name, the person's file where they put it.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_made_at_the_new_name_while_it_renames_is_merged_into_unless_a_file_clashes() {
    for clashes in [false, true] {
        let dir = temp();
        let engine = engine(dir.path()).await;
        let downloads = dir.path().join("downloads");
        let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let before = bytes_in(&downloads.join("pack"));
        let gate = super::super::trash::Gate::default();
        engine
            .inspect({
                let gate = gate.clone();
                move |a| a.hooks.move_hold = super::super::actor::moving::Hold { gate: Some(gate), copies: true, ..Default::default() }
            })
            .await;
        super::super::trash::hold(&gate, true);
        let _opens = OpensTrash(gate.clone());
        let renaming = tokio::spawn(engine.command_later(id, rename("New")));
        until(&engine, id, |s| matches!(s, Status::Moving { done, .. } if *done > 0)).await;
        let mine = if clashes { "a.bin" } else { "mine.txt" };
        std::fs::create_dir_all(downloads.join("New")).unwrap();
        std::fs::write(downloads.join("New").join(mine), b"mine").unwrap();
        super::super::trash::hold(&gate, false);

        let answer = renaming.await.unwrap();
        moved(&engine, id).await;
        wait_for(&engine, id, Status::Seeding).await;
        let theirs = (PathBuf::from(mine), b"mine".to_vec());
        match clashes {
            false => {
                answer.unwrap();
                assert_eq!(find(&engine, id).await.location, at(downloads.join("New")), "renamed");
                let mut merged = before.clone();
                merged.insert(theirs.0, theirs.1);
                assert_eq!(bytes_in(&downloads.join("New")), merged, "merged, the person's file as it was");
                assert!(!downloads.join("pack").exists());
            }
            true => {
                let (_, why) = refusal(answer);
                assert!(matches!(why, TorrentRefusal::NotRenamed { why: proto::NotMoved::Taken { .. }, .. }), "{why:?}");
                assert_eq!(find(&engine, id).await.location, at(downloads.join("pack")), "it keeps its name");
                assert_eq!(bytes_in(&downloads.join("pack")), before);
                assert_eq!(bytes_in(&downloads.join("New")), BTreeMap::from([theirs]));
                assert!(super::stack(&engine).await.is_empty(), "nothing to undo");
            }
        }
        engine.stop().await;
    }
}

/// #335 review: names are told apart as the drive does, by their letters and not how they're
/// encoded: another torrent's place in the other Unicode form is taken too (nothing on disk), and
/// a rename to its own name in the other form is refused as that, not as a case.
// macOS only: APFS keeps one name for both Unicode forms; Linux's drives tell them apart.
#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn a_name_differing_only_in_unicode_form_is_the_same_name() {
    let (nfc, nfd) = ("Caf\u{e9}", "Cafe\u{301}");
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    let _other = add(&engine, &downloads, torrent_file(nfc), true).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let _ = std::fs::remove_file(downloads.join(nfc));
    let why = refusal(engine.command(id, rename(nfd)).await);
    let path = AbsolutePath::new(downloads.join(nfd)).unwrap();
    assert_eq!(why, (id, TorrentRefusal::NameOfAnother { path, other: nfc.into() }), "the other form of another torrent's");

    engine.command(id, rename("Tarte")).await.unwrap();
    moved(&engine, id).await;
    let why = refusal(engine.command(id, rename("tarte")).await);
    assert_eq!(why, (id, TorrentRefusal::OnlyCase));
    engine.command(id, rename("Tart\u{e9}")).await.unwrap();
    moved(&engine, id).await;
    let why = refusal(engine.command(id, rename("Tarte\u{301}")).await);
    assert_eq!(why, (id, TorrentRefusal::OnlyNormalization));
    engine.stop().await;
}

/// #335 review: after two Renames, the newer one's undo refused, the next ⌘Z doesn't skip past it:
/// the older one's undo is refused as Moved (the torrent isn't under the name it gave), as a Move to
/// Trash's is under a Rename. One press, one step; the torrent keeps its newest name.
#[tokio::test(flavor = "multi_thread")]
async fn the_undo_of_an_older_rename_is_refused_as_moved_once_a_newer_one_was_refused() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    for name in ["B", "C"] {
        engine.command(id, rename(name)).await.unwrap();
        moved(&engine, id).await;
    }
    std::fs::create_dir_all(downloads.join("B")).unwrap();
    std::fs::write(downloads.join("B/a.bin"), b"mine").unwrap();

    let first = engine.undo().await;
    assert!(matches!(&first, Err(Failure::Refused(proto::Refusal::Undo { why: CantUndo::PathTaken { .. }, .. }))), "{first:?}");
    let second = engine.undo().await;
    assert!(matches!(&second, Err(Failure::Refused(proto::Refusal::Undo { why: CantUndo::Moved, .. }))), "{second:?}");
    moved(&engine, id).await;
    assert_eq!(find(&engine, id).await.location, at(downloads.join("C")), "it keeps its newest name");
    assert!(downloads.join("C").is_dir() && !downloads.join("pack").exists());
    assert!(super::stack(&engine).await.is_empty(), "each press took one step");
    engine.stop().await;
}

/// a torrent of one file, renamed or not, has its file closed as a Move to Trash
/// takes it: nothing of librqbit's has it open in the Trash.
#[tokio::test(flavor = "multi_thread")]
async fn a_one_file_torrents_file_is_closed_as_it_goes_to_the_trash() {
    for renamed in [false, true] {
        let dir = temp();
        let downloads = dir.path().join("downloads");
        let engine = engine(dir.path()).await;
        let id = add(&engine, &downloads, one_file(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let name = if renamed {
            engine.command(id, rename("renamed.bin")).await.unwrap();
            moved(&engine, id).await;
            wait_for(&engine, id, Status::Seeding).await;
            "renamed.bin"
        } else {
            "one.bin"
        };
        let file = downloads.join(name);
        let open = super::super::storage::open_on(&file);
        assert!(open() > 0, "renamed {renamed}: open as it seeds");
        engine.command(id, TorrentCommand::TrashFiles { files: vec![0] }).await.unwrap();
        assert!(!file.exists(), "renamed {renamed}: in the Trash");
        assert_eq!(open(), 0, "renamed {renamed}: closed as it went");
        engine.stop().await;
    }
}
