//! #371: undoing a Remove or a Delete is refused, and dropped, while another listed torrent has the
//! files: nothing of the other torrent is touched, nothing is taken out of the Trash.

use super::moving::{album, bytes_in};
use super::*;
use std::collections::BTreeMap;

/// What the other torrent is, against `A`'s two files at `downloads/A`.
#[derive(Debug, Clone, Copy)]
enum Other {
    /// The same paths, seeding.
    Running,
    /// The same paths, paused.
    Stopped,
    /// A single file torrent named `x.bin` whose folder is `A`'s: one of `A`'s paths.
    InsideItsFolder,
    /// The same paths, with the folder spelled `a`.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    InAnotherCase,
}

/// `A` (an album of two files in `downloads`) removed or deleted, then `other` added: its id, its
/// name, `A`'s id and info hash.
async fn removed_then(dir: &Path, engine: &Engine, delete: bool, other: Other) -> (u64, &'static str, u64, String) {
    let downloads = dir.join("downloads");
    let a = add(engine, &downloads, album(dir, "A", 1).await, false).await.unwrap().id;
    wait_for(engine, a, Status::Seeding).await;
    let hash = find(engine, a).await.info_hash;
    engine.command(a, if delete { TorrentCommand::Delete } else { TorrentCommand::Remove }).await.unwrap();
    let (b, name) = match other {
        Other::Running | Other::Stopped => {
            (add(engine, &downloads, album(dir, "A", 2).await, matches!(other, Other::Stopped)).await.unwrap().id, "A")
        }
        Other::InsideItsFolder => {
            std::fs::create_dir_all(downloads.join("A")).unwrap();
            // A removed torrent's is there still, too long for the other's: never cut short (#374).
            let _ = std::fs::remove_file(downloads.join("A/x.bin"));
            (add(engine, &downloads.join("A"), torrent_file("x.bin"), false).await.unwrap().id, "x.bin")
        }
        Other::InAnotherCase => (add(engine, &downloads, album(dir, "a", 2).await, false).await.unwrap().id, "a"),
    };
    match other {
        Other::Running | Other::InAnotherCase => wait_for(engine, b, Status::Seeding).await,
        // It makes its file at its path as it starts: before the test looks at the folder.
        Other::InsideItsFolder => {
            for _ in 0..1000 {
                if std::fs::metadata(downloads.join("A/x.bin")).is_ok_and(|m| m.len() == 16384) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        // Its add's check over: what the undo must leave as it is.
        Other::Stopped => until(engine, b, |s| matches!(s, Status::Done { .. })).await,
    }
    if matches!(other, Other::InsideItsFolder) {
        until(engine, b, |s| matches!(s, Status::Downloading)).await;
    }
    (b, name, a, hash)
}

fn the_magnet_of(hash: &str, name: &str) -> String {
    format!("magnet:?xt=urn:btih:{hash}&dn={name}&tr=http%3A%2F%2F127.0.0.1%3A1%2Fannounce")
}

/// A Remove or a Delete isn't undone while another listed torrent has the files, whatever that
/// torrent is doing or how its place is spelled: refused with both torrents named, dropped, nothing
/// kept for it, the other torrent exactly as it was, and what the Delete moved still in the Trash.
#[tokio::test(flavor = "multi_thread")]
async fn an_undo_is_refused_and_dropped_while_another_torrent_has_the_files() {
    // In another case only on macOS, whose drive (APFS) ignores case: elsewhere it's another place.
    #[cfg(target_os = "macos")]
    let others = [Other::Running, Other::Stopped, Other::InsideItsFolder, Other::InAnotherCase];
    #[cfg(not(target_os = "macos"))]
    let others = [Other::Running, Other::Stopped, Other::InsideItsFolder];
    for other in others {
        for delete in [false, true] {
            let case = format!("{other:?}, delete: {delete}");
            let dir = temp();
            let engine = engine(dir.path()).await;
            let (b, name, a, hash) = removed_then(dir.path(), &engine, delete, other).await;
            let trash = bytes_in(&dir.path().join("trash"));
            let (theirs, status) = (bytes_in(&dir.path().join("downloads")), find(&engine, b).await.status);

            let (undo, why) = cant_undo(engine.undo().await);
            let action = if delete { proto::UndoAction::Delete } else { proto::UndoAction::Remove };
            assert_eq!(undo, undoable(action, a, "A"), "{case}");
            let proto::CantUndo::AnotherHasFiles { other: named, path, magnet } = why else { panic!("{case}: {why:?}") };
            assert_eq!(named, proto::Named { id: b, name: name.into() }, "{case}");
            assert_eq!(magnet, Some(the_magnet_of(&hash, "A")), "{case}: the undone torrent's own link");
            // Which of the clashing files is named first depends on the drive's directory order (APFS sorts, ext4 doesn't).
            let first = dir.path().join("downloads/A");
            assert!(
                path.parent() == Some(first.as_path()) && ["x.bin", "y.bin"].iter().any(|f| path.file_name().is_some_and(|n| n == *f)),
                "{case}: the file of the undone torrent where they clash: {path:?}"
            );

            assert_eq!(engine.listing().await.iter().map(|t| t.id).collect::<Vec<_>>(), [b], "{case}: the other, alone");
            assert_eq!(find(&engine, b).await.status, status, "{case}: not paused, resumed or checked");
            assert_eq!(bytes_in(&dir.path().join("downloads")), theirs, "{case}: nothing at its place written");
            assert_eq!(bytes_in(&dir.path().join("trash")), trash, "{case}: nothing taken out of the Trash");
            assert_eq!(top(&engine).await, None, "{case}: dropped");
            assert!(matches!(engine.undo().await, Err(Failure::Refused(proto::Refusal::NothingToUndo))), "{case}");
            engine.stop().await;
        }
    }
}

/// A Move of the other torrent that is under way, copying towards `A`'s place, has its files already
/// (as it would for a Move of its own): the undo is refused, the Move goes on and ends there, and
/// `A`'s files stay in the Trash.
#[tokio::test(flavor = "multi_thread")]
async fn an_undo_is_refused_while_another_torrent_is_moving_to_its_place() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let other = dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let first = album(dir.path(), "A", 1).await;
    std::fs::rename(dir.path().join("downloads/A"), other.join("A")).unwrap();
    let a = add(&engine, &other, first, false).await.unwrap().id;
    let b = add(&engine, &dir.path().join("downloads"), album(dir.path(), "A", 2).await, false).await.unwrap().id;
    for id in [a, b] {
        wait_for(&engine, id, Status::Seeding).await;
    }
    engine.command(a, TorrentCommand::Delete).await.unwrap();
    let trash = bytes_in(&dir.path().join("trash"));
    let ours = bytes_in(&dir.path().join("downloads/A"));

    let gate = super::super::trash::Gate::default();
    super::moving::holding(&engine, true, Some(gate.clone())).await;
    super::super::trash::hold(&gate, true);
    let _opens = OpensTrash(gate.clone());
    let moving = tokio::spawn(engine.command_later(b, super::moving::move_to(&other)));
    until(&engine, b, |s| matches!(s, Status::Moving { done, .. } if *done > 0)).await;

    let (undo, why) = cant_undo(engine.undo().await);
    assert_eq!(undo, undoable(proto::UndoAction::Delete, a, "A"));
    assert!(
        matches!(&why, proto::CantUndo::AnotherHasFiles { other: named, path, .. }
            if named.id == b && path.parent() == Some(other.join("A").as_path()) && ["x.bin", "y.bin"].iter().any(|f| path.file_name().is_some_and(|n| n == *f))),
        "{why:?}"
    );
    assert_eq!(top(&engine).await, None, "dropped");
    assert_eq!(bytes_in(&dir.path().join("trash")), trash, "nothing taken out of the Trash");

    super::super::trash::hold(&gate, false);
    moving.await.unwrap().unwrap();
    super::moving::moved(&engine, b).await;
    assert_eq!(bytes_in(&other.join("A")), ours, "the other's files, moved there whole");
    assert_eq!(engine.listing().await.iter().map(|t| t.id).collect::<Vec<_>>(), [b]);
    engine.stop().await;
}

/// Another torrent comes while an undo's files are going back, with one of their paths: its add waits
/// for the place (#371), and the undo brings its torrent back whole. Across a crash the add, which
/// waited without its info, is forgotten as any is, having touched nothing, and the undo is dropped
/// (rule 9): nothing is listed or on the stack.
#[tokio::test(flavor = "multi_thread")]
async fn another_torrent_added_while_the_files_go_back_waits_for_the_undo() {
    for crash in [false, true] {
        let dir = temp();
        let gate = super::super::trash::Gate::default();
        let _opens = OpensTrash(gate.clone());
        let start = || engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), gate.clone());
        let engine = start().await;
        let downloads = dir.path().join("downloads");
        let a = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&engine, a, Status::Seeding).await;
        let ours = pack_bytes(dir.path());
        engine.command(a, TorrentCommand::Delete).await.unwrap();

        super::super::trash::hold(&gate, true);
        let undoing = tokio::spawn(engine.undo_later());
        held_at_the_gate(&gate).await;
        // A torrent of one file, `a.bin`, in `A`'s folder: its path is one of `A`'s.
        let b = add_now(&engine, torrent_file("a.bin"), &downloads.join("pack")).await;
        says_its_place(&engine, b).await;
        if crash {
            engine.kill().await;
            super::super::trash::abandon(&gate);
            let _ = undoing.await;
            let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), Default::default()).await;
            settled(&engine).await;
            assert_eq!(top(&engine).await, None, "dropped");
            assert!(engine.listing().await.is_empty(), "neither A nor the add that waited");
            engine.stop().await;
            continue;
        }
        super::super::trash::hold(&gate, false);
        undoing.await.unwrap().unwrap();
        wait_for(&engine, a, Status::Seeding).await;
        settled(&engine).await;
        let listed: Vec<u64> = engine.listing().await.iter().map(|t| t.id).collect();
        // The add that waited is in the list beside it.
        assert_eq!(listed, vec![a, b]);
        assert_eq!(top(&engine).await, None, "over");
        assert_eq!(pack_bytes(dir.path()), ours);
        engine.stop().await;
    }
}

/// A Delete dropped by the refusal loses only what any dropped step loses: what was kept aside to
/// add the torrent again (its stash, with the `.torrent` and the pieces it had). Every file the
/// Delete moved, and the one a Move to Trash below it moved, stays in the Trash, where
/// Finder's Put Back works.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_dropped_by_the_refusal_leaves_every_file_it_moved_in_the_trash() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let a = add(&engine, &downloads, album(dir.path(), "A", 1).await, false).await.unwrap().id;
    wait_for(&engine, a, Status::Seeding).await;
    let first = engine.details(a).await.unwrap().files.iter().position(|f| f.path.ends_with("x.bin")).unwrap();
    engine.command(a, TorrentCommand::TrashFiles { files: vec![first] }).await.unwrap();
    engine.command(a, TorrentCommand::Delete).await.unwrap();
    let b = add(&engine, &downloads, album(dir.path(), "A", 2).await, false).await.unwrap().id;
    wait_for(&engine, b, Status::Seeding).await;
    let trash = bytes_in(&dir.path().join("trash"));
    assert_eq!(trash.len(), 2, "x.bin from the Move to Trash, and what the Delete moved");
    assert_eq!(std::fs::read_dir(dir.path().join("data/undo")).unwrap().count(), 1, "kept aside for the Delete");

    let (_, why) = cant_undo(engine.undo().await);
    assert!(matches!(why, proto::CantUndo::AnotherHasFiles { .. }), "{why:?}");
    assert_eq!(bytes_in(&dir.path().join("trash")), trash, "every file still in the Trash");
    assert_eq!(std::fs::read_dir(dir.path().join("data/undo")).unwrap().count(), 0, "only what was kept aside for it is gone");
    assert_eq!(stack(&engine).await, [proto::UndoAction::TrashFiles { count: 1 }], "the Move to Trash below it stays");
    engine.stop().await;
}

/// Two torrents removed together, one's files taken by another torrent since: neither comes back (rule
/// 9), and the answer says which torrent has the files.
#[tokio::test(flavor = "multi_thread")]
async fn a_selection_isnt_undone_at_all_while_another_torrent_has_the_files_of_one() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let a = add(&engine, &downloads, album(dir.path(), "A", 1).await, false).await.unwrap().id;
    let c = add(&engine, &downloads, album(dir.path(), "C", 3).await, false).await.unwrap().id;
    for id in [a, c] {
        wait_for(&engine, id, Status::Seeding).await;
    }
    engine.commands(vec![a, c], TorrentCommand::Remove).await.unwrap();
    let b = add(&engine, &downloads, album(dir.path(), "A", 2).await, false).await.unwrap().id;
    wait_for(&engine, b, Status::Seeding).await;

    let (undo, why) = cant_undo(engine.undo().await);
    assert_eq!(undo.torrents.iter().map(|t| t.id).collect::<Vec<_>>(), [a, c], "neither is back");
    assert!(matches!(&why, proto::CantUndo::AnotherHasFiles { other, magnet: Some(_), .. } if other.id == b), "{why:?}");
    assert_eq!(engine.listing().await.iter().map(|t| t.id).collect::<Vec<_>>(), [b]);
    // The places kept for both are let go of: C can be added again.
    let again = add(&engine, &downloads, album(dir.path(), "C", 3).await, false).await.unwrap().id;
    wait_for(&engine, again, Status::Seeding).await;
    engine.stop().await;
}

/// Two torrents with the same files, listed together and removed in one press: the first has the second's place,
/// and two torrents never come back to write the same files (#371), so the undo is refused, all of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_selection_of_two_torrents_with_the_same_files_isnt_undone() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let a = add(&engine, &downloads, album(dir.path(), "A", 1).await, false).await.unwrap().id;
    wait_for(&engine, a, Status::Seeding).await;
    let b = add(&engine, &downloads, album(dir.path(), "A", 2).await, false).await.unwrap().id;
    settled(&engine).await;
    assert!(engine.commands(vec![a, b], TorrentCommand::Remove).await.unwrap().is_empty());
    let (_, why) = cant_undo(engine.undo().await);
    assert!(matches!(&why, proto::CantUndo::AnotherHasFiles { other, .. } if other.id == a), "{why:?}");
    assert!(engine.listing().await.is_empty(), "neither is back");
    engine.stop().await;
}

/// An undo all of which could go back as it started, one path taken as it runs: that file stays in the
/// Trash and the rest is back, so the undo failed, saying which didn't go back. The person's file is
/// untouched. A Delete's torrent is back, checked; a Move to Trash's file keeps Off.
#[tokio::test(flavor = "multi_thread")]
async fn an_undo_whose_path_is_taken_as_it_runs_fails_and_says_what_stayed() {
    for delete in [true, false] {
        let dir = temp();
        let (engine, gate, id) = gated_pack(dir.path()).await;
        let _opens = OpensTrash(gate.clone());
        let pack = dir.path().join("downloads/pack");
        // So each file goes on its own.
        std::fs::write(pack.join("mine.txt"), b"mine").unwrap();
        let command = if delete { TorrentCommand::Delete } else { TorrentCommand::TrashFiles { files: vec![0, 1, 2] } };
        engine.command(id, command).await.unwrap();
        super::super::trash::hold(&gate, true);
        let undo = engine.undo_sent().await;
        held_at_the_gate(&gate).await;
        // Newest first: c.bin is back, a.bin is last.
        assert!(pack.join("c.bin").exists() && !pack.join("a.bin").exists());
        std::fs::write(pack.join("a.bin"), b"the person's").unwrap();
        super::super::trash::hold(&gate, false);
        let (_, why) = cant_undo(undo.await);
        let path = proto::AbsolutePath::new(pack.join("a.bin")).unwrap();
        assert_eq!(why, proto::CantUndo::NotAllBack { paths: vec![path] }, "delete: {delete}");
        assert_eq!(std::fs::read(pack.join("a.bin")).unwrap(), b"the person's");
        assert!(pack.join("b.bin").exists(), "the rest is back");
        assert_eq!(std::fs::read_dir(dir.path().join("trash")).unwrap().count(), 1, "a.bin stays in the Trash");
        assert_eq!(top(&engine).await, None, "dropped");
        until(&engine, id, |s| *s != Status::Checking).await;
        if delete {
            assert_eq!(find(&engine, id).await.status, Status::FilesDontMatch);
        } else {
            assert_eq!(priorities(&engine, id).await, [Priority::Off, Priority::Normal, Priority::Normal]);
        }
        engine.stop().await;
    }
}

/// `complete_torrent`, seeding in `downloads`, deleted, and its undo held with its folder back and
/// the torrent not added yet: its id, its files' bytes, and the undo.
async fn held_putting_back(
    dir: &Path,
    engine: &Engine,
    gate: &super::super::trash::Gate,
) -> (u64, BTreeMap<PathBuf, Vec<u8>>, tokio::task::JoinHandle<Result<proto::Undone, Failure>>) {
    let a = add(engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(engine, a, Status::Seeding).await;
    let ours = bytes_in(&dir.join("downloads/pack"));
    engine.command(a, TorrentCommand::Delete).await.unwrap();
    super::super::trash::hold(gate, true);
    let undoing = tokio::spawn(engine.undo_later());
    held_at_the_gate(gate).await;
    (a, ours, undoing)
}

/// A .torrent's add, answered as it's listed, not waited for.
async fn add_now(engine: &Engine, source: AddSource, destination: &Path) -> u64 {
    engine.add(super::super::fetched(source).await.unwrap(), false, parsed(destination)).await.unwrap().id
}

/// Waits until the add of torrent `id` got as far as its info: it says where its files go.
async fn says_its_place(engine: &Engine, id: u64) {
    for _ in 0..1000 {
        if engine.inspect(move |actor| actor.guard.places().says(id)).await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the add never said where its files go");
}

/// Waits until the add of torrent `id` waits for the undo putting files back where its go.
async fn waits_for_its_place(engine: &Engine, id: u64) {
    for _ in 0..1000 {
        if engine.inspect(move |actor| actor.guard.places().waits(id)).await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the add never waited for its place");
}

/// A torrent added into a place an undo is putting files back to touches nothing there till the undo
/// is over (#371). The undo then brings its torrent back whole; the other, with one of its paths,
/// finds a file there that isn't its own, and writes nothing into it (rule 2).
#[tokio::test(flavor = "multi_thread")]
async fn an_add_into_the_place_waits_while_the_files_go_back() {
    let dir = temp();
    let gate = super::super::trash::Gate::default();
    let _opens = OpensTrash(gate.clone());
    let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), gate.clone()).await;
    let (a, ours, undoing) = held_putting_back(dir.path(), &engine, &gate).await;
    let place = dir.path().join("downloads/pack");
    let b = add_now(&engine, torrent_file("a.bin"), &place).await;
    waits_for_its_place(&engine, b).await;
    assert_eq!(bytes_in(&place), ours, "the add touched nothing yet");

    super::super::trash::hold(&gate, false);
    undoing.await.unwrap().unwrap();
    wait_for(&engine, a, Status::Seeding).await;
    until(&engine, b, |s| !matches!(s, Status::FetchingInfo | Status::Checking)).await;
    settled(&engine).await;
    assert_eq!(find(&engine, b).await.status, Status::FilesDontMatch, "a.bin isn't its own");
    assert_eq!(bytes_in(&place), ours, "A's files, as they were");
    engine.stop().await;
}

/// One added inside the folder, with files of its own, waits too, and then both are in the list: they
/// share no file.
#[tokio::test(flavor = "multi_thread")]
async fn an_add_inside_the_folder_sharing_no_file_waits_and_both_are_listed() {
    let dir = temp();
    let gate = super::super::trash::Gate::default();
    let _opens = OpensTrash(gate.clone());
    let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), gate.clone()).await;
    let (a, ours, undoing) = held_putting_back(dir.path(), &engine, &gate).await;
    // However it's spelled: on macOS, whose drive (APFS) ignores case; elsewhere it's spelled so.
    let place = dir.path().join("downloads/pack");
    #[cfg(target_os = "macos")]
    let spelled = "downloads/PACK";
    #[cfg(not(target_os = "macos"))]
    let spelled = "downloads/pack";
    let b = add_now(&engine, torrent_file("own.bin"), &dir.path().join(spelled)).await;
    waits_for_its_place(&engine, b).await;
    assert_eq!(bytes_in(&place), ours, "the add touched nothing yet");

    super::super::trash::hold(&gate, false);
    undoing.await.unwrap().unwrap();
    wait_for(&engine, a, Status::Seeding).await;
    until(&engine, b, |s| !matches!(s, Status::FetchingInfo)).await;
    let mut now = bytes_in(&place);
    now.remove(Path::new("own.bin"));
    assert_eq!(now, ours);
    engine.stop().await;
}

/// Another torrent told to move into a place an undo is putting files back to, replacing what's
/// there, is refused: its files stay where they are, whole, as does what the undo brought back.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_into_the_place_is_refused_while_the_files_go_back() {
    let dir = temp();
    let gate = super::super::trash::Gate::default();
    let _opens = OpensTrash(gate.clone());
    let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), gate.clone()).await;
    let other = dir.path().join("other");
    let b = add(&engine, &other, complete_torrent_in(dir.path(), "other", 9).await, false).await.unwrap().id;
    wait_for(&engine, b, Status::Seeding).await;
    let theirs = bytes_in(&other);
    let (a, ours, undoing) = held_putting_back(dir.path(), &engine, &gate).await;

    let replace = TorrentCommand::Move { to: AbsolutePath::new(dir.path().join("downloads")).unwrap(), clash: None, name: None };
    let (id, why) = refusal(engine.command(b, replace).await);
    assert_eq!(id, b);
    assert!(matches!(why, TorrentRefusal::AnothersFiles { .. }), "{why:?}");
    assert_eq!(bytes_in(&other), theirs);

    super::super::trash::hold(&gate, false);
    undoing.await.unwrap().unwrap();
    wait_for(&engine, a, Status::Seeding).await;
    wait_for(&engine, b, Status::Seeding).await;
    assert_eq!(bytes_in(&other), theirs, "the other keeps every byte");
    assert_eq!(bytes_in(&dir.path().join("downloads/pack")), ours);
    engine.stop().await;
}

/// Two torrents that had the same place, one after the other, undone at once: the first undo has the
/// place, the second is refused, naming it, and its files stay in the Trash.
#[tokio::test(flavor = "multi_thread")]
async fn of_two_undos_into_one_place_the_second_is_refused() {
    let dir = temp();
    let gate = super::super::trash::Gate::default();
    let _opens = OpensTrash(gate.clone());
    let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), gate.clone()).await;
    let downloads = dir.path().join("downloads");
    let mut ids = Vec::new();
    for k in [1, 2] {
        let id = add(&engine, &downloads, album(dir.path(), "A", k).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        engine.command(id, TorrentCommand::Delete).await.unwrap();
        ids.push(id);
    }
    super::super::trash::hold(&gate, true);
    let newest = tokio::spawn(engine.undo_later());
    held_at_the_gate(&gate).await;
    let (_, why) = cant_undo(engine.undo().await);
    assert!(matches!(&why, proto::CantUndo::AnotherHasFiles { other, .. } if other.id == ids[1] && other.name == "A"), "{why:?}");
    super::super::trash::hold(&gate, false);
    newest.await.unwrap().unwrap();
    wait_for(&engine, ids[1], Status::Seeding).await;
    assert_eq!(engine.listing().await.iter().map(|t| t.id).collect::<Vec<_>>(), [ids[1]]);
    engine.stop().await;
}

/// Taken off the list while its add waits for an undo's place, a torrent says nothing of it any more,
/// and the end of an add taken off never unsays the place of the one an undo brought back since.
#[tokio::test(flavor = "multi_thread")]
async fn an_add_taken_off_the_list_says_its_place_no_more() {
    let dir = temp();
    let gate = super::super::trash::Gate::default();
    let _opens = OpensTrash(gate.clone());
    let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), gate.clone()).await;
    let (a, ours, undoing) = held_putting_back(dir.path(), &engine, &gate).await;
    let place = dir.path().join("downloads/pack");
    let b = add_now(&engine, torrent_file("a.bin"), &place).await;
    says_its_place(&engine, b).await;
    engine.command(b, TorrentCommand::Remove).await.unwrap();
    assert!(!engine.inspect(move |actor| actor.guard.places().says(b)).await, "gone with it");
    // Added once more: an end of the first one's add that was still on its way.
    let b = add_now(&engine, torrent_file("a.bin"), &place).await;
    says_its_place(&engine, b).await;
    engine.inspect(move |actor| actor.old_add_ends(b)).await;
    // Handled before this.
    engine.inspect(|_| ()).await;
    assert!(engine.inspect(move |actor| actor.guard.places().says(b)).await, "the add under way still says it");
    engine.command(b, TorrentCommand::Remove).await.unwrap();

    super::super::trash::hold(&gate, false);
    undoing.await.unwrap().unwrap();
    wait_for(&engine, a, Status::Seeding).await;
    assert_eq!(bytes_in(&place), ours);
    engine.stop().await;
}

/// An undo's end is saved before its place is let go of: the moment it's free, a crash finds it over,
/// not cut short.
#[tokio::test(flavor = "multi_thread")]
async fn an_undos_place_is_let_go_of_once_its_end_is_saved() {
    let dir = temp();
    let gate = super::super::trash::Gate::default();
    let _opens = OpensTrash(gate.clone());
    let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), gate.clone()).await;
    let (a, _, undoing) = held_putting_back(dir.path(), &engine, &gate).await;
    let places = engine.inspect(|actor| actor.guard.places().clone()).await;
    assert!(places.name(a).is_some(), "kept");
    let data = dir.path().join("data");
    // Looked at without a pause, off the actor: saving takes far longer than this takes to see it.
    let saved = tokio::task::spawn_blocking(move || {
        while places.name(a).is_some() {
            std::hint::spin_loop();
        }
        super::super::undo::load(&data)
    });
    super::super::trash::hold(&gate, false);
    undoing.await.unwrap().unwrap();
    let saved = saved.await.unwrap();
    assert_eq!(super::super::undo::undoing(&saved).count(), 0, "its end is saved");
    engine.stop().await;
}
